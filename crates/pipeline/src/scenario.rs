//! A seam to weld: the joint, the travel, and what goes wrong on the way.
//!
//! **A scenario is a stimulus, not a weld schedule.** `config/scenarios/*.json`
//! says which joint the seam is on, how long it is, how fast it travels, and
//! at which second which disturbance hits. It states no power, no feed rate and
//! no parameter set a machine could run: the disturbances exist so the closed
//! loop has something to answer, and every figure in a scenario file carries
//! its source in `notes` / `sources` (or says that the sources are silent).
//!
//! ```text
//! { "joint": "alcu-foil", "seam_mm": 4.2, "speed_mm_s": 175.0,
//!   "duration_s": 0.024, "tcrit_c": 65.0,
//!   "disturbances": [ { "at_s": 0.012, "kind": "thickness_step",
//!                       "amount": { "top_um": 400.0, "bottom_um": 216.0 } } ] }
//! ```
//!
//! `amount` is a number for a scalar disturbance (`power_drift`, `beam_offset`)
//! and an object for one that changes the joint (`thickness_step`, `material`,
//! `gap`) or schedules a depth excursion (`spatter`, `instability`: `amp_um` +
//! `freq_hz`, **both model choices** the scenario file labels — no paper in the
//! corpus states either). An unknown `kind` is refused by
//! [`crate::run_closed_loop`] rather than ignored: a scenario the model does not
//! understand must not silently run as an undisturbed seam.

use std::path::{Path, PathBuf};

use serde::Deserialize;

/// Where the scenario files live, relative to the repository root.
pub const SCENARIOS_DIR: &str = "config/scenarios";

/// One seam: the joint, the travel, the disturbances and the temperature limit.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Scenario {
    /// Name of the scenario, equal to its file stem (`thickness-step`).
    pub name: String,
    /// Joint the seam is welded on, as `config/joints/<name>.json`.
    pub joint: String,
    /// Length of the seam, in mm (`speed_mm_s * duration_s`).
    pub seam_mm: f64,
    /// Travel speed, in mm/s. **Constant per seam**: the loop actuates power,
    /// not travel, so the speed is a scenario constant and never a knob.
    pub speed_mm_s: f64,
    /// Length of the run in seconds.
    pub duration_s: f64,
    /// What hits the seam, and when.
    #[serde(default)]
    pub disturbances: Vec<Disturbance>,
    /// Cell-temperature limit of the verdict, in °C (`cell.tcrit_c`).
    pub tcrit_c: f64,
    /// Open-loop start before the loop engages, in seconds (0 for none).
    #[serde(default)]
    pub open_loop_warmup_s: f64,
    /// DOIs the scenario's figures come from.
    #[serde(default)]
    pub sources: Vec<String>,
    /// Free text: what the disturbance is, and what the source does not state.
    #[serde(default)]
    pub notes: String,
}

/// One disturbance: at `at_s`, something changes by `amount`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Disturbance {
    /// When it hits, in seconds from the start of the seam.
    pub at_s: f64,
    /// What kind (`thickness_step`, `material`, `gap`, `power_drift`,
    /// `beam_offset`, `spatter`, `instability`).
    pub kind: String,
    /// How much: a number for a scalar disturbance, an object for one that
    /// changes the joint.
    pub amount: serde_json::Value,
}

impl Scenario {
    /// Every scenario the model knows, as file stems, sorted.
    pub fn available(root: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(Self::dir(root))
            .map(|rd| {
                rd.filter_map(|e| e.ok())
                    .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
                    .filter_map(|e| {
                        e.path()
                            .file_stem()
                            .and_then(|s| s.to_str())
                            .map(str::to_string)
                    })
                    .collect()
            })
            .unwrap_or_default();
        names.sort();
        names
    }

    /// Load `config/scenarios/<name>.json` under `root`.
    ///
    /// Panics with the path when the file is missing or unparsable, and with
    /// the field's name when a required figure is not the finite positive
    /// number the model needs — never a default.
    pub fn load(name: &str, root: &Path) -> Scenario {
        let path = Self::dir(root).join(format!("{name}.json"));
        let text = std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("{}: the scenario file is missing ({e})", path.display()));
        let s: Scenario = serde_json::from_str(&text)
            .unwrap_or_else(|e| panic!("{}: not a valid scenario: {e}", path.display()));
        s.validate();
        s
    }

    /// Directory the scenario files live in under `root`.
    pub fn dir(root: &Path) -> PathBuf {
        root.join(SCENARIOS_DIR)
    }

    /// Refuse a scenario the model cannot run.
    pub fn validate(&self) {
        assert!(
            self.speed_mm_s.is_finite() && self.speed_mm_s > 0.0,
            "{}: speed_mm_s",
            self.name
        );
        assert!(
            self.duration_s.is_finite() && self.duration_s > 0.0,
            "{}: duration_s",
            self.name
        );
        assert!(
            self.seam_mm.is_finite() && self.seam_mm > 0.0,
            "{}: seam_mm",
            self.name
        );
        assert!(
            self.tcrit_c.is_finite() && self.tcrit_c > 0.0,
            "{}: tcrit_c",
            self.name
        );
        assert!(
            self.open_loop_warmup_s.is_finite() && self.open_loop_warmup_s >= 0.0,
            "{}: open_loop_warmup_s",
            self.name
        );
        assert!(
            self.open_loop_warmup_s < self.duration_s,
            "{}: an open-loop warm-up of {} s would leave no seam to close the loop on \
             (duration {} s)",
            self.name,
            self.open_loop_warmup_s,
            self.duration_s
        );
        for d in &self.disturbances {
            assert!(
                d.at_s.is_finite() && d.at_s >= 0.0 && d.at_s < self.duration_s,
                "{}: disturbance at {} s is outside the seam",
                self.name,
                d.at_s
            );
            assert!(
                !d.kind.is_empty(),
                "{}: a disturbance needs a kind",
                self.name
            );
        }
    }

    /// The disturbances that have fired by `t_s`, in file order.
    pub fn fired(&self, t_s: f64) -> impl Iterator<Item = &Disturbance> {
        self.disturbances.iter().filter(move |d| d.at_s <= t_s)
    }

    /// A number a scalar disturbance carries, or a panic naming the field.
    pub fn amount_f64(d: &Disturbance, field: &str) -> f64 {
        match &d.amount {
            serde_json::Value::Number(n) => n
                .as_f64()
                .unwrap_or_else(|| panic!("{}: '{field}' must be a number", d.kind)),
            serde_json::Value::Object(map) => match map.get(field).and_then(|v| v.as_f64()) {
                Some(v) => v,
                None => panic!("{}: the amount needs a numeric '{field}'", d.kind),
            },
            other => panic!(
                "{}: the amount must be a number or an object, got {other}",
                d.kind
            ),
        }
    }

    /// The DOIs a scenario cites, without duplicates.
    pub fn dois(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for doi in &self.sources {
            if !doi.is_empty() && !out.iter().any(|d| d == doi) {
                out.push(doi.clone());
            }
        }
        out
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn root() -> &'static Path {
        Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
    }

    #[test]
    fn every_scenario_loads_and_validates() {
        let names = Scenario::available(root());
        assert!(names.len() >= 5, "need >= 5 scenarios, got {names:?}");
        for name in &names {
            let s = Scenario::load(name, root());
            assert_eq!(&s.name, name);
            // seam_mm is the travel: the file cannot contradict itself.
            let travel = s.speed_mm_s * s.duration_s;
            assert!(
                (s.seam_mm - travel).abs() < 1e-6 * travel.max(1.0),
                "{name}: seam_mm {} vs speed x duration {travel}",
                s.seam_mm
            );
        }
    }

    #[test]
    #[test]
    fn the_spatter_scenario_schedules_a_labelled_depth_excursion() {
        let s = Scenario::load("spatter", root());
        assert_eq!(s.joint, "alcu-foil");
        assert_eq!(s.disturbances.len(), 1);
        let d = &s.disturbances[0];
        assert!(
            d.kind == "spatter" || d.kind == "instability",
            "the disturbance must be a spatter/instability one, got {}",
            d.kind
        );
        assert!((d.at_s - 0.008).abs() < 1e-12, "at ~8 ms: {}", d.at_s);
        let amp = Scenario::amount_f64(d, "amp_um");
        let freq = Scenario::amount_f64(d, "freq_hz");
        assert!(
            amp > 0.0 && amp < 100.0,
            "the amplitude must be a labelled model choice: {amp}"
        );
        assert!(
            freq > 0.0,
            "the frequency must be a labelled model choice: {freq}"
        );
        // A short seam on the battery tab: 175 mm/s x 24 ms = 4.2 mm.
        assert!((s.seam_mm - 4.2).abs() < 1e-9, "{}", s.seam_mm);
        assert!((s.duration_s - 0.024).abs() < 1e-12, "{}", s.duration_s);
        // The figures are carried in the ledger as labelled assumptions, so a
        // reader can find them without opening the scenario file.
        let ledger = sim::Sources::load();
        assert_eq!(ledger.value("spatter.excursion_amp_um"), amp);
        assert_eq!(ledger.value("spatter.osc_freq_hz"), freq);
        assert_eq!(
            ledger.doi("spatter.excursion_amp_um"),
            Some("10.3390/mi13111937")
        );
        // ... and the scenario cites that paper and the joint's.
        assert!(
            s.dois().iter().any(|d| d == "10.3390/mi13111937"),
            "{:?}",
            s.dois()
        );
        assert!(
            s.dois().iter().any(|d| d == "10.2351/7.0000336"),
            "{:?}",
            s.dois()
        );
        assert!(
            s.notes.to_lowercase().contains("model choice"),
            "the notes must say it"
        );
    }

    #[test]
    fn the_six_scenarios_the_task_names_exist() {
        let names = Scenario::available(root());
        for wanted in [
            "thickness-step",
            "cu-to-al",
            "gap",
            "power-drift",
            "open-warmup",
            "beam-offset",
        ] {
            assert!(
                names.iter().any(|n| n == wanted),
                "{wanted} missing: {names:?}"
            );
        }
    }

    #[test]
    fn the_thickness_step_is_a_joint_change() {
        let s = Scenario::load("thickness-step", root());
        assert_eq!(s.joint, "alcu-foil");
        assert_eq!(s.disturbances.len(), 1);
        let d = &s.disturbances[0];
        assert_eq!(d.kind, "thickness_step");
        assert_eq!(Scenario::amount_f64(d, "top_um"), 400.0);
        assert_eq!(Scenario::amount_f64(d, "bottom_um"), 225.0);
        assert!(d.at_s > 0.0 && d.at_s < s.duration_s);
        assert_eq!(s.open_loop_warmup_s, 0.0);
        assert_eq!(s.tcrit_c, 65.0);
        assert!(!s.notes.is_empty());
        assert!(!s.dois().is_empty(), "the scenario must cite its source");
    }

    #[test]
    fn a_scalar_disturbance_reads_its_amount() {
        let s = Scenario::load("beam-offset", root());
        let d = &s.disturbances[0];
        assert_eq!(d.kind, "beam_offset");
        assert_eq!(Scenario::amount_f64(d, "offset_um"), 34.0);
        let drift = Scenario::load("power-drift", root());
        assert_eq!(
            Scenario::amount_f64(&drift.disturbances[0], "offset_w"),
            -30.0
        );
        // A missing field is refused rather than defaulted.
        let bad = Disturbance {
            at_s: 0.0,
            kind: "beam_offset".to_string(),
            amount: serde_json::json!({"other": 1.0}),
        };
        assert!(std::panic::catch_unwind(|| Scenario::amount_f64(&bad, "offset_um")).is_err());
    }

    #[test]
    fn an_impossible_scenario_is_refused() {
        let base = Scenario::load("thickness-step", root());
        let mut warm = base.clone();
        warm.open_loop_warmup_s = warm.duration_s;
        assert!(std::panic::catch_unwind(|| warm.validate()).is_err());
        let mut late = base.clone();
        late.disturbances[0].at_s = late.duration_s;
        assert!(std::panic::catch_unwind(|| late.validate()).is_err());
        let mut slow = base.clone();
        slow.speed_mm_s = 0.0;
        assert!(std::panic::catch_unwind(|| slow.validate()).is_err());
        assert!(std::panic::catch_unwind(|| Scenario::load("no-such-scenario", root())).is_err());
    }
}
