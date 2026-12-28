//! Draws a screen straight to a picture, without a window and without the graphics card.
//!
//! egui turns a screen into triangles, and the window gives those to the graphics card. This does the same
//! work on the processor. It is slow, and that does not matter for a few pictures.

use std::collections::HashMap;

use eframe::egui::epaint::{ClippedPrimitive, ImageData, ImageDelta, Mesh, Primitive, Vertex};
use eframe::egui::{Color32, ColorImage, FullOutput, Context, Rect, TextureId};

#[derive(Default)]
pub struct Painter {
    textures: HashMap<TextureId, ColorImage>,
}

impl Painter {
    /// Takes what is new in the fonts and pictures. Has to see every frame, because each brings only changes.
    pub fn update(&mut self, out: &mut FullOutput) {
        for (id, deltas) in &out.textures_delta.set {
            deltas.iter().for_each(|d| self.set(*id, d));
        }
        // egui insists that somebody says they are done with it.
        out.textures_delta.clear();
    }

    fn set(&mut self, id: TextureId, d: &ImageDelta) {
        let ImageData::Color(new) = &d.image;
        let Some([x, y]) = d.pos else {
            self.textures.insert(id, new.as_ref().clone());
            return;
        };
        let Some(old) = self.textures.get_mut(&id) else { return };
        let width = old.resolution()[0];
        for (row, line) in new.pixels().chunks_exact(new.resolution()[0]).enumerate() {
            old.pixels_mut()[(y + row) * width + x..][..line.len()].copy_from_slice(line);
        }
    }

    /// The finished picture, `scale` pixels to a point.
    pub fn draw(&self, ctx: &Context, out: FullOutput, size: [usize; 2], scale: f32) -> ColorImage {
        let mut image = ColorImage::filled(size, Color32::BLACK);
        for ClippedPrimitive { clip_rect, primitive } in ctx.tessellate(out.shapes, scale) {
            if let Primitive::Mesh(mesh) = primitive {
                self.mesh(&mut image, &mesh, clip_rect * scale, scale);
            }
        }
        image
    }

    fn mesh(&self, image: &mut ColorImage, mesh: &Mesh, clip: Rect, scale: f32) {
        let Some(texture) = self.textures.get(&mesh.texture_id) else { return };
        for i in mesh.indices.as_chunks::<3>().0 {
            triangle(image, i.map(|i| mesh.vertices[i as usize]), texture, clip, scale);
        }
    }
}

/// The color of a texture between its pixels, as four numbers from 0 to 255.
fn look_up(t: &ColorImage, u: f32, v: f32) -> [f32; 4] {
    let [w, h] = t.resolution();
    let (x, y) = (u * w as f32 - 0.5, v * h as f32 - 0.5);
    let (fx, fy) = (x - x.floor(), y - y.floor());
    let at = |dx: i64, dy: i64| {
        let x = (x.floor() as i64 + dx).clamp(0, w as i64 - 1) as usize;
        let y = (y.floor() as i64 + dy).clamp(0, h as i64 - 1) as usize;
        t.pixels()[y * w + x].to_array()
    };
    let (a, b, c, d) = (at(0, 0), at(1, 0), at(0, 1), at(1, 1));
    std::array::from_fn(|i| {
        let mix = |a: u8, b: u8, f: f32| a as f32 + (b as f32 - a as f32) * f;
        mix(a[i], b[i], fx) * (1.0 - fy) + mix(c[i], d[i], fx) * fy
    })
}

fn triangle(image: &mut ColorImage, corners: [Vertex; 3], texture: &ColorImage, clip: Rect, scale: f32) {
    let p = corners.map(|c| (c.pos.x * scale, c.pos.y * scale));
    let side = |a: (f32, f32), b: (f32, f32), x: f32, y: f32| (b.0 - a.0) * (y - a.1) - (b.1 - a.1) * (x - a.0);
    let area = side(p[0], p[1], p[2].0, p[2].1);
    if area == 0.0 || !area.is_finite() {
        return;
    }
    let [w, h] = image.resolution();
    let range = |v: [f32; 3], low: f32, high: f32, most: usize| {
        let from = v.iter().copied().fold(f32::MAX, f32::min).max(low.round()).max(0.0);
        let to = v.iter().copied().fold(f32::MIN, f32::max).min(high.round()).min(most as f32);
        from.floor() as usize..to.ceil().max(0.0) as usize
    };
    // An edge that two triangles share belongs to only one of them, or half-clear parts would show a line.
    let owns = |a: (f32, f32), b: (f32, f32)| {
        let (dx, dy) = if area > 0.0 { (b.0 - a.0, b.1 - a.1) } else { (a.0 - b.0, a.1 - b.1) };
        dy < 0.0 || dy == 0.0 && dx > 0.0
    };
    let edges = [(p[1], p[2]), (p[2], p[0]), (p[0], p[1])];
    let owned = edges.map(|(a, b)| owns(a, b));
    let (left, right) = (clip.min.x.round(), clip.max.x.round());
    let (top, bottom) = (clip.min.y.round(), clip.max.y.round());
    let colors = corners.map(|c| c.color.to_array().map(f32::from));
    for y in range(p.map(|p| p.1), top, bottom, h) {
        for x in range(p.map(|p| p.0), left, right, w) {
            let (cx, cy) = (x as f32 + 0.5, y as f32 + 0.5);
            if cx < left || cx > right || cy < top || cy > bottom {
                continue;
            }
            let part = edges.map(|(a, b)| side(a, b, cx, cy) / area);
            if (0..3).any(|i| part[i] < 0.0 || part[i] == 0.0 && !owned[i]) {
                continue;
            }
            let mix = |f: &dyn Fn(usize) -> f32| (0..3).map(|i| part[i] * f(i)).sum::<f32>();
            let texel = look_up(texture, mix(&|i| corners[i].uv.x), mix(&|i| corners[i].uv.y));
            let pixel = &mut image.pixels_mut()[y * w + x];
            let under = pixel.to_array();
            let over: [f32; 4] = std::array::from_fn(|n| mix(&|i| colors[i][n]) * texel[n] / 255.0);
            let see = 1.0 - over[3] / 255.0;
            let out: [u8; 4] = std::array::from_fn(|n| (over[n] + under[n] as f32 * see).round().clamp(0.0, 255.0) as u8);
            *pixel = Color32::from_rgba_premultiplied(out[0], out[1], out[2], out[3]);
        }
    }
}
