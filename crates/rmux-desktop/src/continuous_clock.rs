//! Elapsed time including system suspend. Never persist these readings.
use std::time::Duration;

#[cfg(any(target_os = "macos", target_os = "linux"))]
pub(crate) fn continuous() -> Option<Duration> {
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
pub(crate) fn continuous() -> Option<Duration> {
    None
}
