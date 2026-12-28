//! Sound from a recording device in Windows. A trimmed copy of how ShackPatch does it.

use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{Device, ErrorKind, FromSample, SampleFormat, SizedSample, Stream, SupportedStreamConfig};

use super::{Outlet, Said, Source};
use crate::time::now;

/// Which side of a stereo device the radio is on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    #[default]
    Both,
    Left,
    Right,
}

pub struct Recording {
    pub name: String,
    pub side: Side,
}

/// Gives every device a name of its own.
pub(super) fn unique(devices: impl Iterator<Item = Device>) -> Result<Vec<(String, Device)>> {
    let mut out: Vec<(String, Device)> = vec![];
    for d in devices {
        let name = d.description().map_or_else(|_| "Unknown device".into(), |x| x.name().to_string());
        let (mut unique, mut n) = (name.clone(), 2);
        while out.iter().any(|(o, _)| *o == unique) {
            unique = format!("{name} #{n}");
            n += 1;
        }
        out.push((unique, d));
    }
    Ok(out)
}

fn inputs() -> Result<Vec<(String, Device)>> {
    unique(cpal::default_host().input_devices()?)
}

/// The recording devices that are there now. Opens none of them.
pub fn names() -> Vec<String> {
    inputs().map(|all| all.into_iter().map(|(n, _)| n).collect()).unwrap_or_default()
}

type Piece = (Vec<f32>, i64);

fn open(name: &str, side: Side, to: mpsc::SyncSender<Piece>, broken: Arc<Mutex<Option<String>>>) -> Result<(Stream, u32)> {
    let (_, device) = inputs()?.into_iter().find(|(n, _)| n == name).with_context(|| format!("\"{name}\" is not connected"))?;
    let config = device.default_input_config().with_context(|| format!("cannot use \"{name}\""))?;
    let stream = match config.sample_format() {
        SampleFormat::F32 => stream::<f32>(&device, &config, side, to, broken),
        SampleFormat::I16 => stream::<i16>(&device, &config, side, to, broken),
        SampleFormat::I24 => stream::<cpal::I24>(&device, &config, side, to, broken),
        SampleFormat::I32 => stream::<i32>(&device, &config, side, to, broken),
        SampleFormat::U8 => stream::<u8>(&device, &config, side, to, broken),
        other => bail!("\"{name}\" gives sound in a form this program does not know ({other})"),
    }
    .with_context(|| format!("cannot open \"{name}\""))?;
    stream.play().context("cannot start recording")?;
    Ok((stream, config.sample_rate()))
}

fn stream<T: SizedSample>(
    device: &Device,
    config: &SupportedStreamConfig,
    side: Side,
    to: mpsc::SyncSender<Piece>,
    broken: Arc<Mutex<Option<String>>>,
) -> Result<Stream, cpal::Error>
where
    f32: FromSample<T>,
{
    let channels = config.channels() as usize;
    let one = move |frame: &[T]| {
        let left = f32::from_sample_(frame[0]);
        let right = frame.get(1).map_or(left, |s| f32::from_sample_(*s));
        match side {
            Side::Both => (left + right) / 2.0,
            Side::Left => left,
            Side::Right => right,
        }
    };
    device.build_input_stream(
        config.config(),
        // Never waits: this thread belongs to Windows' sound.
        move |data: &[T], _: &_| {
            let _ = to.try_send((data.chunks_exact(channels).map(one).collect(), now()));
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

impl Source for Recording {
    /// Comes back by itself when the device was unplugged and plugged in again.
    fn run(self: Box<Self>, out: Outlet) {
        while !out.stopped() {
            let (to, pieces) = mpsc::sync_channel::<Piece>(200);
            let broken = Arc::new(Mutex::new(None));
            match open(&self.name, self.side, to, broken.clone()) {
                Err(e) => {
                    out.say(Said::Trouble(format!("No sound: {e:#}.")));
                }
                Ok((_stream, rate)) => loop {
                    if out.stopped() {
                        return;
                    }
                    if let Some(e) = broken.lock().ok().and_then(|b| b.clone()) {
                        out.say(Said::Trouble(format!("\"{}\" stopped: {e}.", self.name)));
                        break;
                    }
                    match pieces.recv_timeout(Duration::from_secs(1)) {
                        Ok((samples, end)) => {
                            if !out.say(Said::Sound { samples, rate, end }) {
                                return;
                            }
                        }
                        Err(_) => {
                            out.say(Said::Trouble(format!("\"{}\" gives no sound.", self.name)));
                        }
                    }
                },
            }
            for _ in 0..20 {
                if out.stopped() {
                    return;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        }
    }
}
