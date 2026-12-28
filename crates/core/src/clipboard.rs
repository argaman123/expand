//! Clipboard sharing: what is copied on one computer can be pasted on the other. Text crosses as
//! it is copied. Files and images don't: only an offer does (how many files, their names and sizes), and
//! the contents cross when they are pasted (`lazy`). Copying never reads a file or an image, so it
//! costs nothing. Files go in small pieces, so mouse and keyboard keep flowing meanwhile.

pub mod lazy;

use crate::drag::{admit, name_of, DragMsg, Feed};
use base64::Engine as _;
use lazy::Kind;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::mpsc;

/// Files larger than this in total are not sent (copying a whole disk by accident).
pub const MAX_FILES_BYTES: u64 = 512 * 1024 * 1024;
/// Size of one piece of a file on the wire.
pub const CHUNK: usize = 256 * 1024;
/// A paste gives up once nothing has arrived for this long.
const STALL: Duration = Duration::from_secs(10);

/// What a look at the clipboard finds: never the contents of a file or an image.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Found {
    Text(String),
    Files(Vec<PathBuf>),
    Image,
}

/// One clipboard message between the computers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ClipMsg {
    Text(String),
    /// Files were copied. Their contents follow only when asked for ([`ClipMsg::Want`]).
    OfferFiles { id: u64, names: Vec<String>, sizes: Vec<u64> },
    /// An image was copied. Asked for, it comes as one PNG file.
    OfferImage { id: u64 },
    /// Send what was offered: it is being pasted.
    Want { id: u64 },
    /// What was offered can't be had any more.
    Gone { id: u64 },
    /// Files are coming: their names and sizes, in order. `id` ties the pieces together.
    FilesStart { id: u64, names: Vec<String>, sizes: Vec<u64> },
    /// One piece of file `file` (base64). Pieces arrive in order.
    FilePiece { id: u64, file: usize, data: String },
}

/// Rebuilds files from messages, written into `folder`.
pub struct Unpacker {
    folder: PathBuf,
    files: Option<FilesInProgress>,
}

struct FilesInProgress {
    id: u64,
    paths: Vec<PathBuf>,
    sizes: Vec<u64>,
    written: Vec<u64>,
}

impl Unpacker {
    pub fn new(folder: PathBuf) -> Unpacker {
        Unpacker { folder, files: None }
    }

    /// Files are coming. Returns where they are once they are complete (at once, for empty ones).
    pub fn start(&mut self, id: u64, names: &[String], sizes: Vec<u64>) -> Option<Vec<PathBuf>> {
        let dir = self.folder.join(id.to_string());
        std::fs::create_dir_all(&dir).ok()?;
        let mut paths = Vec::new();
        for name in names {
            // Only the name, never a path from the other side.
            let safe = Path::new(name).file_name().map(|n| n.to_owned()).unwrap_or_else(|| "file".into());
            let path = dir.join(safe);
            std::fs::write(&path, b"").ok()?;
            paths.push(path);
        }
        let written = vec![0; sizes.len()];
        self.files = Some(FilesInProgress { id, paths, sizes, written });
        self.finish()
    }

    /// One piece. Returns where the files are once they are complete.
    pub fn piece(&mut self, id: u64, file: usize, data: &str) -> Option<Vec<PathBuf>> {
        let progress = self.files.as_mut().filter(|f| f.id == id)?;
        let bytes = unb64(data)?;
        let path = progress.paths.get(file)?;
        use std::io::Write;
        std::fs::OpenOptions::new().append(true).open(path).ok()?.write_all(&bytes).ok()?;
        *progress.written.get_mut(file)? += bytes.len() as u64;
        self.finish()
    }

    fn finish(&mut self) -> Option<Vec<PathBuf>> {
        let done = self.files.as_ref().is_some_and(|f| f.written == f.sizes);
        if done { self.files.take().map(|f| f.paths) } else { None }
    }
}

/// The clipboard, as sharing uses it (tests have their own).
pub trait Board: Send {
    /// A number that changes whenever anything is copied: cheap to ask, so the clipboard is only
    /// looked at when something new is on it.
    fn change_count(&self) -> u64;
    /// Whether what is on it is an offer of ours: looking at that would fetch it.
    fn is_ours(&self, count: u64) -> bool;
    fn look(&mut self) -> Option<Found>;
    fn write_text(&mut self, text: &str) -> bool;
    fn offer(&mut self, kind: Kind, fetch: lazy::Fetch);
    /// Takes our last offer off, if it is still there.
    fn withdraw(&mut self);
}

/// The system clipboard, through arboard (offers go through [`lazy`]).
pub struct Local {
    inner: arboard::Clipboard,
}

impl Local {
    pub fn open() -> Option<Local> {
        arboard::Clipboard::new().ok().map(|inner| Local { inner })
    }
}

impl Board for Local {
    fn change_count(&self) -> u64 {
        #[cfg(windows)]
        unsafe {
            windows::Win32::System::DataExchange::GetClipboardSequenceNumber() as u64
        }
        #[cfg(target_os = "macos")]
        unsafe {
            use std::ffi::{c_char, c_void};
            #[link(name = "objc")]
            extern "C" {
                fn objc_getClass(name: *const c_char) -> *mut c_void;
                fn sel_registerName(name: *const c_char) -> *mut c_void;
                fn objc_msgSend();
            }
            #[link(name = "AppKit", kind = "framework")]
            extern "C" {}
            let send: unsafe extern "C" fn(*mut c_void, *mut c_void) -> *mut c_void =
                std::mem::transmute(objc_msgSend as unsafe extern "C" fn());
            let count: unsafe extern "C" fn(*mut c_void, *mut c_void) -> isize =
                std::mem::transmute(objc_msgSend as unsafe extern "C" fn());
            let class = objc_getClass(c"NSPasteboard".as_ptr());
            let board = send(class, sel_registerName(c"generalPasteboard".as_ptr()));
            count(board, sel_registerName(c"changeCount".as_ptr())) as u64
        }
        #[cfg(not(any(windows, target_os = "macos")))]
        0
    }

    fn is_ours(&self, count: u64) -> bool {
        lazy::is_ours(count)
    }

    /// Files first, then text, then an image.
    fn look(&mut self) -> Option<Found> {
        if let Ok(files) = self.inner.get().file_list() {
            if !files.is_empty() {
                return Some(Found::Files(files));
            }
        }
        if let Ok(text) = self.inner.get_text() {
            if !text.is_empty() {
                return Some(Found::Text(text));
            }
        }
        has_image().then_some(Found::Image)
    }

    fn write_text(&mut self, text: &str) -> bool {
        self.inner.set_text(text).is_ok()
    }

    fn offer(&mut self, kind: Kind, fetch: lazy::Fetch) {
        lazy::offer(kind, fetch);
    }

    fn withdraw(&mut self) {
        lazy::withdraw();
    }
}

/// Whether an image is on the clipboard, without reading it.
fn has_image() -> bool {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::System::DataExchange::{IsClipboardFormatAvailable, RegisterClipboardFormatW};
        use windows::Win32::System::Ole::{CF_DIB, CF_DIBV5};
        [CF_DIB.0 as u32, CF_DIBV5.0 as u32, RegisterClipboardFormatW(windows::core::w!("PNG"))]
            .into_iter()
            .any(|format| format != 0 && IsClipboardFormatAvailable(format).is_ok())
    }
    #[cfg(target_os = "macos")]
    {
        lazy::has_image()
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    false
}

/// The image on the clipboard, saved as a PNG in the folder for what is on its way out (one at a
/// time). `None` when what is there is no longer the copy `count`. Slow for a large image: not
/// on the sharing thread.
fn save_image(count: u64) -> Option<PathBuf> {
    let mut local = Local::open()?;
    let image = (local.change_count() == count).then(|| local.inner.get_image().ok())??;
    let folder = cache("outgoing");
    std::fs::create_dir_all(&folder).ok()?;
    let path = folder.join("image.png");
    let file = std::io::BufWriter::new(std::fs::File::create(&path).ok()?);
    let mut encoder = png::Encoder::new(file, image.width as u32, image.height as u32);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::Fast);
    let mut writer = encoder.write_header().ok()?;
    writer.write_image_data(&image.bytes).ok()?;
    writer.finish().ok()?;
    Some(path)
}

/// A PNG's size and RGBA pixels (one made by [`save_image`]).
#[cfg_attr(not(windows), allow(dead_code))]
fn decode_png(bytes: &[u8]) -> Option<(usize, usize, Vec<u8>)> {
    let mut reader = png::Decoder::new(std::io::Cursor::new(bytes)).read_info().ok()?;
    let mut rgba = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut rgba).ok()?;
    rgba.truncate(info.buffer_size());
    (info.color_type == png::ColorType::Rgba && info.bit_depth == png::BitDepth::Eight)
        .then_some((info.width as usize, info.height as usize, rgba))
}

/// Something offered by the other computer, and how far its contents are.
struct Pull {
    id: u64,
    ask: mpsc::UnboundedSender<u64>,
    state: Mutex<State>,
    changed: Condvar,
}

#[derive(Debug, Clone, PartialEq)]
enum State {
    Offered,
    /// Asked for; when something last arrived.
    Coming(Instant),
    Landed(Vec<PathBuf>),
    Failed,
}

impl Pull {
    /// The contents, for a paste: asks for them the first time, and waits.
    fn fetch(&self, stall: Duration) -> Option<Vec<PathBuf>> {
        let mut state = self.state.lock().unwrap();
        loop {
            let wait = match &*state {
                State::Landed(paths) if paths.iter().all(|p| p.exists()) => return Some(paths.clone()),
                State::Failed => return None,
                State::Offered | State::Landed(_) => {
                    if self.ask.send(self.id).is_err() {
                        return None;
                    }
                    *state = State::Coming(Instant::now());
                    stall
                }
                State::Coming(last) => match stall.checked_sub(last.elapsed()) {
                    Some(left) if !left.is_zero() => left,
                    _ => {
                        crate::sharelog::line("clipboard: a paste gave up, nothing arrived".to_string());
                        // The next paste asks again.
                        *state = State::Offered;
                        return None;
                    }
                },
            };
            state = self.changed.wait_timeout(state, wait).unwrap().0;
        }
    }

    fn set(&self, state: State) {
        *self.state.lock().unwrap() = state;
        self.changed.notify_all();
    }

    fn is_coming(&self) -> bool {
        matches!(*self.state.lock().unwrap(), State::Coming(_))
    }

    fn has_landed(&self) -> bool {
        matches!(*self.state.lock().unwrap(), State::Landed(_))
    }
}

/// What this computer last offered the other.
enum Offered {
    Files(Vec<PathBuf>, Vec<u64>),
    /// The image copied at this change count.
    Image(u64),
}

/// One computer's end of the shared clipboard: the same on both.
pub struct Link<B: Board = Local> {
    board: B,
    /// The other computer, for the log.
    other: &'static str,
    folder: PathBuf,
    unpacker: Unpacker,
    seen: Option<u64>,
    /// The first look only records what is there.
    started: bool,
    /// The last text sent or received (its hash), so it is not sent back.
    text: Option<u64>,
    next_id: u64,
    offered: Option<(u64, Offered)>,
    outbox: VecDeque<ClipMsg>,
    feeds: VecDeque<Feed>,
    pull: Option<Arc<Pull>>,
    ask: mpsc::UnboundedSender<u64>,
    asked: mpsc::UnboundedReceiver<u64>,
    images: mpsc::UnboundedReceiver<(u64, Option<PathBuf>)>,
    image_ready: mpsc::UnboundedSender<(u64, Option<PathBuf>)>,
}

impl Link<Local> {
    /// On the system clipboard. `None` (and a line in the log) when it can't be opened.
    pub fn open(other: &'static str) -> Option<Link> {
        let Some(board) = Local::open() else {
            crate::sharelog::line("clipboard: this computer's clipboard could not be opened".to_string());
            return None;
        };
        Some(Link::new(board, other, landing_folder()))
    }
}

fn hash(text: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    text.hash(&mut h);
    h.finish()
}

impl<B: Board> Link<B> {
    fn new(board: B, other: &'static str, folder: PathBuf) -> Link<B> {
        let (ask, asked) = mpsc::unbounded_channel();
        let (image_ready, images) = mpsc::unbounded_channel();
        Link {
            board,
            other,
            unpacker: Unpacker::new(folder.clone()),
            folder,
            seen: None,
            started: false,
            text: None,
            next_id: 0,
            offered: None,
            outbox: VecDeque::new(),
            feeds: VecDeque::new(),
            pull: None,
            ask,
            asked,
            images,
            image_ready,
        }
    }

    fn log(&self, what: String) {
        crate::sharelog::line(format!("clipboard: {what}"));
    }

    /// Looks whether something was copied here, and tells the other computer. Often.
    pub fn check(&mut self) {
        let count = self.board.change_count();
        if self.seen == Some(count) {
            return;
        }
        self.seen = Some(count);
        let first = !std::mem::replace(&mut self.started, true);
        if self.board.is_ours(count) {
            return;
        }
        let found = self.board.look();
        if first {
            // Starting up must not push whatever happened to be there across.
            if let Some(Found::Text(text)) = &found {
                self.text = Some(hash(text));
            }
            return;
        }
        if let Some(Found::Text(text)) = found {
            if self.text.replace(hash(&text)) != Some(hash(&text)) {
                self.log(format!("sending text ({} chars) to {}", text.chars().count(), self.other));
                self.offered = None;
                self.outbox.push_back(ClipMsg::Text(text));
            }
            return;
        }
        self.text = None;
        let id = self.next_id + 1;
        let offer = match found {
            Some(Found::Files(paths)) => match admit(&paths) {
                Ok(sizes) => {
                    self.log(format!("offering {} file(s), {} bytes, to {}", paths.len(), sizes.iter().sum::<u64>(), self.other));
                    let names = paths.iter().map(|p| name_of(p)).collect();
                    Some((ClipMsg::OfferFiles { id, names, sizes: sizes.clone() }, Offered::Files(paths, sizes)))
                }
                Err(why) => {
                    self.log(format!("{} file(s) copied here are not offered ({why:?})", paths.len()));
                    None
                }
            },
            Some(Found::Image) => {
                self.log(format!("offering an image to {}", self.other));
                Some((ClipMsg::OfferImage { id }, Offered::Image(count)))
            }
            _ => None,
        };
        match offer {
            Some((message, offered)) => {
                self.next_id = id;
                self.offered = Some((id, offered));
                self.outbox.push_back(message);
            }
            // What was offered before is no longer what is copied here.
            None => {
                if let Some((id, _)) = self.offered.take() {
                    self.outbox.push_back(ClipMsg::Gone { id });
                }
            }
        }
    }

    /// A clipboard message from the other computer.
    pub fn receive(&mut self, message: ClipMsg) {
        match message {
            ClipMsg::Text(text) => {
                self.drop_pull();
                self.offered = None;
                let written = self.board.write_text(&text);
                let failed = if written { "" } else { ", NOT put on the clipboard" };
                self.log(format!("text ({} chars) from {}{failed}", text.chars().count(), self.other));
                if written {
                    self.text = Some(hash(&text));
                }
            }
            ClipMsg::OfferFiles { id, names, sizes } => {
                self.log(format!("{} offers {} file(s), {} bytes", self.other, names.len(), sizes.iter().sum::<u64>()));
                self.take_offer(id, Kind::Files(names.len()));
            }
            ClipMsg::OfferImage { id } => {
                self.log(format!("{} offers an image", self.other));
                self.take_offer(id, Kind::Image);
            }
            ClipMsg::Want { id } => self.send_offered(id),
            ClipMsg::Gone { id } => {
                if let Some(pull) = self.pull.take_if(|p| p.id == id) {
                    self.log(format!("what {} offered is gone", self.other));
                    pull.set(State::Failed);
                    self.board.withdraw();
                }
            }
            ClipMsg::FilesStart { id, names, sizes } => {
                if self.is_coming(id) {
                    let done = self.unpacker.start(id, &names, sizes);
                    self.arrived(done);
                }
            }
            ClipMsg::FilePiece { id, file, data } => {
                if self.is_coming(id) {
                    let done = self.unpacker.piece(id, file, &data);
                    self.arrived(done);
                }
            }
        }
    }

    fn is_coming(&self, id: u64) -> bool {
        self.pull.as_ref().is_some_and(|p| p.id == id && p.is_coming())
    }

    fn arrived(&mut self, done: Option<Vec<PathBuf>>) {
        let Some(pull) = &self.pull else { return };
        match done {
            Some(paths) => {
                self.log(format!("{} file(s) arrived from {}, pasted", paths.len(), self.other));
                pull.set(State::Landed(paths));
            }
            None => pull.set(State::Coming(Instant::now())),
        }
    }

    /// Puts the other computer's offer on the clipboard here. What an earlier one left on disk
    /// goes: only the latest is kept (the owner).
    fn take_offer(&mut self, id: u64, kind: Kind) {
        self.drop_pull();
        self.offered = None;
        self.text = None;
        clear(&self.folder);
        let pull = Arc::new(Pull { id, ask: self.ask.clone(), state: Mutex::new(State::Offered), changed: Condvar::new() });
        self.pull = Some(Arc::clone(&pull));
        self.board.offer(kind, Arc::new(move || pull.fetch(STALL)));
    }

    /// The other computer pastes what was offered: its contents go.
    fn send_offered(&mut self, id: u64) {
        self.feeds.retain(|f| f.id() != id);
        match self.offered.as_ref().filter(|(offered, _)| *offered == id) {
            Some((_, Offered::Files(paths, sizes))) => {
                let (paths, sizes) = (paths.clone(), sizes.clone());
                self.send_files(id, paths, sizes);
            }
            Some((_, Offered::Image(count))) => {
                let (count, ready) = (*count, self.image_ready.clone());
                std::thread::spawn(move || {
                    let _ = ready.send((id, save_image(count)));
                });
            }
            None => self.outbox.push_back(ClipMsg::Gone { id }),
        }
    }

    fn send_files(&mut self, id: u64, paths: Vec<PathBuf>, sizes: Vec<u64>) {
        self.log(format!("{} pastes: sending {} file(s), {} bytes", self.other, paths.len(), sizes.iter().sum::<u64>()));
        let names = paths.iter().map(|p| name_of(p)).collect();
        self.outbox.push_back(ClipMsg::FilesStart { id, names, sizes: sizes.clone() });
        self.feeds.push_back(Feed::new(id, paths, sizes));
    }

    /// Waits for a paste here to ask for contents, or for an image to be ready to go. Can be
    /// dropped and called again.
    pub async fn wake(&mut self) {
        tokio::select! {
            Some(id) = self.asked.recv() => {
                if self.pull.as_ref().is_some_and(|p| p.id == id) {
                    self.log(format!("pasted here: asking {} for it", self.other));
                    self.outbox.push_back(ClipMsg::Want { id });
                }
            }
            Some((id, image)) = self.images.recv() => {
                let image = image.and_then(|path| admit(std::slice::from_ref(&path)).ok().map(|sizes| (path, sizes)));
                match image {
                    Some((path, sizes)) => self.send_files(id, vec![path], sizes),
                    None => self.outbox.push_back(ClipMsg::Gone { id }),
                }
            }
        }
    }

    pub fn has_message(&self) -> bool {
        !self.outbox.is_empty() || !self.feeds.is_empty()
    }

    /// The next message for the other computer, files a piece at a time.
    pub fn next_message(&mut self) -> Option<ClipMsg> {
        if let Some(message) = self.outbox.pop_front() {
            return Some(message);
        }
        let feed = self.feeds.front_mut()?;
        match feed.next_piece() {
            Some(Ok(DragMsg::Piece { id, file, data })) => Some(ClipMsg::FilePiece { id, file, data }),
            None => {
                self.feeds.pop_front();
                None
            }
            // It changed or went since it was copied.
            Some(_) => self.feeds.pop_front().map(|f| ClipMsg::Gone { id: f.id() }),
        }
    }

    /// The other computer is gone (or the clipboard is no longer shared): what it offered and
    /// has not sent can't be pasted. A paste under way fails at once, never hangs.
    pub fn peer_gone(&mut self) {
        self.outbox.clear();
        self.feeds.clear();
        self.offered = None;
        self.drop_pull();
    }

    fn drop_pull(&mut self) {
        // One that landed can still be pasted.
        if let Some(pull) = self.pull.take().filter(|p| !p.has_landed()) {
            pull.set(State::Failed);
            self.board.withdraw();
        }
    }
}

impl<B: Board> Drop for Link<B> {
    fn drop(&mut self) {
        self.peer_gone();
    }
}

/// [`Link::wake`] of a clipboard that may not be shared (then it never comes).
pub async fn wake(link: &mut Option<Link>) {
    match link {
        Some(link) => link.wake().await,
        None => std::future::pending().await,
    }
}

fn cache(name: &str) -> PathBuf {
    dirs::cache_dir().unwrap_or_else(std::env::temp_dir).join("expand").join(name)
}

/// Empties a folder of ours. A file still being pasted from stays until the next time.
fn clear(folder: &Path) {
    let _ = std::fs::remove_dir_all(folder);
    let _ = std::fs::create_dir_all(folder);
}

/// Where files pasted from the other computer land. Emptied once, as the app starts, and
/// whenever something new is offered; not when sharing reconnects, as what landed can still be
/// pasted again.
fn landing_folder() -> PathBuf {
    static EMPTIED: std::sync::Once = std::sync::Once::new();
    let folder = cache("clipboard");
    EMPTIED.call_once(|| {
        clear(&folder);
        clear(&cache("outgoing"));
    });
    folder
}

pub(crate) fn b64(bytes: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

pub(crate) fn unb64(text: &str) -> Option<Vec<u8>> {
    base64::engine::general_purpose::STANDARD.decode(text).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A clipboard of the test's own.
    #[derive(Default)]
    struct Fake {
        count: u64,
        found: Option<Found>,
        ours: bool,
        offer: Option<(Kind, lazy::Fetch)>,
    }

    #[derive(Clone, Default)]
    struct FakeBoard(Arc<Mutex<Fake>>);

    impl FakeBoard {
        fn copy(&self, found: Option<Found>) {
            let mut f = self.0.lock().unwrap();
            (f.count, f.found, f.ours, f.offer) = (f.count + 1, found, false, None);
        }
        /// Pastes on another thread, as another program does.
        fn paste(&self) -> std::thread::JoinHandle<Option<Vec<PathBuf>>> {
            let fetch = self.0.lock().unwrap().offer.as_ref().expect("an offer").1.clone();
            std::thread::spawn(move || fetch())
        }
        fn offers(&self) -> Option<Kind> {
            self.0.lock().unwrap().offer.as_ref().map(|o| o.0)
        }
    }

    impl Board for FakeBoard {
        fn change_count(&self) -> u64 {
            self.0.lock().unwrap().count
        }
        fn is_ours(&self, _: u64) -> bool {
            self.0.lock().unwrap().ours
        }
        fn look(&mut self) -> Option<Found> {
            let f = self.0.lock().unwrap();
            assert!(!f.ours, "looking at our own offer would fetch it");
            f.found.clone()
        }
        fn write_text(&mut self, text: &str) -> bool {
            self.copy(Some(Found::Text(text.into())));
            true
        }
        fn offer(&mut self, kind: Kind, fetch: lazy::Fetch) {
            let mut f = self.0.lock().unwrap();
            (f.count, f.found, f.ours, f.offer) = (f.count + 1, None, true, Some((kind, fetch)));
        }
        fn withdraw(&mut self) {
            if self.0.lock().unwrap().ours {
                self.copy(None);
            }
        }
    }

    struct Side {
        board: FakeBoard,
        link: Link<FakeBoard>,
        folder: tempfile::TempDir,
    }

    fn side() -> Side {
        let (board, folder) = (FakeBoard::default(), tempfile::tempdir().unwrap());
        let mut link = Link::new(board.clone(), "the other", folder.path().to_path_buf());
        link.check();
        Side { board, link, folder }
    }

    /// Everything one side has to say, over the wire as JSON, to the other. Returns how many.
    fn deliver(from: &mut Side, to: &mut Side) -> usize {
        from.link.check();
        let mut n = 0;
        while from.link.has_message() {
            if let Some(message) = from.link.next_message() {
                n += 1;
                to.link.receive(serde_json::from_str(&serde_json::to_string(&message).unwrap()).unwrap());
            }
        }
        to.link.check();
        n
    }

    fn wake(side: &mut Side) {
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        runtime.block_on(async { tokio::time::timeout(Duration::from_secs(5), side.link.wake()).await }).expect("something to wake for");
    }

    fn some_files(dir: &Path) -> (Vec<PathBuf>, Vec<u8>) {
        let big: Vec<u8> = (0..(CHUNK * 2 + 123)).map(|i| (i % 251) as u8).collect();
        std::fs::write(dir.join("big.bin"), &big).unwrap();
        std::fs::write(dir.join("empty"), "").unwrap();
        std::fs::write(dir.join("note.txt"), "hi").unwrap();
        (vec![dir.join("big.bin"), dir.join("empty"), dir.join("note.txt")], big)
    }

    fn landed(side: &Side) -> usize {
        std::fs::read_dir(side.folder.path()).unwrap().count()
    }

    #[test]
    fn text_crosses_as_it_is_copied_and_does_not_come_back() {
        let (mut pc, mut mac) = (side(), side());
        let text = Found::Text("שלום, hello 👋".into());
        pc.board.copy(Some(text.clone()));
        assert_eq!(deliver(&mut pc, &mut mac), 1);
        assert_eq!(mac.board.0.lock().unwrap().found, Some(text));
        assert_eq!(deliver(&mut mac, &mut pc), 0);
        assert_eq!(deliver(&mut pc, &mut mac), 0, "noticed once");
    }

    #[test]
    fn what_was_on_the_clipboard_at_the_start_is_not_sent() {
        let board = FakeBoard::default();
        board.copy(Some(Found::Text("old".into())));
        let mut link = Link::new(board, "the other", std::env::temp_dir().join("expand-none"));
        link.check();
        assert!(!link.has_message());
    }

    // The owner: a big file copied and never pasted must cost nothing.
    #[test]
    fn copied_files_cross_only_when_pasted() {
        let from = tempfile::tempdir().unwrap();
        let (paths, big) = some_files(from.path());
        let (mut pc, mut mac) = (side(), side());
        pc.board.copy(Some(Found::Files(paths)));
        assert_eq!(deliver(&mut pc, &mut mac), 1, "only the offer");
        assert_eq!(mac.board.offers(), Some(Kind::Files(3)));
        assert_eq!(landed(&mac), 0);
        assert_eq!(deliver(&mut mac, &mut pc), 0, "the offer is not sent back");

        let paste = mac.board.paste();
        wake(&mut mac);
        assert_eq!(deliver(&mut mac, &mut pc), 1, "asked for");
        assert_eq!(deliver(&mut pc, &mut mac), 5, "the start, three pieces and one");
        let pasted = paste.join().unwrap().expect("pasted");
        assert_eq!(std::fs::read(&pasted[0]).unwrap(), big);
        assert_eq!(std::fs::read(&pasted[1]).unwrap(), b"");
        assert_eq!(std::fs::read_to_string(&pasted[2]).unwrap(), "hi");
        assert_eq!(pasted[2].file_name().unwrap(), "note.txt");
        // Pasted again: already here.
        assert_eq!(mac.board.paste().join().unwrap(), Some(pasted));
        assert_eq!(deliver(&mut mac, &mut pc), 0);
    }

    // The owner: only the latest copy is kept.
    #[test]
    fn a_new_offer_deletes_what_the_last_paste_left() {
        let from = tempfile::tempdir().unwrap();
        let (paths, _) = some_files(from.path());
        let (mut pc, mut mac) = (side(), side());
        pc.board.copy(Some(Found::Files(paths.clone())));
        deliver(&mut pc, &mut mac);
        let paste = mac.board.paste();
        wake(&mut mac);
        deliver(&mut mac, &mut pc);
        deliver(&mut pc, &mut mac);
        paste.join().unwrap().unwrap();
        assert_eq!(landed(&mac), 1);
        pc.board.copy(Some(Found::Files(paths[2..].to_vec())));
        deliver(&mut pc, &mut mac);
        assert_eq!(landed(&mac), 0);
        assert_eq!(mac.board.offers(), Some(Kind::Files(1)));
    }

    #[test]
    fn a_paste_fails_at_once_when_the_other_computer_goes() {
        let from = tempfile::tempdir().unwrap();
        let (paths, _) = some_files(from.path());
        let (mut pc, mut mac) = (side(), side());
        pc.board.copy(Some(Found::Files(paths)));
        deliver(&mut pc, &mut mac);
        let paste = mac.board.paste();
        wake(&mut mac);
        let began = Instant::now();
        mac.link.peer_gone();
        assert_eq!(paste.join().unwrap(), None);
        assert!(began.elapsed() < Duration::from_secs(2));
        assert_eq!(mac.board.offers(), None, "nothing left to paste");
    }

    #[test]
    fn a_file_gone_since_it_was_copied_fails_the_paste() {
        let from = tempfile::tempdir().unwrap();
        let (paths, _) = some_files(from.path());
        let (mut pc, mut mac) = (side(), side());
        pc.board.copy(Some(Found::Files(paths.clone())));
        deliver(&mut pc, &mut mac);
        std::fs::remove_file(&paths[0]).unwrap();
        let paste = mac.board.paste();
        wake(&mut mac);
        deliver(&mut mac, &mut pc);
        deliver(&mut pc, &mut mac);
        assert_eq!(paste.join().unwrap(), None);
    }

    #[test]
    fn a_paste_with_nothing_arriving_gives_up_and_can_be_tried_again() {
        let (ask, mut asked) = mpsc::unbounded_channel();
        let pull = Pull { id: 4, ask, state: Mutex::new(State::Offered), changed: Condvar::new() };
        for _ in 0..2 {
            assert_eq!(pull.fetch(Duration::from_millis(30)), None);
            assert_eq!(asked.try_recv(), Ok(4));
        }
    }

    // A folder copied after a file: pasting must not bring the old file.
    #[test]
    fn copying_what_cannot_cross_takes_the_last_offer_back() {
        let from = tempfile::tempdir().unwrap();
        let (paths, _) = some_files(from.path());
        let (mut pc, mut mac) = (side(), side());
        pc.board.copy(Some(Found::Files(paths)));
        deliver(&mut pc, &mut mac);
        pc.board.copy(Some(Found::Files(vec![from.path().to_path_buf()])));
        deliver(&mut pc, &mut mac);
        assert_eq!(mac.board.offers(), None);
    }

    #[test]
    fn an_image_is_offered_unread() {
        let (mut pc, mut mac) = (side(), side());
        pc.board.copy(Some(Found::Image));
        assert_eq!(deliver(&mut pc, &mut mac), 1);
        assert_eq!(mac.board.offers(), Some(Kind::Image));
    }

    #[test]
    fn a_png_decodes_to_its_pixels() {
        let rgba: Vec<u8> = (0..4 * 3 * 2).map(|i| (i * 11) as u8).collect();
        let mut bytes = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut bytes, 3, 2);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            encoder.write_header().unwrap().write_image_data(&rgba).unwrap();
        }
        assert_eq!(decode_png(&bytes), Some((3, 2, rgba)));
    }
}
