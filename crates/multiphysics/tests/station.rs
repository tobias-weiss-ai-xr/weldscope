//! The station's physical behaviour, end to end.
//!
//! These are the tests the model exists for: more power deepens the modelled
//! keyhole, more speed shallows it, the joint's thickness clamps the depth and
//! says so when the clamp binds, and every field the model exposes stays finite.
//! **None of them validates a weld**: they assert the shape of one reduced-order
//! energy balance built from labelled constants, and no number here is a
//! predicted penetration.

use multiphysics::{is_valid_scan, peak_bin, StationConfig, StationModel};
use sim::Sources;

/// The Al 450 µm / Cu 300 µm battery-tab joint of the ledger's anchor.
fn station() -> StationModel {
    StationModel::alcu_tab()
}

/// A lap joint of two aluminium-free partners is not what the corpus welds, so
/// every test uses the anchor's Al/Cu pair with the thickness under test.
fn joint(top_um: f64, bottom_um: f64) -> StationModel {
    StationModel::new(StationConfig::alcu_joint(top_um, bottom_um))
}

/// Settle the station at an operating point long enough for the field to reach
/// its quasi-steady state (the refresh time constant is `L/v` = 1.8 ms).
fn settled(power_w: f64, speed_mm_s: f64) -> StationModel {
    let mut m = station();
    m.advance_for_s(power_w, speed_mm_s, 0.25);
    m
}

#[test]
fn more_laser_power_deepens_the_keyhole() {
    // The anchor's travel speed, and a power sweep across and beyond the
    // published 650-800 W window.
    let mut last = 0.0f32;
    for power in [400.0, 500.0, 650.0, 800.0, 1_000.0, 1_200.0] {
        let m = settled(power, 175.0);
        let d = m.depth_um();
        assert!(d > last, "{power} W: {d} um did not deepen past {last} um");
        assert!(
            m.melt_pool_depth_um() >= d,
            "the melt pool cannot be shallower than the keyhole"
        );
        last = d;
    }
    // ... and the same statement at a second speed, so it is not a coincidence
    // of one operating point.
    let mut last = 0.0f32;
    for power in [650.0, 800.0, 1_200.0] {
        let m = settled(power, 350.0);
        let d = m.depth_um();
        assert!(
            d > last,
            "350 mm/s, {power} W: {d} um did not deepen past {last} um"
        );
        last = d;
    }
}

#[test]
fn higher_speed_shallows_the_keyhole() {
    // The sweep starts at 100 mm/s, above the corner where the modelled cavity
    // has already drilled through the aluminium and stalls at the copper: the
    // copper boils 92 K higher, so at slow speeds the depth saturates at the
    // interface instead of following the speed. That plateau is a statement of
    // the model, not a failure to respond, and it is asserted separately below.
    for power in [650.0, 800.0, 1_200.0] {
        let mut last = f32::MAX;
        for speed in [100.0, 175.0, 300.0, 600.0] {
            let m = settled(power, speed);
            let d = m.depth_um();
            assert!(
                d < last,
                "{power} W, {speed} mm/s: {d} um did not shallow below {last} um"
            );
            last = d;
        }
    }
}

#[test]
fn the_joint_thickness_clamps_the_depth_and_blow_through_says_so() {
    // A thin foil stack: 200 W of a 650 W beam is already more depth than the
    // joint has, so the clamp binds and the model reports a blow-through.
    let thin = joint(100.0, 100.0);
    let mut thin = thin;
    thin.advance_for_s(650.0, 175.0, 0.25);
    assert!(
        thin.blow_through(),
        "a 200 um joint must blow through at 650 W"
    );
    assert!(
        (thin.depth_um() - 200.0).abs() < 1.0,
        "clamped to the joint: {}",
        thin.depth_um()
    );

    // The anchor's own 750 um joint survives the same power ...
    let mut thick = station();
    thick.advance_for_s(650.0, 175.0, 0.25);
    assert!(!thick.blow_through(), "the 750 um joint must survive 650 W");
    assert!(thick.depth_um() < 750.0, "{}", thick.depth_um());
    // ... but not twice the power: the clamp is the joint's thickness, so more
    // power eventually leaves the joint, and the model says so instead of
    // reporting a depth it does not have.
    thick.advance_for_s(2_000.0, 175.0, 0.25);
    assert!(
        thick.blow_through(),
        "2 kW must blow through a 750 um joint"
    );
    assert!(
        (thick.depth_um() - 750.0).abs() < 1.0,
        "{}",
        thick.depth_um()
    );

    // A thick joint keeps its headroom: at the same power that blew through the
    // tab, the deep stack still has depth in hand and no blow-through.
    let mut deep = joint(900.0, 2_000.0);
    deep.advance_for_s(2_000.0, 175.0, 0.25);
    assert!(!deep.blow_through(), "a 2.9 mm joint must survive 2 kW");
    assert!(deep.depth_um() > 750.0, "{}", deep.depth_um());
    assert!(deep.depth_um() < 2_900.0, "{}", deep.depth_um());
}

#[test]
fn the_copper_interface_stalls_the_keyhole_at_slow_speeds() {
    // Below ~100 mm/s at 650 W the cavity is through the 450 um aluminium foil
    // and stops where the copper begins, because the copper does not boil until
    // 92 K higher: the depth saturates at the interface instead of tracking the
    // speed any further. Recorded so nobody reads the plateau as a dead model.
    for speed in [25.0, 50.0, 100.0] {
        let m = settled(650.0, speed);
        let d = m.depth_um();
        assert!(
            (430.0..=470.0).contains(&d),
            "{speed} mm/s: {d} um is not the interface plateau"
        );
        assert!(!m.blow_through(), "the copper still holds at {speed} mm/s");
        assert!(
            m.melt_pool_depth_um() > d,
            "the melt pool is through the copper"
        );
    }
}

#[test]
fn the_two_depths_stay_apart() {
    // The melt pool is the melting-point isotherm and the keyhole the boiling
    // isotherm, so the melt film between them is a real, non-negative layer —
    // never zero by construction, and never negative.
    for power in [650.0, 800.0, 1_200.0] {
        let m = settled(power, 175.0);
        let (keyhole, melt, film) = (m.depth_um(), m.melt_pool_depth_um(), m.melt_film_depth_um());
        assert!(keyhole > 0.0 && melt > 0.0, "{power} W: {keyhole} / {melt}");
        assert!(
            melt >= keyhole,
            "{power} W: melt {melt} < keyhole {keyhole}"
        );
        assert!(
            (film - (melt - keyhole)).abs() < 1.0,
            "film {film} vs {melt}-{keyhole}"
        );
        assert!(film >= 0.0, "negative melt film: {film}");
    }
    // Without a vapour cavity there is no keyhole to report, and the model says
    // so rather than reporting the melt depth as an OCT depth.
    let mut cold = station();
    cold.advance_for_s(0.0, 175.0, 0.05);
    assert_eq!(cold.depth_um(), 0.0);
    assert_eq!(cold.melt_pool_depth_um(), 0.0);
    assert_eq!(cold.melt_film_depth_um(), 0.0);
}

#[test]
fn the_fields_stay_finite_and_in_range() {
    let mut m = station();
    let mut profile_samples = 0;
    // A long run across the whole operating envelope, including steps the model
    // has no reason to like: every field must stay a finite, physical number.
    for step in 0..240 {
        let power = match step % 6 {
            0 => 0.0,
            1 => 400.0,
            2 => 800.0,
            3 => 1_500.0,
            4 => 2_500.0,
            _ => 650.0,
        };
        let speed = [25.0, 175.0, 600.0, 1_200.0][(step / 6) % 4];
        let scan = m.advance_with_input(power, speed);
        assert!(
            is_valid_scan(&scan, m.config().optics.bins()),
            "step {step}"
        );
        assert!(
            m.field().is_finite(),
            "step {step}: the field left the finite range"
        );
        let profile = m.temperature_profile_c(24);
        profile_samples += profile.len();
        assert_eq!(profile.len(), 24);
        for t in &profile {
            assert!(t.is_finite(), "step {step}: {t}");
            assert!(
                *t >= sim::AMBIENT_C as f32,
                "step {step}: {t} below ambient"
            );
            // Nothing is hotter than the hottest boiling point in the joint:
            // above it the model counts the material as vapour, not as a hotter
            // solid.
            assert!(*t <= 2_570.0, "step {step}: {t} above the boiling point");
        }
        let d = m.depth_um();
        assert!(
            d.is_finite() && (0.0..=750.0).contains(&d),
            "step {step}: depth {d}"
        );
        let melt = m.melt_pool_depth_um();
        assert!(
            melt.is_finite() && (0.0..=750.0).contains(&melt),
            "step {step}: melt {melt}"
        );
        assert!(m.temperature_c().is_finite());
        assert!(m.vapour_loss_w().is_finite() && m.vapour_loss_w() >= 0.0);
    }
    assert!(profile_samples > 0);
    // The run ended somewhere hot: the sweep is not vacuous.
    assert!(m.temperature_c() > 100.0, "{}", m.temperature_c());
}

#[test]
fn the_scan_is_finite_and_has_a_surface_reflection() {
    let mut m = station();
    for power in [0.0, 650.0, 800.0, 1_200.0] {
        let scan = m.advance_with_input(power, 175.0);
        let bins = m.config().optics.bins();
        assert_eq!(scan.len(), bins);
        assert!(is_valid_scan(&scan, bins), "every sample finite and >= 0");
        // The surface return is at bin 0, well above its neighbourhood, and the
        // keyhole bottom is the dominant peak once there is a keyhole.
        assert!(scan[0] > scan[8], "surface {} vs {}", scan[0], scan[8]);
        assert!(scan[0] > 0.1, "no surface return: {}", scan[0]);
        let peak = peak_bin(&scan).expect("a peak");
        if power >= 650.0 {
            assert!(peak > 0, "the keyhole reflection is not the peak: {peak}");
            let depth = f64::from(m.depth_um());
            assert!(
                (peak as f64 - depth / 4.0).abs() <= 2.0,
                "peak {peak} vs depth {depth}"
            );
        }
        // The last A-scan is what `scan()` hands back.
        assert_eq!(m.scan(), scan);
        // The noise-free reflectivity is the same picture without the floor.
        let r = m.reflectivity();
        assert!(r.iter().all(|v| v.is_finite() && *v >= 0.0));
        assert!(r[0] > 0.0);
    }
}

#[test]
fn the_station_answers_power_steps_and_remembers_its_keyhole() {
    // A step in power moves the depth, and the model does not jump: the keyhole
    // has to grow into fresh material at a finite speed and collapse at the
    // capillary time, so the depth is a state, not a lookup.
    let mut m = settled(650.0, 175.0);
    let before = m.depth_um();
    let first = {
        m.advance_with_input(1_200.0, 175.0);
        m.depth_um()
    };
    let after = {
        m.advance_for_s(1_200.0, 175.0, 0.05);
        m.depth_um()
    };
    assert!(
        after > before,
        "650 -> 1200 W must deepen: {before} -> {after}"
    );
    assert!(first >= before, "the first step must not shallow: {first}");
    assert!(
        first <= after,
        "the first step must not overshoot the steady state: {first} > {after}"
    );
    // Back down: the keyhole collapses.
    m.advance_for_s(300.0, 175.0, 0.05);
    assert!(
        m.depth_um() < after,
        "the keyhole did not collapse: {}",
        m.depth_um()
    );
    // Time advanced by exactly what was asked for.
    assert!(
        (m.time_s() - (0.25 + 0.001 + 0.05 + 0.05)).abs() < 1e-9,
        "{}",
        m.time_s()
    );
}

#[test]
fn every_constant_the_station_runs_on_is_labelled() {
    let m = station();
    let labels = m.provenance_labels(Sources::load());
    assert_eq!(labels.len(), 16, "two materials x eight constants");
    for l in &labels {
        assert!(
            !l.kind.is_empty() && !l.note.is_empty(),
            "{}: {}",
            l.field,
            l.kind
        );
    }
    // The material set is `assumption`, because the corpus is silent on
    // material properties — and the labels must say so, not dress it up.
    assert!(labels.iter().filter(|l| l.kind == "assumption").count() >= 12);
    assert!(labels
        .iter()
        .any(|l| l.field == "boiling_c" && l.key.is_empty()));
}

#[test]
fn the_station_reports_a_serialisable_status() {
    let mut m = station();
    m.advance_for_s(800.0, 175.0, 0.1);
    let status = m.status();
    assert_eq!(status.model, "multiphysics");
    assert_eq!(status.joint_um, (450.0, 300.0));
    let json = serde_json::to_value(&status).expect("serialises");
    for key in [
        "keyhole_depth_um",
        "melt_pool_depth_um",
        "melt_film_depth_um",
        "blow_through",
    ] {
        assert!(json.get(key).is_some(), "status is missing {key}");
    }
    assert!(json["model"].as_str().unwrap().contains("multiphysics"));
}
