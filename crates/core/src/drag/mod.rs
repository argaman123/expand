//! Dragging files from the PC onto the other computer's screen in the display window.
//!
//! The PC's display window takes the drop (`win`); the share session sends what happens to the
//! drag and the files themselves (`pc`, in the clipboard's piece format); the Mac follows the
//! pointer with a real drag, or puts the files on the Desktop when it cannot (`machine`, `mac`).
//! This file holds the parts every side shares: the messages, what may be dragged, reading the
//! files a piece at a time, and the channels between the windows and the sessions.

pub mod machine;
pub mod pc;

#[cfg(windows)]
pub mod win;

#[cfg(target_os = "macos")]
pub mod mac;

use crate::clipboard::{CHUNK, MAX_FILES_BYTES};
use crate::share::geometry::Area;
use serde::{Deserialize, Serialize};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;

/// What the PC tells the Mac about one drag. Points are fractions (0..1) of the picture, so the
/// Mac places them on its own display whatever size the window is.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum DragMsg {
    /// Files came over the display window: their names and sizes, in order.
    Enter { id: u64, names: Vec<String>, sizes: Vec<u64>, x: f64, y: f64 },
    Move { id: u64, x: f64, y: f64 },
    /// Let go here. The files may still be crossing.
    Drop { id: u64, x: f64, y: f64 },
    /// The drag left the window or was given up: nothing is dropped, the files go.
    Cancel { id: u64 },
    /// One piece of file `file` (base64), in order, as the clipboard sends them.
    Piece { id: u64, file: usize, data: String },
}

impl DragMsg {
    /// What it is, for the sharing log (never the names or the bytes).
    pub fn kind(&self) -> String {
        match self {
            DragMsg::Enter { names, x, y, .. } => format!("enter, {} files at {x:.2},{y:.2}", names.len()),
            DragMsg::Move { .. } => "move".into(),
            DragMsg::Drop { x, y, .. } => format!("drop at {x:.2},{y:.2}"),
            DragMsg::Cancel { .. } => "cancel".into(),
            DragMsg::Piece { file, .. } => format!("piece of file {file}"),
        }
    }

    pub fn id(&self) -> u64 {
        match self {
            DragMsg::Enter { id, .. }
            | DragMsg::Move { id, .. }
            | DragMsg::Drop { id, .. }
            | DragMsg::Cancel { id }
            | DragMsg::Piece { id, .. } => *id,
        }
    }
}

/// Why a drag is not taken.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    Nothing,
    /// Folders do not cross yet.
    Folder,
    Unreadable,
    /// More than the clipboard's limit in all.
    TooLarge,
}

/// The sizes of the files dragged, when they may cross: files only, at least one, and no more
/// than the clipboard's limit in all (a whole disk dragged by accident).
pub fn admit(paths: &[PathBuf]) -> Result<Vec<u64>, Refusal> {
    if paths.is_empty() {
        return Err(Refusal::Nothing);
    }
    let mut sizes = Vec::new();
    for path in paths {
        let meta = std::fs::metadata(path).map_err(|_| Refusal::Unreadable)?;
        if meta.is_dir() {
            return Err(Refusal::Folder);
        }
        if !meta.is_file() {
            return Err(Refusal::Unreadable);
        }
        sizes.push(meta.len());
    }
    if sizes.iter().sum::<u64>() > MAX_FILES_BYTES {
        return Err(Refusal::TooLarge);
    }
    Ok(sizes)
}

/// A file's name as sent: only the name, never where it was.
pub fn name_of(path: &Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "file".to_string())
}

/// The files of one drag, read a piece at a time as the connection has room, so a large file
/// never sits in memory whole and mouse and keyboard keep flowing while it crosses. Sends
/// exactly the sizes announced at the start: a file that changed meanwhile is an error, never a
/// file the Mac waits for forever.
pub struct Feed {
    id: u64,
    files: Vec<PathBuf>,
    sizes: Vec<u64>,
    file: usize,
    sent: u64,
    open: Option<std::fs::File>,
}

impl Feed {
    pub fn new(id: u64, files: Vec<PathBuf>, sizes: Vec<u64>) -> Feed {
        Feed { id, files, sizes, file: 0, sent: 0, open: None }
    }

    pub fn id(&self) -> u64 {
        self.id
    }

    /// The next piece; `None` once everything went.
    pub fn next_piece(&mut self) -> Option<std::io::Result<DragMsg>> {
        // Files already whole (empty ones from the start) are passed over.
        while self.file < self.files.len() && self.sent >= self.sizes[self.file] {
            self.file += 1;
            self.sent = 0;
            self.open = None;
        }
        if self.file >= self.files.len() {
            return None;
        }
        Some(self.read_piece())
    }

    fn read_piece(&mut self) -> std::io::Result<DragMsg> {
        if self.open.is_none() {
            self.open = Some(std::fs::File::open(&self.files[self.file])?);
        }
        let left = self.sizes[self.file] - self.sent;
        let want = left.min(CHUNK as u64) as usize;
        let mut buffer = vec![0u8; want];
        let file = self.open.as_mut().expect("opened above");
        file.read_exact(&mut buffer)?;
        self.sent += want as u64;
        Ok(DragMsg::Piece { id: self.id, file: self.file, data: crate::clipboard::b64(&buffer) })
    }
}

/// Where `(fx, fy)` (fractions of the picture) is on a display, kept on it.
pub fn on_display(display: Area, (fx, fy): (f64, f64)) -> (f64, f64) {
    let (w, h) = (display.right - display.left, display.bottom - display.top);
    let x = (display.left + fx.clamp(0.0, 1.0) * w).min(display.right - 1.0).max(display.left);
    let y = (display.top + fy.clamp(0.0, 1.0) * h).min(display.bottom - 1.0).max(display.top);
    (x, y)
}

/// Where the point `at` is in the `picture`, as fractions, kept inside it (the bars around a
/// picture that does not fill the window count as its nearest edge).
pub fn fraction(picture: Area, at: (f64, f64)) -> (f64, f64) {
    let (w, h) = ((picture.right - picture.left).max(1.0), (picture.bottom - picture.top).max(1.0));
    (((at.0 - picture.left) / w).clamp(0.0, 1.0), ((at.1 - picture.top) / h).clamp(0.0, 1.0))
}

/// A free name for `name` in `folder`, as Finder makes them: "photo.jpg", then "photo 2.jpg",
/// "photo 3.jpg"... `taken` says whether a path is in use.
pub fn unique_in(folder: &Path, name: &str, taken: impl Fn(&Path) -> bool) -> PathBuf {
    let first = folder.join(name);
    if !taken(&first) {
        return first;
    }
    let path = Path::new(name);
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| name.to_string());
    let ext = path.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    (2..)
        .map(|n| folder.join(format!("{stem} {n}{ext}")))
        .find(|p| !taken(p))
        .expect("some number is free")
}

/// Where dragged files land while they cross, one folder per drag. Its own folder: the
/// clipboard's is emptied whenever its sharing starts. Emptied here when the Mac's runner
/// starts.
pub fn drag_folder() -> PathBuf {
    let folder = dirs::cache_dir().unwrap_or_else(std::env::temp_dir).join("expand").join("drag");
    let _ = std::fs::remove_dir_all(&folder);
    let _ = std::fs::create_dir_all(&folder);
    folder
}

/// The drag over the PC's display window, as its drop target last saw it. The share session
/// follows it ([`pc::steps`]).
pub fn pc_drags() -> &'static tokio::sync::watch::Sender<Option<pc::PcDrag>> {
    static DRAGS: OnceLock<tokio::sync::watch::Sender<Option<pc::PcDrag>>> = OnceLock::new();
    DRAGS.get_or_init(|| tokio::sync::watch::channel(None).0)
}

/// Whether the PC is connected to the other computer now: a drop is only taken then.
static LINK_UP: AtomicBool = AtomicBool::new(false);

/// Marks the PC connected while it lives, however the session ends (an abort included).
pub struct LinkUp(());

impl LinkUp {
    pub fn new() -> LinkUp {
        LINK_UP.store(true, Ordering::SeqCst);
        LinkUp(())
    }
}

impl Drop for LinkUp {
    fn drop(&mut self) {
        LINK_UP.store(false, Ordering::SeqCst);
    }
}

pub fn link_up() -> bool {
    LINK_UP.load(Ordering::SeqCst)
}

/// What reaches the Mac's drag runner: the PC's messages, and the helper's answers.
#[derive(Debug, Clone, PartialEq)]
pub enum MacEvent {
    Pc(DragMsg),
    /// The catch window is up at the point.
    Shown(u64),
    /// A real drag began from it.
    Started(u64),
    /// That drag ended; `taken`: something accepted the files.
    Ended { id: u64, taken: bool },
    /// The PC's connection ended (or another replaced it): its drags are over, so no button
    /// stays down and no promise waits for files that will not come.
    PcGone,
}

static MAC_INBOX: OnceLock<tokio::sync::mpsc::UnboundedSender<MacEvent>> = OnceLock::new();

/// Hands an event to the Mac's drag runner; dropped when none runs.
pub fn deliver(event: MacEvent) {
    if let Some(inbox) = MAC_INBOX.get() {
        let _ = inbox.send(event);
    }
}

/// The runner's inbox, made once. `None` when a runner already has it.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn take_inbox() -> Option<tokio::sync::mpsc::UnboundedReceiver<MacEvent>> {
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    MAC_INBOX.set(tx).ok().map(|_| rx)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clipboard::{ClipMsg, Content, Unpacker};

    #[test]
    fn files_are_taken_with_their_sizes() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.txt"), "hello").unwrap();
        std::fs::write(dir.path().join("empty"), "").unwrap();
        let paths = vec![dir.path().join("a.txt"), dir.path().join("empty")];
        assert_eq!(admit(&paths), Ok(vec![5, 0]));
    }

    #[test]
    fn folders_missing_files_and_nothing_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.txt"), "hello").unwrap();
        assert_eq!(admit(&[]), Err(Refusal::Nothing));
        assert_eq!(admit(&[dir.path().join("a.txt"), dir.path().to_path_buf()]), Err(Refusal::Folder));
        assert_eq!(admit(&[dir.path().join("gone")]), Err(Refusal::Unreadable));
    }

    #[test]
    fn more_than_the_clipboards_limit_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let big = std::fs::File::create(dir.path().join("big")).unwrap();
        big.set_len(MAX_FILES_BYTES + 1).unwrap();
        assert_eq!(admit(&[dir.path().join("big")]), Err(Refusal::TooLarge));
        big.set_len(MAX_FILES_BYTES).unwrap();
        assert_eq!(admit(&[dir.path().join("big")]), Ok(vec![MAX_FILES_BYTES]));
    }

    fn pieces(feed: &mut Feed) -> Vec<DragMsg> {
        std::iter::from_fn(|| feed.next_piece()).map(|p| p.unwrap()).collect()
    }

    #[test]
    fn the_files_go_in_pieces_and_rebuild_through_the_clipboards_unpacker() {
        let from = tempfile::tempdir().unwrap();
        let to = tempfile::tempdir().unwrap();
        let big: Vec<u8> = (0..(CHUNK * 2 + 77)).map(|i| (i % 253) as u8).collect();
        std::fs::write(from.path().join("big.bin"), &big).unwrap();
        std::fs::write(from.path().join("empty"), "").unwrap();
        std::fs::write(from.path().join("note.txt"), "hi").unwrap();
        let paths = vec![from.path().join("big.bin"), from.path().join("empty"), from.path().join("note.txt")];
        let sizes = admit(&paths).unwrap();
        let mut feed = Feed::new(9, paths.clone(), sizes.clone());
        let sent = pieces(&mut feed);
        assert_eq!(sent.len(), 4, "three for the big file, none for the empty one, one for the note");
        assert!(feed.next_piece().is_none(), "and nothing after");

        let mut unpacker = Unpacker::new(to.path().to_path_buf());
        let names = paths.iter().map(|p| name_of(p)).collect();
        let mut done = unpacker.feed(ClipMsg::FilesStart { id: 9, names, sizes });
        for piece in sent {
            // Every piece survives the wire inside the share channel's message.
            let wire = serde_json::to_string(&crate::share::wire::ToMac::Drag(piece)).unwrap();
            let crate::share::wire::ToMac::Drag(DragMsg::Piece { id, file, data }) = serde_json::from_str(&wire).unwrap() else {
                panic!("not a piece")
            };
            assert!(crate::clipboard::unb64(&data).unwrap().len() <= CHUNK);
            done = unpacker.feed(ClipMsg::FilePiece { id, file, data });
        }
        let Some(Content::Files(landed)) = done else { panic!("the files never completed") };
        assert_eq!(std::fs::read(&landed[0]).unwrap(), big);
        assert_eq!(std::fs::read(&landed[1]).unwrap(), b"");
        assert_eq!(std::fs::read_to_string(&landed[2]).unwrap(), "hi");
    }

    #[test]
    fn a_file_that_shrank_since_the_drag_began_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a"), "12345").unwrap();
        let mut feed = Feed::new(1, vec![dir.path().join("a")], vec![10]);
        assert!(feed.next_piece().unwrap().is_err());
    }

    #[test]
    fn a_file_that_grew_sends_only_what_was_announced() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a"), "1234567890").unwrap();
        let mut feed = Feed::new(1, vec![dir.path().join("a")], vec![4]);
        let sent = pieces(&mut feed);
        assert_eq!(sent, vec![DragMsg::Piece { id: 1, file: 0, data: crate::clipboard::b64(b"1234") }]);
    }

    #[test]
    fn every_drag_message_survives_the_wire() {
        let all = [
            DragMsg::Enter { id: 1, names: vec!["a b.txt".into(), "שלום.pdf".into()], sizes: vec![3, 0], x: 0.25, y: 1.0 },
            DragMsg::Move { id: 1, x: 0.5, y: 0.125 },
            DragMsg::Drop { id: 1, x: 0.0, y: 0.75 },
            DragMsg::Cancel { id: 2 },
            DragMsg::Piece { id: 3, file: 1, data: "aGk=".into() },
        ];
        for m in all {
            let message = crate::share::wire::ToMac::Drag(m.clone());
            let back: crate::share::wire::ToMac = serde_json::from_str(&serde_json::to_string(&message).unwrap()).unwrap();
            assert_eq!(back, message);
            assert!(m.id() >= 1);
        }
    }

    const PICTURE: Area = Area { left: 100.0, top: 50.0, right: 1100.0, bottom: 550.0 };

    #[test]
    fn a_point_in_the_picture_is_its_fraction_and_one_outside_is_kept_at_the_edge() {
        assert_eq!(fraction(PICTURE, (600.0, 300.0)), (0.5, 0.5));
        assert_eq!(fraction(PICTURE, (100.0, 50.0)), (0.0, 0.0));
        assert_eq!(fraction(PICTURE, (350.0, 425.0)), (0.25, 0.75));
        assert_eq!(fraction(PICTURE, (40.0, 900.0)), (0.0, 1.0), "the bars count as the nearest edge");
    }

    #[test]
    fn a_fraction_lands_on_the_display_and_never_off_it() {
        let display = Area { left: -1920.0, top: 0.0, right: 0.0, bottom: 1080.0 };
        assert_eq!(on_display(display, (0.5, 0.5)), (-960.0, 540.0));
        assert_eq!(on_display(display, (0.0, 0.0)), (-1920.0, 0.0));
        assert_eq!(on_display(display, (1.0, 1.0)), (-1.0, 1079.0), "the last pixel, not the next display");
        assert_eq!(on_display(display, (2.0, -1.0)), (-1.0, 0.0));
    }

    #[test]
    fn a_free_name_is_kept_and_a_taken_one_numbered_as_finder_does() {
        let folder = Path::new("/Users/me/Desktop");
        let taken = |names: &'static [&'static str]| move |p: &Path| names.iter().any(|n| p == folder.join(n));
        assert_eq!(unique_in(folder, "a.txt", taken(&[])), folder.join("a.txt"));
        assert_eq!(unique_in(folder, "a.txt", taken(&["a.txt"])), folder.join("a 2.txt"));
        assert_eq!(unique_in(folder, "a.txt", taken(&["a.txt", "a 2.txt"])), folder.join("a 3.txt"));
        assert_eq!(unique_in(folder, "README", taken(&["README"])), folder.join("README 2"));
        assert_eq!(unique_in(folder, "archive.tar.gz", taken(&["archive.tar.gz"])), folder.join("archive.tar 2.gz"));
    }
}
