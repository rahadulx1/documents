use std::{
    sync::{Condvar, LazyLock, Mutex, PoisonError},
    time::{Duration, Instant},
};

use anyhow::{Context, Result};
use gpui::FrameRequestSource;
use gpui_util::ResultExt;
use windows::Win32::{
    Foundation::HWND,
    Graphics::Dwm::{DWM_TIMING_INFO, DwmFlush, DwmGetCompositionTimingInfo},
    System::Performance::QueryPerformanceFrequency,
};

static QPC_TICKS_PER_SECOND: LazyLock<u64> = LazyLock::new(|| {
    let mut frequency = 0;
    // On systems that run Windows XP or later, the function will always succeed and
    // will thus never return zero.
    unsafe { QueryPerformanceFrequency(&mut frequency).unwrap() };
    frequency as u64
});

const VSYNC_INTERVAL_THRESHOLD: Duration = Duration::from_millis(1);
const DEFAULT_VSYNC_INTERVAL: Duration = Duration::from_micros(16_666); // ~60Hz

/// Documents: whether any window may want a frame. The vsync thread used to invalidate every window
/// at every refresh of the screen, which cost over 1% of a core while nothing happened. Now it does
/// for a second after the last reason to draw, and a few times a second otherwise: should a reason
/// ever go unreported, the window is at most `IDLE_INTERVAL` late and never stuck.
pub(crate) struct FrameDemand {
    until: Mutex<Option<Instant>>,
    wanted: Condvar,
}

pub(crate) static FRAME_DEMAND: FrameDemand = FrameDemand::new();

/// How often windows are asked for a frame while nothing wants one.
const IDLE_INTERVAL: Duration = Duration::from_millis(250);
/// How long frames go on after the last reason: input keeps presenting for a second.
pub(crate) const FRAMES_AFTER_DEMAND: Duration = Duration::from_millis(1200);
/// A finger resting on the touchpad sends nothing until it moves.
pub(crate) const FRAMES_AFTER_TOUCH: Duration = Duration::from_secs(10);

impl FrameDemand {
    const fn new() -> Self {
        Self {
            until: Mutex::new(None),
            wanted: Condvar::new(),
        }
    }

    /// Ask for frames for this long from now.
    pub(crate) fn wake(&self, lasting: Duration) {
        let now = Instant::now();
        let mut until = self.until.lock().unwrap_or_else(PoisonError::into_inner);
        let idle = until.is_none_or(|until| until <= now);
        *until = (*until).max(Some(now + lasting));
        drop(until);
        if idle {
            self.wanted.notify_all();
        }
    }

    /// Returns at once while frames are wanted, else when they are or after `IDLE_INTERVAL`.
    pub(crate) fn wait(&self) {
        let until = self.until.lock().unwrap_or_else(PoisonError::into_inner);
        let _until = self
            .wanted
            .wait_timeout_while(until, IDLE_INTERVAL, |until| {
                until.is_none_or(|until| until <= Instant::now())
            })
            .unwrap_or_else(PoisonError::into_inner);
    }
}

pub(crate) struct VSyncProvider {
    interval: Duration,
    f: Box<dyn Fn() -> bool>,
}

impl VSyncProvider {
    pub(crate) fn new() -> Self {
        let interval = get_dwm_interval()
            .context("Failed to get DWM interval")
            .log_err()
            .unwrap_or(DEFAULT_VSYNC_INTERVAL);
        let f = Box::new(|| unsafe { DwmFlush().is_ok() });
        Self { interval, f }
    }

    pub(crate) fn wait_for_vsync(&self) -> FrameRequestSource {
        let vsync_start = Instant::now();
        let wait_succeeded = (self.f)();
        let elapsed = vsync_start.elapsed();
        // DwmFlush and DCompositionWaitForCompositorClock returns very early
        // instead of waiting until vblank when the monitor goes to sleep or is
        // unplugged (nothing to present due to desktop occlusion). We use 1ms as
        // a threshold for the duration of the wait functions and fallback to
        // Sleep() if it returns before that. This could happen during normal
        // operation for the first call after the vsync thread becomes non-idle,
        // but it shouldn't happen often.
        if !wait_succeeded || elapsed < VSYNC_INTERVAL_THRESHOLD {
            log::trace!("VSyncProvider::wait_for_vsync() took less time than expected");
            std::thread::sleep(self.interval);
            FrameRequestSource::LocalSchedule
        } else {
            FrameRequestSource::NativeCallback
        }
    }
}

fn get_dwm_interval() -> Result<Duration> {
    let mut timing_info = DWM_TIMING_INFO {
        cbSize: std::mem::size_of::<DWM_TIMING_INFO>() as u32,
        ..Default::default()
    };
    unsafe { DwmGetCompositionTimingInfo(HWND::default(), &mut timing_info) }?;
    let interval = retrieve_duration(timing_info.qpcRefreshPeriod, *QPC_TICKS_PER_SECOND);
    // Check for interval values that are impossibly low. A 29 microsecond
    // interval was seen (from a qpcRefreshPeriod of 60).
    if interval < VSYNC_INTERVAL_THRESHOLD {
        Ok(retrieve_duration(
            timing_info.rateRefresh.uiDenominator as u64,
            timing_info.rateRefresh.uiNumerator as u64,
        ))
    } else {
        Ok(interval)
    }
}

#[inline]
fn retrieve_duration(counts: u64, ticks_per_second: u64) -> Duration {
    let ticks_per_microsecond = ticks_per_second / 1_000_000;
    Duration::from_micros(counts / ticks_per_microsecond)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_are_waited_for_only_while_none_are_wanted() {
        let demand = std::sync::Arc::new(FrameDemand::new());
        let timed = |demand: &FrameDemand| {
            let start = Instant::now();
            demand.wait();
            start.elapsed()
        };
        assert!(timed(&demand) >= IDLE_INTERVAL - Duration::from_millis(20));
        demand.wake(Duration::from_secs(60));
        assert!(timed(&demand) < IDLE_INTERVAL / 2);
        // A shorter wish doesn't cut a longer one short.
        demand.wake(Duration::ZERO);
        assert!(timed(&demand) < IDLE_INTERVAL / 2);
        // One made while the thread waits ends the wait.
        let demand = std::sync::Arc::new(FrameDemand::new());
        let other = demand.clone();
        let waker = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(30));
            other.wake(Duration::from_secs(60));
        });
        assert!(timed(&demand) < IDLE_INTERVAL - Duration::from_millis(50));
        waker.join().unwrap();
    }

    #[test]
    fn successful_compositor_wait_reports_native_callback() {
        let provider = VSyncProvider {
            interval: Duration::ZERO,
            f: Box::new(|| {
                std::thread::sleep(VSYNC_INTERVAL_THRESHOLD * 2);
                true
            }),
        };

        assert_eq!(
            provider.wait_for_vsync(),
            FrameRequestSource::NativeCallback
        );
    }

    #[test]
    fn failed_compositor_wait_reports_local_schedule_even_after_threshold() {
        let provider = VSyncProvider {
            interval: Duration::ZERO,
            f: Box::new(|| {
                std::thread::sleep(VSYNC_INTERVAL_THRESHOLD * 2);
                false
            }),
        };

        assert_eq!(provider.wait_for_vsync(), FrameRequestSource::LocalSchedule);
    }
}
