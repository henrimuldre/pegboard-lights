//! Animated effects.
//! Time is measured in *cycles*: the service advances the cycle counter by `dt / period`, so changing the speed never makes the animation jump.

use crate::color::{Rgb, lerp};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Effect {
    /// The whole palette around the dock, rotating once per cycle.
    #[default]
    Wheel,
    /// Colours wash along the dock one after another.
    Flow,
    /// The whole dock cross-fades through the palette.
    Fade,
    /// Each LED drifts between random palette colours.
    Random,
    /// First colour as a base, with LEDs lighting up in the other colours.
    Highlight,
    /// The palette as fixed stripes, no motion.
    Static,
}

impl Effect {
    pub const ALL: [Effect; 6] = [
        Effect::Wheel,
        Effect::Flow,
        Effect::Fade,
        Effect::Random,
        Effect::Highlight,
        Effect::Static,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Effect::Wheel => "Wheel",
            Effect::Flow => "Flow",
            Effect::Fade => "Fade",
            Effect::Random => "Random",
            Effect::Highlight => "Highlight",
            Effect::Static => "Static",
        }
    }
}

#[derive(Clone, Copy)]
struct Twinkle {
    from: Rgb,
    to: Rgb,
    start: f64,
    dur: f64,
}

pub struct Animator {
    rng: u64,
    leds: Vec<Twinkle>,
    key: Option<(Vec<Rgb>, Effect, usize)>,
    last_cycle: f64,
}

/// Sample a palette laid out as a closed loop; `pos` wraps at 1.0.
fn sample_loop(palette: &[Rgb], pos: f64) -> Rgb {
    let k = palette.len();
    let p = pos.rem_euclid(1.0) * k as f64;
    let i = (p.floor() as usize) % k;
    lerp(palette[i], palette[(i + 1) % k], p.fract() as f32)
}

fn smooth(t: f64) -> f32 {
    let t = t.clamp(0.0, 1.0);
    (t * t * (3.0 - 2.0 * t)) as f32
}

impl Animator {
    pub fn new(seed: u64) -> Self {
        // xorshift must never be seeded with 0.
        let rng = (seed ^ 0x9E37_79B9_7F4A_7C15).max(1);
        Animator { rng, leds: Vec::new(), key: None, last_cycle: 0.0 }
    }

    fn next(&mut self) -> f64 {
        // xorshift64*
        self.rng ^= self.rng >> 12;
        self.rng ^= self.rng << 25;
        self.rng ^= self.rng >> 27;
        (self.rng.wrapping_mul(0x2545F4914F6CDD1D) >> 11) as f64 / (1u64 << 53) as f64
    }

    fn pick(&mut self, palette: &[Rgb]) -> Rgb {
        palette[(self.next() * palette.len() as f64) as usize % palette.len()]
    }

    /// Next target for Random / Highlight when an LED finishes a transition.
    fn retarget(&mut self, led: usize, palette: &[Rgb], effect: Effect, cycle: f64) {
        let hold = 1.0 / palette.len() as f64;
        let current = self.leds[led].to;
        let to = match effect {
            Effect::Highlight => {
                let base = palette[0];
                if current != base || palette.len() == 1 || self.next() > 0.125 {
                    base
                } else {
                    let i = 1 + (self.next() * (palette.len() - 1) as f64) as usize;
                    palette[i.min(palette.len() - 1)]
                }
            }
            _ => self.pick(palette),
        };
        let dur = hold * (0.5 + self.next());
        self.leds[led] = Twinkle { from: current, to, start: cycle, dur };
    }

    fn reset_twinkles(&mut self, palette: &[Rgb], effect: Effect, n: usize, cycle: f64) {
        self.leds.clear();
        for _ in 0..n {
            let c = if effect == Effect::Highlight { palette[0] } else { self.pick(palette) };
            let dur = (0.5 + self.next()) / palette.len() as f64;
            let start = cycle - self.next() * dur;
            self.leds.push(Twinkle { from: c, to: c, start, dur });
        }
    }

    pub fn frame(&mut self, palette: &[Rgb], effect: Effect, cycle: f64, n: usize) -> Vec<Rgb> {
        if palette.is_empty() || n == 0 {
            return vec![[0, 0, 0]; n];
        }
        let key = (palette.to_vec(), effect, n);
        if self.key.as_ref() != Some(&key) || cycle < self.last_cycle {
            self.key = Some(key);
            self.leds.clear();
        }
        self.last_cycle = cycle;
        let k = palette.len() as f64;
        match effect {
            Effect::Wheel => (0..n).map(|i| sample_loop(palette, i as f64 / n as f64 + cycle)).collect(),
            Effect::Flow => {
                (0..n).map(|i| sample_loop(palette, cycle - i as f64 / n as f64 / k)).collect()
            }
            Effect::Fade => vec![sample_loop(palette, cycle); n],
            Effect::Static => (0..n).map(|i| palette[i * palette.len() / n]).collect(),
            Effect::Random | Effect::Highlight => {
                if self.leds.len() != n {
                    self.reset_twinkles(palette, effect, n, cycle);
                }
                (0..n)
                    .map(|i| {
                        if cycle >= self.leds[i].start + self.leds[i].dur {
                            self.retarget(i, palette, effect, cycle);
                        }
                        let tw = self.leds[i];
                        lerp(tw.from, tw.to, smooth((cycle - tw.start) / tw.dur))
                    })
                    .collect()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PANDORA: [Rgb; 3] = [[5, 5, 0xAF], [0xFE, 0x3F, 0xFF], [0x3F, 0xFF, 0xB5]];

    #[test]
    fn every_effect_fills_all_leds() {
        for e in Effect::ALL {
            let mut a = Animator::new(7);
            for step in 0..200 {
                let f = a.frame(&PANDORA, e, step as f64 * 0.013, 64);
                assert_eq!(f.len(), 64, "{e:?}");
            }
        }
    }

    #[test]
    fn wheel_repeats_each_cycle() {
        let mut a = Animator::new(1);
        let f0 = a.frame(&PANDORA, Effect::Wheel, 0.0, 64);
        let f1 = Animator::new(1).frame(&PANDORA, Effect::Wheel, 1.0, 64);
        assert_eq!(f0, f1);
        assert_eq!(f0[0], PANDORA[0]);
        let half = Animator::new(1).frame(&PANDORA, Effect::Wheel, 0.5, 64);
        assert_ne!(f0, half);
    }

    #[test]
    fn fade_starts_on_first_colour() {
        let f = Animator::new(1).frame(&PANDORA, Effect::Fade, 0.0, 64);
        assert!(f.iter().all(|&c| c == PANDORA[0]));
    }

    #[test]
    fn static_does_not_move() {
        let mut a = Animator::new(1);
        let f = a.frame(&PANDORA, Effect::Static, 0.0, 64);
        assert_eq!(f, a.frame(&PANDORA, Effect::Static, 3.7, 64));
        assert_eq!(f[0], PANDORA[0]);
        assert_eq!(f[63], PANDORA[2]);
    }

    #[test]
    fn random_is_deterministic_per_seed_and_uses_palette() {
        let run = |seed| {
            let mut a = Animator::new(seed);
            (0..100).map(|s| a.frame(&PANDORA, Effect::Random, s as f64 * 0.05, 64)).last().unwrap()
        };
        assert_eq!(run(42), run(42));
        assert_ne!(run(42), run(43));
    }

    #[test]
    fn highlight_is_mostly_base() {
        let mut a = Animator::new(3);
        let mut base = 0;
        let mut total = 0;
        for s in 0..300 {
            for c in a.frame(&PANDORA, Effect::Highlight, s as f64 * 0.02, 64) {
                total += 1;
                if c == PANDORA[0] {
                    base += 1;
                }
            }
        }
        assert!(base * 2 > total, "base {base} of {total}");
    }

    #[test]
    fn odd_palettes_do_not_panic() {
        for e in Effect::ALL {
            let mut a = Animator::new(9);
            assert_eq!(a.frame(&[], e, 0.3, 64), vec![[0, 0, 0]; 64]);
            for s in 0..50 {
                let f = a.frame(&[[10, 20, 30]], e, s as f64 * 0.1, 64);
                assert!(f.iter().all(|&c| c == [10, 20, 30]), "{e:?}");
            }
        }
    }
}
