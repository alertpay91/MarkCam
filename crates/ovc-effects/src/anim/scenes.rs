//! Scenes for teaching opposites: hot, night, light / dark, fast / slow.

use std::f32::consts::TAU;

use super::festive::{dot, halo, hash, smooth};
use super::*;

impl Anim {
    /// A scorching day: warm light, a big sun in the corner, the air shimmering.
    pub(super) fn hot_day(&mut self, px: &mut [u8], w: usize, h: usize, amount: f32) {
        let t = self.t;
        let s = h as f32 / 720.0;
        ColorMatrix::channels([1.12, 0.98, 0.78], [16.0, 5.0, -6.0]).mix(0.45 + 0.55 * amount).apply_in_place(&mut px[..w * h * 4]);
        // Shimmer: rows slide a little, more toward the bottom.
        let mut row = vec![0u8; w * 4];
        for y in 0..h {
            let v = y as f32 / h as f32;
            let sh = ((y as f32 / s * 0.09 - t * 5.0).sin() + (y as f32 / s * 0.037 + t * 3.1).sin()) * (0.4 + 1.6 * v) * amount * s;
            let k = (sh.round() as isize).clamp(-(w as isize) + 1, w as isize - 1);
            if k == 0 {
                continue;
            }
            let line = &mut px[y * w * 4..(y + 1) * w * 4];
            row.copy_from_slice(line);
            for x in 0..w {
                let sx = (x as isize + k).clamp(0, w as isize - 1) as usize;
                line[x * 4..x * 4 + 4].copy_from_slice(&row[sx * 4..sx * 4 + 4]);
            }
        }
        let (cx, cy, r) = (w as f32 * 0.9, h as f32 * 0.13, 58.0 * s);
        halo(px, w, h, cx, cy, r * (4.6 + 0.3 * (t * 1.7).sin()), [255, 196, 80], 210.0);
        for k in 0..12 {
            let a = k as f32 * TAU / 12.0 + t * 0.25;
            let far = r * if k % 2 == 0 { 1.75 } else { 1.5 } + (t * 3.0 + k as f32).sin() * 3.0 * s;
            let (sn, cs) = a.sin_cos();
            soft_line(px, w, h, cx + cs * r * 1.2, cy + sn * r * 1.2, cx + cs * far, cy + sn * far, 9.0 * s, [255, 190, 40], 240);
        }
        dot(px, w, h, cx, cy, r, [255, 200, 50], 255);
        dot(px, w, h, cx - r * 0.12, cy - r * 0.14, r * 0.72, [255, 222, 96], 200);
    }

    /// Night: a dark sky with a crescent moon, stars and now and then a shooting star.
    pub(super) fn night(&mut self, px: &mut [u8], w: usize, h: usize, amount: f32) {
        let t = self.t;
        let (wf, hf) = (w as f32, h as f32);
        let s = hf / 720.0;
        ColorMatrix::channels([0.66, 0.74, 0.96], [0.0, 0.0, 8.0]).mix(0.5 + 0.5 * amount).apply_in_place(&mut px[..w * h * 4]);
        let (cx, cy, r) = (wf * 0.89, hf * 0.15, 56.0 * s);
        self.night_sky(px, w, h, 130.0 + 90.0 * amount);
        for i in 0..60 {
            let g = 0.35 + 0.65 * (t * (0.6 + hash(i)) + hash(i + 50) * TAU).sin().abs();
            let (x, y) = (hash(i + 400) * wf, hash(i + 500).powi(2) * 0.6 * hf);
            // Not on the moon.
            if (x - cx).powi(2) + (y - cy).powi(2) > (r * 1.3).powi(2) {
                sparkle(px, w, h, x, y, (3.5 + 7.0 * hash(i + 600).powi(2)) * s, [240, 244, 255], (240.0 * g) as u32);
            }
        }
        halo(px, w, h, cx, cy, r * 3.0, [190, 205, 255], 130.0);
        // The crescent: a disc without the part a second disc covers.
        let (ox, oy) = (cx + r * 0.48, cy - r * 0.2);
        let (x0, x1) = ((cx - r - 1.0).max(0.0) as usize, ((cx + r + 2.0).max(0.0) as usize).min(w));
        let (y0, y1) = ((cy - r - 1.0).max(0.0) as usize, ((cy + r + 2.0).max(0.0) as usize).min(h));
        for y in y0..y1 {
            for x in x0..x1 {
                let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
                let disc = (r + 0.5 - ((fx - cx).powi(2) + (fy - cy).powi(2)).sqrt()).clamp(0.0, 1.0);
                let cut = (((fx - ox).powi(2) + (fy - oy).powi(2)).sqrt() - r * 0.86 + 0.5).clamp(0.0, 1.0);
                blend(px, (y * w + x) * 4, [255, 240, 190], (255.0 * disc * cut) as u32);
            }
        }
        let go = (t % 7.0) / 0.9;
        if go < 1.0 {
            let n = (t / 7.0) as usize;
            let (x, y) = ((0.1 + 0.4 * hash(n + 9)) * wf + go * 0.3 * wf, (0.05 + 0.1 * hash(n + 19)) * hf + go * 0.12 * hf);
            let a = (go * std::f32::consts::PI).sin();
            soft_line(px, w, h, x - 110.0 * s, y - 25.0 * s, x, y, 2.2 * s, [225, 234, 255], (200.0 * a) as u32);
            halo(px, w, h, x, y, 13.0 * s, [255, 255, 255], 255.0 * a);
        }
    }

    /// Bright light: the picture lifted, a glow falling from above.
    pub(super) fn bright(&mut self, px: &mut [u8], w: usize, h: usize, amount: f32) {
        ColorMatrix::channels([1.16, 1.15, 1.08], [14.0, 13.0, 8.0]).mix(0.4 + 0.6 * amount).apply_in_place(&mut px[..w * h * 4]);
        let (mw, mh) = (w / LIGHT_CELL + 2, h / LIGHT_CELL + 2);
        let mut map = std::mem::take(&mut self.fog);
        map.clear();
        for j in 0..mh {
            let v = j as f32 / mh as f32;
            for i in 0..mw {
                let u = i as f32 / mw as f32 - 0.5;
                // A fan of soft beams from above the picture.
                let a = u / (v + 0.35);
                let beam = 0.75 + 0.25 * (a * 16.0 + self.t * 0.4).sin();
                map.push((1.0 - smooth(0.0, 0.8, v)) * beam * (90.0 + 80.0 * amount));
            }
        }
        apply_light_map(px, w, h, &map, mw, Light::Screen([255, 250, 225]));
        self.fog = map;
    }

    /// In the dark with a flashlight: only a slowly wandering circle is lit.
    pub(super) fn flashlight(&mut self, px: &mut [u8], w: usize, h: usize, amount: f32) {
        let t = self.t;
        let (wf, hf) = (w as f32, h as f32);
        let (cx, cy) = (wf * (0.5 + 0.2 * (t * 0.7).sin()), hf * (0.47 + 0.13 * (t * 1.05 + 0.6).sin()));
        let r = hf * 0.3;
        let (mw, mh) = (w / LIGHT_CELL + 2, h / LIGHT_CELL + 2);
        let mut map = std::mem::take(&mut self.fog);
        map.clear();
        let dark = 205.0 + 45.0 * amount;
        for j in 0..mh {
            for i in 0..mw {
                let (dx, dy) = ((i * LIGHT_CELL) as f32 - cx, (j * LIGHT_CELL) as f32 - cy);
                map.push(dark * smooth(r * 0.78, r * 1.12, (dx * dx + dy * dy).sqrt()));
            }
        }
        apply_light_map(px, w, h, &map, mw, Light::Over([4, 6, 14]));
        self.fog = map;
        halo(px, w, h, cx, cy, r * 1.05, [255, 240, 200], 60.0);
    }

    /// Comic speed lines rushing in from the edges.
    pub(super) fn speed(&mut self, px: &mut [u8], w: usize, h: usize, amount: f32) {
        let (cx, cy) = (w as f32 * 0.5, h as f32 * 0.5);
        let s = h as f32 / 720.0;
        // A new set of lines 14 times a second.
        let beat = (self.t * 14.0) as usize;
        let n = (50.0 + 70.0 * amount) as usize;
        for i in 0..n {
            let id = beat.wrapping_mul(131).wrapping_add(i * 3);
            let a = (i as f32 + hash(id)) / n as f32 * TAU;
            let (sn, cs) = a.sin_cos();
            let (rx, ry) = (cx * 1.45, cy * 1.45);
            let near = 0.56 + 0.3 * hash(id + 1);
            let (x0, y0, x1, y1) = (cx + cs * rx * near, cy + sn * ry * near, cx + cs * rx, cy + sn * ry);
            let wide = (2.0 + 7.0 * hash(id + 2)) * s;
            let (mx, my) = ((x0 + x1) * 0.5, (y0 + y1) * 0.5);
            // Pointed toward the middle: thin all the way, thicker outside.
            soft_line(px, w, h, x0, y0, x1, y1, (wide * 0.35).max(1.0), [255, 255, 255], 215);
            soft_line(px, w, h, mx, my, x1, y1, wide, [255, 255, 255], 215);
        }
    }

    /// Slow motion: every movement leaves a soft trail (`heat` keeps the picture so far).
    pub(super) fn slow_motion(&mut self, px: &mut [u8], w: usize, h: usize, dt: f32, amount: f32) {
        let n = w * h * 4;
        if self.heat.len() != n {
            self.heat = px[..n].to_vec();
            return;
        }
        let k = ((1.0 - (-dt / (0.08 + 0.34 * amount)).exp()) * 256.0) as i32;
        for (p, m) in px[..n].iter_mut().zip(self.heat.iter_mut()) {
            let d = (*p as i32 - *m as i32) * k;
            // Rounded away from zero, so that a trail always fades out completely.
            let step = if k == 0 { 0 } else if d > 0 { (d + 255) >> 8 } else { -((255 - d) >> 8) };
            *m = (*m as i32 + step) as u8;
            *p = *m;
        }
    }
}
