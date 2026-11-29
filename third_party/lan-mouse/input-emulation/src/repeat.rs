//! Key repeat for a backend whose injected key presses do not repeat by themselves (macOS):
//! a held key is pressed again and again until it is let go of.
//!
//! Expand's fix (2026-11-29): the macOS backend stopped its repeat with `Notify::notify_waiters`,
//! which only wakes a waiter that already exists. A key pressed and let go of in one burst (fast
//! typing, or the release that follows a lost connection) spawned the repeat and stopped it
//! before the repeat task had run once: the stop was missed, the key repeated for ever, and the
//! stop itself waited for ever on the task, freezing everything behind it (the sharing loop:
//! no more answers to the PC, no more key releases). Here the stop is a oneshot, which keeps
//! the signal for a task that has not run yet, and dropping the repeat stops it too. Kept apart
//! from the macOS code so it is tested on every platform.

use std::time::Duration;
use tokio::sync::oneshot;
use tokio::task::JoinHandle;

#[derive(Default)]
pub(crate) struct KeyRepeat {
    running: Option<(oneshot::Sender<()>, JoinHandle<()>)>,
}

impl KeyRepeat {
    /// Repeats `post(true)` after `delay` and every `interval` after that, until
    /// [`KeyRepeat::stop`] (or the repeat is dropped); then `post(false)` once (the key's
    /// release), whether or not it repeated. Runs on the current `LocalSet`. Not async, so a
    /// `post` that is not `Send` never lives across an await of the caller's; call `stop` first
    /// (a repeat still running is told to stop, without waiting for its release).
    pub(crate) fn begin(&mut self, delay: Duration, interval: Duration, mut post: impl FnMut(bool) + 'static) {
        if let Some((stop, _)) = self.running.take() {
            let _ = stop.send(());
        }
        let (stop, mut stopped) = oneshot::channel::<()>();
        let task = tokio::task::spawn_local(async move {
            // A dropped sender counts as a stop as well.
            let early = tokio::select! {
                _ = tokio::time::sleep(delay) => false,
                _ = &mut stopped => true,
            };
            if !early {
                loop {
                    post(true);
                    tokio::select! {
                        _ = tokio::time::sleep(interval) => {}
                        _ = &mut stopped => break,
                    }
                }
            }
            post(false);
        });
        self.running = Some((stop, task));
    }

    /// Stops the repeat and waits until its release went out. Nothing happens without one.
    pub(crate) async fn stop(&mut self) {
        if let Some((stop, task)) = self.running.take() {
            let _ = stop.send(());
            let _ = task.await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    const DELAY: Duration = Duration::from_millis(500);
    const INTERVAL: Duration = Duration::from_millis(32);

    fn recorder() -> (Rc<RefCell<Vec<bool>>>, impl FnMut(bool) + 'static) {
        let log = Rc::new(RefCell::new(Vec::new()));
        let into = log.clone();
        (log, move |down| into.borrow_mut().push(down))
    }

    async fn within<T>(what: &str, f: impl std::future::Future<Output = T>) -> T {
        tokio::time::timeout(Duration::from_secs(5), f).await.unwrap_or_else(|_| panic!("{what} never finished"))
    }

    // The 2026-11-29 hang: a press and its release in one go, before the repeat ever ran.
    #[tokio::test]
    async fn a_key_let_go_of_before_its_repeat_ran_is_released_and_never_repeats() {
        tokio::task::LocalSet::new()
            .run_until(async {
                let (log, post) = recorder();
                let mut repeat = KeyRepeat::default();
                repeat.begin(DELAY, INTERVAL, post);
                within("the stop", repeat.stop()).await;
                assert_eq!(*log.borrow(), vec![false], "released once, never pressed again");
                tokio::time::sleep(DELAY + INTERVAL * 4).await;
                assert_eq!(*log.borrow(), vec![false], "and it stays that way");
            })
            .await;
    }

    #[tokio::test]
    async fn a_second_key_pressed_at_once_stops_the_first_ones_repeat() {
        tokio::task::LocalSet::new()
            .run_until(async {
                let (first, post) = recorder();
                let mut repeat = KeyRepeat::default();
                repeat.begin(DELAY, INTERVAL, post);
                let (second, post) = recorder();
                within("the first stop", repeat.stop()).await;
                repeat.begin(DELAY, INTERVAL, post);
                assert_eq!(*first.borrow(), vec![false]);
                within("the stop", repeat.stop()).await;
                assert_eq!(*second.borrow(), vec![false]);
            })
            .await;
    }

    #[tokio::test]
    async fn a_new_repeat_begun_without_a_stop_still_ends_the_old_one() {
        tokio::task::LocalSet::new()
            .run_until(async {
                let (first, post) = recorder();
                let mut repeat = KeyRepeat::default();
                repeat.begin(Duration::from_millis(10), Duration::from_millis(5), post);
                tokio::time::sleep(Duration::from_millis(40)).await;
                let (_second, post) = recorder();
                repeat.begin(DELAY, INTERVAL, post);
                tokio::time::sleep(Duration::from_millis(20)).await;
                let ended = first.borrow().len();
                assert_eq!(first.borrow().last(), Some(&false));
                tokio::time::sleep(Duration::from_millis(50)).await;
                assert_eq!(first.borrow().len(), ended);
                within("the stop", repeat.stop()).await;
            })
            .await;
    }

    #[tokio::test]
    async fn a_held_key_repeats_until_let_go_of() {
        tokio::task::LocalSet::new()
            .run_until(async {
                let (log, post) = recorder();
                let mut repeat = KeyRepeat::default();
                repeat.begin(Duration::from_millis(50), Duration::from_millis(10), post);
                tokio::time::sleep(Duration::from_millis(200)).await;
                within("the stop", repeat.stop()).await;
                let log = log.borrow().clone();
                assert!(log.len() >= 4, "{log:?}");
                assert_eq!(log.last(), Some(&false));
                assert!(log[..log.len() - 1].iter().all(|down| *down), "{log:?}");
            })
            .await;
    }

    #[tokio::test]
    async fn dropping_the_repeat_stops_it() {
        tokio::task::LocalSet::new()
            .run_until(async {
                let (log, post) = recorder();
                let mut repeat = KeyRepeat::default();
                repeat.begin(Duration::from_millis(20), Duration::from_millis(10), post);
                tokio::time::sleep(Duration::from_millis(60)).await;
                drop(repeat);
                tokio::time::sleep(Duration::from_millis(30)).await;
                let after = log.borrow().len();
                assert_eq!(log.borrow().last(), Some(&false));
                tokio::time::sleep(Duration::from_millis(100)).await;
                assert_eq!(log.borrow().len(), after, "nothing more once dropped");
            })
            .await;
    }

    // Why: the stop the macOS backend used (as it was), on a repeat that had not run yet. The
    // stop is missed, the key repeats, and waiting for the task never ends.
    #[tokio::test]
    async fn the_old_stop_was_missed_by_a_repeat_that_had_not_run_yet() {
        tokio::task::LocalSet::new()
            .run_until(async {
                let notify = std::sync::Arc::new(tokio::sync::Notify::new());
                let (log, mut post) = recorder();
                let waiter = notify.clone();
                let task = tokio::task::spawn_local(async move {
                    tokio::select! {
                        _ = tokio::time::sleep(Duration::from_millis(20)) => {}
                        _ = waiter.notified() => return,
                    }
                    loop {
                        post(true);
                        tokio::select! {
                            _ = tokio::time::sleep(Duration::from_millis(5)) => {}
                            _ = waiter.notified() => break,
                        }
                    }
                });
                notify.notify_waiters();
                assert!(tokio::time::timeout(Duration::from_millis(300), task).await.is_err(), "the old stop hangs");
                assert!(log.borrow().len() > 10, "and the key repeats meanwhile");
            })
            .await;
    }

    #[tokio::test]
    async fn stopping_without_a_repeat_does_nothing() {
        within("the stop", KeyRepeat::default().stop()).await;
    }
}
