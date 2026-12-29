//! How often the screen is drawn. With a graphics card that costs next to nothing, and then the waterfall and the bar of
//! the period move smoothly. Without one, as on a remote desktop, the processor does all the drawing. So the program looks at
//! what one screen costs, and goes slower where that is a lot: once a second when nothing comes in, in step with the clock.

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::time::Duration;

use eframe::egui::Context;
use windows::Win32::Foundation::FILETIME;
use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};

use armchaircopy::engine::Engine;
use armchaircopy::time::Ms;

/// Milliseconds of the processor. Windows counts in steps of 16, and with a graphics card one screen takes less than ten.
const A_LOT: u64 = 40;
const SMOOTH: u64 = 200;
/// At most ten screens a second while there is sound.
const SOUND: u64 = 100;

pub fn ticks(t: FILETIME) -> u64 {
    (t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64
}

/// Since when this process runs, and the processor time it used, both in units of 100 ns.
pub fn process() -> (u64, u64) {
    let [mut began, mut ended, mut kernel, mut user] = [FILETIME::default(); 4];
    // SAFETY: four places to write to, and a handle that always means this process.
    let _ = unsafe { GetProcessTimes(GetCurrentProcess(), &mut began, &mut ended, &mut kernel, &mut user) };
    (ticks(began), ticks(kernel) + ticks(user))
}

#[derive(Default)]
pub struct Pace {
    /// The processor time used until the screen before, unless the decoder was at work then.
    before: Option<u64>,
    costs: VecDeque<u64>,
    /// How long to wait when there is sound.
    sound: Arc<AtomicU64>,
}

impl Pace {
    /// Something came in, and so the screen changes.
    pub fn follow(&self, ctx: &Context, engine: &Engine) {
        let (ctx, sound) = (ctx.clone(), self.sound.clone());
        let _ = engine.on_change.set(Box::new(move || ctx.request_repaint_after(Duration::from_millis(sound.load(Relaxed).max(SOUND)))));
    }

    /// Once for every screen. Gives how long the next one can wait when nothing happens.
    pub fn next(&mut self, now: Ms, decoding: &AtomicBool) -> Duration {
        let used = (!decoding.load(Relaxed)).then(|| process().1 / 10_000);
        if let (Some(used), Some(before)) = (used, self.before) {
            self.costs.push_back(used - before);
            if self.costs.len() > 5 {
                self.costs.pop_front();
            }
        }
        self.before = used;
        let cost = if self.costs.len() < 5 { 0 } else { self.costs.iter().copied().min().unwrap_or(0) };
        let (sound, still) = waits(cost, now);
        self.sound.store(sound, Relaxed);
        Duration::from_millis(still)
    }
}

/// How long the next screen waits when there is sound, and when there is none, if one costs this much.
fn waits(cost: u64, now: Ms) -> (u64, u64) {
    if cost < A_LOT {
        return (SOUND, SMOOTH);
    }
    // At most a quarter of one processor core. And just after the clock moves.
    ((cost * 4).clamp(SOUND, 1000), 1050 - now.rem_euclid(1000) as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slower_only_where_drawing_costs_a_lot() {
        assert_eq!(waits(0, 12_345), (100, 200));
        assert_eq!(waits(16, 12_345), (100, 200));
        assert_eq!(waits(115, 12_345), (460, 705));
        assert_eq!(waits(900, 12_999), (1000, 51));
    }
}
