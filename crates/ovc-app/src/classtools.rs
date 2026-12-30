//! Things for running a class, drawn on the picture: a countdown / stopwatch, dice and
//! reward stars. Like the name banner they always read normally, also with Mirror on.

use std::time::{Duration, Instant};

use tiny_skia::{Color, FillRule, LineCap, LineJoin, Path, PathBuilder, Pixmap, PixmapPaint, Stroke, Transform};

use crate::rewards;
use crate::banner::{blend, blend_scaled, circle, draw_text, ease_out_back, fonts, rgba, rrect, shade, shadow, solid, text_path, vgrad};

/// How long the dice tumble before they show their number.
const ROLL: f32 = 1.2;
/// How long "Time's up" pulses.
const ALARM: f32 = 8.0;

pub struct Timer {
    /// Countdown length in seconds; 0 = a stopwatch.
    pub total: u32,
    /// Time counted before the last pause, and when it was last started.
    before: Duration,
    running: Option<Instant>,
}

impl Timer {
    pub fn start(total: u32) -> Self {
        Timer { total, before: Duration::ZERO, running: Some(Instant::now()) }
    }
    fn elapsed(&self) -> f32 {
        (self.before + self.running.map_or(Duration::ZERO, |r| r.elapsed())).as_secs_f32()
    }
    pub fn is_running(&self) -> bool {
        self.running.is_some()
    }
    pub fn pause_or_go(&mut self) {
        match self.running.take() {
            Some(r) => self.before += r.elapsed(),
            None => self.running = Some(Instant::now()),
        }
    }
    /// Seconds shown: left (rounded up) or passed.
    fn shown(&self) -> u32 {
        if self.total > 0 { (self.total as f32 - self.elapsed()).max(0.0).ceil() as u32 } else { self.elapsed() as u32 }
    }
}

pub struct Dice {
    rolled: Instant,
    faces: Vec<usize>,
}

/// Everything on the picture, plus what the panel has picked.
pub struct Tools {
    pub timer: Option<Timer>,
    pub dice: Option<Dice>,
    pub dice_count: usize,
    pub stars_on: bool,
    pub stars: usize,
    pub goal: usize,
    /// What the count is shown as, and (not for the stars) on the right side.
    pub reward: rewards::Kind,
    pub reward_right: bool,
    /// Where the user moved each kind of reward, and how big it is.
    pub places: [rewards::Place; 4],
    /// Where the reward is on the picture now (left, top, right, bottom; 0..1).
    pub reward_rect: Option<[f32; 4]>,
    pub hidden: Option<rewards::Hidden>,
    art: rewards::Art,
    pub wheel: crate::wheel::Wheel,
    pub card: crate::card::Card,
    /// Rewards make a sound.
    pub sound: bool,
    /// When the last star was given.
    starred: Option<Instant>,
    /// Fraction of the width trimmed off each side by a 4:3 app (see `banner::Live`).
    pub inset_x: f32,
    seed: u32,
    // Drawn once, reused while nothing changes.
    clock: Option<((u32, u32, bool), Pixmap)>,
    faces: Option<(u32, Vec<Pixmap>)>,
    star: Option<(u32, Pixmap, Pixmap)>,
}

impl Default for Tools {
    fn default() -> Self {
        let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.subsec_nanos()) | 1;
        Tools {
            timer: None,
            dice: None,
            dice_count: 1,
            stars_on: false,
            stars: 0,
            goal: 5,
            reward: Default::default(),
            reward_right: true,
            places: Default::default(),
            reward_rect: None,
            hidden: None,
            art: Default::default(),
            wheel: Default::default(),
            card: crate::card::Card { with_stars: true, ..Default::default() },
            sound: false,
            starred: None,
            inset_x: 0.0,
            seed,
            clock: None,
            faces: None,
            star: None,
        }
    }
}

impl Tools {
    /// Anything to draw.
    pub fn active(&self) -> bool {
        self.timer.is_some() || self.dice.is_some() || self.stars_on || self.wheel.on || self.card.shown.is_some()
    }

    fn random(&mut self) -> u32 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 17;
        self.seed ^= self.seed << 5;
        self.seed
    }

    /// The hidden picture is on and has no picture yet.
    pub fn wants_picture(&self) -> bool {
        self.stars_on && self.reward == rewards::Kind::Picture && self.hidden.is_none()
    }

    /// Any of `n` things.
    pub fn pick(&mut self, n: usize) -> usize {
        (self.random() >> 8) as usize % n.max(1)
    }

    /// Hide this picture; its pieces open in a random order.
    pub fn hide_picture(&mut self, word: &'static str, pic: Option<Pixmap>) {
        self.new_order();
        if let Some(h) = &mut self.hidden {
            (h.word, h.pic) = (word, pic);
        }
    }

    /// Start over: nothing earned, another hidden picture.
    pub fn start_over(&mut self) {
        self.stars = 0;
        self.starred = None;
        self.hidden = None;
    }

    pub fn set_goal(&mut self, n: usize) {
        self.goal = n;
        self.stars = self.stars.min(n);
        if self.hidden.is_some() {
            self.new_order();
        }
    }

    fn new_order(&mut self) {
        let mut order: Vec<usize> = (0..self.goal).collect();
        for i in (1..order.len()).rev() {
            let j = self.pick(i + 1);
            order.swap(i, j);
        }
        match &mut self.hidden {
            Some(h) => h.order = order,
            None => self.hidden = Some(rewards::Hidden { word: "", pic: None, order }),
        }
    }

    /// 1..=6, each equally likely.
    fn die(&mut self) -> usize {
        loop {
            self.random();
            let v = self.seed >> 29; // 0..=7
            if (1..=6).contains(&v) {
                return v as usize;
            }
        }
    }

    pub fn spin(&mut self) {
        let r = self.random();
        self.wheel.spin(r);
    }

    pub fn roll(&mut self) {
        let faces = (0..self.dice_count.clamp(1, 2)).map(|_| self.die()).collect();
        self.dice = Some(Dice { rolled: Instant::now(), faces });
    }

    pub fn give_star(&mut self) {
        self.stars_on = true;
        if self.stars < self.goal {
            self.stars += 1;
            self.starred = Some(Instant::now());
            if self.sound {
                crate::sounds::play(if self.stars == self.goal { crate::sounds::Sound::TaDa } else { crate::sounds::Sound::Star });
            }
        }
    }

    pub fn take_star(&mut self) {
        self.stars = self.stars.saturating_sub(1);
        self.starred = None;
    }

    /// Where the current reward was put.
    pub fn place(&mut self) -> &mut rewards::Place {
        &mut self.places[self.reward as usize]
    }

    /// The reward is under this point of the picture (0..1).
    pub fn reward_at(&self, u: f32, v: f32) -> bool {
        self.stars_on && self.reward_rect.is_some_and(|r| u >= r[0] && u <= r[2] && v >= r[1] && v <= r[3])
    }

    /// Drag the reward: its middle goes here (0..1), never off the picture.
    pub fn move_reward(&mut self, u: f32, v: f32) {
        let half = self.reward_rect.map_or((0.0, 0.0), |r| ((r[2] - r[0]) * 0.5, (r[3] - r[1]) * 0.5));
        let fit = |c: f32, half: f32| if half >= 0.5 { 0.5 } else { c.clamp(half, 1.0 - half) };
        self.place().pos = Some([fit(u, half.0), fit(v, half.1)]);
    }

    /// Bigger or smaller, around its middle.
    pub fn size_reward(&mut self, by: f32) {
        // From its corner it would grow in from the side: stay where it is.
        if let (None, Some(r)) = (self.place().pos, self.reward_rect) {
            self.place().pos = Some([(r[0] + r[2]) * 0.5, (r[1] + r[3]) * 0.5]);
        }
        let p = self.place();
        p.scale = (p.scale * by).clamp(0.4, 1.6);
    }

    pub fn draw(&mut self, frame: &mut [u8], w: u32, h: u32) {
        if w < 64 || h < 64 || frame.len() < (w * h * 4) as usize {
            return;
        }
        let hf = h as f32;
        let edge = w as f32 * (0.025 + self.inset_x.clamp(0.0, 0.2));
        self.draw_timer(frame, w, h, w as f32 - edge, hf);
        // A big reward and the wheel stand in the bottom corners, side by side when they
        // share one; the dice come next to them.
        let (mut l, mut r, gap) = (edge, w as f32 - edge, hf * 0.02);
        let mut place = |width: f32, right: bool| {
            if right {
                r -= width + gap;
                r + gap + width * 0.5
            } else {
                l += width + gap;
                l - gap - width * 0.5
            }
        };
        self.reward_rect = None;
        let spot = self.places[self.reward as usize];
        let hr = hf * spot.scale.clamp(0.4, 1.6);
        let big = if self.stars_on { self.reward.width() * hr } else { 0.0 };
        if big > 0.0 {
            let tall = self.reward.height() * hr;
            // Moved by the user: it leaves its corner to the others.
            let own = if spot.pos.is_none() { place(big, self.reward_right) } else { 0.0 };
            let r = spot.rect((w as f32, hf), (big, tall), (own, hf * rewards::BOTTOM - tall * 0.5));
            self.reward_rect = Some([r[0] / w as f32, r[1] / hf, r[2] / w as f32, r[3] / hf]);
            let at = ((r[0] + r[2]) * 0.5, r[3], hr);
            let state = rewards::State { count: self.stars, goal: self.goal, since: self.starred.map_or(9.0, |s| s.elapsed().as_secs_f32()) };
            self.art.draw(self.reward, frame, (w, h), at, state, self.hidden.as_ref());
        } else {
            self.draw_stars(frame, w, h, edge, hr);
        }
        if self.wheel.on {
            let cx = place(crate::wheel::SIZE * hf, self.wheel.right);
            self.wheel.draw(frame, w, h, cx);
        }
        self.draw_dice(frame, w, h, r, hf);
        self.card.draw(frame, w, h, self.stars, self.goal);
    }

    /// Top right: a round clock with the time and a ring running out.
    fn draw_timer(&mut self, frame: &mut [u8], w: u32, h: u32, right: f32, hf: f32) {
        let Some(t) = &self.timer else { return };
        let over = t.total > 0 && t.elapsed() >= t.total as f32;
        let secs = t.shown();
        let d = (hf * 0.25).ceil();
        let key = (secs, h, over);
        if self.clock.as_ref().is_none_or(|c| c.0 != key) {
            let part = if t.total > 0 { secs as f32 / t.total as f32 } else { (secs % 60) as f32 / 60.0 };
            let hurry = t.total > 0 && (over || (secs <= 10 && t.total > 10));
            self.clock = clock(d, secs, part, hurry).map(|p| (key, p));
        }
        let since = t.elapsed() - t.total as f32;
        let pulse = if over && since < ALARM { 1.0 + 0.09 * (since * 9.0).sin().abs() } else { 1.0 };
        if let Some((_, pm)) = &self.clock {
            blend_scaled(frame, w, h, pm, right - d * 0.5, hf * 0.03 + d * 0.5, pulse, 1.0);
        }
    }

    /// Bottom right: the dice tumble, then land on their numbers.
    fn draw_dice(&mut self, frame: &mut [u8], w: u32, h: u32, right: f32, hf: f32) {
        let Some(dice) = &self.dice else { return };
        let side = (hf * 0.24).ceil();
        if self.faces.as_ref().is_none_or(|f| f.0 != h) {
            self.faces = Some((h, (1..=6).filter_map(|n| die_face(side, n)).collect()));
        }
        let Some((_, faces)) = self.faces.as_ref().filter(|f| f.1.len() == 6) else { return };
        let t = dice.rolled.elapsed().as_secs_f32();
        for (i, &n) in dice.faces.iter().enumerate() {
            let (cx, cy) = (right - side * (0.5 + i as f32 * 0.98), hf * 0.95 - side * 0.5);
            if t >= ROLL {
                // Lands with a little bounce.
                blend_scaled(frame, w, h, &faces[n - 1], cx, cy, 0.8 + 0.2 * ease_out_back((t - ROLL) / 0.35), 1.0);
                continue;
            }
            let left = 1.0 - t / ROLL;
            // Another face every blink, slower toward the end.
            let step = ((1.0 - left * left) * 14.0) as usize;
            let pm = &faces[(n + step * 5 + i * 2) % 6];
            let turn = left * left * if i == 0 { 620.0 } else { -540.0 };
            let size = (side * 1.45).ceil() as u32;
            let Some(mut tmp) = Pixmap::new(size, size) else { return };
            let (c, k) = (size as f32 * 0.5, 0.8);
            let tf = Transform::from_translate(-side * 0.5, -side * 0.5).post_scale(k, k).post_rotate(turn).post_translate(c, c);
            tmp.draw_pixmap(0, 0, pm.as_ref(), &PixmapPaint { quality: tiny_skia::FilterQuality::Bilinear, ..Default::default() }, tf, None);
            let hop = (t * 9.0 + i as f32).sin().abs() * left * hf * 0.13;
            let slide = left * left * hf * 0.35;
            blend(frame, w, h, &tmp, (cx - c - slide) as i32, (cy - c - hop) as i32, 1.0, None);
        }
    }

    /// Top left, or where the user put them: the stars earned so far, the rest as empty
    /// places. `hf`: the picture height they are drawn for (their size).
    fn draw_stars(&mut self, frame: &mut [u8], w: u32, h: u32, left: f32, hf: f32) {
        if !self.stars_on {
            return;
        }
        let side = (hf * if self.goal > 5 { 0.085 } else { 0.12 }).ceil() as u32;
        if self.star.as_ref().is_none_or(|s| s.0 != side) {
            self.star = star(side as f32, true).zip(star(side as f32, false)).map(|(a, b)| (side, a, b));
        }
        let Some((_, gold, empty)) = &self.star else { return };
        let (fw, fh, s) = (w as f32, h as f32, side as f32);
        let row = (s * (0.02 + 0.98 * self.goal as f32), s);
        let r = self.places[rewards::Kind::Stars as usize].rect((fw, fh), row, (left + row.0 * 0.5, fh * 0.035 + s * 0.5));
        self.reward_rect = Some([r[0] / fw, r[1] / fh, r[2] / fw, r[3] / fh]);
        let t = self.starred.map_or(9.0, |s| s.elapsed().as_secs_f32());
        let full = self.stars >= self.goal;
        for i in 0..self.goal {
            let (cx, cy) = (r[0] + s * (0.5 + i as f32 * 0.98), r[1] + s * 0.5);
            if i >= self.stars {
                blend_scaled(frame, w, h, empty, cx, cy, 1.0, 1.0);
            } else if i + 1 == self.stars && t < 0.7 {
                // The new star flies in big and settles.
                blend_scaled(frame, w, h, empty, cx, cy, 1.0, 1.0);
                let k = 1.0 - ease_out_back(t / 0.7);
                blend_scaled(frame, w, h, gold, cx + k * w as f32 * 0.3, cy + k * hf * 0.35, 1.0 + k.max(0.0) * 3.0, (t / 0.15).min(1.0));
            } else {
                // All of them: a wave runs through the row.
                let wave = if full && t < 5.0 { 0.28 * ((t - 0.7) * 6.0 - i as f32 * 0.7).sin().max(0.0) } else { 0.0 };
                blend_scaled(frame, w, h, gold, cx, cy, 1.0 + wave, 1.0);
            }
        }
    }
}

fn stroke(width: f32) -> Stroke {
    Stroke { width, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Default::default() }
}

/// A clock face `d` px across. `part` of its ring is lit.
fn clock(d: f32, secs: u32, part: f32, hurry: bool) -> Option<Pixmap> {
    let mut pm = Pixmap::new(d as u32, d as u32)?;
    let (c, r) = (d * 0.5, d * 0.42);
    let (light, dark) = if hurry { ([255, 120, 110], [206, 30, 52]) } else { ([96, 190, 255], [28, 88, 214]) };
    let id = Transform::identity();
    let disc = circle(c, c, r);
    shadow(&mut pm, &disc, 0.0, d * 0.02, d * 0.025, 0.45);
    pm.fill_path(&disc, &vgrad(c - r, c + r, &[(0.0, Color::WHITE), (1.0, rgba([226, 234, 246], 1.0))]), FillRule::Winding, id, None);
    let ring = r * 0.86;
    pm.stroke_path(&circle(c, c, ring), &solid(rgba([204, 214, 230], 1.0)), &stroke(r * 0.17), id, None);
    if part > 0.0 {
        // From the top, clockwise.
        let n = (part.min(1.0) * 90.0).ceil().max(1.0) as usize;
        let mut pb = PathBuilder::new();
        for i in 0..=n {
            let a = part.min(1.0) * i as f32 / n as f32 * std::f32::consts::TAU;
            let (x, y) = (c + a.sin() * ring, c - a.cos() * ring);
            if i == 0 { pb.move_to(x, y) } else { pb.line_to(x, y) }
        }
        if let Some(p) = pb.finish() {
            pm.stroke_path(&p, &vgrad(c - r, c + r, &[(0.0, rgba(light, 1.0)), (1.0, rgba(dark, 1.0))]), &stroke(r * 0.17), id, None);
        }
    }
    let label = format!("{}:{:02}", secs / 60, secs % 60);
    let px = r * if label.len() > 4 { 0.5 } else { 0.6 };
    let (path, tw) = text_path(&fonts().round, &label, px);
    if let Some(p) = path {
        draw_text(&mut pm, &p, (c - tw * 0.5, c + px * 0.35), &solid(rgba(shade(dark, 0.8), 1.0)), None, None, None);
    }
    Some(pm)
}

/// One side of a die (with room for its shadow), `side` px.
fn die_face(side: f32, n: usize) -> Option<Pixmap> {
    let mut pm = Pixmap::new(side as u32, side as u32)?;
    let (m, id) = (side * 0.1, Transform::identity());
    let s = side - 2.0 * m;
    let body = rrect(m, m, s, s, s * 0.2);
    shadow(&mut pm, &body, 0.0, side * 0.025, side * 0.03, 0.5);
    pm.fill_path(&body, &vgrad(m, m + s, &[(0.0, Color::WHITE), (1.0, rgba([214, 222, 236], 1.0))]), FillRule::Winding, id, None);
    pm.stroke_path(&body, &solid(rgba([150, 164, 190], 1.0)), &stroke(side * 0.012), id, None);
    // Pips on a 3x3 grid.
    let spots: &[(f32, f32)] = match n {
        1 => &[(0.0, 0.0)],
        2 => &[(-1.0, -1.0), (1.0, 1.0)],
        3 => &[(-1.0, -1.0), (0.0, 0.0), (1.0, 1.0)],
        4 => &[(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)],
        5 => &[(-1.0, -1.0), (1.0, -1.0), (0.0, 0.0), (-1.0, 1.0), (1.0, 1.0)],
        _ => &[(-1.0, -1.0), (1.0, -1.0), (-1.0, 0.0), (1.0, 0.0), (-1.0, 1.0), (1.0, 1.0)],
    };
    let color = if n == 1 { [214, 36, 58] } else { [34, 44, 72] };
    for &(x, y) in spots {
        let r = s * if n == 1 { 0.15 } else { 0.1 };
        pm.fill_path(&circle(side * 0.5 + x * s * 0.27, side * 0.5 + y * s * 0.27, r), &solid(rgba(color, 1.0)), FillRule::Winding, id, None);
    }
    Some(pm)
}

fn star_path(c: f32, r: f32) -> Option<Path> {
    let mut pb = PathBuilder::new();
    for i in 0..10 {
        let a = i as f32 * std::f32::consts::TAU / 10.0;
        let k = if i % 2 == 0 { r } else { r * 0.52 };
        let (x, y) = (c + a.sin() * k, c - a.cos() * k);
        if i == 0 { pb.move_to(x, y) } else { pb.line_to(x, y) }
    }
    pb.close();
    pb.finish()
}

pub(crate) fn star(side: f32, gold: bool) -> Option<Pixmap> {
    let mut pm = Pixmap::new(side as u32, side as u32)?;
    let id = Transform::identity();
    let p = star_path(side * 0.5, side * 0.38)?;
    let y = (side * 0.1, side * 0.9);
    if gold {
        shadow(&mut pm, &p, 0.0, side * 0.03, side * 0.04, 0.5);
        pm.stroke_path(&p, &solid(rgba([196, 112, 0], 1.0)), &stroke(side * 0.13), id, None);
        let fill = vgrad(y.0, y.1, &[(0.0, rgba([255, 240, 140], 1.0)), (1.0, rgba([255, 176, 20], 1.0))]);
        pm.stroke_path(&p, &fill, &stroke(side * 0.06), id, None);
        pm.fill_path(&p, &fill, FillRule::Winding, id, None);
    } else {
        pm.stroke_path(&p, &solid(rgba([20, 28, 48], 0.55)), &stroke(side * 0.13), id, None);
        pm.fill_path(&p, &solid(rgba([20, 28, 48], 0.35)), FillRule::Winding, id, None);
        pm.stroke_path(&p, &solid(rgba([255, 255, 255], 0.75)), &stroke(side * 0.045), id, None);
    }
    Some(pm)
}

#[cfg(test)]
mod tests {
    use super::*;


    #[test]
    fn rewards_move_and_resize() {
        let (w, h) = (640u32, 360u32);
        let mut frame = vec![0u8; (w * h * 4) as usize];
        for kind in rewards::Kind::ALL {
            let mut t = Tools { stars_on: true, reward: kind, ..Default::default() };
            t.draw(&mut frame, w, h);
            let own = t.reward_rect.expect("on the picture");
            assert!(t.reward_at((own[0] + own[2]) / 2.0, (own[1] + own[3]) / 2.0));
            // Bigger from its corner: around its own middle.
            t.size_reward(0.8);
            t.draw(&mut frame, w, h);
            let small = t.reward_rect.unwrap();
            assert!(small[2] - small[0] < own[2] - own[0]);
            t.move_reward(0.5, 0.5);
            t.draw(&mut frame, w, h);
            let r = t.reward_rect.unwrap();
            assert!(((r[0] + r[2]) / 2.0 - 0.5).abs() < 0.01 && ((r[1] + r[3]) / 2.0 - 0.5).abs() < 0.01, "{kind:?} {r:?}");
            // Never off the picture.
            t.move_reward(9.0, -9.0);
            t.draw(&mut frame, w, h);
            let r = t.reward_rect.unwrap();
            assert!(r[0] >= -0.001 && r[1] >= -0.001 && r[2] <= 1.001 && r[3] <= 1.001, "{kind:?} {r:?}");
            // Each kind has its own place.
            assert!(t.places.iter().filter(|p| p.pos.is_some()).count() == 1);
        }
    }

    #[test]
    fn hidden_picture_life() {
        let mut t = Tools { seed: 99, stars_on: true, reward: rewards::Kind::Picture, ..Default::default() };
        assert!(t.wants_picture());
        t.hide_picture("lion", None);
        assert!(!t.wants_picture());
        t.set_goal(10);
        let mut o = t.hidden.as_ref().unwrap().order.clone();
        o.sort();
        assert_eq!(o, (0..10).collect::<Vec<_>>());
        assert_eq!(t.hidden.as_ref().unwrap().word, "lion");
        t.give_star();
        t.start_over();
        assert!(t.stars == 0 && t.wants_picture());
    }

    #[test]
    fn dice_are_fair_enough() {
        let mut t = Tools { seed: 12345, ..Default::default() };
        let mut n = [0usize; 7];
        for _ in 0..6000 {
            n[t.die()] += 1;
        }
        assert!(n[0] == 0 && n[1..].iter().all(|c| (850..1150).contains(c)), "{n:?}");
    }

    #[test]
    fn timer_counts_and_pauses() {
        let mut t = Timer::start(60);
        assert_eq!(t.shown(), 60);
        t.before = Duration::from_millis(58_500);
        assert_eq!(t.shown(), 2);
        t.pause_or_go();
        assert!(!t.is_running() && t.before >= Duration::from_millis(58_500));
        t.before = Duration::from_secs(90);
        assert_eq!(t.shown(), 0);
    }

    /// All of it, in every state, at odd sizes; OVC_SHOT=<dir> also saves a picture.
    #[test]
    fn draws_in_every_state() {
        let ago = |s: f32| Instant::now().checked_sub(Duration::from_secs_f32(s)).unwrap_or_else(Instant::now);
        for (w, h) in [(1280u32, 720u32), (640, 480), (1279, 719), (100, 70), (16, 16)] {
            for (k, since) in [0.0f32, 0.3, 0.9, 1.3, 3.0].into_iter().enumerate() {
                let mut img = vec![120u8; (w * h * 4) as usize];
                let mut t = Tools { dice_count: 2, goal: if k % 2 == 0 { 5 } else { 10 }, ..Default::default() };
                t.timer = Some(Timer { total: if k == 0 { 0 } else { 60 }, before: Duration::from_secs(k as u64 * 16), running: None });
                t.roll();
                t.dice.as_mut().unwrap().rolled = ago(since);
                t.stars = 2 + k;
                t.give_star();
                t.starred = Some(ago(since));
                t.draw(&mut img, w, h);
                if w >= 100 {
                    assert!(img.iter().any(|v| *v != 120));
                }
                if let (1280, Some(dir)) = (w, std::env::var_os("OVC_SHOT")) {
                    let img = image::RgbaImage::from_raw(w, h, img).unwrap();
                    image::DynamicImage::ImageRgba8(img).to_rgb8().save(std::path::Path::new(&dir).join(format!("tools{k}.png"))).unwrap();
                }
            }
        }
    }
}
