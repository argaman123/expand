//! The display window as a place to drop files (Windows OLE). The stream inside it is
//! Moonlight's window, so the drop is taken by its parent, Expand's own window: OLE looks for a
//! drop target from the window under the pointer up through its parents.
//!
//! Over the rest of the window, its web page, the windows under the pointer are the web view's,
//! some in the web view's own processes, where the window library put a drop target of its own
//! that never reported a drag (live test, 2026-11-26: the drop was refused and nothing came).
//! Ours replaces it on every one of them.
//!
//! Everything here runs on the window's thread (the app's main thread), in the middle of the
//! drag: it only reads the dragged paths and their sizes and publishes what it saw
//! ([`super::pc_drags`]); the share session does the rest.

use super::pc::{PcDrag, PcPhase};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use windows::core::implement;
use windows::Win32::Foundation::{HWND, POINTL};
use windows::Win32::System::Com::{IDataObject, DVASPECT_CONTENT, FORMATETC, TYMED_HGLOBAL};
use windows::Win32::System::Ole::{
    IDropTarget, IDropTarget_Impl, OleInitialize, RegisterDragDrop, ReleaseStgMedium, RevokeDragDrop, CF_HDROP,
    DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_NONE,
};
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};

fn hwnd(window: isize) -> HWND {
    HWND(window as *mut core::ffi::c_void)
}

/// Makes `window` (the display window) take dropped files, over its web page too: one drop
/// target on it and on each of its child windows (the web view's, whatever process they are in),
/// in place of the window library's. Once the web view is made. Main thread.
pub fn accept_drops(window: isize) -> Result<(), String> {
    unsafe {
        // Already done for this thread by the window library; counted, so harmless.
        let _ = OleInitialize(None);
        let target: IDropTarget = DropTarget.into();
        let take = |w: HWND| {
            let _ = RevokeDragDrop(w);
            RegisterDragDrop(w, &target)
        };
        let result = take(hwnd(window)).map_err(|e| format!("the display window does not take drops ({e})"));
        let page = children(hwnd(window)).into_iter().filter(|&w| take(w).is_ok()).count();
        crate::sharelog::line(match &result {
            Ok(()) => format!("drag: the display window takes drops ({page} web view windows too)"),
            Err(e) => format!("drag: {e}"),
        });
        result
    }
}

/// Every window under `parent`.
fn children(parent: HWND) -> Vec<HWND> {
    use windows::Win32::Foundation::{BOOL, LPARAM};
    use windows::Win32::UI::WindowsAndMessaging::EnumChildWindows;
    unsafe extern "system" fn each(w: HWND, found: LPARAM) -> BOOL {
        unsafe { &mut *(found.0 as *mut Vec<HWND>) }.push(w);
        true.into()
    }
    let mut found: Vec<HWND> = Vec::new();
    unsafe {
        let _ = EnumChildWindows(parent, Some(each), LPARAM(&mut found as *mut _ as isize));
    }
    found
}

/// Clears another program's "takes dropped files" flag and drop target on `window` (Moonlight's, inside the
/// display window), so Windows never hands a drag to it the old way instead of to the display
/// window's drop target. Moonlight does nothing with dropped files.
pub fn refuse_file_drops(window: isize) {
    use windows::Win32::UI::WindowsAndMessaging::{GetWindowLongPtrW, SetWindowLongPtrW, GWL_EXSTYLE, WS_EX_ACCEPTFILES};
    unsafe {
        let ex = GetWindowLongPtrW(hwnd(window), GWL_EXSTYLE);
        if ex & WS_EX_ACCEPTFILES.0 as isize != 0 {
            SetWindowLongPtrW(hwnd(window), GWL_EXSTYLE, ex & !(WS_EX_ACCEPTFILES.0 as isize));
        }
        // Moonlight's window also registers a drop target of its own (OLE), which takes every
        // drop and does nothing with it (live test, 2026-11-26). It can only be revoked from
        // Moonlight, but OLE finds a window's target by these two properties: without them it
        // goes on to the parent, the display window.
        use windows::core::w;
        use windows::Win32::UI::WindowsAndMessaging::RemovePropW;
        let _ = RemovePropW(hwnd(window), w!("OleDropTargetInterface"));
        let _ = RemovePropW(hwnd(window), w!("OleDropTargetMarshalHwnd"));
    }
}

/// A new drag's number: different from any earlier one, also across restarts of the app (the
/// Mac keeps a folder per number).
fn next_id() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0);
    ms.wrapping_mul(1000).wrapping_add(n % 1000)
}

/// The drag taken, while it is over the window (by either way in).
static TAKEN: Mutex<Option<PcDrag>> = Mutex::new(None);

/// Files came over the window at `at` (on the screen, physical pixels). Whether they are taken:
/// only while the other computer is there and its picture shows here.
pub fn enter(files: Vec<PathBuf>, at: (f64, f64)) -> bool {
    let showing = super::link_up() && crate::winwindow::viewer_window().is_some();
    let count = files.len();
    let taken = match super::admit(&files) {
        Ok(sizes) if showing => {
            let drag = PcDrag { id: next_id(), files, sizes, at, phase: PcPhase::Over };
            DropTarget::publish(&drag);
            Some(drag)
        }
        _ => None,
    };
    let took = taken.is_some();
    crate::sharelog::line(if took {
        format!("drag: {count} files over the display window")
    } else {
        format!("drag: not taken (connected {}, picture {}, files {count})", super::link_up(), crate::winwindow::viewer_window().is_some())
    });
    *TAKEN.lock().unwrap() = taken;
    took
}

/// The drag moved to `at`. Whether it is still taken.
pub fn over(at: (f64, f64)) -> bool {
    let mut drag = TAKEN.lock().unwrap();
    // The connection went mid-drag: nothing is taken any more.
    if !super::link_up() {
        if let Some(mut gone) = drag.take() {
            gone.phase = PcPhase::Left;
            DropTarget::publish(&gone);
        }
    }
    if let Some(drag) = drag.as_mut() {
        drag.at = at;
        DropTarget::publish(drag);
    }
    drag.is_some()
}

/// The drag left the window, or was given up.
pub fn leave() {
    if let Some(mut drag) = TAKEN.lock().unwrap().take() {
        drag.phase = PcPhase::Left;
        DropTarget::publish(&drag);
    }
}

/// Let go at `at`. Whether it was taken.
pub fn drop(at: (f64, f64)) -> bool {
    let drag = TAKEN.lock().unwrap().take();
    // A drop after the connection went is no drop.
    let drag = drag.filter(|_| super::link_up());
    if let Some(mut drag) = drag.clone() {
        drag.at = at;
        drag.phase = PcPhase::Dropped;
        DropTarget::publish(&drag);
    }
    crate::sharelog::line(if drag.is_some() { "drag: dropped on the display window" } else { "drag: a drop not taken" });
    drag.is_some()
}

#[implement(IDropTarget)]
struct DropTarget;

impl DropTarget {
    /// Publishes the drag for the share session.
    fn publish(drag: &PcDrag) {
        super::pc_drags().send_if_modified(|now| {
            let changed = now.as_ref() != Some(drag);
            if changed {
                *now = Some(drag.clone());
            }
            changed
        });
    }

    /// The source's effects allow a copy: a copy it is.
    unsafe fn copy(effect: *mut DROPEFFECT, taken: bool) {
        if effect.is_null() {
            return;
        }
        *effect = if taken && (*effect).0 & DROPEFFECT_COPY.0 != 0 { DROPEFFECT_COPY } else { DROPEFFECT_NONE };
    }
}

/// The files a drag carries, if it carries files.
fn dragged_files(data: &IDataObject) -> Vec<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    let format = FORMATETC {
        cfFormat: CF_HDROP.0,
        ptd: std::ptr::null_mut(),
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
    };
    let Ok(mut medium) = (unsafe { data.GetData(&format) }) else { return Vec::new() };
    let mut paths = Vec::new();
    unsafe {
        let drop = HDROP(medium.u.hGlobal.0);
        let count = DragQueryFileW(drop, u32::MAX, None);
        for i in 0..count {
            let len = DragQueryFileW(drop, i, None) as usize;
            let mut buffer = vec![0u16; len + 1];
            let got = DragQueryFileW(drop, i, Some(&mut buffer)) as usize;
            paths.push(PathBuf::from(std::ffi::OsString::from_wide(&buffer[..got.min(len)])));
        }
        ReleaseStgMedium(&mut medium);
    }
    paths
}

#[allow(non_snake_case)]
impl IDropTarget_Impl for DropTarget_Impl {
    fn DragEnter(
        &self,
        data: Option<&IDataObject>,
        _keys: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> windows::core::Result<()> {
        let files = data.map(dragged_files).unwrap_or_default();
        let took = enter(files, (pt.x as f64, pt.y as f64));
        unsafe { DropTarget::copy(effect, took) };
        Ok(())
    }

    fn DragOver(&self, _keys: MODIFIERKEYS_FLAGS, pt: &POINTL, effect: *mut DROPEFFECT) -> windows::core::Result<()> {
        let took = over((pt.x as f64, pt.y as f64));
        unsafe { DropTarget::copy(effect, took) };
        Ok(())
    }

    fn DragLeave(&self) -> windows::core::Result<()> {
        leave();
        Ok(())
    }

    fn Drop(
        &self,
        _data: Option<&IDataObject>,
        _keys: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> windows::core::Result<()> {
        let took = drop((pt.x as f64, pt.y as f64));
        unsafe { DropTarget::copy(effect, took) };
        Ok(())
    }
}
