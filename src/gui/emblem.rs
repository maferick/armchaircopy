// The icon, drawn rather than shipped as a file. build.rs reads this file too, for the icon of the program file.

/// A piece of waterfall with one signal in it, n points wide and high: red, green, blue and how solid.
pub fn draw(n: usize) -> Vec<u8> {
    let mut rgba = Vec::with_capacity(n * n * 4);
    let step = 64.0 / n as f32;
    for i in 0..n * n {
        let at = |i: usize| (i as f32 + 0.5) * step - 32.0;
        let (x, y) = (at(i % n), at(i / n));
        // Eight tones, as in FT8, each a short stripe.
        let tone = [3, 1, 4, 0, 6, 5, 2, 7][i / n * 8 / n] as f32;
        let on = (x - (tone - 3.5) * 5.5).abs() < 3.5 && x.hypot(y) < 26.0;
        let [r, g, b]: [u8; 3] = if on { [0xB0, 0x8D, 0x3C] } else { [0x14, 0x25, 0x2F] };
        let solid = (((31.5 - x.hypot(y)) / step).clamp(0.0, 1.0) * 255.0) as u8;
        rgba.extend([r, g, b, solid]);
    }
    rgba
}
