//! Dev probe: offers a file (or, with `image`, the PNG given) on this computer's clipboard
//! without its contents, and tells who asks for it when. For the file, what is on the clipboard is
//! lost: copy something again after.
//!
//! `lazy_clip_probe <seconds> <folder> [image <png>]`

fn main() {
    use expand_core::clipboard::lazy::{offer, withdraw, Kind};
    use std::time::{Duration, Instant};
    let args: Vec<String> = std::env::args().collect();
    let (secs, folder): (u64, _) = (args[1].parse().unwrap(), std::path::PathBuf::from(&args[2]));
    let image = args.get(4).map(std::path::PathBuf::from);
    let start = Instant::now();
    let fetched = std::sync::atomic::AtomicBool::new(false);
    let kind = if image.is_some() { Kind::Image } else { Kind::Files(1) };
    offer(
        kind,
        std::sync::Arc::new(move || {
            let at = start.elapsed().as_secs_f64();
            println!("{at:.2} s: asked for by {}", reader());
            if !fetched.swap(true, std::sync::atomic::Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(1500));
            }
            let file = image.clone().unwrap_or_else(|| folder.join("made on paste.txt"));
            if image.is_none() {
                std::fs::write(&file, "made on paste").unwrap();
            }
            Some(vec![file])
        }),
    );
    #[cfg(target_os = "macos")]
    core_foundation::runloop::CFRunLoop::run_in_mode(unsafe { core_foundation::runloop::kCFRunLoopDefaultMode }, Duration::from_secs(secs), false);
    #[cfg(not(target_os = "macos"))]
    std::thread::sleep(Duration::from_secs(secs));
    withdraw();
    std::thread::sleep(Duration::from_millis(300));
    println!("{:.2} s: withdrawn", start.elapsed().as_secs_f64());
}

/// The program that has the clipboard open.
#[cfg(windows)]
fn reader() -> String {
    let window = unsafe { windows::Win32::System::DataExchange::GetOpenClipboardWindow() };
    match window {
        Ok(w) => format!("process {}", expand_core::winwindow::process_of_window(w.0 as isize)),
        Err(_) => "a program with no window".to_string(),
    }
}
#[cfg(not(windows))]
fn reader() -> &'static str {
    "a program"
}
