//! Sound to a playback device in Windows: the interface that the radio is on.
//!
//! The device is the one that the user picked, and never the default one of Windows. With an interface that
//! switches the radio by sound, everything that lands on it goes on the air.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{Device, ErrorKind, FromSample, SampleFormat, SizedSample, Stream, SupportedStreamConfig};
use shackpatch::resample::Resampler;

use super::Running;
use super::device::Side;
use crate::sending::{Output, SEND_RATE};
use crate::time::{Ms, now};

/// One message on its way out, sample by sample. It fades over 5 ms at both ends, which avoids a click, also
/// when it is stopped halfway.
#[derive(Default)]
pub struct Voice {
    /// When the first sample is due, counted in samples, and the sound.
    message: Option<(i64, Vec<f32>)>,
    volume: f32,
}

impl Voice {
    pub fn say(&mut self, first: i64, sound: Vec<f32>) {
        self.message = Some((first, sound));
    }

    pub fn forget(&mut self) {
        self.message = None;
    }

    pub fn next(&mut self, at: i64, rate: u32, halt: bool) -> f32 {
        let step = 200.0 / rate as f32;
        let there = self.message.as_ref().and_then(|(first, sound)| {
            let i = at - first;
            if i >= sound.len() as i64 { None } else { Some(usize::try_from(i).ok().map(|i| sound[i])) }
        });
        let open = matches!(there, Some(Some(_))) && !halt;
        self.volume = (self.volume + if open { step } else { -step }).clamp(0.0, 1.0);
        let s = there.flatten().unwrap_or(0.0) * self.volume;
        if there.is_none() || halt && self.volume == 0.0 {
            self.message = None;
        }
        s
    }
}

#[derive(Default)]
struct Shared {
    message: Mutex<Option<(Ms, Vec<f32>)>>,
    halt: AtomicBool,
    /// Why nothing can go out. None: the device is open.
    trouble: Mutex<Option<String>>,
    /// The rate of the device.
    rate: AtomicU32,
}

pub struct Playback {
    name: String,
    shared: Arc<Shared>,
    _running: Running,
}

fn outputs() -> Result<Vec<(String, Device)>> {
    super::device::unique(cpal::default_host().output_devices()?)
}

/// The playback devices that are there now. Opens none of them.
pub fn names() -> Vec<String> {
    outputs().map(|all| all.into_iter().map(|(n, _)| n).collect()).unwrap_or_default()
}

/// The one that Windows uses for everything, with the name that it has in [`names`].
pub fn usual() -> Option<String> {
    let id = cpal::default_host().default_output_device()?.id().ok()?;
    outputs().ok()?.into_iter().find(|(_, d)| d.id().is_ok_and(|i| i == id)).map(|(n, _)| n)
}

impl Playback {
    pub fn new(name: &str, side: Side) -> Playback {
        let trouble = Mutex::new(Some(format!("\"{name}\" is not open yet")));
        let shared = Arc::new(Shared { trouble, ..Shared::default() });
        let (theirs, wanted) = (shared.clone(), name.to_string());
        let _running = Running::new(move |stop| keep_open(&wanted, side, &theirs, &stop));
        Playback { name: name.into(), shared, _running }
    }
}

/// Comes back by itself when the device was unplugged and plugged in again. Sending went off meanwhile.
fn keep_open(name: &str, side: Side, shared: &Arc<Shared>, stop: &AtomicBool) {
    while !stop.load(Relaxed) {
        let broken = Arc::new(Mutex::new(None));
        match open(name, side, shared.clone(), broken.clone()) {
            Err(e) => *shared.trouble.lock().unwrap() = Some(format!("{e:#}")),
            Ok(_stream) => {
                *shared.trouble.lock().unwrap() = None;
                while !stop.load(Relaxed) && broken.lock().unwrap().is_none() {
                    std::thread::sleep(Duration::from_millis(50));
                }
                let why = broken.lock().unwrap().take().unwrap_or_default();
                *shared.trouble.lock().unwrap() = Some(format!("\"{name}\" stopped: {why}"));
            }
        }
        for _ in 0..20 {
            if !stop.load(Relaxed) {
                std::thread::sleep(Duration::from_millis(50));
            }
        }
    }
}

fn open(name: &str, side: Side, shared: Arc<Shared>, broken: Arc<Mutex<Option<String>>>) -> Result<Stream> {
    let (_, device) = outputs()?.into_iter().find(|(n, _)| n == name).with_context(|| format!("\"{name}\" is not connected"))?;
    let config = device.default_output_config().with_context(|| format!("cannot use \"{name}\""))?;
    shared.rate.store(config.sample_rate(), Relaxed);
    let stream = match config.sample_format() {
        SampleFormat::F32 => stream::<f32>(&device, &config, side, shared, broken),
        SampleFormat::I16 => stream::<i16>(&device, &config, side, shared, broken),
        SampleFormat::I24 => stream::<cpal::I24>(&device, &config, side, shared, broken),
        SampleFormat::I32 => stream::<i32>(&device, &config, side, shared, broken),
        other => bail!("\"{name}\" wants sound in a form this program does not know ({other})"),
    }
    .with_context(|| format!("cannot open \"{name}\""))?;
    stream.play().context("cannot start playing")?;
    Ok(stream)
}

fn stream<T: SizedSample + FromSample<f32>>(
    device: &Device,
    config: &SupportedStreamConfig,
    side: Side,
    shared: Arc<Shared>,
    broken: Arc<Mutex<Option<String>>>,
) -> Result<Stream, cpal::Error> {
    let (channels, rate) = (config.channels() as usize, config.sample_rate());
    let mut render = Render { voice: Voice::default(), made: 0, rate };
    device.build_output_stream(
        config.config(),
        move |out: &mut [T], info: &cpal::OutputCallbackInfo| {
            let t = info.timestamp();
            let ahead = t.playback.duration_since(t.callback).as_millis() as Ms;
            for frame in out.chunks_exact_mut(channels).zip(render.block(&shared, now() + ahead)) {
                match side {
                    Side::Both => frame.0.fill(T::from_sample_(frame.1)),
                    // The other side stays silent.
                    Side::Left | Side::Right => {
                        frame.0.fill(T::EQUILIBRIUM);
                        let i = usize::from(side == Side::Right).min(channels - 1);
                        frame.0[i] = T::from_sample_(frame.1);
                    }
                }
            }
        },
        move |e| match e.kind() {
            ErrorKind::Xrun | ErrorKind::RealtimeDenied | ErrorKind::DeviceChanged => {}
            _ => {
                if let Ok(mut b) = broken.lock() {
                    b.get_or_insert(e.to_string());
                }
            }
        },
        Some(Duration::from_secs(5)),
    )
}

struct Render {
    voice: Voice,
    made: i64,
    rate: u32,
}

impl Render {
    /// The samples from here on, of which the first is heard at `first`. As many as are taken.
    fn block<'a>(&'a mut self, shared: &'a Shared, first: Ms) -> impl Iterator<Item = f32> + 'a {
        // Never waits: this thread belongs to Windows' sound. A message that is just being handed over is
        // there the next time.
        if let Ok(mut m) = shared.message.try_lock()
            && let Some((at, sound)) = m.take()
        {
            self.voice.say(self.made + (at - first) * self.rate as i64 / 1000, sound);
        }
        std::iter::repeat_with(move || {
            let s = self.voice.next(self.made, self.rate, shared.halt.load(Relaxed));
            self.made += 1;
            s
        })
    }
}

impl Output for Playback {
    fn name(&self) -> String {
        format!("Goes to \"{}\" on this PC.", self.name)
    }

    fn on_air(&self) -> bool {
        true
    }

    fn trouble(&self) -> Option<String> {
        self.shared.trouble.lock().unwrap().clone()
    }

    fn send(&mut self, begins: Ms, _: &str, sound: Vec<f32>) -> Result<()> {
        if let Some(t) = self.trouble() {
            bail!(t);
        }
        let rate = self.shared.rate.load(Relaxed);
        let sound = if rate == SEND_RATE { sound } else { to_rate(&sound, rate) };
        self.shared.halt.store(false, Relaxed);
        *self.shared.message.lock().unwrap() = Some((begins, sound));
        Ok(())
    }

    fn stop(&mut self) {
        self.shared.halt.store(true, Relaxed);
        *self.shared.message.lock().unwrap() = None;
    }
}

fn to_rate(sound: &[f32], rate: u32) -> Vec<f32> {
    let n = sound.len() as u64 * rate as u64 / SEND_RATE as u64;
    let (mut r, mut from) = (Resampler::new(SEND_RATE, rate), sound.iter().copied());
    (0..n).map(|_| r.next(|| from.next().unwrap_or(0.0))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_starts_on_time_and_can_be_stopped_halfway() {
        for rate in [44_100u32, 48_000] {
            let shared = Shared::default();
            let mut r = Render { voice: Voice::default(), made: 0, rate };
            let ms = |n: usize| n * rate as usize / 1000;
            let before: Vec<f32> = r.block(&shared, 1000).take(ms(100)).collect();
            assert!(before.iter().all(|s| *s == 0.0));
            // Due 50 ms after the start of the next block.
            *shared.message.lock().unwrap() = Some((1150, vec![0.5; ms(1000)]));
            let out: Vec<f32> = r.block(&shared, 1100).take(ms(500)).collect();
            let first = out.iter().position(|s| *s != 0.0).unwrap();
            assert!(first.abs_diff(ms(50)) <= 1, "{first}");
            assert!((out[ms(56)] - 0.5).abs() < 1e-3);
            shared.halt.store(true, Relaxed);
            let rest: Vec<f32> = r.block(&shared, 1600).take(ms(500)).collect();
            assert!(rest[0] > 0.4 && rest[ms(6)..].iter().all(|s| *s == 0.0));
            // It does not come back when the next one may go out.
            shared.halt.store(false, Relaxed);
            assert!(r.block(&shared, 2100).take(ms(500)).all(|s| s == 0.0));
        }
    }

    #[test]
    fn a_device_that_is_not_there_is_no_reason_to_use_another() {
        // Names that no device has, so nothing is opened.
        let p = Playback::new("No such device 4f1c", Side::Both);
        let limit = std::time::Instant::now() + Duration::from_secs(20);
        while p.trouble().is_some_and(|t| t.contains("not open yet")) && std::time::Instant::now() < limit {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(p.trouble().as_deref(), Some("\"No such device 4f1c\" is not connected"));
    }
}
