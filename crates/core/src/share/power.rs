//! The Mac's sleep, as sharing sees it. The owner (2026-11-29): "the Mac should drop the
//! connection when it goes to sleep… I don't want the Mac to lose power because something that's
//! not used is still running in the background." A MacBook asleep with its lid closed wakes for
//! about 10 s every few minutes (a dark wake: the network, never the screen); the PC got in each
//! time and lost the Mac again as it slept.
//!
//! So: as the Mac is about to sleep, sharing lets the PC go with a goodbye that says so
//! (`ToPc::Asleep`) and lets nobody in, through every dark wake, until the Mac wakes fully. Then
//! it asks the PC that was connected to come back.
//!
//! What counts as a full wake: after the system has powered on, one of the Mac's own displays
//! (not Expand's virtual one) is awake, or someone used its keyboard, mouse or trackpad since.
//! A dark wake keeps every display asleep and has nobody at the keys. Checked once a second from
//! the moment the system powers on until it sleeps again, and on every check of the sharing
//! server, so a display that lights a moment after the power-on is never missed.
//!
//! The decisions live here, on every OS, so they are tested; macOS feeds them (`iokit`).

use std::sync::{Condvar, LazyLock, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tokio::sync::watch;

/// What sharing must do about the Mac's sleep.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Power {
    Awake,
    /// About to sleep, asleep, or in a dark wake: nobody is let in. The number counts the sleeps,
    /// so a goodbye is told for the sleep it was said for.
    Asleep(u64),
}

impl Power {
    pub fn is_asleep(self) -> bool {
        matches!(self, Power::Asleep(_))
    }
}

#[derive(Debug, Default)]
struct State {
    sleeps: u64,
    /// The listeners that must let go before the Mac sleeps (the sharing server, the app).
    listening: usize,
    /// How many of them let go for the latest sleep.
    let_go: usize,
    /// When the system last powered on while asleep: from then on a full wake is looked for.
    powered_on: Option<Instant>,
}

/// The Mac's sleep and wake, shared by whoever must act on them.
pub struct Rest {
    power: watch::Sender<Power>,
    state: Mutex<State>,
    told: Condvar,
}

impl Default for Rest {
    fn default() -> Self {
        Rest { power: watch::channel(Power::Awake).0, state: Mutex::default(), told: Condvar::new() }
    }
}

/// While held, the Mac waits (a little) for its holder to let go before it sleeps.
pub struct Listening<'a>(&'a Rest);

impl Drop for Listening<'_> {
    fn drop(&mut self) {
        self.0.lock().listening -= 1;
        self.0.told.notify_all();
    }
}

impl Rest {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn subscribe(&self) -> watch::Receiver<Power> {
        self.power.subscribe()
    }

    pub fn now(&self) -> Power {
        *self.power.borrow()
    }

    pub fn is_asleep(&self) -> bool {
        self.now().is_asleep()
    }

    /// Counts the caller among those the Mac waits for before it sleeps; each must call
    /// [`Rest::let_go`] for every sleep it sees.
    pub fn listening(&self) -> Listening<'_> {
        self.lock().listening += 1;
        Listening(self)
    }

    /// The Mac is about to sleep: everyone listening is told, and this waits until they have let
    /// go, at most `within`. True when they all did in time.
    pub fn will_sleep(&self, within: Duration) -> bool {
        let mut state = self.lock();
        state.sleeps += 1;
        state.let_go = 0;
        state.powered_on = None;
        self.power.send_replace(Power::Asleep(state.sleeps));
        let (state, waited) =
            self.told.wait_timeout_while(state, within, |s| s.let_go < s.listening).unwrap_or_else(|e| e.into_inner());
        drop(state);
        !waited.timed_out()
    }

    /// A listener has let go for sleep number `sleep` (a goodbye said, everything released).
    pub fn let_go(&self, sleep: u64) {
        let mut state = self.lock();
        if state.sleeps == sleep {
            state.let_go += 1;
            self.told.notify_all();
        }
    }

    /// The system powered on, in a dark wake or a full one. True when a full wake is now to be
    /// looked for (it was asleep and nobody is looking yet): call [`Rest::look_for_full_wake`].
    pub fn powered_on(&self) -> bool {
        let mut state = self.lock();
        if !self.is_asleep() || state.powered_on.is_some() {
            return false;
        }
        state.powered_on = Some(Instant::now());
        true
    }

    /// Whether the Mac is awake for real now, as `full` says given how long ago the system powered
    /// on (if that is known): if so, everyone is told and true is returned. Changes nothing while
    /// it is awake already.
    pub fn check_wake(&self, full: impl FnOnce(Option<Duration>) -> bool) -> bool {
        let mut state = self.lock();
        if !self.is_asleep() {
            return false;
        }
        if !full(state.powered_on.map(|at| at.elapsed())) {
            return false;
        }
        state.powered_on = None;
        self.power.send_replace(Power::Awake);
        true
    }

    /// Checks for a full wake every `every` until there is one, or the Mac sleeps again. Blocks:
    /// run it on a thread of its own after [`Rest::powered_on`].
    pub fn look_for_full_wake(&self, every: Duration, full: impl Fn(Option<Duration>) -> bool) {
        let sleep = self.lock().sleeps;
        loop {
            let still = {
                let state = self.lock();
                state.sleeps == sleep && state.powered_on.is_some()
            };
            if !still || self.check_wake(&full) {
                return;
            }
            std::thread::sleep(every);
        }
    }
}

/// The Mac's own sleep and wake, for the whole app.
pub fn hub() -> &'static Rest {
    static HUB: LazyLock<Rest> = LazyLock::new(Rest::default);
    &HUB
}

/// Starts following the system's sleep and wake (once; later calls do nothing). Nothing to
/// follow on the PC.
pub fn watch_system() {
    #[cfg(target_os = "macos")]
    iokit::start();
}

/// Looks again for a full wake now (the sharing server's checks, in case the system said
/// nothing). Nothing to look at on the PC.
pub fn recheck(rest: &Rest) {
    #[cfg(target_os = "macos")]
    rest.check_wake(iokit::full_wake);
    #[cfg(not(target_os = "macos"))]
    let _ = rest;
}

#[cfg(target_os = "macos")]
mod iokit {
    //! `IORegisterForSystemPower` on a thread with its own run loop, so waiting for the goodbye
    //! blocks neither the app's main thread nor sharing's.
    use super::hub;
    use core_foundation::base::TCFType;
    use core_foundation::runloop::{kCFRunLoopDefaultMode, CFRunLoop, CFRunLoopSource, CFRunLoopSourceRef};
    use core_graphics::display::CGDisplay;
    use std::ffi::c_void;
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::time::Duration;

    type IoConnect = u32;
    type IoObject = u32;
    type NotificationPort = *mut c_void;
    type InterestCallback = extern "C" fn(refcon: *mut c_void, service: IoObject, message: u32, argument: *mut c_void);

    // `IOMessage.h`: iokit_common_msg(x) is sys_iokit (err_system(0x38) = 0xE0000000) | x.
    const CAN_SYSTEM_SLEEP: u32 = 0xE000_0270;
    const SYSTEM_WILL_SLEEP: u32 = 0xE000_0280;
    const SYSTEM_HAS_POWERED_ON: u32 = 0xE000_0300;

    /// `kCGEventSourceStateHIDSystemState`, and `kCGAnyInputEventType` (~0).
    const HID_SYSTEM_STATE: i32 = 1;
    const ANY_INPUT: u32 = u32::MAX;

    /// How long the PC's goodbye may hold up the sleep.
    const GOODBYE_WITHIN: Duration = Duration::from_secs(2);
    /// How often a full wake is looked for once the system has powered on.
    const WAKE_CHECK: Duration = Duration::from_secs(1);

    #[link(name = "IOKit", kind = "framework")]
    extern "C" {
        fn IORegisterForSystemPower(
            refcon: *mut c_void,
            port: *mut NotificationPort,
            callback: InterestCallback,
            notifier: *mut IoObject,
        ) -> IoConnect;
        fn IOAllowPowerChange(kernel_port: IoConnect, notification_id: isize) -> i32;
        fn IONotificationPortGetRunLoopSource(port: NotificationPort) -> CFRunLoopSourceRef;
    }

    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGEventSourceSecondsSinceLastEventType(state: i32, event_type: u32) -> f64;
    }

    /// The root power domain, to acknowledge sleeps with.
    static ROOT: AtomicU32 = AtomicU32::new(0);

    pub fn start() {
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| {
            let _ = std::thread::Builder::new().name("expand-power".into()).spawn(run);
        });
    }

    fn run() {
        let mut port: NotificationPort = std::ptr::null_mut();
        let mut notifier: IoObject = 0;
        let root = unsafe { IORegisterForSystemPower(std::ptr::null_mut(), &mut port, on_power, &mut notifier) };
        if root == 0 || port.is_null() {
            crate::sharelog::line("power: the system's sleep and wake cannot be followed");
            return;
        }
        ROOT.store(root, Ordering::SeqCst);
        // The port owns its source: taken under the get rule.
        let source = unsafe { CFRunLoopSource::wrap_under_get_rule(IONotificationPortGetRunLoopSource(port)) };
        CFRunLoop::get_current().add_source(&source, unsafe { kCFRunLoopDefaultMode });
        // For as long as the app runs.
        CFRunLoop::run_current();
    }

    extern "C" fn on_power(_refcon: *mut c_void, _service: IoObject, message: u32, argument: *mut c_void) {
        let root = ROOT.load(Ordering::SeqCst);
        match message {
            // Asked whether it may sleep (idle sleep): always yes; nothing changes until it will.
            CAN_SYSTEM_SLEEP => unsafe {
                IOAllowPowerChange(root, argument as isize);
            },
            SYSTEM_WILL_SLEEP => {
                let in_time = hub().will_sleep(GOODBYE_WITHIN);
                crate::sharelog::line(if in_time {
                    "power: going to sleep; the PC was let go"
                } else {
                    "power: going to sleep; letting the PC go took too long"
                });
                unsafe { IOAllowPowerChange(root, argument as isize) };
            }
            SYSTEM_HAS_POWERED_ON => {
                if hub().powered_on() {
                    crate::sharelog::line("power: powered on; nobody is let in until it wakes fully");
                    let _ = std::thread::Builder::new().name("expand-wake".into()).spawn(|| {
                        hub().look_for_full_wake(WAKE_CHECK, full_wake);
                        if !hub().is_asleep() {
                            crate::sharelog::line("power: awake (a display is on, or someone used the Mac)");
                        }
                    });
                }
            }
            _ => {}
        }
    }

    /// A full wake: one of the Mac's own displays is awake (a dark wake keeps them all asleep;
    /// Expand's virtual display does not count), or someone used its keyboard, mouse or trackpad
    /// since the system powered on (`since`, when known).
    pub fn full_wake(since: Option<std::time::Duration>) -> bool {
        let lit = CGDisplay::active_displays()
            .unwrap_or_default()
            .into_iter()
            .map(CGDisplay::new)
            .any(|d| d.vendor_number() != crate::macdisplay::VENDOR_ID && !d.is_asleep());
        let touched = since.is_some_and(|since| {
            let idle = unsafe { CGEventSourceSecondsSinceLastEventType(HID_SYSTEM_STATE, ANY_INPUT) };
            idle < since.as_secs_f64()
        });
        lit || touched
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn going_to_sleep_waits_for_whoever_listens_to_let_go() {
        let rest = Arc::new(Rest::default());
        let mut rx = rest.subscribe();
        let _listening = rest.listening();
        let server = {
            let rest = rest.clone();
            std::thread::spawn(move || {
                // The server sees the sleep, says goodbye, then lets go.
                while !rx.borrow_and_update().is_asleep() {
                    std::thread::sleep(Duration::from_millis(5));
                }
                let Power::Asleep(n) = *rx.borrow() else { unreachable!() };
                std::thread::sleep(Duration::from_millis(50));
                rest.let_go(n);
            })
        };
        let at = Instant::now();
        assert!(rest.will_sleep(Duration::from_secs(5)), "let go in time");
        assert!(at.elapsed() >= Duration::from_millis(40), "waited for the goodbye");
        assert!(rest.is_asleep());
        server.join().unwrap();
    }

    #[test]
    fn nobody_listening_means_sleeping_at_once_and_a_slow_listener_is_not_waited_for_long() {
        let rest = Rest::default();
        let at = Instant::now();
        assert!(rest.will_sleep(Duration::from_secs(5)));
        assert!(at.elapsed() < Duration::from_secs(1));
        let _listening = rest.listening();
        let at = Instant::now();
        assert!(!rest.will_sleep(Duration::from_millis(100)), "nobody let go");
        assert!(at.elapsed() < Duration::from_secs(2));
        // A goodbye said for an older sleep does not count for this one.
        let Power::Asleep(n) = rest.now() else { panic!() };
        rest.let_go(n - 1);
        assert!(!rest.will_sleep(Duration::from_millis(50)));
    }

    #[test]
    fn a_dark_wake_is_still_asleep() {
        let rest = Rest::default();
        rest.will_sleep(Duration::ZERO);
        assert!(rest.powered_on(), "a full wake is looked for");
        assert!(!rest.powered_on(), "once");
        // Displays asleep, nobody at the keys.
        assert!(!rest.check_wake(|_| false));
        assert!(rest.is_asleep());
        // It sleeps again: the looking stops.
        rest.will_sleep(Duration::ZERO);
        let at = Instant::now();
        rest.look_for_full_wake(Duration::from_millis(5), |_| false);
        assert!(at.elapsed() < Duration::from_secs(1), "nothing to look for once asleep again");
        assert!(rest.is_asleep());
    }

    #[test]
    fn a_full_wake_wakes_sharing_and_says_how_long_ago_the_system_powered_on() {
        let rest = Arc::new(Rest::default());
        let mut rx = rest.subscribe();
        rest.will_sleep(Duration::ZERO);
        assert!(rx.borrow_and_update().is_asleep());
        assert!(rest.powered_on());
        // The display lights a moment after the power-on.
        let lit_after = Instant::now() + Duration::from_millis(60);
        let looking = {
            let rest = rest.clone();
            std::thread::spawn(move || {
                rest.look_for_full_wake(Duration::from_millis(10), |since| {
                    assert!(since.is_some(), "the power-on time is known");
                    Instant::now() >= lit_after
                })
            })
        };
        looking.join().unwrap();
        assert!(!rest.is_asleep());
        assert!(rx.has_changed().unwrap());
        assert_eq!(*rx.borrow_and_update(), Power::Awake);
        // Awake already: nothing more happens.
        assert!(!rest.check_wake(|_| true));
        assert!(!rest.powered_on());
    }

    #[test]
    fn a_wake_the_system_did_not_announce_is_found_by_a_later_check() {
        let rest = Rest::default();
        rest.will_sleep(Duration::ZERO);
        assert!(rest.check_wake(|since| since.is_none()));
        assert!(!rest.is_asleep());
    }
}
