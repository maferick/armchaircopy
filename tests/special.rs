//! The messages of contests and expeditions, from text to sound and back.

use armchaircopy::decoder::{Ask, Decoder, Depth, Ft8Lib, Own, RATE};
use armchaircopy::mode::Mode;
use armchaircopy::tones::sound_of;

#[test]
fn come_back_as_they_were_sent() {
    let texts = [
        "K1ABC RR73; W9XYZ <KH1/KH7Z> -08",
        "W9XYZ K1ABC R 2B EMA",
        "WA9XYZ KA1ABC 17F NB",
        "TU; W9XYZ K1ABC R 579 MA",
        "K1ABC G3AAA 529 0013",
        "<PA3XYZ> <G4ABC/P> R 590003 IO91NP",
        // Those of a normal contact did not change.
        "K1ABC W9XYZ R-12",
        "CQ PA0BWL AA00",
    ];
    for mode in Mode::QUICK {
        let mut sound = vec![0f32; mode.samples()];
        let start = (mode.starts_ms() * RATE as i64 / 1000) as usize;
        for (i, text) in texts.iter().enumerate() {
            let one = sound_of(mode, text, 400.0 + 300.0 * i as f64, RATE).unwrap_or_else(|| panic!("{text}"));
            for (s, v) in sound[start..].iter_mut().zip(one) {
                *s += v * 0.05;
            }
        }
        let mut noise = 1u32;
        for s in &mut sound {
            noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            *s += (noise >> 16) as f32 / 65_536.0 * 0.02 - 0.01;
        }
        let ask = Ask { mode, me: "PA3XYZ".into(), them: Some("KH1/KH7Z".into()), special: true, ..Ask::default() };
        let mut sent: Vec<String> = texts.iter().map(|t| t.replace("<G4ABC/P>", "<...>")).collect();
        sent.sort();
        for mut decoder in [Box::new(Own::patient()) as Box<dyn Decoder>, Box::new(Ft8Lib::new())] {
            let mut found: Vec<String> = decoder.decode(&sound, &ask).into_iter().map(|d| d.text).collect();
            found.sort();
            assert_eq!(found, sent, "{}", mode.name());
        }
    }
}

/// The expedition says its whole call sign in one message, and only a number for it in another of the same period.
#[test]
fn a_number_and_its_call_sign_in_one_period() {
    let mut sound = vec![0f32; Mode::Ft8.samples()];
    for (text, hz) in [("K1ABC RR73; W9XYZ <KH1/KH7Z> -08", 360.0), ("CQ KH1/KH7Z", 420.0)] {
        let one = sound_of(Mode::Ft8, text, hz, RATE).unwrap();
        sound[6000..].iter_mut().zip(one).for_each(|(s, v)| *s += v * 0.05);
    }
    let found = Own::patient().decode(&sound, &Ask::default());
    assert_eq!(found.iter().map(|d| d.text.as_str()).collect::<Vec<_>>(), ["K1ABC RR73; W9XYZ <KH1/KH7Z> -08", "CQ KH1/KH7Z"]);
}

/// Not shown when neither call sign is known, and shown as soon as one is.
#[test]
fn a_message_without_any_call_sign_is_not_shown() {
    for mode in Mode::QUICK {
        let mut sound = vec![0f32; mode.samples()];
        let one = sound_of(mode, "<PA3XYZ> <G4ABC/P> R 590003 IO91NP", 900.0, RATE).unwrap();
        let start = (mode.starts_ms() * RATE as i64 / 1000) as usize;
        sound[start..].iter_mut().zip(one).for_each(|(s, v)| *s += v * 0.05);
        let read = |me: &str| {
            let found = Own::patient().decode(&sound, &Ask { mode, me: me.into(), special: true, ..Ask::default() });
            found.into_iter().map(|d| d.text).collect::<Vec<_>>()
        };
        assert!(read("").is_empty());
        assert_eq!(read("PA3XYZ"), ["<PA3XYZ> <...> R 590003 IO91NP"]);
    }
}

/// In a contest its messages may be weaker, and noise still gives none.
#[test]
fn weak_ones_in_a_contest() {
    let sound = |text: Option<&str>, seed: u32| {
        let mut sound = vec![0f32; Mode::Ft8.samples()];
        if let Some(text) = text {
            let one = sound_of(Mode::Ft8, text, 1200.0, RATE).unwrap();
            // 21 dB below noise of one, in 2500 Hz.
            let volume = (2.0 * 10f32.powf(-2.1) * 2500.0 / 6000.0).sqrt();
            sound[6000..].iter_mut().zip(one).for_each(|(s, v)| *s += v * volume);
        }
        let mut n = seed.wrapping_mul(2_654_435_761) | 1;
        let mut even = || {
            n ^= n << 13;
            n ^= n >> 17;
            n ^= n << 5;
            n as f32 / u32::MAX as f32
        };
        for s in &mut sound {
            *s = 0.05 * (*s + (0..12).map(|_| even()).sum::<f32>() - 6.0);
        }
        sound
    };
    let count = |special: bool, text: Option<&str>, times: u32| {
        let ask = Ask { special, depth: Depth::Deep, me: "PA0BWL".into(), them: Some("K1ABC".into()), ..Ask::default() };
        let found = (1..=times).flat_map(|seed| Own::patient().decode(&sound(text, seed), &ask));
        found.inspect(|d| assert_eq!(Some(d.text.as_str()), text)).count()
    };
    for text in ["PA0BWL K1ABC R 2B EMA", "PA0BWL K1ABC 579 MA", "<PA0BWL> <K1ABC> 520013 FN42AB", "K1ABC RR73; PA0BWL <K1ABC> -20"] {
        let (on, off) = (count(true, Some(text), 24), count(false, Some(text), 24));
        println!("{text}: {on} in a contest, {off} otherwise, of 24");
        assert!(on >= off && on >= 6, "{text}: {on} and {off}");
    }
    assert_eq!(count(true, None, 100), 0);
}
