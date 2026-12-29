//! Where the sound comes from. All sources look the same to the rest of the program: pieces of mono sound
//! that say when they were made.

pub mod bell;
pub mod device;
pub mod play;
pub mod shackpatch;
pub mod wav;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::SyncSender;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use ::shackpatch::resample::Resampler;

use crate::decoder::RATE;
use crate::time::Ms;

pub enum Said {
    /// Mono sound between -1 and 1, of which the last sample was made at `end`.
    Sound { samples: Vec<f32>, rate: u32, end: Ms },
    /// The sound does not come. The text says why, for the user.
    Trouble(String),
    /// A recording is over.
    End,
}

/// Where a source puts what it hears.
#[derive(Clone)]
pub struct Outlet {
    pub to: SyncSender<Said>,
    pub stop: Arc<AtomicBool>,
}

impl Outlet {
    /// Waits if the rest of the program is behind. False when the source has to stop.
    pub fn say(&self, s: Said) -> bool {
        !self.stopped() && self.to.send(s).is_ok()
    }

    pub fn stopped(&self) -> bool {
        self.stop.load(Relaxed)
    }
}

pub trait Source: Send + 'static {
    /// Runs on a thread of its own until the outlet says stop.
    fn run(self: Box<Self>, out: Outlet);
}

/// A source at work. Stops when dropped.
pub struct Running {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Running {
    pub fn new(work: impl FnOnce(Arc<AtomicBool>) + Send + 'static) -> Running {
        let stop = Arc::new(AtomicBool::new(false));
        let theirs = stop.clone();
        Running { stop, thread: Some(std::thread::spawn(move || work(theirs))) }
    }

    /// Stops it, and waits a moment for it to finish.
    pub fn end(mut self) {
        self.stop.store(true, Relaxed);
        let limit = Instant::now() + Duration::from_millis(500);
        while self.thread.as_ref().is_some_and(|t| !t.is_finished()) && Instant::now() < limit {
            std::thread::sleep(Duration::from_millis(5));
        }
        self.thread.take();
    }
}

pub fn start(source: Box<dyn Source>, to: SyncSender<Said>) -> Running {
    Running::new(move |stop| source.run(Outlet { to, stop }))
}

/// Lets this thread go before others when the PC is busy. For work that is short, and may not be late.
fn hurry() {
    use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_TIME_CRITICAL};
    // SAFETY: the handle always means the thread that asks.
    let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL) };
}

impl Drop for Running {
    fn drop(&mut self) {
        self.stop.store(true, Relaxed);
        // Not joined: it may be waiting for a device, or for room in a channel that this thread empties.
        self.thread.take();
    }
}

/// Brings any sample rate to that of the decoder.
pub struct ToRate {
    from: u32,
    resampler: Resampler,
    waiting: Vec<f32>,
}

impl ToRate {
    pub fn new(from: u32) -> Self {
        ToRate { from, resampler: Resampler::new(from, RATE), waiting: vec![] }
    }

    pub fn from(&self) -> u32 {
        self.from
    }

    pub fn convert(&mut self, samples: Vec<f32>) -> Vec<f32> {
        if self.from == RATE {
            return samples;
        }
        self.waiting.extend(samples);
        let (mut out, mut used) = (vec![], 0);
        while self.resampler.needed() <= self.waiting.len() - used {
            out.push(self.resampler.next(|| {
                used += 1;
                self.waiting[used - 1]
            }));
        }
        self.waiting.drain(..used);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn any_rate_becomes_that_of_the_decoder() {
        for rate in [8000u32, 12_000, 44_100, 48_000, 96_000] {
            let mut c = ToRate::new(rate);
            let sine: Vec<f32> = (0..rate).map(|i| (std::f32::consts::TAU * 1000.0 * i as f32 / rate as f32).sin()).collect();
            let out: Vec<f32> = sine.chunks(441).flat_map(|p| c.convert(p.to_vec())).collect();
            assert!(out.len().abs_diff(RATE as usize) <= 2, "{rate}: {}", out.len());
            let part = &out[2000..11_000];
            let power = part.iter().map(|s| s * s).sum::<f32>() / part.len() as f32;
            assert!((power - 0.5).abs() < 0.01, "{rate}: {power}");
            let ups = part.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count();
            assert!(ups.abs_diff(750) <= 1, "{rate}: {ups}");
        }
    }
}
