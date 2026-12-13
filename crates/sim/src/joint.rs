//! A joint to weld: two sheets, their thicknesses and where the ledger says
//! those numbers come from.
//!
//! **A joint is geometry, not a weld recipe.** `config/joints/*.json` states
//! what is being welded — which sheet is on top, how thick each one is, and
//! what fraction of the bottom sheet the seam is supposed to penetrate. It
//! states no power, no speed and no weld schedule that a machine could run:
//! `nominal_power_w` / `speed_mm_s` are the *operating point the model starts
//! its controllers from*, and the file says where each figure comes from.
//!
//! Every numeric field a joint declares a `ledger_keys` mapping for is checked
//! against [`crate::Sources`] by [`Joint::verify`]: a joint file that drifts
//! from the provenance ledger is refused, so the geometry cannot become a
//! second, untracked source of numbers.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::sources::Sources;

/// Where the joint files live, relative to the repository root.
pub const JOINTS_DIR: &str = "config/joints";

/// Fraction of the bottom sheet the seam targets when a joint states none:
/// the middle of the acceptance window. **A model choice** — the corpus gives
/// no target percentage for the Al-Cu tab, so the model takes the centre
/// rather than inventing a figure and calling it sourced.
pub const DEFAULT_BOTTOM_PENETRATION_PCT: f64 = 50.0;

/// One joint, as `config/joints/<name>.json` states it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Joint {
    /// Name of the joint, equal to its file stem (`alcu-foil`).
    pub name: String,
    /// How the two sheets are joined (`lap`).
    pub architecture: String,
    /// Thickness of the top sheet, in µm.
    pub top_um: f64,
    /// What the top sheet is made of, as the source states it.
    pub top_material: String,
    /// Thickness of the bottom sheet, in µm.
    pub bottom_um: f64,
    /// What the bottom sheet is made of, as the source states it.
    pub bottom_material: String,
    /// Fraction of the bottom sheet the seam is meant to penetrate, in %.
    /// Defaults to the middle of the window when the joint states none.
    #[serde(default = "default_bottom_penetration_pct")]
    pub bottom_penetration_pct: f64,
    /// Operating point the model starts its controllers from, in W. **Not a
    /// weld recipe**: it is where the loop and the open loop both begin.
    #[serde(default)]
    pub nominal_power_w: f64,
    /// Travel speed of the seam, in mm/s.
    #[serde(default)]
    pub speed_mm_s: f64,
    /// Ledger keys this joint's figures must agree with, as
    /// `{"<field>": "<ledger key>"}`.
    #[serde(default)]
    pub ledger_keys: std::collections::BTreeMap<String, String>,
    /// DOIs the joint's figures come from.
    #[serde(default)]
    pub sources: Vec<String>,
    /// Free text: what the joint is, and what the source does not state.
    #[serde(default)]
    pub notes: String,
}

fn default_bottom_penetration_pct() -> f64 {
    DEFAULT_BOTTOM_PENETRATION_PCT
}

impl Joint {
    /// Load `config/joints/<name>.json` under `root`.
    ///
    /// Panics with the path when the file is missing or unparsable — the same
    /// fail-closed rule as the ledger: a joint the model cannot read is not
    /// silently replaced by a default one.
    pub fn load(name: &str, root: &Path) -> Joint {
        let path = root.join(JOINTS_DIR).join(format!("{name}.json"));
        Joint::from_path(&path)
    }

    /// Read a joint from an explicit path (panics with the path on failure).
    pub fn from_path(path: &Path) -> Joint {
        let text = std::fs::read_to_string(path)
            .unwrap_or_else(|e| panic!("{}: the joint file is missing ({e})", path.display()));
        serde_json::from_str(&text)
            .unwrap_or_else(|e| panic!("{}: not a valid joint: {e}", path.display()))
    }

    /// Directory the joint files live in under `root`.
    pub fn dir(root: &Path) -> PathBuf {
        root.join(JOINTS_DIR)
    }

    /// Total thickness of the joint, in µm: the deepest a keyhole can go
    /// before it has left the joint.
    pub fn total_um(&self) -> f64 {
        self.top_um + self.bottom_um
    }

    /// The acceptance window of the seam, in µm: `[top, top + bottom]`.
    ///
    /// The lower edge is "the top sheet is penetrated"; the upper edge is "the
    /// bottom sheet is not blown through". Its centre is the loop's target.
    pub fn window_um(&self) -> (f64, f64) {
        (self.top_um, self.total_um())
    }

    /// The depth the loop aims at, in µm: `top + pct% of bottom`.
    pub fn target_depth_um(&self) -> f64 {
        self.top_um + self.bottom_um * self.bottom_penetration_pct / 100.0
    }

    /// Refuse a joint whose declared figures disagree with the ledger.
    ///
    /// Every `ledger_keys` mapping is compared with the ledger's value; a
    /// mismatch (or an absent key) panics naming both, so a hand-edited joint
    /// file cannot quietly become a second source of constants.
    pub fn verify(&self, sources: &Sources) {
        assert!(
            self.top_um.is_finite() && self.top_um > 0.0,
            "{}: top_um",
            self.name
        );
        assert!(
            self.bottom_um.is_finite() && self.bottom_um >= 0.0,
            "{}: bottom_um",
            self.name
        );
        assert!(
            self.bottom_penetration_pct.is_finite()
                && (0.0..=100.0).contains(&self.bottom_penetration_pct),
            "{}: bottom_penetration_pct",
            self.name
        );
        assert!(
            self.nominal_power_w.is_finite() && self.nominal_power_w > 0.0,
            "{}: nominal_power_w",
            self.name
        );
        assert!(
            self.speed_mm_s.is_finite() && self.speed_mm_s > 0.0,
            "{}: speed_mm_s",
            self.name
        );
        for (field, key) in &self.ledger_keys {
            let mine = match field.as_str() {
                "top_um" => self.top_um,
                "bottom_um" => self.bottom_um,
                "bottom_penetration_pct" => self.bottom_penetration_pct,
                "nominal_power_w" => self.nominal_power_w,
                "speed_mm_s" => self.speed_mm_s,
                other => panic!("{}: unknown ledger mapping '{other}'", self.name),
            };
            let theirs = sources.value(key);
            assert!(
                (mine - theirs).abs() < 1e-9 * theirs.abs().max(1.0),
                "{}: {field} = {mine} disagrees with {key} = {theirs} in config/sources.json",
                self.name
            );
        }
    }

    /// The DOIs the joint cites, in file order, without duplicates.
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
    fn both_joints_load_and_match_the_ledger() {
        let sources = Sources::load();
        for name in ["alcu-foil", "busbar-21700"] {
            let j = Joint::load(name, root());
            assert_eq!(j.name, name);
            j.verify(&sources);
            assert!(j.total_um() > j.top_um);
            let (lo, hi) = j.window_um();
            assert!((lo - j.top_um).abs() < 1e-12 && (hi - j.total_um()).abs() < 1e-12);
        }
    }

    #[test]
    fn the_alcu_tab_is_sokolov_s_joint() {
        let j = Joint::load("alcu-foil", root());
        assert_eq!(j.architecture, "lap");
        assert_eq!((j.top_um, j.bottom_um), (450.0, 300.0));
        assert_eq!(j.total_um(), 750.0);
        assert_eq!(j.nominal_power_w, 650.0);
        assert_eq!(j.speed_mm_s, 175.0);
        // No target percentage is stated for the tab, so the model takes the
        // middle of the window and says so.
        assert_eq!(j.bottom_penetration_pct, DEFAULT_BOTTOM_PENETRATION_PCT);
        assert_eq!(j.target_depth_um(), 600.0);
        assert_eq!(j.dois(), vec!["10.2351/7.0000336".to_string()]);
    }

    #[test]
    fn the_busbar_is_kumar_s_joint() {
        let j = Joint::load("busbar-21700", root());
        assert_eq!((j.top_um, j.bottom_um), (900.0, 300.0));
        assert_eq!(j.bottom_penetration_pct, 63.0);
        assert!(
            (j.target_depth_um() - 1_089.0).abs() < 1e-9,
            "{}",
            j.target_depth_um()
        );
        assert_eq!(j.dois(), vec!["10.1016/j.jmrt.2024.10.012".to_string()]);
    }

    #[test]
    fn a_joint_that_drifts_from_the_ledger_is_refused() {
        let sources = Sources::load();
        let mut j = Joint::load("alcu-foil", root());
        j.top_um = 455.0;
        let err = std::panic::catch_unwind(|| j.verify(&sources));
        let msg = panic_message(err);
        assert!(
            msg.contains("top_um") && msg.contains("joint.alcu.top_um"),
            "{msg}"
        );
        // A non-finite thickness never gets as far as the ledger comparison.
        let mut k = Joint::load("alcu-foil", root());
        k.bottom_um = f64::NAN;
        assert!(std::panic::catch_unwind(|| k.verify(&sources)).is_err());
        // An unknown mapping is refused too, rather than ignored.
        let mut m = Joint::load("alcu-foil", root());
        m.ledger_keys
            .insert("nope".to_string(), "joint.alcu.top_um".to_string());
        assert!(std::panic::catch_unwind(|| m.verify(&sources)).is_err());
    }

    #[test]
    fn a_missing_joint_file_panics_with_its_path() {
        let err = std::panic::catch_unwind(|| Joint::load("no-such-joint", root()));
        let msg = panic_message(err);
        assert!(msg.contains("no-such-joint.json"), "{msg}");
    }

    fn panic_message<T: std::fmt::Debug>(err: std::thread::Result<T>) -> String {
        let payload = err.expect_err("the call must panic");
        payload
            .downcast_ref::<String>()
            .cloned()
            .or_else(|| payload.downcast_ref::<&str>().map(|s| s.to_string()))
            .unwrap_or_default()
    }
}
