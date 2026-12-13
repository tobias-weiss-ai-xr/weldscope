//! `e2e --physical2d`, end to end: the CLI flag, the report it prints, and the
//! refusals that keep the mode honest.
//!
//! The `--physical2d` mode closes the loop through the reduced-order
//! **2-D axisymmetric** model of `crates/multiphysics`
//! (`StationModel2D`) with the same chain, controller, actuator and window logic
//! as the default. These tests assert what that owes and nothing more: the flag
//! runs, the report is identifiable as the 2-D model's and as nothing else's,
//! and every KPI it prints is a finite number.
//!
//! **None of this validates a weld.** The 2-D model is reduced-order, its mesh is
//! not converged, it is anchored on no measured cross-section, and its KPIs are
//! relative statements about a controller on that model — comparable neither with
//! the empirical map's nor with the 1-D `--physical` mode's. It predicts no weld
//! penetration (`docs/design-fpga-ai.md` §24).

use std::process::Command;

/// Run `e2e` with `args` and return `(status, stdout)`.
fn e2e(args: &[&str]) -> (std::process::ExitStatus, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_e2e"))
        .args(args)
        .output()
        .expect("the e2e binary is built before its integration tests");
    (
        out.status,
        String::from_utf8(out.stdout).expect("e2e prints UTF-8"),
    )
}

/// The one JSON object `--report` prints on its last line — the thing the
/// acceptance gate parses.
fn report_json(args: &[&str]) -> serde_json::Value {
    let (status, stdout) = e2e(args);
    assert!(status.success(), "e2e {args:?} failed: {stdout}");
    let last = stdout.trim().lines().last().expect("a last line");
    serde_json::from_str(last).unwrap_or_else(|e| panic!("the last line is not JSON ({e}): {last}"))
}

/// The `--physical2d` run of the acceptance gate: one seam, the P controller,
/// finite KPIs, and a report that can be read as nothing but the 2-D model's.
#[test]
fn physical2d_runs_thickness_step_and_reports_finite_kpis() {
    let report = report_json(&[
        "--physical2d",
        "--scenario",
        "thickness-step",
        "--controller",
        "p",
        "--report",
    ]);

    // The model is named, in every field a reader might look at: a 2-D report can
    // never be mistaken for the map's, nor for the 1-D physical mode's.
    assert_eq!(report["model"], multiphysics::MODEL_NAME_2D);
    assert_eq!(report["plant"], multiphysics::MODEL_NAME_2D);
    assert_eq!(report["physical"], true);
    assert_eq!(report["scenario"], "thickness-step");
    assert_eq!(report["controller"], "p");
    assert_eq!(report["station"]["model"], multiphysics::MODEL_NAME_2D);
    assert_ne!(report["model"], multiphysics::MODEL_NAME);
    assert_ne!(report["model"], pipeline::LOOP_MODEL);

    // The same KPI shape as the map's and the 1-D mode's, every number finite.
    let kpis = report["kpis"]
        .as_object()
        .expect("the report carries a kpis object");
    let map = report_json(&[
        "--scenario",
        "thickness-step",
        "--controller",
        "p",
        "--report",
    ]);
    let map_kpis = map["kpis"].as_object().expect("the map's kpis");
    assert_eq!(
        kpis.len(),
        map_kpis.len(),
        "the 2-D mode must report the same KPI fields: {kpis:?}"
    );
    for (field, value) in kpis {
        if let Some(v) = value.as_f64() {
            assert!(v.is_finite(), "{field} is not finite: {v}");
        }
    }
    for field in [
        "in_tolerance_frac",
        "saturation_frac",
        "dark_frac",
        "mean_confidence",
    ] {
        let v = kpis[field]
            .as_f64()
            .unwrap_or_else(|| panic!("{field} is not a number"));
        assert!((0.0..=1.0).contains(&v), "{field} is not a fraction: {v}");
    }
    let samples = kpis["samples"].as_u64().expect("samples is a number");
    let windows = kpis["windows"].as_u64().expect("windows is a number");
    let window_frames = report["window_frames"].as_u64().expect("window_frames");
    assert!(samples > 0);
    assert_eq!(samples, windows * window_frames);
    assert_eq!(
        report["trace"].as_array().map(Vec::len),
        Some(windows as usize)
    );

    // The station snapshot reports the four quantities the 2-D model keeps apart
    // — the two the OCT loop reads and the two only a second dimension can give.
    let station = &report["station"];
    for field in [
        "keyhole_depth_um",
        "melt_pool_depth_um",
        "melt_pool_width_um",
        "keyhole_radius_um",
        "peak_temperature_c",
        "recoil_pressure_pa",
        "spatter_rate",
    ] {
        assert!(
            station[field].is_number(),
            "{field} is not a number: {station}"
        );
    }
    assert!(
        station["melt_pool_depth_um"].as_f64().unwrap()
            >= station["keyhole_depth_um"].as_f64().unwrap(),
        "the melt pool must be at least as deep as the keyhole: {station}"
    );

    // It keeps the disclaimers every report owes, and adds the 2-D ones.
    let disclaimer = report["disclaimer"].as_str().expect("a disclaimer");
    for owed in [
        "not a weld recipe",
        "RELATIVE",
        "NO PREDICTED WELD PENETRATION",
    ] {
        assert!(
            disclaimer.contains(owed),
            "the disclaimer must carry '{owed}'"
        );
    }
    // The criterion it cannot see is not evaluated, and the report says which.
    assert_eq!(report["kpis"]["temp_exceeded"], false);
    assert!(report["temp_criterion"]
        .as_str()
        .unwrap()
        .contains("NOT evaluated"));
    // Every DOI it cites is the ledger's own.
    let sources = sim::Sources::load();
    for doi in report["sources"].as_array().expect("a sources list") {
        let doi = doi.as_str().expect("a DOI");
        assert!(
            sources.keys().any(|k| sources.doi(k) == Some(doi)),
            "{doi} is not a DOI in config/sources.json"
        );
    }
}

/// The two reduced-order models are not one mode: `--physical2d` is refused next
/// to `--physical`, and next to the trial operating points that are written
/// against the empirical map.
#[test]
fn physical2d_is_refused_where_its_kpis_would_be_misread() {
    for args in [
        vec![
            "--physical",
            "--physical2d",
            "--scenario",
            "thickness-step",
            "--report",
        ],
        vec![
            "--physical2d",
            "--scenario",
            "spatter",
            "--spatter-trials",
            "3",
            "--report",
        ],
        vec![
            "--physical2d",
            "--scenario",
            "thickness-step",
            "--natural-trials",
            "3",
            "--report",
        ],
        vec![
            "--physical2d",
            "--scenario",
            "thickness-step",
            "--http-min-ms",
            "20",
            "--report",
        ],
    ] {
        let (status, stdout) = e2e(&args);
        assert!(
            !status.success(),
            "{args:?} must be refused, and printed: {stdout}"
        );
        assert!(
            !stdout.contains(multiphysics::MODEL_NAME_2D),
            "{args:?} printed a 2-D report instead of refusing: {stdout}"
        );
    }
    // And the default run is untouched by the flag's existence: the map, and not
    // a physical model.
    let map = report_json(&[
        "--scenario",
        "thickness-step",
        "--controller",
        "p",
        "--report",
    ]);
    assert_eq!(map["model"], pipeline::LOOP_MODEL);
    assert_eq!(map["physical"], false);
    assert_eq!(map["plant"], "empirical map");
    assert!(map["station"].is_null(), "the map has no field to report");
}
