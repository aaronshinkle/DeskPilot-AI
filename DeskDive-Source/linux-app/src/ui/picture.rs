//! Draws a frame into a picture file without a screen, so that the look can be checked on any
//! system. Only for tests: `cargo test pictures -- --ignored`, see `docs/linux-app.md`.
use egui::{Color32, ImageData, TextureId, epaint::Primitive};
use std::{collections::HashMap, path::Path};

/// The textures of one context. They arrive piece by piece, frame after frame.
#[derive(Default)]
pub struct Painter(HashMap<TextureId, ([usize; 2], Vec<Color32>)>);

impl Painter {
    pub fn learn(&mut self, delta: &egui::TexturesDelta) {
        for (id, part) in &delta.set {
            let (size, pixels) = match &part.image {
                ImageData::Color(i) => (i.size, i.pixels.clone()),
                ImageData::Font(i) => (i.size, i.srgba_pixels(None).collect()),
            };
            let Some([x, y]) = part.pos else {
                self.0.insert(*id, (size, pixels));
                continue;
            };
            let (whole, all) = self.0.get_mut(id).unwrap();
            for row in 0..size[1] {
                let at = (y + row) * whole[0] + x;
                all[at..at + size[0]].copy_from_slice(&pixels[row * size[0]..][..size[0]]);
            }
        }
    }

    pub fn save(&self, ctx: &egui::Context, out: egui::FullOutput, size: [usize; 2], file: &Path) {
        let mut picture = vec![[0.0_f32; 3]; size[0] * size[1]];
        for part in ctx.tessellate(out.shapes, 1.0) {
            let Primitive::Mesh(mesh) = part.primitive else { continue };
            let part_clip = part.clip_rect;
            let (tex_size, tex) = &self.0[&mesh.texture_id];
            for t in mesh.indices.chunks_exact(3) {
                let v = [0, 1, 2].map(|n| mesh.vertices[t[n] as usize]);
                let [a, b, c] = v.map(|v| v.pos);
                let area = (b - a).x * (c - a).y - (b - a).y * (c - a).x;
                if area == 0.0 {
                    continue;
                }
                let low = a.min(b).min(c).max(part.clip_rect.min).max(egui::Pos2::ZERO);
                let high = a.max(b).max(c).min(part.clip_rect.max);
                for y in low.y as usize..(high.y.ceil().max(0.0) as usize).min(size[1]) {
                    for x in low.x as usize..(high.x.ceil().max(0.0) as usize).min(size[0]) {
                        let p = egui::pos2(x as f32 + 0.5, y as f32 + 0.5);
                        let part = |m: egui::Pos2, n: egui::Pos2| {
                            ((n - m).x * (p - m).y - (n - m).y * (p - m).x) / area
                        };
                        let w = [part(b, c), part(c, a), part(a, b)];
                        let inside = p.x < part_clip.max.x && p.y < part_clip.max.y;
                        if w.iter().any(|w| *w < 0.0) || !inside {
                            continue;
                        }
                        let mix = |f: &dyn Fn(usize) -> f32| (0..3).map(|n| w[n] * f(n)).sum::<f32>();
                        let texel = |f: f32, n: usize| ((f * n as f32) as usize).min(n - 1);
                        let u = texel(mix(&|n| v[n].uv.x), tex_size[0]);
                        let t = tex[texel(mix(&|n| v[n].uv.y), tex_size[1]) * tex_size[0] + u];
                        let color = |c: usize| mix(&|n| f32::from(v[n].color[c])) * f32::from(t[c]) / 255.0;
                        let rest = 1.0 - color(3) / 255.0;
                        let pixel = &mut picture[y * size[0] + x];
                        for (c, value) in pixel.iter_mut().enumerate() {
                            *value = color(c) + *value * rest;
                        }
                    }
                }
            }
        }
        let bytes: Vec<u8> = picture.iter().flatten().map(|v| v.clamp(0.0, 255.0) as u8).collect();
        let to = std::fs::File::create(file).unwrap();
        image::codecs::jpeg::JpegEncoder::new_with_quality(to, 95)
            .encode(&bytes, size[0] as u32, size[1] as u32, image::ExtendedColorType::Rgb8)
            .unwrap();
    }
}
