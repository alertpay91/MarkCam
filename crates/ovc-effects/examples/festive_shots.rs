//! Renders the festive effects to PPM files and prints their cost:
//! `cargo run --release -p ovc-effects --example festive_shots -- <picture.ppm|-> <out dir> [ids]`
//! (picture: 1280x720 binary PPM; `-` = a plain gradient).
use ovc_effects::anim::{Anim, AnimKind};
use ovc_effects::cpu::{Warp, WarpKind, WarpRenderer};

fn main() -> std::io::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let (w, h) = (1280usize, 720usize);
    let base: Vec<u8> = if args[1] == "-" {
        (0..w * h).flat_map(|i| [(70 + i % w / 12) as u8, (75 + i / w / 8) as u8, 95, 255]).collect()
    } else {
        let raw = std::fs::read(&args[1])?;
        raw[raw.len() - w * h * 3..].chunks_exact(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect()
    };
    for kind in AnimKind::ALL.into_iter().filter(|k| args.get(3).map_or(k.is_festive(), |ids| ids.split(',').any(|i| i == k.id()))) {
        let mut a = Anim::new(kind);
        let mut img = base.clone();
        let (mut sum, mut worst) = (0.0f64, 0.0f64);
        const N: usize = 195;
        for _ in 0..N {
            img.copy_from_slice(&base);
            let t0 = std::time::Instant::now();
            a.render(&mut img, w as u32, h as u32, 1.0 / 30.0, 0.7);
            let ms = t0.elapsed().as_secs_f64() * 1000.0;
            sum += ms;
            worst = worst.max(ms);
        }
        println!("{:14} avg {:.2} ms, worst {:.2} ms", kind.id(), sum / N as f64, worst);
        let mut out = format!("P6\n{w} {h}\n255\n").into_bytes();
        out.extend(img.chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]]));
        std::fs::write(format!("{}/{}.ppm", args[2], kind.id()), out)?;
    }
    // Distortions asked for by id.
    for kind in WarpKind::ALL.into_iter().filter(|k| args.get(3).is_some_and(|ids| ids.split(',').any(|i| i == k.id()))) {
        let warp = Warp { kind, cx: 0.5, cy: 0.42, radius: 0.3, strength: 0.8 };
        let (mut r, mut img) = (WarpRenderer::default(), base.clone());
        let t0 = std::time::Instant::now();
        for _ in 0..30 {
            r.apply(&warp, &base, &mut img, w as u32, h as u32, 1.0);
        }
        println!("{:14} avg {:.2} ms", kind.id(), t0.elapsed().as_secs_f64() * 1000.0 / 30.0);
        let mut out = format!("P6\n{w} {h}\n255\n").into_bytes();
        out.extend(img.chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]]));
        std::fs::write(format!("{}/{}.ppm", args[2], kind.id()), out)?;
    }
    Ok(())
}
