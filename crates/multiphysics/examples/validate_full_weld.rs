//! **Full-weld / surrogate validation report**: the reduced-order weld
//! surrogate against the published anchors of the provenance ledger, and
//! against a full-CFD reference that does not exist.
//!
//! ```text
//! cargo run -q -p multiphysics --example validate_full_weld
//! ```
//!
//! # The question this example answers
//!
//! Two things could check the surrogate (`docs/weld-surrogate.md`, a parameter
//! sweep of the reduced-order plant, interpolated): a **published anchor** — a
//! number printed by a paper — and a **full welding simulation** — a
//! LaserbeamFoam-class CFD case handed over through the reference interface of
//! `docs/full-weld-reference.md`. This report queries the surrogate where an
//! anchor exists, prints the residual, and prints the uncertainty terms next to
//! it. Then it reports the second column honestly:
//!
//! ```text
//!                       published anchor        full CFD reference
//!                       ----------------        ------------------
//! case files in repo    n/a (a paper)           0 (config/reference/ holds a
//!                                               schema and nothing else)
//! compared here          yes, one row            no — nothing to compare with
//! ```
//!
//! **No full CFD data was available.** No OpenFOAM run happened here, no case
//! record exists, no mesh, no solver field and no extracted depth. The report
//! counts the case records itself rather than asserting the count, and leaves
//! that column empty instead of filling it with the surrogate's own number —
//! which is the only dishonest move available here, and the one this example
//! refuses.
//!
//! # What this is not
//!
//! * **Not calibrated.** No constant was adjusted to make a row agree with a
//!   cross-section, a published figure, another model or a case. Nothing was
//!   fitted: the residual below is reported at the distance it is found.
//! * **Not a validation success.** The model does **not** reproduce the
//!   published anchor — the residual is 44 % of it, in the same direction and
//!   of the same order as `docs/validation.md` prints for the 2-D plant — and
//!   this example says so rather than averaging the gap away. One comparable
//!   anchor out of four is a residual report, not a validated model.
//! * **Not all anchors fitted.** Three of the four rows the ledger supports are
//!   deliberately **not** turned into residuals: the ring-modality point has no
//!   axis in this surrogate, the busbar penetration is a percentage of a sheet
//!   the ledger carries no operating point for, and the Cu-on-Al joint prints
//!   no penetration figure at all. Comparing a number with a model that does
//!   not represent its physics would manufacture agreement, so those rows say
//!   "not computed" and why.
//! * **No predicted weld penetration.** Every depth below is the keyhole depth
//!   this reduced-order model's energy balance produces, in micrometres,
//!   labelled as the model's own. It is not a weld penetration, not a weld
//!   recipe and not a number to weld by.
//!
//! See `docs/full-weld-validation.md` for the report this prints.

use std::path::Path;

use multiphysics::{
    Material, Station2DConfig, StationConfig, StationModel, StationModel2D, DISCLAIMER, MODEL_NAME,
    MODEL_NAME_2D,
};
use sim::{PlantConstants, Sources};

// ---------------------------------------------------------------------------
// The surrogate table
// ---------------------------------------------------------------------------
//
// The same table `crates/pipeline/examples/weld_surrogate.rs` builds, rebuilt
// here because one example cannot import another. Every axis value is the
// ledger's or a labelled sweep point, exactly as there; the `t90` column is not
// rebuilt because a depth residual needs no time to depth. Where the two
// disagree, the pipeline example is the definition and this is the copy — the
// test module pins the axes so a silent edit on one side shows up as a diff.

/// Powers of the sweep, in W. 650 W is `joint.alcu.core_min_w`, 800 W the
/// published core-only operating point (`core_min_w +
/// laser.power_step_limit_w`). **None of them is a weld recipe.**
const POWERS_W: [f64; 8] = [200.0, 300.0, 400.0, 500.0, 650.0, 800.0, 1000.0, 1200.0];

/// Travel speeds of the sweep, in mm/s. 175 is `joint.alcu.speed_mm_s`.
const SPEEDS_MM_S: [f64; 5] = [50.0, 100.0, 175.0, 250.0, 350.0];

/// Total stack thickness of the sweep, in µm. 750 is `joint.alcu.top_um +
/// joint.alcu.bottom_um`.
const STACKS_UM: [f64; 4] = [500.0, 750.0, 1000.0, 1400.0];

/// Aluminium's share of the stack (`450 / 750`), fixed so the sweep has one
/// thickness axis. Geometry only.
const AL_FRACTION: f64 = 0.6;

/// Simulated seconds per grid point: the cold plant's settle window.
const SETTLE_S: f64 = 0.040;

/// Control step of the sweep, in seconds. A labelled model choice.
const STEP_S: f64 = 1.0e-4;

/// Depth below which the model reports **no keyhole** (conduction mode).
const NO_KEYHOLE_UM: f64 = 1.0;

/// The 2-D cross-check's settle window: its keyhole depth is flat by 10 ms.
const TWO_D_SETTLE_S: f64 = 0.020;

/// Off-grid probes of the interpolation-error measurement: `(power_w,
/// speed_mm_s, stack_um)`, all strictly inside the box and off every node.
const OFF_GRID: [(f64, f64, f64); 12] = [
    (250.0, 75.0, 625.0),
    (250.0, 137.0, 875.0),
    (350.0, 75.0, 1200.0),
    (450.0, 210.0, 625.0),
    (575.0, 137.0, 875.0),
    (700.0, 300.0, 1200.0),
    (725.0, 60.0, 550.0),
    (900.0, 210.0, 875.0),
    (1100.0, 137.0, 1200.0),
    (1150.0, 300.0, 625.0),
    (325.0, 310.0, 1100.0),
    (1050.0, 90.0, 1300.0),
];

// ---------------------------------------------------------------------------
// The published side, and the reference interface
// ---------------------------------------------------------------------------

/// The one anchor the surrogate can be queried at: weld penetration depth at
/// 800 W core only, 175 mm/s, on the Al 450 µm / Cu 300 µm lap joint.
const ANCHOR_CORE_KEY: &str = "joint.alcu.pwc_core_only_mm";

/// The ring-modality anchor: 650 W core + 900 W ring. **No axis of the
/// surrogate represents a ring**, so this row prints no residual.
const ANCHOR_RING_KEY: &str = "joint.alcu.pwc_core_ring_mm";

/// The busbar anchor: a *percentage* of the 300 µm cell terminal, with **no
/// power and no speed** anywhere in the ledger. Not queryable, so no residual.
const ANCHOR_BUSBAR_KEY: &str = "joint.busbar.bottom_penetration_pct";

/// The thickness of the terminal the busbar percentage is taken over.
const BUSBAR_TERMINAL_KEY: &str = "joint.busbar.terminal_um";

/// The Cu-on-Al joint of Brezan et al. 2023: thicknesses and **no operating
/// point and no penetration figure**, so nothing to query and nothing to
/// compare.
const ANCHOR_CUAL_TOP_KEY: &str = "joint.cual.top_um";
const ANCHOR_CUAL_BOTTOM_KEY: &str = "joint.cual.bottom_um";

/// The modality gap: the average weld-penetration-depth error of a single OCT
/// beam placed on the keyhole bottom, printed by the Sokolov abstract (`kind:
/// sourced`). The size of "keyhole depth is not penetration depth".
const MODALITY_GAP_KEY: &str = "joint.alcu.wpd_error_core_mm";

/// The DOI every Sokolov anchor cites.
const ANCHOR_DOI: &str = "10.2351/7.0000336";

/// The reference interface: a schema, and (today) no case record.
const REFERENCE_DIR: &str = "config/reference";
const SCHEMA_FILE: &str = "full-weld-cases.schema.json";

// ---------------------------------------------------------------------------
// One grid point, and the surrogate over them
// ---------------------------------------------------------------------------

/// One operating point of the sweep: the plant's own answer, and nothing else.
#[derive(Clone, Copy, Debug, PartialEq)]
struct GridPoint {
    power_w: f64,
    speed_mm_s: f64,
    stack_um: f64,
    /// The **optical keyhole** depth in µm — the boiling isotherm the A-scan
    /// would show, clamped to the stack's thickness.
    keyhole_depth_um: f64,
    /// The boiling isotherm reached the back face: the row's number is a clamp
    /// and not a depth.
    blow_through: bool,
}

/// What one query of the surrogate answers.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Query {
    /// Interpolated keyhole depth in µm — the model's own number.
    depth_um: f64,
    /// The query fell outside the swept box and was answered at its edge: the
    /// surrogate clamps and says so, it never extrapolates.
    clamped: bool,
    /// A corner the query blends is a blow-through clamp.
    touches_blow_through: bool,
    /// A corner the query blends has no keyhole at all.
    touches_no_keyhole: bool,
}

/// The surrogate: the swept grid plus the trilinear interpolation over it.
struct Surrogate {
    /// Row-major over `[power][speed][stack]`.
    points: Vec<GridPoint>,
}

impl Surrogate {
    /// Build the whole table: 160 cold runs of the reduced-order plant.
    fn build() -> Surrogate {
        let mut points = Vec::with_capacity(POWERS_W.len() * SPEEDS_MM_S.len() * STACKS_UM.len());
        for &power_w in &POWERS_W {
            for &speed_mm_s in &SPEEDS_MM_S {
                for &stack_um in &STACKS_UM {
                    points.push(sweep_point(power_w, speed_mm_s, stack_um));
                }
            }
        }
        Surrogate { points }
    }

    fn point(&self, i: usize, j: usize, k: usize) -> &GridPoint {
        &self.points[(i * SPEEDS_MM_S.len() + j) * STACKS_UM.len() + k]
    }

    /// Interpolate the table at `(power_w, speed_mm_s, stack_um)`: trilinear
    /// over the eight corners of the cell the query falls in.
    fn query(&self, power_w: f64, speed_mm_s: f64, stack_um: f64) -> Query {
        let (i, fp, clamp_p) = locate(&POWERS_W, power_w);
        let (j, fv, clamp_v) = locate(&SPEEDS_MM_S, speed_mm_s);
        let (k, ft, clamp_t) = locate(&STACKS_UM, stack_um);
        let mut depth = 0.0;
        let mut blow = false;
        let mut no_keyhole = false;
        for (di, wp) in [(0usize, 1.0 - fp), (1, fp)] {
            for (dj, wv) in [(0usize, 1.0 - fv), (1, fv)] {
                for (dk, wt) in [(0usize, 1.0 - ft), (1, ft)] {
                    let w = wp * wv * wt;
                    // A corner of weight zero contributes nothing: not its
                    // number and not its flag. That is what makes a query on a
                    // grid node answer with that node, and only that node.
                    if w == 0.0 {
                        continue;
                    }
                    let corner = self.point(i + di, j + dj, k + dk);
                    depth += w * corner.keyhole_depth_um;
                    blow |= corner.blow_through;
                    no_keyhole |= corner.keyhole_depth_um < NO_KEYHOLE_UM;
                }
            }
        }
        Query {
            depth_um: depth,
            clamped: clamp_p || clamp_v || clamp_t,
            touches_blow_through: blow,
            touches_no_keyhole: no_keyhole,
        }
    }
}

/// Where `x` sits on a swept axis: the cell it falls in, the fraction across
/// it, and whether it had to be clamped to the axis's ends to get there.
///
/// An axis with one value cannot be interpolated, so it needs at least two —
/// and a non-increasing axis is a bug in the sweep, caught here instead of
/// producing a silently wrong table.
fn locate(axis: &[f64], x: f64) -> (usize, f64, bool) {
    assert!(axis.len() >= 2, "a swept axis needs at least two points");
    assert!(
        axis.windows(2).all(|w| w[0] < w[1]),
        "a swept axis must be strictly increasing: {axis:?}"
    );
    let last = axis.len() - 1;
    if x <= axis[0] {
        return (0, 0.0, x < axis[0]);
    }
    if x >= axis[last] {
        return (last - 1, 1.0, x > axis[last]);
    }
    let i = axis
        .iter()
        .position(|v| *v > x)
        .expect("x is inside the axis");
    (i - 1, (x - axis[i - 1]) / (axis[i] - axis[i - 1]), false)
}

/// Run the reduced-order plant at one operating point, cold, and read off its
/// settled keyhole depth.
///
/// `stack_um` is split at [`AL_FRACTION`] into the anchor joint's Al over Cu
/// pair, because the ledger carries thermal constants for no other partner: a
/// thickness step changes the **geometry** and nothing else.
fn sweep_point(power_w: f64, speed_mm_s: f64, stack_um: f64) -> GridPoint {
    let sources = Sources::load();
    let mut station = StationModel::new(StationConfig::lap(
        Material::aluminium(sources),
        stack_um * AL_FRACTION,
        Material::copper(sources),
        stack_um * (1.0 - AL_FRACTION),
        sources,
    ));
    station.set_step_s(STEP_S);
    for _ in 0..(SETTLE_S / STEP_S).round() as usize {
        let _ = station.advance_with_input(power_w, speed_mm_s);
    }
    GridPoint {
        power_w,
        speed_mm_s,
        stack_um,
        keyhole_depth_um: f64::from(station.depth_um()),
        blow_through: station.blow_through(),
    }
}

/// The 2-D axisymmetric station's settled keyhole depth at the same operating
/// point, in µm: a second reduced-order plant, and the most expensive one.
fn two_d_depth_um(power_w: f64, speed_mm_s: f64, stack_um: f64) -> f64 {
    let sources = Sources::load();
    let mut station = StationModel2D::new(Station2DConfig::lap(
        Material::aluminium(sources),
        stack_um * AL_FRACTION,
        Material::copper(sources),
        stack_um * (1.0 - AL_FRACTION),
        sources,
    ));
    station.advance_for_s(power_w, speed_mm_s, TWO_D_SETTLE_S);
    f64::from(station.depth_um())
}

// ---------------------------------------------------------------------------
// Small readers: the ledger's provenance text, and the reference directory
// ---------------------------------------------------------------------------

/// The provenance `kind` of a ledger entry (`sourced` / `derived` /
/// `assumption`), read from the compiled-in ledger JSON.
///
/// `sim::Sources` exposes the value, unit, DOI and note but not the label, and
/// the label matters here: the anchor this report compares against is itself an
/// `assumption`, because the embedded snapshot's abstract prints no penetration
/// depth. A residual against an `assumption` is not the same claim as a
/// residual against a `sourced` figure, so the report prints which it is.
fn ledger_kind<'a>(ledger: &'a serde_json::Value, key: &str) -> &'a str {
    ledger
        .get("entries")
        .and_then(|e| e.get(key))
        .and_then(|e| e.get("kind"))
        .and_then(|k| k.as_str())
        .unwrap_or("?")
}

/// The published uncertainty a ledger entry quotes in its own provenance text,
/// in mm — Sokolov's `0.68 +- 0.03 mm`, read from the entry's `assumption` text
/// rather than typed into this example. `None` where the text quotes none, and
/// the report then says "not stated" instead of inventing one.
fn quoted_uncertainty_mm(note: &str) -> Option<f64> {
    let after = note.split("+-").nth(1)?;
    let token: String = after
        .trim_start()
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.')
        .collect();
    token.parse().ok()
}

/// The case records in `dir`: every JSON file that is not the schema itself.
/// An absent directory is zero records and not an error, because the finding
/// "no case exists" is the finding either way.
fn case_files(dir: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<String> = entries
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|name| name.ends_with(".json") && name != SCHEMA_FILE)
        .collect();
    files.sort();
    files
}

// ---------------------------------------------------------------------------
// The report
// ---------------------------------------------------------------------------

/// One row of the anchor table, and how much of it this report can compare.
struct AnchorRow {
    /// The ledger key the published figure comes from.
    key: &'static str,
    /// The published quantity in words.
    what: &'static str,
    /// The published value as printed, with its unit.
    published: String,
    /// The published value's provenance: its ledger `kind` and its DOI.
    provenance: String,
    /// The operating point it belongs to, or why there is none to query.
    operating: String,
    /// The surrogate's keyhole depth there in mm, where the surrogate can be
    /// queried and represents the anchor's physics.
    surrogate_mm: Option<f64>,
    /// `surrogate - published` in mm, only where both sides are the same
    /// quantity. `None` is a finding, and the row says which one.
    residual_mm: Option<f64>,
    /// Why there is no residual, in the row's own words.
    status: &'static str,
}

fn main() {
    let sources = Sources::load();
    let ledger: serde_json::Value =
        serde_json::from_str(sim::EMBEDDED).expect("the compiled-in ledger parses");

    // --- the published side, straight from the ledger ---------------------
    let anchor_mm = sources.value(ANCHOR_CORE_KEY);
    let anchor_note = sources.note(ANCHOR_CORE_KEY).unwrap_or_default();
    assert_eq!(
        sources.doi(ANCHOR_CORE_KEY),
        Some(ANCHOR_DOI),
        "the anchor entry must cite {ANCHOR_DOI}"
    );
    let anchor_uncertainty_mm = quoted_uncertainty_mm(anchor_note);
    let ring_mm = sources.value(ANCHOR_RING_KEY);
    let ring_uncertainty_mm =
        quoted_uncertainty_mm(sources.note(ANCHOR_RING_KEY).unwrap_or_default());
    let busbar_pct = sources.value(ANCHOR_BUSBAR_KEY);
    let busbar_terminal_um = sources.value(BUSBAR_TERMINAL_KEY);
    let modality_gap_mm = sources.value(MODALITY_GAP_KEY);

    let speed_mm_s = sources.value("joint.alcu.speed_mm_s");
    // 800 W core only = 650 W (the minimum that penetrates) + the ledger's
    // 150 W power step: the same derivation `sim::PlantConstants` uses.
    let power_lo_w = sources.value("joint.alcu.core_min_w");
    let power_hi_w = power_lo_w + sources.value("laser.power_step_limit_w");
    let stack_um = sources.value("joint.alcu.top_um") + sources.value("joint.alcu.bottom_um");

    println!("WeldScope full-weld / surrogate validation report");
    println!("  surrogate  : the {MODEL_NAME} sweep of docs/weld-surrogate.md, interpolated");
    println!(
        "               ({} powers x {} speeds x {} stacks = {} grid points)",
        POWERS_W.len(),
        SPEEDS_MM_S.len(),
        STACKS_UM.len(),
        POWERS_W.len() * SPEEDS_MM_S.len() * STACKS_UM.len()
    );
    println!(
        "  cross-check: {MODEL_NAME_2D} (reduced-order axisymmetric 2-D), same operating point"
    );
    println!(
        "  anchor joint: Al {:.0} um over Cu {:.0} um (ledger geometry, not a weld recipe)",
        sources.value("joint.alcu.top_um"),
        sources.value("joint.alcu.bottom_um")
    );
    println!();

    // --- build the surrogate and measure its own interpolation error ------
    let started = std::time::Instant::now();
    let surrogate = Surrogate::build();
    let build_s = started.elapsed().as_secs_f64();

    // The interpolation error, measured against the plant rather than assumed.
    let diffs_um: Vec<f64> = OFF_GRID
        .iter()
        .map(|&(p, v, t)| {
            let plant = sweep_point(p, v, t).keyhole_depth_um;
            (surrogate.query(p, v, t).depth_um - plant).abs()
        })
        .collect();
    let interp_max_um = diffs_um.iter().copied().fold(0.0_f64, f64::max);
    let interp_mean_um = diffs_um.iter().sum::<f64>() / diffs_um.len() as f64;

    // --- the one comparable anchor ---------------------------------------
    let query = surrogate.query(power_hi_w, speed_mm_s, stack_um);
    let surrogate_mm = query.depth_um * 1.0e-3;
    // The plant run directly at the same point: a query on a grid node must
    // answer with that node, so this is a check on the query, not a second
    // opinion about the depth.
    let plant_mm = sweep_point(power_hi_w, speed_mm_s, stack_um).keyhole_depth_um * 1.0e-3;
    assert!(
        (plant_mm - surrogate_mm).abs() < 1.0e-9,
        "a query on a grid node must answer with that node: {surrogate_mm} vs {plant_mm}"
    );
    let residual_mm = surrogate_mm - anchor_mm;

    // The table's own resolution at the anchor: the depth step to the next
    // node on each axis. Below that step the surrogate cannot tell two
    // operating points apart, whatever the residual says.
    let next_power_w = POWERS_W[locate(&POWERS_W, power_hi_w).0 + 1];
    let next_speed_mm_s = SPEEDS_MM_S[locate(&SPEEDS_MM_S, speed_mm_s).0 + 1];
    let next_stack_um = STACKS_UM[locate(&STACKS_UM, stack_um).0 + 1];
    let step_power_um =
        (surrogate.query(next_power_w, speed_mm_s, stack_um).depth_um - query.depth_um).abs();
    let step_speed_um = (surrogate
        .query(power_hi_w, next_speed_mm_s, stack_um)
        .depth_um
        - query.depth_um)
        .abs();
    let step_stack_um = (surrogate
        .query(power_hi_w, speed_mm_s, next_stack_um)
        .depth_um
        - query.depth_um)
        .abs();

    // --- the anchor table -------------------------------------------------
    println!("1. Surrogate vs published anchors (a comparison, never a calibration)");
    println!();
    let rows = vec![
        AnchorRow {
            key: ANCHOR_CORE_KEY,
            what: "weld penetration depth",
            published: format!(
                "{anchor_mm:.3} mm {}",
                anchor_uncertainty_mm
                    .map(|u| format!("+/- {u:.2}"))
                    .unwrap_or_else(|| "(spread not stated)".to_string())
            ),
            provenance: format!(
                "{}, doi:{ANCHOR_DOI}",
                ledger_kind(&ledger, ANCHOR_CORE_KEY)
            ),
            operating: format!(
                "{power_hi_w:.0} W core only, {speed_mm_s:.0} mm/s, {stack_um:.0} um stack"
            ),
            surrogate_mm: Some(surrogate_mm),
            residual_mm: Some(residual_mm),
            status: "COMPARED: the one anchor the surrogate can be queried at",
        },
        AnchorRow {
            key: ANCHOR_RING_KEY,
            what: "weld penetration depth",
            published: format!(
                "{ring_mm:.3} mm {}",
                ring_uncertainty_mm
                    .map(|u| format!("+/- {u:.2}"))
                    .unwrap_or_else(|| "(spread not stated)".to_string())
            ),
            provenance: format!(
                "{}, doi:{ANCHOR_DOI}",
                ledger_kind(&ledger, ANCHOR_RING_KEY)
            ),
            operating: format!(
                "{power_lo_w:.0} W core + {:.0} W ring, {speed_mm_s:.0} mm/s",
                sources.value("joint.alcu.ring_w")
            ),
            surrogate_mm: None,
            residual_mm: None,
            status: "NOT COMPARED: the surrogate has no ring axis, so a core-only depth at \
                     650 W would answer a different question than the anchor asks",
        },
        AnchorRow {
            key: ANCHOR_BUSBAR_KEY,
            what: "share of the bottom sheet penetrated",
            published: format!("{busbar_pct:.0} % of a {busbar_terminal_um:.0} um terminal"),
            provenance: format!(
                "{}, doi:{}",
                ledger_kind(&ledger, ANCHOR_BUSBAR_KEY),
                sources.doi(ANCHOR_BUSBAR_KEY).unwrap_or("none")
            ),
            operating: "none: the ledger carries no busbar power and no busbar speed".to_string(),
            surrogate_mm: None,
            residual_mm: None,
            status: "NOT COMPARED: nothing to query, and a percentage of a sheet is not a \
                     keyhole depth",
        },
        AnchorRow {
            key: ANCHOR_CUAL_TOP_KEY,
            what: "joint thicknesses, and no penetration figure at all",
            published: format!(
                "{:.0} um Cu over {:.0} um Al 1050",
                sources.value(ANCHOR_CUAL_TOP_KEY),
                sources.value(ANCHOR_CUAL_BOTTOM_KEY)
            ),
            provenance: format!(
                "{}, doi:{}",
                ledger_kind(&ledger, ANCHOR_CUAL_TOP_KEY),
                sources.doi(ANCHOR_CUAL_TOP_KEY).unwrap_or("none")
            ),
            operating: "none: the corpus prints no operating point for this joint".to_string(),
            surrogate_mm: None,
            residual_mm: None,
            status: "NOT COMPARED: there is no published depth on this row to compare with",
        },
    ];
    println!(
        "  {:<32} {:<24} {:>11} {:>11}",
        "ledger key", "published anchor", "surrogate", "residual"
    );
    println!(
        "  {:<32} {:<24} {:>11} {:>11}",
        "--------------------------------",
        "------------------------",
        "-----------",
        "-----------"
    );
    for row in &rows {
        println!(
            "  {:<32} {:<24} {:>11} {:>11}",
            row.key,
            row.published,
            row.surrogate_mm
                .map(|d| format!("{d:.3} mm"))
                .unwrap_or_else(|| "(none)".to_string()),
            row.residual_mm
                .map(|r| format!("{r:+.3} mm"))
                .unwrap_or_else(|| "(none)".to_string()),
        );
        println!("      published   : {} ({})", row.what, row.provenance);
        println!("      operating   : {}", row.operating);
        println!("      calibration : not calibrated - no constant was fitted to this row");
        println!("      prediction  : no predicted weld penetration, on this row or any other");
        println!("      {}", row.status);
    }
    println!();
    println!("  One residual out of four anchors is a residual report, not a validated model.");
    println!("  The three rows without a residual are the honest part: a number compared with a");
    println!("  model that does not represent its physics would manufacture agreement.");
    println!();

    // --- the residual, with its terms ------------------------------------
    println!("2. The residual, and the uncertainty terms next to it");
    println!();
    println!(
        "  surrogate keyhole depth   {surrogate_mm:.3} mm   ({MODEL_NAME}, {power_hi_w:.0} W, \
         {speed_mm_s:.0} mm/s, {stack_um:.0} um stack, {SETTLE_S:.3} s simulated)"
    );
    println!(
        "  published anchor          {anchor_mm:.3} mm {}",
        anchor_uncertainty_mm
            .map(|u| format!("+/- {u:.2}"))
            .unwrap_or_else(|| "(uncertainty not stated)".to_string())
    );
    println!(
        "  residual (surrogate - published) {residual_mm:+.3} mm = {:.0} % of the anchor, \
         {:.1}x the published spread",
        100.0 * residual_mm.abs() / anchor_mm,
        residual_mm.abs() / anchor_uncertainty_mm.unwrap_or(f64::NAN)
    );
    // The query's own flags: a residual against a clamp or against the keyhole's
    // onset would not be a depth residual, so the report states which it is.
    println!(
        "  query flags    clamped={} touches_blow_through={} touches_no_keyhole={}",
        query.clamped, query.touches_blow_through, query.touches_no_keyhole
    );
    if query.clamped || query.touches_blow_through || query.touches_no_keyhole {
        println!("  WARNING: this query blends a clamp or a conduction-mode corner, so the");
        println!("  residual above is not a depth against a depth.");
    } else {
        println!("  all three false: the residual compares a settled depth with a depth, and is");
        println!("  not an artefact of a clamp or of the keyhole's onset.");
    }
    println!();
    println!("  The terms, kept apart on purpose: none of them is folded into one number, none");
    println!("  of them is a measurement uncertainty of WeldScope's, and none is subtracted");
    println!("  from the residual. The share column is each term over |residual|:");
    println!();
    let share = |term_mm: f64| 100.0 * term_mm / residual_mm.abs();
    println!(
        "    published uncertainty   +/- {:.3} mm   {:>5.0} %   Sokolov's spread on their own \
         cross-section; it is not ours",
        anchor_uncertainty_mm.unwrap_or(f64::NAN),
        anchor_uncertainty_mm.map(share).unwrap_or(f64::NAN)
    );
    println!(
        "    surrogate interpolation {:>4.1} um max   {:>5.0} %   the error the table adds on \
         top of its own plant, measured at {} off-grid probes ({:.1} um mean)",
        interp_max_um,
        share(interp_max_um * 1.0e-3),
        OFF_GRID.len(),
        interp_mean_um
    );
    println!(
        "    table resolution        {:>4.1} / {:.1} / {:.1} um        depth step to the next \
         power / speed / stack node: finer than this, the table cannot tell two points apart",
        step_power_um, step_speed_um, step_stack_um
    );
    println!(
        "    modality gap            {:.3} mm     {:>5.0} %   keyhole depth is not penetration \
         depth ({MODALITY_GAP_KEY}, {})",
        modality_gap_mm,
        share(modality_gap_mm),
        ledger_kind(&ledger, MODALITY_GAP_KEY)
    );
    println!(
        "    anchor label            {:<10}        the anchor's own ledger kind: the embedded \
         snapshot's abstract prints no penetration depth",
        ledger_kind(&ledger, ANCHOR_CORE_KEY)
    );
    println!();
    println!(
        "  Read plainly: the modality gap is three quarters of the residual, so part of the gap \
         is the",
    );
    println!(
        "  quantity difference and not the model; if it acted in full towards shallower, \
         {:.3} mm would",
        (residual_mm.abs() - modality_gap_mm).abs()
    );
    println!("  remain unexplained. It is an unsigned average error from another experiment, so");
    println!(
        "  this is an order-of-magnitude reading and not a correction: applying it would be a"
    );
    println!("  calibration, and nothing here is calibrated. The surrogate is too shallow at this");
    println!("  operating point and the gap is reported, not closed. NOT CALIBRATED: no");
    println!("  cross-section, no sensor trace, no CFD case and no fit was used to make these");
    println!("  numbers meet. No number above is a predicted weld penetration.");
    println!();

    // --- the second plant, and the map that is anchored on the anchor -----
    println!("3. Three reduced-order plants at the same operating point (model form, not data)");
    println!();
    let constants = PlantConstants::from_sources(sources);
    let (map_um, map_blow) = constants.d_ss_um(
        power_hi_w,
        speed_mm_s,
        stack_um * AL_FRACTION,
        stack_um * (1.0 - AL_FRACTION),
    );
    let two_d_um = two_d_depth_um(power_hi_w, speed_mm_s, stack_um);
    println!(
        "  sim empirical map (anchored on the published 0.68 mm)  {map_um:>7.1} um{}",
        if map_blow { "  (clamp)" } else { "" }
    );
    println!(
        "  1-D column (the surrogate's plant)                      {:>7.1} um",
        surrogate_mm * 1.0e3
    );
    println!("  {MODEL_NAME_2D} (2-D axisymmetric)                       {two_d_um:>7.1} um");
    let spread = map_um.max(surrogate_mm * 1e3).max(two_d_um)
        / map_um.min(surrogate_mm * 1e3).min(two_d_um).max(1e-9);
    println!(
        "  spread max/min: {spread:.1}x — all three are reduced-order, none is calibrated, and"
    );
    println!("  the map agrees with the anchor only because it is anchored on it (circular),");
    println!("  so its agreement is not evidence and the physical plants' disagreement is the");
    println!("  honest size of this surrogate's absolute depth: no predicted weld penetration.");
    println!();

    // --- the full-CFD reference column ----------------------------------
    println!("4. The full-CFD reference column");
    println!();
    let schema = Path::new(REFERENCE_DIR).join(SCHEMA_FILE);
    let cases = case_files(Path::new(REFERENCE_DIR));
    println!(
        "  reference schema : {} ({})",
        schema.display(),
        if schema.is_file() {
            "present"
        } else {
            "ABSENT"
        }
    );
    println!(
        "  case records     : {} in {REFERENCE_DIR}/ {}",
        cases.len(),
        if cases.is_empty() {
            "— the schema describes a record that does not exist"
        } else {
            "— NOT read by this example, which therefore still compares nothing"
        }
    );
    println!("  NO FULL CFD DATA WAS AVAILABLE: no OpenFOAM run was performed here, no case");
    println!("  directory, no mesh, no solver field, no extracted depth, no spatter count. The");
    println!("  full-CFD column of section 1 is therefore empty, and it stays empty rather than");
    println!("  being filled with the surrogate's own number. A case record, when one exists,");
    println!("  adds a second residual next to the first and calibrates nothing.");
    println!();

    // --- cost, then the status block ------------------------------------
    println!(
        "  cost: {build_s:.2} s to build the {}-point table, {:.2} s for the whole report",
        POWERS_W.len() * SPEEDS_MM_S.len() * STACKS_UM.len(),
        started.elapsed().as_secs_f64()
    );
    println!();
    println!("STATUS:");
    println!(
        "  compared          one published anchor ({}), residual {residual_mm:+.3} mm",
        ANCHOR_CORE_KEY
    );
    println!(
        "  not compared      two anchors with no representable physics or no operating point,"
    );
    println!("                    one with no published depth: reported as such, not fitted");
    println!("  full CFD          no full CFD data was available; the column is empty");
    println!("  calibration       not calibrated — nothing was fitted, to anything");
    println!("  weld penetration  no predicted weld penetration, in any row");
    println!("  verdict           the surrogate does NOT reproduce the published anchor; the");
    println!("                    residual is the finding, and it is a calibration gap and not");
    println!("                    an accuracy figure");
    println!();
    println!("  {DISCLAIMER}");

    // The report is only honest if its own arithmetic is finite: a NaN residual
    // would read as a comparison that never happened.
    assert!(
        residual_mm.is_finite() && anchor_mm > 0.0 && surrogate_mm.is_finite(),
        "the residual must be finite against a positive anchor"
    );
    assert!(
        interp_max_um.is_finite() && spread.is_finite(),
        "the uncertainty terms must be finite"
    );
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    /// A query on a grid node must answer with that node and only that node:
    /// the residual is a comparison with the plant, not with a blend.
    #[test]
    fn a_query_on_a_grid_node_is_that_node() {
        let surrogate = Surrogate::build();
        for &p in &POWERS_W {
            for &v in &SPEEDS_MM_S {
                for &t in &STACKS_UM {
                    let q = surrogate.query(p, v, t);
                    let node = sweep_point(p, v, t).keyhole_depth_um;
                    assert!((q.depth_um - node).abs() < 1e-9, "off node at {p}/{v}/{t}");
                    assert!(!q.clamped, "an on-node query is never clamped");
                }
            }
        }
    }

    /// The surrogate never extrapolates: outside the box it answers at the edge
    /// and says so.
    #[test]
    fn the_surrogate_clamps_and_flags_instead_of_extrapolating() {
        let surrogate = Surrogate::build();
        let low = surrogate.query(1.0, 1.0, 1.0);
        assert!(low.clamped);
        assert!(
            (low.depth_um
                - surrogate
                    .query(POWERS_W[0], SPEEDS_MM_S[0], STACKS_UM[0])
                    .depth_um)
                .abs()
                < 1e-9
        );
        let high = surrogate.query(99_999.0, 99_999.0, 99_999.0);
        assert!(high.clamped);
        let inside = surrogate.query(733.0, 133.0, 877.0);
        assert!(!inside.clamped);
    }

    /// The table is monotone in power (deeper) and in speed (shallower) away
    /// from the clamps — the trend the surrogate exists to carry.
    #[test]
    fn the_table_deepens_with_power_and_shallows_with_speed() {
        let surrogate = Surrogate::build();
        for j in 0..SPEEDS_MM_S.len() {
            for k in 0..STACKS_UM.len() {
                for i in 1..POWERS_W.len() {
                    assert!(
                        surrogate.point(i, j, k).keyhole_depth_um
                            >= surrogate.point(i - 1, j, k).keyhole_depth_um,
                        "power is not monotone at speed {j} stack {k}"
                    );
                }
            }
        }
        for i in 0..POWERS_W.len() {
            for k in 0..STACKS_UM.len() {
                for j in 1..SPEEDS_MM_S.len() {
                    let (fast, slow) = (
                        surrogate.point(i, j, k).keyhole_depth_um,
                        surrogate.point(i, j - 1, k).keyhole_depth_um,
                    );
                    // A conduction-mode row carries no keyhole at all, so the
                    // comparison is only meaningful where both rows have one.
                    if fast >= NO_KEYHOLE_UM && slow >= NO_KEYHOLE_UM {
                        assert!(fast <= slow, "speed is not monotone at power {i} stack {k}");
                    }
                }
            }
        }
    }

    /// The interpolation error is measured, bounded and small against the
    /// table's own depth range — that bound is the only accuracy this surrogate
    /// claims, and it is about itself.
    #[test]
    fn the_interpolation_error_is_measured_and_bounded() {
        let surrogate = Surrogate::build();
        let range_um = surrogate
            .points
            .iter()
            .map(|p| p.keyhole_depth_um)
            .fold(0.0_f64, f64::max);
        let max_diff = OFF_GRID
            .iter()
            .map(|&(p, v, t)| {
                (surrogate.query(p, v, t).depth_um - sweep_point(p, v, t).keyhole_depth_um).abs()
            })
            .fold(0.0_f64, f64::max);
        assert!(range_um > 0.0);
        assert!(
            max_diff / range_um < 0.10,
            "max diff {max_diff} of range {range_um}"
        );
    }

    /// The residual is `surrogate - published`, and its sign says which side is
    /// deeper. A test that pinned the value would pin the model; this one pins
    /// the arithmetic.
    #[test]
    fn the_residual_is_surrogate_minus_published() {
        let sources = Sources::load();
        let anchor_mm = sources.value(ANCHOR_CORE_KEY);
        let power_hi_w =
            sources.value("joint.alcu.core_min_w") + sources.value("laser.power_step_limit_w");
        let stack_um = sources.value("joint.alcu.top_um") + sources.value("joint.alcu.bottom_um");
        let surrogate = Surrogate::build();
        let depth_mm = surrogate
            .query(power_hi_w, sources.value("joint.alcu.speed_mm_s"), stack_um)
            .depth_um
            * 1e-3;
        let residual = depth_mm - anchor_mm;
        assert!(residual.is_finite());
        assert_eq!(residual.is_sign_negative(), depth_mm < anchor_mm);
        // The published anchor is not reproduced, and the report says so.
        assert!(
            residual.abs()
                > quoted_uncertainty_mm(sources.note(ANCHOR_CORE_KEY).unwrap_or_default())
                    .unwrap_or(0.0)
        );
    }

    /// The uncertainty is read out of the ledger's own provenance text, so it
    /// cannot drift away from the paper it quotes — and an entry that quotes
    /// none yields `None` instead of an invented number.
    #[test]
    fn the_published_uncertainty_comes_from_the_ledger_text() {
        let sources = Sources::load();
        let core = quoted_uncertainty_mm(sources.note(ANCHOR_CORE_KEY).unwrap_or_default());
        let ring = quoted_uncertainty_mm(sources.note(ANCHOR_RING_KEY).unwrap_or_default());
        assert_eq!(core, Some(0.03));
        assert_eq!(ring, Some(0.02));
        assert_eq!(quoted_uncertainty_mm("no spread is quoted here"), None);
        assert_eq!(quoted_uncertainty_mm("0.68 +- mm"), None);
    }

    /// Every anchor this report prints is a real ledger entry with the DOI it
    /// claims: the published side is never a number typed into an example.
    #[test]
    fn every_anchor_is_a_ledger_entry() {
        let sources = Sources::load();
        for key in [
            ANCHOR_CORE_KEY,
            ANCHOR_RING_KEY,
            ANCHOR_BUSBAR_KEY,
            ANCHOR_CUAL_TOP_KEY,
            ANCHOR_CUAL_BOTTOM_KEY,
            MODALITY_GAP_KEY,
        ] {
            assert!(
                sources.value(key).is_finite(),
                "{key} must be a ledger entry"
            );
        }
        for key in [ANCHOR_CORE_KEY, ANCHOR_RING_KEY, MODALITY_GAP_KEY] {
            assert_eq!(
                sources.doi(key),
                Some(ANCHOR_DOI),
                "{key} must cite {ANCHOR_DOI}"
            );
        }
        let ledger: serde_json::Value = serde_json::from_str(sim::EMBEDDED).unwrap();
        for key in [ANCHOR_CORE_KEY, ANCHOR_RING_KEY, ANCHOR_BUSBAR_KEY] {
            assert!(
                !ledger_kind(&ledger, key).is_empty(),
                "{key} must carry a kind"
            );
        }
    }

    /// The case-record counter excludes the schema and reports zero for an
    /// absent directory: "no case exists" must not depend on the directory
    /// being there to say so.
    #[test]
    fn the_case_counter_counts_records_and_not_the_schema() {
        assert_eq!(case_files(Path::new("no/such/dir")), Vec::<String>::new());
        let dir = std::env::temp_dir().join(format!("weldscope-cases-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(SCHEMA_FILE), "{}").unwrap();
        assert_eq!(
            case_files(&dir),
            Vec::<String>::new(),
            "the schema is not a case"
        );
        std::fs::write(dir.join("a-case.json"), "{}").unwrap();
        std::fs::write(dir.join("notes.txt"), "not json").unwrap();
        assert_eq!(case_files(&dir), vec!["a-case.json".to_string()]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// The swept axes are the ledger's own anchor values where they claim to
    /// be, so a drifted copy of the pipeline example shows up as a failing test
    /// rather than as a silently different surrogate.
    #[test]
    fn the_swept_axes_carry_the_ledger_anchor_values() {
        let sources = Sources::load();
        let power_hi_w =
            sources.value("joint.alcu.core_min_w") + sources.value("laser.power_step_limit_w");
        let stack_um = sources.value("joint.alcu.top_um") + sources.value("joint.alcu.bottom_um");
        assert!(POWERS_W.contains(&sources.value("joint.alcu.core_min_w")));
        assert!(POWERS_W.contains(&power_hi_w));
        assert!(SPEEDS_MM_S.contains(&sources.value("joint.alcu.speed_mm_s")));
        assert!(STACKS_UM.contains(&stack_um));
        assert!((AL_FRACTION - sources.value("joint.alcu.top_um") / stack_um).abs() < 1e-12);
    }
}
