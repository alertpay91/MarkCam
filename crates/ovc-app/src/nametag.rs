//! Effects and backgrounds with the user's own name on them ("With your name"). The picture
//! comes without a name; `<picture>.name.json` beside it says where to write it, and the
//! name is drawn when the picture is loaded. Made by `tools/effects-art/named.py`.

use std::path::Path;
use std::sync::RwLock;

use ovc_mcam::Frame;
use tiny_skia::{Pixmap, Transform};

use crate::banner::{draw_text, fonts, glow, rgba, solid, text_path};

/// One place for text, in the picture's own pixels.
#[derive(serde::Deserialize)]
struct Tag {
    /// `{name}` is the name.
    text: String,
    /// x, y, width, height: longer text is made smaller to fit the width.
    #[serde(rename = "box")]
    area: [f32; 4],
    size: f32,
    /// "#rrggbb"
    color: String,
    /// "left", else centered.
    #[serde(default)]
    align: String,
    /// "semi", else the round display font.
    #[serde(default)]
    font: String,
    /// A drop shadow this far below, in pixels.
    #[serde(default)]
    shadow: f32,
    /// Neon light in this color.
    #[serde(default)]
    glow: Option<String>,
}

static NAME: RwLock<String> = RwLock::new(String::new());

/// Shown until there is a name.
pub const NO_NAME: &str = "Your name";

pub fn set(name: &str) {
    *NAME.write().unwrap() = name.trim().to_string();
}

pub fn get() -> String {
    let n = NAME.read().unwrap();
    if n.is_empty() { NO_NAME.into() } else { n.clone() }
}

/// Whether the name is written on this picture.
pub fn has(picture: &Path) -> bool {
    picture.with_extension("name.json").is_file()
}

fn color(s: &str) -> [u8; 3] {
    let v = u32::from_str_radix(s.trim_start_matches('#'), 16).unwrap_or(0xff_ff_ff);
    [(v >> 16) as u8, (v >> 8) as u8, v as u8]
}

/// Write the name on the frames of `picture` (nothing to do for most pictures).
pub fn write(picture: &Path, frames: &mut [Frame]) {
    let Ok(b) = std::fs::read(picture.with_extension("name.json")) else { return };
    let tags: Vec<Tag> = serde_json::from_slice(&b).unwrap_or_default();
    let name = get();
    for t in &tags {
        let Some((pm, x, y)) = draw(t, &t.text.replace("{name}", &name)) else { continue };
        for f in frames.iter_mut() {
            lay(&mut f.rgba, f.w, f.h, &pm, x, y);
        }
    }
}

/// The text on a transparent piece, and where its corner goes.
fn draw(t: &Tag, text: &str) -> Option<(Pixmap, i32, i32)> {
    let [bx, by, bw, bh] = t.area;
    let font = if t.font == "semi" { &fonts().semi } else { &fonts().round };
    let mut size = t.size;
    let mut path = text_path(font, text, size);
    if path.1 > bw {
        size *= bw / path.1;
        path = text_path(font, text, size);
    }
    let (path, width) = (path.0?, path.1);
    // Room around the box for the light and the shadow.
    let pad = if t.glow.is_some() { 80.0 } else { 16.0 };
    let mut pm = Pixmap::new((bw + 2.0 * pad).ceil() as u32, (bh + 2.0 * pad).ceil() as u32)?;
    let x = pad + if t.align == "left" { 0.0 } else { (bw - width) / 2.0 };
    // Capitals are about 0.7 of the size tall: their middle goes to the middle of the box.
    let at = (x, pad + bh / 2.0 + size * 0.35);
    if let Some(g) = &t.glow {
        let g = color(g);
        let tf = Transform::from_translate(at.0, at.1);
        glow(&mut pm, &path, rgba(g, 0.8), Some(10.0), 22.0, tf);
        glow(&mut pm, &path, rgba(g, 1.0), Some(4.0), 6.0, tf);
    }
    let drop = (t.shadow > 0.0).then_some((t.shadow, 0.3));
    draw_text(&mut pm, &path, at, &solid(rgba(color(&t.color), 1.0)), None, None, drop);
    Some((pm, (bx - pad).round() as i32, (by - pad).round() as i32))
}

/// Lay a (premultiplied) piece over a straight-alpha RGBA picture, transparent parts too.
fn lay(dst: &mut [u8], w: u32, h: u32, pm: &Pixmap, x0: i32, y0: i32) {
    let (pw, src) = (pm.width() as i32, pm.data());
    for py in 0..pm.height() as i32 {
        let y = y0 + py;
        if y < 0 || y >= h as i32 {
            continue;
        }
        for px in 0..pw {
            let x = x0 + px;
            if x < 0 || x >= w as i32 {
                continue;
            }
            let s = &src[((py * pw + px) * 4) as usize..][..4];
            if s[3] == 0 {
                continue;
            }
            let i = ((y as u32 * w + x as u32) * 4) as usize;
            let Some(d) = dst.get_mut(i..i + 4) else { continue };
            let keep = (255 - s[3] as u32) * d[3] as u32; // what stays of the picture, 0..=255²
            let a = s[3] as u32 * 255 + keep;
            for c in 0..3 {
                d[c] = ((s[c] as u32 * 255 * 255 + d[c] as u32 * keep + a / 2) / a).min(255) as u8;
            }
            d[3] = ((a + 127) / 255) as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(px: [u8; 4]) -> Frame {
        Frame { rgba: px.repeat(300 * 80), w: 300, h: 80, delay_ms: 0 }
    }

    /// Short and very long names stay inside their box, on solid and transparent pictures.
    #[test]
    fn name_fits_its_box() {
        let dir = std::env::temp_dir().join("markcam-nametag-test");
        std::fs::create_dir_all(&dir).unwrap();
        let pic = dir.join("a.png");
        std::fs::write(dir.join("a.name.json"), r##"[{"text":"{name}'s","box":[50,20,200,40],"size":36,"color":"#ffffff"}]"##).unwrap();
        assert!(has(&pic) && !has(&dir.join("b.png")));
        for name in ["Jo", "Teacher Bartholomew Montgomery-Featherstone", "Учитељ Марко", "马克老师"] {
            set(name);
            for bg in [[0, 0, 0, 255], [0, 0, 0, 0]] {
                let mut f = [picture(bg)];
                write(&pic, &mut f);
                let lit = |x: usize, y: usize| f[0].rgba[(y * 300 + x) * 4] > 128 && f[0].rgba[(y * 300 + x) * 4 + 3] > 128;
                assert!((50..250).any(|x| (20..60).any(|y| lit(x, y))), "{name}: nothing written");
                assert!(!(0..80).any(|y| (0..46).chain(254..300).any(|x| lit(x, y))), "{name}: past its box");
            }
        }
        set("");
        assert_eq!(get(), NO_NAME);
    }
}
