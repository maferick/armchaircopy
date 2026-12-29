//! What the signals of the slow modes look like. The known tones of JT65 are in the QEX article of 2005, those of JT9 in the
//! user guide of WSJT-X, and those of JT4, JT9 and WSPR in the descriptions by Andy Talbot, G4JNT.

use super::{blocks, chain};
use crate::mode::Mode;
use crate::packing72;

/// Where the known tone of JT9 is.
const JT9: [usize; 16] = [0, 1, 4, 9, 15, 22, 32, 34, 50, 51, 54, 59, 65, 72, 82, 84];
const JT65: &str = "100110001111110101000101100100011100111101101111000110101011001101010100100000011000000011010010110101010011001001000011111111";
const JT4: &str = "00001100011011001010000000110000000000001011011010111110100010010011111000101000111101100100011010101010111110\
    1010110101011100101101111000011011000111011101110010001101100100011111100110000110001011011110101";
const WSPR: &str = "110000001000111000100101111000000010010100000010110011010001101000011010101010010010110001101010001000001001001110110011\
    010001110000010100110000000110101100011000";

/// How the bits of the message are put into tones.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    /// Four tones: one bit is known, the other one is of the message.
    Pairs,
    /// One known tone and eight others, for three bits each.
    Eight,
    /// One known tone and 64 others, for six bits each.
    SixtyFour,
}

/// What a decoder needs to know about a mode.
#[derive(Clone, Debug)]
pub struct Shape {
    pub kind: Kind,
    /// For each symbol: whether it is one of the known ones. With [`Kind::Pairs`]: the known bit.
    pub known: Vec<bool>,
    /// Between two tones, in steps of one divided by the length of a symbol.
    pub apart: usize,
    /// Tones, with the empty ones between them.
    pub tones: usize,
    /// The length of a symbol, in samples at the rate of the decoder: so many samples for so many symbols.
    pub samples: usize,
    pub per: usize,
    /// Bits in a message.
    pub bits: usize,
}

fn pattern(s: &str) -> Vec<bool> {
    s.bytes().map(|b| b == b'1').collect()
}

pub fn shape_of(mode: Mode) -> Option<Shape> {
    let apart = mode.apart();
    Some(match mode {
        Mode::Ft8 | Mode::Ft4 => return None,
        Mode::Wspr => Shape { kind: Kind::Pairs, known: pattern(WSPR), apart, tones: 4, samples: 176 * 8192, per: 176, bits: 50 },
        Mode::Jt4(_) => Shape { kind: Kind::Pairs, known: pattern(JT4), apart, tones: 4, samples: 38 * 19_200, per: 266, bits: 72 },
        Mode::Jt9(_) => Shape { kind: Kind::Eight, known: (0..85).map(|i| JT9.contains(&i)).collect(), apart, tones: 9, samples: 108 * 6912, per: 108, bits: 72 },
        Mode::Jt65(_) => Shape { kind: Kind::SixtyFour, known: pattern(JT65), apart, tones: 66, samples: 655_360, per: 147, bits: 72 },
    })
}

impl Shape {
    /// The steps between two symbols, in hertz.
    pub fn step_hz(&self) -> f64 {
        self.per as f64 * crate::decoder::RATE as f64 / self.samples as f64
    }

    /// With the known part turned around. By the moon that stands for a report, "OOO": I hear you.
    pub fn turned(&self) -> Shape {
        Shape { known: self.known.iter().map(|k| !k).collect(), ..self.clone() }
    }

    /// The tones of a message.
    pub fn tones_of(&self, message: u128) -> Vec<usize> {
        match self.kind {
            Kind::Pairs => {
                let mut bits = chain::protect(message, self.bits);
                // JT4 has one symbol more, at the start.
                bits.splice(0..0, vec![0; self.known.len() - bits.len()]);
                self.known.iter().zip(bits).map(|(k, b)| usize::from(*k) + 2 * b as usize).collect()
            }
            Kind::Eight => {
                let mut bits = chain::protect(message, self.bits);
                bits.push(0);
                let mut data = bits.as_chunks::<3>().0.iter().map(|b| (b[0] << 2 | b[1] << 1 | b[2]) as usize).map(|v| 1 + (v ^ v >> 1));
                self.known.iter().map(|k| if *k { 0 } else { data.next().unwrap() }).collect()
            }
            Kind::SixtyFour => {
                let mut data = blocks::protect(message).into_iter().map(|v| 2 + v as usize);
                self.known.iter().map(|k| if *k { 0 } else { data.next().unwrap() }).collect()
            }
        }
    }
}

/// The bits of a text in a mode, and back.
pub fn pack(mode: Mode, text: &str) -> Option<u128> {
    if mode == Mode::Wspr { packing72::pack_wspr(text).map(u128::from) } else { packing72::pack(text) }
}

/// The end of a message that is sent with the known part turned around.
pub const OOO: &str = " OOO";

/// In which modes that is done.
pub fn has_ooo(mode: Mode) -> bool {
    matches!(mode, Mode::Jt65(_) | Mode::Jt4(_))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mode::Wide;

    /// The example of Andy Talbot, G4JNT: 207 symbols of two bits, four in a byte.
    #[test]
    fn jt4_as_in_its_description() {
        let bytes = "20DA3E50CCAA2D20 00826534C5D44AE1 25F406C075961814 6CEE55C4C7BB3786 F3F4A34529D9D9F2 40F163035FCB4816 8C7154CC";
        let digits: Vec<u32> = bytes.chars().filter_map(|c| c.to_digit(16)).collect();
        let symbols: Vec<usize> = digits.iter().flat_map(|d| [(d >> 2) as usize, (d & 3) as usize]).take(207).collect();
        let shape = shape_of(Mode::Jt4(Wide::A)).unwrap();
        // He typed a space in front.
        let message = 0xd7_f070_ab14_46e2_8313;
        assert_eq!(packing72::unpack(message).as_deref(), Some("G4JNT IO90IV"));
        assert_eq!(shape.tones_of(message), symbols);
    }

    #[test]
    fn sizes() {
        for (mode, symbols, known, seconds) in [
            (Mode::Wspr, 162, 63, 110.592), (Mode::Jt4(Wide::A), 207, 103, 47.31), (Mode::Jt9(Wide::A), 85, 16, 48.96), (Mode::Jt65(Wide::B), 126, 63, 46.81),
        ] {
            let s = shape_of(mode).unwrap();
            assert_eq!((s.known.len(), s.known.iter().filter(|k| **k).count()), (symbols, known), "{mode:?}");
            assert!((symbols as f64 / s.step_hz() - seconds).abs() < 0.01 && (mode.symbol_s() - 1.0 / s.step_hz()).abs() < 1e-9);
        }
    }
}
