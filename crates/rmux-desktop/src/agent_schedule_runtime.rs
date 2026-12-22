//! A scheduled terminal's runtime includes suspend. Civil time is reserved
//! for selecting occurrences, so adjusting the system date cannot shorten
//! or extend an already-running terminal's limit.
use gpui::BackgroundExecutor;
use std::time::Duration;

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn continuous() -> Option<Duration> {
    #[cfg(target_os = "macos")]
    let clock = libc::CLOCK_MONOTONIC_RAW;
    #[cfg(target_os = "linux")]
    let clock = libc::CLOCK_BOOTTIME;
    let mut value = std::mem::MaybeUninit::uninit();
    // SAFETY: clock_gettime fills the entire timespec on success.
    let time = unsafe {
        if libc::clock_gettime(clock, value.as_mut_ptr()) != 0 {
            return None;
        }
        value.assume_init()
    };
    Some(Duration::new(
        time.tv_sec.try_into().ok()?,
        time.tv_nsec.try_into().ok()?,
    ))
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn continuous() -> Option<Duration> {
    None
}

pub(super) fn timer(
    executor: &BackgroundExecutor,
    minutes: u64,
) -> impl Future<Output = ()> + use<> {
    with_clock(executor, Duration::from_secs(minutes * 60), continuous)
}

fn with_clock<C: Fn() -> Option<Duration>>(
    executor: &BackgroundExecutor,
    limit: Duration,
    now: C,
) -> impl Future<Output = ()> + use<C> {
    // Arm immediately, even if the monitor is not polled until after wake.
    // Keep the normal executor timer as a fallback on clock errors.
    let deadline = now().and_then(|start| start.checked_add(limit));
    let timer = executor.timer(limit);
    let worker = executor.clone();
    async move {
        let Some(deadline) = deadline else {
            return timer.await;
        };
        futures_lite::future::race(timer, async move {
            loop {
                // A single failed read should not disable wake checks for
                // the rest of the run. The executor timer is still armed.
                let check_interval = Duration::from_secs(5);
                let remaining = now()
                    .map(|current| deadline.saturating_sub(current))
                    .unwrap_or(check_interval);
                if remaining.is_zero() {
                    return;
                }
                worker.timer(remaining.min(check_interval)).await;
            }
        })
        .await
    }
}

#[cfg(all(test, feature = "ui-tests"))]
mod tests {
    use super::*;
    use std::sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering::SeqCst},
    };

    #[gpui::test]
    fn agent_schedule_sleep_limit(cx: &mut gpui::TestAppContext) {
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        assert!(continuous().unwrap() <= continuous().unwrap());
        let clock = Arc::new(AtomicU64::new(10_000));
        let sample = clock.clone();
        let timer = with_clock(
            &cx.background_executor,
            Duration::from_secs(900),
            move || match sample.load(SeqCst) {
                0 => None,
                n => Some(Duration::from_secs(n)),
            },
        );
        let fired = Arc::new(AtomicBool::new(false));
        let flag = fired.clone();
        cx.background_executor
            .spawn(async move {
                timer.await;
                flag.store(true, SeqCst);
            })
            .detach();
        cx.run_until_parked();
        clock.store(0, SeqCst);
        cx.background_executor.advance_clock(Duration::from_secs(5));
        cx.run_until_parked();
        assert!(!fired.load(SeqCst));
        clock.store(10_899, SeqCst);
        cx.background_executor.advance_clock(Duration::from_secs(5));
        cx.run_until_parked();
        assert!(!fired.load(SeqCst));
        clock.store(10_900, SeqCst);
        cx.background_executor.advance_clock(Duration::from_secs(1));
        cx.run_until_parked();
        assert!(fired.load(SeqCst));
    }
}
