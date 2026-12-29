//! Class sounds: right, wrong, applause… All of them are made here, from sums and noise (no
//! recordings), and mixed in beside the sound of a playing video by the audio engine.

use std::collections::VecDeque;
use std::f32::consts::TAU;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

const RATE: f32 = 48_000.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Sound {
    Right,
    Wrong,
    TaDa,
    Applause,
    DrumRoll,
    Boing,
    Bell,
    Star,
}

impl Sound {
    /// On the Class sounds page.
    pub const ALL: [Sound; 8] = [Sound::Right, Sound::Wrong, Sound::TaDa, Sound::Applause, Sound::DrumRoll, Sound::Boing, Sound::Bell, Sound::Star];

    pub fn name(self) -> &'static str {
        match self {
            Sound::Right => "Right!",
            Sound::Wrong => "Try again",
            Sound::TaDa => "Ta-da!",
            Sound::Applause => "Applause",
            Sound::DrumRoll => "Drum roll",
            Sound::Boing => "Boing",
            Sound::Bell => "Bell",
            Sound::Star => "Sparkle",
        }
    }
}

/// Queued samples (interleaved stereo, 48 kHz) and when the last sound will have ended.
struct Queue {
    ring: VecDeque<f32>,
    until: Option<Instant>,
}

fn queue() -> &'static Mutex<Queue> {
    static Q: OnceLock<Mutex<Queue>> = OnceLock::new();
    Q.get_or_init(|| Mutex::new(Queue { ring: VecDeque::new(), until: None }))
}

/// Play it now; whatever was still playing stops.
pub fn play(s: Sound) {
    let v = render(s);
    let long = Duration::from_secs_f32(v.len() as f32 / 2.0 / RATE);
    let mut q = queue().lock().unwrap();
    q.ring = v.into();
    // The audio engine needs a moment to start, and to play out what it has queued.
    q.until = Some(Instant::now() + long + Duration::from_millis(1200));
}

pub fn stop() {
    queue().lock().unwrap().ring.clear();
}

/// The audio engine is needed for a sound.
pub fn busy() -> bool {
    queue().lock().unwrap().until.is_some_and(|t| t > Instant::now())
}

/// The next (at most) `n` samples, at `gain`.
pub fn take(n: usize, gain: f32) -> Vec<f32> {
    let mut q = queue().lock().unwrap();
    let k = n.min(q.ring.len());
    q.ring.drain(..k).map(|s| s * gain).collect()
}

/// `more` on top of `base`, as long as the longer of the two.
pub fn add(mut base: Vec<f32>, more: &[f32]) -> Vec<f32> {
    if base.len() < more.len() {
        base.resize(more.len(), 0.0);
    }
    for (b, m) in base.iter_mut().zip(more) {
        *b = (*b + m).clamp(-1.0, 1.0);
    }
    base
}

struct Noise(u32);
impl Noise {
    /// 0..1
    fn unit(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 >> 8) as f32 / 16_777_216.0
    }
    fn next(&mut self) -> f32 {
        self.unit() * 2.0 - 1.0
    }
}

/// A struck note with a few overtones: (times the pitch, loudness, how fast it fades).
fn strike(out: &mut [f32], at: f32, hz: f32, vol: f32, partials: &[(f32, f32, f32)]) {
    let from = (at * RATE) as usize;
    for (i, o) in out.iter_mut().skip(from).enumerate() {
        let t = i as f32 / RATE;
        let s: f32 = partials.iter().map(|&(k, a, d)| a * (-t * d).exp() * (TAU * (hz * k * t).fract()).sin()).sum();
        *o += s * vol * (t / 0.004).min(1.0);
    }
}

/// A burst of noise between two pitches, fading at `d` per second.
fn hit(out: &mut [f32], rnd: &mut Noise, at: f32, low: f32, high: f32, vol: f32, d: f32) {
    let k = |hz: f32| 1.0 - (-TAU * hz / RATE).exp();
    let (kl, kh) = (k(low), k(high));
    let (mut a, mut b) = (0.0f32, 0.0f32);
    let len = (5.0 / d * RATE) as usize;
    for (i, o) in out.iter_mut().skip((at * RATE) as usize).take(len).enumerate() {
        let n = rnd.next();
        a += (n - a) * kh;
        b += (a - b) * kl;
        let t = i as f32 / RATE;
        *o += (a - b) * vol * (-t * d).exp() * (t / 0.001).min(1.0);
    }
}

/// The whole sound as interleaved stereo.
pub fn render(s: Sound) -> Vec<f32> {
    let long = match s {
        Sound::Right => 0.9,
        Sound::Wrong => 0.8,
        Sound::TaDa => 1.7,
        Sound::Applause => 3.4,
        Sound::DrumRoll => 3.6,
        Sound::Boing => 0.9,
        Sound::Bell => 2.2,
        Sound::Star => 0.9,
    };
    let n = (long * RATE) as usize;
    let mut l = vec![0.0f32; n];
    let mut r = vec![0.0f32; n];
    let mut rnd = Noise(0x2545_F491);
    let chime = [(1.0, 1.0, 6.0), (2.0, 0.35, 9.0), (3.0, 0.12, 14.0)];
    match s {
        Sound::Right => {
            strike(&mut l, 0.0, 783.99, 0.8, &chime);
            strike(&mut l, 0.13, 1174.66, 1.0, &chime);
        }
        Sound::Wrong => {
            // Soft and low, not a buzzer: nobody should feel bad.
            let soft = [(1.0, 1.0, 5.0), (2.0, 0.5, 7.0), (3.0, 0.3, 9.0), (4.0, 0.15, 12.0)];
            strike(&mut l, 0.0, 311.13, 0.9, &soft);
            strike(&mut l, 0.22, 233.08, 1.0, &soft);
        }
        Sound::TaDa => {
            let brass = [(1.0, 1.0, 2.6), (2.0, 0.7, 3.2), (3.0, 0.5, 4.0), (4.0, 0.3, 5.0), (5.0, 0.18, 6.0)];
            let short: Vec<_> = brass.iter().map(|p| (p.0, p.1, p.2 * 5.0)).collect();
            for hz in [392.0, 493.88, 587.33] {
                strike(&mut l, 0.0, hz, 0.5, &short);
            }
            for hz in [523.25, 659.25, 783.99, 1046.5] {
                strike(&mut l, 0.2, hz, 0.5, &brass);
                strike(&mut r, 0.2, hz * 1.003, 0.3, &brass);
            }
        }
        Sound::Applause => {
            // Many people clapping, each at their own pace, place and pitch of clap.
            for _ in 0..34 {
                let (mut t, pace) = (rnd.unit() * 0.25, 0.17 + rnd.unit() * 0.1);
                let (tone, side) = (700.0 + rnd.unit() * 900.0, rnd.unit());
                let stay = 2.1 + rnd.unit() * 1.0;
                while t < stay {
                    let vol = (t / 0.3 + 0.35).min(1.0) * ((stay - t) / 0.9).clamp(0.15, 1.0) * (0.6 + 0.4 * rnd.unit());
                    hit(&mut l, &mut rnd, t, tone, tone * 2.6, vol * (1.0 - side * 0.8), 75.0);
                    hit(&mut r, &mut rnd, t, tone, tone * 2.6, vol * (0.2 + side * 0.8), 75.0);
                    t += pace * (0.9 + 0.2 * rnd.unit());
                }
            }
        }
        Sound::DrumRoll => {
            let mut t = 0.0;
            while t < 2.2 {
                let vol = 0.3 + 0.7 * (t / 2.2) * (t / 2.2);
                hit(&mut l, &mut rnd, t, 180.0, 3200.0, vol, 32.0);
                strike_short(&mut l, t, 175.0, vol * 0.25);
                t += 0.036 + 0.004 * rnd.unit();
            }
            // And the cymbal.
            hit(&mut l, &mut rnd, 2.3, 200.0, 5000.0, 1.6, 22.0);
            hit(&mut l, &mut rnd, 2.3, 3500.0, 15_000.0, 1.7, 3.8);
            hit(&mut r, &mut rnd, 2.3, 3500.0, 15_000.0, 0.8, 3.8);
        }
        Sound::Boing => {
            let mut ph = 0.0f32;
            for (i, o) in l.iter_mut().enumerate() {
                let t = i as f32 / RATE;
                let hz = 150.0 + 170.0 * (1.0 - (-t * 7.0).exp()) + 55.0 * (TAU * 13.0 * t).sin() * (-t * 2.5).exp();
                ph = (ph + hz / RATE).fract();
                let s = (TAU * ph).sin() + 0.45 * (2.0 * TAU * ph).sin() + 0.2 * (3.0 * TAU * ph).sin();
                *o = s * (-t * 4.5).exp() * (t / 0.004).min(1.0);
            }
        }
        Sound::Bell => strike(&mut l, 0.0, 880.0, 1.0, &[(0.5, 0.25, 1.8), (1.0, 1.0, 2.2), (1.19, 0.35, 3.0), (2.0, 0.6, 3.4), (2.74, 0.4, 5.0), (4.07, 0.22, 8.0)]),
        Sound::Star => {
            for (i, hz) in [1046.5, 1318.5, 1568.0, 2093.0].into_iter().enumerate() {
                strike(&mut l, i as f32 * 0.07, hz, 0.7, &[(1.0, 1.0, 8.0), (2.0, 0.2, 14.0)]);
            }
        }
    }
    // Both ears get the middle; the ends fade so nothing clicks; every sound equally loud.
    let mut out: Vec<f32> = l.iter().zip(&r).flat_map(|(a, b)| [a + b * 0.3, a * if matches!(s, Sound::Applause) { 0.3 } else { 1.0 } + b]).collect();
    // Loudness is judged on the loudest quarter second; short peaks above it are rounded off.
    let loud = out.chunks(24_000).map(|c| (c.iter().map(|v| v * v).sum::<f32>() / c.len() as f32).sqrt()).fold(1e-6f32, f32::max);
    out.iter_mut().for_each(|v| *v = (*v * 0.3 / loud).tanh());
    let peak = out.iter().fold(0.8f32, |m, v| m.max(v.abs()));
    let tail = (0.04 * RATE) as usize * 2;
    let len = out.len();
    for (i, v) in out.iter_mut().enumerate() {
        *v *= 0.8 / peak * ((len - 1 - i) as f32 / tail as f32).min(1.0);
    }
    out
}

fn strike_short(out: &mut [f32], at: f32, hz: f32, vol: f32) {
    let from = (at * RATE) as usize;
    for (i, o) in out.iter_mut().skip(from).take((0.12 * RATE) as usize).enumerate() {
        let t = i as f32 / RATE;
        *o += vol * (-t * 40.0).exp() * (TAU * hz * t).sin();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// OVC_SHOT=<dir> also saves them to listen to.
    #[test]
    fn every_sound_is_clean() {
        for s in Sound::ALL {
            let v = render(s);
            let peak = v.iter().fold(0.0f32, |m, x| m.max(x.abs()));
            let rms = (v.iter().map(|x| x * x).sum::<f32>() / v.len() as f32).sqrt();
            let mean = v.iter().sum::<f32>() / v.len() as f32;
            let loud = v.chunks(24_000).map(|c| (c.iter().map(|x| x * x).sum::<f32>() / c.len() as f32).sqrt()).fold(0.0f32, f32::max);
            assert!((0.17..0.32).contains(&loud), "{s:?} is not as loud as the others: {loud}");
            println!("{s:?}: {:.1} s, peak {peak:.2}, loudness {rms:.3}", v.len() as f32 / 96_000.0);
            assert!(v.iter().all(|x| x.is_finite()) && (0.4..=0.81).contains(&peak) && rms > 0.03 && mean.abs() < 0.02, "{s:?} {peak} {rms} {mean}");
            assert!(v[..2].iter().chain(&v[v.len() - 4..]).all(|x| x.abs() < 0.05), "{s:?} clicks");
            if let Some(dir) = std::env::var_os("OVC_SHOT") {
                crate::voice::write_wav(&std::path::Path::new(&dir).join(format!("{s:?}.wav")), &v).unwrap();
            }
        }
    }

    /// The real audio engine plays a sound out, at volume 0, on the default speakers only
    /// (no microphone is opened).
    #[test]
    #[ignore]
    fn engine_plays_it_silently() {
        let c = crate::audio::Controls::new();
        crate::audio::Controls::set(&c.sfx_gain, 0.0);
        play(Sound::Right);
        let e = crate::audio::Engine::start(c, None, false);
        std::thread::sleep(Duration::from_millis(1500));
        println!("{}", e.status.lock().unwrap());
        assert!(queue().lock().unwrap().ring.is_empty());
    }

    #[test]
    fn mixing() {
        assert_eq!(add(vec![0.5, 0.5], &[0.25, 0.9, 0.1]), vec![0.75, 1.0, 0.1]);
        assert_eq!(add(vec![0.5, 0.5], &[]), vec![0.5, 0.5]);
        play(Sound::Right);
        assert!(busy() && take(960, 0.0).len() == 960);
        stop();
        assert!(take(960, 1.0).is_empty());
    }
}
