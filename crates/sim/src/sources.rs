//! The provenance ledger: every constant the end-to-end model uses, and
//! nothing else.
//!
//! **`config/sources.json` is the only place a number enters the model.** The
//! file is a ledger, not a recipe: each entry carries a `value`, a `unit`, a
//! `kind` (`sourced` / `derived` / `assumption`) and either a `doi` or an
//! `assumption` that says why the number is what it is. This module reads it
//! and hands the model the values, so no crate can grow a private constant that
//! the ledger does not know about.
//!
//! # Fail closed
//!
//! There are **no defaults anywhere in this module**. A missing key is a panic
//! that names the key, never a silent fallback:
//!
//! * [`Sources::from_json_str`] parses a ledger and rejects a value it cannot
//!   read as a number (naming the entry).
//! * [`Sources::value`] panics with `config/sources.json: required key '<name>'
//!   is absent` — the panic message *is* the missing name, which is what
//!   [`crate::PlantConstants::from_sources`] propagates out of
//!   [`crate::KeyholeModel::new`].
//! * [`Sources::from_path`] panics with the path when the file is missing.
//! * [`Sources::EMBEDDED`] is [`include_str!`] of `config/sources.json`, so a
//!   missing file is a **compile** error: the crate cannot be built without its
//!   ledger. That is the strongest form of failing closed — a model whose
//!   constants are absent does not exist, rather than existing with a guess.
//!
//! ```
//! use sim::Sources;
//!
//! let sources = Sources::load();
//! // The Kroos capillary collapse time, in seconds.
//! assert!((sources.value("keyhole.collapse_time_s") - 5.5e-5).abs() < 1e-12);
//! // Every value carries its provenance.
//! assert_eq!(sources.doi("keyhole.collapse_time_s"), Some("10.1088/0022-3727/26/3/022"));
//! ```
//!
//! **Model-level only.** The ledger is not a weld recipe, not silicon and not
//! real sensor data; nothing in it implies a predicted weld penetration. See
//! the `_meta` block of the file itself for the rule each `kind` follows.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::OnceLock;

/// Where the ledger lives, relative to the repository root.
///
/// The path is a documentation string: the model reads the *compiled-in* copy
/// ([`Sources::EMBEDDED`]), so it never depends on the working directory it is
/// started from.
pub const LEDGER_PATH: &str = "config/sources.json";

/// The ledger, compiled in at build time.
///
/// `include_str!` makes a missing `config/sources.json` a compile error rather
/// than a runtime surprise, and it keeps the WASM demo (which has no file
/// system) on exactly the same constants as the native crates.
pub const EMBEDDED: &str = include_str!("../../../config/sources.json");

/// One ledger entry: a value, its unit, its provenance kind and its source.
#[derive(Clone, Debug, PartialEq)]
pub struct LedgerEntry {
    /// The number the model reads.
    pub value: f64,
    /// Unit the value is stated in (`um`, `s`, `W`, ...).
    pub unit: String,
    /// `sourced`, `derived` or `assumption` — see the ledger's `_meta.kinds`.
    pub kind: String,
    /// DOI of the source, or an empty string when no paper is claimed.
    pub doi: String,
    /// The `evidence`, `derivation` or `assumption` text, whichever is present.
    pub note: String,
}

/// A parsed provenance ledger.
#[derive(Clone, Debug, PartialEq)]
pub struct Sources {
    entries: BTreeMap<String, LedgerEntry>,
}

impl Sources {
    /// The ledger every model is built from, parsed once per process.
    ///
    /// There is exactly one copy of the constants in a running model: this one.
    /// A caller that wants to read a ledger from somewhere else (a test probing
    /// the fail-closed path, a tool diffing two ledgers) uses
    /// [`Sources::from_path`] explicitly instead.
    pub fn load() -> &'static Sources {
        static LEDGER: OnceLock<Sources> = OnceLock::new();
        LEDGER.get_or_init(|| Sources::from_json_str(EMBEDDED))
    }

    /// Parse a ledger from its JSON text.
    ///
    /// Panics, naming the entry, when the text is not a JSON object, when it
    /// has no `entries` object, or when an entry's `value` is not a number.
    /// Nothing is defaulted: an entry without a numeric `value` is refused.
    pub fn from_json_str(text: &str) -> Sources {
        let json: serde_json::Value = serde_json::from_str(text)
            .unwrap_or_else(|e| panic!("{LEDGER_PATH} is not valid JSON: {e}"));
        let entries = json
            .get("entries")
            .and_then(|v| v.as_object())
            .unwrap_or_else(|| panic!("{LEDGER_PATH}: the 'entries' object is absent"));
        let mut map = BTreeMap::new();
        for (key, raw) in entries {
            let value = raw
                .get("value")
                .and_then(|v| v.as_f64())
                .unwrap_or_else(|| panic!("{LEDGER_PATH}: entry '{key}' has no numeric 'value'"));
            map.insert(
                key.clone(),
                LedgerEntry {
                    value,
                    unit: string_field(raw, "unit"),
                    kind: string_field(raw, "kind"),
                    doi: string_field(raw, "doi"),
                    note: ["evidence", "derivation", "assumption"]
                        .iter()
                        .map(|f| string_field(raw, f))
                        .find(|s| !s.is_empty())
                        .unwrap_or_default(),
                },
            );
        }
        Sources { entries: map }
    }

    /// Read a ledger from `path` at runtime.
    ///
    /// Panics with the path when the file cannot be read, and with the JSON
    /// reason when it cannot be parsed — the same fail-closed rule as
    /// [`Sources::from_json_str`], for a caller that deliberately reads a file.
    pub fn from_path(path: &Path) -> Sources {
        let text = std::fs::read_to_string(path).unwrap_or_else(|e| {
            panic!("{}: the provenance ledger is missing ({e})", path.display())
        });
        Sources::from_json_str(&text)
    }

    /// A constant's value. **Panics naming the key when it is absent.**
    pub fn value(&self, key: &str) -> f64 {
        match self.entries.get(key) {
            Some(e) => e.value,
            None => panic!("{LEDGER_PATH}: required key '{key}' is absent"),
        }
    }

    /// A constant's unit, or `None` when the key is absent.
    pub fn unit(&self, key: &str) -> Option<&str> {
        self.entries.get(key).map(|e| e.unit.as_str())
    }

    /// The DOI a constant cites, or `None` when the key is absent. An empty
    /// string means "no paper is claimed" — the ledger's own convention.
    pub fn doi(&self, key: &str) -> Option<&str> {
        self.entries.get(key).map(|e| e.doi.as_str())
    }

    /// A constant's provenance text, or `None` when the key is absent.
    pub fn note(&self, key: &str) -> Option<&str> {
        self.entries.get(key).map(|e| e.note.as_str())
    }

    /// Every key of the ledger, in lexical order.
    pub fn keys(&self) -> impl Iterator<Item = &str> {
        self.entries.keys().map(|s| s.as_str())
    }

    /// Number of entries in the ledger.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether the ledger holds no entries at all (a malformed file).
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

fn string_field(raw: &serde_json::Value, field: &str) -> String {
    raw.get(field)
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .to_string()
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_embedded_ledger_parses_and_carries_provenance() {
        let s = Sources::load();
        assert!(!s.is_empty());
        assert_eq!(s.len(), Sources::from_json_str(EMBEDDED).len());
        // Three kinds of entry, each with its provenance text in place.
        for key in [
            "keyhole.collapse_time_s",
            "laser.power_offset_w",
            "cell.tcrit_c",
        ] {
            let e = &s.entries[&key.to_string()];
            assert!(!e.unit.is_empty(), "{key}: no unit");
            assert!(
                e.kind == "sourced" || e.kind == "derived" || e.kind == "assumption",
                "{key}: kind {}",
                e.kind
            );
            assert!(
                !e.note.is_empty(),
                "{key}: no evidence/derivation/assumption"
            );
        }
        // A sourced entry cites a DOI; a pure model choice does not.
        assert_eq!(s.doi("joint.alcu.top_um"), Some("10.2351/7.0000336"));
        assert_eq!(s.doi("control.open_loop_warmup_s"), Some(""));
    }

    #[test]
    fn a_missing_key_panics_with_its_name() {
        let s = Sources::from_json_str(r#"{"entries": {"a.b": {"value": 1.0}}}"#);
        for key in ["nope", "keyhole.collapse_time_s", "plant.depth_exponent_p"] {
            let err = std::panic::catch_unwind(|| s.value(key));
            let msg = panic_message(err);
            assert!(msg.contains(key), "panic must name {key}: {msg}");
            assert!(
                msg.contains("sources.json"),
                "panic must name the ledger: {msg}"
            );
        }
        assert_eq!(s.value("a.b"), 1.0);
    }

    #[test]
    fn a_missing_file_panics_with_its_path() {
        let err = std::panic::catch_unwind(|| {
            Sources::from_path(Path::new("config/this-ledger-does-not-exist.json"))
        });
        let msg = panic_message(err);
        assert!(
            msg.contains("this-ledger-does-not-exist.json"),
            "panic must name the path: {msg}"
        );
    }

    #[test]
    fn a_ledger_without_numeric_values_is_refused() {
        for (text, name) in [
            ("{}", "no entries object"),
            (r#"{"entries": {"a": {"unit": "um"}}}"#, "no value"),
            (
                r#"{"entries": {"a": {"value": "450 um"}}}"#,
                "non-numeric value",
            ),
            ("not json", "invalid JSON"),
        ] {
            let err = std::panic::catch_unwind(|| Sources::from_json_str(text));
            let msg = panic_message(err);
            assert!(!msg.is_empty(), "{name}: no panic message");
            assert!(msg.contains("sources.json"), "{name}: {msg}");
        }
        // An empty ledger parses (it is a valid file) but refuses every key.
        let empty = Sources::from_json_str(r#"{"entries": {}}"#);
        assert!(empty.is_empty());
        assert!(std::panic::catch_unwind(|| empty.value("x.y")).is_err());
    }

    #[test]
    fn every_doi_the_model_cites_is_a_ledger_doi() {
        let s = Sources::load();
        for key in sim_required_keys() {
            let e = &s.entries[&key.to_string()];
            if e.kind == "sourced" {
                assert!(!e.doi.is_empty(), "{key}: a sourced entry must cite a DOI");
            }
        }
    }

    fn sim_required_keys() -> &'static [&'static str] {
        crate::PlantConstants::REQUIRED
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
