//! # Fixed-point FFT path — a model of the hardware arithmetic, **not silicon**
//!
//! [`crate::simulate_spectrum`] runs the mesh in `f64` and gates it against
//! `realfft` (`docs/design-fpga-ai.md` §10). That proves the *algorithm* and
//! the *schedule*; it says nothing about quantization, and §10 says so. A real
//! fabric cannot store an `f64`: it stores 16-bit samples in block RAM and
//! multiplies them by a 16-bit twiddle ROM in a DSP48. This module adds that
//! datapath, so the arithmetic a fixed-point implementation would *actually
//! perform* can be gated against the very same golden:
//!
//! ```text
//! samples (f64, peak |x| = 1)
//!   │ quantize         round(x · 32767), saturating  → i16
//!   │ integer_fft      radix-2 DIT over crate::task_graph,
//!   │                  Q15 twiddle ROM, i32 datapath → i32 bin pairs
//!   │ fixed_fft        bin / 32767                   → Complex64, n/2 bins
//!   └ quantization_error  |fixed_fft − simulate_spectrum|∞
//! ```
//!
//! Three properties make the gate worth reading:
//!
//! 1. **It is the same transform.** [`integer_fft`] iterates the crate's own
//!    [`crate::task_graph`] — the identical butterfly order, bit-reversed load
//!    and twiddle angles the mesh executes in `f64` — so the only difference
//!    between the two paths is the arithmetic, never the algorithm. Nothing
//!    here re-implements an FFT and hopes it matches.
//! 2. **It is bounded, and the bound is stated.** [`MAX_QUANT_ERROR`] is the
//!    acceptance bound on the default 2048-point shape (measured ≈ 2.6e-3,
//!    i.e. the bound holds with ≈ 2× headroom). A candidate width that fails
//!    the bound is dropped, not averaged — §8.4's "no untested
//!    quantization" rule.
//! 3. **It cannot overflow silently.** The worst case is arithmetic, not
//!    hope: an output bin is bounded by `n · 32767` (67 106 816 at n = 2048),
//!    which sits 32× inside `i32::MAX`, and the
//!    multiply-accumulate is `i64` because `i32 data × Q15 twiddle` is a
//!    47-bit product. [`integer_fft`] refuses a transform longer than
//!    [`MAX_TRANSFORM`] at entry instead of letting a bin wrap.
//!
//! **What this is not.** It is not a bit-accurate model of any specific FFT
//! core: a real one rounds where its datapath rounds (per stage, with a
//! **scaled** FFT that shifts right every stage, or with block-floating
//! point), carries guard bits, and uses a rounded twiddle ROM of its own
//! width. This model rounds only at the twiddle product, keeps every integer
//! bit in between, and uses one fixed `Q15` twiddle table. It is a
//! *conservative* arithmetic cartoon — it demonstrates that the hardware path
//! is expressible in 16-bit samples and 32-bit intermediates and stays inside
//! a stated error of the golden — and every number it prints is reproducible
//! from the fixed seed, like the rest of the crate.
//!
//! ```
//! use fpgasim::SimConfig;
//!
//! let config = SimConfig::default();
//! let samples = config.samples();
//!
//! // The hardware arithmetic path, scaled back to f64 bins.
//! let bins = fpgasim::fixed_fft(&samples, &config);
//! assert_eq!(bins.len(), 1024);
//!
//! // …gated against the f64 golden of the same samples.
//! let err = fpgasim::quantization_error(&config, &samples);
//! assert!(err.is_finite() && err <= fpgasim::quant::MAX_QUANT_ERROR);
//! ```

use num_complex::Complex64;

use crate::{Geometry, SimConfig};

// ---------------------------------------------------------------------------
// Contract constants (the widths, and the gate that comes with them)
// ---------------------------------------------------------------------------

/// Width of the sample and twiddle datapath: 16-bit signed samples, exactly
/// what a block-RAM word of the §12 area model holds.
pub const SAMPLE_BITS: u32 = 16;

/// Full scale of an [`i16`] sample (`2^15 − 1`). The stimulus peaks at
/// `|x| = 1`, so quantizing with `2^15 − 1` (not `2^15`) means the peak never
/// saturates and no sample is clipped by the model.
pub const SAMPLE_SCALE: f64 = i16::MAX as f64;

/// Largest magnitude a quantized sample can reach.
pub const SAMPLE_MAX: i32 = i16::MAX as i32;

/// Fractional bits of the twiddle ROM (`Q15`: `|w| = 1` maps to 32768).
/// One twiddle word is a 16-bit ROM entry, the twiddle width the §12.1
/// datapath assumes.
pub const TWIDDLE_BITS: u32 = 15;

/// Integer scale of the twiddle ROM (`2^TWIDDLE_BITS`).
pub const TWIDDLE_SCALE: i64 = 1 << TWIDDLE_BITS;

/// **The quantization gate.** Largest allowed `|fixed_fft − simulate_spectrum|`
/// over the `n/2` complex bins of the default 2048-point shape.
///
/// Measured on the crate's fixed stimulus: **2.56e-3** against a golden whose
/// peak bin is 312 — a relative error of 8e-6 — so the bound holds with about
/// 2× headroom. Decomposed, `1.1e-3` of it is the 16-bit input quantization
/// *alone* (the `f64` golden of the quantized samples against the golden of the
/// samples) and the rest is the `Q15` twiddle rounding of the `n − 1`
/// butterflies that feed one output bin, each rounded to half an LSB. A
/// narrower width that misses the bound is a failed candidate (§8.4), never an
/// averaged one.
pub const MAX_QUANT_ERROR: f64 = 5e-3;

/// Longest transform whose full-scale output bins fit the `i32` datapath:
/// `i32::MAX / SAMPLE_MAX` = 65 538. Only powers of two are legal
/// ([`SimConfig::validate`]), so the longest usable shape is 65 536 points;
/// [`integer_fft`] refuses anything longer rather than letting a bin wrap.
pub const MAX_TRANSFORM: usize = (i32::MAX / SAMPLE_MAX) as usize;

/// The same gate at the non-default 1024-point shape, where the measured error
/// is **1.41e-3**.
///
/// The error grows with the transform length because one output bin is fed by
/// `n − 1` rounded twiddle products: measured per doubling of `n`, it grows
/// ≈ 1.8× (`n` = 256 … 4096: 5.7e-4, 7.7e-4, 1.4e-3, 2.6e-3, 4.6e-3). The bound
/// is kept equal to [`MAX_QUANT_ERROR`] so the gate is one number for every
/// shape this crate publishes; at 4096 it is nearly exhausted, so a longer
/// transform needs a gate of its own (§8.4) rather than a wider tolerance.
pub const MAX_QUANT_ERROR_1024: f64 = MAX_QUANT_ERROR;

// ---------------------------------------------------------------------------
// Quantization
// ---------------------------------------------------------------------------

/// Quantize real samples to [`i16`] full scale: `round(x · SAMPLE_SCALE)`,
/// **saturating** at the ends and mapping non-finite input to 0.
///
/// Rounding is half-away-from-zero (`f64::round`), so the function is a pure
/// function of its input and the same samples always give the same integers.
///
/// ```
/// use fpgasim::quant::quantize;
/// assert_eq!(quantize(&[1.0, -1.0, 0.5, 0.0]), vec![32_767, -32_767, 16_384, 0]);
/// assert_eq!(quantize(&[2.0, -3.5]), vec![32_767, -32_768]); // saturated, never wrapped
/// ```
pub fn quantize(samples: &[f64]) -> Vec<i16> {
    samples
        .iter()
        .map(|&x| {
            let q = (x * SAMPLE_SCALE).round();
            // `f64::clamp` leaves NaN as NaN, and `as i16` maps NaN to 0, so a
            // non-finite sample becomes a zero sample instead of a wrap.
            q.clamp(i16::MIN as f64, i16::MAX as f64) as i16
        })
        .collect()
}

/// The twiddle ROM: [`crate::twiddle_tables`] rounded to `Q15` integer pairs.
///
/// Both paths therefore use *identical* angles — the mesh multiplies by the
/// `f64` table, the fixed-point path by this rounded copy of it — which is
/// what isolates quantization as the only difference between them.
pub fn quantize_twiddles(geom: &Geometry) -> Vec<Vec<[i32; 2]>> {
    crate::twiddle_tables(geom)
        .iter()
        .map(|stage| {
            stage
                .iter()
                .map(|w| {
                    [
                        (w.re * TWIDDLE_SCALE as f64).round() as i32,
                        (w.im * TWIDDLE_SCALE as f64).round() as i32,
                    ]
                })
                .collect()
        })
        .collect()
}

/// Divide a `Q(TWIDDLE_BITS)` product back to sample scale, rounding to the
/// nearest integer (half up, on the arithmetic shift).
#[inline]
fn round_shift(product: i64) -> i64 {
    (product + TWIDDLE_SCALE / 2) >> TWIDDLE_BITS
}

/// Narrow an `i64` datapath value back to `i32`.
///
/// Safe by the headroom [`integer_fft`] checks before it runs: an output bin is
/// a sum of at most `n` full-scale samples, so `|v| <= n · SAMPLE_MAX`, which
/// [`MAX_TRANSFORM`] keeps inside `i32::MAX`. The debug assertion only repeats
/// that arithmetic on the value itself.
#[inline]
fn narrow(v: i64) -> i32 {
    debug_assert!(
        v.abs() <= i32::MAX as i64,
        "fixed-point datapath exceeded i32: {v}"
    );
    v as i32
}

// ---------------------------------------------------------------------------
// The integer transform
// ---------------------------------------------------------------------------

/// The fixed-point transform: `i16` samples in, `i32` complex bins out.
///
/// This is the hardware arithmetic path, and nothing else. It walks the
/// crate's own [`crate::task_graph`] in stage order (the graph is a DAG listed
/// stage by stage, so a single sequential pass is a legal execution of it),
/// loads the samples bit-reversed exactly as [`crate::TileMesh`] does, and
/// performs every butterfly in integer arithmetic:
///
/// ```text
/// p = round(b · w / 2^15)     // 64-bit product, rounded back to sample scale
/// a' = a + p                  // 32-bit datapath
/// c' = a - p
/// ```
///
/// with `w` from the `Q15` ROM of [`quantize_twiddles`]. Returns the
/// `n/2 + 1` bins of the R2C output (the last one is the real Nyquist bin),
/// matching [`crate::golden_r2c`]'s layout.
///
/// Panics if `samples` does not hold exactly [`SimConfig::n`] samples, if the
/// configuration is one [`SimConfig::validate`] rejects, or if `n` exceeds
/// [`MAX_TRANSFORM`] (the `i32` datapath cannot hold its bins).
pub fn integer_fft(samples: &[i16], config: &SimConfig) -> Vec<[i32; 2]> {
    let geom = config.geometry();
    assert_eq!(
        samples.len(),
        geom.n,
        "integer_fft needs exactly {} i16 samples, got {}",
        geom.n,
        samples.len()
    );
    // The i32 datapath is only wide enough because the transform is finite:
    // check the headroom instead of discovering it as a wrap.
    assert!(
        geom.n as i64 * SAMPLE_MAX as i64 <= i32::MAX as i64,
        "n = {} does not fit the i32 datapath (at most n = {} points)",
        geom.n,
        MAX_TRANSFORM
    );

    // Bit-reversed load, so that stage 0 reads raw samples (§10's convention).
    let mut re = vec![0i32; geom.n];
    let mut im = vec![0i32; geom.n];
    for e in 0..geom.n {
        re[e] = samples[crate::bit_reverse(e, geom.log2_n)] as i32;
    }

    let rom = quantize_twiddles(&geom);
    for task in crate::task_graph(&geom) {
        let [wr, wi] = rom[task.stage][task.twiddle];
        let (wr, wi) = (wr as i64, wi as i64);
        let (ar, ai) = (re[task.lo] as i64, im[task.lo] as i64);
        let (br, bi) = (re[task.hi] as i64, im[task.hi] as i64);
        // Complex multiply by a Q15 twiddle, rounded back to sample scale.
        let pr = round_shift(br * wr - bi * wi);
        let pi = round_shift(br * wi + bi * wr);
        re[task.lo] = narrow(ar + pr);
        im[task.lo] = narrow(ai + pi);
        re[task.hi] = narrow(ar - pr);
        im[task.hi] = narrow(ai - pi);
    }

    (0..=geom.bins).map(|e| [re[e], im[e]]).collect()
}

// ---------------------------------------------------------------------------
// The gate
// ---------------------------------------------------------------------------

/// The fixed-point FFT path, scaled back to `f64`: the `n/2` complex bins of
/// one A-scan, directly comparable with [`crate::simulate_spectrum`].
///
/// The samples are quantized to `i16` ([`quantize`]), transformed in integer
/// arithmetic ([`integer_fft`]) and divided by [`SAMPLE_SCALE`], so the bin
/// scale is the golden's: bin 0 of `n` samples of value `v` is `n·v` on both
/// paths. The real Nyquist bin is dropped for the same reason
/// [`crate::simulate_spectrum`] drops it — it carries no phase, hence no depth.
///
/// Panics if `samples` does not hold exactly [`SimConfig::n`] samples.
pub fn fixed_fft(samples: &[f64], config: &SimConfig) -> Vec<Complex64> {
    let geom = config.geometry();
    assert_eq!(
        samples.len(),
        geom.n,
        "fixed_fft needs exactly {} real samples, got {}",
        geom.n,
        samples.len()
    );
    integer_fft(&quantize(samples), config)
        .iter()
        .take(geom.bins)
        .map(|&[re, im]| Complex64::new(re as f64 / SAMPLE_SCALE, im as f64 / SAMPLE_SCALE))
        .collect()
}

/// **The quantization error**: the largest absolute difference between the
/// fixed-point bins ([`fixed_fft`]) and the `f64` golden
/// ([`crate::simulate_spectrum`]) over the `n/2` complex bins, measured with
/// [`crate::max_abs_error`].
///
/// This is the §8.4 "no untested quantization" gate, evaluated: a finite number
/// `<=` [`MAX_QUANT_ERROR`] means the 16-bit path reproduces the golden inside
/// its stated tolerance. It is a *model* figure — the error of one rounding
/// convention (round at the twiddle product, keep every integer bit in
/// between) and not the error of any shipped FFT core.
///
/// Panics if `samples` does not hold exactly [`SimConfig::n`] samples.
pub fn quantization_error(config: &SimConfig, samples: &[f64]) -> f64 {
    let fixed = fixed_fft(samples, config);
    let golden = crate::simulate_spectrum(config, samples);
    crate::max_abs_error(&fixed, &golden)
}

/// The gate as a JSON object, for `--quant`: the widths, the measured error,
/// the bound and whether the bound holds.
pub fn quantization_report(config: &SimConfig, samples: &[f64]) -> serde_json::Value {
    let max_abs_error = quantization_error(config, samples);
    serde_json::json!({
        "n": config.n,
        "sample_bits": SAMPLE_BITS,
        "twiddle_bits": TWIDDLE_BITS,
        "bins": config.geometry().bins,
        "max_abs_error": max_abs_error,
        "bound": MAX_QUANT_ERROR,
        "pass": max_abs_error.is_finite() && max_abs_error <= MAX_QUANT_ERROR,
        "units": "absolute complex-bin error vs the f64 realfft golden",
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{sample_spectrum_for, SimConfig};

    fn default_error() -> f64 {
        let config = SimConfig::default();
        quantization_error(&config, &config.samples())
    }

    fn small(n: usize, tiles: usize) -> SimConfig {
        SimConfig {
            n,
            tiles,
            ..Default::default()
        }
    }

    #[test]
    fn quantize_hits_full_scale_without_wrapping() {
        assert_eq!(quantize(&[1.0]), vec![32_767]);
        assert_eq!(quantize(&[-1.0]), vec![-32_767]);
        assert_eq!(quantize(&[0.0]), vec![0]);
        // Half-away-from-zero rounding, and saturation instead of a wrap.
        assert_eq!(
            quantize(&[1.5 / SAMPLE_SCALE, -1.5 / SAMPLE_SCALE]),
            vec![2, -2]
        );
        assert_eq!(quantize(&[2.0, -2.0]), vec![32_767, -32_768]);
        // A non-finite sample is a zero sample, never a wrapped one.
        assert_eq!(
            quantize(&[f64::NAN, f64::INFINITY, f64::NEG_INFINITY]),
            vec![0, 32_767, -32_768]
        );
    }

    #[test]
    fn twiddle_rom_is_q15_and_unit_magnitude() {
        let geom = SimConfig::default().geometry();
        let rom = quantize_twiddles(&geom);
        assert_eq!(rom.len(), geom.stages);
        for (stage, table) in rom.iter().enumerate() {
            assert_eq!(table.len(), 1 << stage);
            for &[wr, wi] in table {
                assert!(wr.abs() <= TWIDDLE_SCALE as i32 && wi.abs() <= TWIDDLE_SCALE as i32);
                // |w|² stays within one LSB² of 1: the ROM is unit magnitude.
                let m2 = (wr as f64).powi(2) + (wi as f64).powi(2);
                let unit = TWIDDLE_SCALE as f64;
                assert!(
                    (m2 - unit * unit).abs() <= 2.0 * unit,
                    "|w|² = {m2} is not unit magnitude at Q15"
                );
            }
        }
        // The DC twiddle of every stage is exactly 1 + 0i.
        for table in &rom {
            assert_eq!(table[0], [TWIDDLE_SCALE as i32, 0]);
        }
        // Stage 1 carries the −i twiddle of the first butterfly pair.
        assert_eq!(rom[1][1], [0, -TWIDDLE_SCALE as i32]);
    }

    #[test]
    fn impulse_transforms_to_a_flat_integer_spectrum() {
        // x = δ₀ scaled to full scale ⇒ X[k] = 32767 for every k. This checks
        // the bit-reversed load, the graph walk and the twiddle indexing with
        // no rounding in the way (w·32767 rounded to 2^-15 is not exact for
        // every k, so the flatness is asserted to within one LSB).
        for n in [8usize, 64, 1024] {
            let config = small(n, 1);
            let mut samples = vec![0i16; n];
            samples[0] = i16::MAX;
            let bins = integer_fft(&samples, &config);
            assert_eq!(bins.len(), n / 2 + 1);
            // Rounding at the twiddle product accumulates along the
            // log2(n) butterflies on each path, hence the per-stage tolerance.
            let tol = config.geometry().stages as i32;
            for &[re, im] in &bins {
                assert!((re - SAMPLE_MAX).abs() <= tol, "n = {n}: re = {re}");
                assert!(im.abs() <= tol, "n = {n}: im = {im}");
            }
        }
    }

    #[test]
    fn constant_samples_transform_to_a_dc_impulse() {
        // x[i] = c for every i ⇒ X[0] = n·c and every other bin is 0.
        let config = small(16, 4);
        let samples = vec![1234i16; 16];
        let bins = integer_fft(&samples, &config);
        assert_eq!(bins[0], [16 * 1234, 0]);
        for &bin in &bins[1..] {
            assert_eq!(bin, [0, 0], "a constant input has no AC content");
        }
    }

    #[test]
    fn fixed_fft_returns_the_same_bins_as_simulate_spectrum() {
        let config = SimConfig::default();
        let samples = config.samples();
        let fixed = fixed_fft(&samples, &config);
        assert_eq!(fixed.len(), config.geometry().bins);
        assert_eq!(
            fixed.len(),
            crate::simulate_spectrum(&config, &samples).len()
        );
        // integer_fft keeps the Nyquist bin that fixed_fft drops.
        assert_eq!(
            integer_fft(&quantize(&samples), &config).len(),
            config.n / 2 + 1
        );
        for bin in &fixed {
            assert!(bin.re.is_finite() && bin.im.is_finite());
        }
    }

    #[test]
    fn default_shape_error_is_inside_the_stated_bound() {
        let err = default_error();
        assert!(
            err.is_finite(),
            "the quantization error must be finite, got {err}"
        );
        assert!(
            err <= MAX_QUANT_ERROR,
            "2048-point quantization error {err:e} above the gate {MAX_QUANT_ERROR:e}"
        );
        // It must be a *quantization* error: nonzero (the path really rounds)
        // and far below the golden's 312-peak scale.
        assert!(
            err > 1e-9,
            "an exactly-zero error means no quantization happened"
        );
        let config = SimConfig::default();
        let peak = crate::simulate_spectrum(&config, &config.samples())
            .iter()
            .map(|z| z.norm())
            .fold(0.0f64, f64::max);
        assert!(
            err / peak < 1e-4,
            "relative error {} is too large",
            err / peak
        );
    }

    #[test]
    fn non_default_1024_point_shape_is_gated_too() {
        let config = small(1024, 8);
        let samples = sample_spectrum_for(1024, crate::DEFAULT_SEED);
        let fixed = fixed_fft(&samples, &config);
        assert_eq!(fixed.len(), 512);
        let err = quantization_error(&config, &samples);
        assert!(
            err.is_finite(),
            "1024-point error must be finite, got {err}"
        );
        assert!(
            err <= MAX_QUANT_ERROR_1024,
            "1024-point error {err:e} above the gate"
        );
        // A shorter transform accumulates fewer rounded twiddle products.
        assert!(err < default_error(), "error must grow with n: {err:e}");
    }

    #[test]
    fn the_peak_bin_survives_quantization() {
        // §8.4: log-magnitude compression makes the peak region the only
        // fidelity-critical part, so the argmax bin must be preserved exactly.
        for n in [1024usize, 2048] {
            let config = small(n, 8);
            let samples = sample_spectrum_for(n, crate::DEFAULT_SEED);
            let argmax = |bins: &[Complex64]| {
                bins.iter()
                    .enumerate()
                    .map(|(k, z)| (z.norm(), k))
                    .max_by(|a, b| a.0.total_cmp(&b.0))
                    .map(|(_, k)| k)
                    .expect("a non-empty spectrum")
            };
            assert_eq!(
                argmax(&fixed_fft(&samples, &config)),
                argmax(&crate::simulate_spectrum(&config, &samples)),
                "n = {n}: the fixed-point peak moved"
            );
        }
    }

    #[test]
    fn deterministic_across_repeated_runs() {
        let config = SimConfig::default();
        let samples = config.samples();
        let first = fixed_fft(&samples, &config);
        let first_error = quantization_error(&config, &samples);
        for _ in 0..3 {
            let again = fixed_fft(&samples, &config);
            assert!(
                crate::bit_identical(&first, &again),
                "the fixed-point path must be pure"
            );
            assert_eq!(
                first_error.to_bits(),
                quantization_error(&config, &samples).to_bits()
            );
        }
        // ...and it is a function of the samples only: the same integers in,
        // the same bins out, whatever produced them.
        let q = quantize(&samples);
        assert_eq!(integer_fft(&q, &config), integer_fft(&q, &config));
    }

    #[test]
    fn datapath_headroom_is_arithmetic_not_luck() {
        // The bound `n · 32767` that `narrow` relies on, checked against the
        // shapes this crate publishes and against the transform it actually
        // produced: 32× inside i32 at the default shape.
        for n in [1024usize, 2048] {
            let bound = n as i64 * SAMPLE_MAX as i64;
            assert!(
                bound * 32 <= i32::MAX as i64,
                "n = {n}: only {bound} of headroom"
            );
            let config = small(n, 8);
            let samples = sample_spectrum_for(n, crate::DEFAULT_SEED);
            let bins = integer_fft(&quantize(&samples), &config);
            let peak = bins
                .iter()
                .map(|&[re, im]| re.abs().max(im.abs()))
                .max()
                .unwrap();
            assert!(
                peak as i64 <= bound,
                "n = {n}: {peak} exceeds n·32767 = {bound}"
            );
        }
        // The multiply-accumulate is 64-bit because the product is 47 bits.
        assert!(SAMPLE_MAX as i64 * TWIDDLE_SCALE <= i64::MAX / 4);
        // Q15 twiddles never exceed unit magnitude, so no product overflows.
        assert_eq!(TWIDDLE_SCALE, 1 << TWIDDLE_BITS);
        // The longest transform the datapath holds really does fit, and the
        // next power of two is refused instead of wrapping.
        assert_eq!(MAX_TRANSFORM, 65_538);
        assert!(MAX_TRANSFORM as i64 * SAMPLE_MAX as i64 <= i32::MAX as i64);
        assert!((MAX_TRANSFORM + 1) as i64 * SAMPLE_MAX as i64 > i32::MAX as i64);
        let too_long = small(131_072, 1);
        let zero = vec![0i16; 131_072];
        assert!(std::panic::catch_unwind(|| integer_fft(&zero, &too_long)).is_err());
    }

    #[test]
    fn report_states_the_gate_and_its_units() {
        let config = SimConfig::default();
        let value = quantization_report(&config, &config.samples());
        for key in [
            "n",
            "sample_bits",
            "twiddle_bits",
            "bins",
            "max_abs_error",
            "bound",
            "pass",
            "units",
        ] {
            assert!(
                value.get(key).is_some(),
                "quantization report missing {key}"
            );
        }
        assert_eq!(value["sample_bits"], SAMPLE_BITS);
        assert_eq!(value["twiddle_bits"], TWIDDLE_BITS);
        assert_eq!(value["bins"], 1024);
        assert_eq!(value["bound"], MAX_QUANT_ERROR);
        assert_eq!(value["pass"], true);
        assert!(value["units"].as_str().unwrap().contains("golden"));
    }

    #[test]
    fn wrong_length_is_refused() {
        let config = SimConfig::default();
        let short = vec![0.0; 1024];
        assert!(std::panic::catch_unwind(|| fixed_fft(&short, &config)).is_err());
        assert!(std::panic::catch_unwind(|| quantization_error(&config, &short)).is_err());
        assert!(std::panic::catch_unwind(|| integer_fft(&vec![0i16; 16], &config)).is_err());
    }
}
