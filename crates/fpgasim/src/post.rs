//! Post-processing adapter: one simulated spectrum → one depth profile.
//!
//! **This is a model, not silicon.** The adapter runs on the `f64` spectra
//! that [`crate::simulate_spectrum`] produces; nothing here is a DSP block,
//! a BRAM or a measured latency. What it does provide is the *numeric
//! contract* the streaming hardware of `docs/design-fpga-ai.md` §2 has to
//! reproduce (log-magnitude engine → CoM peak engine):
//!
//! ```text
//! SimConfig -> simulate_spectrum -> depth_profile -> features / ai / control
//! ```
//!
//! The extraction rule is deliberately the one the corpus validates and the
//! native crates already use (`docs/design-fpga-ai.md` §9, consequence 4:
//! "intensity accumulation and DBSCAN+percentile are corpus-validated
//! extraction methods"):
//!
//! 1. **Intensity accumulation** — every complex bin becomes the power
//!    `|z|² = re² + im²` of that depth bin ([`intensities`]).
//! 2. **Log-magnitude compression** — `profile[i] = log2(intensity[i] + 1)`,
//!    exactly the `(p + 1).log2()` floor of `crates/core::SdOct::process`, so a
//!    zero bin stays finite and zero instead of becoming `-inf`.
//! 3. **Percentile noise floor** — the nearest-rank `p = 0.75` quantile of the
//!    intensities ([`percentile`], the same estimator as
//!    `crates/features::DepthEstimator::Percentile`) is the floor a peak has to
//!    stand above by [`PEAK_MIN_RATIO`]. A flat spectrum therefore reports *no*
//!    peak (`peak_amp == 0.0`) rather than an arbitrary argmax, matching
//!    `crates/core`'s "no peak → `None`".
//!
//! One input bin yields one profile bin, so the default 2048-point transform
//! gives [`DEFAULT_BINS`] = 1024 bins — the `depth_bins` of `crates/core`.
//!
//! ```
//! use fpgasim::SimConfig;
//!
//! let samples = fpgasim::sample_spectrum(0x5EED_2048);
//! let spectrum = fpgasim::simulate_spectrum(&SimConfig::default(), &samples);
//! let profile = fpgasim::depth_profile(&spectrum).expect("1024 complex bins");
//!
//! assert_eq!(profile.bins.len(), 1024);
//! assert!(profile.peak_amp > 0.0, "the keyhole peak must be reported");
//! ```

use num_complex::Complex64;

// ---------------------------------------------------------------------------
// Contract constants
// ---------------------------------------------------------------------------

/// Profile bins of the default spectrum: one per complex bin of the default
/// 2048-point R2C transform (`crate::BINS`), i.e. `crates/core`'s
/// `depth_bins`.
pub const DEFAULT_BINS: usize = crate::BINS;

/// Shortest spectrum the adapter accepts. `SimConfig::validate` refuses
/// transforms shorter than 4 points, whose R2C output has 2 complex bins, so a
/// real spectrum is never shorter than this — only a truncated or empty buffer
/// is.
pub const MIN_BINS: usize = 2;

/// Additive floor of the log-magnitude compression (`log2(intensity + 1)`),
/// mirroring `crates/core::SdOct::process`.
pub const LOG_FLOOR: f64 = 1.0;

/// Quantile of the intensity distribution used as the noise floor
/// (nearest-rank, as `crates/features::DepthEstimator::Percentile`).
pub const NOISE_PERCENTILE: f64 = 0.75;

/// How far above the noise floor a bin must reach to count as a peak. A flat
/// spectrum (max == floor) reports no peak instead of an arbitrary argmax.
pub const PEAK_MIN_RATIO: f64 = 2.0;

// ---------------------------------------------------------------------------
// The profile
// ---------------------------------------------------------------------------

/// A log-magnitude depth profile plus its dominant peak.
///
/// `bins` holds one finite `log2(intensity + 1)` value per depth bin,
/// `peak_bin`/`peak_amp` name the strongest bin above the noise floor and its
/// linear amplitude `|z|`. When nothing stands above the floor (silence, or a
/// perfectly flat spectrum) the peak is reported as `(0, 0.0)` — check
/// [`DepthProfile::has_peak`] rather than trusting `peak_bin == 0`, which is
/// also a legal peak position (the DC-adjacent bin).
#[derive(Clone, Debug, PartialEq)]
pub struct DepthProfile {
    /// `log2(|z|² + 1)` per depth bin; 1024 entries for the default spectrum.
    pub bins: Vec<f64>,
    /// Bin of the dominant peak, or 0 when no peak stands above the floor.
    pub peak_bin: usize,
    /// Linear amplitude `|z|` at `peak_bin`, or 0.0 when there is no peak.
    pub peak_amp: f64,
}

impl DepthProfile {
    /// Number of depth bins (== the input spectrum length).
    pub fn len(&self) -> usize {
        self.bins.len()
    }

    /// Whether the profile carries no bins at all.
    pub fn is_empty(&self) -> bool {
        self.bins.is_empty()
    }

    /// Whether a peak was actually found above the noise floor.
    pub fn has_peak(&self) -> bool {
        self.peak_amp > 0.0
    }
}

/// Turn one simulated spectrum (`n/2` complex bins) into a depth profile.
///
/// One output bin per input bin — 1024 for [`crate::simulate_spectrum`] on
/// [`crate::SimConfig::default()`] — with the extraction rule documented in the
/// module header: intensity accumulation, `log2(x + 1)` compression, then a
/// nearest-rank percentile floor that the dominant peak has to exceed by
/// [`PEAK_MIN_RATIO`].
///
/// ```
/// use num_complex::Complex64;
///
/// let mut spectrum = vec![Complex64::new(0.0, 0.0); 1024];
/// spectrum[300] = Complex64::new(3.0, 4.0); // |z| = 5, way above the floor
/// let profile = fpgasim::depth_profile(&spectrum).unwrap();
///
/// assert_eq!(profile.peak_bin, 300);
/// assert!((profile.peak_amp - 5.0).abs() < 1e-12);
/// assert!((profile.bins[300] - 26f64.log2()).abs() < 1e-12); // log2(25 + 1)
/// ```
///
/// Errors on a spectrum that is too short to be an R2C output (< [`MIN_BINS`]
/// bins, including an empty slice) or that contains a non-finite sample: a
/// caller that cannot reject such input should treat the `Err` as "no profile",
/// never as a zero-depth measurement.
pub fn depth_profile(spectrum: &[Complex64]) -> Result<DepthProfile, String> {
    if spectrum.len() < MIN_BINS {
        return Err(format!(
            "depth_profile needs at least {MIN_BINS} complex bins, got {}",
            spectrum.len()
        ));
    }
    if let Some(i) = spectrum.iter().position(|z| !z.is_finite()) {
        return Err(format!("non-finite sample at bin {i}"));
    }

    let intensity = intensities(spectrum);
    let floor = percentile(&intensity, NOISE_PERCENTILE);
    let (peak_bin, peak_amp) = match intensity
        .iter()
        .enumerate()
        .max_by(|(_, a), (_, b)| a.total_cmp(b))
    {
        // A peak must clear the floor; a flat spectrum has max == floor.
        Some((bin, &power)) if power > floor * PEAK_MIN_RATIO => (bin, power.sqrt()),
        _ => (0, 0.0),
    };

    Ok(DepthProfile {
        bins: intensity.iter().map(|&p| (p + LOG_FLOOR).log2()).collect(),
        peak_bin,
        peak_amp,
    })
}

/// `|z|² = re² + im²` per bin: the intensity accumulation step.
///
/// Kept public because the percentile floor and any future fixed-point
/// quantisation gate are defined on these values, not on the compressed
/// profile.
pub fn intensities(spectrum: &[Complex64]) -> Vec<f64> {
    spectrum.iter().map(|z| z.norm_sqr()).collect()
}

/// Nearest-rank percentile of `samples`, `p` clamped to `0.0..=1.0`.
///
/// The same estimator `crates/features` uses for its windowed depth filter
/// (`DepthEstimator::Percentile`): sort, take the rounded `p * (len - 1)` rank.
/// An empty slice yields 0.0, which makes the noise floor of an empty spectrum
/// "no floor above zero" rather than a NaN.
pub fn percentile(samples: &[f64], p: f64) -> f64 {
    if samples.is_empty() {
        return 0.0;
    }
    let mut sorted = samples.to_vec();
    sorted.sort_by(f64::total_cmp);
    let idx = (p.clamp(0.0, 1.0) * (sorted.len() - 1) as f64).round() as usize;
    sorted[idx.min(sorted.len() - 1)]
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{sample_spectrum, simulate_spectrum, SimConfig};

    /// A spectrum with one dominant bin and a flat low-level floor.
    fn one_peak_spectrum(n: usize, peak_bin: usize, amp: f64) -> Vec<Complex64> {
        let mut spectrum = vec![Complex64::new(0.0, 0.0); n];
        for (i, z) in spectrum.iter_mut().enumerate() {
            *z = Complex64::new(1.0e-3 * (i % 7) as f64, 0.0);
        }
        spectrum[peak_bin] = Complex64::new(amp, 0.0);
        spectrum
    }

    #[test]
    fn dominant_peak_returns_its_bin_and_amplitude() {
        let spectrum = one_peak_spectrum(1024, 300, 5.0);
        let profile = depth_profile(&spectrum).expect("1024 bins");

        assert_eq!(profile.peak_bin, 300);
        assert!(
            (profile.peak_amp - 5.0).abs() < 1e-12,
            "peak_amp {}",
            profile.peak_amp
        );
        assert!(profile.has_peak());
        // Intensity accumulation + log-magnitude compression.
        assert!((profile.bins[300] - 26f64.log2()).abs() < 1e-12);
        assert!(profile.bins.iter().all(|v| v.is_finite() && *v >= 0.0));
        // The peak stands out from the floor by the compression ratio.
        let floor = profile.bins.iter().copied().fold(f64::INFINITY, f64::min);
        assert!(profile.bins[300] > floor + 4.0);
    }

    #[test]
    fn peak_amplitude_is_the_modulus_of_a_complex_bin() {
        let mut spectrum = vec![Complex64::new(0.0, 0.0); 64];
        spectrum[7] = Complex64::new(3.0, 4.0); // |z| = 5, |z|^2 = 25
        let profile = depth_profile(&spectrum).unwrap();
        assert_eq!(profile.peak_bin, 7);
        assert!((profile.peak_amp - 5.0).abs() < 1e-12);
        assert!((profile.bins[7] - 26f64.log2()).abs() < 1e-12);
    }

    #[test]
    fn empty_or_short_input_is_an_error() {
        assert!(
            depth_profile(&[]).is_err(),
            "empty spectrum must not yield a profile"
        );
        assert!(
            depth_profile(&[Complex64::new(1.0, 0.0)]).is_err(),
            "1 bin is not an R2C output"
        );
        assert_eq!(MIN_BINS, 2);
        assert!(depth_profile(&[Complex64::new(0.0, 0.0); 2]).is_ok());
    }

    #[test]
    fn non_finite_input_is_an_error() {
        let mut spectrum = vec![Complex64::new(0.0, 0.0); 16];
        spectrum[4] = Complex64::new(f64::NAN, 0.0);
        assert!(depth_profile(&spectrum).is_err());
        spectrum[4] = Complex64::new(f64::INFINITY, 0.0);
        assert!(depth_profile(&spectrum).is_err());
    }

    #[test]
    fn flat_spectrum_reports_no_peak() {
        // Every bin identical: max == percentile floor, so there is no peak.
        let flat = vec![Complex64::new(2.0, 0.0); 128];
        let profile = depth_profile(&flat).unwrap();
        assert_eq!(profile.bins.len(), 128);
        assert!(!profile.has_peak(), "a flat spectrum has no dominant peak");
        assert_eq!((profile.peak_bin, profile.peak_amp), (0, 0.0));
        assert!(profile.bins.iter().all(|&v| v == 5f64.log2()));

        // All-zero spectrum: finite zero profile, no peak, no NaN.
        let silent = vec![Complex64::new(0.0, 0.0); 128];
        let profile = depth_profile(&silent).unwrap();
        assert!(profile.bins.iter().all(|&v| v == 0.0));
        assert!(!profile.has_peak());
    }

    #[test]
    fn production_chain_gives_1024_bins_and_the_keyhole_peak() {
        // SimConfig -> simulate_spectrum -> depth_profile, on the default shape.
        let samples = sample_spectrum(crate::DEFAULT_SEED);
        let spectrum = simulate_spectrum(&SimConfig::default(), &samples);
        let profile = depth_profile(&spectrum).expect("default spectrum");

        assert_eq!(profile.len(), DEFAULT_BINS);
        assert_eq!(DEFAULT_BINS, 1024);
        assert_eq!(
            profile.peak_bin, 300,
            "the keyhole component sits at bin 300"
        );
        assert!(profile.peak_amp > 0.1, "peak_amp {}", profile.peak_amp);
        assert!(profile.bins.iter().all(|v| v.is_finite()));
    }

    #[test]
    fn profile_is_deterministic() {
        let samples = sample_spectrum(crate::DEFAULT_SEED);
        let spectrum = simulate_spectrum(&SimConfig::default(), &samples);
        assert_eq!(depth_profile(&spectrum), depth_profile(&spectrum));
    }

    #[test]
    fn percentile_is_nearest_rank() {
        let v: Vec<f64> = (0..=100).map(|i| i as f64).collect();
        assert_eq!(percentile(&v, 0.75), 75.0);
        assert_eq!(percentile(&v, 0.0), 0.0);
        assert_eq!(percentile(&v, 1.0), 100.0);
        // Out-of-range p is clamped, empty input is 0.0 (never NaN).
        assert_eq!(percentile(&v, 1.4), 100.0);
        assert_eq!(percentile(&[], 0.75), 0.0);
    }

    #[test]
    fn intensities_accumulate_power_per_bin() {
        let spectrum = [Complex64::new(3.0, 4.0), Complex64::new(0.0, -2.0)];
        assert_eq!(intensities(&spectrum), vec![25.0, 4.0]);
    }
}
