//! ft8_lib by Karlis Goba (MIT) as the decoder, and for turning text into tones.
//!
//! ft8_lib looks for messages in a picture of the sound: how strong each frequency is at each moment. That
//! picture is made here. It does not measure how strong a message is, so that is done here as well.

use std::cell::RefCell;
use std::f32::consts::TAU;
use std::ffi::{CStr, CString, c_char, c_int};
use std::sync::Arc;

use rustfft::num_complex::Complex32;
use rustfft::{Fft, FftPlanner};

use super::{Ask, Decode, Decoder, Depth, RATE, STARTS_AT};
use crate::message::{is_grid, is_standard};
use crate::mode::Mode;
use crate::packing::{self, Calls};

/// How finely the picture is made: steps per symbol, and steps per tone.
const TIME_STEPS: usize = 2;
const TONE_STEPS: usize = 2;
const LEAST_SCORE: c_int = 10;

/// How a mode looks to ft8_lib.
struct Shape {
    mode: Mode,
    /// Samples in one symbol.
    symbol: usize,
    step: usize,
    window: Vec<f32>,
    fft: Arc<dyn Fft<f32>>,
}

impl Shape {
    fn new(mode: Mode) -> Shape {
        let symbol = (mode.symbol_s() * RATE as f64).round() as usize;
        let n = symbol * TONE_STEPS;
        let window = (0..n).map(|i| (TAU / 2.0 * i as f32 / n as f32).sin().powi(2) * 2.0 / n as f32).collect();
        Shape { mode, symbol, step: symbol / TIME_STEPS, window, fft: FftPlanner::new().plan_fft_forward(n) }
    }

    fn tone_hz(&self) -> f32 {
        self.mode.tone_hz() as f32
    }
}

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

    pub const FT4: c_int = 0;
    pub const FT8: c_int = 1;
    /// Room for the longest text. ft8_lib says 35.
    pub const TEXT: usize = 64;

    unsafe extern "C" {
        pub fn ftx_find_candidates(w: *const Waterfall, most: c_int, heap: *mut Candidate, least: c_int) -> c_int;
        pub fn ftx_decode_candidate(w: *const Waterfall, c: *const Candidate, iterations: c_int, m: *mut Message, s: *mut Status) -> bool;
        pub fn ftx_message_decode(m: *const Message, h: *mut HashInterface, text: *mut c_char, o: *mut Offsets) -> c_int;
        pub fn ftx_message_encode(m: *mut Message, h: *mut HashInterface, text: *const c_char) -> c_int;
        pub fn ftx_message_encode_std(m: *mut Message, h: *mut HashInterface, to: *const c_char, from: *const c_char, extra: *const c_char) -> c_int;
        pub fn ftx_message_encode_nonstd(m: *mut Message, h: *mut HashInterface, to: *const c_char, from: *const c_char, extra: *const c_char) -> c_int;
        pub fn ftx_message_encode_free(m: *mut Message, text: *const c_char) -> c_int;
        pub fn ft8_encode(payload: *const u8, tones: *mut u8);
        pub fn ft4_encode(payload: *const u8, tones: *mut u8);
    }
}

thread_local! {
    /// Call signs heard before. Some messages carry only a short number that stands for a call sign.
    /// ft8_lib asks for call signs without saying for whom, so the list in use lies here during a call.
    static CALLS: RefCell<Calls> = RefCell::default();
}

extern "C" fn save(call: *const c_char, _: u32) {
    // SAFETY: ft8_lib passes a text that ends with a zero.
    let call = unsafe { CStr::from_ptr(call) }.to_string_lossy().into_owned();
    CALLS.with_borrow_mut(|c| c.learn(&call));
}

extern "C" fn lookup(kind: c_int, number: u32, out: *mut c_char) -> bool {
    // The number has 22 bits; a message may carry only the first 12 or 10 of them.
    let shift = [0, 10, 12][kind.clamp(0, 2) as usize];
    let found = CALLS.with_borrow(|c| c.find(number, 22 - shift).map(String::from));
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
    // Those of contests and expeditions, that ft8_lib does not know.
    if let Some(text) = CALLS.with_borrow(|c| packing::unpack(&m.payload, c)) {
        CALLS.with_borrow_mut(|c| c.learn_from(&text));
        return Some(text);
    }
    let mut text = [0 as c_char; ffi::TEXT];
    let mut offsets = ffi::Offsets::default();
    // SAFETY: everything lives through the call, and the text has more room than ft8_lib asks for.
    let result = unsafe { ffi::ftx_message_decode(m, &mut hashes(), text.as_mut_ptr(), &mut offsets) };
    // SAFETY: it was all zeros, so it ends with one.
    let text = unsafe { CStr::from_ptr(text.as_ptr()) }.to_string_lossy().trim().to_string();
    (result == 0 && !text.is_empty()).then_some(text)
}

/// The text of a message given as its 77 bits. None if it is not a message that ft8_lib knows.
/// Without a list of call signs, so only for what has none.
pub(super) fn text_of_bits(payload: [u8; 10]) -> Option<String> {
    text_of(&ffi::Message { payload, hash: 0 })
}

/// Packs a text of which ft8_lib's own way gives another kind of message than other programs send.
fn pack_specially(text: &str, m: &mut ffi::Message) -> Option<c_int> {
    let words: Vec<&str> = text.split(' ').collect();
    let c = |s: &str| CString::new(s).ok();
    match words[..] {
        // A contest: "roger, and here is my locator". The bit for "roger" is set by hand.
        [to, from, "R", grid] if is_grid(grid) => {
            let (to, from, grid) = (c(to)?, c(from)?, c(grid)?);
            // SAFETY: the texts end with a zero and live through the call.
            let result = unsafe { ffi::ftx_message_encode_std(m, &mut hashes(), to.as_ptr(), from.as_ptr(), grid.as_ptr()) };
            m.payload[7] |= 0x20;
            Some(result)
        }
        // A call sign that does not fit in the usual way travels whole here, so that others learn it.
        [to, from] | [to, from, "RR73" | "RRR" | "73"] if to != "CQ" && !is_standard(from) => {
            let (to, from, extra) = (c(to)?, c(from)?, c(words.get(2).unwrap_or(&""))?);
            // SAFETY: as above.
            Some(unsafe { ffi::ftx_message_encode_nonstd(m, &mut hashes(), to.as_ptr(), from.as_ptr(), extra.as_ptr()) })
        }
        _ => None,
    }
}

/// The tones for a message, one for each symbol. None if it cannot be sent exactly as it is written here.
pub fn tones_of(mode: Mode, text: &str) -> Option<Vec<u8>> {
    // ft8_lib writes into the memory of a call sign without looking how long a text is.
    if text.len() > 34 || text.is_empty() || text.split(' ').any(|w| w.len() > 13) {
        return None;
    }
    let c = CString::new(text).ok()?;
    let mut m = ffi::Message::default();
    // A list of its own, so that only the call signs in this message can come back.
    let kept = CALLS.take();
    if let Some(payload) = packing::pack(text) {
        m.payload = payload;
        CALLS.set(kept);
        return Some(tones(mode, &m));
    }
    // SAFETY: as above.
    let result = pack_specially(text, &mut m).unwrap_or_else(|| unsafe { ffi::ftx_message_encode(&mut m, &mut hashes(), c.as_ptr()) });
    // A call sign that travels as a number comes back between < and >.
    let plain = |t: &str| t.replace(['<', '>'], "");
    let right = |m: &ffi::Message| text_of(m).is_some_and(|b| plain(&b) == plain(text));
    let mut fits = result == 0 && right(&m);
    if !fits {
        // Two words such as TNX 73 look like the start of a contact, but are only a text.
        // SAFETY: as above.
        fits = unsafe { ffi::ftx_message_encode_free(&mut m, c.as_ptr()) } == 0 && right(&m);
    }
    CALLS.set(kept);
    fits.then(|| tones(mode, &m))
}

fn tones(mode: Mode, m: &ffi::Message) -> Vec<u8> {
    let mut out = vec![0; mode.symbols()];
    // SAFETY: both read 10 bytes, and write as many as the mode has symbols.
    unsafe {
        match mode {
            Mode::Ft8 => ffi::ft8_encode(m.payload.as_ptr(), out.as_mut_ptr()),
            Mode::Ft4 => ffi::ft4_encode(m.payload.as_ptr(), out.as_mut_ptr()),
        }
    }
    out
}

pub struct Ft8Lib {
    shapes: [Shape; 2],
    calls: Calls,
}

impl Ft8Lib {
    pub fn new() -> Self {
        Ft8Lib { shapes: Mode::ALL.map(Shape::new), calls: Calls::default() }
    }
}

impl Default for Ft8Lib {
    fn default() -> Self {
        Self::new()
    }
}

impl Shape {
    /// The picture: for every half symbol the strength of every half tone, in half decibels above -120.
    /// `from` is the first sample that counts.
    fn picture(&self, sound: &[f32], from: usize, first_bin: usize, bins: usize) -> (Vec<u8>, usize) {
        let (symbol, window) = (self.symbol, self.window.len());
        let blocks = sound.len() / symbol;
        let mut out = Vec::with_capacity(blocks * TIME_STEPS * TONE_STEPS * bins);
        let mut work = vec![Complex32::default(); window];
        for step in 0..blocks * TIME_STEPS {
            // Such that the symbol that starts at this step is in the middle of the window.
            let start = (from + step * self.step) as isize - ((window - symbol) / 2) as isize;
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

    /// Noise in one sample, as power, near this frequency. Taken from the picture as the level that a third
    /// of it stays below, so that the signals of other stations hardly count.
    fn noise_near(&self, picture: &[u8], bins: usize, bin: usize) -> f32 {
        // 150 Hz to one side and 200 to the other.
        let (before, after) = ((150.0 / self.tone_hz()) as usize, (200.0 / self.tone_hz()) as usize);
        let near = bin.saturating_sub(before)..(bin + after).min(bins);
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
        // For noise, a third of the values lies below 0.405 times the average. The window lets through 1.5 parts.
        power / 0.405 * self.window.len() as f32 / 1.5
    }

    /// Average power of a message at this moment and frequency: every symbol against its own tone.
    fn strength(&self, sound: &[f32], tones: &[u8], start: isize, hz: f32) -> f32 {
        let mut sum = 0.0;
        let mut n = 0;
        for (i, tone) in tones.iter().enumerate() {
            let from = start + (i * self.symbol) as isize;
            let Some(part) = usize::try_from(from).ok().and_then(|f| sound.get(f..f + self.symbol)) else { continue };
            let turn = Complex32::from_polar(1.0, -TAU * (hz + *tone as f32 * self.tone_hz()) / RATE as f32);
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
    fn measure(&self, sound: &[f32], tones: &[u8], start: isize, hz: f32, noise: f32) -> (isize, f32, f32) {
        let mut best = (self.strength(sound, tones, start, hz), start, hz);
        let (step, tone) = (self.step as isize, self.tone_hz());
        for (by, by_hz) in [(step / 4, tone * 0.16), (step / 8, tone * 0.08)] {
            let (_, s, f) = best;
            for i in -2..=2 {
                for j in -2..=2 {
                    let (s, f) = (s + i * by, f + j as f32 * by_hz);
                    let p = self.strength(sound, tones, s, f);
                    if p > best.0 {
                        best = (p, s, f);
                    }
                }
            }
        }
        let (power, start, hz) = best;
        let n = self.symbol as f32;
        // What is left after the noise, as the power of the tone itself.
        let signal = (power - noise * n).max(noise * n * 0.02) * 2.0 / (n * n);
        // The tones glide into each other, which costs the measurement above a little.
        let glide = match self.mode {
            Mode::Ft8 => 0.9,
            Mode::Ft4 => 1.8,
        };
        (start, hz, 10.0 * (signal / (noise * 2500.0 / (RATE as f32 / 2.0))).log10() + glide)
    }

    /// One look at the sound. Adds what is new.
    fn look(&self, sound: &[f32], from: usize, ask: &Ask, seen: &mut Vec<[u8; 10]>, out: &mut Vec<Decode>) {
        let tone = self.tone_hz();
        let first_bin = (ask.from_hz.max(0.0) / tone) as usize;
        let last_bin = (ask.to_hz.min(RATE as f32 / 2.0 - 100.0) / tone) as usize;
        let bins = last_bin.saturating_sub(first_bin).max(self.mode.tones() + 1);
        let (candidates, iterations) = match ask.depth {
            Depth::Fast => (80, 12),
            Depth::Normal => (200, 25),
            Depth::Deep => (300, 40),
        };
        let (mut picture, blocks) = self.picture(sound, from, first_bin, bins);
        let w = ffi::Waterfall {
            max_blocks: blocks as c_int,
            num_blocks: blocks as c_int,
            num_bins: bins as c_int,
            time_osr: TIME_STEPS as c_int,
            freq_osr: TONE_STEPS as c_int,
            mag: picture.as_mut_ptr(),
            block_stride: (TIME_STEPS * TONE_STEPS * bins) as c_int,
            protocol: if self.mode == Mode::Ft8 { ffi::FT8 } else { ffi::FT4 },
        };
        let mut heap = vec![ffi::Candidate::default(); candidates];
        // SAFETY: `picture` has the size that `w` says and outlives it, and the heap has room for that many.
        let n = unsafe { ffi::ftx_find_candidates(&w, candidates as c_int, heap.as_mut_ptr(), LEAST_SCORE) };
        heap.truncate(n.max(0) as usize);
        heap.sort_by_key(|c| -c.score);
        for c in &heap {
            let (mut m, mut status) = (ffi::Message::default(), ffi::Status::default());
            // SAFETY: as above.
            if !unsafe { ffi::ftx_decode_candidate(&w, c, iterations, &mut m, &mut status) } || seen.contains(&m.payload) {
                continue;
            }
            seen.push(m.payload);
            let Some(text) = text_of(&m) else { continue };
            let bin = c.freq_offset as usize;
            let hz = (first_bin + bin) as f32 * tone + c.freq_sub as f32 * tone / TONE_STEPS as f32;
            let start = from as isize + (c.time_offset as isize * TIME_STEPS as isize + c.time_sub as isize) * self.step as isize;
            let noise = self.noise_near(&picture, bins, bin);
            let (start, hz, snr) = self.measure(sound, &tones(self.mode, &m), start, hz, noise);
            // FT4 begins with a symbol that only makes the start soft. It is not counted.
            let begins = if self.mode == Mode::Ft4 { start + self.symbol as isize } else { start };
            out.push(Decode { text, dt: begins as f32 / RATE as f32 - STARTS_AT, hz, snr });
        }
    }
}

impl Decoder for Ft8Lib {
    fn modes(&self) -> &[Mode] {
        &Mode::ALL
    }

    fn decode(&mut self, sound: &[f32], ask: &Ask) -> Vec<Decode> {
        assert_eq!(sound.len(), ask.mode.samples());
        let shape = self.shapes.iter().find(|s| s.mode == ask.mode).expect("it has all modes");
        // The two of the contact of now are known, also when nobody said their call sign whole.
        self.calls.ours = [Some(&ask.me), ask.them.as_ref()].into_iter().flatten().filter(|c| !c.is_empty()).cloned().collect();
        CALLS.set(std::mem::take(&mut self.calls));
        let (mut seen, mut out) = (vec![], vec![]);
        // A weak message can be missed because the steps fall badly. Other steps find it.
        let looks: &[usize] = if ask.depth == Depth::Deep { &[0, 1, 2, 3] } else { &[0] };
        for i in looks {
            shape.look(sound, i * shape.step / 4, ask, &mut seen, &mut out);
        }
        self.calls = CALLS.take();
        out.sort_by(|a, b| a.hz.total_cmp(&b.hz));
        out
    }
}
