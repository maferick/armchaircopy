//! How far the dial of the radio is off, measured with stations that are exactly on their frequency.
//!
//! The radio is set 1500 Hz below such a station. In upper sideband its carrier is then a tone of 1500 Hz. If the
//! tone is higher or lower, that is how far the radio is off there.

use rustfft::FftPlanner;
use rustfft::num_complex::Complex64;

use crate::decoder::RATE;
use crate::time::Ms;

/// The tone that a radio without any error gives.
pub const TONE_HZ: u64 = 1500;
/// How far from it to look.
const AROUND_HZ: f64 = 400.0;
/// The radio and the sound need some time to get there.
const WAIT_MS: Ms = 2500;
/// Five and a half seconds.
const N: usize = 1 << 16;

/// One station that was measured: what the radio was set to, and what it really received.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    pub station: u64,
    pub set: f64,
    pub really: f64,
}

struct Busy {
    station: u64,
    dial: u64,
    set: f64,
    /// Of a transverter.
    offset: i64,
    from: Option<Ms>,
    sound: Vec<f32>,
}

#[derive(Default)]
pub struct Calibration {
    busy: Option<Busy>,
    pub points: Vec<Point>,
}

impl Calibration {
    pub fn begin(&mut self, station: u64, dial: u64, set: u64, offset: i64) {
        self.busy = Some(Busy { station, dial, set: set as f64, offset, from: None, sound: vec![] });
    }

    pub fn is_busy(&self) -> bool {
        self.busy.is_some()
    }

    pub fn stop(&mut self) {
        self.busy = None;
    }

    /// Takes sound at [`RATE`] that ended at `end`, with what the dial says now. When there is enough of it: whether
    /// the station was there.
    pub fn hear(&mut self, sound: &[f32], end: Ms, dial: u64) -> Option<bool> {
        let b = self.busy.as_mut()?;
        if b.dial != dial {
            self.busy = None;
            return Some(false);
        }
        if end < *b.from.get_or_insert(end + WAIT_MS) {
            return None;
        }
        b.sound.extend(sound);
        if b.sound.len() < N {
            return None;
        }
        let b = self.busy.take()?;
        let Some(tone) = tone(&b.sound[..N]) else { return Some(false) };
        self.points.retain(|p| p.station != b.station);
        self.points.push(Point { station: b.station, set: b.set, really: (b.station as i64 + b.offset) as f64 - tone });
        Some(true)
    }

    /// What to fill in: millionths of the frequency, and the same everywhere.
    pub fn result(&self) -> Option<(f64, f64)> {
        let n = self.points.len() as f64;
        let mean = |f: &dyn Fn(&Point) -> f64| self.points.iter().map(f).sum::<f64>() / n;
        let (x, y) = (mean(&|p| p.really), mean(&|p| p.set - p.really));
        let wide = mean(&|p| (p.really - x).powi(2));
        match () {
            _ if self.points.is_empty() => None,
            // Too close together to tell the two apart. An error of the crystal grows with the frequency.
            _ if wide.sqrt() < 500_000.0 => Some((y / x * 1e6, 0.0)),
            _ => {
                let slope = mean(&|p| (p.really - x) * (p.set - p.really - y)) / wide;
                Some((slope * 1e6, y - slope * x))
            }
        }
    }
}

/// The frequency of a steady tone near 1500 Hz, if it is clearly there.
fn tone(sound: &[f32]) -> Option<f64> {
    let n = sound.len();
    let window = |i: usize| (std::f64::consts::PI * i as f64 / n as f64).sin().powi(2);
    let mut work: Vec<Complex64> = sound.iter().enumerate().map(|(i, s)| Complex64::new(*s as f64 * window(i), 0.0)).collect();
    FftPlanner::new().plan_fft_forward(n).process(&mut work);
    let bin = RATE as f64 / n as f64;
    let at = |hz: f64| (hz / bin) as usize;
    let part = at(TONE_HZ as f64 - AROUND_HZ)..at(TONE_HZ as f64 + AROUND_HZ);
    let mut all: Vec<f64> = work[part.clone()].iter().map(|c| c.norm_sqr()).collect();
    let best = part.max_by(|a, b| work[*a].norm_sqr().total_cmp(&work[*b].norm_sqr()))?;
    let middle = all.len() / 2;
    let usual = *all.select_nth_unstable_by(middle, f64::total_cmp).1;
    // Chance alone gives about 15 times the middle one.
    if work[best].norm_sqr() <= usual * 100.0 + 1e-12 {
        return None;
    }
    // The top of the curve through the three highest.
    let [a, b, c] = [best - 1, best, best + 1].map(|i| (work[i].norm() + 1e-12).ln());
    Some((best as f64 + 0.5 * (a - c) / (a - 2.0 * b + c)) * bin)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    /// What a radio that is off lets hear of a steady station, in noise.
    fn heard(hz: f64) -> Vec<f32> {
        let mut seed = 5u32;
        (0..RATE as usize * 9)
            .map(|i| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let noise = (seed >> 8) as f32 / (1 << 24) as f32 - 0.5;
                noise * 0.1 + (std::f64::consts::TAU * hz * i as f64 / RATE as f64).sin() as f32 * 0.005
            })
            .collect()
    }

    fn measure(c: &mut Calibration, station: u64, tone: f64) -> Option<bool> {
        let dial = station - TONE_HZ;
        c.begin(station, dial, dial, 0);
        heard(tone).chunks(1200).enumerate().find_map(|(i, s)| c.hear(s, (i as Ms + 1) * 100, dial))
    }

    #[test]
    fn a_radio_that_is_off_is_right_afterwards() {
        // This radio receives 2 millionths and 3 Hz lower than it says.
        let really = |set: f64| (set - 3.0) / (1.0 + 2e-6);
        let mut c = Calibration::default();
        for station in [5_000_000u64, 10_000_000, 15_000_000] {
            let tone = station as f64 - really((station - TONE_HZ) as f64);
            assert_eq!(measure(&mut c, station, tone), Some(true));
        }
        let (ppm, hz) = c.result().unwrap();
        assert!((ppm - 2.0).abs() < 0.01 && (hz - 3.0).abs() < 0.1, "{ppm} {hz}");
        let settings = Config { off_ppm: ppm as f32, off_hz: hz as f32, ..Config::default() };
        assert!((really(settings.for_radio(14_074_000) as f64) - 14_074_000.0).abs() < 1.0);

        let mut one = Calibration::default();
        measure(&mut one, 10_000_000, 1510.0);
        assert!((one.result().unwrap().0 - 1.0).abs() < 0.01 && one.result().unwrap().1 == 0.0);
    }

    #[test]
    fn without_a_station_nothing_is_measured() {
        let mut c = Calibration::default();
        // Far from where it has to be, so there is only noise.
        assert_eq!(measure(&mut c, 10_000_000, 700.0), Some(false));
        c.begin(10_000_000, 9_998_500, 9_998_500, 0);
        assert_eq!(c.hear(&[0.0; 1200], 100, 14_074_000), Some(false), "somebody turned the dial");
        assert!(c.points.is_empty() && !c.is_busy() && c.result().is_none());
    }
}
