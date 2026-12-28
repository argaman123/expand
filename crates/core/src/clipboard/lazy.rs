//! What was copied on the other computer, offered on this one's clipboard without its contents:
//! they are fetched when something here asks for them, that is, when the user pastes. (The
//! owner: copying must cost nothing, "99% of the times i copy i dont even remember the expand is
//! open in the background".)

use std::path::PathBuf;
use std::sync::Arc;

/// What is offered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Files(usize),
    /// Fetched as one PNG file.
    Image,
}

/// Fetches what was offered and says where it landed; `None` when it can't be had. Blocks, and is
/// called again for each asker (the first call does the work).
pub type Fetch = Arc<dyn Fn() -> Option<Vec<PathBuf>> + Send + Sync>;

#[cfg(windows)]
#[path = "lazy_win.rs"]
mod imp;
#[cfg(target_os = "macos")]
#[path = "lazy_mac.rs"]
mod imp;
#[cfg(not(any(windows, target_os = "macos")))]
mod imp {
    pub fn offer(_kind: super::Kind, _fetch: super::Fetch) {}
    pub fn withdraw() {}
    pub fn is_ours(_count: u64) -> bool {
        false
    }
}

/// `offer(kind, fetch)` puts the offer on the clipboard, in place of what was there.
/// `withdraw()` takes the last offer off again, if it is still there. `is_ours(count)`: whether
/// what is on the clipboard (at change `count`) is an offer of ours: it must not be read, which
/// would fetch it.
pub use imp::{is_ours, offer, withdraw};
#[cfg(target_os = "macos")]
pub(super) use imp::has_image;
