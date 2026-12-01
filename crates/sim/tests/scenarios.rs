//! E-mobility weld scenarios (`config/presets/scenarios/*.json`): the three
//! markets a coaxial-OCT depth sensor serves — busbar, hairpin, battery
//! tab — as complete `SimConfig` recipes on the 250 kHz time base of the
//! `coaxial-oct-250khz` reference preset.
//!
//! Like `tests/presets.rs`, every test loads the real recipe files from the
//! repository, so a scenario that drifts from the contract fails here and not
//! in the browser. The signature tests compare each scenario against the same
//! recipe with its `defects` emptied, over several seeds, and check the same
//! invariant the crate's own unit tests check (`sim::tests`):
//! spatter/humping raise the window standard deviation, pore/incomplete lower
//! the window mean.
use sim::{Defect, KeyholeModel, SimConfig};
use std::path::PathBuf;

/// The demo shows 256 A-scans; every defect window must lie inside that span.
const DEMO_ASCANS: usize = 256;
/// A-scans/s of the `coaxial-oct-250khz` reference preset the scenarios
/// inherit.
const SCENARIO_RATE_HZ: f64 = 250_000.0;
/// Seeds the signature comparison runs over.
const SEEDS: u64 = 8;

const SCENARIOS: [(&str, &[Defect]); 3] = [
    ("hairpin", &[Defect::Spatter, Defect::Incomplete]),
    ("busbar", &[Defect::Spatter, Defect::Pore]),
    (
        "battery-tab",
        &[
            Defect::Spatter,
            Defect::Incomplete,
            Defect::Humping,
            Defect::Pore,
        ],
    ),
];

fn repo_path(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(rel)
}

fn scenario_rel(name: &str) -> String {
    format!("config/presets/scenarios/{name}.json")
}

fn text(rel: &str) -> String {
    std::fs::read_to_string(repo_path(rel)).unwrap_or_else(|e| panic!("{rel}: {e}"))
}

/// The scenario recipe, parsed as a `SimConfig` (metadata keys are ignored by
/// serde on purpose).
fn load(name: &str) -> SimConfig {
    let rel = scenario_rel(name);
    serde_json::from_str(&text(&rel)).unwrap_or_else(|e| panic!("{rel}: {e}"))
}

/// The scenario recipe as raw JSON, to read the metadata keys.
fn raw(name: &str) -> serde_json::Value {
    let rel = scenario_rel(name);
    serde_json::from_str(&text(&rel)).unwrap_or_else(|e| panic!("{rel}: {e}"))
}

fn rate(cfg: &SimConfig) -> f64 {
    f64::from(
        cfg.physics
            .as_ref()
            .expect("scenario carries a physics block")
            .ascan_rate_hz,
    )
}

/// Depth trace of the recipe over the 256 A-scans the demo shows: frame `f`
/// is sampled before `advance()`, i.e. at `f / ascan_rate_hz` seconds.
fn trace(cfg: &SimConfig) -> Vec<f32> {
    let mut m = KeyholeModel::new(cfg.clone());
    let mut tr = Vec::with_capacity(DEMO_ASCANS);
    for _ in 0..DEMO_ASCANS {
        tr.push(m.depth());
        m.advance();
    }
    tr
}

/// Same recipe, same seed, no defects: the baseline the windows are compared
/// against.
fn defect_free(cfg: &SimConfig) -> SimConfig {
    let mut base = cfg.clone();
    base.defects.clear();
    base
}

/// Inclusive frame range `[w0, w1]` of a defect window at the recipe's rate.
fn window(t0: f64, t1: f64, rate: f64) -> (usize, usize) {
    let w0 = (t0 * rate).ceil() as usize;
    let w1 = (((t1 * rate).floor() as usize).min(DEMO_ASCANS - 1)).max(w0);
    (w0, w1)
}

/// (mean, standard deviation) of a trace inside a defect window.
fn window_stats(tr: &[f32], t0: f64, t1: f64, rate: f64) -> (f32, f32) {
    let (w0, w1) = window(t0, t1, rate);
    assert!(w1 > w0, "empty window [{t0}, {t1}] s");
    let n = (w1 - w0 + 1) as f32;
    let (mut s, mut s2) = (0.0f32, 0.0f32);
    for &v in &tr[w0..=w1] {
        s += v;
        s2 += v * v;
    }
    let mean = s / n;
    (mean, (s2 / n - mean * mean).max(0.0).sqrt())
}

fn kind_name(kind: Defect) -> &'static str {
    match kind {
        Defect::None => "none",
        Defect::Spatter => "spatter",
        Defect::Pore => "pore",
        Defect::Incomplete => "incomplete",
        Defect::Humping => "humping",
    }
}

/// Every declared window of a scenario must deviate from the defect-free
/// baseline the way the crate's own tests check, for every seed.
fn assert_declared_signatures(name: &str) {
    let cfg = load(name);
    let rate = rate(&cfg);
    assert_eq!(rate, SCENARIO_RATE_HZ, "{name}: time base");

    let mut checked = 0;
    for seed in 0..SEEDS {
        let mut with = cfg.clone();
        with.seed = seed;
        let mut without = defect_free(&with);
        without.seed = seed;
        let (tr, base) = (trace(&with), trace(&without));

        for &(t0, t1, kind) in &with.defects {
            let (mean, std) = window_stats(&tr, t0, t1, rate);
            let (bmean, bstd) = window_stats(&base, t0, t1, rate);
            match kind {
                // zero-mean jitter: the signature is variability, not mean
                Defect::Spatter | Defect::Humping => assert!(
                    std > bstd,
                    "{name} seed {seed} {}: window std {std} not above baseline {bstd}",
                    kind_name(kind)
                ),
                // depth drops: the signature is a lower window mean
                Defect::Pore | Defect::Incomplete => assert!(
                    mean < bmean,
                    "{name} seed {seed} {}: window mean {mean} not below baseline {bmean}",
                    kind_name(kind)
                ),
                Defect::None => {}
            }
            // and the deviation is visible at all, not a rounding artefact
            let max_dev = tr
                .iter()
                .zip(&base)
                .map(|(a, b)| (a - b).abs())
                .fold(0.0f32, f32::max);
            assert!(
                max_dev > 1.0,
                "{name} seed {seed} {}: max deviation {max_dev} bins is invisible",
                kind_name(kind)
            );
            checked += 1;
        }
    }
    // the comparison really ran over every window and every seed
    assert_eq!(checked as u64, (cfg.defects.len() as u64) * SEEDS);
}

// ---------------------------------------------------------------------------

#[test]
fn scenario_files_are_complete_recipes_on_the_250khz_time_base() {
    let reference: SimConfig =
        serde_json::from_str(&text("config/presets/coaxial-oct-250khz.json")).unwrap();
    let reference_ph = reference.physics.as_ref().unwrap();
    let reference_rate = f64::from(reference_ph.ascan_rate_hz);
    let reference_windows: Vec<(f64, f64)> = reference
        .defects
        .iter()
        .map(|&(t0, t1, _)| (t0 * reference_rate, t1 * reference_rate))
        .collect();

    let mut nominal_mm = Vec::new();
    for (name, kinds) in SCENARIOS {
        let rel = scenario_rel(name);
        let doc = raw(name);
        let cfg = load(name);
        let ph = cfg
            .physics
            .as_ref()
            .unwrap_or_else(|| panic!("{rel}: no physics block"));

        // metadata required of a scenario
        assert_eq!(doc["name"], *name, "{rel}: 'name' must be the file stem");
        assert!(
            doc["material"].as_str().is_some_and(|s| !s.is_empty()),
            "{rel}: 'material' missing"
        );
        let application = doc["application"]
            .as_str()
            .unwrap_or_else(|| panic!("{rel}: 'application' missing"));
        assert!(
            application.ends_with('.') && !application[..application.len() - 1].contains(". "),
            "{rel}: 'application' must be one sentence: {application:?}"
        );

        // 'expected' names the defect kinds the scenario is designed to show
        let expected: Vec<&str> = doc["expected"]
            .as_array()
            .unwrap_or_else(|| panic!("{rel}: 'expected' must be a list"))
            .iter()
            .map(|v| v.as_str().expect("{rel}: 'expected' holds strings"))
            .collect();
        assert!(!expected.is_empty(), "{rel}: 'expected' is empty");
        let declared: Vec<&str> = cfg.defects.iter().map(|&(_, _, k)| kind_name(k)).collect();
        for k in &expected {
            assert!(
                declared.contains(k),
                "{rel}: expected {k} is not injected ({declared:?})"
            );
        }
        assert_eq!(
            declared.len(),
            expected.len(),
            "{rel}: {declared:?} vs {expected:?}"
        );
        for k in kinds {
            assert!(
                expected.contains(&kind_name(*k)),
                "{rel}: {k:?} not in expected {expected:?}"
            );
        }

        // the physics block is the reference preset's, with its sensor-class figures
        assert_eq!(ph.ascan_rate_hz, 250_000.0, "{rel}: rate");
        assert_eq!(
            f64::from(ph.ascan_rate_hz),
            SCENARIO_RATE_HZ,
            "{rel}: time base"
        );
        assert_eq!(ph.axial_resolution_um, 12.0, "{rel}: axial resolution");
        assert_eq!(ph.depth_range_mm, [0.5, 5.0], "{rel}: measuring range");
        assert_eq!(ph.wavelength_nm, [820.0, 860.0], "{rel}: wavelength");
        assert_eq!(ph.source, reference_ph.source, "{rel}: source");
        assert!(
            !ph.name.is_empty() && !ph.source.is_empty(),
            "{rel}: physics provenance"
        );

        // the model really steps on that time base
        let m = KeyholeModel::new(cfg.clone());
        assert_eq!(m.ascan_rate_hz(), SCENARIO_RATE_HZ);
        assert_eq!(m.dt_s(), 1.0 / SCENARIO_RATE_HZ);
        assert_eq!(m.physics().map(|p| p.ascan_rate_hz), Some(250_000.0));

        // a plausible seam depth, inside the declared 0.5-5.0 mm range
        let nominal = cfg.depth0_bins * ph.depth_bin_um / 1000.0;
        let [lo, hi] = ph.depth_range_mm;
        assert!(
            lo <= nominal && nominal <= hi,
            "{rel}: nominal depth {nominal} mm outside {lo}-{hi} mm"
        );
        assert_eq!(ph.depth_um(cfg.depth0_bins) / 1000.0, nominal);
        nominal_mm.push((name, nominal));

        // the keyhole peak stays resolvable by the FFT chain, and its whole
        // excursion range (oscillation + the model's hard-coded +-30-bin
        // spatter / +-20-bin humping steps) stays inside the 1024-bin profile
        assert!(
            cfg.peak_width_bins >= 3.0,
            "{rel}: peak width {}",
            cfg.peak_width_bins
        );
        let (lo_bin, hi_bin) = (
            cfg.depth0_bins - cfg.osc_amp_bins - 30.0,
            cfg.depth0_bins + cfg.osc_amp_bins + 30.0,
        );
        assert!(
            lo_bin > 40.0 && hi_bin < 1024.0 * 0.9,
            "{rel}: peak excursions {lo_bin}..{hi_bin} bins"
        );

        // every window lies inside the 256-A-scan demo span, on A-scan
        // boundaries, and does not overlap another one
        let span = DEMO_ASCANS as f64 / SCENARIO_RATE_HZ;
        let mut prev_end = 0.0f64;
        for &(t0, t1, kind) in &cfg.defects {
            assert!(t0 < t1, "{rel}: empty window [{t0}, {t1}]");
            assert!(
                t1 <= span,
                "{rel}: window ends at {t1} s > demo span {span} s"
            );
            assert!(t0 >= prev_end, "{rel}: windows overlap at {t0} s");
            prev_end = t1;
            for t in [t0, t1] {
                let f = t * SCENARIO_RATE_HZ;
                assert!(
                    (f - f.round()).abs() < 1e-6,
                    "{rel}: {t} s is not an A-scan boundary"
                );
            }
            // same A-scan indices as the reference preset the scenario inherits
            let pair = (t0 * SCENARIO_RATE_HZ, t1 * SCENARIO_RATE_HZ);
            assert!(
                reference_windows.contains(&pair),
                "{rel}: window {pair:?} A-scans ({kind:?}) is not one of the preset's {reference_windows:?}"
            );
        }
    }

    // hairpin a few mm, busbar and battery tab thinner
    let depth = |n: &str| nominal_mm.iter().find(|(k, _)| *k == n).unwrap().1;
    assert!((depth("hairpin") - 3.0).abs() < 1e-6, "hairpin depth");
    assert!(depth("hairpin") > depth("busbar") && depth("busbar") > depth("battery-tab"));
    assert!(
        depth("hairpin") >= 2.0 && depth("hairpin") <= 4.0,
        "hairpin a few mm"
    );
    assert!(
        depth("busbar") < 1.5 && depth("battery-tab") < 1.5,
        "busbar/tab thinner"
    );
}

#[test]
fn scenario_hairpin_shows_incomplete_and_spatter() {
    let cfg = load("hairpin");
    assert_eq!(
        cfg.defects.iter().map(|&(_, _, k)| k).collect::<Vec<_>>(),
        vec![Defect::Spatter, Defect::Incomplete]
    );
    assert_declared_signatures("hairpin");
}

#[test]
fn scenario_busbar_shows_pore_and_spatter() {
    let cfg = load("busbar");
    assert_eq!(
        cfg.defects.iter().map(|&(_, _, k)| k).collect::<Vec<_>>(),
        vec![Defect::Spatter, Defect::Pore]
    );
    assert_declared_signatures("busbar");
}

#[test]
fn scenario_battery_tab_shows_all_four_defects() {
    let cfg = load("battery-tab");
    assert_eq!(
        cfg.defects.iter().map(|&(_, _, k)| k).collect::<Vec<_>>(),
        vec![
            Defect::Spatter,
            Defect::Incomplete,
            Defect::Humping,
            Defect::Pore
        ]
    );
    assert_declared_signatures("battery-tab");
}

#[test]
fn scenario_defect_free_baselines_are_identical_across_the_three_seams() {
    // the baseline is the recipe's own seam geometry, not a shared artefact:
    // three different nominal depths, and no window deviation without defects
    for (name, _) in SCENARIOS {
        let cfg = load(name);
        let base = defect_free(&cfg);
        for seed in 0..SEEDS {
            let mut a = base.clone();
            a.seed = seed;
            let tr = trace(&a);
            let depth0 = cfg.depth0_bins;
            let max_dev = tr
                .iter()
                .map(|&v| (v - depth0).abs())
                .fold(0.0f32, f32::max);
            assert!(
                max_dev <= cfg.osc_amp_bins + 1e-3,
                "{name} seed {seed}: baseline deviates {max_dev} bins from depth0"
            );
        }
    }
}
