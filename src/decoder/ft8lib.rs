//! ft8_lib by Karlis Goba (MIT) as the decoder, and for turning text into tones.
//!
//! ft8_lib looks for messages in a picture of the sound: how strong each frequency is at each moment. That
//! picture is made here. It does not measure how strong a message is, so that is done here as well.

use std::cell::RefCell;
use std::collections::HashMap;
use std::f32::consts::TAU;
use std::ffi::{CStr, CString, c_char, c_int};
use std::sync::Arc;

use rustfft::num_complex::Complex32;
use rustfft::{Fft, FftPlanner};

use super::{Decode, Decoder, PERIOD, RATE, STARTS_AT};

/// Samples in one symbol of 0.16 s.
const SYMBOL: usize = RATE as usize * 16 / 100;
pub const SYMBOLS: usize = 79;
/// Distance between two tones.
const TONE_HZ: f32 = 6.25;
/// How finely the picture is made: steps per symbol, and steps per tone.
const TIME_STEPS: usize = 2;
const TONE_STEPS: usize = 2;
const STEP: usize = SYMBOL / TIME_STEPS;
const WINDOW: usize = SYMBOL * TONE_STEPS;
const LOWEST_HZ: f32 = 100.0;
const HIGHEST_HZ: f32 = 3100.0;
const CANDIDATES: usize = 200;
const LEAST_SCORE: c_int = 10;
const ITERATIONS: c_int = 25;

mod ffi {
    use super::*;

    #[repr(C)]
    pub struct Waterfall {
        pub max_blocks: c_int,
        pub num_blocks: c_int,
        pub num_bins: c_int,
        pub time_osr: c_int,
        pub freq_osr: c_int,
        pub mag: *mut u8,
        pub block_stride: c_int,
        pub protocol: c_int,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    pub struct Candidate {
        pub score: i16,
        pub time_offset: i16,
        pub freq_offset: i16,
        pub time_sub: u8,
        pub freq_sub: u8,
    }

    #[repr(C)]
    #[derive(Default)]
    pub struct Status {
        pub freq: f32,
        pub time: f32,
        pub ldpc_errors: c_int,
        pub crc_extracted: u16,
        pub crc_calculated: u16,
    }

    #[repr(C)]
    #[derive(Clone, Default)]
    pub struct Message {
        pub payload: [u8; 10],
        pub hash: u16,
    }

    #[repr(C)]
    pub struct HashInterface {
        pub lookup: extern "C" fn(c_int, u32, *mut c_char) -> bool,
        pub save: extern "C" fn(*const c_char, u32),
    }

    #[repr(C)]
    #[derive(Default)]
    pub struct Offsets {
        pub types: [c_int; 3],
        pub offsets: [i16; 3],
    }

    pub const FT8: c_int = 1;
    /// Room for the longest text. ft8_lib says 35.
    pub const TEXT: usize = 64;

    unsafe extern "C" {
        pub fn ftx_find_candidates(w: *const Waterfall, most: c_int, heap: *mut Candidate, least: c_int) -> c_int;
        pub fn ftx_decode_candidate(w: *const Waterfall, c: *const Candidate, iterations: c_int, m: *mut Message, s: *mut Status) -> bool;
        pub fn ftx_message_decode(m: *const Message, h: *mut HashInterface, text: *mut c_char, o: *mut Offsets) -> c_int;
        pub fn ftx_message_encode(m: *mut Message, h: *mut HashInterface, text: *const c_char) -> c_int;
        pub fn ft8_encode(payload: *const u8, tones: *mut u8);
    }
}

/// Call signs heard before. Some messages carry only a short number that stands for a call sign.
type Calls = HashMap<u32, String>;

thread_local! {
    /// ft8_lib asks for call signs without saying for whom, so the list in use lies here during a call.
    static CALLS: RefCell<Calls> = RefCell::default();
}

/// More than a day of a busy band.
const MAX_CALLS: usize = 20_000;

extern "C" fn save(call: *const c_char, number: u32) {
    // SAFETY: ft8_lib passes a text that ends with a zero.
    let call = unsafe { CStr::from_ptr(call) }.to_string_lossy().into_owned();
    CALLS.with_borrow_mut(|c| {
        if c.len() >= MAX_CALLS {
            c.clear();
        }
        c.insert(number, call);
    });
}

extern "C" fn lookup(kind: c_int, number: u32, out: *mut c_char) -> bool {
    // The number has 22 bits; a message may carry only the first 12 or 10 of them.
    let shift = [0, 10, 12][kind.clamp(0, 2) as usize];
    let found = CALLS.with_borrow(|c| {
        let mut fitting = c.iter().filter(|(n, _)| *n >> shift == number).map(|(_, call)| call);
        // Two call signs with the same short number: better none than the wrong one.
        fitting.next().filter(|_| fitting.next().is_none()).cloned()
    });
    let text = found.as_deref().unwrap_or("");
    // SAFETY: ft8_lib has room for 11 characters and the zero.
    unsafe {
        for (i, b) in text.bytes().take(11).chain([0]).enumerate() {
            *out.add(i) = b as c_char;
        }
    }
    found.is_some()
}

fn hashes() -> ffi::HashInterface {
    ffi::HashInterface { lookup, save }
}

fn text_of(m: &ffi::Message) -> Option<String> {
    let mut text = [0 as c_char; ffi::TEXT];
    let mut offsets = ffi::Offsets::default();
    // SAFETY: everything lives through the call, and the text has more room than ft8_lib asks for.
    let result = unsafe { ffi::ftx_message_decode(m, &mut hashes(), text.as_mut_ptr(), &mut offsets) };
    // SAFETY: it was all zeros, so it ends with one.
    let text = unsafe { CStr::from_ptr(text.as_ptr()) }.to_string_lossy().trim().to_string();
    (result == 0 && !text.is_empty()).then_some(text)
}

/// The 79 tones, each 0 to 7, for a message. None if it cannot be sent exactly as it is written here.
pub fn tones_of(text: &str) -> Option<[u8; SYMBOLS]> {
    // ft8_lib writes into the memory of a call sign without looking how long a text is.
    if text.len() > 34 || text.is_empty() {
        return None;
    }
    let c = CString::new(text).ok()?;
    let mut m = ffi::Message::default();
    // A list of its own, so that only the call signs in this message can come back.
    let kept = CALLS.take();
    // SAFETY: as above.
    let result = unsafe { ffi::ftx_message_encode(&mut m, &mut hashes(), c.as_ptr()) };
    let back = text_of(&m);
    CALLS.set(kept);
    // A call sign that travels as a number comes back between < and >.
    let plain = |t: &str| t.replace(['<', '>'], "");
    if result != 0 || back.map(|b| plain(&b)) != Some(plain(text)) {
        return None;
    }
    Some(tones(&m))
}

fn tones(m: &ffi::Message) -> [u8; SYMBOLS] {
    let mut out = [0; SYMBOLS];
    // SAFETY: ft8_encode reads 10 bytes and writes 79.
    unsafe { ffi::ft8_encode(m.payload.as_ptr(), out.as_mut_ptr()) };
    out
}

pub struct Ft8Lib {
    fft: Arc<dyn Fft<f32>>,
    window: Vec<f32>,
    calls: Calls,
}

impl Ft8Lib {
    pub fn new() -> Self {
        let window = (0..WINDOW).map(|i| (TAU / 2.0 * i as f32 / WINDOW as f32).sin().powi(2) * 2.0 / WINDOW as f32);
        Ft8Lib { fft: FftPlanner::new().plan_fft_forward(WINDOW), window: window.collect(), calls: Calls::new() }
    }

    /// The picture: for every half symbol the strength of every half tone, in half decibels above -120.
    fn picture(&self, sound: &[f32], first_bin: usize, bins: usize) -> (Vec<u8>, usize) {
        let blocks = sound.len() / SYMBOL;
        let mut out = Vec::with_capacity(blocks * TIME_STEPS * TONE_STEPS * bins);
        let mut work = vec![Complex32::default(); WINDOW];
        for step in 0..blocks * TIME_STEPS {
            // Such that the symbol that starts at this step is in the middle of the window.
            let start = (step * STEP) as isize - ((WINDOW - SYMBOL) / 2) as isize;
            for (i, (w, k)) in work.iter_mut().zip(&self.window).enumerate() {
                let s = usize::try_from(start + i as isize).ok().and_then(|i| sound.get(i));
                *w = Complex32::new(s.map_or(0.0, |s| s * k), 0.0);
            }
            self.fft.process(&mut work);
            for half in 0..TONE_STEPS {
                out.extend((first_bin..first_bin + bins).map(|b| {
                    let db = 10.0 * (1e-12 + work[b * TONE_STEPS + half].norm_sqr()).log10();
                    (2.0 * db + 240.0).clamp(0.0, 255.0) as u8
                }));
            }
        }
        (out, blocks)
    }
}

impl Default for Ft8Lib {
    fn default() -> Self {
        Self::new()
    }
}

/// Noise in one sample, as power, near this frequency. Taken from the picture as the level that a third of
/// it stays below, so that the signals of other stations hardly count.
fn noise_near(picture: &[u8], bins: usize, bin: usize) -> f32 {
    let near = bin.saturating_sub(24)..(bin + 32).min(bins);
    let mut seen = [0u32; 256];
    for row in picture.chunks_exact(bins) {
        // Silence, such as the end of the period that has not come yet, is not noise.
        row[near.clone()].iter().filter(|v| **v > 0).for_each(|v| seen[*v as usize] += 1);
    }
    let third = seen.iter().sum::<u32>() / 3;
    let mut below = 0;
    let level = seen.iter().position(|n| {
        below += n;
        below > third
    });
    let power = 10f32.powf((level.unwrap_or(0) as f32 + 0.5 - 240.0) / 20.0);
    // For noise, a third of the values lies below 0.405 times the average. The window lets through 1.5 / WINDOW.
    power / 0.405 * WINDOW as f32 / 1.5
}

/// Average power of a message at this moment and frequency: every symbol against its own tone.
fn strength(sound: &[f32], tones: &[u8; SYMBOLS], start: isize, hz: f32) -> f32 {
    let mut sum = 0.0;
    let mut n = 0;
    for (i, tone) in tones.iter().enumerate() {
        let from = start + (i * SYMBOL) as isize;
        let Some(part) = usize::try_from(from).ok().and_then(|f| sound.get(f..f + SYMBOL)) else { continue };
        let turn = Complex32::from_polar(1.0, -TAU * (hz + *tone as f32 * TONE_HZ) / RATE as f32);
        let (mut at, mut total) = (Complex32::new(1.0, 0.0), Complex32::default());
        for s in part {
            total += at * *s;
            at *= turn;
        }
        sum += total.norm_sqr();
        n += 1;
    }
    sum / n.max(1) as f32
}

/// Finds start, frequency and strength more exactly than the picture can.
fn measure(sound: &[f32], tones: &[u8; SYMBOLS], start: isize, hz: f32, noise: f32) -> (isize, f32, f32) {
    let mut best = (strength(sound, tones, start, hz), start, hz);
    for (by, by_hz) in [(STEP as isize / 4, 1.0), (STEP as isize / 8, 0.5)] {
        let (_, s, f) = best;
        for i in -2..=2 {
            for j in -2..=2 {
                let (s, f) = (s + i * by, f + j as f32 * by_hz);
                let p = strength(sound, tones, s, f);
                if p > best.0 {
                    best = (p, s, f);
                }
            }
        }
    }
    let (power, start, hz) = best;
    let n = SYMBOL as f32;
    // What is left after the noise, as the power of the tone itself.
    let signal = (power - noise * n).max(noise * n * 0.02) * 2.0 / (n * n);
    // The tones glide into each other, which costs the measurement above about 0.9 dB.
    let db = 10.0 * (signal / (noise * 2500.0 / (RATE as f32 / 2.0))).log10() + 0.9;
    (start, hz, db)
}

impl Decoder for Ft8Lib {
    fn name(&self) -> &str {
        "ft8_lib"
    }

    fn decode(&mut self, sound: &[f32]) -> Vec<Decode> {
        assert_eq!(sound.len(), PERIOD);
        let first_bin = (LOWEST_HZ / TONE_HZ) as usize;
        let bins = (HIGHEST_HZ / TONE_HZ) as usize - first_bin;
        let (mut picture, blocks) = self.picture(sound, first_bin, bins);
        let w = ffi::Waterfall {
            max_blocks: blocks as c_int,
            num_blocks: blocks as c_int,
            num_bins: bins as c_int,
            time_osr: TIME_STEPS as c_int,
            freq_osr: TONE_STEPS as c_int,
            mag: picture.as_mut_ptr(),
            block_stride: (TIME_STEPS * TONE_STEPS * bins) as c_int,
            protocol: ffi::FT8,
        };
        let mut heap = vec![ffi::Candidate::default(); CANDIDATES];
        // SAFETY: `picture` has the size that `w` says and outlives it, and the heap has room for that many.
        let n = unsafe { ffi::ftx_find_candidates(&w, CANDIDATES as c_int, heap.as_mut_ptr(), LEAST_SCORE) };
        heap.truncate(n.max(0) as usize);
        heap.sort_by_key(|c| -c.score);

        CALLS.set(std::mem::take(&mut self.calls));
        let mut seen: Vec<[u8; 10]> = vec![];
        let mut out: Vec<Decode> = vec![];
        for c in &heap {
            let (mut m, mut status) = (ffi::Message::default(), ffi::Status::default());
            // SAFETY: as above.
            if !unsafe { ffi::ftx_decode_candidate(&w, c, ITERATIONS, &mut m, &mut status) } || seen.contains(&m.payload) {
                continue;
            }
            seen.push(m.payload);
            let Some(text) = text_of(&m) else { continue };
            let bin = c.freq_offset as usize;
            let hz = (first_bin + bin) as f32 * TONE_HZ + c.freq_sub as f32 * TONE_HZ / TONE_STEPS as f32;
            let start = (c.time_offset as isize * TIME_STEPS as isize + c.time_sub as isize) * STEP as isize;
            let noise = noise_near(&picture, bins, bin);
            let (start, hz, snr) = measure(sound, &tones(&m), start, hz, noise);
            out.push(Decode { text, dt: start as f32 / RATE as f32 - STARTS_AT, hz, snr });
        }
        self.calls = CALLS.take();
        out.sort_by(|a, b| a.hz.total_cmp(&b.hz));
        out
    }
}
