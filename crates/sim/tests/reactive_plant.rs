//! The reactive plant: a keyhole that answers the laser.
//!
//! These are the plant-side tests of the E2E seam (`sim`'s public API only):
//! energy input drives the depth up and down, the plant lags a power step, the
//! joint clamps the depth, and a missing ledger key refuses to build a model.

use sim::{KeyholeModel, Physics, PlantConstants, SimConfig, Sources, EMBEDDED, SPEC_BINS};

/// A 250 kHz recipe with a length scale, on a 256-point spectrum — the shape a
/// closed loop can afford to run the whole chain on.
fn recipe() -> SimConfig {
    SimConfig {
        seed: 7,
        noise_amp: 4.0,
        dc_level: 50.0,
        peak_amp: 120.0,
        peak_width_bins: 5.333,
        depth0_bins: 400.0,
        osc_amp_bins: 0.0,
        osc_hz: 120.0,
        defects: vec![],
        surface_amp: 0.25,
        secondary_amp: 0.15,
        detector_noise_amp: 2.0,
        physics: Some(Physics {
            name: "test sensor".to_string(),
            source: "a test recipe, not a datasheet".to_string(),
            ascan_rate_hz: 250_000.0,
            axial_resolution_um: 12.0,
            depth_range_mm: [0.0, 1.024],
            wavelength_nm: [820.0, 860.0],
            depth_bin_um: 8.0,
        }),
    }
}

fn plant(top_um: f64, bottom_um: f64) -> KeyholeModel {
    let sources = Sources::load();
    let mut m = KeyholeModel::reactive(recipe(), sources, 256);
    m.set_joint(top_um, bottom_um);
    m
}

fn run(m: &mut KeyholeModel, power_w: f64, speed_mm_s: f64, frames: usize) {
    for _ in 0..frames {
        let _ = m.advance_with_input(power_w, speed_mm_s);
    }
}

/// Depth after `frames` A-scans at a constant operating point.
fn settled(m: &mut KeyholeModel, power_w: f64, speed_mm_s: f64, frames: usize) -> f64 {
    run(m, power_w, speed_mm_s, frames);
    m.true_depth_um()
}

#[test]
fn a_focal_offset_broadens_the_reflectors_by_bins() {
    let mut m = plant(450.0, 300.0);
    assert_eq!(m.defocus_width_bins(), 0.0, "focused by default");
    let width = m.set_defocus_um(20.0);
    // 20 um / 8 um per bin = 2.5 bins: a model choice, not a measured PSF.
    assert!((width - 2.5).abs() < 1e-6, "defocus width {width}");
    assert!((m.defocus_width_bins() - 2.5).abs() < 1e-6);
    // Negative/non-finite offsets are refused, not silently clamped.
    assert!(
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| m.set_defocus_um(-1.0))).is_err()
    );
    assert!(
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| m.set_defocus_um(f64::NAN)))
            .is_err()
    );
}

#[test]
fn the_reactive_plant_needs_a_length_scale() {
    let sources = Sources::load();
    let mut cfg = recipe();
    cfg.physics = None;
    let err = std::panic::catch_unwind(|| KeyholeModel::reactive(cfg, sources, 256));
    assert!(
        err.is_err(),
        "a recipe without a physics block has no length scale"
    );
    // A non-power-of-two spectrum length is refused too.
    let err = std::panic::catch_unwind(|| KeyholeModel::reactive(recipe(), sources, 200));
    assert!(err.is_err());
    // And a joint must be set before the plant can answer.
    let mut m = KeyholeModel::reactive(recipe(), sources, 256);
    let err = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        m.advance_with_input(650.0, 175.0)
    }));
    assert!(err.is_err(), "no joint, no answer");
    // The legacy path is untouched: `new` still builds the 2048-bin model.
    let legacy = KeyholeModel::new(recipe());
    assert_eq!(legacy.spectrum_bins(), SPEC_BINS);
}

#[test]
fn energy_input_drives_the_depth_up_and_down() {
    // A joint thick enough that the geometry clamp never binds (it is tested
    // separately): what is measured here is the map, not its clamp.
    const THICK: (f64, f64) = (450.0, 3_000.0);
    // Monotone in power: more watts, deeper keyhole.
    let mut last = f64::MIN;
    for w in [400.0, 650.0, 800.0, 1_000.0] {
        let mut m = plant(THICK.0, THICK.1);
        let d = settled(&mut m, w, 175.0, 2_000);
        assert!(d > last, "d_ss({w} W) = {d} did not rise above {last}");
        last = d;
    }
    // Monotone in speed: faster travel, shallower keyhole.
    let mut last = f64::MAX;
    for v in [50.0, 100.0, 175.0, 400.0] {
        let mut m = plant(THICK.0, THICK.1);
        let d = settled(&mut m, 650.0, v, 2_000);
        assert!(d < last, "d_ss({v} mm/s) = {d} did not fall below {last}");
        last = d;
    }
    // And a step in either direction moves the *same* keyhole: up when the
    // power rises, back down when it falls again.
    let mut m = plant(THICK.0, THICK.1);
    let d0 = settled(&mut m, 500.0, 175.0, 2_000);
    let d1 = settled(&mut m, 1_000.0, 175.0, 2_000);
    let d2 = settled(&mut m, 500.0, 175.0, 2_000);
    assert!(
        d1 > d0,
        "a power step up must deepen the keyhole: {d0} -> {d1}"
    );
    assert!(d2 < d1, "a power step down must shallow it: {d1} -> {d2}");
    assert!(
        (d2 - d0).abs() < 1e-6,
        "the plant must be reversible: {d0} vs {d2}"
    );
}

#[test]
fn the_plant_answers_a_power_step_with_a_lag() {
    const THICK: (f64, f64) = (450.0, 3_000.0);
    let mut m = plant(THICK.0, THICK.1);
    let d0 = settled(&mut m, 650.0, 175.0, 2_000);
    // One A-scan after the step the keyhole has moved, but not all the way:
    // that lag is the whole reason the closed loop is a control problem.
    let d_one = settled(&mut m, 1_200.0, 175.0, 1);
    let d_settled = settled(&mut m, 1_200.0, 175.0, 2_000);
    assert!(
        d_one > d0,
        "the keyhole must react within one A-scan: {d0} -> {d_one}"
    );
    assert!(
        d_one < d_settled,
        "but not instantly: {d_one} vs {d_settled}"
    );
    assert!(
        d_settled - d0 > 50.0,
        "the step must be visible: {d0} -> {d_settled}"
    );
    // The steady state is the map's own value, so the plant is not drifting.
    let d_ss = m.plant().d_ss_raw_um(1_200.0, 175.0);
    assert!(
        (d_settled - d_ss).abs() / d_ss < 1e-3,
        "{d_settled} vs {d_ss}"
    );
    // Collapsing is faster than growing: Kroos' capillary time against Semak's
    // growth front.
    let mut up = plant(THICK.0, THICK.1);
    let lo = settled(&mut up, 650.0, 175.0, 2_000);
    let up_one = settled(&mut up, 1_200.0, 175.0, 1);
    let mut down = plant(THICK.0, THICK.1);
    let hi = settled(&mut down, 1_200.0, 175.0, 2_000);
    let down_one = settled(&mut down, 650.0, 175.0, 1);
    assert!(
        (hi - down_one) > (up_one - lo),
        "collapse must outrun growth: {} vs {}",
        hi - down_one,
        up_one - lo
    );
}

#[test]
fn the_joint_clamps_the_depth_and_reports_blow_through() {
    // 750 um of joint, 2 kW of power: the keyhole leaves the joint.
    let mut m = plant(450.0, 300.0);
    let d = settled(&mut m, 2_000.0, 175.0, 2_000);
    assert!(m.blow_through(), "2 kW must blow through a 750 um joint");
    assert!(d <= 750.0 + 1e-9, "the depth cannot exceed the joint: {d}");
    // The same power on a joint that is thick enough is fine.
    let mut thick = plant(450.0, 2_000.0);
    let d = settled(&mut thick, 2_000.0, 175.0, 2_000);
    assert!(!thick.blow_through());
    assert!(d > 750.0, "an Al plate this thick has room: {d}");
    // Thinning the joint mid-seam pulls the keyhole back to its floor.
    let mut m = plant(450.0, 2_000.0);
    let before = settled(&mut m, 2_000.0, 175.0, 2_000);
    m.set_joint(450.0, 300.0);
    let after = settled(&mut m, 2_000.0, 175.0, 500);
    assert!(after < before, "{before} -> {after}");
    assert!(m.blow_through());
    // A joint with no bottom sheet at all has no depth to offer.
    let mut foil = plant(450.0, 0.0);
    let d = settled(&mut foil, 650.0, 175.0, 100);
    assert!((d - 450.0).abs() < 1e-9, "only the top sheet: {d}");
    assert!(foil.blow_through());
}

#[test]
fn the_thermal_state_lags_the_delivered_power() {
    let mut m = plant(450.0, 300.0);
    run(&mut m, 650.0, 175.0, 500);
    let t0 = m.peak_temp_c();
    // The plant's own anchor: the anchor power sits exactly at T_crit.
    assert!((t0 - m.plant().tcrit_c).abs() < 1e-9, "T(650 W) = {t0}");
    // More power, hotter; the rise is a 20 ms lag, not a jump.
    let t1 = {
        let _ = m.advance_with_input(1_200.0, 175.0);
        m.peak_temp_c()
    };
    assert!(t1 > t0, "power must heat the probe: {t0} -> {t1}");
    run(&mut m, 1_200.0, 175.0, 500);
    let t2 = m.peak_temp_c();
    assert!(t2 > t1, "and the lag must keep rising: {t1} -> {t2}");
    assert!(
        t2 > m.plant().tcrit_c,
        "no thermal headroom above the anchor: {t2}"
    );
    // Less power cools it again.
    run(&mut m, 400.0, 175.0, 500);
    assert!(m.peak_temp_c() < t2);
}

#[test]
fn a_beam_offset_kills_the_keyhole_but_not_the_detector_noise() {
    let mut m = plant(450.0, 300.0);
    let loud = m.advance_with_input(650.0, 175.0);
    m.set_measurement_gain(0.0);
    let dark = m.advance_with_input(650.0, 175.0);
    assert_eq!(loud.len(), 256);
    let peak = |s: &[f32]| s.iter().fold(0.0f32, |a, v| a.max(v.abs()));
    // A dark A-scan is no longer silent: the detector keeps adding its own
    // noise, which the measurement gain deliberately does not scale. What is
    // gone is the keyhole return — and it is gone by two orders of magnitude,
    // not merely "quieter": nothing is left but the detector floor.
    assert!(
        peak(&dark) > 0.0,
        "detector noise must survive a dark A-scan"
    );
    assert!(
        peak(&dark) < 0.05 * peak(&loud),
        "the keyhole return must be gone, not dimmed: {} vs {}",
        peak(&dark),
        peak(&loud)
    );
    // The detector floor is the recipe's own amplitude, not a leftover signal.
    let rms =
        |s: &[f32]| (s.iter().map(|v| *v as f64 * *v as f64).sum::<f64>() / s.len() as f64).sqrt();
    assert!(
        (rms(&dark) - 2.0).abs() < 0.5,
        "a dark A-scan is the detector noise alone: rms {}",
        rms(&dark)
    );
    // A partial offset scales the return, not the depth: the keyhole is still
    // where it was, only dimmer.
    m.set_measurement_gain(0.5);
    let dim = m.advance_with_input(650.0, 175.0);
    assert!(
        peak(&dim) > 0.0 && peak(&dim) <= peak(&loud),
        "{}",
        peak(&dim)
    );
    assert!(m.true_depth_um() > 0.0);
    assert_eq!(m.measurement_gain(), 0.5);
}

#[test]
fn the_ascan_is_a_zero_mean_wavepacket_at_the_keyhole() {
    let mut m = plant(450.0, 300.0);
    let s = m.advance_with_input(650.0, 175.0);
    let peak = s.iter().fold(0.0f32, |a, v| a.max(v.abs()));
    assert!(
        peak > 100.0,
        "the keyhole return must be visible: peak {peak}"
    );
    // No *legacy* DC pedestal (that one belongs to `advance()`): the only DC
    // term here is the surface reflection, because a reflector at depth bin 0
    // *is* a constant. Its amplitude is the recipe's `surface_amp * peak_amp`.
    let mean = s.iter().map::<f32, _>(|v| *v).sum::<f32>() / s.len() as f32;
    let surface = 0.25 * 120.0f32;
    assert!(
        (mean - surface).abs() < 0.05 * surface,
        "the surface reflection is the A-scan's one DC term: mean {mean} vs {surface}"
    );
    assert!(
        surface < 0.05 * peak,
        "and it must stay small next to the return"
    );
    // ... a signed interferogram, and a *compact* wavepacket: a narrow depth
    // reflectivity inverse-transforms into a few cycles straddling sample 0
    // (the transform is circular, so it wraps: sample 255 is its other half),
    // leaving the middle of the A-scan quiet.
    assert!(s.iter().any(|v| *v < 0.0), "an interferogram is signed");
    let at = s.iter().position(|v| v.abs() == peak).expect("a peak");
    assert!(
        at < 16 || at > 240,
        "a point reflector is a compact wavepacket: peak at {at}"
    );
    assert!(
        s[128].abs() < 0.01 * peak,
        "the middle of the A-scan must be quiet: {} vs {peak}",
        s[128]
    );
    // Depth bin 8 um: the keyhole at ~640 um sits near bin 80 of 128.
    let z = m.true_depth_um() / 8.0;
    assert!(
        (60.0..100.0).contains(&z),
        "the keyhole must be in range: bin {z}"
    );
}

#[test]
fn a_missing_ledger_key_panics_out_of_new() {
    // The real ledger minus one required key: the model must refuse to be
    // built, naming the key. This is the fail-closed contract of `new`.
    for key in PlantConstants::REQUIRED {
        let doctored = ledger_without(key);
        let sources = Sources::from_json_str(&doctored);
        assert!(
            sources.doi(key).is_none(),
            "{key}: the doctored ledger still has it"
        );
        let err = std::panic::catch_unwind(|| KeyholeModel::with_sources(recipe(), &sources));
        let msg = panic_message(err);
        assert!(msg.contains(key), "missing {key}: {msg}");
        assert!(
            msg.contains("sources.json"),
            "the panic must name the ledger: {msg}"
        );
    }
    // The untouched ledger builds, so the test is not vacuous.
    let sources = Sources::from_json_str(EMBEDDED);
    let m = KeyholeModel::with_sources(recipe(), &sources);
    assert_eq!(m.spectrum_bins(), SPEC_BINS);
    assert_eq!(m.depth_bin_um(), Some(8.0));
    assert_eq!(m.joint_um(), (0.0, 0.0));
}

/// `config/sources.json` with one entry removed (JSON-aware, so the test cannot
/// be defeated by the file's formatting).
fn ledger_without(key: &str) -> String {
    let mut json: serde_json::Value = serde_json::from_str(EMBEDDED).expect("ledger parses");
    json["entries"]
        .as_object_mut()
        .expect("entries object")
        .remove(key);
    serde_json::to_string(&json).expect("re-serialise")
}

fn panic_message<T>(err: std::thread::Result<T>) -> String {
    let payload = match err {
        Ok(_) => panic!("the call must panic"),
        Err(payload) => payload,
    };
    payload
        .downcast_ref::<String>()
        .cloned()
        .or_else(|| payload.downcast_ref::<&str>().map(|s| s.to_string()))
        .unwrap_or_default()
}

#[test]
fn keyhole_lag_and_fluctuation_are_labelled_model_choices() {
    let mut m = plant(450.0, 300.0);
    assert_eq!(m.keyhole_lag_um(175.0), 0.0, "lag is off by default");
    m.set_keyhole_lag_um_per_mm_s(0.10);
    assert!((m.keyhole_lag_um(175.0) - 17.5).abs() < 1e-9);
    assert!((m.keyhole_lag_um(800.0) - 80.0).abs() < 1e-9);

    m.set_keyhole_fluctuation_std_um(20.0);
    let f = m.keyhole_fluctuation_um(0);
    assert!(f.abs() <= 20.0);

    assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        m.set_keyhole_lag_um_per_mm_s(-1.0)
    }))
    .is_err());
    assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        m.set_keyhole_fluctuation_std_um(f64::NAN)
    }))
    .is_err());
}

#[test]
fn keyhole_lag_reduces_the_shown_depth_at_speed() {
    let mut m = plant(450.0, 300.0);
    m.set_keyhole_lag_um_per_mm_s(0.10);
    run(&mut m, 650.0, 175.0, 2_000);
    let shown = m.true_depth_um();
    let map = m.map_depth_um();
    assert!(
        (shown - (map - 17.5)).abs() < 1e-6,
        "shown {shown}, map {map}"
    );
}

#[test]
fn keyhole_fluctuation_spreads_the_shown_depth_without_changing_the_map() {
    let mut m = plant(450.0, 300.0);
    m.set_keyhole_fluctuation_std_um(20.0);
    let mut lo = f64::MAX;
    let mut hi = f64::MIN;
    for _ in 0..400 {
        let _ = m.advance_with_input(650.0, 175.0);
        let d = m.true_depth_um();
        lo = lo.min(d);
        hi = hi.max(d);
    }
    assert!(hi - lo > 0.0, "fluctuation should spread the shown depth");
    assert!(lo >= m.map_depth_um() - 20.0 - 1e-6);
    assert!(hi <= m.map_depth_um() + 20.0 + 1e-6);
}
