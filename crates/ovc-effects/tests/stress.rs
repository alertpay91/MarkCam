//! Every CPU effect on many frame sizes (and a size change mid-run) must not panic.
use ovc_effects::anim::{Anim, AnimKind};
use ovc_effects::cpu::{Filter, Look, LookRenderer, Warp, WarpKind, WarpRenderer};

const SIZES: [(u32, u32); 9] = [(1280, 720), (1920, 1080), (640, 480), (320, 240), (1279, 719), (17, 16), (16, 17), (3, 3), (2, 2)];

fn frame(w: u32, h: u32) -> Vec<u8> {
    (0..w * h * 4).map(|i| (i.wrapping_mul(2654435761) >> 7) as u8).collect()
}

#[test]
fn warps_all_sizes() {
    let mut r = WarpRenderer::default();
    for (w, h) in SIZES {
        let src = frame(w, h);
        let mut dst = vec![0u8; src.len()];
        for kind in WarpKind::ALL {
            for s in [0.0, 0.5, 1.0] {
                for (cx, cy) in [(0.5, 0.45), (0.0, 1.0), (1.2, -0.2)] {
                    let warp = Warp { kind, cx, cy, radius: 0.8, strength: s };
                    r.apply(&warp, &src, &mut dst, w, h, 3.7);
                    warp.apply(&src, &mut dst, w, h, 123.4);
                }
            }
        }
    }
}

#[test]
fn looks_all_sizes() {
    let mut r = LookRenderer::default();
    for (w, h) in SIZES {
        for look in Look::ALL {
            for t in [0.0, 1.3, 99.9, 5000.0] {
                let mut img = frame(w, h);
                r.apply(look, &mut img, w, h, t, 1.0);
                r.apply(look, &mut img, w, h, t, 0.3);
            }
        }
    }
}

#[test]
fn filters_all() {
    let mut img = frame(64, 48);
    for f in Filter::ALL {
        f.matrix().mix(0.7).apply_in_place(&mut img);
    }
}

// In four parts, so that the test runner can do them side by side.
#[test]
fn anims_all_sizes_long_run_1() {
    long_run(0);
}

#[test]
fn anims_all_sizes_long_run_2() {
    long_run(1);
}

#[test]
fn anims_all_sizes_long_run_3() {
    long_run(2);
}

#[test]
fn anims_all_sizes_long_run_4() {
    long_run(3);
}

fn long_run(part: usize) {
    for kind in AnimKind::ALL.into_iter().skip(part).step_by(4) {
        let mut a = Anim::new(kind);
        for (i, (w, h)) in SIZES.iter().cycle().take(SIZES.len() * 2).enumerate() {
            let mut img = frame(*w, *h);
            for _ in 0..if i < 2 { 600 } else { 40 } {
                a.render(&mut img, *w, *h, 1.0 / 30.0, 1.0);
            }
            a.render(&mut img, *w, *h, 0.0, 0.0);
            a.render(&mut img, *w, *h, 5.0, 0.5);
        }
    }
}
