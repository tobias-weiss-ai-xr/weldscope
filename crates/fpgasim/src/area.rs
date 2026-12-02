//! # Area / resource model — a calibrated *estimate*, not a synthesis result
//!
//! [`crate::simulate`] answers *"is the mesh fast enough?"*; this module
//! answers *"how big is it?"* — and answers it the only honest way available
//! to a repository with no FPGA toolchain: **by counting what can be counted
//! exactly, and by fitting what cannot to someone else's published synthesis
//! rows, with an uncertainty band around the fitted part.**
//!
//! ## What is exact
//!
//! Two quantities are arithmetic, not estimates:
//!
//! * **DSP48**: `tiles * dsp_per_tile`. One butterfly is one complex
//!   multiply = 4 real multipliers, so a tile with 4 DSP48 retires one
//!   butterfly per clock and the mesh's multiplier count is the config
//!   ([`AreaEstimate::dsp`], 64 by default).
//! * **36 Kb block RAMs** ([`bram36_count`]): the mesh's whole sample memory
//!   is `n` 64-bit complex words (32-bit real + 32-bit imaginary — 16-bit
//!   fixed-point data with guard bits, as the design doc's §8.4 quantization
//!   plan assumes) plus the `n/2` 64-bit complex bins of the R2C output that
//!   `crates/core` consumes, i.e. `64*n + 64*(n/2)` bits, rounded up to whole
//!   36 864-bit blocks. That is **6** for the default 2048-point mesh.
//!
//! ## What is fitted, and against what
//!
//! LUT and flip-flop counts are *estimated* from the two published
//! out-of-context synthesis rows of AMD's FFT v9.1 LogiCORE IP
//! (PG109, pipelined streaming I/O, fixed point; see [`CALIBRATION`]):
//!
//! | n | LUT | FF | DSP48 | BRAM |
//! |---|-----|----|-------|------|
//! | 1024 | 3329 | 5690 | 32 | 8 × 18 Kb |
//! | 8192 | 5009 | 9510 | 50 | 1 × 36 Kb + 67 × 18 Kb |
//!
//! The two rows span an 8× length range, and their LUT-per-DSP and FF-per-DSP
//! ratios move very little (104.0 → 100.2 LUT/DSP, 177.8 → 190.2 FF/DSP): in
//! a pipelined streaming FFT, **logic tracks the multiplier count and the
//! length is paid in block RAM**, not in LUT. That is the physical content of
//! the fit below.
//!
//! The model therefore has exactly the two regressors the mesh exposes:
//!
//! * **replication** — `dsp = tiles * dsp_per_tile`, the mesh's multiplier
//!   count (published rows are single engines, ours replicates the datapath
//!   across tiles);
//! * **length** — `log2(n)`, entering through a two-point linear fit of
//!   LUT/DSP and FF/DSP, computed at run time from [`CALIBRATION`] so the
//!   constants are never transcribed by hand:
//!
//! ```text
//! lut(n, tiles) = dsp * (116.869 - 1.284 * log2(n))    // LUT per DSP48
//! ff (n, tiles) = dsp * (136.521 + 4.129 * log2(n))    // FF  per DSP48
//! ```
//!
//! **2048 is held out.** Only the 1024 and 8192 rows are fitted; the default
//! 2048-point mesh is a *prediction* at `log2(n) = 11`, one third of the way
//! along the calibrated span, and the 16-tile replication is an
//! *extrapolation* — no published row describes a multi-engine mesh.
//!
//! ## The band
//!
//! Because a two-point fit has zero residual by construction, the band is
//! derived from what the two rows actually disagree about — the spread of
//! their per-DSP ratios (±1.9 % LUT, ±3.4 % FF around the mean) — and then
//! widened for direction of prediction:
//!
//! * **±10 %** when the configuration sits inside the calibrated box
//!   (1024 ≤ n ≤ 8192 *and* a single engine, `tiles == 1`) — about three
//!   times the observed per-DSP spread;
//! * **±20 %** otherwise, i.e. for every replicated mesh (the default) and
//!   for lengths outside 1024…8192. [`BAND_MAX_FRACTION`] is the hard
//!   ceiling of the contract: no reported band is ever wider than ±20 %.
//!
//! ## What this is not
//!
//! Nothing here was synthesized, placed or routed. The mesh's tile-to-tile
//! network, work-stealing queues, crossbar muxes and clock gating are **not**
//! in the model — the FFT IP rows contain no such structure, so no honest
//! number exists for it (this is the same stance the timing model takes when
//! it charges cross-tile reads no extra clock). The BRAM column of the
//! published rows is *not* used either: the IP keeps twiddle ROMs and frame
//! buffers in BRAM, our mesh counts only its sample and output stores, so the
//! BRAM figure above is our arithmetic while DSP/LUT/FF are calibrated.
//! Source: AMD, *Fast Fourier Transform LogiCORE IP Product Guide* (PG109,
//! v9.1), out-of-context resource tables,
//! <https://docs.amd.com/r/en-US/pg109-xilinx-fft>.
//!
//! ```
//! use fpgasim::SimConfig;
//! use fpgasim::area::estimate;
//!
//! let a = estimate(&SimConfig::default());
//! assert_eq!(a.dsp, 64);              // 16 tiles x 4 real multipliers
//! assert_eq!(a.bram36, 6);            // 64*2048 + 64*1024 bits, rounded up
//! assert!(a.lut > 0.0 && a.ff > 0.0); // fitted, so positive by construction
//! assert!(a.lut_band.0 < a.lut && a.lut < a.lut_band.1);
//! assert!(a.ff_band.0 < a.ff && a.ff < a.ff_band.1);
//!
//! // The model reproduces a published row exactly when the mesh is
//! // configured as that engine (one tile, the IP's multiplier count).
//! let ip = SimConfig { n: 1024, tiles: 1, dsp_per_tile: 32, ..Default::default() };
//! let a = estimate(&ip);
//! assert_eq!(a.dsp, 32);
//! assert!((a.lut - 3329.0).abs() / 3329.0 < 1e-9);
//! assert!((a.ff - 5690.0).abs() / 5690.0 < 1e-9);
//! ```

use crate::SimConfig;

// ---------------------------------------------------------------------------
// Published calibration rows
// ---------------------------------------------------------------------------

/// One row of the published out-of-context synthesis table that the LUT/FF
/// model is fitted against. Source: AMD PG109 (FFT v9.1 LogiCORE IP),
/// pipelined streaming I/O, fixed point, <https://docs.amd.com/r/en-US/pg109-xilinx-fft>.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CalibrationRow {
    /// Transform length of the synthesized core.
    pub n: usize,
    /// Look-up tables reported by out-of-context synthesis.
    pub lut: usize,
    /// Flip-flops reported by out-of-context synthesis.
    pub ff: usize,
    /// DSP48 slices reported by out-of-context synthesis.
    pub dsp: usize,
    /// 36 Kb block RAMs reported by out-of-context synthesis.
    pub bram36: usize,
    /// 18 Kb block RAMs reported by out-of-context synthesis.
    pub bram18: usize,
}

/// The two published AMD Xilinx FFT v9.1 out-of-context rows the model is
/// calibrated on: a 1024-point pipelined streaming fixed-point core
/// (3329 LUT, 5690 FF, 32 DSP, 8 × 18 Kb BRAM) and an 8192-point one
/// (5009 LUT, 9510 FF, 50 DSP, 1 × 36 Kb + 67 × 18 Kb BRAM).
///
/// 2048 — the length this repo actually runs — is deliberately absent: it is
/// the held-out prediction target, never a calibration input.
pub const CALIBRATION: [CalibrationRow; 2] = [
    CalibrationRow {
        n: 1024,
        lut: 3329,
        ff: 5690,
        dsp: 32,
        bram36: 0,
        bram18: 8,
    },
    CalibrationRow {
        n: 8192,
        lut: 5009,
        ff: 9510,
        dsp: 50,
        bram36: 1,
        bram18: 67,
    },
];

// ---------------------------------------------------------------------------
// Exact counts
// ---------------------------------------------------------------------------

/// Bits of one 36 Kb block RAM (AMD 7-series block RAM, UG473/DS180):
/// 36 864 bits, also usable as two independent 18 Kb blocks.
pub const BRAM36_BITS: usize = 36_864;

/// Bits of one word of the mesh's sample/output memory: one complex word as
/// 32-bit real + 32-bit imaginary (16-bit fixed-point data plus guard bits).
pub const WORD_BITS: usize = 64;

/// Exact 36 Kb block-RAM count of the mesh's sample and output memory:
/// `ceil((n * 64 + (n/2) * 64) bits / 36 864)`.
///
/// The mesh holds the `n`-element working array plus the `n/2` complex bins
/// of the R2C output, each as one [`WORD_BITS`]-bit word. This is our own
/// memory plan, not the published IP's BRAM column (which also puts twiddle
/// ROMs and frame buffers in BRAM); it is arithmetic, so it carries no band.
pub fn bram36_count(n: usize) -> usize {
    let bits = n * WORD_BITS + (n / 2) * WORD_BITS;
    (bits + BRAM36_BITS - 1) / BRAM36_BITS
}

// ---------------------------------------------------------------------------
// Calibrated fit
// ---------------------------------------------------------------------------

/// `log2(n)` as a float, defined for every `n` (0 and 1 map to 0) so that
/// [`estimate`] is a total function and never panics.
fn length_log2(n: usize) -> f64 {
    if n < 2 {
        0.0
    } else {
        (n as f64).log2()
    }
}

/// Two-point linear fit `y = intercept + slope * x`, solved at run time from
/// the calibration rows so no fitted constant is transcribed by hand.
fn fit(x0: f64, y0: f64, x1: f64, y1: f64) -> (f64, f64) {
    let slope = (y1 - y0) / (x1 - x0);
    (y0 - slope * x0, slope)
}

/// Fitted LUT per DSP48 as a function of `log2(n)`.
///
/// The two published rows give 3329/32 = 104.03 LUT/DSP at `n = 1024` and
/// 5009/50 = 100.18 at `n = 8192`, i.e. a slope of −1.284 per octave and an
/// intercept of 116.869. The near-flat slope is the point: logic tracks the
/// multiplier count, length is paid in block RAM.
pub fn lut_per_dsp(log2_n: f64) -> f64 {
    let (r0, r1) = (&CALIBRATION[0], &CALIBRATION[1]);
    let (intercept, slope) = fit(
        length_log2(r0.n),
        r0.lut as f64 / r0.dsp as f64,
        length_log2(r1.n),
        r1.lut as f64 / r1.dsp as f64,
    );
    intercept + slope * log2_n
}

/// Fitted FF per DSP48 as a function of `log2(n)`.
///
/// The two published rows give 5690/32 = 177.81 FF/DSP at `n = 1024` and
/// 9510/50 = 190.20 at `n = 8192`, i.e. a slope of +4.129 per octave and an
/// intercept of 136.521: pipeline registers grow with the stage count, so FF
/// rise mildly with length.
pub fn ff_per_dsp(log2_n: f64) -> f64 {
    let (r0, r1) = (&CALIBRATION[0], &CALIBRATION[1]);
    let (intercept, slope) = fit(
        length_log2(r0.n),
        r0.ff as f64 / r0.dsp as f64,
        length_log2(r1.n),
        r1.ff as f64 / r1.dsp as f64,
    );
    intercept + slope * log2_n
}

// ---------------------------------------------------------------------------
// Uncertainty band
// ---------------------------------------------------------------------------

/// Half-width of the band when the configuration sits inside the calibrated
/// box (`1024 <= n <= 8192` and a single engine, `tiles == 1`): about three
/// times the observed spread of the published per-DSP ratios (±1.9 % LUT,
/// ±3.4 % FF around their mean).
pub const BAND_INTERPOLATION_FRACTION: f64 = 0.10;

/// Half-width of the band for every other configuration — any replicated
/// mesh (`tiles > 1`, which is every mesh this repo runs) and any length
/// outside 1024…8192. This is also the contract ceiling.
pub const BAND_EXTRAPOLATION_FRACTION: f64 = 0.20;

/// Hard ceiling of the reported band: no LUT/FF band may be wider than ±20 %
/// of its point estimate.
pub const BAND_MAX_FRACTION: f64 = 0.20;

/// Half-width of the LUT/FF band for one configuration, as a fraction of the
/// point estimate. Never above [`BAND_MAX_FRACTION`].
pub fn band_fraction(config: &SimConfig) -> f64 {
    let inside_length_span =
        config.n >= CALIBRATION[0].n && config.n <= CALIBRATION[CALIBRATION.len() - 1].n;
    let single_engine = config.tiles == 1;
    if inside_length_span && single_engine {
        BAND_INTERPOLATION_FRACTION
    } else {
        BAND_EXTRAPOLATION_FRACTION
    }
}

/// `value ± fraction`, always ordered low < high.
fn band(value: f64, fraction: f64) -> (f64, f64) {
    (value * (1.0 - fraction), value * (1.0 + fraction))
}

// ---------------------------------------------------------------------------
// The estimate
// ---------------------------------------------------------------------------

/// The resource/area estimate of one mesh: two exact counts, two fitted
/// numbers and the band around them.
///
/// `dsp` and `bram36` are arithmetic (see [`estimate`]); `lut` and `ff` are
/// fitted to published FFT synthesis rows and carry a ±band. **This is an
/// estimate, not a synthesis result** — see the module documentation for what
/// is and is not modelled.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AreaEstimate {
    /// DSP48 slices: `tiles * dsp_per_tile` (64 by default). Exact.
    pub dsp: usize,
    /// 36 Kb block RAMs: `ceil((n*64 + (n/2)*64) / 36_864)` (6 by default).
    /// Exact.
    pub bram36: usize,
    /// Look-up tables, fitted to published FFT synthesis rows. Estimate.
    pub lut: f64,
    /// Flip-flops, fitted to published FFT synthesis rows. Estimate.
    pub ff: f64,
    /// `(low, high)` bracket around [`AreaEstimate::lut`].
    pub lut_band: (f64, f64),
    /// `(low, high)` bracket around [`AreaEstimate::ff`].
    pub ff_band: (f64, f64),
}

impl AreaEstimate {
    /// The JSON view of one estimate: the two exact counts, the two fitted
    /// numbers, their bands, the band fraction used, and the disclaimer that
    /// this is an estimate and not a synthesis result.
    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "kind": "estimate",
            "note": "calibrated to published AMD FFT v9.1 synthesis rows; not a synthesis result",
            "source": "AMD PG109 (FFT v9.1), out-of-context resource tables",
            "dsp": self.dsp,
            "bram36": self.bram36,
            "lut": self.lut,
            "ff": self.ff,
            "lut_band": [self.lut_band.0, self.lut_band.1],
            "ff_band": [self.ff_band.0, self.ff_band.1],
            "band_fraction": self.band_fraction(),
        })
    }

    /// [`AreaEstimate::to_json`] as a compact single-line string.
    pub fn to_json_string(&self) -> String {
        self.to_json().to_string()
    }

    /// Half-width of this estimate's band, as a fraction of the point
    /// estimate. Always ≤ [`BAND_MAX_FRACTION`] (±20 %).
    pub fn band_fraction(&self) -> f64 {
        let width = self.lut_band.1 - self.lut_band.0;
        if self.lut > 0.0 {
            (width / (2.0 * self.lut)).min(BAND_MAX_FRACTION)
        } else {
            0.0
        }
    }
}

/// Estimate the resources of one mesh: exact DSP48 and block-RAM counts plus
/// LUT/FF fitted to the published AMD FFT v9.1 synthesis rows.
///
/// The estimate is total (it never panics and never runs the mesh); only
/// `n`, `tiles` and `dsp_per_tile` of the configuration are read, so clock and
/// rate anchors cannot change an area figure. For the default 2048-point,
/// 16-tile, 4-DSP-per-tile mesh:
///
/// ```
/// use fpgasim::area::estimate;
/// let a = estimate(&fpgasim::SimConfig::default());
/// assert_eq!((a.dsp, a.bram36), (64, 6));
/// // 64 DSP48 x ~102.7 LUT/DSP and ~181.9 FF/DSP at log2(n) = 11.
/// assert!((a.lut - 6575.8).abs() < 1.0);
/// assert!((a.ff - 11644.3).abs() < 1.0);
/// ```
pub fn estimate(config: &SimConfig) -> AreaEstimate {
    let dsp = config.dsp_total();
    let bram36 = bram36_count(config.n);
    let l = length_log2(config.n);
    let lut = dsp as f64 * lut_per_dsp(l);
    let ff = dsp as f64 * ff_per_dsp(l);
    let fraction = band_fraction(config);
    let (lut_band, ff_band) = (band(lut, fraction), band(ff, fraction));
    AreaEstimate {
        dsp,
        bram36,
        lut,
        ff,
        lut_band,
        ff_band,
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn approx(actual: f64, expected: f64) {
        assert!(
            (actual - expected).abs() / expected.max(1.0) < 1e-9,
            "got {actual}, expected {expected}"
        );
    }

    // ---- the published defaults -----------------------------------------

    /// The default mesh: 64 DSP48, 6 × 36 Kb BRAM, positive fitted LUT/FF,
    /// each bracketed by its own band.
    #[test]
    fn default_estimate_is_the_published_shape() {
        let a = estimate(&SimConfig::default());
        assert_eq!(a.dsp, 64);
        assert_eq!(a.bram36, 6);
        assert!(a.lut > 0.0);
        assert!(a.ff > 0.0);
        assert!(a.ff > a.lut, "FF outnumbers LUT in every published row");
    }

    /// DSP is the exact product `tiles * dsp_per_tile`, independent of length.
    #[test]
    fn dsp_is_exact_arithmetic() {
        let c = SimConfig {
            n: 2048,
            tiles: 16,
            dsp_per_tile: 4,
            ..Default::default()
        };
        assert_eq!(estimate(&c).dsp, 64);
        let c = SimConfig {
            n: 2048,
            tiles: 32,
            dsp_per_tile: 4,
            ..Default::default()
        };
        assert_eq!(estimate(&c).dsp, 128);
        let c = SimConfig {
            n: 1024,
            tiles: 8,
            dsp_per_tile: 4,
            ..Default::default()
        };
        assert_eq!(estimate(&c).dsp, 32);
    }

    /// BRAM36 is the exact ceiling of `64*n + 64*(n/2)` bits over 36 864-bit
    /// blocks: 3 for 1024, 6 for 2048, 22 for 8192, 0 for a degenerate mesh.
    #[test]
    fn bram36_is_exact_arithmetic() {
        assert_eq!(bram36_count(1024), 3);
        assert_eq!(bram36_count(2048), 6);
        assert_eq!(bram36_count(4096), 11);
        assert_eq!(bram36_count(8192), 22);
        assert_eq!(bram36_count(0), 0);
        assert_eq!(bram36_count(1), 1);
    }

    // ---- the calibration contract ---------------------------------------

    /// The fit reproduces both published rows exactly when the mesh is
    /// configured as the published engine (one tile, the IP's multiplier
    /// count). 1024 and 8192 are the only fitted points.
    #[test]
    fn published_rows_are_reproduced_exactly() {
        for row in CALIBRATION.iter() {
            let c = SimConfig {
                n: row.n,
                tiles: 1,
                dsp_per_tile: row.dsp,
                ..Default::default()
            };
            let a = estimate(&c);
            assert_eq!(a.dsp, row.dsp);
            approx(a.lut, row.lut as f64);
            approx(a.ff, row.ff as f64);
        }
    }

    /// 2048 is held out: it is not a calibration length, so its LUT/FF is a
    /// prediction sitting strictly between the two published rows per DSP48.
    #[test]
    fn n_2048_is_held_out() {
        assert!(CALIBRATION.iter().all(|r| r.n != 2048));
        // Per DSP48, 2048 lies between the 1024 and 8192 rows: the LUT ratio
        // declines mildly, the FF ratio rises.
        let lut_mid = lut_per_dsp(11.0);
        assert!(lut_per_dsp(10.0) > lut_mid && lut_mid > lut_per_dsp(13.0));
        let ff_mid = ff_per_dsp(11.0);
        assert!(ff_per_dsp(10.0) < ff_mid && ff_mid < ff_per_dsp(13.0));
    }

    // ---- the band -------------------------------------------------------

    /// Every band is ordered, brackets its point estimate, and never exceeds
    /// the ±20 % ceiling of the contract.
    #[test]
    fn bands_bracket_the_estimate_and_stay_within_20_percent() {
        for config in [
            SimConfig::default(),
            SimConfig {
                n: 1024,
                tiles: 1,
                dsp_per_tile: 32,
                ..Default::default()
            },
            SimConfig {
                n: 8192,
                tiles: 1,
                dsp_per_tile: 50,
                ..Default::default()
            },
            SimConfig {
                n: 4096,
                tiles: 32,
                dsp_per_tile: 8,
                ..Default::default()
            },
            SimConfig {
                n: 256,
                tiles: 1,
                dsp_per_tile: 4,
                ..Default::default()
            },
        ] {
            let a = estimate(&config);
            assert!(
                a.lut_band.0 < a.lut_band.1,
                "lut band unordered: {:?}",
                a.lut_band
            );
            assert!(
                a.ff_band.0 < a.ff_band.1,
                "ff band unordered: {:?}",
                a.ff_band
            );
            assert!(a.lut_band.0 < a.lut && a.lut < a.lut_band.1);
            assert!(a.ff_band.0 < a.ff && a.ff < a.ff_band.1);
            assert!(a.band_fraction() <= BAND_MAX_FRACTION + 1e-12);
            assert!(band_fraction(&config) <= BAND_MAX_FRACTION);
        }
    }

    /// Band ordering by prediction direction: the replicated default mesh is
    /// an extrapolation, so its band (±20 %) is wider than the ±10 % of a
    /// single engine inside the calibrated length span.
    #[test]
    fn extrapolated_bands_are_wider_than_calibrated_ones() {
        let calibrated = SimConfig {
            n: 1024,
            tiles: 1,
            dsp_per_tile: 32,
            ..Default::default()
        };
        let extrapolated = SimConfig::default();
        assert_eq!(band_fraction(&calibrated), 0.10);
        assert_eq!(band_fraction(&extrapolated), 0.20);
        let (c, e) = (estimate(&calibrated), estimate(&extrapolated));
        assert!(e.band_fraction() > c.band_fraction());
        // ...and the length span alone does not widen it: 2048 with one tile
        // still interpolates.
        assert_eq!(
            band_fraction(&SimConfig {
                tiles: 1,
                ..Default::default()
            }),
            0.10
        );
        // Leaving the span in either direction does.
        assert_eq!(
            band_fraction(&SimConfig {
                n: 512,
                tiles: 1,
                ..Default::default()
            }),
            0.20
        );
        assert_eq!(
            band_fraction(&SimConfig {
                n: 16384,
                tiles: 1,
                ..Default::default()
            }),
            0.20
        );
    }

    // ---- scaling --------------------------------------------------------

    /// Replication scales monotonically: more tiles (or more multipliers per
    /// tile) means more DSP48, more LUT, more FF, never less.
    #[test]
    fn scaling_is_monotonic_in_replication() {
        let mut prev = estimate(&SimConfig {
            n: 2048,
            tiles: 1,
            ..Default::default()
        });
        for tiles in [2usize, 4, 8, 16, 32, 64] {
            let c = SimConfig {
                n: 2048,
                tiles,
                ..Default::default()
            };
            let a = estimate(&c);
            assert!(a.dsp > prev.dsp);
            assert!(a.lut > prev.lut, "lut fell at tiles = {tiles}");
            assert!(a.ff > prev.ff, "ff fell at tiles = {tiles}");
            assert_eq!(a.bram36, prev.bram36, "sample memory does not replicate");
            prev = a;
        }
        // More multipliers per tile is the same replication knob.
        let four = estimate(&SimConfig {
            n: 2048,
            tiles: 16,
            dsp_per_tile: 4,
            ..Default::default()
        });
        let eight = estimate(&SimConfig {
            n: 2048,
            tiles: 16,
            dsp_per_tile: 8,
            ..Default::default()
        });
        assert!(eight.dsp > four.dsp && eight.lut > four.lut && eight.ff > four.ff);
    }

    /// Length scales monotonically where the model says it should: block RAM
    /// grows linearly with `n`, FF grow with the stage count, and LUT stay
    /// within a few percent (published: 104.0 → 100.2 LUT/DSP over an 8×
    /// length range — length is paid in BRAM, not LUT).
    #[test]
    fn scaling_with_length_matches_the_published_trend() {
        let mut prev = estimate(&SimConfig {
            n: 1024,
            tiles: 16,
            ..Default::default()
        });
        for n in [2048usize, 4096, 8192, 16384] {
            let a = estimate(&SimConfig {
                n,
                tiles: 16,
                ..Default::default()
            });
            assert!(a.bram36 > prev.bram36, "bram36 fell at n = {n}");
            assert!(a.ff > prev.ff, "ff fell at n = {n}");
            let lut_drift = (a.lut - prev.lut).abs() / prev.lut;
            assert!(
                lut_drift < 0.05,
                "lut moved {lut_drift:.1} per octave at n = {n}"
            );
            prev = a;
        }
        // The published per-DSP ratios bracket every prediction.
        for l in 8..=14 {
            assert!(lut_per_dsp(l as f64) > 0.0);
            assert!(ff_per_dsp(l as f64) > 0.0);
        }
    }

    // ---- honesty --------------------------------------------------------

    /// The estimate is a total function: it never runs the mesh, never panics
    /// and never depends on the clock or the rate anchors.
    #[test]
    fn estimate_is_total_and_shape_only() {
        let base = estimate(&SimConfig::default());
        let re_clocked = estimate(&SimConfig {
            clock_hz: 1.0,
            rates_hz: vec![1.0],
            schedule_variants: 1,
            ..Default::default()
        });
        assert_eq!(base, re_clocked);
        // Degenerate shapes produce degenerate, not negative, numbers.
        let empty = estimate(&SimConfig {
            n: 0,
            tiles: 0,
            dsp_per_tile: 0,
            ..Default::default()
        });
        assert_eq!((empty.dsp, empty.bram36), (0, 0));
        assert_eq!(empty.lut, 0.0);
        assert_eq!(empty.ff, 0.0);
    }

    /// The JSON view carries the exact counts, the fitted numbers, the bands
    /// and the "estimate, not synthesis" disclaimer.
    #[test]
    fn json_view_is_self_describing() {
        let value = estimate(&SimConfig::default()).to_json();
        let object = value
            .as_object()
            .expect("the area estimate must be a JSON object");
        for key in [
            "dsp",
            "bram36",
            "lut",
            "ff",
            "lut_band",
            "ff_band",
            "band_fraction",
        ] {
            assert!(object.contains_key(key), "area JSON missing {key}");
        }
        assert_eq!(object["dsp"], serde_json::json!(64));
        assert!((object["band_fraction"].as_f64().unwrap() - 0.2).abs() < 1e-9);
        assert_eq!(object["bram36"], serde_json::json!(6));
        let text = value.to_string();
        assert!(text.contains("not a synthesis result"));
    }
}
