//! Pre-weld geometry check: the same role a production weld-monitoring
//! system's pre-weld OCT profile fills on the real part.
//!
//! Before the laser starts, a lateral OCT height profile of the part (a
//! hairpin end over a sheet, two busbars, ...) is reduced to the numbers the
//! welding machine needs: the step height, the gap width, the residual tilt
//! of the part and the focus offset the scanner must apply, plus a verdict.
//!
//! Everything is in micrometres and degrees. The crate is pure Rust and
//! depends on serde/serde_json only, so the same code runs in the wasm demo
//! and in native tests. The wasm entry point and its JSON contract live in
//! `crates/webcore/src/detect_binding.rs`.
//!
//! A profile is a slice of `(x_um, z_um)` pairs; the order of the points does
//! not matter (they are sorted by `x` internally) and the sampling may be
//! irregular. The detector is built for the noise of a real height profile
//! (about 10 um peak, see [`NOISE_UM`]): it uses medians everywhere, so a
//! handful of spikes or a wide gap does not move the levels.

use serde::{Deserialize, Serialize};
use std::cmp::Ordering;

pub const SCHEMA_VERSION: u32 = 1;

/// Noise scale (um, 1 sigma) the detector is designed to tolerate.
///
/// A step is only reported when it is clearly larger than this; everything
/// below it is treated as surface roughness of a single level.
pub const NOISE_UM: f32 = 10.0;

/// Machine verdict for the measured part.
///
/// Serialises as the upper-case strings `OK`, `ADJUST` and `NOK`, which is
/// what the browser and the JSON contract use.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Verdict {
    /// Geometry within tolerance, weld as planned.
    Ok,
    /// Part found, but the focus offset or the tilt must be corrected first.
    Adjust,
    /// No usable part (nothing to weld) or a gap that cannot be corrected.
    Nok,
}

/// Tolerances and nominal geometry of the pre-weld check, all in micrometres
/// except [`DetectConfig::tilt_max_deg`].
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DetectConfig {
    /// Step height the recipe expects (um).
    pub nominal_step_um: f32,
    /// Gap width the recipe expects (um).
    pub nominal_gap_um: f32,
    /// How far the measured step may deviate from the nominal step (um).
    pub step_tol_um: f32,
    /// How far the measured gap may deviate from the nominal gap (um).
    pub gap_tol_um: f32,
    /// Largest tilt (degrees) that is still accepted without adjusting.
    pub tilt_max_deg: f32,
    /// Largest focus offset (um) the scanner can still correct.
    pub adjust_limit_um: f32,
}

impl Default for DetectConfig {
    fn default() -> Self {
        Self {
            nominal_step_um: 800.0,
            nominal_gap_um: 300.0,
            step_tol_um: 100.0,
            gap_tol_um: 100.0,
            tilt_max_deg: 2.0,
            adjust_limit_um: 500.0,
        }
    }
}

/// Result of one [`analyse`] call. `step_um` and `gap_um` are `null` in JSON
/// when the profile does not contain them.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct DetectResult {
    /// Height difference between the two levels of the part (um), `None`
    /// when no step was found.
    pub step_um: Option<f32>,
    /// Width of the narrow low region (um), `None` when the profile has none.
    pub gap_um: Option<f32>,
    /// Tilt of the part in degrees (signed: positive = rising with x).
    pub tilt_deg: f32,
    /// `step_um - nominal_step_um`: the height correction the focus needs.
    pub focus_offset_um: f32,
    /// Machine verdict, see [`analyse`] for the exact rules.
    pub verdict: Verdict,
}

impl DetectResult {
    /// The "nothing to weld" answer: no step, no gap, no tilt, verdict `NOK`.
    pub fn missing() -> Self {
        Self {
            step_um: None,
            gap_um: None,
            tilt_deg: 0.0,
            focus_offset_um: 0.0,
            verdict: Verdict::Nok,
        }
    }
}

/// Reduce a measured height profile to step / gap / tilt / focus numbers.
///
/// `points` are `(x_um, z_um)` pairs of a lateral scan; non-finite pairs are
/// dropped and the rest are sorted by `x`. The pipeline is:
///
/// 1. **Tilt.** A robust slope (median of local slopes, so the step itself
///    does not masquerade as a tilt) removes the linear tilt; the value is
///    then refined by a least-squares fit over the plateau points with the
///    step taken out. `tilt_deg` is the signed angle of that line; without a
///    step it is the plain least-squares slope over all points.
/// 2. **Step.** The detrended profile is split into its two dominant levels
///    (iterating two-medians clustering, i.e. the largest sustained level
///    change along x). `step_um` is their distance, `None` when it is smaller
///    than `max(0.15 * nominal_step_um, 5 sigma)` (capped at half the nominal
///    step) - that profile has a single level only.
/// 3. **Gap.** `gap_um` is the width (plus one sample, so sharp edges are not
///    short by half a sample on each side) of the widest low region that is
///    bounded by the upper level on both sides (a plateau at the lower level,
///    e.g. the space between two busbars). If the low level reaches the edge
///    of the scan, a narrow depression inside it counts instead; a profile
///    without either has `gap_um = None`. Runs shorter than
///    `max(2 samples, 0.15 * nominal_gap_um)` are noise and are ignored.
/// 4. **Focus offset.** `focus_offset_um = step_um - nominal_step_um`
///    (`0.0` when there is no step).
/// 5. **Verdict**, evaluated top to bottom:
///     * `NOK` - no step found (part missing), or a gap was measured and
///       `|gap - nominal_gap| > 2 * gap_tol_um` (far outside tolerance), or
///       the step exists but `|focus_offset_um| > adjust_limit_um` (the
///       scanner cannot correct it).
///     * `OK` - a step exists, `|step - nominal_step| <= step_tol_um`,
///       `|tilt_deg| <= tilt_max_deg` and the gap is within `gap_tol_um` (a
///       profile without a gap is judged on step and tilt alone).
///     * `ADJUST` - everything else: the part is there but the focus offset is
///       correctable, or the tilt is too high while a step exists.
pub fn analyse(points: &[(f32, f32)], cfg: &DetectConfig) -> DetectResult {
    let mut pts: Vec<(f64, f64)> = points
        .iter()
        .filter(|(x, z)| x.is_finite() && z.is_finite())
        .map(|&(x, z)| (x as f64, z as f64))
        .collect();
    pts.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(Ordering::Equal));
    if pts.len() < 2 {
        return DetectResult::missing();
    }
    let n = pts.len();
    let xs: Vec<f64> = pts.iter().map(|p| p.0).collect();
    let zs: Vec<f64> = pts.iter().map(|p| p.1).collect();
    let dx = median_diff(&xs);

    // 1. robust detrend: median of local lag-k slopes + noise estimate.
    let lag = (n / 20).clamp(1, 8);
    let (a0, sigma) = robust_slope(&xs, &zs, lag);
    let b0 = median(&mut (0..n).map(|i| zs[i] - a0 * xs[i]).collect::<Vec<f64>>());
    let r: Vec<f64> = (0..n).map(|i| zs[i] - (a0 * xs[i] + b0)).collect();
    // median-of-3 kills single spikes without moving an edge.
    let rs = median3(&r);

    let min_step = min_step_um(cfg, sigma);
    let levels = two_levels(&rs).filter(|&(lo, hi)| hi - lo >= min_step);

    let (lo, hi) = match levels {
        Some(l) => l,
        None => {
            // Single level: no part. Tilt is the least-squares slope over all
            // points (a0 + the slope of the detrended residual).
            let slope = a0 + lsq_slope(&(0..n).map(|i| (xs[i], r[i])).collect::<Vec<_>>());
            return DetectResult {
                step_um: None,
                gap_um: None,
                tilt_deg: to_deg(slope),
                focus_offset_um: 0.0,
                verdict: Verdict::Nok,
            };
        }
    };
    let step = hi - lo;
    let low: Vec<bool> = rs
        .iter()
        .map(|v| (v - lo).abs() <= (v - hi).abs())
        .collect();

    // 3. gap: widest low run bounded by the upper level on both sides, or a
    // narrow depression inside the low level.
    let gap = measure_gap(&xs, &rs, &low, lo, hi, sigma, cfg, dx);

    // refine the tilt on the plateau points, step and gap taken out.
    let mut clean: Vec<(f64, f64)> = Vec::new();
    for i in 0..n {
        if let Some((_, s, e)) = gap {
            if i >= s && i <= e {
                continue;
            }
        }
        let level = if low[i] { lo } else { hi };
        // keep plateau points only: the transition between the two levels,
        // the gap and single spikes (raw value far from its level) are out.
        if (rs[i] - level).abs() > 0.2 * step || (r[i] - level).abs() > 0.2 * step {
            continue;
        }
        clean.push((xs[i], r[i] - level));
    }
    let slope = if clean.len() >= 3 {
        a0 + lsq_slope(&clean)
    } else {
        a0 + lsq_slope(&(0..n).map(|i| (xs[i], r[i])).collect::<Vec<_>>())
    };
    let tilt_deg = to_deg(slope);

    // 4. focus offset, 5. verdict.
    let step_um = step as f32;
    let focus = step_um - cfg.nominal_step_um;
    let gap_um = gap.map(|(w, _, _)| w as f32);
    let verdict = if gap_um.is_some_and(|g| (g - cfg.nominal_gap_um).abs() > 2.0 * cfg.gap_tol_um)
        || focus.abs() > cfg.adjust_limit_um
    {
        Verdict::Nok
    } else if (step_um - cfg.nominal_step_um).abs() <= cfg.step_tol_um
        && tilt_deg.abs() <= cfg.tilt_max_deg
        && gap_um.is_none_or(|g| (g - cfg.nominal_gap_um).abs() <= cfg.gap_tol_um)
    {
        Verdict::Ok
    } else {
        Verdict::Adjust
    };

    DetectResult {
        step_um: Some(step_um),
        gap_um,
        tilt_deg,
        focus_offset_um: focus,
        verdict,
    }
}

/// Smallest level change that counts as a step: clearly above the noise and
/// clearly below the nominal step, so a missing part is never a "step".
fn min_step_um(cfg: &DetectConfig, sigma: f64) -> f64 {
    let noise = 5.0 * sigma;
    if cfg.nominal_step_um > 0.0 {
        let nominal = cfg.nominal_step_um as f64;
        noise.max(0.15 * nominal).min(0.5 * nominal)
    } else {
        noise
    }
}

/// Width of the gap region: `Some((width_um, first_idx, last_idx))`.
fn measure_gap(
    xs: &[f64],
    rs: &[f64],
    low: &[bool],
    lo: f64,
    hi: f64,
    sigma: f64,
    cfg: &DetectConfig,
    dx: f64,
) -> Option<(f64, usize, usize)> {
    let n = xs.len();
    if n < 3 {
        return None;
    }
    let min_gap = (2.0 * dx).max(0.15 * cfg.nominal_gap_um as f64);
    let mut best: Option<(f64, usize, usize)> = None;
    let consider = |mask: &[bool], best: &mut Option<(f64, usize, usize)>| {
        for (s, e) in runs(mask) {
            if s == 0 || e == n - 1 {
                continue; // reaches the edge of the scan: not a gap
            }
            let w = xs[e] - xs[s] + dx;
            if w < min_gap {
                continue; // noise island
            }
            if best.is_none_or(|(bw, _, _)| w > bw) {
                *best = Some((w, s, e));
            }
        }
    };
    // plateau at the lower level, bounded by the upper level on both sides
    consider(&low, &mut best);
    if best.is_none() {
        // narrow depression inside the low level
        let mut low_vals: Vec<f64> = (0..n).filter(|&i| low[i]).map(|i| rs[i]).collect();
        if low_vals.len() < 3 {
            return None;
        }
        let low_med = median(&mut low_vals);
        let depth = (4.0 * sigma).max(0.10 * (hi - lo));
        let dip: Vec<bool> = rs.iter().map(|v| *v < low_med - depth).collect();
        consider(&dip, &mut best);
    }
    best
}

/// Split the detrended profile into its two dominant levels (two-medians
/// clustering). `None` when the points do not form two levels.
fn two_levels(rs: &[f64]) -> Option<(f64, f64)> {
    let mut lo = rs.iter().cloned().fold(f64::INFINITY, f64::min);
    let mut hi = rs.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
    if !lo.is_finite() || !hi.is_finite() {
        return None;
    }
    for _ in 0..16 {
        let mut los = Vec::new();
        let mut his = Vec::new();
        for &v in rs {
            if (v - lo).abs() <= (v - hi).abs() {
                los.push(v);
            } else {
                his.push(v);
            }
        }
        if los.len() < 3 || his.len() < 3 {
            return None;
        }
        let new_lo = median(&mut los);
        let new_hi = median(&mut his);
        let stable = (new_lo - lo).abs() < 1e-9 && (new_hi - hi).abs() < 1e-9;
        lo = new_lo;
        hi = new_hi;
        if stable {
            break;
        }
    }
    if hi > lo {
        Some((lo, hi))
    } else {
        None
    }
}

/// Median of the local slopes over `lag` samples (robust: the few windows
/// that straddle a step or a gap do not move it) and the noise sigma estimated
/// from the same differences (`MAD / sqrt(2)`, a lag-k difference of pure
/// noise has standard deviation `sqrt(2) * sigma`).
fn robust_slope(xs: &[f64], zs: &[f64], lag: usize) -> (f64, f64) {
    let mut slopes = Vec::new();
    let mut diffs = Vec::new();
    for i in 0..xs.len().saturating_sub(lag) {
        let dxx = xs[i + lag] - xs[i];
        if dxx <= 0.0 {
            continue;
        }
        let dzz = zs[i + lag] - zs[i];
        diffs.push(dzz);
        slopes.push(dzz / dxx);
    }
    if slopes.is_empty() {
        return (0.0, 0.0);
    }
    let slope = median(&mut slopes);
    let med = median(&mut diffs);
    let mut dev: Vec<f64> = diffs.iter().map(|d| (d - med).abs()).collect();
    let sigma = 1.4826 * median(&mut dev) / 2f64.sqrt();
    (slope, sigma)
}

/// Least-squares slope of `(x, y)` pairs.
fn lsq_slope(pts: &[(f64, f64)]) -> f64 {
    let n = pts.len() as f64;
    if pts.len() < 2 {
        return 0.0;
    }
    let mx = pts.iter().map(|p| p.0).sum::<f64>() / n;
    let my = pts.iter().map(|p| p.1).sum::<f64>() / n;
    let mut sxx = 0.0;
    let mut sxy = 0.0;
    for &(x, y) in pts {
        sxx += (x - mx) * (x - mx);
        sxy += (x - mx) * (y - my);
    }
    if sxx.abs() < f64::MIN_POSITIVE {
        0.0
    } else {
        sxy / sxx
    }
}

/// Median-of-3 filter (edges are copied): removes single spikes, keeps edges.
fn median3(v: &[f64]) -> Vec<f64> {
    v.iter()
        .enumerate()
        .map(|(i, _)| {
            let a = v[i.saturating_sub(1)];
            let b = v[i];
            let c = v[(i + 1).min(v.len() - 1)];
            median(&mut vec![a, b, c])
        })
        .collect()
}

/// Contiguous `true` runs of a mask as `(first_idx, last_idx)`.
fn runs(mask: &[bool]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut start: Option<usize> = None;
    for (i, &m) in mask.iter().enumerate() {
        if m && start.is_none() {
            start = Some(i);
        } else if !m {
            if let Some(s) = start.take() {
                out.push((s, i - 1));
            }
        }
    }
    if let Some(s) = start {
        out.push((s, mask.len() - 1));
    }
    out
}

/// Median of the consecutive sample distances (0 when the x values repeat).
fn median_diff(xs: &[f64]) -> f64 {
    let mut d: Vec<f64> = xs
        .windows(2)
        .map(|w| w[1] - w[0])
        .filter(|d| *d > 0.0)
        .collect();
    if d.is_empty() {
        0.0
    } else {
        median(&mut d)
    }
}

fn median(v: &mut [f64]) -> f64 {
    if v.is_empty() {
        return 0.0;
    }
    v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(Ordering::Equal));
    let m = v.len() / 2;
    if v.len() % 2 == 1 {
        v[m]
    } else {
        0.5 * (v[m - 1] + v[m])
    }
}

fn to_deg(slope: f64) -> f32 {
    slope.atan().to_degrees() as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Deterministic noise in `-amp..=amp` (sum of two uniforms, bell shaped).
    struct Noise(u64);
    impl Noise {
        fn next(&mut self, amp: f32) -> f32 {
            self.0 = self
                .0
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            let a = (self.0 >> 33) as f32 / u32::MAX as f32;
            self.0 = self
                .0
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            let b = (self.0 >> 33) as f32 / u32::MAX as f32;
            (a + b - 1.0) * amp
        }
    }

    fn profile(
        step_x: Option<f32>,
        gap: Option<(f32, f32)>,
        tilt_deg: f32,
        noise: f32,
    ) -> Vec<(f32, f32)> {
        let mut rng = Noise(0x2545_F491_4F6C_DD1D);
        let tan = tilt_deg.to_radians().tan();
        let mut pts = Vec::new();
        let mut x = 0.0f32;
        while x <= 2000.0 {
            let mut z = x * tan;
            if let Some(sx) = step_x {
                if x < sx {
                    z += 800.0;
                }
            }
            if let Some((g0, g1)) = gap {
                if x >= g0 && x < g1 {
                    z -= 800.0;
                }
            }
            pts.push((x, z + rng.next(noise)));
            x += 10.0;
        }
        pts
    }

    #[test]
    fn step_is_recovered_on_a_two_level_profile() {
        let res = analyse(
            &profile(Some(1000.0), None, 0.0, 0.0),
            &DetectConfig::default(),
        );
        assert!((res.step_um.unwrap() - 800.0).abs() < 10.0, "{res:?}");
        assert_eq!(res.gap_um, None, "{res:?}");
        assert!(res.tilt_deg.abs() < 0.2, "{res:?}");
        assert_eq!(res.verdict, Verdict::Ok);
    }

    #[test]
    fn gap_is_recovered_between_two_levels() {
        // upper level on both sides, 300 um of lower level in the middle
        let res = analyse(
            &profile(None, Some((1000.0, 1300.0)), 0.0, 0.0),
            &DetectConfig::default(),
        );
        assert!((res.step_um.unwrap() - 800.0).abs() < 10.0, "{res:?}");
        let gap = res.gap_um.expect("a bounded low region is a gap");
        assert!((gap - 300.0).abs() < 30.0, "{res:?}");
        assert_eq!(res.verdict, Verdict::Ok);
    }

    #[test]
    fn step_and_gap_and_tilt_survive_noise() {
        let pts = profile(Some(1000.0), None, 1.0, NOISE_UM);
        let res = analyse(&pts, &DetectConfig::default());
        assert!((res.step_um.unwrap() - 800.0).abs() < 20.0, "{res:?}");
        assert!((res.tilt_deg - 1.0).abs() < 0.3, "{res:?}");
        assert_eq!(res.verdict, Verdict::Ok);

        let pts = profile(None, Some((1000.0, 1300.0)), 1.0, NOISE_UM);
        let res = analyse(&pts, &DetectConfig::default());
        assert!((res.gap_um.unwrap() - 300.0).abs() < 40.0, "{res:?}");
        assert!((res.tilt_deg - 1.0).abs() < 0.3, "{res:?}");
        assert_eq!(res.verdict, Verdict::Ok);
    }

    #[test]
    fn tilt_alone_is_reported_honestly() {
        let res = analyse(
            &profile(None, None, 1.5, NOISE_UM),
            &DetectConfig::default(),
        );
        assert_eq!(res.step_um, None, "{res:?}");
        assert_eq!(res.gap_um, None, "{res:?}");
        assert!((res.tilt_deg - 1.5).abs() < 0.3, "{res:?}");
        assert_eq!(res.verdict, Verdict::Nok);
    }

    #[test]
    fn missing_part_is_nok() {
        let pts: Vec<(f32, f32)> = (0..201).map(|i| (i as f32 * 10.0, 125.0)).collect();
        let res = analyse(&pts, &DetectConfig::default());
        assert_eq!(res.step_um, None);
        assert_eq!(res.gap_um, None);
        assert_eq!(res.focus_offset_um, 0.0);
        assert_eq!(res.verdict, Verdict::Nok);
    }

    #[test]
    fn few_points_do_not_panic() {
        for pts in [
            vec![],
            vec![(0.0, 5.0)],
            vec![(f32::NAN, 1.0), (1.0, f32::NAN)],
        ] {
            let res = analyse(&pts, &DetectConfig::default());
            assert_eq!(res.verdict, Verdict::Nok);
            assert_eq!(res.step_um, None);
        }
    }

    #[test]
    fn verdicts_follow_the_documented_rules() {
        let cfg = DetectConfig::default();
        // step 650 -> focus offset -150 um, correctable -> ADJUST
        let mut pts = profile(Some(1000.0), None, 0.0, 0.0);
        for p in &mut pts {
            if p.1 > 400.0 {
                p.1 -= 150.0;
            }
        }
        let res = analyse(&pts, &cfg);
        assert_eq!(res.verdict, Verdict::Adjust, "{res:?}");
        assert!((res.focus_offset_um + 150.0).abs() < 15.0, "{res:?}");

        // tilt 5 deg with a good step -> ADJUST
        let res = analyse(&profile(Some(1000.0), None, 5.0, 0.0), &cfg);
        assert_eq!(res.verdict, Verdict::Adjust, "{res:?}");

        // step 200 -> focus offset -600 um, beyond the adjust limit -> NOK
        let mut pts = profile(Some(1000.0), None, 0.0, 0.0);
        for p in &mut pts {
            if p.1 > 400.0 {
                p.1 -= 600.0;
            }
        }
        let res = analyse(&pts, &cfg);
        assert_eq!(res.verdict, Verdict::Nok, "{res:?}");

        // gap 800 um is far outside tolerance -> NOK
        let res = analyse(&profile(None, Some((600.0, 1400.0)), 0.0, 0.0), &cfg);
        assert_eq!(res.verdict, Verdict::Nok, "{res:?}");
    }

    #[test]
    fn json_uses_upper_case_verdicts() {
        let ok = analyse(
            &profile(Some(1000.0), None, 0.0, 0.0),
            &DetectConfig::default(),
        );
        let json = serde_json::to_string(&ok).unwrap();
        assert!(json.contains("\"verdict\":\"OK\""), "{json}");
        for (v, word) in [
            (Verdict::Ok, "OK"),
            (Verdict::Adjust, "ADJUST"),
            (Verdict::Nok, "NOK"),
        ] {
            assert_eq!(serde_json::to_string(&v).unwrap(), format!("\"{word}\""));
        }
        let nok = serde_json::to_string(&DetectResult::missing()).unwrap();
        assert!(
            nok.contains("\"step_um\":null") && nok.contains("\"gap_um\":null"),
            "{nok}"
        );
        assert!(nok.contains("\"verdict\":\"NOK\""), "{nok}");
    }

    #[test]
    fn config_deserialises_overrides() {
        let cfg: DetectConfig =
            serde_json::from_str(r#"{"nominal_step_um":500,"gap_tol_um":20}"#).unwrap();
        assert_eq!(cfg.nominal_step_um, 500.0);
        assert_eq!(cfg.gap_tol_um, 20.0);
        assert_eq!(
            cfg.nominal_gap_um, 300.0,
            "missing fields keep the defaults"
        );
        assert_eq!(DetectConfig::default().tilt_max_deg, 2.0);
        assert_eq!(DetectConfig::default().adjust_limit_um, 500.0);
    }
}
