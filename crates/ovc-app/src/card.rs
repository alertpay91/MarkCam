//! The end-of-lesson card: what the student did well today, from their teacher.

use std::time::Instant;

use tiny_skia::{Color, FillRule, LineCap, LineJoin, PathBuilder, Pixmap, Stroke, Transform};

use crate::banner::{blend_scaled, circle, ease_out_back, fonts, rgba, rrect, shadow, solid, text_path, vgrad};

/// What can be ticked.
pub const PRAISE: [&str; 10] = [
    "Great listening",
    "Clear speaking",
    "New words learned",
    "Good reading",
    "Full sentences",
    "Super grammar",
    "Homework done",
    "Never gave up",
    "Kind and polite",
    "Lots of fun",
];
/// More lines than this don't fit.
pub const LINES: usize = 5;

/// What is on the card.
#[derive(Clone, PartialEq, Default)]
pub struct Text {
    pub student: String,
    pub lines: Vec<String>,
    /// Stars earned, of how many.
    pub stars: Option<(usize, usize)>,
    pub teacher: String,
}

#[derive(Default)]
pub struct Card {
    /// When it was put on the picture.
    pub shown: Option<Instant>,
    /// The panel: never saved, a student's name stays in this session.
    pub student: String,
    pub ticked: Vec<&'static str>,
    pub note: String,
    pub with_stars: bool,
    pub teacher: String,
    pub art: Option<(u32, Text, Pixmap)>,
}

impl Card {
    pub fn text(&self, stars: usize, goal: usize) -> Text {
        let mut lines: Vec<String> = PRAISE.iter().filter(|p| self.ticked.contains(p)).map(|p| p.to_string()).collect();
        lines.extend(Some(self.note.trim().to_string()).filter(|n| !n.is_empty()));
        lines.truncate(LINES);
        Text { student: self.student.trim().into(), lines, stars: (self.with_stars && stars > 0).then_some((stars, goal)), teacher: self.teacher.trim().into() }
    }

    pub fn draw(&mut self, frame: &mut [u8], w: u32, h: u32, stars: usize, goal: usize) {
        let Some(shown) = self.shown else { return };
        let text = self.text(stars, goal);
        if self.art.as_ref().is_none_or(|a| a.0 != h || a.1 != text) {
            self.art = paint(h as f32, &text).map(|p| (h, text, p));
        }
        let t = shown.elapsed().as_secs_f32();
        if let Some((_, _, pm)) = &self.art {
            let s = if t < 0.5 { 0.6 + 0.4 * ease_out_back(t / 0.5) } else { 1.0 };
            blend_scaled(frame, w, h, pm, w as f32 * 0.5, h as f32 * 0.5, s, (t / 0.2).min(1.0));
        }
    }
}

/// `text` in the middle of `x0..x1`, or from `x0`, made smaller until it fits.
fn write(pm: &mut Pixmap, text: &str, px: f32, (x0, x1): (f32, f32), y: f32, color: Color, middle: bool) {
    let f = &fonts().round;
    let px = px * ((x1 - x0) / text_path(f, text, px).1.max(1.0)).min(1.0);
    let (path, tw) = text_path(f, text, px);
    if let Some(p) = path {
        let x = if middle { (x0 + x1 - tw) * 0.5 } else { x0 };
        pm.fill_path(&p, &solid(color), FillRule::Winding, Transform::from_translate(x, y + px * 0.35), None);
    }
}

fn paint(hf: f32, t: &Text) -> Option<Pixmap> {
    let (w, h, id) = (hf * 1.06, hf * 0.84, Transform::identity());
    let mut pm = Pixmap::new(w.ceil() as u32, h.ceil() as u32)?;
    let m = hf * 0.02;
    let r = hf * 0.05;
    let body = rrect(m, m, w - 2.0 * m, h - 2.0 * m, r);
    shadow(&mut pm, &body, 0.0, hf * 0.006, hf * 0.012, 0.45);
    pm.fill_path(&body, &vgrad(0.0, h, &[(0.0, Color::WHITE), (1.0, rgba([232, 241, 255], 1.0))]), FillRule::Winding, id, None);
    // The heading, on a blue band with the card's round corners.
    let band = hf * 0.17;
    let mut pb = PathBuilder::new();
    pb.move_to(m, m + band);
    pb.line_to(m, m + r);
    pb.quad_to(m, m, m + r, m);
    pb.line_to(w - m - r, m);
    pb.quad_to(w - m, m, w - m, m + r);
    pb.line_to(w - m, m + band);
    pb.close();
    if let Some(p) = pb.finish() {
        pm.fill_path(&p, &vgrad(m, m + band, &[(0.0, rgba([60, 150, 255], 1.0)), (1.0, rgba([30, 98, 226], 1.0))]), FillRule::Winding, id, None);
    }
    let title = if t.student.is_empty() { "Great job today!".into() } else { format!("Great job, {}!", t.student) };
    write(&mut pm, &title, hf * 0.095, (w * 0.07, w * 0.93), m + band * 0.5, Color::WHITE, true);
    pm.stroke_path(&body, &solid(rgba([30, 98, 226], 1.0)), &Stroke { width: hf * 0.008, ..Default::default() }, id, None);

    // What went well: the lines share the room between the heading and the stars.
    let foot = h - m - hf * 0.06;
    let bottom = foot - if t.stars.is_some() { hf * 0.17 } else { hf * 0.06 };
    let top = m + band + hf * 0.02;
    let step = ((bottom - top) / t.lines.len().max(1) as f32).min(hf * 0.105);
    let start = top + ((bottom - top) - step * t.lines.len() as f32) * 0.5;
    for (i, l) in t.lines.iter().enumerate() {
        let (cy, cr, cx) = (start + step * (i as f32 + 0.5), step * 0.34, w * 0.17);
        pm.fill_path(&circle(cx, cy, cr), &solid(rgba([46, 178, 92], 1.0)), FillRule::Winding, id, None);
        let mut pb = PathBuilder::new();
        pb.move_to(cx - cr * 0.45, cy + cr * 0.02);
        pb.line_to(cx - cr * 0.1, cy + cr * 0.38);
        pb.line_to(cx + cr * 0.48, cy - cr * 0.34);
        if let Some(p) = pb.finish() {
            pm.stroke_path(&p, &solid(Color::WHITE), &Stroke { width: cr * 0.24, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Default::default() }, id, None);
        }
        write(&mut pm, l, step * 0.62, (cx + cr + hf * 0.03, w * 0.92), cy, rgba([32, 48, 84], 1.0), false);
    }
    if t.lines.is_empty() {
        // Nothing ticked: one big star instead of an empty card.
        let side = ((bottom - top) * 0.95).floor();
        let s = crate::classtools::star(side, true)?;
        pm.draw_pixmap(((w - side) * 0.5) as i32, ((top + bottom - side) * 0.5) as i32, s.as_ref(), &Default::default(), id, None);
    }
    if let Some((n, goal)) = t.stars {
        let side = (hf * 0.1).min(w * 0.8 / goal.max(1) as f32).floor();
        let (gold, empty) = (crate::classtools::star(side, true)?, crate::classtools::star(side, false)?);
        let x0 = (w - side * goal as f32) * 0.5;
        for i in 0..goal {
            let s = if i < n { &gold } else { &empty };
            pm.draw_pixmap((x0 + side * i as f32) as i32, (foot - hf * 0.145) as i32, s.as_ref(), &Default::default(), id, None);
        }
    }
    let bye = if t.teacher.is_empty() { "See you next time!".into() } else { format!("{}: see you next time!", t.teacher) };
    write(&mut pm, &bye, hf * 0.046, (w * 0.07, w * 0.93), foot, rgba([30, 98, 226], 1.0), true);
    Some(pm)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// OVC_SHOT=<dir> also saves pictures.
    #[test]
    fn draws() {
        for (k, (student, n, note, stars)) in [("Emma", 3, "", 4), ("", 0, "", 0), ("Александра-Аделина 小明", 10, "ran out of room", 10), ("Leo", 1, "Told a whole story about his dog and the neighbour's cat", 0)].into_iter().enumerate() {
            let mut c = Card { shown: Instant::now().checked_sub(std::time::Duration::from_secs(3)), student: student.into(), note: note.into(), with_stars: true, teacher: "Teacher Mark".into(), ..Default::default() };
            c.ticked = PRAISE[..n].to_vec();
            assert!(c.text(stars, 10).lines.len() <= LINES);
            for (w, h) in [(1280u32, 720u32), (640, 480), (100, 70)] {
                let mut img = vec![120u8; (w * h * 4) as usize];
                c.draw(&mut img, w, h, stars, if k == 0 { 5 } else { 10 });
                assert!(img.iter().any(|v| *v != 120));
                if let (1280, Some(dir)) = (w, std::env::var_os("OVC_SHOT")) {
                    image::DynamicImage::ImageRgba8(image::RgbaImage::from_raw(w, h, img).unwrap()).to_rgb8().save(std::path::Path::new(&dir).join(format!("card-{k}.png"))).unwrap();
                }
            }
        }
    }
}
