//! # Uncertainty bands — outputs as intervals, not false point estimates
//!
//! Every other module of this crate answers a question with a *number*: 715
//! clocks, 2.86 µs, 350 631 A-scans/s, 6576 LUT. Those numbers are honest
//! about what they are — counted inside a model, not measured on silicon — but
//! a single number is still a **false point estimate** the moment a reader
//! asks "and if the clock is not exactly 250 MHz?". This module exists to
//! answer that question before it is asked: it turns the crate's point outputs
//! into **bands**, and every band is anchored on something the repository
//! already cites.
//!
//! ```text
//! clock           250 MHz ……………………… 600 MHz      (modelled clock → engineering limit)
//! latency         1.19 µs ……………………… 2.86 µs      (the SAME 715 clocks, divided by both)
//! rate            250 kHz ……………………… 312 kHz      (coaxial OCT preset → Webster 2014 ICI)
//! effective rate   81 kHz ……………………… 312 kHz      (Fleming 2023 → Webster 2014)
//! ```
//!
//! ## The four bands, and where each end comes from
//!
//! | band | low end | high end | unit |
//! |---|---|---|---|
//! | [`UncertaintyReport::clock_band`] | [`CLOCK_LOW_HZ`] = 250 MHz, the modelled clock ([`crate::CLOCK_HZ`]) | [`CLOCK_HIGH_HZ`] = 600 MHz, the DSP-heavy timing-closure limit of `scripts/fpga_feasibility.py` | Hz |
//! | [`UncertaintyReport::latency_band`] | the A-scan latency **at the high clock** | the A-scan latency **at the low clock** | µs |
//! | [`UncertaintyReport::rate_band`] | [`RATE_LOW_HZ`] = 250 kHz, the coaxial-OCT preset ([`crate::RATE_PRESET_HZ`]) | [`RATE_HIGH_HZ`] = 312 kHz, Webster et al. 2014 ([`crate::RATE_ICI_HZ`]) | Hz |
//! | [`UncertaintyReport::effective_rate_band`] | [`EFFECTIVE_RATE_LOW_HZ`] = 81 kHz, Fleming et al. 2023 | [`EFFECTIVE_RATE_HIGH_HZ`] = 312 kHz, Webster et al. 2014 | Hz |
//!
//! Three of the four are **spans of the world** — the clock a fabric might
//! close at, the rate a sensor might demand, the rate a loop might actually
//! get. The fourth is derived: the mesh **counts clocks**, and a clock count is
//! a property of the task graph and the placement, not of the clock. So the
//! latency band is not a guess about the mesh, it is the *same* 715 clocks
//! divided by both ends of the clock band ([`latency_us`]) — the model's one
//! genuine timing uncertainty propagated instead of hidden.
//!
//! ## Why the ends are what they are
//!
//! * **250 MHz** is the clock the whole crate models ([`crate::CLOCK_HZ`]);
//!   §10 of the design doc reports every timing figure at it. It is the
//!   conservative end: a slower fabric would fail the 312 kHz anchor (§10.3
//!   shows a 1017-clock placement already does).
//! * **600 MHz** is the `CLOCK_MAX` of `scripts/fpga_feasibility.py` — a
//!   *stated engineering limit* for a DSP-heavy mid-range design, not a
//!   measurement and not a datasheet row. It sits deliberately above the
//!   550 MHz DSP48E1 figure of AMD DS197/DS180 (design doc §9.3): a DSP48
//!   slice toggling at 550 MHz says nothing about whether *this* mesh closes
//!   timing at 600 MHz, and no number in this crate claims it does. The band
//!   says "anywhere in this range", not "we reach the top of it".
//! * **250 kHz / 312 kHz** are the two anchors the crate already reports
//!   against (`config/presets/coaxial-oct-250khz.json`, and Webster et al.
//!   2014, doi:10.1364/ol.39.006217 — 312 kHz inline coherent imaging).
//! * **81 kHz** is the honest correction on the *effective* rate: Fleming,
//!   Clark, Fan et al. 2023 (doi:10.1016/j.addma.2023.103798) ran inline
//!   coherent imaging at a **280 kHz nominal** rate and report **71 % "dark"
//!   A-lines**, i.e. **81 kHz effective** (66–97 kHz over 1 ms windows). A
//!   control loop that budgets 312 kHz of *decisions* is budgeting A-lines it
//!   will not get; one that budgets 81 kHz is budgeting the worst published
//!   case. Note what the band's low end is *not*: it is the published **mean**
//!   effective rate, so a 1 ms window can dip to 66 kHz, below the band. The
//!   per-window spread is a second-order widening this module does not fake;
//!   a caller whose own dark-line count says 66 kHz passes it in, and
//!   [`bands`] widens the band to hold it (see "Bracketing" below).
//!
//! ## What a band is *not*
//!
//! * **It is not a confidence interval.** No distribution, no variance and no
//!   sample size stands behind these ends: they are *anchors*, i.e. the
//!   furthest-apart defensible points, chosen so that no plausible operating
//!   point falls outside. Nothing in between is more likely than the ends.
//! * **It is not a measurement.** The clock band is an engineering envelope,
//!   the rate bands are literature anchors, and the latency band is a model
//!   output divided by an envelope. Nothing was synthesized, placed, routed,
//!   timed or measured (see §10 of the design doc for what the mesh is).
//! * **It is not statistical error.** §12's area band widens a *fit* by the
//!   spread of its calibration rows; this module instead brackets a *point* by
//!   the range of its inputs. Two different kinds of honesty, both needed.
//!
//! ## The contract a caller can check
//!
//! * **Ordered**: `low <= high` for every band, always — [`Band::new`] sorts
//!   its ends and collapses a non-finite end to `0.0`, so no input can produce
//!   an inverted band.
//! * **Bracketing**: each band *contains* the point value it brackets — the
//!   configured clock, the configured rate anchors, the caller's effective
//!   rate, and the latency at the configured clock. A band is widened to
//!   include a point that falls outside the anchors ([`Band::including`]),
//!   because an interval that excluded its own point estimate would be the
//!   false precision this module removes.
//! * **Deterministic**: [`bands`] runs the mesh on the crate's fixed stimulus
//!   under [`crate::BASELINE_VARIANT`], so the same [`SimConfig`] gives the
//!   same bands every time, bit for bit.
//!
//! ```
//! use fpgasim::SimConfig;
//! use fpgasim::uncertainty::{bands, EFFECTIVE_RATE_LOW_HZ, CLOCK_LOW_HZ, CLOCK_HIGH_HZ};
//!
//! let u = bands(&SimConfig::default(), EFFECTIVE_RATE_LOW_HZ);
//! // The clock band is the published envelope, and contains the modelled clock.
//! assert_eq!((u.clock_band.low, u.clock_band.high), (CLOCK_LOW_HZ, CLOCK_HIGH_HZ));
//! assert!(u.clock_band.contains(250.0e6));
//! // The latency band is 715 clocks divided by both ends of the clock band.
//! assert!((u.latency_band.high - 2.86).abs() < 1e-9);
//! assert!((u.latency_band.low - 1.1917).abs() < 1e-4);
//! // The rate bands are the literature anchors: 250…312 kHz nominal,
//! // 81…312 kHz effective (Fleming 2023 → Webster 2014).
//! assert_eq!((u.rate_band.low, u.rate_band.high), (250_000.0, 312_000.0));
//! assert_eq!((u.effective_rate_band.low, u.effective_rate_band.high), (81_000.0, 312_000.0));
//! // Every band is ordered, and contains its own point value.
//! assert!(u.is_ordered());
//! ```

use crate::{run_mesh, SimConfig, BASELINE_VARIANT, CLOCK_HZ, RATE_ICI_HZ, RATE_PRESET_HZ};

// ---------------------------------------------------------------------------
// The anchors
// ---------------------------------------------------------------------------

/// Low end of the clock band: **250 MHz**, the clock this crate models
/// ([`CLOCK_HZ`]) and the clock every §10 timing figure is reported at. It is
/// the conservative end of the envelope — a slower fabric fails the 312 kHz
/// anchor (§10.3 of the design doc).
pub const CLOCK_LOW_HZ: f64 = CLOCK_HZ;

/// High end of the clock band: **600 MHz**, the `CLOCK_MAX` of
/// `scripts/fpga_feasibility.py` — a *stated engineering limit* for a DSP-heavy
/// mid-range design. Deliberately above the 550 MHz DSP48E1 figure of AMD
/// DS197/DS180 (design doc §9.3): it is headroom, not a timing-closure claim.
pub const CLOCK_HIGH_HZ: f64 = 600.0e6;

/// Low end of the rate band: **250 kHz**, the coaxial-OCT weld-depth preset
/// (`config/presets/coaxial-oct-250khz.json`, a 4 µs frame), whose
/// product-class figures `docs/literature.md` quotes.
pub const RATE_LOW_HZ: f64 = RATE_PRESET_HZ;

/// High end of the rate band: **312 kHz**, the inline coherent imaging line
/// rate of Webster et al. 2014 (doi:10.1364/ol.39.006217) — 3.2 µs per A-scan,
/// the fastest rate this repository anchors.
pub const RATE_HIGH_HZ: f64 = RATE_ICI_HZ;

/// Low end of the effective-rate band: **81 kHz**. Fleming, Clark, Fan et al.
/// 2023 (doi:10.1016/j.addma.2023.103798) ran ICI at a 280 kHz *nominal* rate
/// and report 71 % "dark" A-lines, i.e. 81 kHz *effective* (66–97 kHz over
/// 1 ms windows). This is the rate a control loop actually gets.
pub const EFFECTIVE_RATE_LOW_HZ: f64 = 81_000.0;

/// High end of the effective-rate band: **312 kHz**, Webster et al. 2014
/// (doi:10.1364/ol.39.006217). The upper bound of the effective rate is the
/// nominal line rate itself — the no-dark-A-line case — so the same anchor
/// closes both rate bands.
pub const EFFECTIVE_RATE_HIGH_HZ: f64 = RATE_ICI_HZ;

/// Label of [`CLOCK_LOW_HZ`]: where the number comes from.
pub const CLOCK_LOW_LABEL: &str = "modelled clock (fpgasim::CLOCK_HZ), 250 MHz";

/// Label of [`CLOCK_HIGH_HZ`]: an engineering limit, not a datasheet row.
pub const CLOCK_HIGH_LABEL: &str =
    "engineering timing-closure limit (scripts/fpga_feasibility.py CLOCK_MAX), 600 MHz; \
     above the 550 MHz DSP48E1 figure of AMD DS197/DS180, i.e. headroom, not a claim";

/// Label of [`RATE_LOW_HZ`].
pub const RATE_LOW_LABEL: &str =
    "coaxial-OCT 250 kHz preset (config/presets/coaxial-oct-250khz.json, 4 us frame); \
     product-class figures quoted in docs/literature.md";

/// Label of [`RATE_HIGH_HZ`].
pub const RATE_HIGH_LABEL: &str =
    "Webster et al. 2014, doi:10.1364/ol.39.006217: 312 kHz inline coherent imaging line rate";

/// Label of [`EFFECTIVE_RATE_LOW_HZ`] — a measured *effective* rate.
pub const EFFECTIVE_RATE_LOW_LABEL: &str =
    "Fleming, Clark, Fan et al. 2023, doi:10.1016/j.addma.2023.103798: 280 kHz nominal ICI \
     with 71% dark A-lines -> 81 kHz effective (66-97 kHz over 1 ms windows)";

/// Label of [`EFFECTIVE_RATE_HIGH_HZ`] — a *nominal* line rate, i.e. the
/// no-dark-A-line bound of the effective rate.
pub const EFFECTIVE_RATE_HIGH_LABEL: &str =
    "Webster et al. 2014, doi:10.1364/ol.39.006217: 312 kHz nominal line rate, \
     i.e. the no-dark-A-line upper bound of the effective rate";

/// The disclaimer every band carries into JSON: these are intervals over a
/// model, anchored on literature and on stated engineering limits.
pub const MODEL_NOTE: &str = "bands over a simulated mesh and on literature anchors; \
                              not silicon, not a synthesis result, not a measurement, \
                              and not a confidence interval";

// ---------------------------------------------------------------------------
// Band
// ---------------------------------------------------------------------------

/// A closed interval `[low, high]` — the unit is whatever the owning field
/// says it is (Hz for the three rate/clock bands, µs for the latency band).
///
/// The invariant is [`Band::is_ordered`]: `low <= high`, always, for every
/// input. [`Band::new`] enforces it by sorting its ends and collapsing a
/// non-finite end to `0.0`, so a NaN from a caller can never produce an
/// inverted band.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Band {
    /// Lower end of the interval, inclusive.
    pub low: f64,
    /// Upper end of the interval, inclusive.
    pub high: f64,
}

impl Band {
    /// The degenerate band `[0, 0]`: what an unusable input collapses to.
    pub const ZERO: Band = Band {
        low: 0.0,
        high: 0.0,
    };

    /// `[min(low, high), max(low, high)]` — ordered, whatever the input.
    ///
    /// A non-finite end becomes `0.0`, so `Band::new(NAN, 3.0)` is `[0, 3]`
    /// and never an inverted or unordered interval.
    pub fn new(low: f64, high: f64) -> Self {
        let (low, high) = (finite_or_zero(low), finite_or_zero(high));
        if low <= high {
            Self { low, high }
        } else {
            Self {
                low: high,
                high: low,
            }
        }
    }

    /// The band widened (never narrowed) to also contain `value`.
    ///
    /// A non-finite `value` is ignored: there is nothing to bracket.
    pub fn including(mut self, value: f64) -> Self {
        if value.is_finite() {
            self.low = self.low.min(value);
            self.high = self.high.max(value);
        }
        self
    }

    /// The band widened to contain every finite value of `values`.
    pub fn including_all(self, values: impl IntoIterator<Item = f64>) -> Self {
        values.into_iter().fold(self, Self::including)
    }

    /// `low <= high`. True for every band this module produces.
    pub fn is_ordered(&self) -> bool {
        self.low <= self.high
    }

    /// Whether `value` lies inside the closed interval. A non-finite value
    /// never does.
    pub fn contains(&self, value: f64) -> bool {
        value.is_finite() && self.low <= value && value <= self.high
    }

    /// `high - low`, i.e. how much uncertainty the band carries.
    pub fn width(&self) -> f64 {
        self.high - self.low
    }

    /// `true` when the band is a real interval and not a collapsed point.
    pub fn is_degenerate(&self) -> bool {
        self.low == self.high
    }

    /// `[low, high]` as a JSON array of two numbers.
    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!([self.low, self.high])
    }
}

/// A non-finite number cannot be ordered, so it collapses to `0.0` — the only
/// value that keeps every band inverted-free without inventing a magnitude.
fn finite_or_zero(value: f64) -> f64 {
    if value.is_finite() {
        value
    } else {
        0.0
    }
}

// ---------------------------------------------------------------------------
// The derived quantity: latency at a clock
// ---------------------------------------------------------------------------

/// Clocks of one isolated A-scan on the configured mesh: first sample
/// available at clock 0 → last bin written.
///
/// This is the same measurement [`crate::simulate`] reports as
/// [`crate::SimReport::latency_clocks`] (715 on the default mesh), taken the
/// same way: one mesh run of the crate's fixed stimulus under
/// [`BASELINE_VARIANT`]. It is a property of the task graph and the placement,
/// **not of the clock** — [`run_mesh`] never reads
/// [`SimConfig::clock_hz`] — which is why one run is enough to state the
/// latency at every clock in the band.
///
/// Panics if [`SimConfig::validate`] rejects the configuration.
pub fn latency_clocks(config: &SimConfig) -> u64 {
    let samples = config.samples();
    run_mesh(config, std::slice::from_ref(&samples), BASELINE_VARIANT).clocks
}

/// `latency_clocks` at `clock_hz`, in **microseconds** — the unit
/// [`crate::RateRow::latency_us`] and the design doc's §10 tables use.
///
/// A non-positive or non-finite clock has no finite latency, so it yields
/// [`f64::INFINITY`] rather than a plausible-looking number.
pub fn latency_us(latency_clocks: u64, clock_hz: f64) -> f64 {
    if clock_hz.is_finite() && clock_hz > 0.0 {
        latency_clocks as f64 / clock_hz * 1.0e6
    } else {
        f64::INFINITY
    }
}

// ---------------------------------------------------------------------------
// The report
// ---------------------------------------------------------------------------

/// The four uncertainty bands of one [`SimConfig`]: what the crate's point
/// outputs become once the clock, the rate and the effective rate are treated
/// as ranges instead of as facts.
///
/// Every band is ordered ([`UncertaintyReport::is_ordered`]) and contains the
/// point value it brackets; the unit of each field is stated on the field.
/// **Anchors on literature and on stated engineering limits, not a
/// measurement, a synthesis result or a confidence interval.**
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UncertaintyReport {
    /// Plausible fabric clock for this design, in **Hz**: 250 MHz (the
    /// modelled clock) to 600 MHz (the engineering limit), widened if the
    /// configured clock lies outside.
    pub clock_band: Band,
    /// Latency of one isolated A-scan, in **microseconds**: the same clock
    /// count recomputed at both ends of [`clock_band`](Self::clock_band), so
    /// `low` is the latency at the *fast* clock and `high` at the slow one.
    pub latency_band: Band,
    /// A-scan rates the design may be asked to sustain, in **Hz**: 250 kHz
    /// (coaxial OCT preset) to 312 kHz (Webster et al. 2014), widened by the
    /// configuration's own rate anchors.
    pub rate_band: Band,
    /// A-scan rates the loop may actually *get*, in **Hz**: 81 kHz (Fleming et
    /// al. 2023, 71 % dark A-lines at a 280 kHz nominal rate) to 312 kHz
    /// (Webster et al. 2014, the no-dark-A-line bound), widened by the
    /// caller's own effective-rate estimate.
    pub effective_rate_band: Band,
}

impl UncertaintyReport {
    /// `low <= high` for all four bands — the module's one hard invariant.
    pub fn is_ordered(&self) -> bool {
        self.clock_band.is_ordered()
            && self.latency_band.is_ordered()
            && self.rate_band.is_ordered()
            && self.effective_rate_band.is_ordered()
    }

    /// Check the invariant, with the offending band named: every band ordered
    /// and non-negative (all four are per-second or microsecond quantities).
    /// `Ok` for every report [`bands`] can produce.
    pub fn check(&self) -> Result<(), String> {
        for (name, band) in self.bands() {
            if !band.is_ordered() {
                return Err(format!(
                    "{name} is inverted: low {} > high {}",
                    band.low, band.high
                ));
            }
            if !(band.low >= 0.0 && band.high >= 0.0) {
                return Err(format!(
                    "{name} has a negative end: {}..{}",
                    band.low, band.high
                ));
            }
        }
        Ok(())
    }

    /// The four bands with their names, in report order.
    pub fn bands(&self) -> [(&'static str, Band); 4] {
        [
            ("clock_band", self.clock_band),
            ("latency_band", self.latency_band),
            ("rate_band", self.rate_band),
            ("effective_rate_band", self.effective_rate_band),
        ]
    }

    /// The JSON view: every band as `[low, high]`, each with its unit, its two
    /// anchor labels and the model disclaimer — so nothing downstream can
    /// mistake an interval for a measurement, or a nominal rate for an
    /// effective one.
    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "kind": "bands",
            "note": MODEL_NOTE,
            "clock_band": self.clock_band.to_json(),
            "clock_band_units": "Hz",
            "clock_band_anchors": [CLOCK_LOW_LABEL, CLOCK_HIGH_LABEL],
            "latency_band": self.latency_band.to_json(),
            "latency_band_units": "us",
            "rate_band": self.rate_band.to_json(),
            "rate_band_units": "Hz",
            "rate_band_anchors": [RATE_LOW_LABEL, RATE_HIGH_LABEL],
            "effective_rate_band": self.effective_rate_band.to_json(),
            "effective_rate_band_units": "Hz",
            "effective_rate_band_anchors": [
                EFFECTIVE_RATE_LOW_LABEL,
                EFFECTIVE_RATE_HIGH_LABEL,
            ],
        })
    }

    /// [`UncertaintyReport::to_json`] as a compact single-line string.
    pub fn to_json_string(&self) -> String {
        self.to_json().to_string()
    }
}

/// The four uncertainty bands of `config`, given the caller's point estimate
/// of the **effective** A-scan rate.
///
/// * `clock_band` is the 250 MHz … 600 MHz envelope, widened to contain
///   `config.clock_hz`.
/// * `latency_band` is one mesh measurement — [`latency_clocks`], the same
///   715 clocks [`crate::simulate`] reports — **recomputed at both ends** of
///   the clock band ([`latency_us`]). The clock count does not depend on the
///   clock, so the band is propagation of the clock uncertainty and not a
///   second simulation.
/// * `rate_band` is 250 kHz … 312 kHz, widened by `config.rates_hz`.
/// * `effective_rate_band` is 81 kHz (Fleming et al. 2023) … 312 kHz
///   (Webster et al. 2014), widened by `effective_rate_hz` — the literature
///   anchors, so a caller's own dark-line count can only widen the interval,
///   never replace it.
///
/// `effective_rate_hz` is the caller's *point estimate* of the effective rate
/// (the nominal rate times the fraction of A-lines that were not dark). A
/// non-positive or non-finite value carries no information and is ignored
/// rather than trusted.
///
/// Deterministic: the mesh runs on the crate's fixed stimulus under
/// [`BASELINE_VARIANT`], so the same configuration gives bit-identical bands.
/// Panics if [`SimConfig::validate`] rejects the configuration.
pub fn bands(config: &SimConfig, effective_rate_hz: f64) -> UncertaintyReport {
    // 1. The clock envelope, always containing the configured clock.
    let clock_band = Band::new(CLOCK_LOW_HZ, CLOCK_HIGH_HZ).including(config.clock_hz);

    // 2. The same clock count at both ends of that envelope: the low end of
    //    the latency band is the fast clock, the high end the slow one.
    let clocks = latency_clocks(config);
    let latency_band = Band::new(
        latency_us(clocks, clock_band.low),
        latency_us(clocks, clock_band.high),
    );

    // 3. The demand side: nominal rates, then effective rates.
    let rate_band =
        Band::new(RATE_LOW_HZ, RATE_HIGH_HZ).including_all(config.rates_hz.iter().copied());
    let effective_rate_band =
        Band::new(EFFECTIVE_RATE_LOW_HZ, EFFECTIVE_RATE_HIGH_HZ).including(effective_rate_hz);

    UncertaintyReport {
        clock_band,
        latency_band,
        rate_band,
        effective_rate_band,
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{simulate, SimReport};

    fn default_bands() -> UncertaintyReport {
        bands(&SimConfig::default(), EFFECTIVE_RATE_LOW_HZ)
    }

    // ---- the required contract ------------------------------------------

    /// `low <= high` for every band, on the default mesh and on three other
    /// shapes and effective rates — including deliberately silly inputs.
    #[test]
    fn every_band_is_ordered() {
        let shapes = [
            (SimConfig::default(), 81_000.0),
            (
                SimConfig {
                    n: 1024,
                    tiles: 8,
                    ..Default::default()
                },
                312_000.0,
            ),
            (
                SimConfig {
                    n: 512,
                    tiles: 4,
                    ..Default::default()
                },
                0.0,
            ),
            (SimConfig::default(), 500_000.0),
            (
                SimConfig {
                    clock_hz: 125.0e6,
                    ..Default::default()
                },
                f64::NAN,
            ),
            (
                SimConfig {
                    clock_hz: 700.0e6,
                    ..Default::default()
                },
                f64::INFINITY,
            ),
        ];
        for (config, effective) in shapes {
            let u = bands(&config, effective);
            assert!(
                u.is_ordered(),
                "inverted band for {config:?} at {effective}"
            );
            u.check()
                .unwrap_or_else(|e| panic!("{e} for {config:?} at {effective}"));
            for (name, band) in u.bands() {
                assert!(
                    band.low >= 0.0 && band.high >= 0.0,
                    "{name} has a negative end"
                );
                assert!(
                    band.contains(band.low) && band.contains(band.high),
                    "{name} does not contain its own ends"
                );
            }
        }
    }

    /// The default bands contain the crate's published point values: the
    /// modelled clock, the reported 2.86 µs latency, both rate anchors and the
    /// effective rate the caller passed in.
    #[test]
    fn default_bands_include_the_point_values() {
        let config = SimConfig::default();
        let point = simulate(&config);
        let u = bands(&config, EFFECTIVE_RATE_LOW_HZ);

        // Clock: 250 MHz is the modelled clock and the band's low end.
        assert!(u.clock_band.contains(config.clock_hz));
        assert_eq!(u.clock_band.low, config.clock_hz);

        // Latency: the point estimate at 250 MHz is the band's high end, and it
        // is exactly what `simulate` reports in its rate rows.
        assert!(u.latency_band.contains(point.rates[0].latency_us));
        assert_eq!(u.latency_band.high, point.rates[0].latency_us);
        assert!(
            (u.latency_band.high - 2.86).abs() < 1e-9,
            "{:?}",
            u.latency_band
        );

        // Rates: both configured anchors, and the effective rate passed in.
        for rate in &config.rates_hz {
            assert!(u.rate_band.contains(*rate), "rate band misses {rate}");
        }
        assert!(u.effective_rate_band.contains(EFFECTIVE_RATE_LOW_HZ));
        assert!(u.effective_rate_band.contains(EFFECTIVE_RATE_HIGH_HZ));
    }

    /// The effective-rate band *is* the literature span: 81 kHz (Fleming et
    /// al. 2023) to 312 kHz (Webster et al. 2014), and it contains both.
    #[test]
    fn effective_rate_band_is_the_literature_span() {
        let u = default_bands();
        assert_eq!(u.effective_rate_band.low, 81_000.0);
        assert_eq!(u.effective_rate_band.high, 312_000.0);
        assert!(u.effective_rate_band.contains(81_000.0));
        assert!(u.effective_rate_band.contains(312_000.0));
        // The nominal rate band sits inside the effective one's upper half.
        assert_eq!(u.rate_band.low, 250_000.0);
        assert_eq!(u.rate_band.high, 312_000.0);
        // The literature's own spread (66-97 kHz over 1 ms windows) brackets
        // the 81 kHz mean: the upper figure is inside the band, the lower one
        // is *below* it. The band's low end is the published mean effective
        // rate, not the worst 1 ms window — stated rather than widened.
        assert!(u.effective_rate_band.contains(97_000.0));
        assert!(!u.effective_rate_band.contains(66_000.0));
    }

    /// The same configuration gives the same bands, bit for bit.
    #[test]
    fn bands_are_deterministic() {
        let config = SimConfig::default();
        let a = bands(&config, 81_000.0);
        let b = bands(&config, 81_000.0);
        assert_eq!(a, b);
        assert_eq!(a.to_json_string(), b.to_json_string());
        for (name, x) in a.bands() {
            let (_, y) = b.bands().into_iter().find(|(n, _)| *n == name).unwrap();
            assert_eq!(x.low.to_bits(), y.low.to_bits(), "{name} low differs");
            assert_eq!(x.high.to_bits(), y.high.to_bits(), "{name} high differs");
        }
        // And the clock count it rests on is the one `simulate` reports.
        let report: SimReport = simulate(&config);
        assert_eq!(latency_clocks(&config), report.latency_clocks);
    }

    // ---- how the bands are built ----------------------------------------

    /// The latency band is the *same* clock count recomputed at both ends of
    /// the clock band — not a second simulation, and not a percentage guess.
    #[test]
    fn latency_band_is_recomputed_at_both_clocks() {
        let config = SimConfig::default();
        let u = bands(&config, 81_000.0);
        let clocks = latency_clocks(&config);
        assert_eq!(clocks, 715);
        let at_high = latency_us(clocks, u.clock_band.high);
        let at_low = latency_us(clocks, u.clock_band.low);
        assert!((u.latency_band.low - at_high).abs() < 1e-12);
        assert!((u.latency_band.high - at_low).abs() < 1e-12);
        // 715 clocks: 1.1917 us at 600 MHz, 2.86 us at 250 MHz.
        assert!((u.latency_band.low - 1.191_666_6).abs() < 1e-6);
        assert!((u.latency_band.high - 2.86).abs() < 1e-9);
        // A faster clock means a shorter latency, so the band is a real
        // interval and not a collapsed point.
        assert!(u.latency_band.low < u.latency_band.high);
        assert!(!u.latency_band.is_degenerate());
        assert!((u.latency_band.width() - (2.86 - 1.191_666_6)).abs() < 1e-6);
    }

    /// A shorter transform on a narrower mesh is really faster inside the band.
    #[test]
    fn latency_band_follows_the_mesh() {
        let default = default_bands();
        let small = bands(
            &SimConfig {
                n: 1024,
                tiles: 8,
                ..Default::default()
            },
            81_000.0,
        );
        assert!(small.latency_band.high < default.latency_band.high);
        assert!(small.latency_band.low < default.latency_band.low);
        assert_eq!(
            small.clock_band, default.clock_band,
            "the clock band is not a mesh property"
        );
    }

    /// The clock envelope is the published 250…600 MHz, and its upper end is
    /// headroom above the DSP48E1 datasheet figure, not a claim of closure.
    #[test]
    fn clock_band_is_the_published_envelope() {
        assert_eq!(CLOCK_LOW_HZ, crate::CLOCK_HZ);
        assert_eq!(CLOCK_HIGH_HZ, 600.0e6);
        let u = default_bands();
        assert_eq!((u.clock_band.low, u.clock_band.high), (250.0e6, 600.0e6));
        assert!(u.clock_band.width() > 0.0);
        // 550 MHz is the AMD DS197/DS180 DSP48E1 figure of design doc §9.3:
        // the band brackets it rather than claiming to reach beyond it.
        assert!(u.clock_band.contains(550.0e6));
        // The modelled clock is the conservative end.
        assert!(u.clock_band.low <= u.clock_band.high);
    }

    /// A point outside the anchors widens the band instead of falling out of
    /// it: an interval that excluded its own point estimate would be false
    /// precision.
    #[test]
    fn out_of_band_points_widen_instead_of_escaping() {
        // A clock below the modelled one.
        let slow = bands(
            &SimConfig {
                clock_hz: 125.0e6,
                ..Default::default()
            },
            81_000.0,
        );
        assert_eq!(slow.clock_band.low, 125.0e6);
        assert_eq!(slow.clock_band.high, CLOCK_HIGH_HZ);
        assert!(slow.clock_band.contains(125.0e6));
        // ... and the latency band follows that slower clock.
        assert!((slow.latency_band.high - 715.0 / 125.0e6 * 1.0e6).abs() < 1e-9);

        // A clock above the engineering limit.
        let fast = bands(
            &SimConfig {
                clock_hz: 700.0e6,
                ..Default::default()
            },
            81_000.0,
        );
        assert_eq!(fast.clock_band.high, 700.0e6);
        assert!(
            fast.clock_band.contains(600.0e6),
            "the anchor survives the widening"
        );

        // A rate anchor of the configuration's own.
        let wide = bands(
            &SimConfig {
                rates_hz: vec![500_000.0],
                ..Default::default()
            },
            81_000.0,
        );
        assert_eq!(wide.rate_band.high, 500_000.0);
        assert!(wide.rate_band.contains(RATE_LOW_HZ));

        // A caller's own effective-rate estimate, above Webster's line rate.
        let optimistic = bands(&SimConfig::default(), 500_000.0);
        assert_eq!(optimistic.effective_rate_band.high, 500_000.0);
        assert_eq!(optimistic.effective_rate_band.low, EFFECTIVE_RATE_LOW_HZ);
        assert!(optimistic.effective_rate_band.contains(81_000.0));
    }

    /// Widening is monotone: `including` can only grow a band.
    #[test]
    fn including_never_shrinks_a_band() {
        let base = Band::new(10.0, 20.0);
        for v in [-1e9, 0.0, 10.0, 15.0, 20.0, 1e9] {
            let widened = base.including(v);
            assert!(widened.low <= base.low && widened.high >= base.high);
            assert!(widened.contains(v));
            assert!(widened.is_ordered());
        }
        // A non-finite value carries no information and changes nothing.
        for v in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert_eq!(base.including(v), base);
            assert!(!base.contains(v));
        }
    }

    /// No input can produce an inverted band: the ends are sorted, and a
    /// non-finite end collapses to zero instead of poisoning the ordering.
    #[test]
    fn band_new_is_total_and_ordered() {
        assert_eq!(
            Band::new(3.0, 5.0),
            Band {
                low: 3.0,
                high: 5.0
            }
        );
        assert_eq!(
            Band::new(5.0, 3.0),
            Band {
                low: 3.0,
                high: 5.0
            }
        );
        assert_eq!(
            Band::new(-2.0, -1.0),
            Band {
                low: -2.0,
                high: -1.0
            }
        );
        for (low, high) in [
            (f64::NAN, 1.0),
            (1.0, f64::NAN),
            (f64::NAN, f64::NAN),
            (f64::INFINITY, 1.0),
            (1.0, f64::NEG_INFINITY),
        ] {
            let b = Band::new(low, high);
            assert!(b.is_ordered(), "inverted band from ({low}, {high}): {b:?}");
            assert!(b.low.is_finite() && b.high.is_finite());
        }
        assert_eq!(Band::new(f64::NAN, f64::NAN), Band::ZERO);
        assert_eq!(Band::ZERO.width(), 0.0);
        assert!(Band::ZERO.is_degenerate());
        // Width is never negative, and a degenerate band has zero width.
        assert!(Band::new(5.0, 5.0).is_degenerate());
        assert_eq!(Band::new(5.0, 5.0).width(), 0.0);
        assert!(Band::new(1.0, 2.0).width() > 0.0);
    }

    /// The latency conversion refuses an unusable clock instead of inventing a
    /// number for it.
    #[test]
    fn latency_at_an_unusable_clock_is_infinite() {
        assert!((latency_us(715, 250.0e6) - 2.86).abs() < 1e-9);
        assert!((latency_us(0, 250.0e6)).abs() < 1e-12);
        for clock in [0.0, -250.0e6, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert_eq!(latency_us(715, clock), f64::INFINITY, "clock {clock}");
        }
    }

    /// The JSON carries the bands, their units, their anchors and the
    /// disclaimer, so nothing downstream reads an interval as a measurement or
    /// a nominal rate as an effective one.
    #[test]
    fn json_carries_units_anchors_and_the_disclaimer() {
        let json = default_bands().to_json();
        for key in [
            "kind",
            "note",
            "clock_band",
            "clock_band_units",
            "clock_band_anchors",
            "latency_band",
            "latency_band_units",
            "rate_band",
            "rate_band_units",
            "rate_band_anchors",
            "effective_rate_band",
            "effective_rate_band_units",
            "effective_rate_band_anchors",
        ] {
            assert!(json.get(key).is_some(), "json missing {key}");
        }
        assert_eq!(json["kind"], "bands");
        assert_eq!(json["clock_band_units"], "Hz");
        assert_eq!(json["latency_band_units"], "us");
        assert_eq!(json["effective_rate_band_units"], "Hz");
        // Both literature anchors are named in the effective-rate band.
        let anchors = json["effective_rate_band_anchors"].as_array().unwrap();
        assert_eq!(anchors.len(), 2);
        let text = format!("{anchors:?}");
        assert!(
            text.contains("10.1016/j.addma.2023.103798"),
            "Fleming 2023 uncited"
        );
        assert!(
            text.contains("10.1364/ol.39.006217"),
            "Webster 2014 uncited"
        );
        // Every band serialises as an ordered [low, high] pair.
        for key in [
            "clock_band",
            "latency_band",
            "rate_band",
            "effective_rate_band",
        ] {
            let pair = json[key].as_array().unwrap();
            assert_eq!(pair.len(), 2, "{key}");
            let (low, high) = (pair[0].as_f64().unwrap(), pair[1].as_f64().unwrap());
            assert!(low <= high, "{key} serialised inverted");
        }
        let note = json["note"].as_str().unwrap();
        assert!(note.contains("not silicon"));
        assert!(note.contains("not a confidence interval"));
    }

    /// The anchor labels name their sources, and the numbers are the ones the
    /// crate already reports against.
    #[test]
    fn anchors_agree_with_the_crate_constants() {
        assert_eq!(RATE_LOW_HZ, crate::RATE_PRESET_HZ);
        assert_eq!(RATE_HIGH_HZ, crate::RATE_ICI_HZ);
        assert_eq!(RATE_HIGH_HZ, 312_000.0);
        assert_eq!(EFFECTIVE_RATE_HIGH_HZ, RATE_HIGH_HZ);
        assert!(EFFECTIVE_RATE_LOW_HZ < EFFECTIVE_RATE_HIGH_HZ);
        assert!(CLOCK_LOW_HZ < CLOCK_HIGH_HZ);
        assert!(CLOCK_LOW_LABEL.contains("250 MHz"));
        assert!(CLOCK_HIGH_LABEL.contains("550 MHz"));
        assert!(RATE_HIGH_LABEL.contains("Webster"));
        assert!(EFFECTIVE_RATE_LOW_LABEL.contains("Fleming"));
        assert!(EFFECTIVE_RATE_LOW_LABEL.contains("81 kHz"));
    }

    /// A configuration the model cannot build is refused the way the rest of
    /// the crate refuses it, not silently banded.
    #[test]
    fn an_invalid_config_panics_like_the_rest_of_the_crate() {
        let bad = SimConfig {
            tiles: 12,
            ..Default::default()
        };
        assert!(bad.validate().is_err());
        let result = std::panic::catch_unwind(|| bands(&bad, 81_000.0));
        assert!(
            result.is_err(),
            "an invalid SimConfig must not produce bands"
        );
        let result = std::panic::catch_unwind(|| latency_clocks(&bad));
        assert!(result.is_err());
    }

    /// The bands are a function of the shape, the configured points and
    /// nothing else: the same config under a different effective rate shares
    /// every band but the effective one.
    #[test]
    fn only_the_effective_band_depends_on_the_effective_rate() {
        let a = bands(&SimConfig::default(), 81_000.0);
        let b = bands(&SimConfig::default(), 97_000.0);
        assert_eq!(a.clock_band, b.clock_band);
        assert_eq!(a.latency_band, b.latency_band);
        assert_eq!(a.rate_band, b.rate_band);
        // 97 kHz is Fleming's 1 ms-window upper figure: inside the anchors,
        // so it widens nothing.
        assert_eq!(a.effective_rate_band, b.effective_rate_band);
    }
}
