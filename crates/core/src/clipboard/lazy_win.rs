//! Offers on the Windows clipboard ([`super`]): an OLE data object, as Explorer's own is, on a
//! thread of its own (a paste waits on it while the contents cross, so neither the app's window
//! nor the shared mouse may).

use super::{Fetch, Kind};
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows::core::{implement, w, HRESULT, PCWSTR};
use windows::Win32::Foundation::{
    GlobalFree, BOOL, DV_E_FORMATETC, E_NOTIMPL, E_OUTOFMEMORY, HGLOBAL, LPARAM, OLE_E_ADVISENOTSUPPORTED, S_OK, WPARAM,
};
use windows::Win32::System::Com::{
    IAdviseSink, IDataObject, IDataObject_Impl, IEnumFORMATETC, IEnumSTATDATA, DATADIR_GET, DVASPECT_CONTENT, FORMATETC,
    STGMEDIUM, STGMEDIUM_0, TYMED_HGLOBAL,
};
use windows::Win32::System::DataExchange::{GetClipboardOwner, RegisterClipboardFormatW};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::System::Ole::{OleInitialize, OleSetClipboard, CF_DIB, CF_HDROP};
use windows::Win32::System::Threading::{GetCurrentProcessId, GetCurrentThreadId};
use windows::Win32::UI::Shell::SHCreateStdEnumFmtEtc;
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetMessageW, GetWindowThreadProcessId, PeekMessageW, PostThreadMessageW, TranslateMessage, MSG,
    PM_NOREMOVE, WM_APP,
};

enum Order {
    Offer(Kind, Fetch),
    Withdraw,
}

struct Thread {
    id: u32,
    orders: Mutex<mpsc::Sender<Order>>,
}

fn tell(order: Order) {
    static THREAD: OnceLock<Option<Thread>> = OnceLock::new();
    let thread = THREAD.get_or_init(|| {
        let (tx, rx) = mpsc::channel();
        let (ready_tx, ready) = mpsc::channel();
        std::thread::Builder::new().name("expand-clipboard".into()).spawn(move || serve(rx, ready_tx)).ok()?;
        Some(Thread { id: ready.recv().ok()?, orders: Mutex::new(tx) })
    });
    if let Some(thread) = thread {
        let _ = thread.orders.lock().unwrap().send(order);
        let _ = unsafe { PostThreadMessageW(thread.id, WM_APP, WPARAM(0), LPARAM(0)) };
    }
}

pub fn offer(kind: Kind, fetch: Fetch) {
    tell(Order::Offer(kind, fetch));
}

pub fn withdraw() {
    tell(Order::Withdraw);
}

/// Everything this app puts on the clipboard with an owner window is an offer (the text it puts
/// there has none).
pub fn is_ours(_count: u64) -> bool {
    let mut process = 0;
    unsafe {
        let Ok(owner) = GetClipboardOwner() else { return false };
        GetWindowThreadProcessId(owner, Some(&mut process));
        process == GetCurrentProcessId()
    }
}

fn serve(orders: mpsc::Receiver<Order>, ready: mpsc::Sender<u32>) {
    unsafe {
        let _ = OleInitialize(None);
        let mut msg = MSG::default();
        // Makes the thread's message queue, so nothing posted to it is lost.
        let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
        let _ = ready.send(GetCurrentThreadId());
        let mut current: Option<IDataObject> = None;
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            while let Ok(order) = orders.try_recv() {
                match order {
                    Order::Offer(kind, fetch) => {
                        // Presses before the offer don't count.
                        paste_pressed();
                        let object: IDataObject = Offer { kind, fetch, since: Instant::now() }.into();
                        // Another program can hold the clipboard for a moment.
                        let put = (0..20).any(|n| {
                            if n > 0 {
                                std::thread::sleep(std::time::Duration::from_millis(15));
                            }
                            OleSetClipboard(&object).is_ok()
                        });
                        if !put {
                            crate::sharelog::line("clipboard: an offer could NOT be put on the clipboard".to_string());
                        }
                        current = put.then_some(object);
                    }
                    Order::Withdraw => {
                        if current.take().is_some() {
                            if is_ours(0) {
                                let _ = OleSetClipboard(None);
                            }
                        }
                    }
                }
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

fn registered(name: PCWSTR) -> u16 {
    unsafe { RegisterClipboardFormatW(name) as u16 }
}

fn png_format() -> u16 {
    registered(w!("PNG"))
}

fn drop_effect_format() -> u16 {
    registered(w!("Preferred DropEffect"))
}

/// Clipboard histories and monitors read what is copied at once, which would fetch it: this
/// format's presence tells them (Windows' own included) to leave it alone.
fn unmonitored_format() -> u16 {
    registered(w!("ExcludeClipboardContentFromMonitorProcessing"))
}

/// Some programs read what is copied whatever it says (seen 2026-12-27 on the owner's PC: within
/// 1.1 s of the copy, and never again until a paste). Asked this soon after the offer, with no
/// paste key pressed, it gives nothing; asked again later, it does.
const READERS: Duration = Duration::from_secs(2);

/// Whether V or Insert (Ctrl+V, Shift+Insert) is down, or went down since this was last asked.
fn paste_pressed() -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_INSERT, VK_V};
    // Both are always asked: asking is what forgets a press.
    let [v, insert] = [VK_V, VK_INSERT].map(|key| unsafe { GetAsyncKeyState(key.0 as i32) } != 0);
    v || insert
}

#[implement(IDataObject)]
struct Offer {
    kind: Kind,
    fetch: Fetch,
    since: Instant,
}

impl Offer {
    fn formats(&self) -> Vec<u16> {
        match self.kind {
            Kind::Files(_) => vec![CF_HDROP.0, drop_effect_format(), unmonitored_format()],
            Kind::Image => vec![png_format(), CF_DIB.0, unmonitored_format()],
        }
    }

    fn has(&self, wanted: *const FORMATETC) -> Option<u16> {
        let wanted = unsafe { wanted.as_ref()? };
        let fits = wanted.dwAspect == DVASPECT_CONTENT.0 && wanted.tymed & TYMED_HGLOBAL.0 as u32 != 0;
        self.formats().into_iter().find(|f| fits && *f == wanted.cfFormat)
    }

    fn data(&self, format: u16) -> Option<Vec<u8>> {
        // Pasted as a copy, never moved out of where it landed.
        if format == drop_effect_format() {
            return Some(1u32.to_le_bytes().to_vec());
        }
        if format == unmonitored_format() {
            return Some(vec![0; 4]);
        }
        if self.since.elapsed() < READERS && !paste_pressed() {
            return None;
        }
        let landed = (self.fetch)()?;
        if format == CF_HDROP.0 {
            return Some(hdrop(&landed));
        }
        let png = std::fs::read(landed.first()?).ok()?;
        if format == png_format() {
            return Some(png);
        }
        let (width, height, rgba) = super::super::decode_png(&png)?;
        Some(dib(width, height, &rgba))
    }
}

#[allow(non_snake_case)]
impl IDataObject_Impl for Offer_Impl {
    fn GetData(&self, wanted: *const FORMATETC) -> windows::core::Result<STGMEDIUM> {
        let format = self.has(wanted).ok_or(DV_E_FORMATETC)?;
        let bytes = self.data(format).ok_or(DV_E_FORMATETC)?;
        let memory = global(&bytes).ok_or(E_OUTOFMEMORY)?;
        Ok(STGMEDIUM { tymed: TYMED_HGLOBAL.0 as u32, u: STGMEDIUM_0 { hGlobal: memory }, pUnkForRelease: Default::default() })
    }

    fn GetDataHere(&self, _: *const FORMATETC, _: *mut STGMEDIUM) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn QueryGetData(&self, wanted: *const FORMATETC) -> HRESULT {
        if self.has(wanted).is_some() { S_OK } else { DV_E_FORMATETC }
    }

    fn GetCanonicalFormatEtc(&self, _: *const FORMATETC, _: *mut FORMATETC) -> HRESULT {
        E_NOTIMPL
    }

    fn SetData(&self, _: *const FORMATETC, _: *const STGMEDIUM, _: BOOL) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn EnumFormatEtc(&self, direction: u32) -> windows::core::Result<IEnumFORMATETC> {
        if direction != DATADIR_GET.0 as u32 {
            return Err(E_NOTIMPL.into());
        }
        let formats: Vec<FORMATETC> = self
            .formats()
            .into_iter()
            .map(|cfFormat| FORMATETC {
                cfFormat,
                ptd: std::ptr::null_mut(),
                dwAspect: DVASPECT_CONTENT.0,
                lindex: -1,
                tymed: TYMED_HGLOBAL.0 as u32,
            })
            .collect();
        unsafe { SHCreateStdEnumFmtEtc(&formats) }
    }

    fn DAdvise(&self, _: *const FORMATETC, _: u32, _: Option<&IAdviseSink>) -> windows::core::Result<u32> {
        Err(OLE_E_ADVISENOTSUPPORTED.into())
    }

    fn DUnadvise(&self, _: u32) -> windows::core::Result<()> {
        Err(OLE_E_ADVISENOTSUPPORTED.into())
    }

    fn EnumDAdvise(&self) -> windows::core::Result<IEnumSTATDATA> {
        Err(OLE_E_ADVISENOTSUPPORTED.into())
    }
}

/// `DROPFILES`: where the names start, a point, and whether they are wide.
const DROPFILES: usize = 20;

/// The clipboard's `CF_HDROP` for `paths`: the header, then each path and a NUL, then a NUL.
fn hdrop(paths: &[PathBuf]) -> Vec<u8> {
    let mut data = Vec::with_capacity(DROPFILES + 512);
    data.extend_from_slice(&(DROPFILES as u32).to_le_bytes());
    data.extend_from_slice(&[0; 8]); // pt
    data.extend_from_slice(&0u32.to_le_bytes()); // fNC
    data.extend_from_slice(&1u32.to_le_bytes()); // fWide
    for path in paths {
        let path: &Path = path;
        for unit in path.as_os_str().encode_wide().chain(std::iter::once(0)) {
            data.extend_from_slice(&unit.to_le_bytes());
        }
    }
    data.extend_from_slice(&0u16.to_le_bytes());
    data
}

/// A `CF_DIB`: a 32-bit bitmap, its rows from the bottom up.
fn dib(width: usize, height: usize, rgba: &[u8]) -> Vec<u8> {
    let mut data = Vec::with_capacity(40 + rgba.len());
    data.extend_from_slice(&40u32.to_le_bytes());
    data.extend_from_slice(&(width as i32).to_le_bytes());
    data.extend_from_slice(&(height as i32).to_le_bytes());
    data.extend_from_slice(&1u16.to_le_bytes()); // planes
    data.extend_from_slice(&32u16.to_le_bytes()); // bits
    data.extend_from_slice(&0u32.to_le_bytes()); // BI_RGB
    data.extend_from_slice(&(rgba.len() as u32).to_le_bytes());
    data.extend_from_slice(&[0; 16]);
    for row in rgba.chunks_exact(width.max(1) * 4).rev() {
        for p in row.chunks_exact(4) {
            data.extend_from_slice(&[p[2], p[1], p[0], p[3]]);
        }
    }
    data
}

/// Global memory holding `bytes`, for the clipboard.
fn global(bytes: &[u8]) -> Option<HGLOBAL> {
    unsafe {
        let memory = GlobalAlloc(GMEM_MOVEABLE, bytes.len()).ok()?;
        let at = GlobalLock(memory);
        if at.is_null() {
            let _ = GlobalFree(memory);
            return None;
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), at as *mut u8, bytes.len());
        let _ = GlobalUnlock(memory);
        Some(memory)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_are_laid_out_as_explorer_lays_them_out() {
        let data = hdrop(&[PathBuf::from(r"C:\a.txt"), PathBuf::from("b")]);
        assert_eq!(&data[..4], &20u32.to_le_bytes());
        assert_eq!(&data[16..20], &1u32.to_le_bytes());
        let names: Vec<u16> = data[20..].chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        let expected: Vec<u16> = "C:\\a.txt\0b\0\0".encode_utf16().collect();
        assert_eq!(names, expected);
    }

    #[test]
    fn a_bitmap_is_bgra_from_the_bottom_up() {
        // One column, two rows: red over blue.
        let data = dib(1, 2, &[255, 0, 0, 255, 0, 0, 255, 128]);
        assert_eq!(data.len(), 48);
        assert_eq!(&data[40..], &[255, 0, 0, 128, 0, 0, 255, 255]);
    }
}
