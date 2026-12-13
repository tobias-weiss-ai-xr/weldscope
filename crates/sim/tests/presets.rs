//! Sensor presets (`config/presets/*.json`): the optional `physics` block that
//! gives `SimConfig` micrometres, seconds and an A-scan rate.
//!
//! Each test loads the real recipe files from the repository, so a preset that
//! drifts from the contract fails here and not in the browser.
use sim::{KeyholeModel, SimConfig, LEGACY_ASCAN_RATE_HZ};
use std::path::PathBuf;

/// The demo shows 256 A-scans; defect windows must lie inside that span.
const DEMO_ASCANS: usize = 256;

fn repo_path(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(rel)
}

fn load(rel: &str) -> SimConfig {
    let text = std::fs::read_to_string(repo_path(rel)).unwrap_or_else(|e| panic!("{rel}: {e}"));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{rel}: {e}"))
}

fn coaxial() -> SimConfig {
    load("config/presets/coaxial-oct-250khz.json")
}

fn generic() -> SimConfig {
    load("config/presets/literature-generic.json")
}

fn legacy() -> SimConfig {
    load("config/sim.json")
}

#[test]
fn preset_coaxial_oct_parses_with_the_reference_physics() {
    let cfg = coaxial();
    let ph = cfg.physics.as_ref().expect("physics block");
    assert_eq!(ph.ascan_rate_hz, 250_000.0);
    assert_eq!(ph.axial_resolution_um, 12.0);
    assert_eq!(ph.depth_range_mm, [0.5, 5.0]);
    assert_eq!(ph.wavelength_nm, [820.0, 860.0]);
    assert!(
        ph.source.contains("docs/literature.md"),
        "source: {}",
        ph.source
    );
    assert!(!ph.name.is_empty() && !ph.source.is_empty());

    // nominal keyhole depth: depth0_bins * depth_bin_um, ~2 mm, inside the
    // declared 0.5-5.0 mm measuring range
    let nominal_um = ph.depth_um(cfg.depth0_bins);
    assert_eq!(nominal_um, cfg.depth0_bins * ph.depth_bin_um);
    assert!(
        (1500.0..=2500.0).contains(&nominal_um),
        "nominal {nominal_um} um"
    );
    let [lo_mm, hi_mm] = ph.depth_range_mm;
    assert!(lo_mm * 1000.0 <= nominal_um && nominal_um <= hi_mm * 1000.0);

    // peak geometry keeps the reference ratios (300 : 10 : 4 in config/sim.json)
    // and stays resolvable by the FFT chain: the peak, plus the model's
    // hard-coded +-30-bin spatter / +-20-bin humping excursions, lies inside
    // the 1024-bin depth profile and above the 40-bin near-DC peak gate.
    let reference = legacy();
    assert!(
        (cfg.peak_width_bins / cfg.depth0_bins - reference.peak_width_bins / reference.depth0_bins)
            .abs()
            < 1e-4
    );
    assert!(
        (cfg.osc_amp_bins / cfg.depth0_bins - reference.osc_amp_bins / reference.depth0_bins).abs()
            < 1e-4
    );
    let lo = cfg.depth0_bins - cfg.osc_amp_bins - 30.0;
    let hi = cfg.depth0_bins + cfg.osc_amp_bins + 30.0;
    assert!(
        lo > 40.0 && hi < 1024.0 * 0.9,
        "peak excursions {lo}..{hi} bins"
    );
    assert!(
        cfg.peak_width_bins >= 3.0,
        "peak narrower than 3 bins: {}",
        cfg.peak_width_bins
    );
}

#[test]
fn preset_literature_generic_parses_and_uses_the_cited_rate() {
    let cfg = generic();
    let ph = cfg.physics.as_ref().expect("physics block");
    // Brezan et al. 2023: 40 kHz acquisition, as stated in docs/literature.md
    assert_eq!(ph.ascan_rate_hz, 40_000.0);
    assert!(
        ph.source.contains("10.2351/7.0000803"),
        "source: {}",
        ph.source
    );
    // the cited entry is silent on these: left at 0, not invented
    assert_eq!(ph.axial_resolution_um, 0.0);
    assert_eq!(ph.wavelength_nm, [0.0, 0.0]);
    // reference bin geometry, 2 um per bin -> 600 um nominal
    let reference = legacy();
    assert_eq!(cfg.depth0_bins, reference.depth0_bins);
    assert_eq!(cfg.peak_width_bins, reference.peak_width_bins);
    assert_eq!(cfg.osc_amp_bins, reference.osc_amp_bins);
    assert_eq!(ph.depth_um(cfg.depth0_bins), 600.0);
    let [lo_mm, hi_mm] = ph.depth_range_mm;
    assert!(lo_mm * 1000.0 <= 600.0 && 600.0 <= hi_mm * 1000.0);
}

#[test]
fn preset_depth_um_and_time_s_are_exact() {
    // exact f32 products and quotients: no rounding, no hidden scale factor
    let t = coaxial().physics.unwrap();
    assert_eq!(t.depth_bin_um, 5.0);
    assert_eq!(t.depth_um(0.0), 0.0);
    assert_eq!(t.depth_um(1.0), 5.0);
    assert_eq!(t.depth_um(400.0), 2000.0);
    assert_eq!(t.depth_um(1024.0), 5120.0);
    assert_eq!(t.time_s(0), 0.0);
    assert_eq!(t.time_s(1), 0.000_004);
    assert_eq!(t.time_s(DEMO_ASCANS), 0.001_024);
    assert_eq!(t.time_s(250_000), 1.0);

    let g = generic().physics.unwrap();
    assert_eq!(g.depth_bin_um, 2.0);
    assert_eq!(g.depth_um(0.0), 0.0);
    assert_eq!(g.depth_um(300.0), 600.0);
    assert_eq!(g.depth_um(1024.0), 2048.0);
    assert_eq!(g.time_s(0), 0.0);
    assert_eq!(g.time_s(1), 0.000_025);
    assert_eq!(g.time_s(DEMO_ASCANS), 0.006_4);
    assert_eq!(g.time_s(40_000), 1.0);
}

#[test]
fn preset_models_speak_micrometres_on_the_preset_time_base() {
    for (cfg, rate, bin_um) in [(coaxial(), 250_000.0, 5.0), (generic(), 40_000.0, 2.0)] {
        let mut m = KeyholeModel::new(cfg);
        assert_eq!(m.ascan_rate_hz(), rate);
        assert_eq!(m.dt_s(), 1.0 / rate);
        assert_eq!(m.physics().map(|p| p.ascan_rate_hz), Some(rate as f32));
        assert_eq!(m.time_s(), 0.0);
        for _ in 0..DEMO_ASCANS {
            m.advance();
        }
        // 256 A-scans later the clock reads 256 / ascan_rate_hz
        let expected = DEMO_ASCANS as f64 / rate;
        assert!(
            (m.time_s() - expected).abs() < 1e-12,
            "{} vs {expected}",
            m.time_s()
        );
        // depth_um() is depth() scaled by the bin and nothing else
        let bins = m.depth();
        assert!(bins.is_finite() && bins > 1.0);
        assert_eq!(m.depth_um(), bins * bin_um);
    }
}

#[test]
fn preset_250khz_time_base_is_3_125_times_faster_than_the_legacy_one() {
    let mut fast = KeyholeModel::new(coaxial());
    let mut slow = KeyholeModel::new(legacy());
    assert_eq!(slow.ascan_rate_hz(), f64::from(LEGACY_ASCAN_RATE_HZ));
    assert_eq!(fast.ascan_rate_hz(), 250_000.0);
    for _ in 0..DEMO_ASCANS {
        fast.advance();
        slow.advance();
    }
    // per A-scan: (1 / 80 kHz) / (1 / 250 kHz) = 3.125
    let dt_ratio = slow.dt_s() / fast.dt_s();
    assert!((dt_ratio - 3.125).abs() < 1e-12, "dt ratio {dt_ratio}");
    let t_ratio = slow.time_s() / fast.time_s();
    assert!((t_ratio - 3.125).abs() < 1e-9, "time ratio {t_ratio}");
    assert!(
        (fast.time_s() - 0.001_024).abs() < 1e-12,
        "{}",
        fast.time_s()
    );
    assert!((slow.time_s() - 0.003_2).abs() < 1e-12, "{}", slow.time_s());
    // the model clock agrees with the physics helper
    let ph = coaxial().physics.unwrap();
    assert_eq!(ph.time_s(DEMO_ASCANS), fast.time_s() as f32);
}

#[test]
fn preset_config_sim_json_stays_legacy_without_physics() {
    let cfg = legacy();
    assert!(cfg.physics.is_none());
    let mut m = KeyholeModel::new(cfg);
    assert_eq!(m.ascan_rate_hz(), 80_000.0);
    assert_eq!(m.dt_s(), 1.0 / 80_000.0);
    assert!(m.physics().is_none());
    m.advance();
    // raw bins: no length scale without a physics block
    assert_eq!(m.depth_um(), m.depth());
    assert!(
        (240.0..=360.0).contains(&m.depth_um()),
        "depth {} bins",
        m.depth_um()
    );

    // a physics block that omits the datasheet figures still parses
    let partial: SimConfig = serde_json::from_str(
        r#"{"seed":1,"noise_amp":0.0,"dc_level":0.0,"peak_amp":1.0,
            "peak_width_bins":4.0,"depth0_bins":300.0,"osc_amp_bins":10.0,
            "osc_hz":120.0,"defects":[],
            "physics":{"name":"x","source":"y","ascan_rate_hz":250000.0,"depth_bin_um":5.0}}"#,
    )
    .unwrap();
    let ph = partial.physics.as_ref().unwrap();
    assert_eq!(ph.axial_resolution_um, 0.0);
    assert_eq!(ph.depth_range_mm, [0.0, 0.0]);
    assert_eq!(ph.wavelength_nm, [0.0, 0.0]);
    assert_eq!(KeyholeModel::new(partial).ascan_rate_hz(), 250_000.0);

    // an unusable rate falls back to the legacy time base instead of NaN time
    let bad: SimConfig = serde_json::from_str(
        r#"{"seed":1,"noise_amp":0.0,"dc_level":0.0,"peak_amp":1.0,
            "peak_width_bins":4.0,"depth0_bins":300.0,"osc_amp_bins":10.0,
            "osc_hz":120.0,"defects":[],
            "physics":{"name":"x","source":"y","ascan_rate_hz":0.0,"depth_bin_um":5.0}}"#,
    )
    .unwrap();
    assert_eq!(KeyholeModel::new(bad).ascan_rate_hz(), 80_000.0);
}

#[test]
fn preset_defect_windows_fit_the_demo_span_and_cover_all_four_kinds() {
    use sim::Defect;
    for (label, cfg) in [
        ("coaxial-oct-250khz", coaxial()),
        ("literature-generic", generic()),
    ] {
        let rate = f64::from(cfg.physics.as_ref().unwrap().ascan_rate_hz);
        let span = DEMO_ASCANS as f64 / rate;
        let mut kinds = Vec::new();
        for &(t0, t1, kind) in &cfg.defects {
            assert!(t0 < t1, "{label}: empty window [{t0}, {t1}]");
            assert!(
                t1 <= span,
                "{label}: window ending at {t1} s is outside the {span} s demo span"
            );
            // windows sit on A-scan boundaries of the preset's own rate
            assert!(
                (t0 * rate - (t0 * rate).round()).abs() < 1e-6,
                "{label}: {t0} s"
            );
            assert!(
                (t1 * rate - (t1 * rate).round()).abs() < 1e-6,
                "{label}: {t1} s"
            );
            if !kinds.contains(&kind) {
                kinds.push(kind);
            }
        }
        assert_eq!(
            kinds,
            vec![
                Defect::Spatter,
                Defect::Incomplete,
                Defect::Humping,
                Defect::Pore
            ],
            "{label}: defect kinds"
        );
    }
    // both presets stage the same timeline on the same A-scan indices
    let (a, b) = (coaxial(), generic());
    let (ra, rb) = (
        f64::from(a.physics.as_ref().unwrap().ascan_rate_hz),
        f64::from(b.physics.as_ref().unwrap().ascan_rate_hz),
    );
    for ((t0a, t1a, _), (t0b, t1b, _)) in a.defects.iter().zip(&b.defects) {
        assert!((t0a * ra - t0b * rb).abs() < 1e-6 && (t1a * ra - t1b * rb).abs() < 1e-6);
    }
}
