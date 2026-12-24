//! CPU effects for the live path: one affine color matrix (color grade and color filters
//! fused into a single pass), a vignette, and geometric distortions (bulge, pinch, swirl,
//! mirrors, wave, pixelate).
//!
//! Why CPU: these touch each pixel once with a handful of operations, which is cheaper
//! than a GPU round trip (upload + readback + CPU/GPU sync) for a 720p/1080p frame.
//! Local distortions only process the pixels inside their circle.
//!
//! Every routine checks buffer sizes up front and never indexes out of bounds.

use std::f32::consts::PI;

// ─────────────────────────────────────────────────────────────────────────────────────
// Color matrix
// ─────────────────────────────────────────────────────────────────────────────────────

/// `out = m · rgb + off`, in 0..255 units, then clamped. Alpha is copied.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ColorMatrix {
    pub m: [[f32; 3]; 3],
    pub off: [f32; 3],
}

impl ColorMatrix {
    pub const IDENTITY: ColorMatrix = ColorMatrix { m: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], off: [0.0; 3] };

    pub fn is_identity(&self) -> bool {
        let id = Self::IDENTITY;
        self.m.iter().flatten().zip(id.m.iter().flatten()).all(|(a, b)| (a - b).abs() < 1e-4)
            && self.off.iter().all(|o| o.abs() < 0.01)
    }

    /// `self` applied first, then `next`.
    pub fn then(&self, next: &ColorMatrix) -> ColorMatrix {
        let mut m = [[0f32; 3]; 3];
        let mut off = next.off;
        for i in 0..3 {
            for j in 0..3 {
                m[i][j] = (0..3).map(|k| next.m[i][k] * self.m[k][j]).sum();
            }
            off[i] += (0..3).map(|k| next.m[i][k] * self.off[k]).sum::<f32>();
        }
        ColorMatrix { m, off }
    }

    /// Blend between identity (`t = 0`) and `self` (`t = 1`): the filter "intensity".
    pub fn mix(&self, t: f32) -> ColorMatrix {
        let id = Self::IDENTITY;
        let mut r = *self;
        for i in 0..3 {
            for j in 0..3 {
                r.m[i][j] = id.m[i][j] + (self.m[i][j] - id.m[i][j]) * t;
            }
            r.off[i] = self.off[i] * t;
        }
        r
    }

    /// Saturation around Rec.709 luma (1 = unchanged, 0 = gray).
    pub fn saturation(s: f32) -> ColorMatrix {
        let w = [0.2126f32, 0.7152, 0.0722];
        let mut m = [[0f32; 3]; 3];
        for (i, row) in m.iter_mut().enumerate() {
            for (j, e) in row.iter_mut().enumerate() {
                *e = (if i == j { s } else { 0.0 }) + (1.0 - s) * w[j];
            }
        }
        ColorMatrix { m, off: [0.0; 3] }
    }

    /// Contrast around mid-gray plus a brightness lift (in 0..255 units).
    pub fn contrast(c: f32, lift: f32) -> ColorMatrix {
        let k = 127.5 * (1.0 - c) + lift;
        ColorMatrix { m: [[c, 0.0, 0.0], [0.0, c, 0.0], [0.0, 0.0, c]], off: [k; 3] }
    }

    /// Per-channel gain and offset.
    pub fn channels(gain: [f32; 3], off: [f32; 3]) -> ColorMatrix {
        ColorMatrix { m: [[gain[0], 0.0, 0.0], [0.0, gain[1], 0.0], [0.0, 0.0, gain[2]]], off }
    }

    /// Apply in place, in 16 KB pieces via a small stack copy (no frame-sized allocation).
    pub fn apply_in_place(&self, buf: &mut [u8]) {
        let mut tmp = [0u8; 16 * 1024];
        for chunk in buf.chunks_mut(16 * 1024) {
            let n = chunk.len();
            tmp[..n].copy_from_slice(chunk);
            self.apply(&tmp[..n], chunk);
        }
    }

    /// Apply to RGBA8 `src` → `dst` (same length).
    pub fn apply(&self, src: &[u8], dst: &mut [u8]) {
        if src.len() != dst.len() {
            return;
        }
        let q = |v: f32| (v * 4096.0).round() as i32;
        let m = self.m.map(|r| r.map(q));
        let off = self.off.map(|o| q(o) + 2048); // + 0.5 for rounding
        #[cfg(target_arch = "x86_64")]
        if std::is_x86_feature_detected!("avx2") {
            // SAFETY: AVX2 support was just checked at runtime.
            unsafe { matrix_avx2(src, dst, &m, &off) };
            return;
        }
        matrix_generic(src, dst, &m, &off);
    }
}

/// The matrix loop compiled with AVX2 (8-wide 32-bit integer multiply). Baseline x86-64
/// only has SSE2, which lacks a packed 32-bit multiply, so without this the loop stays
/// scalar (~3x slower). Every Intel/AMD CPU since ~2013-2015 has AVX2.
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
unsafe fn matrix_avx2(src: &[u8], dst: &mut [u8], m: &[[i32; 3]; 3], off: &[i32; 3]) {
    matrix_generic(src, dst, m, off)
}

/// `out = (m·rgb + off) >> 12` in Q12, alpha copied. Batches are deinterleaved into
/// planar lanes so the math vectorizes.
#[inline(always)]
fn matrix_generic(src: &[u8], dst: &mut [u8], m: &[[i32; 3]; 3], off: &[i32; 3]) {
    const N: usize = 16;
    let out = |v: i32| (v >> 12).clamp(0, 255) as u8;
    let mut s_chunks = src.chunks_exact(N * 4);
    let mut d_chunks = dst.chunks_exact_mut(N * 4);
    for (sb, db) in (&mut s_chunks).zip(&mut d_chunks) {
        let (mut r, mut g, mut b) = ([0i32; N], [0i32; N], [0i32; N]);
        for i in 0..N {
            r[i] = sb[4 * i] as i32;
            g[i] = sb[4 * i + 1] as i32;
            b[i] = sb[4 * i + 2] as i32;
        }
        let mut o = [[0u8; N]; 3];
        for (c, oc) in o.iter_mut().enumerate() {
            for i in 0..N {
                oc[i] = out(m[c][0] * r[i] + m[c][1] * g[i] + m[c][2] * b[i] + off[c]);
            }
        }
        for i in 0..N {
            db[4 * i] = o[0][i];
            db[4 * i + 1] = o[1][i];
            db[4 * i + 2] = o[2][i];
            db[4 * i + 3] = sb[4 * i + 3];
        }
    }
    for (si, di) in s_chunks.remainder().chunks_exact(4).zip(d_chunks.into_remainder().chunks_exact_mut(4)) {
        let (r, g, b) = (si[0] as i32, si[1] as i32, si[2] as i32);
        di[0] = out(m[0][0] * r + m[0][1] * g + m[0][2] * b + off[0]);
        di[1] = out(m[1][0] * r + m[1][1] * g + m[1][2] * b + off[1]);
        di[2] = out(m[2][0] * r + m[2][1] * g + m[2][2] * b + off[2]);
        di[3] = si[3];
    }
}

// ─────────────────────────────────────────────────────────────────────────────────────
// Color filters
// ─────────────────────────────────────────────────────────────────────────────────────

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Filter {
    None,
    BlackWhite,
    Noir,
    Sepia,
    Vintage,
    Warm,
    Cool,
    Vivid,
    Fade,
    Invert,
    Golden,
    Pastel,
    Rose,
    BlueTone,
    Mint,
}

impl Filter {
    pub const ALL: [Filter; 15] = [
        Filter::None,
        Filter::BlackWhite,
        Filter::Noir,
        Filter::Sepia,
        Filter::Vintage,
        Filter::Warm,
        Filter::Cool,
        Filter::Vivid,
        Filter::Fade,
        Filter::Golden,
        Filter::Pastel,
        Filter::Rose,
        Filter::BlueTone,
        Filter::Mint,
        Filter::Invert,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Filter::None => "None",
            Filter::BlackWhite => "Black & white",
            Filter::Noir => "Noir",
            Filter::Sepia => "Sepia",
            Filter::Vintage => "Vintage",
            Filter::Warm => "Warm",
            Filter::Cool => "Cool",
            Filter::Vivid => "Vivid",
            Filter::Fade => "Fade",
            Filter::Invert => "Invert",
            Filter::Golden => "Golden hour",
            Filter::Pastel => "Pastel",
            Filter::Rose => "Rose",
            Filter::BlueTone => "Blue tone",
            Filter::Mint => "Mint",
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Filter::None => "none",
            Filter::BlackWhite => "bw",
            Filter::Noir => "noir",
            Filter::Sepia => "sepia",
            Filter::Vintage => "vintage",
            Filter::Warm => "warm",
            Filter::Cool => "cool",
            Filter::Vivid => "vivid",
            Filter::Fade => "fade",
            Filter::Invert => "invert",
            Filter::Golden => "golden",
            Filter::Pastel => "pastel",
            Filter::Rose => "rose",
            Filter::BlueTone => "bluetone",
            Filter::Mint => "mint",
        }
    }

    pub fn from_id(s: &str) -> Filter {
        Filter::ALL.into_iter().find(|f| f.id() == s).unwrap_or(Filter::None)
    }

    /// The filter as a color matrix at full intensity.
    pub fn matrix(self) -> ColorMatrix {
        let sepia = ColorMatrix {
            m: [[0.393, 0.769, 0.189], [0.349, 0.686, 0.168], [0.272, 0.534, 0.131]],
            off: [0.0; 3],
        };
        match self {
            Filter::None => ColorMatrix::IDENTITY,
            Filter::BlackWhite => ColorMatrix::saturation(0.0),
            Filter::Noir => ColorMatrix::saturation(0.0).then(&ColorMatrix::contrast(1.45, -6.0)),
            Filter::Sepia => sepia,
            Filter::Vintage => sepia
                .mix(0.55)
                .then(&ColorMatrix::contrast(0.86, 10.0))
                .then(&ColorMatrix::channels([1.04, 1.0, 0.9], [6.0, 2.0, 0.0])),
            Filter::Warm => ColorMatrix::channels([1.08, 1.02, 0.86], [8.0, 2.0, 0.0]),
            Filter::Cool => ColorMatrix::channels([0.88, 1.0, 1.1], [0.0, 2.0, 10.0]),
            Filter::Vivid => ColorMatrix::saturation(1.5).then(&ColorMatrix::contrast(1.08, 0.0)),
            Filter::Fade => ColorMatrix::saturation(0.75).then(&ColorMatrix::contrast(0.78, 18.0)),
            Filter::Invert => ColorMatrix::channels([-1.0; 3], [255.0; 3]),
            // Late-afternoon sun: warm, a little richer, soft highlights.
            Filter::Golden => ColorMatrix::saturation(1.15)
                .then(&ColorMatrix::channels([1.1, 1.0, 0.78], [14.0, 6.0, 0.0]))
                .then(&ColorMatrix::contrast(0.95, 4.0)),
            // Soft and light, washed colors.
            Filter::Pastel => ColorMatrix::saturation(0.7).then(&ColorMatrix::contrast(0.72, 52.0)).then(&ColorMatrix::channels([1.0, 0.98, 1.03], [4.0, 0.0, 6.0])),
            Filter::Rose => ColorMatrix::saturation(0.85).then(&ColorMatrix::channels([1.08, 0.94, 1.0], [18.0, 0.0, 10.0])),
            // Cyanotype: one blue ink.
            Filter::BlueTone => ColorMatrix::saturation(0.0).then(&ColorMatrix::channels([0.62, 0.86, 1.08], [0.0, 10.0, 34.0])),
            Filter::Mint => ColorMatrix::saturation(0.9).then(&ColorMatrix::channels([0.92, 1.05, 0.98], [0.0, 12.0, 8.0])),
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────────────────
// Vignette
// ─────────────────────────────────────────────────────────────────────────────────────

/// Darkened corners. The per-pixel factors are cached and rebuilt only when the frame
/// size or strength changes.
#[derive(Default)]
pub struct Vignette {
    key: (u32, u32, u32),
    /// Q8 multiplier per pixel (256 = unchanged).
    factor: Vec<u16>,
}

impl Vignette {
    /// Darken `rgba` (`w*h*4`) in place; `amount` in 0..1.
    pub fn apply(&mut self, rgba: &mut [u8], w: u32, h: u32, amount: f32) {
        let n = w as usize * h as usize;
        if rgba.len() < n * 4 || n == 0 {
            return;
        }
        let key = (w, h, (amount * 1000.0) as u32);
        if key != self.key || self.factor.len() != n {
            self.key = key;
            let (cx, cy) = (w as f32 / 2.0, h as f32 / 2.0);
            let rmax = (cx * cx + cy * cy).sqrt();
            self.factor = (0..n)
                .map(|i| {
                    let (x, y) = ((i % w as usize) as f32 + 0.5 - cx, (i / w as usize) as f32 + 0.5 - cy);
                    let r = ((x * x + y * y).sqrt() / rmax - 0.45).max(0.0) / 0.55; // 0 inside, 1 at corners
                    let s = r * r * (3.0 - 2.0 * r); // smoothstep
                    ((1.0 - amount * s) * 256.0) as u16
                })
                .collect();
        }
        for (px, &f) in rgba.chunks_exact_mut(4).zip(self.factor.iter()) {
            let f = f as u32;
            px[0] = ((px[0] as u32 * f) >> 8) as u8;
            px[1] = ((px[1] as u32 * f) >> 8) as u8;
            px[2] = ((px[2] as u32 * f) >> 8) as u8;
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────────────────
// Distortions
// ─────────────────────────────────────────────────────────────────────────────────────

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WarpKind {
    None,
    Bulge,
    Pinch,
    Swirl,
    Fisheye,
    MirrorLeft,
    MirrorRight,
    MirrorTop,
    Quad,
    Wave,
    Pixelate,
    MirrorBottom,
    Four,
    Tall,
    Wide,
    Ripple,
    Big,
    Small,
    BigHead,
    SmallHead,
    BigEyes,
    BigMouth,
    UpsideDown,
}

impl WarpKind {
    pub const ALL: [WarpKind; 23] = [
        WarpKind::None,
        WarpKind::Bulge,
        WarpKind::Pinch,
        WarpKind::Swirl,
        WarpKind::Fisheye,
        WarpKind::MirrorLeft,
        WarpKind::MirrorRight,
        WarpKind::MirrorTop,
        WarpKind::Quad,
        WarpKind::Wave,
        WarpKind::Pixelate,
        WarpKind::MirrorBottom,
        WarpKind::Four,
        WarpKind::Tall,
        WarpKind::Wide,
        WarpKind::Ripple,
        WarpKind::Big,
        WarpKind::Small,
        WarpKind::BigHead,
        WarpKind::SmallHead,
        WarpKind::BigEyes,
        WarpKind::BigMouth,
        WarpKind::UpsideDown,
    ];

    pub fn name(self) -> &'static str {
        match self {
            WarpKind::None => "None",
            WarpKind::Bulge => "Bulge",
            WarpKind::Pinch => "Pinch",
            WarpKind::Swirl => "Swirl",
            WarpKind::Fisheye => "Fisheye",
            WarpKind::MirrorLeft => "Mirror left",
            WarpKind::MirrorRight => "Mirror right",
            WarpKind::MirrorTop => "Mirror top",
            WarpKind::Quad => "Kaleidoscope",
            WarpKind::Wave => "Wave",
            WarpKind::Pixelate => "Pixelate",
            WarpKind::MirrorBottom => "Mirror bottom",
            WarpKind::Four => "Four of me",
            WarpKind::Tall => "Tall and thin",
            WarpKind::Wide => "Short and wide",
            WarpKind::Ripple => "Water ripple",
            WarpKind::Big => "Big me",
            WarpKind::Small => "Tiny me",
            WarpKind::BigHead => "Big head",
            WarpKind::SmallHead => "Tiny head",
            WarpKind::BigEyes => "Big eyes",
            WarpKind::BigMouth => "Big mouth",
            WarpKind::UpsideDown => "Upside down",
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            WarpKind::None => "none",
            WarpKind::Bulge => "bulge",
            WarpKind::Pinch => "pinch",
            WarpKind::Swirl => "swirl",
            WarpKind::Fisheye => "fisheye",
            WarpKind::MirrorLeft => "mirror_left",
            WarpKind::MirrorRight => "mirror_right",
            WarpKind::MirrorTop => "mirror_top",
            WarpKind::Quad => "quad",
            WarpKind::Wave => "wave",
            WarpKind::Pixelate => "pixelate",
            WarpKind::MirrorBottom => "mirror_bottom",
            WarpKind::Four => "four",
            WarpKind::Tall => "tall",
            WarpKind::Wide => "wide",
            WarpKind::Ripple => "ripple",
            WarpKind::Big => "big",
            WarpKind::Small => "small",
            WarpKind::BigHead => "big_head",
            WarpKind::SmallHead => "small_head",
            WarpKind::BigEyes => "big_eyes",
            WarpKind::BigMouth => "big_mouth",
            WarpKind::UpsideDown => "upside_down",
        }
    }

    pub fn from_id(s: &str) -> WarpKind {
        WarpKind::ALL.into_iter().find(|k| k.id() == s).unwrap_or(WarpKind::None)
    }

    /// Picture-only kinds with nothing to set (no strength slider).
    pub fn fixed(self) -> bool {
        matches!(self, WarpKind::MirrorLeft | WarpKind::MirrorRight | WarpKind::MirrorTop | WarpKind::MirrorBottom | WarpKind::Quad | WarpKind::Four | WarpKind::UpsideDown)
    }

    /// Whether it acts around a movable center (bulge, pinch, swirl, face parts, zoom).
    pub fn has_center(self) -> bool {
        self.local() || self == WarpKind::Big
    }

    /// Changes only a circle around its center (so it has a size).
    pub fn local(self) -> bool {
        matches!(
            self,
            WarpKind::Bulge | WarpKind::Pinch | WarpKind::Swirl | WarpKind::BigHead | WarpKind::SmallHead | WarpKind::BigEyes | WarpKind::BigMouth
        )
    }
}

/// A configured distortion. `cx`/`cy` are fractions of the frame; `radius` is a fraction
/// of the frame height; `strength` is 0..1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Warp {
    pub kind: WarpKind,
    pub cx: f32,
    pub cy: f32,
    pub radius: f32,
    pub strength: f32,
}

impl Default for Warp {
    fn default() -> Self {
        Warp { kind: WarpKind::None, cx: 0.5, cy: 0.45, radius: 0.35, strength: 0.6 }
    }
}

impl Warp {
    pub fn is_active(&self) -> bool {
        self.kind != WarpKind::None && (self.strength > 0.001 || self.kind.fixed())
    }

    /// Distort `src` → `dst` (both `w*h*4` RGBA). `t` is time in seconds (animated kinds).
    pub fn apply(&self, src: &[u8], dst: &mut [u8], w: u32, h: u32, t: f32) {
        let (w, h) = (w as usize, h as usize);
        if w < 2 || h < 2 || src.len() < w * h * 4 || dst.len() < w * h * 4 {
            return;
        }
        let (src, dst) = (&src[..w * h * 4], &mut dst[..w * h * 4]);
        let s = self.strength.clamp(0.0, 1.0);
        match self.kind {
            WarpKind::None => dst.copy_from_slice(src),
            WarpKind::Big => {
                // Closer: the picture enlarged around the center (always inside the frame).
                let k = 1.0 + s * 1.3;
                let (cx, cy) = (self.cx.clamp(0.0, 1.0) * w as f32, self.cy.clamp(0.0, 1.0) * h as f32);
                let xs = lerp_axis(w, w, |x| cx + (x - cx) / k);
                let ys = lerp_axis(h, h, |y| cy + (y - cy) / k);
                for (row, y) in dst.chunks_exact_mut(w * 4).zip(ys) {
                    lerp_row(src, w, y, &xs, row);
                }
            }
            WarpKind::Small => {
                // The whole picture small, standing at the bottom, over a blurred, darker
                // copy of itself.
                const B: usize = 32;
                let (bw, bh) = (w.div_ceil(B).max(2), h.div_ceil(B).max(2));
                let mut tiny = vec![0u8; bw * bh * 4];
                for by in 0..bh {
                    for bx in 0..bw {
                        let mut sum = [0u32; 3];
                        for iy in 0..8 {
                            for ix in 0..8 {
                                let sx = ((bx * 8 + ix) * w / (bw * 8)).min(w - 1);
                                let sy = ((by * 8 + iy) * h / (bh * 8)).min(h - 1);
                                for c in 0..3 {
                                    sum[c] += src[(sy * w + sx) * 4 + c] as u32;
                                }
                            }
                        }
                        let o = (by * bw + bx) * 4;
                        for c in 0..3 {
                            tiny[o + c] = (sum[c] / 64 * 5 / 8) as u8;
                        }
                        tiny[o + 3] = 255;
                    }
                }
                // Halved first (averaging 2x2), so that it doesn't shimmer when small.
                let (hw, hh) = ((w / 2).max(2), (h / 2).max(2));
                let mut half = vec![0u8; hw * hh * 4];
                for (y, row) in half.chunks_exact_mut(hw * 4).enumerate() {
                    let sy = (y * 2).min(h - 2);
                    for (x, o) in row.chunks_exact_mut(4).enumerate() {
                        let sx = (x * 2).min(w - 2);
                        let (a, b) = ((sy * w + sx) * 4, ((sy + 1) * w + sx) * 4);
                        for c in 0..4 {
                            o[c] = ((src[a + c] as u32 + src[a + 4 + c] as u32 + src[b + c] as u32 + src[b + 4 + c] as u32 + 2) / 4) as u8;
                        }
                    }
                }
                let k = 1.0 - s * 0.72;
                let (iw, ih) = (((w as f32 * k) as usize).clamp(1, w), ((h as f32 * k) as usize).clamp(1, h));
                let (x0, y0) = ((w - iw) / 2, h - ih);
                let bx = lerp_axis(w, bw, |x| x / w as f32 * bw as f32);
                let by = lerp_axis(h, bh, |y| y / h as f32 * bh as f32);
                let ix = lerp_axis(iw, hw, |x| x / iw as f32 * hw as f32);
                let iy = lerp_axis(ih, hh, |y| y / ih as f32 * hh as f32);
                for (y, row) in dst.chunks_exact_mut(w * 4).enumerate() {
                    if y < y0 {
                        lerp_row(&tiny, bw, by[y], &bx, row);
                    } else {
                        lerp_row(&tiny, bw, by[y], &bx[..x0], &mut row[..x0 * 4]);
                        lerp_row(&half, hw, iy[y - y0], &ix, &mut row[x0 * 4..(x0 + iw) * 4]);
                        lerp_row(&tiny, bw, by[y], &bx[x0 + iw..], &mut row[(x0 + iw) * 4..]);
                    }
                }
            }
            WarpKind::UpsideDown => {
                for (d, p) in dst.chunks_exact_mut(4).zip(src.chunks_exact(4).rev()) {
                    d.copy_from_slice(p);
                }
            }
            // The kinds drawn from a cached map (`local` ones and the fisheye).
            WarpKind::Bulge
            | WarpKind::Pinch
            | WarpKind::Swirl
            | WarpKind::Fisheye
            | WarpKind::BigHead
            | WarpKind::SmallHead
            | WarpKind::BigEyes
            | WarpKind::BigMouth => {
                // One-off use (tests): build the map and apply it.
                WarpRenderer::default().apply(self, src, dst, w as u32, h as u32, t);
            }
            WarpKind::MirrorLeft | WarpKind::MirrorRight => {
                let keep_left = self.kind == WarpKind::MirrorLeft;
                for (srow, drow) in src.chunks_exact(w * 4).zip(dst.chunks_exact_mut(w * 4)) {
                    for x in 0..w {
                        let sx = match (keep_left, x < w / 2) {
                            (true, true) | (false, false) => x,
                            _ => w - 1 - x,
                        };
                        drow[x * 4..x * 4 + 4].copy_from_slice(&srow[sx * 4..sx * 4 + 4]);
                    }
                }
            }
            WarpKind::MirrorTop => {
                for y in 0..h {
                    let sy = if y < h / 2 { y } else { h - 1 - y };
                    dst[y * w * 4..(y + 1) * w * 4].copy_from_slice(&src[sy * w * 4..(sy + 1) * w * 4]);
                }
            }
            WarpKind::MirrorBottom => {
                for y in 0..h {
                    let sy = if y >= h / 2 { y } else { h - 1 - y };
                    dst[y * w * 4..(y + 1) * w * 4].copy_from_slice(&src[sy * w * 4..(sy + 1) * w * 4]);
                }
            }
            WarpKind::Four => {
                // The whole picture at half size, four times (averaging 2x2 so it stays smooth).
                let (hw, hh) = (w / 2, h / 2);
                for y in 0..h {
                    let sy = ((y % hh.max(1)) * 2).min(h - 2);
                    for x in 0..w {
                        let sx = ((x % hw.max(1)) * 2).min(w - 2);
                        let (a, b) = ((sy * w + sx) * 4, ((sy + 1) * w + sx) * 4);
                        let d = (y * w + x) * 4;
                        for c in 0..4 {
                            dst[d + c] = ((src[a + c] as u32 + src[a + 4 + c] as u32 + src[b + c] as u32 + src[b + 4 + c] as u32 + 2) / 4) as u8;
                        }
                    }
                }
            }
            WarpKind::Tall | WarpKind::Wide => {
                // Stretch around the center: a funhouse mirror.
                let k = 1.0 + s * 0.8;
                let (cx, cy) = (self.cx.clamp(0.0, 1.0) * w as f32, self.cy.clamp(0.0, 1.0) * h as f32);
                let tall = self.kind == WarpKind::Tall;
                let xmap: Vec<usize> = (0..w)
                    .map(|x| {
                        let f = x as f32 + 0.5 - cx;
                        // Wide: stretch sideways only (a tall picture stays whole: no smeared edges).
                        let sx = if tall { x as f32 } else { cx + f / k };
                        (sx.max(0.0) as usize).min(w - 1)
                    })
                    .collect();
                for y in 0..h {
                    let f = y as f32 + 0.5 - cy;
                    let sy = if tall { cy + f / k } else { y as f32 };
                    let sy = (sy.max(0.0) as usize).min(h - 1);
                    let (srow, drow) = (&src[sy * w * 4..(sy + 1) * w * 4], &mut dst[y * w * 4..(y + 1) * w * 4]);
                    for (x, &sx) in xmap.iter().enumerate() {
                        drow[x * 4..x * 4 + 4].copy_from_slice(&srow[sx * 4..sx * 4 + 4]);
                    }
                }
            }
            WarpKind::Ripple => {
                // Rings spreading from the center like a stone dropped in water.
                let (cx, cy) = (self.cx.clamp(0.0, 1.0) * w as f32, self.cy.clamp(0.0, 1.0) * h as f32);
                let amp = s * 0.03 * h as f32 + 0.5;
                let wl = h as f32 / 9.0;
                const N: usize = 1024;
                let table: Vec<f32> = (0..N).map(|i| (i as f32 / N as f32 * 2.0 * PI).sin()).collect();
                let phase = t * 5.0;
                for y in 0..h {
                    let dy = y as f32 + 0.5 - cy;
                    for x in 0..w {
                        let dx = x as f32 + 0.5 - cx;
                        let r = (dx * dx + dy * dy).sqrt().max(1.0);
                        let a = (r / wl - phase) / (2.0 * PI);
                        let sn = table[((a - a.floor()) * N as f32) as usize % N];
                        // Calmer far from the center.
                        let off = amp * sn * (1.0 - (r / h as f32).min(0.9));
                        let sx = (x as f32 + dx / r * off).clamp(0.0, (w - 1) as f32) as usize;
                        let sy = (y as f32 + dy / r * off).clamp(0.0, (h - 1) as f32) as usize;
                        let (d, si) = ((y * w + x) * 4, (sy * w + sx) * 4);
                        dst[d..d + 4].copy_from_slice(&src[si..si + 4]);
                    }
                }
            }
            WarpKind::Quad => {
                // Top-left quarter reflected into all four (kaleidoscope).
                for y in 0..h {
                    let sy = if y < h / 2 { y } else { h - 1 - y };
                    for x in 0..w {
                        let sx = if x < w / 2 { x } else { w - 1 - x };
                        let (d, s) = ((y * w + x) * 4, (sy * w + sx) * 4);
                        dst[d..d + 4].copy_from_slice(&src[s..s + 4]);
                    }
                }
            }
            WarpKind::Wave => {
                // Each row shifted sideways by a moving sine: cheap (row copies).
                let amp = s * 0.04 * w as f32;
                let wavelength = h as f32 / 3.0;
                for y in 0..h {
                    let shift = (amp * ((y as f32 / wavelength) * 2.0 * PI + t * 3.0).sin()).round() as isize;
                    let (srow, drow) = (&src[y * w * 4..(y + 1) * w * 4], &mut dst[y * w * 4..(y + 1) * w * 4]);
                    for x in 0..w {
                        let sx = (x as isize - shift).clamp(0, w as isize - 1) as usize;
                        drow[x * 4..x * 4 + 4].copy_from_slice(&srow[sx * 4..sx * 4 + 4]);
                    }
                }
            }
            WarpKind::Pixelate => {
                let block = (2.0 + s * 38.0) as usize;
                for by in (0..h).step_by(block) {
                    for bx in (0..w).step_by(block) {
                        let (cx, cy) = ((bx + block / 2).min(w - 1), (by + block / 2).min(h - 1));
                        let c = (cy * w + cx) * 4;
                        let px = [src[c], src[c + 1], src[c + 2], src[c + 3]];
                        for y in by..(by + block).min(h) {
                            for x in bx..(bx + block).min(w) {
                                let d = (y * w + x) * 4;
                                dst[d..d + 4].copy_from_slice(&px);
                            }
                        }
                    }
                }
            }
        }
    }

}

/// For each of `n` output pixels: the source pixel (of `len` ≥ 2) before it and the weight
/// of the next one (0..=256). `f` maps a position in the output to one in the source.
fn lerp_axis(n: usize, len: usize, f: impl Fn(f32) -> f32) -> Vec<(usize, u32)> {
    (0..n)
        .map(|i| {
            let v = ((f(i as f32 + 0.5) - 0.5).max(0.0) * 256.0) as usize;
            let v = v.min((len - 1) * 256);
            let i = (v >> 8).min(len - 2);
            (i, (v - i * 256) as u32)
        })
        .collect()
}

/// One output row, blended from the source rows around `y` at the columns `xs`.
fn lerp_row(src: &[u8], w: usize, y: (usize, u32), xs: &[(usize, u32)], out: &mut [u8]) {
    let (a, b) = (&src[y.0 * w * 4..(y.0 + 1) * w * 4], &src[(y.0 + 1) * w * 4..(y.0 + 2) * w * 4]);
    let ay = y.1;
    for (o, &(x, ax)) in out.chunks_exact_mut(4).zip(xs) {
        let (p, q) = (&a[x * 4..x * 4 + 8], &b[x * 4..x * 4 + 8]);
        for c in 0..4 {
            let top = p[c] as u32 * (256 - ax) + p[c + 4] as u32 * ax;
            let bot = q[c] as u32 * (256 - ax) + q[c + 4] as u32 * ax;
            o[c] = ((top * (256 - ay) + bot * ay) >> 16) as u8;
        }
    }
}

/// Renders the radial distortions (bulge, pinch, swirl, fisheye) from a cached
/// displacement map, so the per-frame cost is just a bilinear gather.
///
/// For bulge/pinch/swirl the map covers the circle's bounding square and is *relative to
/// the center*, so it stays valid while the center moves (following a face); it is rebuilt
/// only when kind / radius / strength change (radius is quantized so face-size jitter
/// doesn't trigger rebuilds). Fisheye's map covers the whole frame.
#[derive(Default)]
pub struct WarpRenderer {
    /// Big eyes: where the eyes are (fractions of the frame), when a face is tracked.
    pub eyes: Option<[[f32; 2]; 2]>,
    key: Option<(WarpKind, u32, u32, u32, u32)>,
    /// Map side (local warps: 2R) or frame size (fisheye).
    mw: usize,
    mh: usize,
    /// Source offset per map cell in 1/16 px; `[i16::MIN, _]` = untouched pixel.
    offs: Vec<[i16; 2]>,
}

const OUTSIDE: i16 = i16::MIN;

impl WarpRenderer {
    /// Distort `src` → `dst` (both `w*h*4` RGBA) with `warp`.
    pub fn apply(&mut self, warp: &Warp, src: &[u8], dst: &mut [u8], w: u32, h: u32, t: f32) {
        let (wu, hu) = (w as usize, h as usize);
        if wu < 2 || hu < 2 || src.len() < wu * hu * 4 || dst.len() < wu * hu * 4 {
            return;
        }
        let local = warp.kind.local();
        if !local && warp.kind != WarpKind::Fisheye {
            warp.apply(src, dst, w, h, t);
            return;
        }
        let s = warp.strength.clamp(0.0, 1.0);
        // Radius in px, quantized to 1% of the height.
        let r = if local { ((warp.radius.max(0.02) * 100.0).round() / 100.0 * h as f32).max(2.0) as usize } else { 0 };
        let key = (warp.kind, r as u32, (s * 1000.0) as u32, w, h);
        if self.key != Some(key) {
            self.key = Some(key);
            self.build(warp.kind, s, r, wu, hu);
        }
        dst[..wu * hu * 4].copy_from_slice(&src[..wu * hu * 4]);
        if warp.kind == WarpKind::BigEyes {
            // Two circles; without a face, on both sides of the center.
            let dx = r as f32 * 1.1 / w as f32;
            for [cx, cy] in self.eyes.unwrap_or([[warp.cx - dx, warp.cy], [warp.cx + dx, warp.cy]]) {
                self.patch(&Warp { cx, cy, ..*warp }, r, src, dst, wu, hu);
            }
        } else {
            self.patch(warp, r, src, dst, wu, hu);
        }
    }

    /// Lay the displacement map over `dst` (already a copy of `src`) at the warp's center.
    fn patch(&self, warp: &Warp, r: usize, src: &[u8], dst: &mut [u8], wu: usize, hu: usize) {
        let local = warp.kind.local();
        let (w, h) = (wu, hu);
        // Where the map's top-left lands in the frame.
        let (ox, oy) = if local {
            ((warp.cx * w as f32).round() as isize - r as isize, (warp.cy * h as f32).round() as isize - r as isize)
        } else {
            (0, 0)
        };
        for my in 0..self.mh {
            let y = oy + my as isize;
            if y < 0 || y >= hu as isize {
                continue;
            }
            let x_start = (-ox).max(0) as usize;
            let x_end = (self.mw as isize).min(wu as isize - ox).max(0) as usize;
            for mx in x_start..x_end {
                let [dx, dy] = self.offs[my * self.mw + mx];
                if dx == OUTSIDE {
                    continue;
                }
                let x = ox + mx as isize;
                // Source position in 1/16 px, clamped inside the frame.
                let fx = ((x << 4) + dx as isize).clamp(0, ((wu - 1) << 4) as isize - 1) as usize;
                let fy = ((y << 4) + dy as isize).clamp(0, ((hu - 1) << 4) as isize - 1) as usize;
                let (x0, y0, ax, ay) = (fx >> 4, fy >> 4, (fx & 15) as u32, (fy & 15) as u32);
                let a = (y0 * wu + x0) * 4;
                let (b, c) = (a + 4, a + wu * 4);
                let d = c + 4;
                let o = (y as usize * wu + x as usize) * 4;
                for ch in 0..4 {
                    let top = src[a + ch] as u32 * (16 - ax) + src[b + ch] as u32 * ax;
                    let bot = src[c + ch] as u32 * (16 - ax) + src[d + ch] as u32 * ax;
                    dst[o + ch] = ((top * (16 - ay) + bot * ay) >> 8) as u8;
                }
            }
        }
    }

    fn build(&mut self, kind: WarpKind, s: f32, r: usize, w: usize, h: usize) {
        let (mw, mh, cx, cy, rad, s) = if kind == WarpKind::Fisheye {
            // A bulge centered on the frame, reaching the corners.
            let rad = ((w * w + h * h) as f32).sqrt() / 2.0;
            (w, h, w as f32 / 2.0, h as f32 / 2.0, rad, s * 0.8)
        } else {
            (2 * r, 2 * r, r as f32, r as f32, r as f32, s)
        };
        let kind = if kind == WarpKind::Fisheye { WarpKind::Bulge } else { kind };
        self.mw = mw;
        self.mh = mh;
        self.offs.clear();
        self.offs.reserve(mw * mh);
        let inv_r = 1.0 / rad;
        for y in 0..mh {
            let dy = y as f32 + 0.5 - cy;
            for x in 0..mw {
                let dx = x as f32 + 0.5 - cx;
                let d2 = dx * dx + dy * dy;
                if d2 >= rad * rad {
                    self.offs.push([OUTSIDE, 0]);
                    continue;
                }
                let rn = d2.sqrt() * inv_r; // 0 at center .. 1 at the edge
                let (sx, sy) = match kind {
                    // Sample closer to the center → the middle is magnified. rn^k → identity
                    // at the edge, so there is no seam.
                    WarpKind::Bulge => {
                        let k = rn.powf(s * 1.4);
                        (dx * k, dy * k)
                    }
                    // Sample farther out → the middle shrinks.
                    WarpKind::Pinch => {
                        let k = rn.max(1e-3).powf(-s * 0.7).min(1.0 / rn.max(1e-3));
                        (dx * k, dy * k)
                    }
                    // Evenly enlarged / shrunk inside, easing into the picture at the rim.
                    WarpKind::BigHead | WarpKind::BigEyes | WarpKind::BigMouth => {
                        let m = 1.0 / (1.0 + s * if kind == WarpKind::BigHead { 0.95 } else { 2.0 });
                        let k = m + (1.0 - m) * rn * rn;
                        (dx * k, dy * k)
                    }
                    WarpKind::SmallHead => {
                        let m = 1.0 + s * 0.5;
                        let k = m - (m - 1.0) * rn * rn;
                        (dx * k, dy * k)
                    }
                    WarpKind::Swirl => {
                        let a = s * 2.5 * PI * (1.0 - rn) * (1.0 - rn);
                        let (sn, cs) = a.sin_cos();
                        (dx * cs - dy * sn, dx * sn + dy * cs)
                    }
                    _ => (dx, dy),
                };
                let q = |v: f32| (v * 16.0).round().clamp(-32000.0, 32000.0) as i16;
                self.offs.push([q(sx - dx), q(sy - dy)]);
            }
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────────────────
// Looks ("Electricity", "Red contours" and friends):
// whole-picture styles built from the picture's edges and brightness.
// ─────────────────────────────────────────────────────────────────────────────────────

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    None,
    Neon,
    Electric,
    Contours,
    Comic,
    Sketch,
    Thermal,
    OldTv,
    NightVision,
    PopArt,
    Glitch,
    Halftone,
}

impl Look {
    pub const ALL: [Look; 12] = [
        Look::None,
        Look::Neon,
        Look::Electric,
        Look::Contours,
        Look::Comic,
        Look::Sketch,
        Look::Thermal,
        Look::OldTv,
        Look::NightVision,
        Look::PopArt,
        Look::Glitch,
        Look::Halftone,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Look::None => "None",
            Look::Neon => "Neon",
            Look::Electric => "Electricity",
            Look::Contours => "Red contours",
            Look::Comic => "Comic",
            Look::Sketch => "Pencil sketch",
            Look::Thermal => "Thermal camera",
            Look::OldTv => "Old TV",
            Look::NightVision => "Night vision",
            Look::PopArt => "Pop art",
            Look::Glitch => "Glitch",
            Look::Halftone => "Comic dots",
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Look::None => "none",
            Look::Neon => "neon",
            Look::Electric => "electric",
            Look::Contours => "contours",
            Look::Comic => "comic",
            Look::Sketch => "sketch",
            Look::Thermal => "thermal",
            Look::OldTv => "oldtv",
            Look::NightVision => "nightvision",
            Look::PopArt => "popart",
            Look::Glitch => "glitch",
            Look::Halftone => "halftone",
        }
    }

    pub fn from_id(s: &str) -> Look {
        Look::ALL.into_iter().find(|l| l.id() == s).unwrap_or(Look::None)
    }
}

/// Keeps the scratch buffers of [`Look`] between frames.
#[derive(Default)]
pub struct LookRenderer {
    luma: Vec<u8>,
    edge: Vec<u8>,
    frame: u32,
    /// The picture before restyling (looks that move pixels around: glitch, dots).
    copy: Vec<u8>,
}

/// Cheap integer hash → 0..=255.
fn hash8(a: u32, b: u32, c: u32) -> u32 {
    let mut h = a.wrapping_mul(0x9E37_79B1) ^ b.wrapping_mul(0x85EB_CA77) ^ c.wrapping_mul(0xC2B2_AE3D);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    h & 255
}

/// Heat palette: black → blue → purple → red → orange → yellow → white.
fn thermal(v: u32) -> [u8; 3] {
    const STOPS: [(u32, [f32; 3]); 7] = [
        (0, [0.0, 0.0, 20.0]),
        (50, [20.0, 30.0, 170.0]),
        (100, [140.0, 20.0, 170.0]),
        (150, [230.0, 30.0, 60.0]),
        (195, [255.0, 140.0, 0.0]),
        (230, [255.0, 230.0, 40.0]),
        (255, [255.0, 255.0, 235.0]),
    ];
    let mut i = 0;
    while i + 2 < STOPS.len() && v > STOPS[i + 1].0 {
        i += 1;
    }
    let (a, ca) = STOPS[i];
    let (b, cb) = STOPS[i + 1];
    let t = (v.saturating_sub(a)) as f32 / (b - a).max(1) as f32;
    let t = t.min(1.0);
    [0, 1, 2].map(|k| (ca[k] + (cb[k] - ca[k]) * t) as u8)
}

impl LookRenderer {
    /// Restyle `rgba` (`w*h*4`) in place. `t` = seconds (for the animated looks), `amount`
    /// 0..1 blends with the original.
    pub fn apply(&mut self, look: Look, rgba: &mut [u8], w: u32, h: u32, t: f32, amount: f32) {
        let (wu, hu) = (w as usize, h as usize);
        let n = wu * hu;
        if look == Look::None || rgba.len() < n * 4 || w < 3 || h < 3 {
            return;
        }
        self.frame = self.frame.wrapping_add(1);
        self.luma.resize(n, 0);
        self.edge.resize(n, 0);
        for (l, p) in self.luma.iter_mut().zip(rgba.chunks_exact(4)) {
            *l = ((p[0] as u32 * 77 + p[1] as u32 * 150 + p[2] as u32 * 29) >> 8) as u8;
        }
        if matches!(look, Look::Glitch | Look::Halftone) {
            self.copy.clear();
            self.copy.extend_from_slice(&rgba[..n * 4]);
        }
        let needs_edges = !matches!(look, Look::Thermal | Look::OldTv | Look::NightVision | Look::PopArt | Look::Glitch | Look::Halftone);
        // Sobel magnitude (|gx| + |gy|), borders left at 0.
        let gain: i32 = match look {
            Look::Comic | Look::Contours => 3,
            Look::Sketch => 2,
            _ => 4,
        };
        for y in (1..hu - 1).filter(|_| needs_edges) {
            let (r0, r1, r2) = ((y - 1) * wu, y * wu, (y + 1) * wu);
            let l = &self.luma;
            for x in 1..wu - 1 {
                let p = |i: usize| l[i] as i32;
                let gx = p(r0 + x + 1) + 2 * p(r1 + x + 1) + p(r2 + x + 1) - p(r0 + x - 1) - 2 * p(r1 + x - 1) - p(r2 + x - 1);
                let gy = p(r2 + x - 1) + 2 * p(r2 + x) + p(r2 + x + 1) - p(r0 + x - 1) - 2 * p(r0 + x) - p(r0 + x + 1);
                // Small differences are camera grain, not edges.
                let m = ((gx.abs() + gy.abs()) / 4 - 10).max(0) * gain;
                self.edge[r1 + x] = m.min(255) as u8;
            }
        }
        let a = (amount.clamp(0.0, 1.0) * 256.0) as u32;
        let mix = |o: u8, v: u8| ((o as u32 * (256 - a) + v as u32 * a) >> 8) as u8;
        let frame = self.frame;
        // Electricity flickers: a new brightness every few frames, sparks along the edges.
        let flick = 150 + hash8(frame / 3, 7, 1) / 2;
        let hue_shift = t * 0.15;
        // Old TV: a brighter band rolling down; Glitch: torn bands that change every few frames.
        let roll = (t * 0.12).fract() * h as f32;
        let gseed = frame / 4;
        let glitch_amt = (hash8(gseed, 11, 5) as i32 - 60).max(0) as f32 / 195.0; // calm most of the time
        let cell = (h as usize / 90).max(5);
        let (cx, cy) = (w as f32 / 2.0, h as f32 / 2.0);
        let rmax2 = cx * cx + cy * cy;
        for y in 0..hu {
            // Glitch: this row's band shifts sideways and its color channels split.
            let (gshift, split) = if look == Look::Glitch {
                let band = y as u32 / (hu as u32 / 24).max(1);
                let hit = hash8(band, gseed, 9) < (40.0 + 140.0 * glitch_amt) as u32;
                let sh = if hit { (hash8(band, gseed, 13) as i32 - 128) * wu as i32 / 1600 } else { 0 };
                (sh, (4.0 + 18.0 * glitch_amt) as i32 * wu as i32 / 1280)
            } else {
                (0, 0)
            };
            // Electricity: rows jitter sideways a little (the crackle).
            let jit = if look == Look::Electric { (hash8(y as u32 / 6, frame / 2, 3) as i32 - 128) / 64 } else { 0 };
            for x in 0..wu {
                let i = y * wu + x;
                let e = if jit != 0 { self.edge[y * wu + (x as i32 + jit).clamp(0, wu as i32 - 1) as usize] } else { self.edge[i] } as u32;
                let px = &mut rgba[i * 4..i * 4 + 4];
                let (r, g, b) = (px[0] as u32, px[1] as u32, px[2] as u32);
                let out: [u8; 3] = match look {
                    Look::None => [px[0], px[1], px[2]],
                    Look::Neon => {
                        // Glowing edges on a dark picture, colors drifting down the frame.
                        let hue = (hue_shift + y as f32 / h as f32 * 0.6 + x as f32 / w as f32 * 0.25).fract() * 6.0;
                        let (c, k) = (hue as u32, ((hue.fract()) * 255.0) as u32);
                        let col = match c {
                            0 => [255, k, 0],
                            1 => [255 - k, 255, 0],
                            2 => [0, 255, k],
                            3 => [0, 255 - k, 255],
                            4 => [k, 0, 255],
                            _ => [255, 0, 255 - k],
                        };
                        [0, 1, 2].map(|j| (([r, g, b][j] / 8) + (col[j] * e) / 255).min(255) as u8)
                    }
                    Look::Electric => {
                        let spark = e > 90 && hash8(x as u32, y as u32, frame) < 6;
                        if spark {
                            [255, 255, 255]
                        } else {
                            let e = e * flick / 255;
                            let base = [r / 3, g / 3, (b / 2 + 20).min(255)];
                            [
                                (base[0] + e * 140 / 255).min(255) as u8,
                                (base[1] + e * 210 / 255).min(255) as u8,
                                (base[2] + e).min(255) as u8,
                            ]
                        }
                    }
                    Look::Contours => {
                        let l = self.luma[i] as u32;
                        [(l / 5 + e).min(255) as u8, (l / 6 + e / 6) as u8, (l / 6 + e / 8) as u8]
                    }
                    Look::Comic => {
                        if e > 110 {
                            [20, 18, 24]
                        } else {
                            // Fewer, brighter colors.
                            let l = self.luma[i] as i32;
                            let sat = |c: u32| ((l + (c as i32 - l) * 5 / 4).clamp(0, 255) as u32 + 32) / 64 * 64;
                            [sat(r).min(255) as u8, sat(g).min(255) as u8, sat(b).min(255) as u8]
                        }
                    }
                    Look::Sketch => {
                        let l = self.luma[i] as u32;
                        let v = (255 - e.min(255)) * (200 + l / 5) / 255;
                        [v.min(255) as u8, (v * 250 / 255) as u8, (v * 238 / 255) as u8]
                    }
                    Look::Thermal => thermal(self.luma[i] as u32),
                    Look::OldTv => {
                        // Grey-blue picture, scanlines, grain and the rolling band.
                        let l = self.luma[i] as i32;
                        let scan = if y % 3 == 0 { 70 } else { 100 };
                        let grain = hash8(x as u32 / 2, y as u32 / 2, frame) as i32 / 8 - 16;
                        let band = (1.0 - ((y as f32 - roll).abs() / (h as f32 * 0.06)).min(1.0)) * 30.0;
                        let v = ((l + grain + band as i32 + 10) * scan / 100).clamp(0, 255);
                        [v as u8, (v * 102 / 100).min(255) as u8, (v * 108 / 100).min(255) as u8]
                    }
                    Look::NightVision => {
                        // Bright green from the light there is, grain, a round scope.
                        let l = self.luma[i] as i32;
                        let grain = hash8(x as u32, y as u32, frame) as i32 / 5 - 25;
                        let (dx, dy) = (x as f32 - cx, y as f32 - cy);
                        let scope = (1.25 - (dx * dx + dy * dy) / rmax2 * 1.6).clamp(0.0, 1.0);
                        let v = (((l * 3 / 2 + 18 + grain).clamp(0, 255)) as f32 * scope) as i32;
                        [(v / 5) as u8, v.min(255) as u8, (v / 4) as u8]
                    }
                    Look::PopArt => {
                        // Four of me, each in its own two bold colors (luma from the half-size
                        // picture in that quarter).
                        let (hw, hh) = (wu / 2, hu / 2);
                        let (qx, qy) = ((x >= hw) as usize, (y >= hh) as usize);
                        let (sx, sy) = (((x - qx * hw) * 2).min(wu - 1), ((y - qy * hh) * 2).min(hu - 1));
                        let l = self.luma[sy * wu + sx];
                        const PAL: [[[u8; 3]; 3]; 4] = [
                            [[230, 20, 110], [255, 220, 0], [255, 250, 230]],
                            [[20, 60, 200], [0, 220, 210], [250, 245, 160]],
                            [[110, 20, 160], [255, 120, 0], [255, 230, 120]],
                            [[0, 140, 70], [240, 40, 60], [255, 200, 220]],
                        ];
                        let p = &PAL[qy * 2 + qx];
                        if l < 85 {
                            p[0]
                        } else if l < 160 {
                            p[1]
                        } else {
                            p[2]
                        }
                    }
                    Look::Glitch => {
                        let src = |xx: i32, ch: usize| self.copy[(y * wu + (xx).clamp(0, wu as i32 - 1) as usize) * 4 + ch];
                        let xi = x as i32 + gshift;
                        let mut o = [src(xi + split, 0), src(xi, 1), src(xi - split, 2)];
                        // Now and then a row of digital noise.
                        if hash8(y as u32 / 2, gseed, 21) < (3.0 + 12.0 * glitch_amt) as u32 {
                            let v = hash8(x as u32 / 6, y as u32, frame) as u8;
                            o = [v, v / 2, v];
                        }
                        o
                    }
                    Look::Halftone => {
                        // Printed comic: a dot per cell, its size from how dark the cell is, in
                        // the cell's color, on paper.
                        let (bx, by) = (x / cell * cell + cell / 2, y / cell * cell + cell / 2);
                        let (bx, by) = (bx.min(wu - 1), by.min(hu - 1));
                        let ci = (by * wu + bx) * 4;
                        let c = [self.copy[ci], self.copy[ci + 1], self.copy[ci + 2]];
                        let l = self.luma[by * wu + bx] as f32 / 255.0;
                        let r = (1.0 - l).sqrt() * cell as f32 * 0.72;
                        let (dx, dy) = (x as f32 + 0.5 - bx as f32, y as f32 + 0.5 - by as f32);
                        if dx * dx + dy * dy <= r * r {
                            // Ink: the color, a bit deeper.
                            [0, 1, 2].map(|k| (c[k] as u32 * 85 / 100) as u8)
                        } else {
                            [252, 246, 232]
                        }
                    }
                };
                px[0] = mix(px[0], out[0]);
                px[1] = mix(px[1], out[1]);
                px[2] = mix(px[2], out[2]);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matrix_compose_and_identity() {
        let a = ColorMatrix::contrast(1.2, 5.0);
        assert!(a.then(&ColorMatrix::IDENTITY).m == a.m);
        assert!(Filter::None.matrix().is_identity());
        let mut out = vec![0u8; 8];
        Filter::Invert.matrix().apply(&[10, 20, 30, 255, 0, 0, 0, 7], &mut out);
        assert_eq!(out, vec![245, 235, 225, 255, 255, 255, 255, 7]);
    }

    #[test]
    fn warps_keep_buffers_in_bounds() {
        let (w, h) = (64u32, 48u32);
        let src: Vec<u8> = (0..w * h * 4).map(|i| i as u8).collect();
        let mut dst = vec![0u8; src.len()];
        for kind in WarpKind::ALL {
            for (cx, cy) in [(0.5, 0.5), (0.0, 0.0), (1.0, 1.0), (-0.3, 1.4)] {
                Warp { kind, cx, cy, radius: 0.8, strength: 1.0 }.apply(&src, &mut dst, w, h, 1.0);
            }
        }
        // Every look runs on an odd-sized frame; a flat picture has no edges.
        let (lw, lh) = (37u32, 21u32);
        let mut r = LookRenderer::default();
        for look in Look::ALL {
            let mut img = vec![128u8; (lw * lh * 4) as usize];
            r.apply(look, &mut img, lw, lh, 0.5, 1.0);
            if look == Look::None {
                assert!(img.iter().all(|&v| v == 128));
            }
        }
        assert!(r.edge.iter().all(|&e| e == 0));
        // Bulge at zero strength is the identity.
        Warp { kind: WarpKind::Bulge, cx: 0.5, cy: 0.5, radius: 0.3, strength: 0.0 }.apply(&src, &mut dst, w, h, 0.0);
        assert_eq!(src, dst);
    }
}

#[cfg(test)]
mod bench {
    use super::*;

    #[test]
    #[ignore]
    fn bench_warp_parts() {
        let (w, h) = (1920u32, 1080u32);
        let src: Vec<u8> = (0..w * h * 4).map(|i| (i * 7 % 251) as u8).collect();
        let mut dst = vec![0u8; src.len()];
        let warp = Warp { kind: WarpKind::Bulge, cx: 0.5, cy: 0.45, radius: 0.35, strength: 0.7 };
        let mut r = WarpRenderer::default();
        let s = std::time::Instant::now();
        r.apply(&warp, &src, &mut dst, w, h, 0.0);
        println!("first (build + apply): {:.2} ms, map {}x{}", s.elapsed().as_secs_f64() * 1e3, r.mw, r.mh);
        let s = std::time::Instant::now();
        for _ in 0..30 {
            r.apply(&warp, &src, &mut dst, w, h, 0.0);
        }
        println!("apply only: {:.2} ms", s.elapsed().as_secs_f64() * 1e3 / 30.0);
    }
}
