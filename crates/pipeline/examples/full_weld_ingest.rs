//! **Full-weld reference ingest**: read the reference schema, read the case
//! records **if any exist**, and report either the residual of the reduced-order
//! surrogate against each case — or, honestly, that there is nothing to ingest.
//!
//! ```text
//! cargo run -q -p pipeline --example full_weld_ingest
//! cargo run -q -p pipeline --example full_weld_ingest -- path/to/cases.json
//! ```
//!
//! # The question this example answers
//!
//! `config/reference/full-weld-cases.schema.json` describes one case extracted
//! from an **offline full welding simulation** (LaserbeamFoam, beamWeldFoam or an
//! equivalent CFD solver) and handed to WeldScope as an external reference
//! (`docs/full-weld-reference.md`). A schema is a promise about the *shape* of
//! data; it is not data. So this ingest does the only two things there are to
//! do:
//!
//! ```text
//!   config/reference/full-weld-cases.schema.json   read: required fields, the
//!                                                 container it declares, the
//!                                                 const-false flags
//!            |
//!            v
//!   config/reference/full-weld-cases.json         ABSENT  ->  "no reference data",
//!                                                 what would be ingested, and
//!                                                 nothing else
//!            |
//!            v
//!   case records                             PRESENT  ->  shape check, then the
//!                                                 reduced-order surrogate at the
//!                                                 case's operating point, and the
//!                                                 residual printed next to it
//! ```
//!
//! **No reference data exists in this repository today**, so the run prints
//! `no reference data` and stops there. It does not print a single CFD row it
//! did not read from a file: no depth, no temperature, no spatter count, no
//! placeholder case. The parameter slots of `docs/full-weld-reference.md` §4 are
//! operating points a future offline run could fill, and they are **not** turned
//! into rows here.
//!
//! # What this is not
//!
//! * **Not a full CFD run.** There is no full CFD run behind this example: no
//!   OpenFOAM, no case directory, no mesh, no solver field. WeldScope runs no
//!   welding simulation, in this example or anywhere else.
//! * **Not a JSON-Schema validation.** No `jsonschema` crate is added. The shape
//!   check below reads the schema's own `required` list, `additionalProperties`
//!   and `const` flags and checks a record against **those**, which is a
//!   necessary and not a sufficient condition. A record that passes it still
//!   needs a real validator before anyone calls it valid.
//! * **Not calibrated.** Nothing is fitted: not to a case, not to a published
//!   anchor, not to a cross-section. A case adds a residual next to the
//!   model-vs-published residual of `docs/full-weld-validation.md`; it closes
//!   neither.
//! * **No predicted weld penetration.** The surrogate's number is the keyhole
//!   depth this reduced-order model's energy balance produces, and the case's
//!   number is a solver's extracted depth with its own definition and datum
//!   printed beside it. Neither is a weld penetration, in either direction.
//! * **Not a measurement.** A case record is solver output. `measured` is
//!   `const false` in the schema, and a record that claims otherwise is refused
//!   by this ingest rather than reported.
//!
//! See `docs/full-weld-ingest.md` for the report this prints, the ingest format
//! and the list of what is missing.

use std::path::{Path, PathBuf};

use multiphysics::{Material, StationConfig, StationModel, DISCLAIMER, MODEL_NAME};
use sim::Sources;

// ---------------------------------------------------------------------------
// The reference interface
// ---------------------------------------------------------------------------

/// Where the reference interface lives, relative to the repository root.
const REFERENCE_DIR: &str = "config/reference";

/// The schema file: the only file `config/reference/` is guaranteed to hold.
const SCHEMA_FILE: &str = "full-weld-cases.schema.json";

/// The container file, used when the schema declares none. The schema's own
/// `x-weldscope.container.file` wins when it is present, so this is a fallback
/// and not a second source of truth.
const DEFAULT_CONTAINER: &str = "full-weld-cases.json";

// ---------------------------------------------------------------------------
// The reduced-order side, and the limits of the comparison
// ---------------------------------------------------------------------------

/// Simulated seconds per case: the cold plant's settle window, the same one the
/// surrogate table of `docs/weld-surrogate.md` runs per grid point.
const SETTLE_S: f64 = 0.040;

/// Control step of that run, in seconds. A labelled model choice.
const STEP_S: f64 = 1.0e-4;

/// Depth below which the plant reports **no keyhole** (conduction mode).
const NO_KEYHOLE_UM: f64 = 1.0;

/// The modality gap of the ledger: the average weld-penetration-depth error of a
/// single OCT beam placed on the keyhole bottom (`joint.alcu.wpd_error_core_mm`,
/// `sourced`). Printed next to every residual as the size of "keyhole depth is
/// not penetration depth" — never subtracted from the residual, which would be
/// a calibration.
const MODALITY_GAP_KEY: &str = "joint.alcu.wpd_error_core_mm";

/// The swept box of the surrogate table (`docs/weld-surrogate.md`), ends only.
/// A case outside it is still answered — by running the plant, not by
/// extrapolating the table — and the report says which of the two it got.
const BOX_POWER_W: (f64, f64) = (200.0, 1200.0);
const BOX_SPEED_MM_S: (f64, f64) = (50.0, 350.0);
const BOX_STACK_UM: (f64, f64) = (500.0, 1400.0);

// ---------------------------------------------------------------------------
// The schema, read rather than typed
// ---------------------------------------------------------------------------

/// What the schema says about the record it describes — every line of it read
/// from the file, so a schema edit changes this report instead of
/// contradicting it.
struct SchemaShape {
    /// `$id`, printed so a reader can tell which schema was read.
    id: String,
    /// The `const` of `schema_version`: the only version this ingest reads.
    version: String,
    /// `required` at the top level, in the schema's order.
    required: Vec<String>,
    /// `description` of each required field, first sentence only.
    described: Vec<(String, String)>,
    /// The top-level `properties`, i.e. everything `additionalProperties: false`
    /// still allows.
    allowed: Vec<String>,
    /// The mandatory keys of `keyhole_depth_um`: a depth without them is not a
    /// comparable quantity, so they are what a case needs before a residual.
    depth_required: Vec<String>,
    /// The `status` enum, in order.
    statuses: Vec<String>,
    /// `status`'s default.
    status_default: String,
    /// Every field of the `source` block that is `const false`: the three flags
    /// no record may claim its way past.
    const_false: Vec<String>,
    /// The container file the schema declares.
    container: String,
    /// Whether the schema claims the container exists.
    container_exists: bool,
    /// Whether the schema claims to carry data.
    contains_data: bool,
    /// The schema's `title`, printed with the `$id`.
    title: String,
}

/// Read a JSON file, or say which path failed and why.
fn read_json(path: &Path) -> Result<serde_json::Value, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    serde_json::from_str(&text).map_err(|e| format!("{}: not valid JSON: {e}", path.display()))
}

/// A JSON array of strings, in file order; empty when the node is absent.
fn strings(value: Option<&serde_json::Value>) -> Vec<String> {
    value
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|s| s.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// The first sentence of a schema description, so the report can quote the
/// interface in its own words without printing a paragraph per field.
fn first_sentence(text: &str) -> String {
    let cut = text.find(". ").map(|i| i + 1).unwrap_or(text.len().min(96));
    let sentence = text[..cut].trim();
    if sentence.len() < text.trim().len() && !sentence.ends_with('.') {
        format!("{sentence}...")
    } else {
        sentence.to_string()
    }
}

/// Parse the schema into what this ingest needs from it.
fn schema_shape(path: &Path) -> Result<SchemaShape, String> {
    let json = read_json(path)?;
    let properties = json
        .get("properties")
        .and_then(|p| p.as_object())
        .ok_or_else(|| format!("{}: no 'properties' object", path.display()))?;

    let required = strings(json.get("required"));
    if required.is_empty() {
        return Err(format!("{}: an empty 'required' list", path.display()));
    }
    let described = required
        .iter()
        .filter_map(|key| {
            let description = properties
                .get(key)
                .and_then(|p| p.get("description"))
                .and_then(|d| d.as_str())
                .unwrap_or("");
            Some((key.clone(), first_sentence(description)))
        })
        .collect();

    let source_properties = properties
        .get("source")
        .and_then(|s| s.get("properties"))
        .and_then(|p| p.as_object());
    let const_false = source_properties
        .map(|props| {
            props
                .iter()
                .filter(|(_, spec)| spec.get("const").and_then(|c| c.as_bool()) == Some(false))
                .map(|(name, _)| name.clone())
                .collect()
        })
        .unwrap_or_default();

    let x = json.get("x-weldscope");
    let container = x
        .and_then(|x| x.get("container"))
        .and_then(|c| c.get("file"))
        .and_then(|f| f.as_str())
        .unwrap_or(DEFAULT_CONTAINER)
        .to_string();
    let container_exists = x
        .and_then(|x| x.get("container"))
        .and_then(|c| c.get("exists"))
        .and_then(|e| e.as_bool())
        .unwrap_or(false);
    let contains_data = x
        .and_then(|x| x.get("contains_data"))
        .and_then(|d| d.as_bool())
        .unwrap_or(false);

    Ok(SchemaShape {
        id: json
            .get("$id")
            .and_then(|i| i.as_str())
            .unwrap_or("(no $id)")
            .to_string(),
        version: properties
            .get("schema_version")
            .and_then(|s| s.get("const"))
            .and_then(|c| c.as_str())
            .unwrap_or("?")
            .to_string(),
        required,
        described,
        allowed: properties.keys().cloned().collect(),
        depth_required: strings(
            properties
                .get("keyhole_depth_um")
                .and_then(|k| k.get("required")),
        ),
        statuses: strings(properties.get("status").and_then(|s| s.get("enum"))),
        status_default: properties
            .get("status")
            .and_then(|s| s.get("default"))
            .and_then(|d| d.as_str())
            .unwrap_or("planned")
            .to_string(),
        const_false,
        container,
        container_exists,
        contains_data,
        title: json
            .get("title")
            .and_then(|t| t.as_str())
            .unwrap_or("(no title)")
            .to_string(),
    })
}

// ---------------------------------------------------------------------------
// One case record
// ---------------------------------------------------------------------------

/// The plant's answer at one operating point: the reduced-order model's own
/// numbers, and nothing else.
#[derive(Clone, Copy, Debug, PartialEq)]
struct PlantAnswer {
    keyhole_um: f64,
    melt_pool_um: f64,
    melt_film_um: f64,
    peak_c: f64,
    blow_through: bool,
    /// The case's operating point is outside the surrogate table's swept box, so
    /// the table would have clamped it: this answer is a plant run, not a table
    /// query.
    outside_table: bool,
}

/// The residual of one comparison: `surrogate - case`, in µm. Sign is kept —
/// a surrogate that is too shallow and one that is too deep are different
/// findings.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Residual {
    surrogate_um: f64,
    case_um: f64,
}

impl Residual {
    fn um(&self) -> f64 {
        self.surrogate_um - self.case_um
    }

    fn mm(&self) -> f64 {
        self.um() * 1.0e-3
    }

    /// The residual as a share of the case value. `None` when the case value is
    /// zero, because a share of zero is not a number.
    fn percent(&self) -> Option<f64> {
        (self.case_um > 0.0).then(|| 100.0 * self.um().abs() / self.case_um)
    }
}

/// One case record as this ingest read it, plus everything it decided about it.
struct CaseRow {
    case_id: String,
    /// `status` as the record carries it.
    status: String,
    /// Why the record was refused, in the order the faults were found. Empty
    /// means the record passed the shape check.
    refusals: Vec<String>,
    /// Why no residual was computed, when none was.
    not_compared: Option<String>,

    // --- the operating point ---------------------------------------------
    power_w: f64,
    power_absorbed_w: Option<f64>,
    speed_mm_s: f64,
    /// `focus.defocus_um`, positive = focal plane above the top surface.
    defocus_um: Option<f64>,
    stack_um: f64,
    /// The layers of the stack, top first, with their thickness in µm.
    layers: Vec<(String, f64)>,
    material: String,

    // --- what the case claims to have extracted ---------------------------
    keyhole_um: f64,
    keyhole_definition: String,
    keyhole_datum: String,
    keyhole_window_s: String,
    melt_pool_um: f64,
    peak_c: f64,
    temperature_location: String,
    spatter: String,

    // --- provenance ------------------------------------------------------
    solver: String,
    run: String,
    notes: String,

    // --- the comparison ---------------------------------------------------
    answer: Option<PlantAnswer>,
    keyhole_residual: Option<Residual>,
    melt_pool_residual: Option<Residual>,
}

/// A numeric field of a JSON object, or a refusal naming the key.
fn number(value: &serde_json::Value, key: &str) -> Result<f64, String> {
    value
        .get(key)
        .and_then(|v| v.as_f64())
        .ok_or_else(|| format!("'{key}' is absent or not a number"))
}

/// A string field of a JSON object, empty when the record does not state it.
fn text(value: &serde_json::Value, key: &str) -> String {
    value
        .get(key)
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string()
}

/// The layers of a record's `material.stack`, top first.
fn layers(record: &serde_json::Value) -> Vec<(String, f64)> {
    record
        .get("material")
        .and_then(|m| m.get("stack"))
        .and_then(|s| s.as_array())
        .map(|stack| {
            stack
                .iter()
                .map(|layer| {
                    (
                        text(layer, "name"),
                        layer
                            .get("thickness_um")
                            .and_then(|t| t.as_f64())
                            .unwrap_or(0.0),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The shape check: the parts of the schema this ingest can enforce without a
/// validator. A record is refused, never repaired — an absent field stays
/// absent and the report says which one.
fn check_shape(record: &serde_json::Value, schema: &SchemaShape) -> Vec<String> {
    let mut refusals = Vec::new();
    let object = match record.as_object() {
        Some(object) => object,
        None => return vec!["the record is not a JSON object".to_string()],
    };

    for key in &schema.required {
        if !object.contains_key(key) {
            refusals.push(format!("required field '{key}' is absent"));
        }
    }
    let mut unknown: Vec<&String> = object
        .keys()
        .filter(|k| !schema.allowed.contains(k))
        .collect();
    unknown.sort();
    for key in unknown {
        refusals.push(format!(
            "field '{key}' is not in the schema (additionalProperties: false)"
        ));
    }

    let version = record
        .get("schema_version")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    if !version.is_empty() && version != schema.version {
        refusals.push(format!(
            "schema_version '{version}' is not '{}'",
            schema.version
        ));
    }

    if let Some(source) = record.get("source").and_then(|s| s.as_object()) {
        for flag in &schema.const_false {
            match source.get(flag).and_then(|f| f.as_bool()) {
                Some(false) => {}
                Some(true) => refusals.push(format!(
                    "'source.{flag}' is true, which the schema forbids (const false)"
                )),
                None => refusals.push(format!("'source.{flag}' is absent or not a boolean")),
            }
        }
    }

    let status = record
        .get("status")
        .and_then(|s| s.as_str())
        .unwrap_or(&schema.status_default);
    if !schema.statuses.is_empty() && !schema.statuses.iter().any(|s| s == status) {
        refusals.push(format!(
            "status '{status}' is not one of the schema's values"
        ));
    }
    refusals
}

/// The model's two materials, matched by the head of a layer's name.
///
/// The model carries thermal constants for **aluminium and copper only**
/// (`Material::aluminium`, `Material::copper`), so a case about another alloy is
/// not compared at all. The match reads the *head* of the designation —
/// everything in front of its first digit, which is where the base metal of a
/// name like `Al 1050`, `Al 1050-H14` or `Cu-ETP` sits — and takes the first
/// token there that names one of the two. A coating in front of the base metal
/// (`Ni-plated Cu`) still resolves, because the head has no digit; a compound
/// designation (`Ti-6Al-4V`) or a steel (`Steel 304`, `1.4301`) does not, and an
/// unresolved name returns `None` rather than a guess.
fn material_named(name: &str, sources: &Sources) -> Option<Material> {
    let head = name
        .split(|c: char| c.is_ascii_digit())
        .next()
        .unwrap_or("");
    head.split(|c: char| !c.is_ascii_alphabetic())
        .filter(|token| !token.is_empty())
        .find_map(|token| match token.to_lowercase() {
            t if t == "al" || t.starts_with("alum") => Some(Material::aluminium(sources)),
            t if t == "cu" || t.starts_with("copp") => Some(Material::copper(sources)),
            _ => None,
        })
}

/// Run the reduced-order plant — the plant behind the surrogate table of
/// `docs/weld-surrogate.md` — at one operating point, cold, and read off its
/// settled depths.
///
/// A case is one operating point, so the table's interpolation is not needed and
/// its error term does not apply: this is the plant itself, at the case's own
/// power, speed and stack thickness. `layers` is the case's own stack, top first.
fn plant_answer(
    power_w: f64,
    speed_mm_s: f64,
    layers: &[(Material, f64)],
    sources: &Sources,
) -> PlantAnswer {
    let (top, top_um) = layers[0].clone();
    let (bottom, bottom_um) = layers.get(1).cloned().unwrap_or_else(|| layers[0].clone());
    let mut station =
        StationModel::new(StationConfig::lap(top, top_um, bottom, bottom_um, sources));
    station.set_step_s(STEP_S);
    for _ in 0..(SETTLE_S / STEP_S).round() as usize {
        let _ = station.advance_with_input(power_w, speed_mm_s);
    }
    let stack_um: f64 = layers.iter().map(|(_, um)| um).sum();
    PlantAnswer {
        keyhole_um: f64::from(station.depth_um()),
        melt_pool_um: f64::from(station.melt_pool_depth_um()),
        melt_film_um: f64::from(station.melt_film_depth_um()),
        peak_c: station.temperature_c(),
        blow_through: station.blow_through(),
        outside_table: !inside_box(power_w, BOX_POWER_W)
            || !inside_box(speed_mm_s, BOX_SPEED_MM_S)
            || !inside_box(stack_um, BOX_STACK_UM),
    }
}

/// Whether `x` sits inside a swept axis, ends included.
fn inside_box(x: f64, axis: (f64, f64)) -> bool {
    x >= axis.0 && x <= axis.1
}

/// Read one record into a row: the shape check first, then the operating point,
/// then — only for an `imported` record that passed — the surrogate.
fn ingest_case(record: &serde_json::Value, schema: &SchemaShape, sources: &Sources) -> CaseRow {
    let refusals = check_shape(record, schema);
    let status = record
        .get("status")
        .and_then(|s| s.as_str())
        .unwrap_or(&schema.status_default)
        .to_string();
    let material_stack = layers(record);
    // The stack's total, from the layers when the record declares them and from
    // `thickness_um` otherwise: a record with no stack still states a thickness.
    let stack_um: f64 = if material_stack.is_empty() {
        number(record, "thickness_um").unwrap_or(f64::NAN)
    } else {
        material_stack.iter().map(|(_, um)| um).sum()
    };
    let depth = record.get("keyhole_depth_um").cloned().unwrap_or_default();
    let melt = record
        .get("melt_pool_depth_um")
        .cloned()
        .unwrap_or_default();
    let temperature = record.get("temperature_c").cloned().unwrap_or_default();
    let spatter = record.get("spatter").cloned().unwrap_or_default();
    let source = record.get("source").cloned().unwrap_or_default();
    let window = depth.get("steady_window_s").cloned().unwrap_or_default();
    // `method` and `count` travel together: a spatter count without a method is
    // refused by the schema, and a method without a count says nothing.
    let spatter_text = {
        let count = spatter
            .get("count")
            .map(|c| c.to_string())
            .unwrap_or_else(|| "no count".to_string());
        let method = {
            let method = text(&spatter, "method");
            if method.is_empty() {
                "no method".to_string()
            } else {
                method
            }
        };
        format!("{count} ({method})")
    };

    let mut row = CaseRow {
        case_id: text(record, "case_id"),
        status: status.clone(),
        refusals,
        not_compared: None,
        power_w: number(record, "power_w").unwrap_or(f64::NAN),
        power_absorbed_w: record.get("power_absorbed_w").and_then(|p| p.as_f64()),
        speed_mm_s: number(record, "speed_mm_s").unwrap_or(f64::NAN),
        defocus_um: record
            .get("focus")
            .and_then(|f| f.get("defocus_um"))
            .and_then(|d| d.as_f64()),
        stack_um,
        layers: material_stack.clone(),
        material: text(
            record.get("material").unwrap_or(&serde_json::Value::Null),
            "name",
        ),
        keyhole_um: number(&depth, "steady_mean_um").unwrap_or(f64::NAN),
        keyhole_definition: text(&depth, "definition"),
        keyhole_datum: text(&depth, "datum"),
        keyhole_window_s: window
            .as_array()
            .map(|w| {
                w.iter()
                    .filter_map(|v| v.as_f64())
                    .map(|x| format!("{x}"))
                    .collect::<Vec<_>>()
                    .join(", ")
            })
            .unwrap_or_default(),
        melt_pool_um: number(&melt, "steady_mean_um").unwrap_or(f64::NAN),
        peak_c: number(&temperature, "peak_c").unwrap_or(f64::NAN),
        temperature_location: text(&temperature, "location"),
        spatter: spatter_text,
        solver: text(&source, "solver"),
        run: format!("{} {}", text(&source, "run_id"), text(&source, "run_date"))
            .trim()
            .to_string(),
        notes: text(record, "notes"),
        answer: None,
        keyhole_residual: None,
        melt_pool_residual: None,
    };

    if !row.refusals.is_empty() {
        row.not_compared = Some("the record was refused by the shape check".to_string());
        return row;
    }

    // Anything but `imported` carries no extracted value, by the schema's own
    // rule: a `planned` case is a declared parameter set and not a result.
    if row.status != "imported" {
        row.not_compared = Some(format!(
            "status is '{status}': a declared parameter set, with no extracted value to compare"
        ));
        return row;
    }

    // The extracted keyhole depth needs its definition, its datum and its
    // window: a bare number is not a comparable quantity.
    let missing: Vec<String> = schema
        .depth_required
        .iter()
        .filter(|key| depth.get(key.as_str()).is_none())
        .cloned()
        .collect();
    if !missing.is_empty() {
        row.not_compared = Some(format!(
            "'keyhole_depth_um' is missing {} — a depth without them is not comparable",
            missing.join(", ")
        ));
        return row;
    }

    // A depth the record states as something other than a non-negative number is
    // not a depth, and a NaN residual would read as a comparison that never
    // happened.
    if !row.keyhole_um.is_finite() || row.keyhole_um < 0.0 {
        row.not_compared =
            Some("'keyhole_depth_um.steady_mean_um' is not a non-negative number".to_string());
        return row;
    }

    // The plant needs a usable operating point: a power and a travel speed it
    // can be run at. A record that states them as something else is reported,
    // not run.
    if !row.power_w.is_finite()
        || !row.speed_mm_s.is_finite()
        || row.power_w <= 0.0
        || row.speed_mm_s <= 0.0
    {
        row.not_compared = Some(
            "the record states no usable power or travel speed to run the plant at".to_string(),
        );
        return row;
    }

    // The plant has **no focus axis**: its depth is an on-focus depth. A case
    // with a defocus would be compared as if it were on focus — a number against
    // a model that does not represent its physics — and an unstated focus is, in
    // the schema's own words, an unlisted parameter. Both are printed and not
    // compared, the way `docs/full-weld-validation.md` refuses the ring anchor.
    let on_focus = matches!(row.defocus_um, Some(d) if d.is_finite() && d == 0.0);
    if !on_focus {
        row.not_compared = Some(match row.defocus_um {
            Some(d) if d.is_finite() => format!(
                "the case is defocused by {d:+.0} um and the model has no focus axis, so an \
                 on-focus depth would answer a different question"
            ),
            _ => "'focus.defocus_um' is not a stated number, and an unstated focus is an \
                  unlisted parameter"
                .to_string(),
        });
        return row;
    }

    // The model's joint is a lap of two layers out of the ledger's two
    // materials; anything else is a different physics and is not compared.
    if row.layers.len() != 2 {
        row.not_compared = Some(format!(
            "the model's joint is a two-layer lap and this stack has {} layer(s)",
            row.layers.len()
        ));
        return row;
    }
    let matched: Vec<Option<Material>> = row
        .layers
        .iter()
        .map(|(name, _)| material_named(name, sources))
        .collect();
    if matched.iter().any(Option::is_none) {
        row.not_compared = Some(format!(
            "the model carries thermal constants for aluminium and copper only; this stack is {}",
            row.layers
                .iter()
                .map(|(name, _)| name.clone())
                .collect::<Vec<_>>()
                .join(" over ")
        ));
        return row;
    }
    let stack: Vec<(Material, f64)> = matched
        .into_iter()
        .zip(row.layers.iter().map(|(_, um)| *um))
        .map(|(material, um)| (material.expect("checked above"), um))
        .collect();

    // A layer with no positive thickness is not a joint the field can be built
    // over, so it is not built.
    if stack.iter().any(|(_, um)| !(*um > 0.0)) {
        row.not_compared = Some("a layer of the stack has no positive thickness".to_string());
        return row;
    }

    let answer = plant_answer(row.power_w, row.speed_mm_s, &stack, sources);
    row.answer = Some(answer);
    if answer.keyhole_um < NO_KEYHOLE_UM {
        row.not_compared = Some(
            "the plant found no keyhole at this operating point (conduction mode), so there is \
             no depth of the model's to put next to the case's"
                .to_string(),
        );
        return row;
    }
    row.keyhole_residual = Some(Residual {
        surrogate_um: answer.keyhole_um,
        case_um: row.keyhole_um,
    });
    // The melt pool is compared only where the record states a comparable
    // number: a missing melt-pool depth costs a line, not a NaN.
    if row.melt_pool_um.is_finite() {
        row.melt_pool_residual = Some(Residual {
            surrogate_um: answer.melt_pool_um,
            case_um: row.melt_pool_um,
        });
    }
    row
}

// ---------------------------------------------------------------------------
// The report
// ---------------------------------------------------------------------------

/// `cargo run -q -p pipeline --example full_weld_ingest -- <path>`: the container
/// to read instead of the one the schema declares. A flag-free argument, so a
/// case file can be read from anywhere without touching `config/reference/`.
fn container_override() -> Option<PathBuf> {
    std::env::args()
        .skip(1)
        .find(|arg| !arg.starts_with('-'))
        .map(PathBuf::from)
}

/// The container path: the override, else the schema's own file. The schema
/// declares it relative to the repository root (`config/reference/...`); a bare
/// file name is joined onto `config/reference/` so either form works.
fn container_path(schema: &SchemaShape, r#override: Option<PathBuf>) -> PathBuf {
    r#override.unwrap_or_else(|| {
        let declared = PathBuf::from(&schema.container);
        if declared.components().count() > 1 {
            declared
        } else {
            Path::new(REFERENCE_DIR).join(declared)
        }
    })
}

/// Print the schema half of the report: what was read, and what it demands.
fn print_schema(schema: &SchemaShape, path: &Path, container: &Path, cases: usize) {
    println!("WeldScope full-weld reference ingest");
    println!();
    println!("1. The reference interface (read, not assumed)");
    println!();
    println!("  schema        : {} (present)", path.display());
    println!("                  {}", schema.title);
    println!("                  {}", schema.id);
    println!(
        "                  schema_version {}, {} required top-level fields, \
         additionalProperties: false",
        schema.version,
        schema.required.len()
    );
    println!(
        "  container     : {} ({})",
        container.display(),
        if container.is_file() {
            "present"
        } else {
            "ABSENT"
        }
    );
    println!(
        "  case records  : {cases}{}",
        if cases > 0 {
            ""
        } else if container.is_file() {
            " — the container exists and is empty"
        } else {
            " — the schema describes a record that does not exist"
        }
    );
    println!(
        "  schema claims : contains_data={}, container exists={} — {}",
        schema.contains_data,
        schema.container_exists,
        if schema.contains_data {
            "the schema says it carries data, which contradicts its own label"
        } else {
            "a labelled interface, not a data set"
        }
    );
    println!();
}

/// Print the `no reference data` half: what would be ingested, in the schema's
/// own words, and what that still would not be.
fn print_no_data(schema: &SchemaShape, container: &Path, modality_gap_mm: f64) {
    println!("NO REFERENCE DATA: no case record exists, so there is nothing to compare and");
    println!("this ingest compares nothing. It prints no CFD row, no depth, no temperature and");
    println!("no spatter count: every one of those would have to be invented here, and none is.");
    println!();
    println!("2. What would be ingested, when a case exists");
    println!();
    println!("  One record per offline run, as an array in the container the schema");
    println!("  names, each record validating against the schema:");
    println!("    {}", container.display());
    println!();
    println!(
        "  The {} required fields, in the schema's own words:",
        schema.required.len()
    );
    println!();
    for (key, description) in &schema.described {
        println!("    {key:<24} {description}");
    }
    println!();
    println!("  A depth is comparable only with its extraction stated, so before any residual");
    println!("  is printed, 'keyhole_depth_um' must carry:");
    println!("    {}", schema.depth_required.join(" + "));
    println!("  the definition that located the keyhole bottom, the plane it was measured");
    println!("  from, the window the quasi-steady mean was taken over, and the mean itself.");
    println!();
    println!("  What the slots of docs/full-weld-reference.md section 4 are NOT: records. They");
    println!("  are parameter sets a future offline run could fill, and this ingest does not");
    println!("  turn them into rows.");
    println!();
    println!("3. What is missing");
    println!();
    println!("  no full CFD run      nothing in this repository ran a welding simulation:");
    println!("                       no OpenFOAM, no case directory, no mesh, no solver field");
    println!(
        "  no case record       {} {}",
        container.display(),
        if container.is_file() {
            "is empty"
        } else {
            "is absent"
        }
    );
    println!("  no extraction        no script, no versioned isosurface, no checksummed record");
    println!("  no validation        no jsonschema validator is a dependency: the shape check");
    println!("                       here is necessary, not sufficient");
    println!("  no calibration       not calibrated - nothing is fitted to a case, an anchor or");
    println!("                       a cross-section");
    println!("  no measurement       a case is solver output; 'measured' is const false");
    println!("  no penetration       no predicted weld penetration, in either direction");
    println!();
    println!(
        "  The modality gap that would sit next to any future residual: {modality_gap_mm:.3} mm"
    );
    println!("  ({MODALITY_GAP_KEY}, sourced) - the average weld-penetration-depth error of a");
    println!("  single OCT beam on the keyhole bottom. It is quoted, never subtracted.");
    println!();
}

/// A depth in µm for the report, or a plain statement that the record does not
/// carry one. Never a bare `NaN`, which would read as a number.
fn um(value: f64) -> String {
    if value.is_finite() {
        format!("{value:.1} um")
    } else {
        "(not stated)".to_string()
    }
}

/// Print one case row: what was read, what the model answered, and the residual.
fn print_case(row: &CaseRow, index: usize, modality_gap_mm: f64) {
    println!(
        "2.{index} Case {n}: {case_id} (status: {status})",
        index = index + 1,
        n = index + 1,
        case_id = if row.case_id.is_empty() {
            "(no case_id)"
        } else {
            &row.case_id
        },
        status = row.status
    );
    println!();
    if !row.refusals.is_empty() {
        println!("  REFUSED by the shape check:");
        for refusal in &row.refusals {
            println!("    - {refusal}");
        }
        println!("    no residual is computed for a refused record");
        println!();
        return;
    }
    println!(
        "  run           : {}{}",
        if row.solver.is_empty() {
            "(no solver named)"
        } else {
            &row.solver
        },
        if row.run.is_empty() {
            String::new()
        } else {
            format!(", {}", row.run)
        }
    );
    println!(
        "  operating     : {} nominal{} at {}, {} stack",
        if row.power_w.is_finite() {
            format!("{:.0} W", row.power_w)
        } else {
            "(no power)".to_string()
        },
        row.power_absorbed_w
            .filter(|p| p.is_finite())
            .map(|p| format!(" / {p:.0} W absorbed"))
            .unwrap_or_default(),
        if row.speed_mm_s.is_finite() {
            format!("{:.0} mm/s", row.speed_mm_s)
        } else {
            "(no speed)".to_string()
        },
        if row.stack_um.is_finite() {
            format!("{:.0} um", row.stack_um)
        } else {
            "(no thickness)".to_string()
        }
    );
    println!(
        "  stack         : {}{}",
        if row.material.is_empty() {
            String::new()
        } else {
            format!("{} — ", row.material)
        },
        if row.layers.is_empty() {
            "(no stack declared)".to_string()
        } else {
            row.layers
                .iter()
                .map(|(name, um)| format!("{name} {:.0} um", um))
                .collect::<Vec<_>>()
                .join(" over ")
        }
    );
    println!(
        "  focus         : {}",
        match row.defocus_um {
            Some(d) if d.is_finite() => format!("{d:+.0} um defocus"),
            _ => "(not stated)".to_string(),
        }
    );
    println!(
        "  keyhole       : {} steady mean, datum {}, window [{}] s",
        um(row.keyhole_um),
        if row.keyhole_datum.is_empty() {
            "(no datum)"
        } else {
            &row.keyhole_datum
        },
        row.keyhole_window_s
    );
    println!(
        "                  definition: {}",
        if row.keyhole_definition.is_empty() {
            "(none stated)".to_string()
        } else {
            row.keyhole_definition.clone()
        }
    );
    println!("  melt pool     : {} steady mean", um(row.melt_pool_um));
    println!(
        "  temperature   : {} peak at {}",
        if row.peak_c.is_finite() {
            format!("{:.0} C", row.peak_c)
        } else {
            "(not stated)".to_string()
        },
        if row.temperature_location.is_empty() {
            "(no location stated)".to_string()
        } else {
            row.temperature_location.clone()
        }
    );
    println!("  spatter       : {}", row.spatter);
    if !row.notes.is_empty() {
        println!("  notes         : {}", row.notes);
    }
    println!();

    let Some(answer) = row.answer else {
        println!(
            "  comparison    : NOT COMPARED - {}",
            row.not_compared.as_deref().unwrap_or("no reason recorded")
        );
        println!();
        return;
    };
    println!(
        "  surrogate     : {MODEL_NAME} at this operating point - keyhole {:.1} um, melt pool \
         {:.1} um, melt film {:.1} um, peak {:.0} C{}",
        answer.keyhole_um,
        answer.melt_pool_um,
        answer.melt_film_um,
        answer.peak_c,
        if answer.blow_through {
            ", BLOW-THROUGH CLAMP"
        } else {
            ""
        }
    );
    if answer.outside_table {
        println!(
            "                  outside the surrogate table's box ({}-{} W, {}-{} mm/s, {}-{} um): \
             a plant run, not a table query",
            BOX_POWER_W.0,
            BOX_POWER_W.1,
            BOX_SPEED_MM_S.0,
            BOX_SPEED_MM_S.1,
            BOX_STACK_UM.0,
            BOX_STACK_UM.1
        );
    }
    match row.keyhole_residual {
        Some(residual) => {
            println!(
                "  residual      : {:+.1} um ({:+.3} mm) = surrogate - case{}",
                residual.um(),
                residual.mm(),
                residual
                    .percent()
                    .map(|p| format!(" = {p:.0} % of the case value"))
                    .unwrap_or_default()
            );
            println!(
                "                  modality gap {modality_gap_mm:.3} mm sits next to it, \
                 {MODALITY_GAP_KEY}: keyhole depth is not penetration depth"
            );
            if answer.blow_through {
                println!(
                    "                  WARNING: the surrogate's depth is a blow-through clamp,"
                );
                println!("                  so this residual is not a depth against a depth.");
            }
        }
        None => println!(
            "  residual      : NOT COMPARED - {}",
            row.not_compared.as_deref().unwrap_or("no reason recorded")
        ),
    }
    if let Some(residual) = row.melt_pool_residual {
        println!(
            "  melt pool     : {:+.1} um = surrogate - case (a second quantity, kept apart)",
            residual.um()
        );
    }
    println!("  calibration   : not calibrated - nothing was fitted to this case");
    println!("  prediction    : no predicted weld penetration, in this row or any other");
    println!();
}

fn main() {
    let schema_path = Path::new(REFERENCE_DIR).join(SCHEMA_FILE);
    let schema = schema_shape(&schema_path).unwrap_or_else(|e| {
        eprintln!("full_weld_ingest: {e}");
        eprintln!("  the reference interface is read relative to the repository root;");
        eprintln!("  run the example from there");
        std::process::exit(2);
    });
    let container = container_path(&schema, container_override());
    let sources = Sources::load();
    let modality_gap_mm = sources.value(MODALITY_GAP_KEY);

    // The case records: read, never assumed. An absent container is the finding
    // "no reference data" and not an error, because the schema says so too.
    let records: Vec<serde_json::Value> = match read_json(&container) {
        Ok(json) => match json.as_array() {
            Some(records) => records.clone(),
            None => {
                // A container that is not an array is a defect in the file, not
                // an absent case: it is refused, loudly.
                println!("WeldScope full-weld reference ingest");
                println!();
                print_schema(&schema, &schema_path, &container, 0);
                println!(
                    "REFUSED: {} is not an array of case records, so nothing was ingested.",
                    container.display()
                );
                println!();
                println!("STATUS: schema-only - no reference data was ingested.");
                std::process::exit(2);
            }
        },
        Err(_) => Vec::new(),
    };
    let rows: Vec<CaseRow> = records
        .iter()
        .map(|record| ingest_case(record, &schema, sources))
        .collect();
    let compared = rows
        .iter()
        .filter(|row| row.keyhole_residual.is_some())
        .count();
    let refused = rows.iter().filter(|row| !row.refusals.is_empty()).count();

    print_schema(&schema, &schema_path, &container, rows.len());

    if rows.is_empty() {
        print_no_data(&schema, &container, modality_gap_mm);
        println!("STATUS:");
        println!("  ingest           no reference data - schema-only, nothing was ingested");
        println!("  compared         0 cases, because 0 case records exist");
        println!("  full CFD         no full CFD run, here or anywhere in this repository");
        println!("  calibration      not calibrated - nothing was fitted, to anything");
        println!("  weld penetration no predicted weld penetration, in any row");
    } else {
        println!("2. The case records, and the residual of the surrogate against each");
        println!();
        for (index, row) in rows.iter().enumerate() {
            print_case(row, index, modality_gap_mm);
        }
        println!("STATUS:");
        println!(
            "  ingest           {} case record(s) read from {}",
            rows.len(),
            container.display()
        );
        println!("  refused          {refused} by the shape check, no residual computed for those");
        println!("  compared         {compared} case(s): the residual above, surrogate - case");
        println!("  full CFD         no full CFD run - the cases are someone else's solver output");
        println!("  calibration      not calibrated - nothing was fitted, to anything");
        println!("  weld penetration no predicted weld penetration, in any row");
    }
    println!();
    println!("  {DISCLAIMER}");

    // A refused record is a defect in the file, so the run says so on exit too.
    if refused > 0 {
        std::process::exit(2);
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    /// The schema of the repository, as this ingest reads it: present, labelled
    /// as data-free, and demanding the four keys of a comparable depth.
    #[test]
    fn the_repository_schema_is_read_and_declares_no_data() {
        let path = schema_path();
        let schema = schema_shape(&path).expect("the reference schema parses");
        assert_eq!(schema.version, "full-weld-cases/1");
        assert!(schema.required.contains(&"case_id".to_string()));
        assert!(schema.required.contains(&"keyhole_depth_um".to_string()));
        assert!(schema.required.contains(&"source".to_string()));
        assert_eq!(
            schema.depth_required,
            vec!["definition", "datum", "steady_window_s", "steady_mean_um"]
        );
        assert!(
            schema.const_false.contains(&"measured".to_string())
                && schema.const_false.contains(&"calibrated".to_string()),
            "the schema's const-false flags are read, not typed: {:?}",
            schema.const_false
        );
        assert!(!schema.contains_data, "the schema carries no data");
        assert!(!schema.container_exists, "the schema declares no container");
        assert_eq!(schema.container, "config/reference/full-weld-cases.json");
    }

    /// A synthetic record, built here for the tests only: it is not data, is
    /// never written to `config/reference/`, and stands in for a case file so
    /// the ingest's own logic can be exercised.
    fn synthetic_record() -> serde_json::Value {
        serde_json::json!({
            "schema_version": "full-weld-cases/1",
            "case_id": "test-only-not-a-case",
            "status": "imported",
            "power_w": 800.0,
            "power_absorbed_w": 500.0,
            "speed_mm_s": 175.0,
            "material": {
                "name": "TEST FIXTURE Al 1050 / Cu",
                "stack": [
                    { "name": "Al 1050", "thickness_um": 450.0 },
                    { "name": "Ni-plated Cu", "thickness_um": 300.0 }
                ]
            },
            "thickness_um": 750.0,
            "focus": { "defocus_um": 0.0 },
            "time_series": { "time_s": [0.0, 0.001] },
            "keyhole_depth_um": {
                "definition": "TEST FIXTURE deepest gas cell on the beam axis",
                "datum": "top_surface",
                "steady_window_s": [0.010, 0.040],
                "steady_mean_um": 500.0
            },
            "melt_pool_depth_um": {
                "definition": "TEST FIXTURE liquid fraction 0.5 isosurface",
                "datum": "top_surface",
                "steady_window_s": [0.010, 0.040],
                "steady_mean_um": 620.0
            },
            "temperature_c": {
                "definition": "TEST FIXTURE hottest cell on the axis",
                "location": "keyhole_bottom",
                "peak_c": 2400.0
            },
            "spatter": { "method": "not-resolved", "count": 0 },
            "source": {
                "solver": "TEST FIXTURE",
                "solver_version": "0",
                "run_id": "test-only",
                "run_date": "1970-01-01",
                "input_deck": "TEST FIXTURE",
                "extraction": "TEST FIXTURE extraction, not a real one",
                "extracted_by": "the test module",
                "licence": "none",
                "openfoam_run_performed_here": false,
                "measured": false,
                "calibrated": false
            },
            "notes": "TEST FIXTURE: a synthetic record, not a CFD case and not data."
        })
    }

    /// The schema's path under `cargo test`, where the working directory is the
    /// crate root and not the repository root the example is run from.
    fn schema_path() -> PathBuf {
        let path = Path::new(REFERENCE_DIR).join(SCHEMA_FILE);
        if path.is_file() {
            return path;
        }
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .join(REFERENCE_DIR)
            .join(SCHEMA_FILE)
    }

    fn schema() -> SchemaShape {
        schema_shape(&schema_path()).expect("the reference schema parses")
    }

    /// The fixture passes the shape check: the check is not simply "refuse
    /// everything", which would make these tests say nothing.
    #[test]
    fn a_complete_record_passes_the_shape_check() {
        assert!(check_shape(&synthetic_record(), &schema()).is_empty());
    }

    /// A missing required field is named, and the field is not invented.
    #[test]
    fn a_missing_required_field_is_refused_by_name() {
        let mut record = synthetic_record();
        record.as_object_mut().unwrap().remove("keyhole_depth_um");
        let refusals = check_shape(&record, &schema());
        assert!(
            refusals.iter().any(|r| r.contains("'keyhole_depth_um'")),
            "{refusals:?}"
        );
        let row = ingest_case(&record, &schema(), &Sources::load());
        assert!(row.keyhole_residual.is_none());
        assert!(row.not_compared.is_some());
    }

    /// A field the schema does not list is a review comment, not an extension.
    #[test]
    fn an_unknown_field_is_refused() {
        let mut record = synthetic_record();
        record["predicted_penetration_um"] = serde_json::json!(700.0);
        let refusals = check_shape(&record, &schema());
        assert!(
            refusals
                .iter()
                .any(|r| r.contains("predicted_penetration_um")),
            "{refusals:?}"
        );
    }

    /// The three const-false flags are enforced in both directions: a record may
    /// not claim a run happened here, a measurement or a calibration.
    #[test]
    fn a_record_that_claims_a_calibration_is_refused() {
        let mut record = synthetic_record();
        record["source"]["calibrated"] = serde_json::json!(true);
        let refusals = check_shape(&record, &schema());
        assert!(
            refusals.iter().any(|r| r.contains("source.calibrated")),
            "{refusals:?}"
        );
    }

    /// Anything but `imported` carries no extracted value, so no residual is
    /// printed for it — not even a residual against a number the record happens
    /// to carry.
    #[test]
    fn a_planned_case_is_reported_without_a_residual() {
        let mut record = synthetic_record();
        record["status"] = serde_json::json!("planned");
        let row = ingest_case(&record, &schema(), &Sources::load());
        assert!(row.refusals.is_empty());
        assert!(row.keyhole_residual.is_none());
        assert!(row.answer.is_none());
        assert!(row
            .not_compared
            .as_deref()
            .unwrap_or("")
            .contains("planned"));
    }

    /// A depth without its definition, datum and window is not comparable, and
    /// the ingest says which key is missing instead of comparing anyway.
    #[test]
    fn a_depth_without_its_definition_is_not_compared() {
        let mut record = synthetic_record();
        record["keyhole_depth_um"]
            .as_object_mut()
            .unwrap()
            .remove("definition");
        let row = ingest_case(&record, &schema(), &Sources::load());
        assert!(row.keyhole_residual.is_none());
        assert!(
            row.not_compared
                .as_deref()
                .unwrap_or("")
                .contains("definition"),
            "{:?}",
            row.not_compared
        );
    }

    /// The residual is `surrogate - case`, with its sign, and the melt pool is a
    /// second quantity rather than the same number twice.
    #[test]
    fn a_compared_case_carries_the_residual_of_surrogate_minus_case() {
        let row = ingest_case(&synthetic_record(), &schema(), &Sources::load());
        let residual = row.keyhole_residual.expect("the fixture is compared");
        let answer = row.answer.expect("the plant ran");
        assert!((residual.um() - (answer.keyhole_um - 500.0)).abs() < 1e-9);
        assert!((residual.mm() - residual.um() * 1e-3).abs() < 1e-12);
        assert!(residual.percent().unwrap() > 0.0);
        let melt = row
            .melt_pool_residual
            .expect("the melt pool is compared too");
        assert!((melt.um() - (answer.melt_pool_um - 620.0)).abs() < 1e-9);
        assert_ne!(residual.um(), melt.um());
        assert!(
            !answer.outside_table,
            "800 W / 175 mm/s / 750 um is inside the box"
        );
        // The stack is the case's own, not the ledger's: 450 over 300.
        assert_eq!(row.stack_um, 750.0);
    }

    /// A depth the record states as something else is not compared: a NaN
    /// residual would read as a comparison that never happened.
    #[test]
    fn a_depth_that_is_not_a_number_is_not_compared() {
        let mut record = synthetic_record();
        record["keyhole_depth_um"]["steady_mean_um"] = serde_json::json!("500 um");
        let row = ingest_case(&record, &schema(), &Sources::load());
        assert!(row.answer.is_none());
        assert!(row.keyhole_residual.is_none());
        assert!(
            row.not_compared
                .as_deref()
                .unwrap_or("")
                .contains("steady_mean_um"),
            "{:?}",
            row.not_compared
        );
    }

    /// A record with no power or speed cannot be run, and is reported rather
    /// than run at a made-up operating point.
    #[test]
    fn a_record_without_a_usable_operating_point_is_not_compared() {
        for (key, value) in [
            ("power_w", serde_json::json!("800 W")),
            ("speed_mm_s", serde_json::json!(-175.0)),
            ("power_w", serde_json::json!(0.0)),
        ] {
            let mut record = synthetic_record();
            record[key] = value.clone();
            let row = ingest_case(&record, &schema(), &Sources::load());
            assert!(row.answer.is_none(), "{key} = {value}");
            assert!(row.keyhole_residual.is_none(), "{key} = {value}");
            assert!(
                row.not_compared
                    .as_deref()
                    .unwrap_or("")
                    .contains("power or travel speed"),
                "{key} = {value}: {:?}",
                row.not_compared
            );
        }
    }

    /// The model has no focus axis: a defocused case is printed and not
    /// compared, because an on-focus depth would answer a different question.
    #[test]
    fn a_defocused_case_is_printed_and_not_compared() {
        for defocus_um in [-20.0, 20.0] {
            let mut record = synthetic_record();
            record["focus"]["defocus_um"] = serde_json::json!(defocus_um);
            let row = ingest_case(&record, &schema(), &Sources::load());
            assert!(row.answer.is_none(), "{defocus_um} um");
            assert!(row.keyhole_residual.is_none(), "{defocus_um} um");
            assert!(
                row.not_compared
                    .as_deref()
                    .unwrap_or("")
                    .contains("no focus axis"),
                "{defocus_um} um: {:?}",
                row.not_compared
            );
            // The case's own values are still read and still printed.
            assert_eq!(row.keyhole_um, 500.0);
        }
        // An unstated focus is an unlisted parameter, and is refused the same way.
        let mut record = synthetic_record();
        record["focus"] = serde_json::json!({});
        let row = ingest_case(&record, &schema(), &Sources::load());
        assert!(row.answer.is_none());
        assert!(
            row.not_compared
                .as_deref()
                .unwrap_or("")
                .contains("unlisted parameter"),
            "{:?}",
            row.not_compared
        );
        // On focus is the one case the model can be asked about.
        let row = ingest_case(&synthetic_record(), &schema(), &Sources::load());
        assert!(row.keyhole_residual.is_some());
    }

    /// A layer with no thickness is not a joint the field can be built over.
    #[test]
    fn a_layer_without_thickness_is_not_compared() {
        let mut record = synthetic_record();
        record["material"]["stack"][1]["thickness_um"] = serde_json::json!(0.0);
        let row = ingest_case(&record, &schema(), &Sources::load());
        assert!(row.answer.is_none());
        assert!(
            row.not_compared
                .as_deref()
                .unwrap_or("")
                .contains("positive thickness"),
            "{:?}",
            row.not_compared
        );
    }

    /// A missing melt-pool depth costs the melt-pool line and not the keyhole
    /// residual: the two quantities stay independent.
    #[test]
    fn a_missing_melt_pool_depth_costs_only_that_residual() {
        let mut record = synthetic_record();
        record["melt_pool_depth_um"]["steady_mean_um"] = serde_json::Value::Null;
        let row = ingest_case(&record, &schema(), &Sources::load());
        assert!(row.keyhole_residual.is_some());
        assert!(row.melt_pool_residual.is_none());
    }

    /// The report never prints a bare NaN where a number should be.
    #[test]
    fn an_unstated_depth_is_printed_as_unstated() {
        assert_eq!(um(f64::NAN), "(not stated)");
        assert_eq!(um(12.34), "12.3 um");
    }

    /// The plant's own depths are finite and a keyhole is found at the fixture's
    /// operating point — otherwise the residual above would be a NaN wearing a
    /// sign.
    #[test]
    fn the_plant_answer_is_finite_and_has_a_keyhole() {
        let answer = plant_answer(
            800.0,
            175.0,
            &[
                (Material::aluminium(&Sources::load()), 450.0),
                (Material::copper(&Sources::load()), 300.0),
            ],
            &Sources::load(),
        );
        assert!(answer.keyhole_um.is_finite() && answer.keyhole_um > NO_KEYHOLE_UM);
        assert!(answer.melt_pool_um.is_finite());
        assert!(answer.melt_pool_um + 1e-6 >= answer.keyhole_um);
        assert!(answer.melt_film_um >= 0.0);
        assert!(answer.peak_c.is_finite());
    }

    /// A case outside the surrogate table's box is answered by the plant and
    /// flagged, because the table would have clamped it instead.
    #[test]
    fn a_case_outside_the_table_is_flagged_as_a_plant_run() {
        let inside = plant_answer(
            800.0,
            175.0,
            &[
                (Material::aluminium(&Sources::load()), 450.0),
                (Material::copper(&Sources::load()), 300.0),
            ],
            &Sources::load(),
        );
        let outside = plant_answer(
            90.0,
            175.0,
            &[
                (Material::aluminium(&Sources::load()), 450.0),
                (Material::copper(&Sources::load()), 300.0),
            ],
            &Sources::load(),
        );
        assert!(!inside.outside_table);
        assert!(outside.outside_table);
    }

    /// The model has two materials and no others: a case about a third one is
    /// not compared, rather than compared with a substitute.
    #[test]
    fn an_unsupported_stack_is_not_compared() {
        let mut record = synthetic_record();
        record["material"]["stack"][0]["name"] = serde_json::json!("Steel 304");
        let row = ingest_case(&record, &schema(), &Sources::load());
        assert!(row.answer.is_none());
        assert!(row.keyhole_residual.is_none());
        assert!(
            row.not_compared
                .as_deref()
                .unwrap_or("")
                .contains("aluminium and copper"),
            "{:?}",
            row.not_compared
        );
    }

    /// A one-layer case (bead on plate) is not the model's lap joint, so it is
    /// reported and not compared.
    #[test]
    fn a_single_layer_stack_is_not_compared() {
        let mut record = synthetic_record();
        record["material"]["stack"] = serde_json::json!([
            { "name": "Al 1050", "thickness_um": 750.0 }
        ]);
        let row = ingest_case(&record, &schema(), &Sources::load());
        assert!(row.answer.is_none());
        assert!(row
            .not_compared
            .as_deref()
            .unwrap_or("")
            .contains("two-layer"));
    }

    /// The material match reads `Ni-plated Cu` as copper and `Al 1050` as
    /// aluminium, and refuses to guess for anything else.
    #[test]
    fn materials_are_matched_by_name_and_never_guessed() {
        let sources = Sources::load();
        for name in ["Al 1050", "Al 1050-H14", "Aluminium 99.5", "aluminum"] {
            assert!(
                material_named(name, &sources).is_some(),
                "{name} is aluminium"
            );
        }
        for name in ["Cu", "Cu-ETP", "Ni-plated Cu", "Ni-plated Cu foil 300 um"] {
            assert!(material_named(name, &sources).is_some(), "{name} is copper");
        }
        // Anything else is not compared: not a titanium alloy that contains
        // aluminium, not a steel, not a designation that starts with a number.
        for name in ["Ti-6Al-4V", "Steel 304", "1.4301 stainless", ""] {
            assert!(
                material_named(name, &sources).is_none(),
                "{name} must not match"
            );
        }
        // The two are told apart by name, so a Cu layer is never run as Al.
        assert_eq!(
            material_named("Ni-plated Cu", &sources).map(|m| m.name),
            Some(Material::copper(&sources).name)
        );
    }

    /// The absent container is `no reference data` and not an error: the finding
    /// is the report.
    #[test]
    fn an_absent_container_reads_as_no_records() {
        let path = Path::new("config/reference/does-not-exist.json");
        assert!(read_json(path).is_err());
    }

    /// The descriptions are quoted in the schema's words and cut to a sentence,
    /// so the report cannot print a paragraph per field.
    #[test]
    fn descriptions_are_cut_to_a_sentence() {
        assert_eq!(first_sentence("One case. Two sentences."), "One case.");
        let long = "word ".repeat(40);
        assert!(first_sentence(&long).len() <= 100);
        for (_, description) in &schema().described {
            assert!(
                !description.trim().is_empty(),
                "every required field is described"
            );
        }
    }
}
