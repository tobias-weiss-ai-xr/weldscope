//! `chain` — the downstream chain, end to end, in one model.
//!
//! **This is a model of the assumptions, not silicon and not a weld recipe.**
//! Every stage below already existed as its own crate with its own tests; what
//! this crate adds is the *composition*, so the project can show one A-scan
//! travelling the whole distance the design doc describes:
//!
//! ```text
//! frame -> simulate_spectrum -> depth_profile -> peak_bin ----> FeatureExtractor
//!         (fpgasim, §10 mesh)   (§11 profile)     |             (crates/features)
//!                                                 |                    |
//!                                            Option<f32>          features::to_vec
//!                                            (bins, or None            |
//!                                             for a dark A-scan)  ai::Classifier::predict
//!                                                                      |
//!                                                 class + confidence -> control::step
//!                                                                      |
//!                                                          ControlAction (W, mm/s)
//! ```
//!
//! [`run_chain`] runs that once per frame and returns one [`ChainStep`] per
//! frame. Nothing here is a measurement, a synthesis result or a validated
//! process window: the spectrum comes out of a mesh model, the profile out of
//! §11's extraction rule, the classifier out of `ai/weights.json` (a model
//! fitted elsewhere in this repository, not on data this crate produces), and
//! the action out of §15's chosen, uncalibrated law. The frames are the
//! *input* — no weld pool answers the action (§15.2), so this chain monitors
//! and decides; it does not close a physical loop.
//!
//! ## Units
//!
//! * **Depth is in bins** (the repo's own unit, `AGENTS.md`: micrometres exist
//!   only through a recipe's optional `physics` block, which this crate does
//!   not read). The sample pushed into the feature extractor is
//!   [`DepthProfile::peak_bin`] as an `f32` count of bins, exactly as
//!   `crates/features`'s own binary feeds [`features::peak_of`]'s bin index.
//!   `PENE_THRESH = 250.0` and `SPIKE_DELTA = 15.0` are therefore *bins* too,
//!   not micrometres, and no conversion is faked.
//! * **Confidence is unitless** in `0.0..=1.0` (the softmax probability of the
//!   predicted class), and exactly `0.0` while a frame has no verdict yet.
//! * **The action is a model operating point** in W and mm/s
//!   (`fpgasim::control::UNITS`): not a weld recipe, not a datasheet value.
//!
//! ```
//! use fpgasim::SimConfig;
//!
//! // 96 A-scans of a depth ramp crossing the target bin: the first 79 frames
//! // fill the 80-frame feature window, frame 79 closes it and gets a verdict.
//! let config = SimConfig::default();
//! let target = fpgasim::control::DEFAULT_TARGET_BIN;
//! let frames = fpgasim::control::ramp_frames(&config, target, 96);
//! let steps = chain::run_chain(&config, &frames, target);
//!
//! assert_eq!(steps.len(), 96);
//! assert!(steps[..79].iter().all(|s| s.class == "warmup" && s.features.is_none()));
//! assert!(steps[79].features.is_some());
//! assert_ne!(steps[79].class, "warmup");
//! assert!(chain::CLASSES.contains(&steps[79].class.as_str()));
//! ```

use fpgasim::control;
use fpgasim::{depth_profile, simulate_spectrum, DepthProfile, SimConfig};

// ---------------------------------------------------------------------------
// Contract constants (the live pipeline's own, not new tunables)
// ---------------------------------------------------------------------------

/// Feature window, in frames: the value the `features` service runs with
/// (`crates/features/src/main.rs`). A frame is one A-scan, so 80 frames of
/// feature latency at the A-scan rate in question — a modelling choice, not a
/// measured latency.
pub const WINDOW: usize = 80;

/// Penetration threshold of the feature extractor, in **bins** (see "Units"):
/// the fraction of a window's depth samples above this bin is `pene_ratio`.
pub const PENE_THRESH: f32 = 250.0;

/// Adjacent-sample delta above which a step counts as spatter, in **bins**.
pub const SPIKE_DELTA: f32 = 15.0;

/// The five classes of `ai/weights.json`, in the file's own order. Published so
/// a caller (or a test) can check that a verdict came from the model and was
/// not invented by this crate.
pub const CLASSES: [&str; 5] = ["humping", "incomplete", "ok", "pore", "spatter"];

/// Class reported for a frame that has no verdict yet: the feature window has
/// not closed (the first `WINDOW - 1` frames, and any frame after a window is
/// emitted while the next one fills). **Not one of the model's classes** and
/// carries `confidence = 0.0`, so it can never be mistaken for a prediction.
pub const WARMUP: &str = "warmup";

/// The classifier's weights, compiled in from `ai/weights.json` — the same file
/// the `ai` service loads at startup, so this crate cannot drift from it.
pub const WEIGHTS_JSON: &str = include_str!("../../../ai/weights.json");

/// Units label every JSON step carries (`fpgasim::control::UNITS`).
pub const UNITS: &str = control::UNITS;

/// Disclaimer every JSON report carries: what this chain is *not*.
pub const MODEL: &str = "chain of models on simulated A-scans — not silicon, not synthesis, \
                        not a measurement, not a weld recipe";

// ---------------------------------------------------------------------------
// The step
// ---------------------------------------------------------------------------

/// One frame's journey through the whole downstream chain.
///
/// `frame` is the index into the `frames` slice handed to [`run_chain`].
/// `peak_bin` / `peak_amp` are §11's peak of this frame's depth profile
/// (`(0, 0.0)` when the A-scan is dark — check `peak_amp > 0.0`, do not trust
/// `peak_bin == 0`, which is also a legal peak position). `features` is the
/// window the extractor emitted at this frame, or `None` while the window is
/// still filling; `class` / `confidence` are the classifier's verdict on that
/// window, or [`WARMUP`] / `0.0` when there is none. `action` is §15's
/// [`fpgasim::control::ControlAction`] for this frame's profile — a model operating point.
#[derive(Clone, Debug, PartialEq)]
pub struct ChainStep {
    /// Index of this frame in the input slice.
    pub frame: usize,
    /// Bin of the dominant peak of this frame's depth profile, or 0 when the
    /// A-scan is dark (see `peak_amp`).
    pub peak_bin: usize,
    /// Linear amplitude `|z|` at `peak_bin`, or 0.0 when there is no peak.
    pub peak_amp: f64,
    /// Features of the window this frame closed, or `None` before it closes.
    pub features: Option<features::Features>,
    /// Predicted class, or [`WARMUP`] when there is no verdict yet.
    pub class: String,
    /// Softmax probability of `class` in `0.0..=1.0`, or 0.0 during warmup.
    pub confidence: f32,
    /// §15's action for this frame's profile, in W and mm/s (model units).
    pub action: fpgasim::control::ControlAction,
}

impl ChainStep {
    /// The JSON object of this step: every field, with the feature vector and
    /// the action's own units spelled out, so nothing downstream can read a
    /// model operating point as a weld recipe.
    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "frame": self.frame,
            "peak_bin": self.peak_bin,
            "peak_amp": self.peak_amp,
            "has_peak": self.peak_amp > 0.0,
            "features": self.features.as_ref().map(features::to_vec),
            "class": self.class,
            "confidence": self.confidence,
            "action": self.action.to_json(),
            "units": UNITS,
        })
    }
}

// ---------------------------------------------------------------------------
// The chain
// ---------------------------------------------------------------------------

/// Run the downstream chain over a sequence of A-scans: **one
/// [`ChainStep`] per frame**.
///
/// Per frame: `simulate_spectrum` (§10 mesh, [`fpgasim::BASELINE_VARIANT`]) →
/// [`depth_profile`] (§11) → `peak_bin` as an `Option<f32>` depth sample in
/// bins (`None` for a dark A-scan) → [`features::FeatureExtractor::new`] with
/// the live pipeline's `80` frames / `250.0` / `15.0` → [`features::to_vec`]
/// → [`ai::Classifier::predict`] on `ai/weights.json` →
/// [`control::step`] against the model operating point
/// ([`control::BASE_POWER_W`] / [`control::BASE_SPEED_MM_S`]).
///
/// Frames whose window has not closed yet report `features = None`,
/// `class = "warmup"` and `confidence = 0.0`. A frame whose spectrum cannot be
/// turned into a profile (non-finite samples) is treated as a **dark A-scan**
/// — no peak, no depth sample, base action — instead of aborting the run, the
/// same degradation §15's `closed_loop` applies. The classifier is loaded once
/// per call, not once per frame.
///
/// An empty `frames` yields no steps. Panics if [`SimConfig::validate`]
/// rejects `config`, or if a frame does not hold exactly `config.n` samples —
/// the contract of [`simulate_spectrum`].
pub fn run_chain(config: &SimConfig, frames: &[Vec<f64>], target_bin: usize) -> Vec<ChainStep> {
    config
        .validate()
        .expect("run_chain needs a valid SimConfig");
    let classifier =
        ai::Classifier::load(WEIGHTS_JSON).expect("ai/weights.json is the model this repo ships");
    let mut extractor = features::FeatureExtractor::new(WINDOW, PENE_THRESH, SPIKE_DELTA);

    frames
        .iter()
        .enumerate()
        .map(|(i, frame)| {
            let spectrum = simulate_spectrum(config, frame);
            let profile = depth_profile(&spectrum).unwrap_or_else(|_| dark_profile());
            // The depth sample is the peak's bin, or nothing at all when the
            // A-scan is dark: an argmax out of silence would be a false depth.
            let sample = if profile.has_peak() {
                Some(profile.peak_bin as f32)
            } else {
                None
            };
            let features = extractor.push(sample);
            let (class, confidence) = match &features {
                Some(f) => classifier.predict(&features::to_vec(f)),
                None => (WARMUP.to_string(), 0.0),
            };
            let action = control::step(
                &profile,
                target_bin,
                control::BASE_POWER_W,
                control::BASE_SPEED_MM_S,
            );
            ChainStep {
                frame: i,
                peak_bin: profile.peak_bin,
                peak_amp: profile.peak_amp,
                features,
                class,
                confidence,
                action,
            }
        })
        .collect()
}

/// The JSON view of a whole chain run: every step with its units, the class
/// counts a reader of `--report` wants, and the disclaimer that keeps the run
/// from being read as a measurement.
pub fn report(steps: &[ChainStep]) -> serde_json::Value {
    let classes: Vec<serde_json::Value> = CLASSES
        .iter()
        .map(|c| {
            serde_json::json!({
                "class": c,
                "frames": steps.iter().filter(|s| s.class == *c).count(),
            })
        })
        .collect();
    serde_json::json!({
        "frames": steps.len(),
        "warmup": steps.iter().filter(|s| s.class == WARMUP).count(),
        "classified": steps.iter().filter(|s| s.class != WARMUP).count(),
        "with_peak": steps.iter().filter(|s| s.peak_amp > 0.0).count(),
        "held": steps.iter().filter(|s| s.action.defect.is_none()).count(),
        "corrected": steps.iter().filter(|s| s.action.defect.is_some()).count(),
        "classes": classes,
        "steps": steps.iter().map(ChainStep::to_json).collect::<Vec<_>>(),
        "units": UNITS,
        "model": MODEL,
    })
}

/// A profile with no bins and no peak: what a frame that cannot be turned into
/// a profile looks like to the rest of the chain.
fn dark_profile() -> DepthProfile {
    DepthProfile {
        bins: Vec::new(),
        peak_bin: 0,
        peak_amp: 0.0,
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use fpgasim::control::{ramp_frames, BASE_POWER_W, BASE_SPEED_MM_S, DEFAULT_TARGET_BIN};

    /// The default shape, where the crate's own stimulus peaks at bin 300 —
    /// deep enough that `PENE_THRESH = 250` bins is cleared, like a real weld.
    fn default_frames(frames: usize) -> Vec<Vec<f64>> {
        let config = SimConfig::default();
        ramp_frames(&config, DEFAULT_TARGET_BIN, frames)
    }

    /// A smaller, faster shape for the tests that only care about the shape of
    /// the chain (its ramp spans bins 36..84, all below the 250-bin threshold).
    fn small_frames(frames: usize) -> (SimConfig, Vec<Vec<f64>>) {
        let config = SimConfig {
            n: 256,
            tiles: 4,
            ..Default::default()
        };
        (config.clone(), ramp_frames(&config, 60, frames))
    }

    #[test]
    fn ninety_six_frames_yield_a_verdict_from_the_five_classes() {
        let config = SimConfig::default();
        let steps = run_chain(&config, &default_frames(96), DEFAULT_TARGET_BIN);
        assert_eq!(steps.len(), 96);
        let verdicts: Vec<&ChainStep> = steps.iter().filter(|s| s.class != WARMUP).collect();
        assert!(!verdicts.is_empty(), "96 frames must classify at least one");
        for s in &verdicts {
            assert!(
                CLASSES.contains(&s.class.as_str()),
                "class {} is not one of the model's five",
                s.class
            );
            assert!(s.features.is_some(), "a verdict needs a feature window");
        }
    }

    #[test]
    fn one_verdict_per_feature_window() {
        // Windows do not overlap: a verdict lands on the frame that closes
        // each 80-frame window and nowhere else, however long the run is.
        let config = SimConfig::default();
        let steps = run_chain(&config, &default_frames(192), DEFAULT_TARGET_BIN);
        let verdicts: Vec<usize> = steps
            .iter()
            .filter(|s| s.class != WARMUP)
            .map(|s| s.frame)
            .collect();
        assert_eq!(verdicts, vec![WINDOW - 1, 2 * WINDOW - 1]);
        assert_eq!(steps.iter().filter(|s| s.features.is_some()).count(), 2);
        for i in [WINDOW - 1, 2 * WINDOW - 1] {
            let f = steps[i].features.as_ref().unwrap();
            assert_eq!(features::to_vec(f).len(), 8);
            assert!(CLASSES.contains(&steps[i].class.as_str()));
        }
        // The two windows see different halves of the ramp, so their feature
        // vectors — and therefore their confidences — need not be equal.
        assert_ne!(steps[WINDOW - 1].features, steps[2 * WINDOW - 1].features);
    }

    #[test]
    fn confidence_is_a_probability() {
        let config = SimConfig::default();
        let steps = run_chain(&config, &default_frames(96), DEFAULT_TARGET_BIN);
        for s in &steps {
            assert!(s.confidence.is_finite(), "confidence must be finite");
            assert!(
                (0.0..=1.0).contains(&s.confidence),
                "confidence {} out of 0..1 at frame {}",
                s.confidence,
                s.frame
            );
            if s.class == WARMUP {
                assert_eq!(s.confidence, 0.0, "warmup carries no confidence");
            } else {
                assert!(s.confidence > 0.0, "a softmax probability is positive");
            }
        }
    }

    #[test]
    fn warmup_precedes_the_first_window() {
        let config = SimConfig::default();
        let steps = run_chain(&config, &default_frames(96), DEFAULT_TARGET_BIN);
        for s in &steps[..WINDOW - 1] {
            assert!(s.features.is_none(), "frame {} has no window yet", s.frame);
            assert_eq!(s.class, WARMUP);
            assert_eq!(s.confidence, 0.0);
        }
        let first = &steps[WINDOW - 1];
        assert!(first.features.is_some(), "frame 79 closes the first window");
        assert_ne!(first.class, WARMUP);
    }

    #[test]
    fn chain_is_deterministic() {
        let config = SimConfig::default();
        let frames = default_frames(96);
        let a = run_chain(&config, &frames, DEFAULT_TARGET_BIN);
        let b = run_chain(&config, &frames, DEFAULT_TARGET_BIN);
        assert_eq!(a, b, "the same frames must give the same chain");
        assert_eq!(a.len(), b.len());
        // Bit-identical, not merely equal: the JSON is what the gate reads.
        for (x, y) in a.iter().zip(&b) {
            assert_eq!(x.confidence.to_bits(), y.confidence.to_bits());
            assert_eq!(x.peak_amp.to_bits(), y.peak_amp.to_bits());
            assert_eq!(x.action, y.action);
        }
        assert_eq!(report(&a).to_string(), report(&b).to_string());
    }

    #[test]
    fn every_step_is_the_control_law_of_its_own_profile() {
        let config = SimConfig::default();
        let frames = default_frames(96);
        let steps = run_chain(&config, &frames, DEFAULT_TARGET_BIN);
        let actions = fpgasim::closed_loop(&config, &frames, DEFAULT_TARGET_BIN);
        assert_eq!(steps.len(), actions.len());
        for (s, a) in steps.iter().zip(&actions) {
            assert_eq!(s.action, *a, "frame {} disagrees with closed_loop", s.frame);
        }
    }

    #[test]
    fn features_are_the_extractor_s_own() {
        let config = SimConfig::default();
        let frames = default_frames(96);
        let steps = run_chain(&config, &frames, DEFAULT_TARGET_BIN);
        // Replay: the same peak bins through a fresh extractor must give the
        // same windows, i.e. the chain adds no state of its own.
        let mut fe = features::FeatureExtractor::new(WINDOW, PENE_THRESH, SPIKE_DELTA);
        for s in &steps {
            let again = fe.push(if s.peak_amp > 0.0 {
                Some(s.peak_bin as f32)
            } else {
                None
            });
            assert_eq!(s.features, again, "frame {}", s.frame);
        }
    }

    #[test]
    fn dark_frames_have_no_peak_and_hold_the_base_action() {
        let config = SimConfig::default();
        let dark = vec![vec![0.0; config.n]; 96];
        let steps = run_chain(&config, &dark, DEFAULT_TARGET_BIN);
        assert_eq!(steps.len(), 96);
        for s in &steps {
            assert_eq!(s.peak_amp, 0.0, "a dark A-scan has no peak");
            assert!(s.action.is_base(BASE_POWER_W, BASE_SPEED_MM_S));
            assert_eq!(s.action.defect, None);
            assert_eq!(
                (s.action.laser_power_w, s.action.speed_mm_s),
                (BASE_POWER_W, BASE_SPEED_MM_S)
            );
        }
        // The window of an all-dark stretch is all-None samples: it closes,
        // with every feature at zero, and the model still names a class —
        // which is exactly why a dark run must not be read as a verdict.
        assert!(steps[WINDOW - 1].features.is_some());
        let f = steps[WINDOW - 1].features.as_ref().unwrap();
        assert_eq!(features::to_vec(f), [0.0; 8]);
    }

    #[test]
    fn a_dark_frame_inside_a_run_degrades_instead_of_aborting() {
        let config = SimConfig::default();
        let mut frames = default_frames(96);
        frames[79] = vec![f64::NAN; config.n]; // cannot become a profile
        frames[40] = vec![0.0; config.n]; // silence: no peak above the floor
        let steps = run_chain(&config, &frames, DEFAULT_TARGET_BIN);
        assert_eq!(steps.len(), 96, "one bad frame must not end the run");
        assert_eq!(steps[79].peak_amp, 0.0);
        assert_eq!(steps[40].peak_amp, 0.0);
        assert!(steps[40].action.is_base(BASE_POWER_W, BASE_SPEED_MM_S));
        assert!(steps[79].action.is_base(BASE_POWER_W, BASE_SPEED_MM_S));
    }

    #[test]
    fn the_target_bin_moves_the_action() {
        let (config, frames) = small_frames(96);
        let steps = run_chain(&config, &frames, 60);
        // Every frame of this ramp has a peak, so every frame is a real
        // correction rather than a held base action.
        assert!(steps.iter().all(|s| s.peak_amp > 0.0));
        let on_target = run_chain(&config, &frames, 60);
        assert_eq!(steps, on_target);
        // Shift the target far above every peak: the weld reads as too
        // shallow, so the loop raises power and lowers speed.
        let shallow = run_chain(&config, &frames, 120);
        assert!(shallow
            .iter()
            .all(|s| s.action.defect.as_deref() == Some(control::DEFECT_SHALLOW)));
        assert!(shallow.iter().all(
            |s| s.action.laser_power_w > BASE_POWER_W && s.action.speed_mm_s < BASE_SPEED_MM_S
        ));
        // ... and far below every peak: the mirror image.
        let deep = run_chain(&config, &frames, 20);
        assert!(deep
            .iter()
            .all(|s| s.action.defect.as_deref() == Some(control::DEFECT_DEEP)));
        assert!(deep.iter().all(
            |s| s.action.laser_power_w < BASE_POWER_W && s.action.speed_mm_s > BASE_SPEED_MM_S
        ));
        // The profile, and therefore the verdict, does not depend on the target.
        for ((a, b), c) in steps.iter().zip(&shallow).zip(&deep) {
            assert_eq!(a.peak_bin, b.peak_bin);
            assert_eq!(a.peak_bin, c.peak_bin);
            assert_eq!(a.class, b.class);
            assert_eq!(a.class, c.class);
        }
    }

    #[test]
    fn the_ramp_drives_the_action_both_ways() {
        let (config, frames) = small_frames(96);
        let steps = run_chain(&config, &frames, 60);
        let raised = steps
            .iter()
            .filter(|s| s.action.laser_power_w > BASE_POWER_W)
            .count();
        let reduced = steps
            .iter()
            .filter(|s| s.action.laser_power_w < BASE_POWER_W)
            .count();
        assert!(
            raised > 0 && reduced > 0,
            "the ramp crosses the target: {raised} raised, {reduced} reduced"
        );
        // Power falls as the ramp deepens: it is a monotone stimulus, so the
        // law's output is monotone too (modulo the dead band).
        let powers: Vec<f64> = steps.iter().map(|s| s.action.laser_power_w).collect();
        assert!(
            powers.windows(2).all(|p| p[0] >= p[1]),
            "power must not rise as the keyhole deepens: {powers:?}"
        );
    }

    #[test]
    fn json_carries_its_units_and_its_disclaimer() {
        let config = SimConfig::default();
        let steps = run_chain(&config, &default_frames(96), DEFAULT_TARGET_BIN);
        let step = steps[WINDOW - 1].to_json();
        for key in [
            "frame",
            "peak_bin",
            "peak_amp",
            "features",
            "class",
            "confidence",
            "action",
        ] {
            assert!(step.get(key).is_some(), "step JSON lacks {key}");
        }
        assert_eq!(step["units"], UNITS);
        assert_eq!(step["action"]["units"], UNITS);
        let r = report(&steps);
        assert_eq!(r["frames"], 96);
        assert_eq!(r["steps"].as_array().unwrap().len(), 96);
        assert_eq!(r["units"], UNITS);
        let model = r["model"].as_str().unwrap();
        assert!(model.contains("not silicon") && model.contains("not a weld recipe"));
        assert!(UNITS.contains("not a weld recipe"));
    }

    #[test]
    fn empty_input_gives_no_steps() {
        let config = SimConfig::default();
        assert!(run_chain(&config, &[], DEFAULT_TARGET_BIN).is_empty());
        assert_eq!(report(&[])["frames"], 0);
    }

    #[test]
    #[should_panic(expected = "run_chain needs a valid SimConfig")]
    fn an_invalid_config_panics_like_the_rest_of_the_crate() {
        let bad = SimConfig {
            tiles: 5,
            ..Default::default()
        }; // 2048 % 5 != 0
        let _ = run_chain(&bad, &default_frames(1), DEFAULT_TARGET_BIN);
    }

    #[test]
    #[should_panic(expected = "exactly 2048 real samples")]
    fn a_wrong_length_frame_panics() {
        let config = SimConfig::default();
        let _ = run_chain(&config, &[vec![0.0; 1024]], DEFAULT_TARGET_BIN);
    }

    #[test]
    fn the_classifier_is_the_one_the_ai_crate_ships() {
        // The compiled-in weights are the repo's model: same classes, same
        // verdict as a fresh load of the file on disk.
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../ai/weights.json");
        let on_disk = std::fs::read_to_string(path).unwrap();
        assert_eq!(WEIGHTS_JSON, on_disk, "the compiled-in weights drifted");
        let a = ai::Classifier::load(WEIGHTS_JSON).unwrap();
        let b = ai::Classifier::load(&on_disk).unwrap();
        let f = [300.0, 0.0, 300.0, 300.0, 1.0, 0.0, 0.0, 0.0];
        assert_eq!(a.predict(&f), b.predict(&f));
    }
}
