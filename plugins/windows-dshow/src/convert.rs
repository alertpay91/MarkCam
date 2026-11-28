//! RGBA → output pixel formats, plus aspect-preserving scaling. Everything checks buffer
//! sizes up front and does nothing on a mismatch: this code runs inside other people's
//! processes (ClassIn, Zoom…) and the release profile aborts on panic, so it must never
//! index out of bounds.

use crate::formats::Sub;

/// BT.601 limited-range RGB → Y'CbCr (the convention webcams and video apps assume).
#[inline]
fn yuv(r: i32, g: i32, b: i32) -> (u8, u8, u8) {
    let y = ((66 * r + 129 * g + 25 * b + 128) >> 8) + 16;
    let u = ((-38 * r - 74 * g + 112 * b + 128) >> 8) + 128;
    let v = ((112 * r - 94 * g - 18 * b + 128) >> 8) + 128;
    (y.clamp(0, 255) as u8, u.clamp(0, 255) as u8, v.clamp(0, 255) as u8)
}

/// Convert a `w`x`h` RGBA frame into `dst` in format `sub`. `dst` must be exactly the
/// format's image size.
pub fn convert(src: &[u8], w: u32, h: u32, sub: Sub, dst: &mut [u8]) {
    let (w, h) = (w as usize, h as usize);
    if w == 0 || h == 0 || w % 2 != 0 || h % 2 != 0 || src.len() < w * h * 4 {
        return;
    }
    match sub {
        Sub::Nv12 => to_nv12(src, w, h, dst),
        Sub::Yuy2 => to_yuy2(src, w, h, dst),
        Sub::Rgb32 => to_bgra_bottom_up(src, w, h, dst),
    }
}

fn to_nv12(src: &[u8], w: usize, h: usize, dst: &mut [u8]) {
    if dst.len() < w * h * 3 / 2 {
        return;
    }
    let (y_plane, uv_plane) = dst.split_at_mut(w * h);
    for (y, (row_a, row_b)) in src
        .chunks_exact(w * 4)
        .step_by(2)
        .zip(src.chunks_exact(w * 4).skip(1).step_by(2))
        .enumerate()
    {
        let ya = &mut y_plane[2 * y * w..(2 * y + 1) * w];
        for (px, o) in row_a.chunks_exact(4).zip(ya.iter_mut()) {
            *o = yuv(px[0] as i32, px[1] as i32, px[2] as i32).0;
        }
        let yb = &mut y_plane[(2 * y + 1) * w..(2 * y + 2) * w];
        for (px, o) in row_b.chunks_exact(4).zip(yb.iter_mut()) {
            *o = yuv(px[0] as i32, px[1] as i32, px[2] as i32).0;
        }
        // Chroma: average each 2x2 block.
        let uv = &mut uv_plane[y * w..(y + 1) * w];
        for ((a, b), o) in row_a.chunks_exact(8).zip(row_b.chunks_exact(8)).zip(uv.chunks_exact_mut(2)) {
            let r = (a[0] as i32 + a[4] as i32 + b[0] as i32 + b[4] as i32) / 4;
            let g = (a[1] as i32 + a[5] as i32 + b[1] as i32 + b[5] as i32) / 4;
            let bl = (a[2] as i32 + a[6] as i32 + b[2] as i32 + b[6] as i32) / 4;
            let (_, u, v) = yuv(r, g, bl);
            o[0] = u;
            o[1] = v;
        }
    }
}

fn to_yuy2(src: &[u8], w: usize, h: usize, dst: &mut [u8]) {
    if dst.len() < w * h * 2 {
        return;
    }
    for (s, d) in src.chunks_exact(8).zip(dst.chunks_exact_mut(4)) {
        let (y0, u0, v0) = yuv(s[0] as i32, s[1] as i32, s[2] as i32);
        let (y1, u1, v1) = yuv(s[4] as i32, s[5] as i32, s[6] as i32);
        d[0] = y0;
        d[1] = ((u0 as u16 + u1 as u16) / 2) as u8;
        d[2] = y1;
        d[3] = ((v0 as u16 + v1 as u16) / 2) as u8;
    }
}

fn to_bgra_bottom_up(src: &[u8], w: usize, h: usize, dst: &mut [u8]) {
    if dst.len() < w * h * 4 {
        return;
    }
    let stride = w * 4;
    for (y, srow) in src.chunks_exact(stride).take(h).enumerate() {
        let drow = &mut dst[(h - 1 - y) * stride..(h - y) * stride];
        for (s, d) in srow.chunks_exact(4).zip(drow.chunks_exact_mut(4)) {
            d[0] = s[2];
            d[1] = s[1];
            d[2] = s[0];
            d[3] = 255;
        }
    }
}

/// Resampling weights along one axis: for each output pixel the first source index and
/// Q14 weights (summing to 16384) of the source pixels it is made of.
#[derive(Default, Clone, PartialEq)]
struct Taps {
    key: (usize, usize, usize),
    first: Vec<usize>,
    /// `len` weights per output pixel (padded with zeros).
    w: Vec<u16>,
    len: usize,
}

impl Taps {
    /// `n_src` source pixels starting at `off` → `n_dst` output pixels. Shrinking averages
    /// the area each output pixel covers (no aliasing / shimmer); enlarging is bilinear.
    fn build(&mut self, off: usize, n_src: usize, n_dst: usize) {
        let key = (off, n_src, n_dst);
        if self.key == key && !self.first.is_empty() {
            return;
        }
        self.key = key;
        let scale = n_src as f64 / n_dst as f64;
        let mut rows: Vec<(usize, Vec<f64>)> = Vec::with_capacity(n_dst);
        for o in 0..n_dst {
            if scale > 1.0 {
                // Area: the source span [a, b) of this output pixel, partial pixels weighted.
                let (a, b) = (o as f64 * scale, (o + 1) as f64 * scale);
                let (i0, i1) = (a.floor() as usize, (b.ceil() as usize).min(n_src));
                let ws = (i0..i1).map(|i| (b.min(i as f64 + 1.0) - a.max(i as f64)).max(0.0)).collect();
                rows.push((i0, ws));
            } else {
                // Bilinear between the two nearest source pixels.
                let c = ((o as f64 + 0.5) * scale - 0.5).clamp(0.0, (n_src - 1) as f64);
                let i0 = (c.floor() as usize).min(n_src.saturating_sub(2));
                let f = (c - i0 as f64).clamp(0.0, 1.0);
                rows.push((i0, if n_src > 1 { vec![1.0 - f, f] } else { vec![1.0] }));
            }
        }
        self.len = rows.iter().map(|r| r.1.len()).max().unwrap_or(1).max(1);
        self.first.clear();
        self.w.clear();
        for (i0, ws) in rows {
            let sum: f64 = ws.iter().sum::<f64>().max(1e-9);
            let mut q: Vec<u16> = ws.iter().map(|w| (w / sum * 16384.0).round() as u16).collect();
            // Each row sums to exactly 16384, so flat areas stay exactly flat.
            let total: i32 = q.iter().map(|&v| v as i32).sum();
            if let Some(m) = q.iter_mut().max() {
                *m = (*m as i32 + 16384 - total).clamp(0, 16384) as u16;
            }
            q.resize(self.len, 0);
            // Keep every row's window inside the source (no bounds clamping per pixel):
            // near the end, slide the window left and pad the weights in front.
            let mut i0 = i0.min(n_src - 1);
            let over = (i0 + self.len).saturating_sub(n_src).min(i0);
            if over > 0 {
                q.rotate_right(over);
                i0 -= over;
            }
            self.first.push(off + i0);
            self.w.extend_from_slice(&q);
        }
    }
}

/// Scaler state kept between frames (weights, the horizontally scaled rows).
#[derive(Default)]
pub struct Scaler {
    tx: Taps,
    ty: Taps,
    /// Horizontally scaled rows: RGB, 8 bits + 6 extra bits of precision.
    mid: Vec<u16>,
    acc: Vec<u32>,
}

/// How the picture is fitted into an output of another shape.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Fit {
    /// Source rectangle used.
    sx: usize,
    sy: usize,
    sw: usize,
    sh: usize,
    /// Where it lands in the output.
    ox: usize,
    oy: usize,
    fw: usize,
    fh: usize,
}

/// A 16:9 picture into a 4:3 output fills it, trimming the sides a little like a real
/// webcam does (no black bars, a bigger and sharper face); shapes further apart (a phone
/// held upright) are shown whole, with bars.
fn fit(sw: usize, sh: usize, dw: usize, dh: usize) -> Fit {
    let (sa, da) = (sw as f64 / sh as f64, dw as f64 / dh as f64);
    let ratio = if sa > da { sa / da } else { da / sa };
    if ratio < 1.005 {
        return Fit { sx: 0, sy: 0, sw, sh, ox: 0, oy: 0, fw: dw, fh: dh };
    }
    if sa > da && ratio <= 1.34 {
        // Crop the sides of a wider picture.
        let cw = ((sh as f64 * da).round() as usize).clamp(1, sw);
        return Fit { sx: (sw - cw) / 2, sy: 0, sw: cw, sh, ox: 0, oy: 0, fw: dw, fh: dh };
    }
    let (fw, fh) = if sa > da {
        (dw, ((dw as f64 / sa).round() as usize).clamp(1, dh))
    } else {
        (((dh as f64 * sa).round() as usize).clamp(1, dw), dh)
    };
    Fit { sx: 0, sy: 0, sw, sh, ox: (dw - fw) / 2, oy: (dh - fh) / 2, fw, fh }
}

impl Scaler {
    /// Scale `src` (`sw`x`sh` RGBA) into a `dw`x`dh` RGBA frame `out` (resized as needed),
    /// smoothly (see [`Taps`]) and fitted by [`fit`].
    pub fn fit_scale(&mut self, src: &[u8], sw: u32, sh: u32, dw: u32, dh: u32, out: &mut Vec<u8>) {
        let (sw, sh, dw, dh) = (sw as usize, sh as usize, dw as usize, dh as usize);
        out.clear();
        out.resize(dw * dh * 4, 0);
        if sw == 0 || sh == 0 || dw == 0 || dh == 0 || src.len() < sw * sh * 4 {
            return;
        }
        let f = fit(sw, sh, dw, dh);
        if f.fw < dw || f.fh < dh {
            // Opaque black bars.
            for px in out.chunks_exact_mut(4) {
                px[3] = 255;
            }
        }
        self.tx.build(f.sx, f.sw, f.fw);
        self.ty.build(f.sy, f.sh, f.fh);
        let (tx, ty) = (&self.tx, &self.ty);
        let (r0, r1) = (f.sy, f.sy + f.sh);
        let row3 = f.fw * 3;
        self.mid.resize((r1 - r0) * row3, 0);
        // Horizontal pass: each used source row → `fw` RGB values.
        for (k, y) in (r0..r1).enumerate() {
            let srow = &src[y * sw * 4..(y + 1) * sw * 4];
            let mrow = &mut self.mid[k * row3..(k + 1) * row3];
            for (x, m) in mrow.chunks_exact_mut(3).enumerate() {
                let first = tx.first[x];
                let ws = &tx.w[x * tx.len..(x + 1) * tx.len];
                let end = ((first + tx.len) * 4).min(srow.len());
                let (mut r, mut g, mut b) = (0u32, 0u32, 0u32);
                for (p, &wt) in srow[first * 4..end].chunks_exact(4).zip(ws) {
                    let wt = wt as u32;
                    r += p[0] as u32 * wt;
                    g += p[1] as u32 * wt;
                    b += p[2] as u32 * wt;
                }
                // Q14 → keep 6 fractional bits.
                m[0] = ((r + 128) >> 8) as u16;
                m[1] = ((g + 128) >> 8) as u16;
                m[2] = ((b + 128) >> 8) as u16;
            }
        }
        // Vertical pass.
        self.acc.resize(row3, 0);
        for y in 0..f.fh {
            self.acc.iter_mut().for_each(|a| *a = 0);
            let first = ty.first[y] - r0;
            let ws = &ty.w[y * ty.len..(y + 1) * ty.len];
            for (j, &wt) in ws.iter().enumerate() {
                if wt == 0 {
                    continue;
                }
                let k = first + j;
                let mrow = &self.mid[k * row3..(k + 1) * row3];
                let wt = wt as u32;
                for (a, &m) in self.acc.iter_mut().zip(mrow) {
                    *a += m as u32 * wt;
                }
            }
            let o = ((f.oy + y) * dw + f.ox) * 4;
            let drow = &mut out[o..o + f.fw * 4];
            for (d, a) in drow.chunks_exact_mut(4).zip(self.acc.chunks_exact(3)) {
                // 6 fractional bits (first pass) + Q14 (second) → shift by 20.
                d[0] = ((a[0] + (1 << 19)) >> 20).min(255) as u8;
                d[1] = ((a[1] + (1 << 19)) >> 20).min(255) as u8;
                d[2] = ((a[2] + (1 << 19)) >> 20).min(255) as u8;
                d[3] = 255;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn red_to_nv12() {
        let src: Vec<u8> = [255u8, 0, 0, 255].repeat(4 * 2);
        let mut dst = vec![0u8; 4 * 2 * 3 / 2];
        convert(&src, 4, 2, Sub::Nv12, &mut dst);
        assert_eq!(dst[0], 82); // Y of pure red, BT.601 limited
        assert_eq!(&dst[8..10], &[90, 240]); // U, V
    }

    #[test]
    fn letterbox_keeps_aspect() {
        let src = vec![200u8; 4 * 4 * 4]; // 4x4 square
        let mut out = Vec::new();
        Scaler::default().fit_scale(&src, 4, 4, 8, 4, &mut out); // into 8x4 → 4x4 centred, bars left/right
        assert_eq!(out[0], 0); // bar
        assert_eq!(out[(2 * 4) * 1], 200); // x=2 inside
    }

    #[test]
    fn wide_into_4_3_fills_and_flat_stays_flat() {
        let (sw, sh) = (1920u32, 1080u32);
        let src = [90u8, 160, 33, 255].repeat((sw * sh) as usize);
        let mut out = Vec::new();
        let mut s = Scaler::default();
        for (dw, dh) in [(640u32, 480u32), (640, 360), (1280, 720), (1920, 1080), (320, 240), (1918, 1078), (848, 480)] {
            s.fit_scale(&src, sw, sh, dw, dh, &mut out);
            assert_eq!(out.len(), (dw * dh * 4) as usize);
            // No bars, every pixel exactly the source color.
            assert!(out.chunks_exact(4).all(|p| p == [90, 160, 33, 255]), "{dw}x{dh}");
        }
        // Upscaling 640x360 → 1920x1080 is smooth (a step becomes a ramp).
        let (w, h) = (640usize, 360usize);
        let step: Vec<u8> = (0..w * h).flat_map(|i| if i % w < w / 2 { [0u8, 0, 0, 255] } else { [255, 255, 255, 255] }).collect();
        s.fit_scale(&step, w as u32, h as u32, 1920, 1080, &mut out);
        let mid = 1080 / 2 * 1920 * 4;
        let row: Vec<u8> = (955..965).map(|x| out[mid + x * 4]).collect();
        assert!(row.windows(2).all(|p| p[0] <= p[1]) && row.iter().any(|&v| v > 0 && v < 255), "{row:?}");
        // Portrait (phone) stays whole, with bars.
        let tall = [50u8, 50, 50, 255].repeat(720 * 1280);
        s.fit_scale(&tall, 720, 1280, 1280, 720, &mut out);
        assert_eq!(&out[..4], &[0, 0, 0, 255]);
        assert_eq!(&out[(360 * 1280 + 640) * 4..][..4], &[50, 50, 50, 255]);
    }

    #[test]
    #[ignore]
    fn bench_scale() {
        let src: Vec<u8> = (0..1920 * 1080 * 4).map(|i| (i * 7 % 251) as u8).collect();
        let mut out = Vec::new();
        let mut s = Scaler::default();
        for (dw, dh) in [(640u32, 480u32), (1280, 720), (640, 360)] {
            s.fit_scale(&src, 1920, 1080, dw, dh, &mut out);
            let t = std::time::Instant::now();
            for _ in 0..20 {
                s.fit_scale(&src, 1920, 1080, dw, dh, &mut out);
            }
            println!("1080p -> {dw}x{dh}: {:.2} ms", t.elapsed().as_secs_f64() * 1000.0 / 20.0);
        }
    }
}
