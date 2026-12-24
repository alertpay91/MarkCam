//! Christmas and New Year overlays. They keep to the edges and the upper part of the
//! picture (or stay see-through), so the face is never covered, and carry no lettering:
//! the picture may be mirrored afterwards.

use std::f32::consts::TAU;

use super::*;

const WARM: [u8; 3] = [255, 206, 120];
const GOLD: [[u8; 3]; 4] = [[255, 205, 90], [255, 226, 150], [232, 170, 60], [255, 244, 214]];
const BULBS: [[u8; 3]; 5] = [[255, 72, 60], [255, 196, 70], [70, 220, 110], [80, 160, 255], [255, 110, 200]];

/// A steady pseudo-random number in 0..1 for item `i` (same every frame).
pub(super) fn hash(i: usize) -> f32 {
    let v = (i as u32).wrapping_add(1).wrapping_mul(2_654_435_761);
    ((v ^ (v >> 15)).wrapping_mul(2_246_822_519) >> 8) as f32 / (1u32 << 24) as f32
}

pub(super) fn smooth(a: f32, b: f32, v: f32) -> f32 {
    let t = ((v - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Pixel box around a circle, clipped to the frame: (x0, x1, y0, y1).
fn bounds(w: usize, h: usize, cx: f32, cy: f32, r: f32) -> (usize, usize, usize, usize) {
    (
        (cx - r).floor().max(0.0) as usize,
        ((cx + r).ceil().max(0.0) as usize).min(w),
        (cy - r).floor().max(0.0) as usize,
        ((cy + r).ceil().max(0.0) as usize).min(h),
    )
}

/// Soft halo of light of radius `r`.
#[allow(clippy::too_many_arguments)]
pub(super) fn halo(px: &mut [u8], w: usize, h: usize, cx: f32, cy: f32, r: f32, color: [u8; 3], alpha: f32) {
    let (x0, x1, y0, y1) = bounds(w, h, cx, cy, r);
    let inv = 1.0 / (r * r).max(0.01);
    for y in y0..y1 {
        let dy = y as f32 + 0.5 - cy;
        for x in x0..x1 {
            let dx = x as f32 + 0.5 - cx;
            let k = 1.0 - (dx * dx + dy * dy) * inv;
            if k > 0.0 {
                screen(px, (y * w + x) * 4, color, ((k * k * k * alpha) as u32).min(255));
            }
        }
    }
}

/// Solid anti-aliased dot.
#[allow(clippy::too_many_arguments)]
pub(super) fn dot(px: &mut [u8], w: usize, h: usize, cx: f32, cy: f32, r: f32, color: [u8; 3], alpha: u32) {
    let (x0, x1, y0, y1) = bounds(w, h, cx, cy, r + 1.0);
    for y in y0..y1 {
        for x in x0..x1 {
            let d = ((x as f32 + 0.5 - cx).powi(2) + (y as f32 + 0.5 - cy).powi(2)).sqrt();
            blend(px, (y * w + x) * 4, color, (alpha as f32 * (r + 0.5 - d).clamp(0.0, 1.0)) as u32);
        }
    }
}

/// An out-of-focus light: an even disc with a slightly brighter rim.
#[allow(clippy::too_many_arguments)]
fn bokeh(px: &mut [u8], w: usize, h: usize, cx: f32, cy: f32, r: f32, color: [u8; 3], alpha: f32) {
    let (x0, x1, y0, y1) = bounds(w, h, cx, cy, r);
    let inv = 1.0 / (r * r).max(0.01);
    let edge = (r * 0.12).max(1.0);
    for y in y0..y1 {
        let dy = y as f32 + 0.5 - cy;
        for x in x0..x1 {
            let dx = x as f32 + 0.5 - cx;
            let d2 = (dx * dx + dy * dy) * inv;
            if d2 < 1.0 {
                let rim = ((1.0 - d2) * r * 0.5 / edge).min(1.0);
                screen(px, (y * w + x) * 4, color, ((0.5 + 0.5 * d2 * d2) * rim * alpha) as u32);
            }
        }
    }
}

/// A six-armed ice crystal; `tilt` (-1..1) squashes it like a flake turning in the air.
#[allow(clippy::too_many_arguments)]
fn crystal(px: &mut [u8], w: usize, h: usize, cx: f32, cy: f32, r: f32, angle: f32, tilt: f32, style: usize, alpha: u32) {
    let sq = 0.35 + 0.65 * tilt.abs();
    let width = (r * 0.085).max(1.1);
    let ice = [246, 251, 255];
    let mut line = |a: (f32, f32), b: (f32, f32), wd: f32| {
        soft_line(px, w, h, cx + a.0 * sq, cy + a.1, cx + b.0 * sq, cy + b.1, wd, ice, alpha);
    };
    // Side twigs: where along the arm, and how long.
    let twigs: &[(f32, f32)] = match style % 3 {
        0 => &[(0.45, 0.34), (0.7, 0.24)],
        1 => &[(0.35, 0.2), (0.6, 0.36)],
        _ => &[(0.3, 0.26), (0.52, 0.3), (0.75, 0.18)],
    };
    for k in 0..6 {
        let a = angle + k as f32 * TAU / 6.0;
        let (s, c) = a.sin_cos();
        line((0.0, 0.0), (c * r, s * r), width);
        for &(at, len) in twigs {
            let p = (c * r * at, s * r * at);
            for side in [-1.0f32, 1.0] {
                let (s2, c2) = (a + side * TAU / 6.0).sin_cos();
                line(p, (p.0 + c2 * r * len, p.1 + s2 * r * len), width * 0.85);
            }
        }
    }
}

/// Height of a hanging string at `x`: `n` even swags, `sag` deep, fixed at `top`.
fn swag(x: f32, w: f32, n: f32, top: f32, sag: f32) -> f32 {
    let u = (x / w * n).rem_euclid(1.0);
    top + sag * 4.0 * u * (1.0 - u)
}

/// A pine garland along the top edge.
fn garland(px: &mut [u8], w: usize, h: usize, s: f32) {
    let wf = w as f32;
    let step = 2.6 * s.max(0.4);
    const GREEN: [[u8; 3]; 4] = [[18, 66, 38], [28, 92, 50], [44, 118, 62], [74, 148, 84]];
    // Darker needles first, lighter ones on top.
    for (layer, pair) in GREEN.chunks(2).enumerate() {
        let n = (wf / step) as usize + 2;
        for i in 0..n {
            let id = i * 4 + layer * 100_003;
            let x = i as f32 * step;
            let y = swag(x, wf, 4.0, 2.0 * s, 20.0 * s);
            for k in 0..2 {
                let a = hash(id + k) * TAU;
                let len = (13.0 + 12.0 * hash(id + k + 2)) * s * if layer == 0 { 1.15 } else { 0.9 };
                soft_line(px, w, h, x, y, x + a.cos() * len, y + a.sin() * len, (1.9 * s).max(1.0), pair[k], 235);
            }
        }
    }
}

/// A shiny glass bauble with its cap.
#[allow(clippy::too_many_arguments)]
fn bauble(px: &mut [u8], w: usize, h: usize, cx: f32, cy: f32, r: f32, color: [u8; 3], shine: f32) {
    rect(px, w, h, cx, cy - r * 1.08, r * 0.42, r * 0.3, [226, 182, 84], 255);
    let (x0, x1, y0, y1) = bounds(w, h, cx, cy, r + 1.0);
    for y in y0..y1 {
        for x in x0..x1 {
            let (dx, dy) = ((x as f32 + 0.5 - cx) / r, (y as f32 + 0.5 - cy) / r);
            let d2 = dx * dx + dy * dy;
            let cov = ((1.0 - d2.sqrt()) * r + 0.5).clamp(0.0, 1.0);
            if cov <= 0.0 {
                continue;
            }
            let z = (1.0 - d2).max(0.0).sqrt();
            // Light from the upper left, a glint, and light bounced back at the lower rim.
            let lit = (0.3 + 0.8 * (-0.45 * dx - 0.6 * dy + 0.66 * z)).clamp(0.16, 1.15);
            let glint = (1.0 - ((dx + 0.36).powi(2) + (dy + 0.42).powi(2)) * 9.0).max(0.0).powi(2) * 235.0 * shine;
            let bounce = (0.5 * dx + 0.6 * dy).max(0.0) * d2 * d2 * 70.0;
            let c = color.map(|k| (k as f32 * lit + glint + bounce).min(255.0) as u8);
            blend(px, (y * w + x) * 4, c, (250.0 * cov) as u32);
        }
    }
}

/// A shape of the sleigh, in its own units: a thick line or a dot.
enum Shape {
    L(f32, f32, f32, f32, f32),
    D(f32, f32, f32),
}
use Shape::{D, L};

/// Draw shapes at (ox, oy), `u` px per unit: a dark rim under gold, so that it shows on
/// a white wall and in a dark room alike.
#[allow(clippy::too_many_arguments)]
fn shapes(px: &mut [u8], w: usize, h: usize, ox: f32, oy: f32, u: f32, list: &[Shape], color: [u8; 3]) {
    for (grow, col, a) in [((u * 0.05).max(1.4), [92, 48, 10], 130u32), (0.0, color, 255)] {
        for sh in list {
            match *sh {
                L(x0, y0, x1, y1, wd) => {
                    soft_line(px, w, h, ox + x0 * u, oy + y0 * u, ox + x1 * u, oy + y1 * u, (wd * u).max(1.3) + grow * 2.0, col, a)
                }
                D(x, y, r) => dot(px, w, h, ox + x * u, oy + y * u, r * u + grow, col, a),
            }
        }
    }
}

fn reindeer(leg: f32) -> [Shape; 16] {
    let s = leg.sin();
    let c = leg.cos();
    [
        L(-0.35, 0.0, 0.3, -0.05, 0.25),
        D(-0.35, 0.0, 0.14),
        D(0.3, -0.05, 0.14),
        L(0.3, -0.05, 0.5, -0.4, 0.13),
        L(0.46, -0.42, 0.7, -0.34, 0.11),
        L(0.48, -0.45, 0.36, -0.76, 0.04),
        L(0.36, -0.76, 0.48, -0.92, 0.035),
        L(0.42, -0.6, 0.26, -0.7, 0.035),
        L(0.53, -0.46, 0.58, -0.72, 0.04),
        L(0.58, -0.72, 0.72, -0.84, 0.035),
        L(-0.42, -0.05, -0.54, -0.14, 0.07),
        L(0.28, 0.05, 0.44 + 0.12 * s, 0.3, 0.07),
        L(0.44 + 0.12 * s, 0.3, 0.52 + 0.24 * s, 0.5 - 0.1 * s, 0.055),
        L(0.2, 0.05, 0.3 + 0.12 * c, 0.32, 0.07),
        L(-0.34, 0.05, -0.44 - 0.12 * s, 0.3, 0.08),
        L(-0.44 - 0.12 * s, 0.3, -0.58 - 0.2 * s, 0.48, 0.055),
    ]
}

const SLEIGH: [Shape; 15] = [
    // Runner with its curl, and the struts.
    L(-0.75, 0.48, 0.55, 0.48, 0.06),
    L(0.55, 0.48, 0.76, 0.34, 0.06),
    L(0.76, 0.34, 0.7, 0.16, 0.06),
    L(-0.4, 0.3, -0.4, 0.48, 0.05),
    L(0.25, 0.3, 0.25, 0.48, 0.05),
    // Body.
    L(-0.55, 0.14, 0.4, 0.14, 0.36),
    L(-0.52, 0.2, -0.74, -0.32, 0.14),
    L(0.38, 0.2, 0.6, -0.14, 0.12),
    // Sack.
    D(-0.34, -0.28, 0.29),
    L(-0.34, -0.5, -0.3, -0.66, 0.12),
    // Santa: coat, arm, head, hat.
    D(0.12, -0.2, 0.22),
    L(0.14, -0.28, 0.44, -0.3, 0.09),
    D(0.16, -0.52, 0.13),
    L(0.14, -0.6, -0.04, -0.8, 0.12),
    D(-0.07, -0.83, 0.055),
];

impl Anim {
    /// Two strings of colored bulbs across the top, each glowing up and down on its own.
    pub(super) fn fairy_lights(&mut self, px: &mut [u8], w: usize, h: usize, amount: f32) {
        let wf = w as f32;
        let s = h as f32 / 720.0;
        let t = self.t;
        for (row, (n, top, sag)) in [(3.0, 4.0, 74.0), (4.0, 2.0, 38.0)].into_iter().enumerate() {
            let sway = (t * 0.7 + row as f32 * 2.0).sin() * 3.0 * s;
            let y_at = |x: f32| swag(x, wf, n, top * s, sag * s + sway);
            let seg = (8.0 * s).max(3.0);
            let mut x = 0.0;
            while x < wf {
                soft_line(px, w, h, x, y_at(x), x + seg, y_at(x + seg), (2.0 * s).max(1.0), [22, 58, 38], 230);
                x += seg;
            }
            let gap = 46.0 * s;
            let count = (wf / gap) as usize + 1;
            for i in 0..count {
                let x = (i as f32 + 0.5) * gap;
                let y = y_at(x);
                let c = BULBS[(i + row * 2) % BULBS.len()];
                let beat = (t * (0.9 + 0.8 * hash(i + row * 97)) + hash(i * 3 + row) * TAU).sin() * 0.5 + 0.5;
                let glow = 0.3 + 0.7 * beat * beat;
                halo(px, w, h, x, y + 10.0 * s, 34.0 * s, c, (90.0 + 140.0 * amount) * glow);
                // Socket, then a drop-shaped bulb with a bright heart.
                rect(px, w, h, x, y + 2.0 * s, 5.0 * s, 6.0 * s, [24, 48, 34], 255);
                let body = c.map(|k| (k as f32 * (0.55 + 0.45 * glow)) as u8);
                dot(px, w, h, x, y + 9.0 * s, 5.4 * s, body, 250);
                soft_line(px, w, h, x, y + 11.0 * s, x, y + 17.0 * s, 5.0 * s, body, 250);
                dot(px, w, h, x - 0.8 * s, y + 9.0 * s, 2.6 * s, [255, 250, 235], (235.0 * glow) as u32);
            }
        }
    }

    /// Real ice crystals turning slowly as they fall, through fine soft snow.
    pub(super) fn crystals(&mut self, px: &mut [u8], w: usize, h: usize, dt: f32, amount: f32) {
        let (wf, hf) = (w as f32, h as f32);
        let s = hf / 720.0;
        let t = self.t;
        let count = ((40.0 + 110.0 * amount) * (wf / hf / 1.78).max(0.3)) as usize;
        let first = self.drops.is_empty();
        while self.drops.len() < count {
            let r = &mut self.rng;
            let depth = r.range(0.0, 1.0);
            let y = if first { r.range(0.0, hf) } else { -r.range(20.0, 160.0) * s };
            self.drops.push(Drop { x: r.range(0.0, wf), y, vx: r.range(-7.0, 7.0) * s, vy: (22.0 + 46.0 * depth) * s, depth, phase: r.range(0.0, TAU) });
        }
        self.drops.truncate(count);
        let breeze = 11.0 * s * (t * 0.3).sin();
        for d in &mut self.drops {
            d.x += (d.vx + breeze + (t * 0.8 + d.phase).sin() * 16.0 * s) * dt;
            d.y += d.vy * dt;
            if d.y > hf + 30.0 * s {
                d.y = -self.rng.range(25.0, 90.0) * s;
                d.x = self.rng.range(0.0, wf);
            }
        }
        for (i, d) in self.drops.iter().enumerate() {
            if d.depth < 0.66 {
                disc(px, w, h, d.x, d.y, (1.6 + 3.4 * d.depth) * s + 0.6, [255, 255, 255], 215, true);
            } else {
                let r = (9.0 + 44.0 * (d.depth - 0.66)) * s;
                let turn = d.phase + t * if i % 2 == 0 { 0.35 } else { -0.28 };
                let tilt = (t * 0.6 + d.phase * 2.0).cos();
                halo(px, w, h, d.x, d.y, r * 1.5, [190, 222, 255], 70.0);
                crystal(px, w, h, d.x, d.y, r, turn, tilt, i, 225);
            }
        }
    }

    /// Frost ferns grown over the edges of the picture, like a cold window, glinting.
    pub(super) fn frost(&mut self, px: &mut [u8], w: usize, h: usize, amount: f32) {
        if self.heat.len() != w * h {
            self.heat = grow_frost(w, h, &mut self.rng);
            // Glints sit where the ice is thick.
            self.splashes.clear();
            for _ in 0..4000 {
                if self.splashes.len() >= 70 {
                    break;
                }
                let (x, y) = (self.rng.next() as usize % w, self.rng.next() as usize % h);
                if self.heat[y * w + x] > 150 {
                    self.splashes.push((x as f32, y as f32, self.rng.range(0.0, TAU)));
                }
            }
        }
        // It settles in over the first seconds.
        let k = ((0.45 + 0.55 * amount) * smooth(0.0, 2.5, self.t) * 256.0) as u32;
        for (p, &a) in px.chunks_exact_mut(4).zip(&self.heat) {
            if a > 3 {
                let a = (a as u32 * k) >> 8;
                p[0] = div255(p[0] as u32 * (255 - a) + 232 * a) as u8;
                p[1] = div255(p[1] as u32 * (255 - a) + 244 * a) as u8;
                p[2] = div255(p[2] as u32 * (255 - a) + 255 * a) as u8;
            }
        }
        let s = h as f32 / 720.0;
        for &(x, y, ph) in &self.splashes {
            let g = ((self.t * 0.9 + ph).sin() * 0.5 + 0.5).powi(8);
            if g > 0.05 {
                sparkle(px, w, h, x, y, (5.0 + 9.0 * g) * s, [255, 255, 255], ((255 * k) as f32 / 256.0 * g) as u32);
            }
        }
    }

    /// Big out-of-focus golden lights drifting up, thinner over the middle (the face).
    pub(super) fn golden_bokeh(&mut self, px: &mut [u8], w: usize, h: usize, dt: f32, amount: f32) {
        let (wf, hf) = (w as f32, h as f32);
        let s = hf / 720.0;
        let t = self.t;
        ColorMatrix::channels([1.03, 1.0, 0.94], [5.0, 2.0, 0.0]).mix(0.7 * amount).apply_in_place(&mut px[..w * h * 4]);
        let count = (22.0 + 40.0 * amount) as usize;
        let first = self.parts.is_empty();
        while self.parts.len() < count {
            let r = &mut self.rng;
            let size = (12.0 + 42.0 * r.range(0.0, 1.0).powi(2)) * s;
            let y = if first { r.range(0.0, hf) } else { hf + size };
            let color = [WARM, [255, 226, 170], [255, 168, 92], [255, 140, 110]][r.next() as usize % 4];
            self.parts.push(Particle { x: r.range(0.0, wf), y, vx: r.range(-6.0, 6.0) * s, vy: -r.range(6.0, 20.0) * s, size, phase: r.range(0.0, TAU), color });
        }
        self.parts.truncate(count);
        for p in &mut self.parts {
            p.x += (p.vx + (t * 0.4 + p.phase).sin() * 6.0 * s) * dt;
            p.y += p.vy * dt;
            if p.y < -p.size {
                p.y = hf + p.size;
                p.x = self.rng.range(0.0, wf);
            }
            let side = smooth(0.05, 0.6, (p.x / wf * 2.0 - 1.0).abs());
            let pulse = 0.65 + 0.35 * (t * 0.8 + p.phase * 3.0).sin();
            bokeh(px, w, h, p.x, p.y, p.size, p.color, (35.0 + 120.0 * side) * pulse);
        }
    }

    /// Santa's golden sleigh flies across the top now and then, shedding stardust.
    pub(super) fn santa(&mut self, px: &mut [u8], w: usize, h: usize, dt: f32, amount: f32) {
        let (wf, hf) = (w as f32, h as f32);
        let s = hf / 720.0;
        let t = self.t;
        const EVERY: f32 = 16.0;
        const FLIGHT: f32 = 10.0;
        let u = 50.0 * s;
        let team = 7.2 * u; // sleigh to first reindeer
        let go = (t % EVERY) / FLIGHT;
        let path = |x: f32| hf * 0.2 - (x / wf * std::f32::consts::PI).sin() * hf * 0.055 + (x / wf * 9.0 + t * 0.8).sin() * 5.0 * s;
        // Stardust under the sleigh, so drawn first.
        for p in &mut self.parts {
            p.phase += dt;
            p.vx *= 1.0 - 1.2 * dt;
            p.x += p.vx * dt;
            p.y += (p.vy + 10.0 * s * p.phase) * dt;
        }
        self.parts.retain(|p| p.phase < 3.2);
        for (i, p) in self.parts.iter().enumerate() {
            let life = 1.0 - p.phase / 3.2;
            let tw = 0.55 + 0.45 * (p.phase * 9.0 + i as f32).sin();
            sparkle(px, w, h, p.x, p.y, p.size * (0.5 + 0.5 * life), p.color, (255.0 * life * tw) as u32);
        }
        if go >= 1.0 {
            return;
        }
        let x = -u * 1.5 - team + go * (wf + team + u * 3.0);
        let y = path(x);
        let rate = (70.0 + 130.0 * amount) * dt + self.fire_acc;
        self.fire_acc = rate.fract();
        for _ in 0..rate as usize {
            let r = &mut self.rng;
            let color = GOLD[r.next() as usize % GOLD.len()];
            self.parts.push(Particle {
                x: x - r.range(0.4, 1.0) * u,
                y: y + r.range(-0.2, 0.6) * u,
                vx: r.range(10.0, 70.0) * s,
                vy: r.range(-10.0, 24.0) * s,
                size: r.range(4.0, 12.0) * s,
                phase: 0.0,
                color,
            });
        }
        halo(px, w, h, x, y, 2.6 * u, WARM, 70.0);
        // Reins, reindeer, sleigh.
        let mut from = (x + 0.44 * u, y - 0.3 * u);
        for k in 0..4 {
            let dx = x + (2.0 + 1.55 * k as f32) * u;
            let dy = path(dx) + (t * 6.0 + k as f32 * 1.3).sin() * 2.5 * s;
            soft_line(px, w, h, from.0, from.1, dx + 0.3 * u, dy - 0.1 * u, (1.6 * s).max(1.0), [214, 150, 60], 220);
            from = (dx + 0.3 * u, dy - 0.1 * u);
            shapes(px, w, h, dx, dy, u, &reindeer(t * 7.0 + k as f32 * 1.1), [255, 214, 120]);
            if k == 3 {
                halo(px, w, h, dx + 0.74 * u, dy - 0.33 * u, 0.42 * u, [255, 50, 40], 255.0);
                dot(px, w, h, dx + 0.74 * u, dy - 0.33 * u, 0.075 * u, [255, 60, 50], 255);
            }
        }
        shapes(px, w, h, x, y, u, &SLEIGH, [255, 208, 104]);
    }

    /// A pine garland with warm lights along the top, glass baubles swinging on threads.
    pub(super) fn baubles(&mut self, px: &mut [u8], w: usize, h: usize, amount: f32) {
        let wf = w as f32;
        let s = h as f32 / 720.0;
        let t = self.t;
        // x, thread length, radius, color: long at the sides, short over the face.
        const B: [(f32, f32, f32, [u8; 3]); 10] = [
            (0.035, 150.0, 25.0, [206, 28, 44]),
            (0.095, 84.0, 19.0, [226, 176, 70]),
            (0.165, 124.0, 21.0, [30, 118, 84]),
            (0.25, 62.0, 17.0, [206, 28, 44]),
            (0.36, 40.0, 14.0, [226, 176, 70]),
            (0.64, 42.0, 14.0, [206, 28, 44]),
            (0.75, 66.0, 18.0, [226, 176, 70]),
            (0.835, 118.0, 21.0, [206, 28, 44]),
            (0.905, 80.0, 18.0, [36, 92, 160]),
            (0.965, 158.0, 25.0, [226, 176, 70]),
        ];
        for (i, &(fx, len, r, color)) in B.iter().enumerate() {
            let x = fx * wf;
            let top = swag(x, wf, 4.0, 2.0 * s, 20.0 * s);
            let len = len * s * (0.75 + 0.35 * amount);
            let a = (t * (1.25 - len / s * 0.003) + hash(i) * TAU).sin() * 0.05 + (t * 0.31 + i as f32).sin() * 0.025;
            let (bx, by) = (x + a.sin() * len, top + a.cos() * len);
            soft_line(px, w, h, x, top, bx, by, (1.5 * s).max(1.0), [232, 200, 130], 220);
            let r = r * s;
            bauble(px, w, h, bx, by + r, r, color, 0.85 + 0.15 * (t * 1.1 + i as f32).sin());
            let g = ((t * 0.8 + hash(i + 40) * TAU).sin() * 0.5 + 0.5).powi(6);
            if g > 0.05 {
                sparkle(px, w, h, bx - r * 0.36, by + r * 0.58, r * (0.5 + 0.6 * g), [255, 255, 255], (240.0 * g) as u32);
            }
        }
        garland(px, w, h, s);
        let gap = 38.0 * s;
        for i in 0..(wf / gap) as usize + 1 {
            let x = (i as f32 + 0.5) * gap;
            let y = swag(x, wf, 4.0, 2.0 * s, 20.0 * s) + (hash(i + 7) - 0.3) * 16.0 * s;
            let g = 0.45 + 0.55 * ((t * (0.8 + hash(i)) + hash(i + 300) * TAU).sin() * 0.5 + 0.5);
            halo(px, w, h, x, y, 20.0 * s, WARM, 230.0 * g);
            dot(px, w, h, x, y, 2.5 * s, [255, 246, 220], (255.0 * g) as u32);
        }
    }

    /// Dusk over the upper part of the picture, so that lights show on a bright wall;
    /// lighter in the middle, where the face is.
    pub(super) fn night_sky(&mut self, px: &mut [u8], w: usize, h: usize, alpha: f32) {
        let (mw, mh) = (w / LIGHT_CELL + 2, h / LIGHT_CELL + 2);
        let mut map = std::mem::take(&mut self.fog);
        map.clear();
        for j in 0..mh {
            let v = j as f32 / mh as f32;
            let down = 1.0 - smooth(0.15, 0.85, v);
            for i in 0..mw {
                let u = (i as f32 / mw as f32 * 2.0 - 1.0).abs();
                let face = (1.0 - smooth(0.1, 0.6, u)) * smooth(0.05, 0.3, v);
                map.push(alpha * down * (1.0 - 0.65 * face));
            }
        }
        apply_light_map(px, w, h, &map, mw, Light::Over([12, 18, 46]));
        self.fog = map;
    }

    /// Northern lights waving over the upper half, with a few stars.
    pub(super) fn aurora(&mut self, px: &mut [u8], w: usize, h: usize, amount: f32) {
        let t = self.t;
        let s = h as f32 / 720.0;
        self.night_sky(px, w, h, 110.0 + 90.0 * amount);
        for i in 0..36 {
            let g = 0.4 + 0.6 * (t * (0.7 + hash(i)) + hash(i + 50) * TAU).sin().abs();
            let (x, y) = (hash(i + 100) * w as f32, hash(i + 200).powi(2) * 0.42 * h as f32);
            sparkle(px, w, h, x, y, (3.0 + 5.0 * hash(i + 300)) * s, [235, 244, 255], (210.0 * g) as u32);
        }
        let (mw, mh) = (w / LIGHT_CELL + 2, h / LIGHT_CELL + 2);
        let mut map = std::mem::take(&mut self.fog);
        // Base height, length, speed, strength, color.
        let curtains: [(f32, f32, f32, f32, [u8; 3]); 3] = [
            (0.24, 0.3, 0.5, 0.75, [150, 80, 255]),
            (0.37, 0.34, -0.38, 1.0, [50, 255, 150]),
            (0.3, 0.26, 0.29, 0.6, [40, 210, 235]),
        ];
        for (k, (base, len, speed, power, color)) in curtains.into_iter().enumerate() {
            map.clear();
            map.resize(mw * mh, 0.0);
            let kf = k as f32 * 2.1;
            for i in 0..mw {
                let u = i as f32 / mw as f32;
                let foot = base + 0.07 * (u * 5.2 + t * speed + kf).sin() + 0.03 * (u * 12.0 - t * speed * 1.4 + kf).sin();
                let veil = 0.55 + 0.45 * (u * 3.4 - t * 0.21 + kf * 1.7).sin();
                let rays = 0.72 + 0.17 * (u * 46.0 + t * 0.9 + kf).sin() + 0.11 * (u * 91.0 - t * 1.3).sin();
                let gain = veil * rays * power * (70.0 + 135.0 * amount);
                for j in 0..mh {
                    let up = (foot - j as f32 / mh as f32) / len;
                    // A crisp lower hem, fading softly upward.
                    let v = if up < 0.0 { (1.0 + up * 6.0).max(0.0).powi(2) } else { (1.0 - up).max(0.0).powf(1.4) };
                    map[j * mw + i] = v * gain;
                }
            }
            apply_light_map(px, w, h, &map, mw, Light::Screen(color));
        }
        self.fog = map;
    }

    /// Golden foil and curled streamers coming down, flashing as they turn.
    pub(super) fn gold_party(&mut self, px: &mut [u8], w: usize, h: usize, dt: f32, amount: f32) {
        let (wf, hf) = (w as f32, h as f32);
        let s = hf / 720.0;
        let t = self.t;
        const SILVER_ROSE: [[u8; 3]; 2] = [[226, 232, 240], [246, 176, 160]];
        let count = (45.0 + 130.0 * amount) as usize;
        let first = self.parts.is_empty();
        while self.parts.len() < count {
            let r = &mut self.rng;
            let y = if first { r.range(-0.6 * hf, hf) } else { -r.range(10.0, 300.0) * s };
            let pick = r.next() as usize % 8;
            let color = if pick < 6 { GOLD[pick % 3] } else { SILVER_ROSE[pick - 6] };
            self.parts.push(Particle { x: r.range(0.0, wf), y, vx: r.range(-14.0, 14.0) * s, vy: r.range(50.0, 120.0) * s, size: r.range(6.0, 13.0) * s, phase: r.range(0.0, TAU), color });
        }
        self.parts.truncate(count);
        for (i, p) in self.parts.iter_mut().enumerate() {
            p.x += (p.vx + (t * 1.4 + p.phase).sin() * 26.0 * s) * dt;
            p.y += p.vy * dt;
            if p.y > hf + 90.0 * s {
                p.y = -self.rng.range(10.0, 80.0) * s;
                p.x = self.rng.range(0.0, wf);
            }
            if i % 16 == 0 {
                // A streamer: a curl of ribbon, light on one side of each turn, dark on the other.
                let (mut a, mut n) = ((p.x, p.y), 0.0f32);
                while n < 26.0 {
                    n += 1.0;
                    let ph = n * 0.62 + t * 2.2 + p.phase;
                    let b = (p.x + ph.sin() * 8.0 * s - p.phase.sin() * s, p.y - n * 3.4 * s);
                    let k = 0.85 + 0.2 * ph.cos();
                    soft_line(px, w, h, a.0, a.1, b.0, b.1, 4.0 * s, p.color.map(|c| (c as f32 * k).min(255.0) as u8), 240);
                    a = b;
                }
                continue;
            }
            let turn = t * (2.0 + 2.5 * hash(i)) + p.phase * 3.0;
            let flip = turn.cos();
            let (sn, cs) = (p.phase + t * 0.7 * if i % 2 == 0 { 1.0 } else { -1.0 }).sin_cos();
            let half = p.size * 0.5;
            let k = 0.62 + 0.45 * flip.abs();
            let col = p.color.map(|c| (c as f32 * k).min(255.0) as u8);
            soft_line(px, w, h, p.x - cs * half, p.y - sn * half, p.x + cs * half, p.y + sn * half, (p.size * 0.62 * flip.abs()).max(1.2), col, 245);
            // The foil catches the light when it faces us.
            let flash = ((flip.abs() - 0.93) / 0.07).max(0.0);
            if flash > 0.0 && i % 3 == 0 {
                sparkle(px, w, h, p.x, p.y, p.size * 1.7, [255, 246, 214], (230.0 * flash) as u32);
            }
        }
    }

    /// Midnight fireworks: rockets climb with a trail and open into colored globes, rings
    /// and long golden willows over a dusky picture.
    pub(super) fn midnight(&mut self, px: &mut [u8], w: usize, h: usize, dt: f32, amount: f32) {
        let (wf, hf) = (w as f32, h as f32);
        let s = hf / 720.0;
        const C: [[u8; 3]; 6] = [[255, 90, 90], [110, 200, 255], [130, 255, 160], [220, 130, 255], [255, 150, 205], [255, 244, 225]];
        const WILLOW: [u8; 3] = [255, 196, 92];
        let life_of = |c: [u8; 3]| if c == WILLOW { 2.7f32 } else { 1.7 };
        self.night_sky(px, w, h, 110.0 + 90.0 * amount);

        self.next_bolt -= dt;
        if self.next_bolt <= 0.0 && self.drops.len() < 6 {
            self.next_bolt = self.rng.range(0.6, 1.7) * (1.4 - 0.7 * amount);
            // Mostly to the sides; `depth` = the height where it opens.
            let side = if self.rng.next() & 1 == 0 { self.rng.range(0.07, 0.36) } else { self.rng.range(0.64, 0.93) };
            let depth = self.rng.range(0.13, 0.36) * hf;
            let phase = self.rng.range(0.0, 1.0);
            self.drops.push(Drop { x: side * wf, y: hf, vx: self.rng.range(-22.0, 22.0) * s, vy: -self.rng.range(480.0, 600.0) * s, depth, phase });
        }
        let mut i = 0;
        while i < self.drops.len() {
            let d = &mut self.drops[i];
            d.x += d.vx * dt;
            d.y += d.vy * dt;
            for k in 0..9 {
                let f = k as f32;
                halo(px, w, h, d.x - d.vx * f * 0.012 + (f * 2.0 + self.t * 40.0).sin() * s, d.y - d.vy * f * 0.012, (7.0 - f * 0.55) * s, WARM, 235.0 - f * 25.0);
            }
            if d.y > d.depth {
                i += 1;
                continue;
            }
            let d = self.drops.swap_remove(i);
            self.splashes.push((d.x, d.y, 0.0));
            if self.parts.len() > 900 {
                continue;
            }
            let willow = d.phase < 0.34;
            let ring = d.phase > 0.8;
            let color = if willow { WILLOW } else { C[self.rng.next() as usize % C.len()] };
            let n = (70.0 + 60.0 * amount) as usize;
            let speed = self.rng.range(230.0, 320.0) * s;
            for k in 0..n {
                let a = k as f32 / n as f32 * TAU + self.rng.range(-0.04, 0.04);
                // Even over the globe's disc, or all on the rim.
                let v = speed * if ring { self.rng.range(0.94, 1.0) } else { self.rng.range(0.03, 1.0).sqrt() };
                let squash = if ring { 0.5 } else { 1.0 };
                let color = if !willow && k % 5 == 0 { [255, 246, 225] } else { color };
                self.parts.push(Particle { x: d.x, y: d.y, vx: a.cos() * v, vy: a.sin() * v * squash, size: self.rng.range(4.5, 7.5) * s, phase: 0.0, color });
            }
        }
        // The burst lights up the sky for a moment.
        for f in &mut self.splashes {
            f.2 += dt;
            let k = (1.0 - f.2 / 0.45).max(0.0);
            spot(px, w, h, f.0, f.1, 210.0 * s, [255, 236, 205], (150.0 * k * k) as u32);
        }
        self.splashes.retain(|f| f.2 < 0.45);
        for p in &mut self.parts {
            p.phase += dt;
            let willow = p.color == WILLOW;
            let drag = (1.0 - if willow { 1.5 } else { 1.9 } * dt).max(0.0);
            p.vx *= drag;
            p.vy = p.vy * drag + if willow { 85.0 } else { 70.0 } * s * dt;
            p.x += p.vx * dt;
            p.y += p.vy * dt;
        }
        self.parts.retain(|p| p.phase < life_of(p.color) && p.y < hf + 20.0);
        for (i, p) in self.parts.iter().enumerate() {
            let life = 1.0 - p.phase / life_of(p.color);
            let crackle = if life < 0.4 && ((p.phase * 24.0) as usize + i) % 3 == 0 { 0.25 } else { 1.0 };
            let a = 255.0 * life.sqrt() * crackle;
            let tail = if p.color == WILLOW { 0.2 } else { 0.09 };
            soft_line(px, w, h, p.x, p.y, p.x - p.vx * tail, p.y - p.vy * tail, (1.5 * s).max(1.0), p.color, (a * 0.5) as u32);
            halo(px, w, h, p.x, p.y, p.size, p.color, a);
            dot(px, w, h, p.x, p.y, 1.1 * s, [255, 250, 236], (a * 0.8) as u32);
        }
    }
}

/// Grow the ice once for a frame size: an alpha per pixel, thick at the corners, clear in
/// the middle.
fn grow_frost(w: usize, h: usize, rng: &mut Rng) -> Vec<u8> {
    let (wf, hf) = (w as f32, h as f32);
    let s = hf / 720.0;
    let mut buf = vec![0u8; w * h * 4];
    // A milky haze first.
    for y in 0..h {
        let v = (y as f32 / hf * 2.0 - 1.0).abs().powi(6);
        for x in 0..w {
            let u = (x as f32 / wf * 2.0 - 1.0).abs().powi(6);
            buf[(y * w + x) * 4] = (165.0 * smooth(0.35, 1.8, u + v)) as u8;
        }
    }
    let ice = [255u8; 3];
    let around = 2.0 * (wf + hf);
    let n = (around / (30.0 * s.max(0.2))) as usize;
    for i in 0..n {
        let at = (i as f32 + rng.range(0.0, 1.0)) / n as f32 * around;
        let (x, y, inward) = if at < wf {
            (at, 0.0, TAU * 0.25)
        } else if at < wf + hf {
            (wf, at - wf, TAU * 0.5)
        } else if at < 2.0 * wf + hf {
            (at - wf - hf, hf, -TAU * 0.25)
        } else {
            (0.0, at - 2.0 * wf - hf, 0.0)
        };
        // Longer toward the corners.
        let corner = ((x / wf * 2.0 - 1.0).abs() * (y / hf * 2.0 - 1.0).abs()).powi(3);
        let len = (38.0 + 150.0 * corner) * s * rng.range(0.6, 1.25);
        let mut a = inward + rng.range(-0.6, 0.6);
        let bend = rng.range(-0.05, 0.05);
        let steps = ((len / (7.0 * s)) as usize).clamp(3, 40);
        let seg = len / steps as f32;
        let (mut px, mut py) = (x, y);
        for k in 0..steps {
            let rest = 1.0 - k as f32 / steps as f32;
            let alpha = (90.0 + 130.0 * rest) as u32;
            let (nx, ny) = (px + a.cos() * seg, py + a.sin() * seg);
            soft_line(&mut buf, w, h, px, py, nx, ny, (0.8 + 1.5 * rest) * s.max(0.5), ice, alpha);
            // Feathered side branches, each with its own little barbs.
            for side in [-1.0f32, 1.0] {
                let ba = a + side * rng.range(0.8, 1.1);
                let bl = len * 0.3 * rest * rng.range(0.5, 1.1);
                let (bx, by) = (nx + ba.cos() * bl, ny + ba.sin() * bl);
                soft_line(&mut buf, w, h, nx, ny, bx, by, (1.2 * s).max(0.8), ice, alpha * 3 / 4);
                for f in [0.35f32, 0.6, 0.82] {
                    let (cx, cy) = (nx + (bx - nx) * f, ny + (by - ny) * f);
                    let cl = bl * 0.34 * (1.1 - f);
                    for sd in [-1.0f32, 1.0] {
                        let ca = ba + sd * 0.9;
                        soft_line(&mut buf, w, h, cx, cy, cx + ca.cos() * cl, cy + ca.sin() * cl, (0.9 * s).max(0.7), ice, alpha / 2);
                    }
                }
            }
            (px, py) = (nx, ny);
            a += bend;
        }
    }
    buf.chunks_exact(4).map(|p| p[0]).collect()
}
