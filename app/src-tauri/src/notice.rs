//! The calm notice over the display (PC only): a small pill in the stream's bottom-right corner
//! while the connection to the Mac is slow, in place of Moonlight's big red warning ("Slow
//! connection to PC / Reduce your bitrate"), which is off (`moonlight::quiet_connection_warnings`;
//! the owner: "make it look less scary").
//!
//! A see-through window of its own, owned by the display window (always just above it, never above
//! another app), that never takes the pointer or the keyboard. It follows the stream: at every
//! placing of the bar (`display::keep_watch`) and at every move or resize of the display window.
//! The pill fades in and out in the page (`notice-slow`); the window shows only meanwhile.

#[cfg(windows)]
pub use imp::*;

#[cfg(windows)]
mod imp {
    use expand_core::share::geometry::Area;
    use expand_core::winwindow;
    use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU64, Ordering};
    use std::time::Duration;
    use tauri::{AppHandle, Emitter, Manager};

    pub const LABEL: &str = "notice";

    /// The window, in logical pixels: the pill and room for its shadow (the page puts the pill in
    /// its bottom-right corner, 8 px in).
    const SIZE: (f64, f64) = (240.0, 64.0);
    /// From the stream's bottom-right corner to the window's (logical): the pill sits 16 px in.
    const INSET: f64 = 8.0;
    /// How long the connection must be fine before the notice goes: a short recovery between two
    /// slow moments doesn't make it flicker.
    const HOLD: Duration = Duration::from_secs(2);
    /// The page's fade-out (notice.css), before the window hides.
    const FADE: Duration = Duration::from_millis(320);

    static WINDOW: AtomicIsize = AtomicIsize::new(0);
    /// The last status the viewer logged.
    static SLOW: AtomicBool = AtomicBool::new(false);
    /// Whether the notice is wanted: from a slow status until [`HOLD`] and [`FADE`] after it is
    /// fine again.
    static WANTED: AtomicBool = AtomicBool::new(false);
    /// Whether the page was last told to show the pill.
    static PILL: AtomicBool = AtomicBool::new(false);
    /// Counts status changes: a hide waiting out [`HOLD`] gives up after another.
    static CHANGES: AtomicU64 = AtomicU64::new(0);

    /// Makes the notice window, hidden, owned by the display window. On the main thread (in
    /// setup), after the display window.
    pub fn create(app: &AppHandle) -> tauri::Result<()> {
        let display = app.get_webview_window(crate::display::LABEL).ok_or(tauri::Error::WindowNotFound)?;
        let notice = tauri::WebviewWindowBuilder::new(app, LABEL, tauri::WebviewUrl::App("notice.html".into()))
            .title("Expand notice")
            .owner(&display)?
            .decorations(false)
            .transparent(true)
            .skip_taskbar(true)
            .resizable(false)
            .shadow(false)
            .focusable(false)
            .focused(false)
            .visible(false)
            .inner_size(SIZE.0, SIZE.1)
            .build()?;
        // Clicks go through it, to the Mac's display under it.
        notice.set_ignore_cursor_events(true)?;
        let handle = notice.hwnd()?.0 as isize;
        WINDOW.store(handle, Ordering::Relaxed);
        // No show or hide animation, corners or border line: only what the page draws shows.
        winwindow::plain_overlay(handle);
        Ok(())
    }

    fn window() -> Option<isize> {
        Some(WINDOW.load(Ordering::Relaxed)).filter(|w| winwindow::is_window(*w))
    }

    /// The connection got slow, or fine again. From any thread.
    pub fn set_slow(app: &AppHandle, slow: bool) {
        if SLOW.swap(slow, Ordering::Relaxed) == slow {
            return;
        }
        let change = CHANGES.fetch_add(1, Ordering::Relaxed) + 1;
        if slow {
            WANTED.store(true, Ordering::Relaxed);
            let handle = app.clone();
            let _ = app.run_on_main_thread(move || place(&handle));
            return;
        }
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(HOLD).await;
            if CHANGES.load(Ordering::Relaxed) != change {
                return;
            }
            if PILL.swap(false, Ordering::Relaxed) {
                let _ = app.emit_to(LABEL, "notice-slow", false);
                tokio::time::sleep(FADE).await;
                if CHANGES.load(Ordering::Relaxed) != change {
                    return;
                }
            }
            WANTED.store(false, Ordering::Relaxed);
            let handle = app.clone();
            let _ = app.run_on_main_thread(move || place(&handle));
        });
    }

    /// Where the notice window goes over the `stream` (its rect on screen) at `scale`: its bottom-
    /// right corner [`INSET`] inside the stream's.
    fn notice_rect(stream: Area, scale: f64) -> Area {
        let (w, h, inset) = ((SIZE.0 * scale).round(), (SIZE.1 * scale).round(), (INSET * scale).round());
        let (right, bottom) = (stream.right - inset, stream.bottom - inset);
        Area { left: right - w, top: bottom - h, right, bottom }
    }

    /// Shows the notice over the stream while it is wanted and the stream shows in the display
    /// window, or hides it. Main thread.
    pub fn place(app: &AppHandle) {
        let Some(notice) = window() else { return };
        let over = if WANTED.load(Ordering::Relaxed) { crate::display::stream_rect() } else { None };
        let Some((stream, scale)) = over else {
            if winwindow::is_visible(notice) {
                winwindow::hide(notice);
                expand_core::trace::line(|| "notice hidden".into());
            }
            // Shown again, it starts from nothing (the page keeps the pill otherwise).
            if PILL.swap(false, Ordering::Relaxed) {
                let _ = app.emit_to(LABEL, "notice-slow", false);
            }
            return;
        };
        let rect = notice_rect(stream, scale);
        if winwindow::window_rect(notice) != Some(rect) {
            winwindow::place_window(notice, rect);
        }
        if !winwindow::is_visible(notice) {
            winwindow::show_without_focus(notice);
            expand_core::trace::line(|| format!("notice shown at {rect:?}"));
        }
        if !PILL.swap(true, Ordering::Relaxed) {
            let _ = app.emit_to(LABEL, "notice-slow", true);
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn the_notice_sits_in_the_streams_bottom_right_corner() {
            let stream = Area { left: 1920.0, top: 40.0, right: 3840.0, bottom: 1080.0 };
            assert_eq!(notice_rect(stream, 1.0), Area { left: 3592.0, top: 1008.0, right: 3832.0, bottom: 1072.0 });
            assert_eq!(notice_rect(stream, 1.5), Area { left: 3468.0, top: 972.0, right: 3828.0, bottom: 1068.0 });
        }
    }
}
