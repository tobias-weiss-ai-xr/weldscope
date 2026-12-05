//! The material constants of the reduced-order model, and where each one
//! comes from.
//!
//! **Model-level only.** Nothing here is a measured property of any welded
//! foil, and nothing here predicts a weld penetration. The five thermal
//! constants of each partner (density, conductivity, specific heat, melting
//! point, latent heat of fusion) and its effective absorptivity are
//! `config/sources.json` entries — read through [`sim::Sources`], so a missing
//! entry is a panic that names the key, never a silent default. Every one of
//! them is `kind: assumption` today, because **the embedded 60-paper corpus is
//! silent on material properties**; [`Material::labels`] returns that
//! provenance with the numbers, so a report can print it next to them.
//!
//! Two numbers are **not** in the ledger and are labelled in-crate model
//! choices instead: the boiling point (the ledger has no `boiling` entry, and
//! this crate's file scope does not include `config/sources.json`) and the
//! solidification interval the enthalpy phase change spreads the latent heat
//! latent heat over. Both are constants of [`crate`] with a `why`, in the
//! spirit of `sim::AMBIENT_C`.
//!
//! ```
//! use multiphysics::Material;
//! use sim::Sources;
//!
//! let sources = Sources::load();
//! let al = Material::aluminium(sources);
//! assert!((al.melting_c - 660.0).abs() < 1e-9);
//! // Every constant carries a label, and the labels say "assumption".
//! let labels = al.labels(sources);
//! assert_eq!(labels.len(), Material::CONSTANTS);
//! assert!(labels.iter().all(|l| !l.note.is_empty()));
//! ```

use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde::Serialize;

use sim::Sources;

/// The `kind` (`sourced` / `derived` / `assumption`) of every ledger entry, by
/// key, parsed once from the compiled-in ledger.
///
/// [`Sources`] hands out values, units, DOIs and notes but not the `kind`, and
/// this crate does not reach into `sim` to change that; the label therefore
/// reads the kind where the ledger states it — in `config/sources.json` itself,
/// through [`sim::EMBEDDED`] — rather than restating it as a constant that
/// could drift from the file.
pub(crate) fn ledger_kinds() -> &'static BTreeMap<String, String> {
    static KINDS: OnceLock<BTreeMap<String, String>> = OnceLock::new();
    KINDS.get_or_init(|| {
        let json: serde_json::Value = serde_json::from_str(sim::EMBEDDED)
            .unwrap_or_else(|e| panic!("{}: not valid JSON: {e}", sim::LEDGER_PATH));
        let mut out = BTreeMap::new();
        if let Some(entries) = json.get("entries").and_then(|v| v.as_object()) {
            for (key, raw) in entries {
                if let Some(kind) = raw.get("kind").and_then(|v| v.as_str()) {
                    out.insert(key.clone(), kind.to_string());
                }
            }
        }
        out
    })
}

/// Boiling point of aluminium in °C, at ambient pressure.
///
/// **An in-crate model choice, not a ledger entry.** `config/sources.json`
/// carries no boiling point (its material set stops at the melting point and
/// the latent heat of fusion), so the value cannot be read from the ledger and
/// must not pretend it was. It matters only as the temperature at which the
/// model stops heating the material and starts calling it a vapour cavity —
/// the keyhole. Nominal pure-metal figure; not measured for any foil.
pub const ALUMINIUM_BOILING_C: f64 = 2470.0;

/// Boiling point of copper in °C, at ambient pressure.
///
/// **An in-crate model choice, not a ledger entry** — same reason as
/// [`ALUMINIUM_BOILING_C`].
pub const COPPER_BOILING_C: f64 = 2562.0;

/// Half-width of the solidification interval the latent heat is spread over,
/// in K: the phase change happens between `Tm - 15` and `Tm + 15`.
///
/// **An in-crate model choice.** The enthalpy form of the phase change needs a
/// finite interval; a pure metal has none (it melts at a point),
/// an alloy has one, and no paper in the corpus states the interval of the Al
/// 1050 or the Ni-plated Cu foil. The width is chosen to be a few grid cells'
/// worth of temperature so the latent-heat sink is resolved and not a step.
pub const MUSHY_HALF_WIDTH_C: f64 = 15.0;

/// One material constant with its provenance.
///
/// Returned by [`Material::labels`]: a report can print value, unit and the
/// ledger's own `assumption`/`evidence` text side by side, so no number ever
/// appears without its label.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ConstantLabel {
    /// Short field name (`rho_kg_m3`, `boiling_c`, ...).
    pub field: &'static str,
    /// The number the model uses.
    pub value: f64,
    /// Unit the value is stated in.
    pub unit: String,
    /// `assumption` / `derived` / `sourced` for a ledger entry,
    /// [`ConstantLabel::MODEL_CHOICE`] for an in-crate choice.
    pub kind: String,
    /// Ledger key, or an empty string for an in-crate model choice.
    pub key: String,
    /// The ledger's `assumption`/`evidence`/`derivation` text, or the `why` of
    /// the model choice.
    pub note: String,
}

impl ConstantLabel {
    /// The `kind` an in-crate model choice carries: a number the ledger has no
    /// entry for, with its reason stated in `note`.
    pub const MODEL_CHOICE: &'static str = "model choice";
}

/// One partner of the joint: its thermal constants and its absorptivity.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Material {
    /// `Al` or `Cu` — a label for reports, not an alloy designation.
    pub name: String,
    /// Density in kg/m³.
    pub rho_kg_m3: f64,
    /// Thermal conductivity in W/(m K), held constant (no temperature
    /// dependence: one `k` is what keeps the 1-D field explicit and stable).
    pub k_w_mk: f64,
    /// Specific heat capacity in J/(kg K), held constant.
    pub cp_j_kgk: f64,
    /// Melting point in °C: the solid/liquid phase change.
    pub melting_c: f64,
    /// Boiling point in °C: where the model stops heating and starts counting
    /// the material as a vapour cavity (the keyhole). In-crate model choice.
    pub boiling_c: f64,
    /// Latent heat of fusion in J/kg: the sink at the melt front.
    pub latent_j_kg: f64,
    /// Effective absorptivity: the fraction of the incident power the model
    /// deposits in this partner. Stands in for Fresnel absorption, multiple
    /// reflections inside the keyhole and plume attenuation, none of which the
    /// reduced-order model resolves.
    pub absorptivity: f64,
    /// The ledger key behind each field.
    pub sources: MaterialSources,
}

/// The ledger key behind every field of a [`Material`].
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct MaterialSources {
    /// Density entry (`material.al.rho_kg_m3`).
    pub rho: &'static str,
    /// Conductivity entry (`material.al.k_w_mk`).
    pub k: &'static str,
    /// Specific-heat entry (`material.al.cp_j_kgk`).
    pub cp: &'static str,
    /// Melting-point entry (`material.al.melting_c`).
    pub melting: &'static str,
    /// Latent-heat entry (`material.al.latent_j_kg`).
    pub latent: &'static str,
    /// Effective-absorptivity entry (`laser.absorptivity_al`).
    pub absorptivity: &'static str,
}

impl Material {
    /// How many constants one [`Material`] carries, i.e. how many labels
    /// [`Material::labels`] returns: five thermal entries, the absorptivity, the
    /// boiling point and the solidification half-width.
    pub const CONSTANTS: usize = 8;

    /// The aluminium partner, every thermal constant from the ledger.
    ///
    /// Panics naming the first absent key: a model that cannot find its
    /// constants is not built (see [`sim::Sources::value`]).
    pub fn aluminium(sources: &Sources) -> Material {
        Material {
            name: "Al".to_string(),
            rho_kg_m3: sources.value("material.al.rho_kg_m3"),
            k_w_mk: sources.value("material.al.k_w_mk"),
            cp_j_kgk: sources.value("material.al.cp_j_kgk"),
            melting_c: sources.value("material.al.melting_c"),
            boiling_c: ALUMINIUM_BOILING_C,
            latent_j_kg: sources.value("material.al.latent_j_kg"),
            absorptivity: sources.value("laser.absorptivity_al"),
            sources: MaterialSources {
                rho: "material.al.rho_kg_m3",
                k: "material.al.k_w_mk",
                cp: "material.al.cp_j_kgk",
                melting: "material.al.melting_c",
                latent: "material.al.latent_j_kg",
                absorptivity: "laser.absorptivity_al",
            },
        }
    }

    /// The copper partner, every thermal constant from the ledger.
    ///
    /// Panics naming the first absent key, like [`Material::aluminium`].
    pub fn copper(sources: &Sources) -> Material {
        Material {
            name: "Cu".to_string(),
            rho_kg_m3: sources.value("material.cu.rho_kg_m3"),
            k_w_mk: sources.value("material.cu.k_w_mk"),
            cp_j_kgk: sources.value("material.cu.cp_j_kgk"),
            melting_c: sources.value("material.cu.melting_c"),
            boiling_c: COPPER_BOILING_C,
            latent_j_kg: sources.value("material.cu.latent_j_kg"),
            absorptivity: sources.value("laser.absorptivity_cu"),
            sources: MaterialSources {
                rho: "material.cu.rho_kg_m3",
                k: "material.cu.k_w_mk",
                cp: "material.cu.cp_j_kgk",
                melting: "material.cu.melting_c",
                latent: "material.cu.latent_j_kg",
                absorptivity: "laser.absorptivity_cu",
            },
        }
    }

    /// Thermal diffusivity `k / (rho * cp)` in m²/s: the one number that sets
    /// how deep heat travels in a given time.
    pub fn thermal_diffusivity_m2_s(&self) -> f64 {
        self.k_w_mk / self.volumetric_heat_capacity_j_m3k()
    }

    /// Volumetric heat capacity `rho * cp` in J/(m³ K).
    pub fn volumetric_heat_capacity_j_m3k(&self) -> f64 {
        self.rho_kg_m3 * self.cp_j_kgk
    }

    /// Every constant of this material with its provenance, in field order.
    ///
    /// The six ledger-backed constants carry the ledger's own `kind`, `unit`
    /// and text, read from the compiled-in ledger; the boiling point and the
    /// solidification half-width carry [`ConstantLabel::MODEL_CHOICE`] and say
    /// why the ledger has no entry. Nothing is returned without a note, so a
    /// report can print the whole list and be done with provenance.
    pub fn labels(&self, sources: &Sources) -> Vec<ConstantLabel> {
        let mut out = Vec::with_capacity(Self::CONSTANTS);
        let mut push = |field: &'static str, value: f64, key: &'static str| {
            let kind = ledger_kinds().get(key).cloned().unwrap_or_default();
            out.push(ConstantLabel {
                field,
                value,
                unit: sources.unit(key).unwrap_or("").to_string(),
                kind,
                key: key.to_string(),
                note: sources.note(key).unwrap_or("").to_string(),
            });
        };
        push("rho_kg_m3", self.rho_kg_m3, self.sources.rho);
        push("k_w_mk", self.k_w_mk, self.sources.k);
        push("cp_j_kgk", self.cp_j_kgk, self.sources.cp);
        push("melting_c", self.melting_c, self.sources.melting);
        push("latent_j_kg", self.latent_j_kg, self.sources.latent);
        push("absorptivity", self.absorptivity, self.sources.absorptivity);
        out.push(ConstantLabel {
            field: "boiling_c",
            value: self.boiling_c,
            unit: "degC".to_string(),
            kind: ConstantLabel::MODEL_CHOICE.to_string(),
            key: String::new(),
            note: "In-crate model choice: config/sources.json has no boiling \
                   point, so the vapour-cavity temperature is a labelled \
                   nominal pure-metal figure and not a ledger entry. It is the \
                   temperature at which the model stops heating the material \
                   and calls it a keyhole; it is not measured for any foil."
                .to_string(),
        });
        out.push(ConstantLabel {
            field: "mushy_half_width_c",
            value: MUSHY_HALF_WIDTH_C,
            unit: "K".to_string(),
            kind: ConstantLabel::MODEL_CHOICE.to_string(),
            key: String::new(),
            note: "In-crate model choice: the enthalpy phase change needs a \
                   finite solidification interval and no paper in the corpus \
                   states one for either foil, so the latent heat is spread \
                   over Tm +- 15 K."
                .to_string(),
        });
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_partners_come_from_the_ledger() {
        let sources = Sources::load();
        let al = Material::aluminium(sources);
        let cu = Material::copper(sources);
        // The ledger's own Al/Cu figures, restated (not a validation).
        assert!((al.rho_kg_m3 - 2700.0).abs() < 1e-9);
        assert!((al.k_w_mk - 235.0).abs() < 1e-9);
        assert!((al.cp_j_kgk - 900.0).abs() < 1e-9);
        assert!((al.melting_c - 660.0).abs() < 1e-9);
        assert!((al.latent_j_kg - 397_000.0).abs() < 1e-6);
        assert!((al.absorptivity - 0.10).abs() < 1e-12);
        assert!((cu.rho_kg_m3 - 8960.0).abs() < 1e-9);
        assert!((cu.melting_c - 1085.0).abs() < 1e-9);
        assert!((cu.absorptivity - 0.05).abs() < 1e-12);
        // Copper couples worse in the near infrared: that qualitative fact is
        // the whole content of the two absorptivity entries.
        assert!(cu.absorptivity < al.absorptivity);
        // Physically ordered: each material boils above its melting point,
        // which is what makes a melt film below the keyhole possible at all.
        for m in [&al, &cu] {
            assert!(m.boiling_c > m.melting_c, "{}: Tboil > Tmelt", m.name);
            assert!(m.thermal_diffusivity_m2_s() > 0.0);
        }
        // Thermal diffusivity, k / (rho cp): aluminium's is the lower of the
        // two, because copper's conductivity gains more than its density costs.
        // The model's depth scales follow from these numbers, not from a fit.
        assert!((al.thermal_diffusivity_m2_s() - 235.0 / (2700.0 * 900.0)).abs() < 1e-15);
        assert!((cu.thermal_diffusivity_m2_s() - 385.0 / (8960.0 * 385.0)).abs() < 1e-15);
        assert!(cu.thermal_diffusivity_m2_s() > al.thermal_diffusivity_m2_s());
    }

    #[test]
    fn every_constant_is_labelled() {
        let sources = Sources::load();
        for m in [Material::aluminium(sources), Material::copper(sources)] {
            let labels = m.labels(sources);
            assert_eq!(labels.len(), Material::CONSTANTS, "{}", m.name);
            for l in &labels {
                assert!(!l.field.is_empty() && l.value.is_finite(), "{}", m.name);
                assert!(!l.kind.is_empty(), "{}: {} has no kind", m.name, l.field);
                assert!(!l.note.is_empty(), "{}: {} has no note", m.name, l.field);
                if l.kind == ConstantLabel::MODEL_CHOICE {
                    assert!(l.key.is_empty(), "a model choice claims no ledger key");
                } else {
                    assert!(
                        !l.key.is_empty(),
                        "{}: {} has no ledger key",
                        m.name,
                        l.field
                    );
                }
            }
            // The material set is `assumption`, not `sourced`: the corpus is
            // silent on material properties, and the labels must say so.
            let kinds: Vec<&str> = labels.iter().map(|l| l.kind.as_str()).collect();
            assert!(
                kinds
                    .iter()
                    .all(|k| *k == "assumption" || *k == ConstantLabel::MODEL_CHOICE),
                "{}: {kinds:?}",
                m.name
            );
        }
    }

    #[test]
    fn a_missing_ledger_key_stops_the_model() {
        // The real ledger minus one entry at a time: the material must refuse
        // to be built and name the key it could not find.
        for key in [
            "material.al.rho_kg_m3",
            "material.al.k_w_mk",
            "material.al.cp_j_kgk",
            "material.al.melting_c",
            "material.al.latent_j_kg",
            "laser.absorptivity_al",
            "material.cu.rho_kg_m3",
            "material.cu.k_w_mk",
            "material.cu.cp_j_kgk",
            "material.cu.melting_c",
            "material.cu.latent_j_kg",
            "laser.absorptivity_cu",
        ] {
            let mut json: serde_json::Value =
                serde_json::from_str(sim::EMBEDDED).expect("the embedded ledger parses");
            json["entries"]
                .as_object_mut()
                .expect("entries")
                .remove(key);
            let doctored = Sources::from_json_str(&json.to_string());
            let copper = key.starts_with("material.cu.") || key.ends_with("_cu");
            let err = std::panic::catch_unwind(|| {
                if copper {
                    Material::copper(&doctored)
                } else {
                    Material::aluminium(&doctored)
                }
            });
            let msg = panic_message(err);
            assert!(msg.contains(key), "missing {key}: {msg}");
        }
        // Untouched, both materials still build, so the test is not vacuous.
        let sources = Sources::load();
        assert_eq!(Material::aluminium(sources).name, "Al");
        assert_eq!(Material::copper(sources).name, "Cu");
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
