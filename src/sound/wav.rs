//! Sound from a recording, as fast as the decoder can take it.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use hound::{SampleFormat, WavReader};

use super::{Outlet, Said, Source};
use crate::mode::Mode;
use crate::time::{Ms, clock, date, now, parse};

/// Recordings, one after the other.
pub struct WavFiles {
    pub paths: Vec<PathBuf>,
    pub mode: Mode,
}

/// WSJT-X and others name a recording after its start, as in 210703_133430.wav. Without that, it is taken
/// to begin with the current period.
fn began(path: &Path, mode: Mode) -> Ms {
    let name = path.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    name.split_once('_').and_then(|(day, clock)| parse(day, clock)).unwrap_or_else(|| mode.period_of(now()))
}

/// Mono samples and their rate.
pub fn read(path: &Path) -> Result<(Vec<f32>, u32)> {
    let mut r = WavReader::open(path).with_context(|| format!("cannot read {}", path.display()))?;
    let spec = r.spec();
    ensure!(spec.channels > 0 && (6000..=384_000).contains(&spec.sample_rate), "this recording has an unusual format");
    let all: Vec<f32> = match spec.sample_format {
        SampleFormat::Float => r.samples::<f32>().collect::<Result<_, _>>()?,
        SampleFormat::Int => {
            let full = (1i64 << (spec.bits_per_sample - 1)) as f32;
            r.samples::<i32>().map(|s| s.map(|s| s as f32 / full)).collect::<Result<_, _>>()?
        }
    };
    let n = spec.channels as usize;
    Ok((all.chunks_exact(n).map(|f| f.iter().sum::<f32>() / n as f32).collect(), spec.sample_rate))
}

impl WavFiles {
    fn play(&self, path: &Path, out: &Outlet) -> bool {
        let (mut samples, rate) = match read(path) {
            Ok(r) => r,
            Err(e) => return out.say(Said::Trouble(format!("{e:#}"))),
        };
        let start = began(path, self.mode);
        // Silence up to the end of the last period, so that it gets decoded.
        let period = self.mode.period_ms();
        let length = samples.len() as Ms * 1000 / rate as Ms;
        let whole = (length + period - 500) / period * period;
        samples.resize((whole.max(length) * rate as Ms / 1000) as usize, 0.0);
        let piece = rate as usize / 10;
        samples.chunks(piece).enumerate().all(|(i, p)| {
            let end = start + ((i * piece + p.len()) as f64 * 1000.0 / rate as f64) as Ms;
            out.say(Said::Sound { samples: p.to_vec(), rate, end })
        }) && out.say(Said::End)
    }
}

impl Source for WavFiles {
    fn run(self: Box<Self>, out: Outlet) {
        self.paths.iter().all(|p| self.play(p, &out));
    }
}

/// The recordings that come after this one in its folder, by name.
pub fn after(path: &Path) -> Vec<PathBuf> {
    let Some(files) = path.parent().and_then(|f| std::fs::read_dir(f).ok()) else { return vec![] };
    let wav = |p: &PathBuf| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("wav"));
    let mut all: Vec<PathBuf> = files.flatten().map(|e| e.path()).filter(|p| wav(p) && p.file_name() > path.file_name()).collect();
    all.sort();
    all
}

/// Keeps the sound of a period, named after its start.
pub fn write(folder: &Path, period: Ms, samples: &[f32], rate: u32) -> Result<PathBuf> {
    std::fs::create_dir_all(folder).with_context(|| format!("cannot make the folder {}", folder.display()))?;
    let ((y, m, d), (h, min, s)) = (date(period), clock(period));
    let path = folder.join(format!("{:02}{m:02}{d:02}_{h:02}{min:02}{s:02}.wav", y % 100));
    let spec = hound::WavSpec { channels: 1, sample_rate: rate, bits_per_sample: 16, sample_format: SampleFormat::Int };
    let mut w = hound::WavWriter::create(&path, spec).with_context(|| format!("cannot write {}", path.display()))?;
    for s in samples {
        w.write_sample((s.clamp(-1.0, 1.0) * 32767.0) as i16)?;
    }
    w.finalize()?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_name_tells_the_time() {
        assert_eq!(began(Path::new("x/210703_133430.wav"), Mode::Ft8), parse("210703", "133430").unwrap());
        assert!((now() - began(Path::new("my recording.wav"), Mode::Ft8)) < 30_000);
    }

    #[test]
    fn the_next_recording_in_a_folder() {
        let folder = std::env::temp_dir().join(format!("armchaircopy-wav-{}", std::process::id()));
        let at = parse("210703", "133430").unwrap();
        let first = write(&folder, at, &[0.5; 100], 12_000).unwrap();
        assert!(first.ends_with("210703_133430.wav") && read(&first).unwrap().0.len() == 100);
        let second = write(&folder, at + 15_000, &[0.5; 100], 12_000).unwrap();
        std::fs::write(folder.join("210704_000000.txt"), "").unwrap();
        assert_eq!((after(&first), after(&second)), (vec![second], vec![]));
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
