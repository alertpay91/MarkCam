//! The bigger rewards: a jar that fills with marbles, a rocket flying to the Moon and a
//! hidden picture that opens piece by piece. They share the count and the goal with the
//! reward stars (`classtools::Tools`).

use tiny_skia::{Color, FillRule, FilterQuality, LineCap, LineJoin, PathBuilder, Pixmap, PixmapPaint, Stroke, Transform};

use crate::banner::{blend_scaled, circle, draw_text, ease_out_back, fonts, rgba, rrect, shade, shadow, solid, text_path, vgrad};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
pub enum Kind {
    #[default]
    Stars,
    Jar,
    Rocket,
    Picture,
}

impl Kind {
    pub const ALL: [Kind; 4] = [Kind::Stars, Kind::Jar, Kind::Rocket, Kind::Picture];

    pub fn name(self) -> &'static str {
        match self {
            Kind::Stars => "Stars",
            Kind::Jar => "Jar",
            Kind::Rocket => "Rocket",
            Kind::Picture => "Hidden picture",
        }
    }
    /// The button that gives one.
    pub fn give(self) -> &'static str {
        match self {
            Kind::Stars => "Give a star",
            Kind::Jar => "Add a marble",
            Kind::Rocket => "Fly higher",
            Kind::Picture => "Open a piece",
        }
    }
    /// Height on the picture, in picture heights.
    pub fn height(self) -> f32 {
        match self {
            Kind::Stars => 0.0,
            Kind::Jar => JAR_H,
            Kind::Rocket => SKY_H,
            Kind::Picture => CARD_H,
        }
    }
    /// Width on the picture, in picture heights (the stars have their own row on top).
    pub fn width(self) -> f32 {
        match self {
            Kind::Stars => 0.0,
            Kind::Jar => 0.40,
            Kind::Rocket => 0.30,
            Kind::Picture => 0.46,
        }
    }
}

/// Where the user put a reward (`None`: its own corner) and how big, for each kind.
#[derive(Clone, Copy, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Place {
    /// The middle, 0..1 of the picture.
    pub pos: Option<[f32; 2]>,
    pub scale: f32,
}

impl Default for Place {
    fn default() -> Self {
        Place { pos: None, scale: 1.0 }
    }
}

impl Place {
    /// The box (left, top, right, bottom; pixels) of something `size` big, all of it on the
    /// picture.
    pub fn rect(&self, (w, h): (f32, f32), size: (f32, f32), own: (f32, f32)) -> [f32; 4] {
        let c = self.pos.map_or(own, |p| (p[0] * w, p[1] * h));
        let fit = |c: f32, size: f32, all: f32| if size >= all { all * 0.5 } else { c.clamp(size * 0.5, all - size * 0.5) };
        let (cx, cy) = (fit(c.0, size.0, w), fit(c.1, size.1, h));
        [cx - size.0 * 0.5, cy - size.1 * 0.5, cx + size.0 * 0.5, cy + size.1 * 0.5]
    }
}

/// The picture behind the pieces.
pub struct Hidden {
    pub word: &'static str,
    pub pic: Option<Pixmap>,
    /// The order the pieces open in.
    pub order: Vec<usize>,
}

/// Straight-alpha pixels as a pixmap.
pub fn pixmap(px: &[u8], w: u32, h: u32) -> Option<Pixmap> {
    let mut pm = Pixmap::new(w, h)?;
    if px.len() != pm.data().len() {
        return None;
    }
    for (d, s) in pm.data_mut().chunks_exact_mut(4).zip(px.chunks_exact(4)) {
        let a = s[3] as u32;
        for c in 0..3 {
            d[c] = ((s[c] as u32 * a + 127) / 255) as u8;
        }
        d[3] = s[3];
    }
    Some(pm)
}

/// What is drawn once and reused: made again for another picture height, goal or reward.
#[derive(Default)]
pub struct Art {
    key: Option<(Kind, u32, usize, &'static str)>,
    /// Behind the moving things, and in front of them.
    back: Option<Pixmap>,
    front: Option<Pixmap>,
    /// Marbles / rocket and flame / pieces.
    parts: Vec<Pixmap>,
    star: Option<Pixmap>,
}

/// How far along the reward is.
#[derive(Clone, Copy)]
pub struct State {
    pub count: usize,
    pub goal: usize,
    /// Seconds since the last one was given.
    pub since: f32,
}

/// The bottom of a reward in its own corner.
pub const BOTTOM: f32 = 0.95;
const JAR_H: f32 = 0.5;
const SKY_H: f32 = 0.64;
const CARD_H: f32 = 0.56;

impl Art {
    /// `cx`, `base`: the middle of the reward and its bottom on the picture, in pixels; `hf`:
    /// the picture height it is drawn for (its size).
    pub fn draw(&mut self, kind: Kind, frame: &mut [u8], (w, h): (u32, u32), (cx, base, hf): (f32, f32, f32), s: State, hidden: Option<&Hidden>) {
        let key = (kind, hf.round() as u32, s.goal, hidden.map_or("", |x| x.word));
        if self.key != Some(key) {
            *self = Art { key: Some(key), star: crate::classtools::star((hf * 0.075).ceil(), true), ..Default::default() };
            match kind {
                Kind::Stars => {}
                Kind::Jar => self.make_jar(hf),
                Kind::Rocket => self.make_sky(hf, s.goal),
                Kind::Picture => self.make_card(hf, s.goal, hidden),
            }
        }
        let full = s.count >= s.goal;
        // The whole thing does a little dance when the goal is reached.
        let dance = if full && (0.6..2.4).contains(&s.since) { 1.0 + 0.035 * ((s.since - 0.6) * 10.0).sin().abs() } else { 1.0 };
        if kind == Kind::Stars {
            return;
        }
        let top = kind.height() * hf;
        let cy = base - top * 0.5;
        if let Some(b) = &self.back {
            blend_scaled(frame, w, h, b, cx, cy, dance, 1.0);
        }
        match kind {
            Kind::Stars => {}
            Kind::Jar => {
                let jw = Kind::Jar.width() * hf;
                for i in 0..s.count.min(s.goal) {
                    let Some(m) = self.parts.get(i % self.parts.len().max(1)) else { break };
                    let (x, y) = marble(i, s.goal);
                    let (mut px, mut py) = (cx + x * jw, base - y * jw);
                    if i + 1 == s.count && s.since < 0.75 {
                        // Drops in through the neck, with one little bounce.
                        px = cx + x * jw * (0.45 + 0.55 * (s.since / 0.45).min(1.0).powi(2));
                        let from = base - hf * (JAR_H + 0.12);
                        py = if s.since < 0.45 { from + (py - from) * (s.since / 0.45).powi(2) } else { py - hf * 0.03 * ((s.since - 0.45) / 0.3 * std::f32::consts::PI).sin() };
                    }
                    blend_scaled(frame, w, h, m, px, py, 1.0, 1.0);
                }
            }
            Kind::Rocket => {
                let at = |n: f32| cy + top * (0.5 - 0.21 - 0.62 * n / s.goal.max(1) as f32);
                let k = (s.since / 1.1).clamp(0.0, 1.0);
                let k = k * k * (3.0 - 2.0 * k);
                let flying = s.count > 0 && s.since < 1.1;
                let n = s.count as f32 - if flying { 1.0 - k } else { 0.0 };
                let y = at(n) - hf * 0.01;
                if let [rocket, flame] = &self.parts[..] {
                    if flying {
                        let f = 0.85 + 0.25 * (s.since * 40.0).sin();
                        blend_scaled(frame, w, h, flame, cx, y + hf * 0.098, f, 1.0);
                    }
                    let sway = if flying { (s.since * 22.0).sin() * hf * 0.0025 } else { 0.0 };
                    blend_scaled(frame, w, h, rocket, cx + sway, y, 1.0, 1.0);
                }
            }
            Kind::Picture => {
                let side = Kind::Picture.width() * hf;
                let spots = pieces(s.goal);
                let order = hidden.map(|x| &x.order[..]).unwrap_or_default();
                for (i, (p, m)) in spots.iter().zip(&self.parts).enumerate() {
                    let turn = order.iter().position(|&o| o == i).unwrap_or(i);
                    let (px, py) = (cx + (p.0 + p.2 * 0.5 - 0.5) * side, cy - top * 0.5 + (p.1 + p.3 * 0.5) * side);
                    if turn >= s.count {
                        blend_scaled(frame, w, h, m, px, py, 1.0, 1.0);
                    } else if turn + 1 == s.count && s.since < 0.5 {
                        let k = s.since / 0.5;
                        blend_scaled(frame, w, h, m, px, py - k * hf * 0.03, 1.0 + 0.25 * k, 1.0 - k);
                    }
                }
            }
        }
        // In front: the glass of the jar; the name of the picture, once all of it is open.
        if let Some(f) = self.front.as_ref().filter(|_| kind != Kind::Picture || (full && s.since > 0.5)) {
            match kind {
                Kind::Picture => blend_scaled(frame, w, h, f, cx, cy + top * 0.5 - hf * 0.055, 0.6 + 0.4 * ease_out_back((s.since - 0.5) / 0.4), 1.0),
                _ => blend_scaled(frame, w, h, f, cx, cy, dance, 1.0),
            }
        }
        // Reached the goal: stars fly out.
        let t = s.since - 0.6;
        if let Some(star) = self.star.as_ref().filter(|_| full && (0.0..2.2).contains(&t)) {
            for i in 0..14 {
                let a = i as f32 * std::f32::consts::TAU / 14.0 + 0.2;
                let far = hf * (0.34 + 0.1 * (i % 3) as f32) * (1.0 - (-2.6 * t).exp());
                let (x, y) = (cx + a.cos() * far, cy - top * 0.12 + a.sin() * far + hf * 0.1 * t * t);
                blend_scaled(frame, w, h, star, x, y, 0.6 + 0.2 * (i % 3) as f32, ((2.2 - t) / 0.8).min(1.0));
            }
        }
    }

    fn make_jar(&mut self, hf: f32) {
        let id = Transform::identity();
        let (w, h) = (Kind::Jar.width() * hf, JAR_H * hf);
        let body = rrect(w * 0.05, h * 0.13, w * 0.9, h * 0.84, w * 0.17);
        let rim = rrect(w * 0.13, h * 0.03, w * 0.74, h * 0.1, h * 0.04);
        self.back = Pixmap::new(w.ceil() as u32, h.ceil() as u32).map(|mut pm| {
            pm.fill_path(&body, &vgrad(0.0, h, &[(0.0, rgba([206, 232, 255], 0.30)), (1.0, rgba([120, 180, 235], 0.45))]), FillRule::Winding, id, None);
            pm.fill_path(&rim, &solid(rgba([190, 222, 250], 0.40)), FillRule::Winding, id, None);
            pm
        });
        self.front = Pixmap::new(w.ceil() as u32, h.ceil() as u32).map(|mut pm| {
            // A dark line under a white one: seen on a light wall and on a dark one.
            for p in [&body, &rim] {
                pm.stroke_path(p, &solid(rgba([30, 64, 110], 0.55)), &line(hf * 0.012), id, None);
                pm.stroke_path(p, &solid(rgba([240, 249, 255], 0.95)), &line(hf * 0.006), id, None);
            }
            pm.fill_path(&rrect(w * 0.12, h * 0.23, w * 0.06, h * 0.5, w * 0.03), &solid(rgba([255, 255, 255], 0.55)), FillRule::Winding, id, None);
            pm.fill_path(&circle(w * 0.15, h * 0.8, w * 0.03), &solid(rgba([255, 255, 255], 0.55)), FillRule::Winding, id, None);
            pm
        });
        let d = marble_size(self.key.map_or(5, |k| k.2)) * w;
        let colors = [[255, 82, 92], [64, 156, 255], [255, 196, 36], [72, 200, 104], [178, 100, 246], [255, 138, 48], [38, 200, 206]];
        self.parts = colors
            .iter()
            .filter_map(|&c| {
                let mut pm = Pixmap::new(d.ceil() as u32, d.ceil() as u32)?;
                let (m, r) = (d * 0.5, d * 0.485);
                pm.fill_path(&circle(m, m, r), &solid(rgba(shade(c, 0.62), 1.0)), FillRule::Winding, id, None);
                pm.fill_path(&circle(m, m, r * 0.93), &vgrad(0.0, d, &[(0.0, rgba(shade(c, 1.35), 1.0)), (0.5, rgba(c, 1.0)), (1.0, rgba(shade(c, 0.74), 1.0))]), FillRule::Winding, id, None);
                pm.fill_path(&circle(m - r * 0.33, m - r * 0.38, r * 0.23), &solid(rgba([255, 255, 255], 0.8)), FillRule::Winding, id, None);
                pm.fill_path(&circle(m + r * 0.42, m + r * 0.42, r * 0.1), &solid(rgba([255, 255, 255], 0.35)), FillRule::Winding, id, None);
                Some(pm)
            })
            .collect();
    }

    fn make_sky(&mut self, hf: f32, goal: usize) {
        let id = Transform::identity();
        let (w, h) = (Kind::Rocket.width() * hf, SKY_H * hf);
        let fill = |pm: &mut Pixmap, x: f32, y: f32, r: f32, c: Color| pm.fill_path(&circle(x, y, r), &solid(c), FillRule::Winding, id, None);
        self.back = Pixmap::new(w.ceil() as u32, h.ceil() as u32).map(|mut pm| {
            let m = hf * 0.008;
            let sky = rrect(m, m, w - 2.0 * m, h - 2.0 * m, w * 0.16);
            pm.fill_path(&sky, &vgrad(0.0, h, &[(0.0, rgba([14, 16, 48], 0.94)), (0.65, rgba([42, 34, 104], 0.94)), (1.0, rgba([52, 92, 178], 0.94))]), FillRule::Winding, id, None);
            pm.stroke_path(&sky, &solid(rgba([255, 255, 255], 0.9)), &line(hf * 0.007), id, None);
            // Little stars, always the same ones.
            let mut seed = 77u32;
            let mut rnd = || {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (seed >> 16) as f32 / 65_535.0
            };
            for _ in 0..34 {
                let (x, y, r) = (w * (0.09 + 0.82 * rnd()), h * (0.04 + 0.7 * rnd()), hf * (0.0012 + 0.0022 * rnd()));
                fill(&mut pm, x, y, r, rgba([255, 255, 255], 0.85));
            }
            // The Moon, the Earth and a dot for every step between them.
            let (c, r) = (w * 0.5, hf * 0.082);
            let my = h * 0.17;
            fill(&mut pm, c, my, r * 1.22, rgba([255, 246, 200], 0.16));
            fill(&mut pm, c, my, r, rgba([250, 238, 190], 1.0));
            for (x, y, k) in [(-0.45, -0.3, 0.2), (0.4, -0.42, 0.14), (0.52, 0.22, 0.2), (-0.3, 0.45, 0.15), (0.05, 0.02, 0.12)] {
                fill(&mut pm, c + x * r, my + y * r, k * r, rgba([222, 204, 146], 1.0));
            }
            let (ey, er) = (h * 0.87, hf * 0.068);
            fill(&mut pm, c, ey, er * 1.14, rgba([150, 210, 255], 0.35));
            fill(&mut pm, c, ey, er, rgba([44, 134, 232], 1.0));
            for (x, y, k) in [(-0.42, -0.25, 0.34), (-0.18, -0.45, 0.24), (0.38, 0.12, 0.34), (0.5, -0.2, 0.22), (-0.3, 0.5, 0.2)] {
                fill(&mut pm, c + x * er, ey + y * er, k * er, rgba([86, 192, 92], 1.0));
            }
            for y in (1..goal).map(|i| 0.79 - 0.62 * i as f32 / goal as f32).filter(|y| *y > 0.32) {
                fill(&mut pm, c, h * y, hf * 0.006, rgba([255, 255, 255], 0.75));
            }
            pm
        });
        // The rocket and its flame, on a square of `s` px with the middle at (0, 0).
        let s = hf * 0.17;
        let shape = |pts: &[(f32, f32, f32, f32)]| {
            let mut pb = PathBuilder::new();
            for (i, &(qx, qy, x, y)) in pts.iter().enumerate() {
                let f = |v: f32| (v + 0.5) * s;
                if i == 0 { pb.move_to(f(x), f(y)) } else { pb.quad_to(f(qx), f(qy), f(x), f(y)) }
            }
            pb.close();
            pb.finish()
        };
        let new = || Pixmap::new(s.ceil() as u32, s.ceil() as u32);
        let hull = shape(&[(0.0, 0.0, 0.0, -0.46), (0.15, -0.34, 0.17, -0.12), (0.18, 0.08, 0.11, 0.28), (0.0, 0.3, -0.11, 0.28), (-0.18, 0.08, -0.17, -0.12), (-0.15, -0.34, 0.0, -0.46)]);
        let nose = shape(&[(0.0, 0.0, 0.0, -0.46), (0.11, -0.37, 0.147, -0.23), (0.0, -0.18, -0.147, -0.23), (-0.11, -0.37, 0.0, -0.46)]);
        let fin = |k: f32| shape(&[(0.0, 0.0, 0.14 * k, 0.06), (0.32 * k, 0.12, 0.31 * k, 0.38), (0.22 * k, 0.26, 0.1 * k, 0.26), (0.12 * k, 0.16, 0.14 * k, 0.06)]);
        let (fl, fr) = (fin(-1.0), fin(1.0));
        let rocket = new().map(|mut pm| {
            for p in [&fl, &fr, &hull].into_iter().flatten() {
                pm.stroke_path(p, &solid(rgba([36, 30, 74], 1.0)), &line(s * 0.05), id, None);
            }
            for p in [&fl, &fr].into_iter().flatten() {
                pm.fill_path(p, &solid(rgba([238, 62, 72], 1.0)), FillRule::Winding, id, None);
            }
            if let Some(p) = &hull {
                pm.fill_path(p, &vgrad(0.0, s, &[(0.0, Color::WHITE), (1.0, rgba([206, 216, 236], 1.0))]), FillRule::Winding, id, None);
            }
            if let Some(p) = &nose {
                pm.fill_path(p, &solid(rgba([238, 62, 72], 1.0)), FillRule::Winding, id, None);
            }
            fill(&mut pm, s * 0.5, s * 0.46, s * 0.09, rgba([36, 30, 74], 1.0));
            fill(&mut pm, s * 0.5, s * 0.46, s * 0.066, rgba([92, 196, 255], 1.0));
            fill(&mut pm, s * 0.48, s * 0.44, s * 0.02, rgba([255, 255, 255], 0.9));
            pm
        });
        let flame = new().map(|mut pm| {
            for (k, c) in [(1.0f32, [255, 122, 24]), (0.58, [255, 226, 84])] {
                if let Some(p) = shape(&[(0.0, 0.0, 0.0, -0.3), (0.2 * k, -0.18, 0.0, -0.3 + 0.62 * k), (-0.2 * k, -0.18, 0.0, -0.3)]) {
                    pm.fill_path(&p, &solid(rgba(c, 1.0)), FillRule::Winding, id, None);
                }
            }
            pm
        });
        self.parts = rocket.into_iter().chain(flame).collect();
    }

    fn make_card(&mut self, hf: f32, goal: usize, hidden: Option<&Hidden>) {
        let id = Transform::identity();
        let (w, h) = (Kind::Picture.width() * hf, CARD_H * hf);
        self.back = Pixmap::new(w.ceil() as u32, h.ceil() as u32).map(|mut pm| {
            let m = hf * 0.006;
            let card = rrect(m, m, w - 2.0 * m, h - 2.0 * m, w * 0.08);
            pm.fill_path(&card, &vgrad(0.0, h, &[(0.0, Color::WHITE), (1.0, rgba([222, 236, 255], 1.0))]), FillRule::Winding, id, None);
            pm.stroke_path(&card, &solid(rgba([40, 110, 226], 1.0)), &line(hf * 0.009), id, None);
            if let Some(p) = hidden.and_then(|x| x.pic.as_ref()) {
                let k = w * 0.8 / p.width().max(p.height()) as f32;
                let (x, y) = ((w - p.width() as f32 * k) * 0.5, (w - p.height() as f32 * k) * 0.5);
                pm.draw_pixmap(0, 0, p.as_ref(), &PixmapPaint { quality: FilterQuality::Bicubic, ..Default::default() }, Transform::from_scale(k, k).post_translate(x, y), None);
            }
            pm
        });
        // Its name, under it.
        let word = hidden.map_or("", |x| x.word);
        let mut px = hf * 0.075;
        let wide = text_path(&fonts().round, word, px).1;
        px *= (w * 0.86 / wide.max(1.0)).min(1.0);
        let (path, tw) = text_path(&fonts().round, word, px);
        self.front = path.zip(Pixmap::new(w.ceil() as u32, (hf * 0.1).ceil() as u32)).map(|(p, mut pm)| {
            draw_text(&mut pm, &p, ((w - tw) * 0.5, hf * 0.05 + px * 0.33), &solid(rgba([24, 74, 168], 1.0)), None, None, None);
            pm
        });
        let colors = [[74, 144, 255], [255, 106, 120], [255, 180, 40], [84, 196, 120], [160, 110, 245]];
        self.parts = pieces(goal)
            .into_iter()
            .enumerate()
            .filter_map(|(i, (_, _, pw, ph))| {
                let (pw, ph, c) = (pw * w, ph * w, colors[i % colors.len()]);
                let mut pm = Pixmap::new(pw.ceil() as u32, ph.ceil() as u32)?;
                let m = hf * 0.004;
                let tile = rrect(m, m, pw - 2.0 * m, ph - 2.0 * m, hf * 0.016);
                // White to its very edges: nothing shows between two pieces.
                pm.fill(Color::WHITE);
                shadow(&mut pm, &tile, 0.0, m * 0.5, m, 0.35);
                pm.fill_path(&tile, &vgrad(0.0, ph, &[(0.0, rgba(shade(c, 1.2), 1.0)), (1.0, rgba(shade(c, 0.86), 1.0))]), FillRule::Winding, id, None);
                let px = ph.min(pw) * 0.6;
                let (path, tw) = text_path(&fonts().round, "?", px);
                if let Some(p) = path {
                    draw_text(&mut pm, &p, ((pw - tw) * 0.5, ph * 0.5 + px * 0.35), &solid(rgba([255, 255, 255], 0.92)), None, None, None);
                }
                Some(pm)
            })
            .collect();
    }
}

fn line(width: f32) -> Stroke {
    Stroke { width, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Default::default() }
}

/// Marble size, in jar widths.
fn marble_size(goal: usize) -> f32 {
    if goal > 5 { 0.26 } else { 0.38 }
}

/// Where marble `i` lies: from the middle of the jar and up from the bottom, in jar widths.
/// Rows of 2 and 1 (or 3 and 2), each lying in the gaps of the one below.
fn marble(i: usize, goal: usize) -> (f32, f32) {
    let d = marble_size(goal);
    let wide = if goal > 5 { 3 } else { 2 };
    let gap = (0.8 - d) / (wide - 1) as f32;
    let up = (d * d - gap * gap / 4.0).sqrt();
    let (mut row, mut left) = (0, i);
    loop {
        let n = wide - row % 2;
        if left < n {
            return ((left as f32 - (n - 1) as f32 / 2.0) * gap, 0.055 + d * 0.5 + row as f32 * up);
        }
        left -= n;
        row += 1;
    }
}

/// The pieces over the picture: x, y, width, height, in card widths.
fn pieces(goal: usize) -> Vec<(f32, f32, f32, f32)> {
    let rows: &[usize] = match goal {
        0..=3 => &[1, 2],
        4..=5 => &[2, 3],
        _ => &[3, 4, 3],
    };
    let (m, side) = (0.04, 0.92);
    let high = side / rows.len() as f32;
    rows.iter()
        .enumerate()
        .flat_map(|(r, &n)| (0..n).map(move |c| (m + side * c as f32 / n as f32, m + r as f32 * high, side / n as f32, high)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marbles_fit_the_jar_and_do_not_overlap() {
        for goal in [3, 5, 10] {
            let d = marble_size(goal);
            let all: Vec<_> = (0..goal).map(|i| marble(i, goal)).collect();
            for (i, a) in all.iter().enumerate() {
                assert!(a.0.abs() + d / 2.0 <= 0.44 && a.1 + d / 2.0 < 0.87 * JAR_H / Kind::Jar.width(), "goal {goal}, marble {i}: {a:?}");
                for b in &all[..i] {
                    assert!(((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt() > d * 0.98, "goal {goal}: {a:?} {b:?}");
                }
            }
        }
    }

    #[test]
    fn a_piece_for_every_step() {
        for goal in [3, 5, 10] {
            assert_eq!(pieces(goal).len(), goal);
        }
    }

    /// Every reward in every state, at odd sizes; OVC_SHOT=<dir> also saves pictures.
    #[test]
    fn draws_in_every_state() {
        let mut pic = Pixmap::new(64, 48).unwrap();
        pic.fill(Color::from_rgba8(220, 60, 40, 255));
        let hidden = Hidden { word: "hot dog", pic: Some(pic), order: vec![3, 0, 4, 1, 2, 9, 8, 7, 6, 5] };
        for (w, h) in [(1280u32, 720u32), (641, 479), (64, 64)] {
            for kind in Kind::ALL {
                for (k, (count, goal, since)) in [(0, 5, 9.0), (2, 5, 0.3), (3, 3, 1.4), (7, 10, 9.0), (10, 10, 9.0)].into_iter().enumerate() {
                    let mut img = vec![120u8; (w * h * 4) as usize];
                    Art::default().draw(kind, &mut img, (w, h), (w as f32 * 0.8, h as f32 * BOTTOM, h as f32), State { count, goal, since }, Some(&hidden));
                    assert_eq!(kind != Kind::Stars, img.iter().any(|v| *v != 120), "{kind:?}");
                    if let (1280, Some(dir)) = (w, std::env::var_os("OVC_SHOT")) {
                        let img = image::RgbaImage::from_raw(w, h, img).unwrap();
                        image::DynamicImage::ImageRgba8(img).to_rgb8().save(std::path::Path::new(&dir).join(format!("reward-{kind:?}-{k}.png"))).unwrap();
                    }
                }
            }
        }
    }
}
