//! The messages of contests and expeditions, from text to sound and back.

use armchaircopy::decoder::{Ask, Decoder, Ft8Lib, RATE};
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
    for mode in Mode::ALL {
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
        let ask = Ask { mode, me: "PA3XYZ".into(), them: Some("KH1/KH7Z".into()), ..Ask::default() };
        let mut found: Vec<String> = Ft8Lib::new().decode(&sound, &ask).into_iter().map(|d| d.text).collect();
        let mut sent: Vec<String> = texts.iter().map(|t| t.replace("<G4ABC/P>", "<...>")).collect();
        found.sort();
        sent.sort();
        assert_eq!(found, sent, "{}", mode.name());
    }
}
