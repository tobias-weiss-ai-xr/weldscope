//! **Detector noise**: the one term of a reactive A-scan the measurement gain
//! must *not* scale.
//!
//! A spot that has left the keyhole loses the keyhole peak and keeps the
//! detector floor, because the detector keeps adding noise whether or not light
//! came back. Scaling the noise with the gain would make a dark A-scan digitally
//! silent, which no detector is — and it is exactly the difference between
//! "dark at the keyhole" and "no A-scan at all".
//!
//! ```text
//! A[n] = ( x[n] + noise_amp * N(0,1) ) * measurement_gain
//!        + detector_noise_amp * N(0,1)                    <- this module
//! ```
//!
//! **The amplitude is a model choice, not a datasheet figure.** Boley et al.
//! 2019 (doi:10.1016/j.optlaseng.2019.03.014) and Xie et al. 2023
//! (doi:10.3390/s23115223) both have to *classify* a noise floor out of real OCT
//! depth data, which is the corpus's way of saying the floor exists; neither
//! states its amplitude. **Model-level only: not silicon, not a measurement, and
//! no predicted weld penetration.**

use rand::rngs::StdRng;
use rand_distr::Normal;

/// Amplitude of the detector noise added to every reactive A-scan after the
/// measurement gain (`SimConfig::detector_noise_amp`).
///
/// **A model choice**: 2.0 is ~1.7 % of the reference recipe's `peak_amp = 120`
/// — visible in a dark A-scan (which is the point), negligible next to a
/// keyhole that is actually there.
pub const DEFAULT_DETECTOR_NOISE_AMP: f32 = 2.0;

pub(crate) fn default_detector_noise_amp() -> f32 {
    DEFAULT_DETECTOR_NOISE_AMP
}

/// A zero-mean gaussian detector-noise source of a given amplitude.
#[derive(Clone, Debug)]
pub struct DetectorNoise {
    dist: Normal<f32>,
    amp: f32,
}

impl DetectorNoise {
    /// A source of amplitude `amp_um`-independent sample units; `0.0` switches
    /// it off (a recipe that asks for no detector noise gets none, and no
    /// random draws either).
    pub fn new(amp: f32) -> Self {
        Self {
            dist: Normal::new(0.0, amp.max(1e-6))
                .expect("a zero-sigma normal is not a distribution"),
            amp,
        }
    }

    /// The amplitude this source was built with.
    pub fn amp(&self) -> f32 {
        self.amp
    }

    /// One noise sample, or exactly `0.0` when the source is off — so an "off"
    /// detector consumes no randomness and an A-scan stays reproducible either
    /// way.
    pub fn sample(&self, rng: &mut StdRng) -> f32 {
        if self.amp > 0.0 {
            rand::distributions::Distribution::sample(&self.dist, rng)
        } else {
            0.0
        }
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use rand::SeedableRng;

    #[test]
    fn the_default_is_on_and_small() {
        assert!(
            DEFAULT_DETECTOR_NOISE_AMP > 0.0,
            "the detector floor is on by default"
        );
        assert_eq!(default_detector_noise_amp(), DEFAULT_DETECTOR_NOISE_AMP);
    }

    #[test]
    fn an_off_detector_is_silent_and_draws_nothing() {
        let off = DetectorNoise::new(0.0);
        let mut a = StdRng::seed_from_u64(3);
        let mut b = StdRng::seed_from_u64(3);
        for _ in 0..16 {
            assert_eq!(off.sample(&mut a), 0.0, "off means exactly zero");
        }
        assert_eq!(
            format!("{:?}", a),
            format!("{:?}", b),
            "and it consumes no randomness"
        );
    }

    #[test]
    fn a_live_detector_is_zero_mean_and_of_the_asked_amplitude() {
        let mut on = DetectorNoise::new(2.0);
        let mut rng = StdRng::seed_from_u64(5);
        let (mut sum, mut sum2, n) = (0.0f32, 0.0f32, 20_000);
        for _ in 0..n {
            let v = on.sample(&mut rng);
            sum += v;
            sum2 += v * v;
        }
        let mean = sum / n as f32;
        let std = (sum2 / n as f32 - mean * mean).sqrt();
        assert!(mean.abs() < 0.05, "zero mean, got {mean}");
        assert!(
            (std - 2.0).abs() < 0.05,
            "the amplitude asked for, got {std}"
        );
        assert_eq!(on.amp(), 2.0);
        // The same seed replays the same noise: the closed loop stays
        // deterministic, which is what makes its KPIs comparable.
        let (mut x, mut y) = (DetectorNoise::new(2.0), DetectorNoise::new(2.0));
        let (mut rx, mut ry) = (StdRng::seed_from_u64(11), StdRng::seed_from_u64(11));
        for _ in 0..64 {
            assert_eq!(x.sample(&mut rx).to_bits(), y.sample(&mut ry).to_bits());
        }
    }
}
