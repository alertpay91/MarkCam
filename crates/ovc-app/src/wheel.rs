//! The number wheel: spins on the picture and never repeats a number until all have come up.

use std::f32::consts::TAU;
use std::time::Instant;

use tiny_skia::{Color, FillRule, FilterQuality, LineJoin, PathBuilder, Pixmap, PixmapPaint, Stroke, Transform};

use crate::banner::{blend, blend_scaled, circle, ease_out_back, fonts, rgba, shade, shadow, solid, text_path, vgrad};

/// How long it spins.
const SPIN: f32 = 3.6;
/// Its size, in picture heights.
pub const SIZE: f32 = 0.5;

pub struct Wheel {
    pub on: bool,
    pub max: usize,
    pub right: bool,
    /// Came up already (with the current one last).
    used: Vec<usize>,
    spun: Option<Instant>,
    from: f32,
    to: f32,
    /// Drawn once: the wheel (greyed numbers and all), and it at rest.
    disc: Option<((u32, usize, u32), Pixmap)>,
    rest: Option<((u32, usize, u32, u32), Pixmap)>,
    hub: Option<((u32, usize), Pixmap)>,
}

impl Default for Wheel {
    fn default() -> Self {
        Wheel { on: false, max: 10, right: false, used: Vec::new(), spun: None, from: 0.0, to: 0.0, disc: None, rest: None, hub: None }
    }
}

impl Wheel {
    /// `random`: any number. A wheel that is still spinning goes on.
    pub fn spin(&mut self, random: u32) {
        self.on = true;
        if self.spinning() {
            return;
        }
        if self.used.len() >= self.max {
            self.used.clear();
        }
        let left: Vec<usize> = (1..=self.max).filter(|n| !self.used.contains(n)).collect();
        let n = left[random as usize % left.len()];
        self.used.push(n);
        let step = TAU / self.max as f32;
        // Stops a little off the middle of the number, like a real one.
        let off = ((random >> 16) as f32 / 65_535.0 - 0.5) * 0.6 * step;
        self.from = self.to.rem_euclid(TAU);
        self.to = self.from + 5.0 * TAU + (-((n - 1) as f32) * step + off - self.from).rem_euclid(TAU);
        self.spun = Some(Instant::now());
    }

    fn since(&self) -> f32 {
        self.spun.map_or(99.0, |s| s.elapsed().as_secs_f32())
    }

    pub fn spinning(&self) -> bool {
        self.since() < SPIN
    }

    /// The number it stopped on.
    pub fn number(&self) -> Option<usize> {
        self.used.last().copied().filter(|_| !self.spinning())
    }

    pub fn left(&self) -> usize {
        self.max - self.used.len().min(self.max)
    }

    pub fn set_max(&mut self, n: usize) {
        let on = self.on;
        *self = Wheel { on, max: n.clamp(2, 24), right: self.right, ..Default::default() };
    }

    pub fn start_over(&mut self) {
        self.set_max(self.max);
    }

    /// `cx`: its middle on the picture, in pixels.
    pub fn draw(&mut self, frame: &mut [u8], w: u32, h: u32, cx: f32) {
        let hf = h as f32;
        let d = (hf * SIZE).ceil();
        let cy = hf * 0.95 - d * 0.5;
        // The numbers that came up before this one are grey.
        let before = &self.used[..self.used.len().saturating_sub(1)];
        let grey = before.iter().fold(0u32, |m, n| m | 1 << n);
        let key = (h, self.max, grey);
        if self.disc.as_ref().is_none_or(|x| x.0 != key) {
            self.disc = disc(d, self.max, grey).map(|p| (key, p));
        }
        let Some((_, face)) = &self.disc else { return };
        let t = self.since();
        let turned = |a: f32, quality: FilterQuality| {
            let mut pm = Pixmap::new(d as u32, d as u32)?;
            let tf = Transform::from_translate(-d * 0.5, -d * 0.5).post_rotate(a.to_degrees()).post_translate(d * 0.5, d * 0.5);
            pm.draw_pixmap(0, 0, face.as_ref(), &PixmapPaint { quality, ..Default::default() }, tf, None);
            Some(pm)
        };
        let at = ((cx - d * 0.5) as i32, (cy - d * 0.5) as i32);
        if t < SPIN {
            let k = 1.0 - (1.0 - t / SPIN).powi(4);
            // Nobody sees the edges of the fast part.
            let q = if t < SPIN * 0.45 { FilterQuality::Nearest } else { FilterQuality::Bilinear };
            if let Some(pm) = turned(self.from + (self.to - self.from) * k, q) {
                blend(frame, w, h, &pm, at.0, at.1, 1.0, None);
            }
        } else {
            let key = (h, self.max, grey, self.to.to_bits());
            if self.rest.as_ref().is_none_or(|x| x.0 != key) {
                self.rest = turned(self.to, FilterQuality::Bilinear).map(|p| (key, p));
            }
            if let Some((_, pm)) = &self.rest {
                blend(frame, w, h, pm, at.0, at.1, 1.0, None);
            }
        }
        // The middle: the number, once it is there. And the pointer.
        let n = self.number().unwrap_or(0);
        if self.hub.as_ref().is_none_or(|x| x.0 != (h, n)) {
            self.hub = hub(d, n).map(|p| ((h, n), p));
        }
        if let Some((_, pm)) = &self.hub {
            let pop = if n > 0 && t < SPIN + 0.6 { 0.5 + 0.5 * ease_out_back((t - SPIN) / 0.5) } else { 1.0 };
            blend_scaled(frame, w, h, pm, cx, cy, pop, 1.0);
        }
        if let Some(pm) = pointer(d) {
            blend(frame, w, h, &pm, (cx - pm.width() as f32 * 0.5) as i32, (cy - d * 0.5 - d * 0.02) as i32, 1.0, None);
        }
    }
}

fn line(width: f32) -> Stroke {
    Stroke { width, line_join: LineJoin::Round, ..Default::default() }
}

fn disc(d: f32, n: usize, grey: u32) -> Option<Pixmap> {
    let mut pm = Pixmap::new(d as u32, d as u32)?;
    let (c, r, id) = (d * 0.5, d * 0.46, Transform::identity());
    let step = TAU / n as f32;
    let colors: [[u8; 3]; 6] = [[255, 92, 102], [255, 176, 36], [76, 192, 108], [58, 150, 250], [150, 104, 244], [30, 188, 196]];
    shadow(&mut pm, &circle(c, c, r), 0.0, d * 0.006, d * 0.012, 0.45);
    for i in 0..n {
        let (a0, a1) = ((i as f32 - 0.5) * step, (i as f32 + 0.5) * step);
        let mut pb = PathBuilder::new();
        pb.move_to(c, c);
        for k in 0..=16 {
            let a = a0 + (a1 - a0) * k as f32 / 16.0;
            pb.line_to(c + a.sin() * r, c - a.cos() * r);
        }
        pb.close();
        let gone = grey >> (i + 1) & 1 == 1;
        // The last one is next to the first: never the same color.
        let hue = if i + 1 == n && i % 6 == 0 { 3 } else { i % 6 };
        let col = if gone { [150, 158, 172] } else { colors[hue] };
        if let Some(p) = pb.finish() {
            pm.fill_path(&p, &solid(rgba(col, 1.0)), FillRule::Winding, id, None);
            pm.stroke_path(&p, &solid(rgba([255, 255, 255], 0.9)), &line(d * 0.006), id, None);
        }
        let px = (d * 0.13).min(step * r * 0.62);
        let (path, tw) = text_path(&fonts().round, &(i + 1).to_string(), px);
        if let Some(p) = path {
            let tf = Transform::from_translate(-tw * 0.5, px * 0.35 - r * 0.78).post_rotate((i as f32 * step).to_degrees()).post_translate(c, c);
            pm.fill_path(&p, &solid(rgba([255, 255, 255], if gone { 0.6 } else { 1.0 })), FillRule::Winding, tf, None);
        }
    }
    pm.stroke_path(&circle(c, c, r), &solid(rgba([30, 58, 130], 1.0)), &line(d * 0.035), id, None);
    pm.stroke_path(&circle(c, c, r), &solid(Color::WHITE), &line(d * 0.016), id, None);
    Some(pm)
}

fn hub(d: f32, n: usize) -> Option<Pixmap> {
    let s = d * 0.42;
    let mut pm = Pixmap::new(s as u32, s as u32)?;
    let (c, id) = (s * 0.5, Transform::identity());
    // Small while it spins; big with the number in it.
    let r = if n > 0 { s * 0.44 } else { s * 0.2 };
    let p = circle(c, c, r);
    shadow(&mut pm, &p, 0.0, s * 0.01, s * 0.03, 0.4);
    pm.fill_path(&p, &vgrad(0.0, s, &[(0.0, Color::WHITE), (1.0, rgba([222, 232, 250], 1.0))]), FillRule::Winding, id, None);
    pm.stroke_path(&p, &solid(rgba([30, 58, 130], 1.0)), &line(s * 0.035), id, None);
    if n > 0 {
        let px = s * 0.56;
        let (path, tw) = text_path(&fonts().round, &n.to_string(), px);
        if let Some(p) = path {
            pm.fill_path(&p, &solid(rgba([28, 80, 200], 1.0)), FillRule::Winding, Transform::from_translate(c - tw * 0.5, c + px * 0.35), None);
        }
    }
    Some(pm)
}

fn pointer(d: f32) -> Option<Pixmap> {
    let s = d * 0.12;
    let mut pm = Pixmap::new(s as u32, s as u32)?;
    let mut pb = PathBuilder::new();
    pb.move_to(s * 0.16, s * 0.12);
    pb.line_to(s * 0.84, s * 0.12);
    pb.line_to(s * 0.5, s * 0.88);
    pb.close();
    let p = pb.finish()?;
    let red = [226, 40, 60];
    pm.stroke_path(&p, &solid(Color::WHITE), &line(s * 0.18), Transform::identity(), None);
    pm.fill_path(&p, &vgrad(0.0, s, &[(0.0, rgba(red, 1.0)), (1.0, rgba(shade(red, 0.8), 1.0))]), FillRule::Winding, Transform::identity(), None);
    Some(pm)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn settle(w: &mut Wheel) {
        w.spun = Instant::now().checked_sub(Duration::from_secs(5));
    }

    #[test]
    fn every_number_comes_up_once() {
        let mut w = Wheel::default();
        w.set_max(12);
        let mut r = 99u32;
        for round in 0..3 {
            let mut seen = Vec::new();
            for _ in 0..12 {
                r = r.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                w.spin(r);
                assert!(w.number().is_none());
                settle(&mut w);
                let n = w.number().unwrap();
                // The pointer is on that number.
                let step = TAU / 12.0;
                let under = ((-w.to).rem_euclid(TAU) / step).round() as usize % 12 + 1;
                assert_eq!(under, n);
                seen.push(n);
            }
            seen.sort();
            assert_eq!(seen, (1..=12).collect::<Vec<_>>(), "round {round}");
            assert_eq!(w.left(), 0);
        }
    }

    /// OVC_SHOT=<dir> also saves pictures.
    #[test]
    fn draws() {
        for (k, (max, spins, since)) in [(6, 1, 9.0), (10, 4, 9.0), (20, 3, 1.0), (20, 20, 9.0)].into_iter().enumerate() {
            for (w, h) in [(1280u32, 720u32), (100, 70)] {
                let mut x = Wheel::default();
                x.set_max(max);
                for i in 0..spins {
                    x.spin(i * 7919 + 3 + (i << 20));
                    settle(&mut x);
                }
                if since < SPIN {
                    x.spun = Instant::now().checked_sub(Duration::from_secs_f32(since));
                }
                let mut img = vec![120u8; (w * h * 4) as usize];
                x.draw(&mut img, w, h, w as f32 * 0.3);
                assert!(img.iter().any(|v| *v != 120));
                if let (1280, Some(dir)) = (w, std::env::var_os("OVC_SHOT")) {
                    image::DynamicImage::ImageRgba8(image::RgbaImage::from_raw(w, h, img).unwrap()).to_rgb8().save(std::path::Path::new(&dir).join(format!("wheel-{k}.png"))).unwrap();
                }
            }
        }
    }
}
