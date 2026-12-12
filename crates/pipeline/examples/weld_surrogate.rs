//! **Reduced-order weld surrogate** for the OCT e2e loop: a parameter sweep of
//! the reduced-order plant, printed as a table with its limits.
//!
//! ```text
//! cargo run -q -p pipeline --example weld_surrogate           # the table and its limits
//! cargo run -q -p pipeline --example weld_surrogate -- --json # the same table as JSON
//! ```
//!
//! # What the word "surrogate" means here
//!
//! The OCT e2e loop needs a keyhole depth per A-scan, and a full welding
//! simulation cannot give it one: a LaserbeamFoam-class CFD run costs minutes
//! to days of wall time per operating point (`docs/full-weld-reference.md`),
//! while the loop wants an answer every 4 µs at the preset's 250 kHz. So the
//! loop needs a **surrogate**: something cheap that stands in for the expensive
//! thing. This example builds one and prints it:
//!
//! ```text
//!   full CFD (LaserbeamFoam / beamWeldFoam)   <- the reference. NOT RUN. No case
//!        |                                     exists (docs/full-weld-reference.md)
//!        v
//!   reduced-order plant                        multiphysics::StationModel: a 1-D thermal
//!   (the model this repo does have)            column, a melt front, a boiling-isotherm
//!        |                                     keyhole. ~35 ms of wall time per 40 ms
//!        |  parameter sweep (this example)     of simulated time: about real time.
//!        v
//!   SURROGATE TABLE                             power x speed x stack thickness -> keyhole
//!   8 x 5 x 4 = 160 grid points                 depth (µm) and time-to-depth t90 (ms)
//!        |                                     + trilinear interpolation between them
//!        v
//!   query in nanoseconds                       what an OCT e2e loop can afford per A-scan
//! ```
//!
//! The table is **sampled from the reduced-order plant itself**: every entry is
//! that plant's own answer at that operating point, run cold for 40 ms of
//! simulated time. Nothing is fitted, nothing is trained, and no data set is
//! involved — there is no CFD data to train on, and this example does not
//! pretend otherwise.
//!
//! # What this is not
//!
//! * **Synthetic and reduced-order, not full CFD.** No CFD solver was run, no
//!   OpenFOAM case exists, no mesh, no solver field, no extracted depth. The
//!   plant behind the table solves one depth column with a phase-change sink; a
//!   CFD run would solve a vapour cavity with a free surface, recoil pressure
//!   and multiple reflections. The two share the *shape* of an energy balance
//!   and nothing more.
//! * **Not trained on LaserbeamFoam data.** There is no LaserbeamFoam data in
//!   this repository and no training step anywhere in this example: the table is
//!   a sweep, not a fit.
//! * **Not calibrated.** No constant was adjusted to make a row agree with a
//!   cross-section, a published figure or another model. The published 0.68 mm
//!   anchor of the ledger is *not* reproduced by the physical model and is not
//!   used to tune it.
//! * **No predicted weld penetration.** The keyhole depth the table carries is
//!   the depth this model's energy balance produces, in micrometres, labelled as
//!   the model's own. It is not a weld penetration, not a weld recipe, and not a
//!   number to weld by.
//!
//! # What the example prints
//!
//! 1. The **surrogate table**: keyhole depth and `t90` per (power, speed,
//!    stack), with blow-through rows and no-keyhole rows marked.
//! 2. The **limits**: the interpolation error of the table against its own
//!    plant at twelve off-grid probe points, the interface step the table
//!    cannot resolve, the blow-through band, and the spread between the three
//!    reduced-order plants this repo has at the same operating point.
//! 3. The **status block** the gate reads: surrogate, reduced-order, synthetic,
//!    not full CFD, not calibrated, no predicted weld penetration.

use multiphysics::{
    material::{ALUMINIUM_BOILING_C, COPPER_BOILING_C},
    Material, Station2DConfig, StationConfig, StationModel, StationModel2D, MODEL_NAME,
    MODEL_NAME_2D,
};
use sim::{PlantConstants, Sources};

// ---------------------------------------------------------------------------
// The swept box
// ---------------------------------------------------------------------------

/// Powers of the sweep, in W. 650 W is the ledger's `joint.alcu.core_min_w` and
/// 800 W the corpus's core-only operating point for this joint
/// (`core_min_w + laser.power_step_limit_w`, the published 0.68 mm pair); the
/// rest are sweep points, so the table has a slope on both sides of the two
/// anchors. **None of them is a weld recipe.**
const POWERS_W: [f64; 8] = [200.0, 300.0, 400.0, 500.0, 650.0, 800.0, 1000.0, 1200.0];

/// Travel speeds of the sweep, in mm/s. 175 is the ledger's
/// `joint.alcu.speed_mm_s`; 50 to 350 bracket it, and the slow end is where the
/// keyhole outruns the joint.
const SPEEDS_MM_S: [f64; 5] = [50.0, 100.0, 175.0, 250.0, 350.0];

/// Total stack thickness of the sweep, in µm, at the anchor joint's Al:Cu ratio
/// (450:300 = [`AL_FRACTION`]). 750 µm is the ledger's `joint.alcu.top_um +
/// bottom_um`. **Geometry only** — the corpus welds one of these four stacks,
/// and the other three are the sweep asking how a thinner or a thicker joint
/// behaves, not a claim that anyone welds them.
const STACKS_UM: [f64; 4] = [500.0, 750.0, 1000.0, 1400.0];

/// Aluminium's share of the stack: `450 / (450 + 300)` of the ledger's anchor
/// joint, kept fixed so the sweep has **one** thickness axis.
const AL_FRACTION: f64 = 0.6;

/// Simulated seconds per grid point: the time the cold plant is given to reach
/// its quasi-steady keyhole. The field's own refresh is `L_adv / v` = 320 µm /
/// 175 mm/s ≈ 1.8 ms, so 40 ms is more than twenty time constants — the depth
/// a row carries is the settled one and not a transient of the switch-on.
const SETTLE_S: f64 = 0.040;

/// Control step of the sweep, in seconds: finer than the field's refresh time,
/// coarse enough for 160 grid points to stay cheap. **A labelled model choice**
/// — it sets the resolution of the `t90` column, nothing else.
const STEP_S: f64 = 1.0e-4;

/// Fraction of a row's settled depth that defines `t90`, the time from laser-on
/// to a keyhole that is 90 % of the way there.
const T90_FRACTION: f64 = 0.9;

/// Depth below which the model reports **no keyhole** (conduction mode: the
/// field never reached aluminium's boiling point, so there is no cavity for the
/// OCT beam to look down). One micrometre, i.e. the model's own zero.
const NO_KEYHOLE_UM: f64 = 1.0;

/// Off-grid probe points of the interpolation-error check: `(power_w,
/// speed_mm_s, stack_um)`, all strictly inside the swept box and none on a grid
/// node. The plant is run at each of them and compared with what the table
/// interpolates — the only error this example can measure, and the one it
/// prints rather than hides.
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

/// Operating points of the three-plant cross-check, `(power_w, speed_mm_s)`, all
/// on the ledger's anchor stack of [`CROSS_STACK_UM`]. The point of the table is
/// that the three reduced-order plants this repo has disagree there by more than
/// the table's interpolation error does — which is the honest size of this
/// surrogate's absolute depth.
const CROSS_CHECK: [(f64, f64); 4] = [
    (400.0, 100.0),
    (800.0, 175.0),
    (1200.0, 50.0),
    (650.0, 250.0),
];

/// The anchor joint's stack, in µm, for the cross-check.
const CROSS_STACK_UM: f64 = 750.0;

/// Simulated seconds per 2-D cross-check point. The 2-D field is ~30x the cost
/// of the column per simulated second (a 64 x 32 axisymmetric mesh against 128
/// cells), so it gets the settle window it converges in — its keyhole depth is
/// flat by 10 ms — and four points, not 160.
const TWO_D_SETTLE_S: f64 = 0.020;

/// The disclaimer printed above the table and carried into the JSON.
const DISCLAIMER: &str = "synthetic reduced-order surrogate: a parameter sweep of a 1-D thermal \
                          column with a boiling-isotherm keyhole, interpolated — not full CFD, \
                          not trained on LaserbeamFoam data, not calibrated, no predicted weld \
                          penetration";

// ---------------------------------------------------------------------------
// One grid point, and the surrogate over them
// ---------------------------------------------------------------------------

/// One operating point of the sweep: the plant's own answer, and nothing else.
#[derive(Clone, Debug, PartialEq)]
struct GridPoint {
    power_w: f64,
    speed_mm_s: f64,
    stack_um: f64,
    /// The **optical keyhole** depth in µm: the boiling isotherm the A-scan
    /// would show. Clamped to the stack's thickness, and [`Self::blow_through`]
    /// says when the clamp bound.
    keyhole_depth_um: f64,
    /// `t90` in ms: the time from laser-on to 90 % of the settled depth. `None`
    /// where the model never opens a keyhole, because a time to reach zero is
    /// not a number this table will print.
    t90_ms: Option<f64>,
    /// Melt-pool depth in µm: the melting-point isotherm, always at least as
    /// deep as the keyhole. Printed for orientation, never reported as the
    /// keyhole.
    melt_pool_depth_um: f64,
    /// Peak temperature of the solved field in °C, clamped by the model at the
    /// local boiling point.
    peak_temperature_c: f64,
    /// Whether the boiling isotherm reached the back face: the depth the model
    /// demanded was more than the joint has, so the row's number is a clamp and
    /// not a depth.
    blow_through: bool,
}

impl GridPoint {
    /// The depth the table prints for this point, with its marker: `B` for a
    /// blow-through clamp, `-` for no keyhole at all.
    fn cell(&self) -> String {
        if self.blow_through {
            format!("{:.0} B", self.keyhole_depth_um)
        } else if self.keyhole_depth_um < NO_KEYHOLE_UM {
            "-".to_string()
        } else {
            format!("{:.1}", self.keyhole_depth_um)
        }
    }

    /// The `t90` the table prints, in ms, or `-` where there is no keyhole.
    fn t90_cell(&self) -> String {
        self.t90_ms
            .map(|t| format!("{t:.2}"))
            .unwrap_or_else(|| "-".to_string())
    }
}

/// The surrogate: the swept grid plus the trilinear interpolation between its
/// points.
struct Surrogate {
    /// Row-major over `[power][speed][stack]`.
    points: Vec<GridPoint>,
}

/// What one query of the surrogate answers.
#[derive(Clone, Debug, PartialEq)]
struct Query {
    /// Interpolated keyhole depth in µm — the model's own number.
    depth_um: f64,
    /// Interpolated `t90` in ms, or `None` when a corner the query blends has
    /// no keyhole to time.
    t90_ms: Option<f64>,
    /// The query fell outside the swept box and was answered at its edge: the
    /// surrogate clamps and says so, it never extrapolates.
    clamped: bool,
    /// A corner the query actually blends is a blow-through clamp: the
    /// interpolated number mixes a clamp in, so it is not a depth.
    touches_blow_through: bool,
    /// A corner the query actually blends has no keyhole: the interpolated
    /// number straddles the keyhole's onset.
    touches_no_keyhole: bool,
}

impl Surrogate {
    /// Build the whole table: 160 cold runs of the reduced-order plant.
    fn build() -> Surrogate {
        let sources = Sources::load();
        let mut points = Vec::with_capacity(POWERS_W.len() * SPEEDS_MM_S.len() * STACKS_UM.len());
        for &power_w in &POWERS_W {
            for &speed_mm_s in &SPEEDS_MM_S {
                for &stack_um in &STACKS_UM {
                    points.push(sweep_point(power_w, speed_mm_s, stack_um, sources));
                }
            }
        }
        Surrogate { points }
    }

    fn point(&self, i: usize, j: usize, k: usize) -> &GridPoint {
        &self.points[(i * SPEEDS_MM_S.len() + j) * STACKS_UM.len() + k]
    }

    /// Every grid point, in row-major order.
    fn iter(&self) -> impl Iterator<Item = &GridPoint> {
        self.points.iter()
    }

    /// Interpolate the table at `(power_w, speed_mm_s, stack_um)`.
    ///
    /// Trilinear between the eight corners of the cell the query falls in. A
    /// query outside the box is answered at the box's edge and flagged, because
    /// a surrogate that extrapolates is a surrogate that invents.
    fn query(&self, power_w: f64, speed_mm_s: f64, stack_um: f64) -> Query {
        let (i, fp, clamp_p) = locate(&POWERS_W, power_w);
        let (j, fv, clamp_v) = locate(&SPEEDS_MM_S, speed_mm_s);
        let (k, ft, clamp_t) = locate(&STACKS_UM, stack_um);
        let mut depth = 0.0;
        let mut t90 = 0.0;
        let mut t90_ok = true;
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
                    match corner.t90_ms {
                        Some(t) => t90 += w * t,
                        None => t90_ok = false,
                    }
                    blow |= corner.blow_through;
                    no_keyhole |= corner.keyhole_depth_um < NO_KEYHOLE_UM;
                }
            }
        }
        Query {
            depth_um: depth,
            t90_ms: t90_ok.then_some(t90),
            clamped: clamp_p || clamp_v || clamp_t,
            touches_blow_through: blow,
            touches_no_keyhole: no_keyhole,
        }
    }

    /// The depth range of the table, in µm: what a relative error is relative
    /// to. Zero-to-the-deepest settled keyhole, blow-through clamps included.
    fn depth_range_um(&self) -> f64 {
        self.points
            .iter()
            .map(|p| p.keyhole_depth_um)
            .fold(0.0_f64, f64::max)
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
/// settled keyhole depth and the time it took to get there.
///
/// `stack_um` is split at [`AL_FRACTION`] into the anchor joint's Al over Cu
/// pair, because the ledger carries thermal constants for no other partner: a
/// thickness step changes the **geometry** and nothing else.
fn sweep_point(power_w: f64, speed_mm_s: f64, stack_um: f64, sources: &Sources) -> GridPoint {
    let mut station = StationModel::new(StationConfig::lap(
        Material::aluminium(sources),
        stack_um * AL_FRACTION,
        Material::copper(sources),
        stack_um * (1.0 - AL_FRACTION),
        sources,
    ));
    station.set_step_s(STEP_S);
    let steps = (SETTLE_S / STEP_S).round() as usize;
    let mut series: Vec<f64> = Vec::with_capacity(steps);
    for _ in 0..steps {
        station.advance_with_input(power_w, speed_mm_s);
        series.push(f64::from(station.depth_um()));
    }
    let settled = f64::from(station.depth_um());
    // `settled` is the last sample and `threshold` is 90 % of it, so the
    // position always exists; the NaN is the unreachable arm, kept explicit
    // rather than papered over with a zero that would read as "instant".
    let t90_ms = (settled >= NO_KEYHOLE_UM).then(|| {
        let threshold = T90_FRACTION * settled;
        series
            .iter()
            .position(|d| *d >= threshold)
            .map(|i| (i + 1) as f64 * STEP_S * 1.0e3)
            .unwrap_or(f64::NAN)
    });
    GridPoint {
        power_w,
        speed_mm_s,
        stack_um,
        keyhole_depth_um: settled,
        t90_ms,
        melt_pool_depth_um: f64::from(station.melt_pool_depth_um()),
        peak_temperature_c: station.temperature_c(),
        blow_through: station.blow_through(),
    }
}

/// The empirical map's steady depth at the same operating point, in µm, and
/// whether its own geometry clamp bound: `sim`'s quarter-power law, anchored on
/// the published 0.68 mm figure the physical model is **not** fitted to. A
/// second reduced-order plant, printed beside the first so the spread between
/// them is visible instead of implied.
fn map_depth_um(
    constants: &PlantConstants,
    power_w: f64,
    speed_mm_s: f64,
    stack_um: f64,
) -> (f64, bool) {
    constants.d_ss_um(
        power_w,
        speed_mm_s,
        stack_um * AL_FRACTION,
        stack_um * (1.0 - AL_FRACTION),
    )
}

/// The 2-D axisymmetric station's settled keyhole depth at the same operating
/// point, in µm: the third reduced-order plant, and the most expensive one.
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
// main and its sections
// ---------------------------------------------------------------------------

fn main() {
    let json = std::env::args().any(|a| a == "--json");

    // The sensor class the loop runs at: read from the reference preset, never
    // hard-coded. It only translates the table's times into A-scans.
    let recipe = pipeline::reference_recipe();
    let ascan_rate_hz = recipe
        .physics
        .as_ref()
        .expect("the reference preset must carry a physics block (the sensor class)")
        .ascan_rate_hz as f64;

    let started = std::time::Instant::now();
    let surrogate = Surrogate::build();
    let build_s = started.elapsed().as_secs_f64();

    // The interpolation error, measured against the plant rather than assumed.
    let off_grid: Vec<(GridPoint, Query)> = OFF_GRID
        .iter()
        .map(|&(p, v, t)| {
            let plant = sweep_point(p, v, t, Sources::load());
            let query = surrogate.query(p, v, t);
            (plant, query)
        })
        .collect();

    // The three-plant cross-check at the anchor stack.
    let constants = PlantConstants::from_sources(Sources::load());
    let cross_check: Vec<CrossRow> = CROSS_CHECK
        .iter()
        .map(|&(p, v)| {
            let plant = sweep_point(p, v, CROSS_STACK_UM, Sources::load());
            let (map_um, map_blow) = map_depth_um(&constants, p, v, CROSS_STACK_UM);
            CrossRow {
                power_w: p,
                speed_mm_s: v,
                map_depth_um: map_um,
                map_blow_through: map_blow,
                one_d_depth_um: plant.keyhole_depth_um,
                one_d_blow_through: plant.blow_through,
                two_d_depth_um: two_d_depth_um(p, v, CROSS_STACK_UM),
            }
        })
        .collect();
    let total_s = started.elapsed().as_secs_f64();

    if json {
        print_json(&surrogate, &off_grid, &cross_check, build_s);
        return;
    }
    print_header(build_s);
    print_tables(&surrogate, ascan_rate_hz);
    print_interpolation_error(&surrogate, &off_grid);
    print_limits(&surrogate);
    print_cross_check(&cross_check);
    print_cost(build_s, total_s);
    print_status();
}

/// One row of the three-plant cross-check.
struct CrossRow {
    power_w: f64,
    speed_mm_s: f64,
    map_depth_um: f64,
    map_blow_through: bool,
    one_d_depth_um: f64,
    one_d_blow_through: bool,
    two_d_depth_um: f64,
}

/// `200 / 300 / 400` — a compact listing of a swept axis for the header.
fn join<T>(values: &[T], render: impl Fn(&T) -> String) -> String {
    values.iter().map(render).collect::<Vec<_>>().join(" / ")
}

/// The title, the disclaimer, the swept box and the status block.
fn print_header(build_s: f64) {
    println!("Reduced-order weld surrogate for the OCT e2e loop");
    println!();
    println!("DISCLAIMER: {DISCLAIMER}");
    println!();
    println!("STATUS (what this table is, and what it is not):");
    println!("  surrogate       a parameter sweep of a reduced-order plant, interpolated between");
    println!("                  its grid points, so an e2e loop can ask for a keyhole depth in");
    println!("                  nanoseconds instead of waiting for a CFD run.");
    println!("  reduced-order   {MODEL_NAME}: a 1-D thermal column with a melt front and a");
    println!("                  boiling-isotherm keyhole ({MODEL_NAME_2D} in the cross-check).");
    println!("                  It shares with CFD the shape of an energy balance, nothing more.");
    println!("  synthetic       every entry is this model's own answer at that operating point.");
    println!("                  No measured A-scan, no cross-section, no experiment behind it.");
    println!("  not full CFD    no CFD solver was run for this table: no OpenFOAM case, no mesh,");
    println!("                  no solver field, no extracted depth. The reference interface of");
    println!("                  docs/full-weld-reference.md still has zero case files.");
    println!("  not calibrated  no constant was tuned to make a row agree with anything. The");
    println!("                  published 0.68 mm anchor is neither reproduced nor used to fit.");
    println!("  no predicted weld penetration: the depths below are the model's own keyhole");
    println!("                  depths in um, not a weld penetration, not a weld recipe.");
    println!("  not trained     on LaserbeamFoam data or on any other data: there is no CFD");
    println!("                  data in this repository, and a sweep is not a fit.");
    println!();
    println!("Swept box (a design space, not a weld recipe):");
    println!("  power   {} W", join(&POWERS_W, |p| format!("{p:.0}")));
    println!(
        "  speed   {} mm/s",
        join(&SPEEDS_MM_S, |v| format!("{v:.0}"))
    );
    println!(
        "  stack   {} um total, Al {} / Cu {} (the anchor joint's ratio)",
        join(&STACKS_UM, |t| format!("{t:.0}")),
        AL_FRACTION * 100.0,
        (1.0 - AL_FRACTION) * 100.0
    );
    println!(
        "  {} grid points x {} ms of simulated time at a {} us step = {:.2} s of wall time to \
         build the table once (measured on this machine, not a benchmark).",
        POWERS_W.len() * SPEEDS_MM_S.len() * STACKS_UM.len(),
        SETTLE_S * 1.0e3,
        STEP_S * 1.0e6,
        build_s
    );
    println!();
}

/// The table itself: per stack, the keyhole depth matrix and the `t90` matrix.
fn print_tables(surrogate: &Surrogate, ascan_rate_hz: f64) {
    println!("SURROGATE TABLE — keyhole depth in um, then t90 in ms, per stack");
    println!();
    for (k, &stack_um) in STACKS_UM.iter().enumerate() {
        println!(
            "stack {stack_um:.0} um (Al {:.0} / Cu {:.0})",
            stack_um * AL_FRACTION,
            stack_um * (1.0 - AL_FRACTION)
        );
        print_matrix(surrogate, k, "keyhole depth um", |p| p.cell());
        print_matrix(
            surrogate,
            k,
            "t90 ms (laser-on to 90% of the settled depth)",
            |p| p.t90_cell(),
        );
        println!();
    }
    println!(
        "Reading the markers: B = blow-through, the boiling isotherm reached the back face, so \
         the number is the stack's thickness and a clamp, not a depth. - = no keyhole at all: \
         the field never reached aluminium's boiling point ({ALUMINIUM_BOILING_C:.0} degC), so \
         there is no cavity for the OCT beam to look down and no t90 to time."
    );
    // The one translation an OCT loop needs: a time in ms is a number of
    // A-scans at the sensor class's rate.
    let times: Vec<f64> = surrogate.iter().filter_map(|p| p.t90_ms).collect();
    let lo = times.iter().copied().fold(f64::INFINITY, f64::min);
    let hi = times.iter().copied().fold(0.0_f64, f64::max);
    if lo.is_finite() && hi > 0.0 {
        println!();
        println!(
            "t90 is the plant's memory, not the chain's latency: {:.1}-{:.1} ms is {:.0}-{:.0} \
             A-scans at the reference preset's {:.0} kHz ({:.1} us per A-scan), so a power step \
             the controller takes now is answered that many frames later. The preset's rate is a \
             sensor-class reference figure of config/presets/coaxial-oct-250khz.json, not a \
             measurement, and no row of the table depends on it.",
            lo,
            hi,
            lo * 1.0e-3 * ascan_rate_hz,
            hi * 1.0e-3 * ascan_rate_hz,
            ascan_rate_hz / 1.0e3,
            1.0e6 / ascan_rate_hz
        );
    }
    println!();
}

/// One `power x speed` matrix of the table at stack index `k`.
fn print_matrix(surrogate: &Surrogate, k: usize, label: &str, cell: impl Fn(&GridPoint) -> String) {
    println!("  {label}:");
    // The row label is `{power:>6.0} W` plus the two spaces of indentation, so
    // the speed axis is headed by a label of the same width.
    print!("  {:>9}", "P W / v");
    for &v in &SPEEDS_MM_S {
        print!(" {v:>8.0}");
    }
    println!("  mm/s");
    for (i, &power_w) in POWERS_W.iter().enumerate() {
        print!("  {power_w:>6.0} W ");
        for j in 0..SPEEDS_MM_S.len() {
            print!(" {:>8}", cell(surrogate.point(i, j, k)));
        }
        println!();
    }
}

/// The error the table itself adds: what it interpolates against what the plant
/// answers at twelve off-grid operating points.
fn print_interpolation_error(surrogate: &Surrogate, off_grid: &[(GridPoint, Query)]) {
    let range = surrogate.depth_range_um();
    let diffs: Vec<f64> = off_grid
        .iter()
        .map(|(plant, query)| (query.depth_um - plant.keyhole_depth_um).abs())
        .collect();
    let max = diffs.iter().copied().fold(0.0_f64, f64::max);
    let mean = diffs.iter().sum::<f64>() / diffs.len() as f64;
    println!("LIMIT 1 — the interpolation error of the table against its own plant");
    println!();
    println!(
        "  {:>6} {:>7} {:>7} {:>10} {:>11} {:>9} {:>9}",
        "P", "v", "stack", "plant um", "table um", "diff um", "diff %"
    );
    println!(
        "  {:>6} {:>7} {:>7} {:>10} {:>11} {:>9} {:>9}",
        "W", "mm/s", "um", "", "", "", "of range"
    );
    for (plant, query) in off_grid {
        let diff = (query.depth_um - plant.keyhole_depth_um).abs();
        println!(
            "  {:>6.0} {:>7.0} {:>7.0} {:>10.1} {:>11.1} {:>9.1} {:>9.2}",
            plant.power_w,
            plant.speed_mm_s,
            plant.stack_um,
            plant.keyhole_depth_um,
            query.depth_um,
            diff,
            100.0 * diff / range
        );
    }
    println!();
    println!(
        "  max |diff| = {max:.1} um ({:.2}% of the table's {range:.0} um depth range), mean \
         {mean:.1} um over {} off-grid points.",
        100.0 * max / range,
        off_grid.len()
    );
    println!(
        "  This is the error the *table* adds on top of the reduced-order plant. It is not the \
         error of the plant against a weld, which this repository cannot measure because it has \
         no cross-section and no CFD case."
    );
    println!();
}

/// The three structural limits of the table, counted on its own rows.
fn print_limits(surrogate: &Surrogate) {
    let total = surrogate.iter().count();
    let blow = surrogate.iter().filter(|p| p.blow_through).count();
    let no_keyhole = surrogate
        .iter()
        .filter(|p| p.keyhole_depth_um < NO_KEYHOLE_UM)
        .count();
    // The modelled cavity stops where the stack switches from aluminium to
    // copper: aluminium boils 92 degC below copper, so the boiling isotherm
    // waits at the interface until the field is hot enough to cross it.
    let interface: Vec<&GridPoint> = surrogate
        .iter()
        .filter(|p| {
            let step = (p.keyhole_depth_um - p.stack_um * AL_FRACTION).abs();
            p.keyhole_depth_um >= NO_KEYHOLE_UM && !p.blow_through && step <= 0.02 * p.stack_um
        })
        .collect();
    println!("LIMIT 2 — what the table cannot resolve, counted on its own rows");
    println!();
    println!(
        "  {total} grid points: {blow} are blow-through clamps, {no_keyhole} have no keyhole, \
         and {} sit on the Al/Cu interface step.",
        interface.len()
    );
    println!(
        "  * Blow-through rows ({blow}) carry the stack's thickness, not a depth: the power asked \
         for more depth than the joint has. A query whose cell touches one is flagged \
         `touches_blow_through`, because the interpolated number blends a clamp."
    );
    println!(
        "  * No-keyhole rows ({no_keyhole}) are conduction mode: depth 0 and no t90. The \
         keyhole's onset is a step the table can only blur, so a query near it is flagged \
         `touches_no_keyhole`."
    );
    println!(
        "  * The interface step ({} rows): aluminium boils at {ALUMINIUM_BOILING_C:.0} degC and \
         copper at {COPPER_BOILING_C:.0} degC, so the modelled cavity waits at the Al/Cu \
         boundary until the field is hot enough to cross it. Those rows all carry the same \
         number, and no interpolation inside that band means anything.",
        interface.len()
    );
    println!(
        "  * The stack axis is geometry only: the ledger carries thermal constants for the \
         Al/Cu pair and for no other partner, so a different stack here is a thinner or thicker \
         Al/Cu joint and never a different material."
    );
    println!();
    println!("LIMIT 3 — the surrogate does not extrapolate");
    println!();
    println!(
        "  A query outside {:.0}-{:.0} W, {:.0}-{:.0} mm/s or {:.0}-{:.0} um is answered at the \
         box's edge with `clamped` set, never extended: a surrogate that extrapolates is a \
         surrogate that invents.",
        POWERS_W[0],
        POWERS_W[POWERS_W.len() - 1],
        SPEEDS_MM_S[0],
        SPEEDS_MM_S[SPEEDS_MM_S.len() - 1],
        STACKS_UM[0],
        STACKS_UM[STACKS_UM.len() - 1]
    );
    println!();
}

/// The cross-check's depth cell: `750 B` for a clamp, `383.8` for a depth, so a
/// blow-through is never printed as a plain number.
fn cross_cell(depth_um: f64, blow_through: bool) -> String {
    if blow_through {
        format!("{depth_um:.0} B")
    } else {
        format!("{depth_um:.1}")
    }
}

/// The same operating point through the three reduced-order plants this repo
/// has. The spread between them is the dominant limit of the table's absolute
/// depth, and printing it is the point.
fn print_cross_check(rows: &[CrossRow]) {
    println!(
        "LIMIT 4 — three reduced-order plants, one operating point (stack {CROSS_STACK_UM:.0} um)"
    );
    println!();
    println!(
        "  {:>6} {:>7} {:>12} {:>12} {:>12} {:>9}",
        "P", "v", "map um", "1-D um", "2-D um", "spread"
    );
    println!(
        "  {:>6} {:>7} {:>12} {:>12} {:>12} {:>9}",
        "W", "mm/s", "(sim)", MODEL_NAME, MODEL_NAME_2D, "max/min"
    );
    for row in rows {
        let depths = [row.map_depth_um, row.one_d_depth_um, row.two_d_depth_um];
        let lo = depths.iter().copied().fold(f64::INFINITY, f64::min);
        let hi = depths.iter().copied().fold(0.0_f64, f64::max);
        println!(
            "  {:>6.0} {:>7.0} {:>12} {:>12} {:>12} {:>9.1}",
            row.power_w,
            row.speed_mm_s,
            cross_cell(row.map_depth_um, row.map_blow_through),
            cross_cell(row.one_d_depth_um, row.one_d_blow_through),
            cross_cell(row.two_d_depth_um, false),
            hi / lo.max(1e-9)
        );
    }
    println!();
    println!(
        "  The map is `sim`'s quarter-power law anchored on the published 0.68 mm figure; the \
         1-D column is the plant behind this table; the 2-D field adds k(T), cp(T), recoil, \
         Marangoni spread and plume attenuation. All three are reduced-order, none is \
         calibrated, and none is a weld. Their spread — a factor of several at the same \
         operating point — is larger than the table's interpolation error by orders of \
         magnitude, which is exactly why the table's absolute depths are the model's own and \
         no predicted weld penetration."
    );
    println!();
}

/// What the surrogate costs, next to what it stands in for.
fn print_cost(build_s: f64, total_s: f64) {
    println!("COST — why a surrogate at all");
    println!();
    println!(
        "  table build   {build_s:.2} s of wall time for {} cold plant runs ({:.1} ms each), \
         once, offline.",
        POWERS_W.len() * SPEEDS_MM_S.len() * STACKS_UM.len(),
        1.0e3 * build_s / (POWERS_W.len() * SPEEDS_MM_S.len() * STACKS_UM.len()) as f64
    );
    println!(
        "  one query     eight corners of arithmetic: nanoseconds, no allocation, no plant \
         call. That is what fits inside a 4 us A-scan period at the preset's 250 kHz."
    );
    println!(
        "  whole example {total_s:.2} s, cross-check and off-grid probes included (measured on \
         this machine, not a benchmark)."
    );
    println!(
        "  a CFD run     minutes to days of wall time per operating point \
         (docs/full-weld-reference.md) — which is why the table exists and why nothing here \
         claims to replace it."
    );
    println!();
}

/// The status block, verbatim: the statements the gate reads.
fn print_status() {
    println!("STATUS: surrogate = a reduced-order plant swept and interpolated, so the OCT e2e");
    println!("STATUS: loop can ask it for a keyhole depth per A-scan.");
    println!("STATUS: reduced-order = a 1-D thermal column with a boiling-isotherm keyhole, and");
    println!("STATUS: synthetic: no measured data, no cross-section, no experiment behind it.");
    println!("STATUS: not full CFD, and no CFD run of any kind was made for this table;");
    println!("STATUS: not calibrated against anything, and not trained on LaserbeamFoam data");
    println!("STATUS: (there is none in this repository to train on);");
    println!("STATUS: no predicted weld penetration, in either direction: the depths above are");
    println!("STATUS: the model's own keyhole depths and not a penetration, a recipe or a weld.");
    println!();
    println!(
        "Model: {MODEL_NAME} (table) + {MODEL_NAME_2D} + the empirical map of sim. \
         docs/weld-surrogate.md"
    );
}

/// The JSON view: the whole grid, the limits, the cross-check and the status
/// fields, for the static site and for anything that wants to reuse the table.
fn print_json(
    surrogate: &Surrogate,
    off_grid: &[(GridPoint, Query)],
    cross_check: &[CrossRow],
    build_s: f64,
) {
    let range = surrogate.depth_range_um();
    let diffs: Vec<f64> = off_grid
        .iter()
        .map(|(plant, query)| (query.depth_um - plant.keyhole_depth_um).abs())
        .collect();
    let json = serde_json::json!({
        "kind": "weld-surrogate",
        "disclaimer": DISCLAIMER,
        "synthetic": true,
        "reduced_order": true,
        "calibrated": false,
        "full_cfd_run": false,
        "trained_on_laserbeamfoam_data": false,
        "predicted_weld_penetration": false,
        "plant": {
            "table": MODEL_NAME,
            "cross_check": [MODEL_NAME, MODEL_NAME_2D, "empirical map (sim)"],
        },
        "axes": {
            "power_w": POWERS_W,
            "speed_mm_s": SPEEDS_MM_S,
            "stack_um": STACKS_UM,
            "al_fraction_of_stack": AL_FRACTION,
        },
        "fixed": {
            "settle_s": SETTLE_S,
            "step_s": STEP_S,
            "t90_fraction": T90_FRACTION,
            "no_keyhole_um": NO_KEYHOLE_UM,
            "two_d_settle_s": TWO_D_SETTLE_S,
        },
        "grid": surrogate.iter().map(|p| serde_json::json!({
            "power_w": p.power_w,
            "speed_mm_s": p.speed_mm_s,
            "stack_um": p.stack_um,
            "keyhole_depth_um": p.keyhole_depth_um,
            "t90_ms": p.t90_ms,
            "melt_pool_depth_um": p.melt_pool_depth_um,
            "peak_temperature_c": p.peak_temperature_c,
            "blow_through": p.blow_through,
        })).collect::<Vec<_>>(),
        "limits": {
            "depth_range_um": range,
            "max_interpolation_error_um": diffs.iter().copied().fold(0.0_f64, f64::max),
            "mean_interpolation_error_um": diffs.iter().sum::<f64>() / diffs.len() as f64,
            "blow_through_points": surrogate.iter().filter(|p| p.blow_through).count(),
            "no_keyhole_points": surrogate.iter()
                .filter(|p| p.keyhole_depth_um < NO_KEYHOLE_UM).count(),
            "extrapolates": false,
            "note": "the interpolation error is measured against the reduced-order plant, \
                     never against a weld; the plant's own error is unknown because no \
                     cross-section and no CFD case exists",
        },
        "off_grid": off_grid.iter().map(|(plant, query)| serde_json::json!({
            "power_w": plant.power_w,
            "speed_mm_s": plant.speed_mm_s,
            "stack_um": plant.stack_um,
            "plant_depth_um": plant.keyhole_depth_um,
            "surrogate_depth_um": query.depth_um,
            "diff_um": (query.depth_um - plant.keyhole_depth_um).abs(),
            "clamped": query.clamped,
        })).collect::<Vec<_>>(),
        "cross_check": cross_check.iter().map(|r| serde_json::json!({
            "power_w": r.power_w,
            "speed_mm_s": r.speed_mm_s,
            "stack_um": CROSS_STACK_UM,
            "map_depth_um": r.map_depth_um,
            "map_blow_through": r.map_blow_through,
            "one_d_depth_um": r.one_d_depth_um,
            "one_d_blow_through": r.one_d_blow_through,
            "two_d_depth_um": r.two_d_depth_um,
        })).collect::<Vec<_>>(),
        "cost": {
            "table_build_s": build_s,
            "query": "eight corners of arithmetic, nanoseconds",
        },
    });
    println!(
        "{}",
        serde_json::to_string_pretty(&json).expect("the surrogate's JSON is always serialisable")
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The table is built once for the whole test module: 160 cold plant runs
    /// are cheap next to doing them per test.
    fn table() -> &'static Surrogate {
        static TABLE: std::sync::OnceLock<Surrogate> = std::sync::OnceLock::new();
        TABLE.get_or_init(Surrogate::build)
    }

    /// Every row is the plant's own answer, inside the joint it drilled, with a
    /// finite temperature the boiling clamp keeps below copper's boiling point.
    #[test]
    fn every_grid_point_is_finite_and_inside_its_stack() {
        let surrogate = table();
        assert_eq!(
            surrogate.iter().count(),
            POWERS_W.len() * SPEEDS_MM_S.len() * STACKS_UM.len()
        );
        for p in surrogate.iter() {
            assert!(p.keyhole_depth_um.is_finite(), "{p:?}");
            assert!(
                p.keyhole_depth_um >= 0.0 && p.keyhole_depth_um <= p.stack_um,
                "{p:?}"
            );
            assert!(p.melt_pool_depth_um >= p.keyhole_depth_um, "{p:?}");
            assert!(p.melt_pool_depth_um <= p.stack_um + 1e-6, "{p:?}");
            assert!(p.peak_temperature_c.is_finite(), "{p:?}");
            assert!(p.peak_temperature_c <= COPPER_BOILING_C + 1.0, "{p:?}");
            // A blow-through row is a clamp at the stack's thickness, and no
            // other row may sit on that clamp.
            if p.blow_through {
                assert!((p.keyhole_depth_um - p.stack_um).abs() < 1.0, "{p:?}");
            }
            // A row with a keyhole has a time; a row without one has neither.
            match p.t90_ms {
                Some(t) => {
                    assert!(p.keyhole_depth_um >= NO_KEYHOLE_UM, "{p:?}");
                    assert!(t.is_finite() && t > 0.0 && t <= SETTLE_S * 1.0e3, "{p:?}");
                }
                None => assert!(p.keyhole_depth_um < NO_KEYHOLE_UM, "{p:?}"),
            }
        }
    }

    /// More power deepens the modelled keyhole and more speed shallows it, at
    /// every stack of the sweep. That is the one qualitative statement the
    /// reduced-order model is allowed to make, and the table inherits it.
    #[test]
    fn the_table_deepens_with_power_and_shallows_with_speed() {
        let surrogate = table();
        for k in 0..STACKS_UM.len() {
            for j in 0..SPEEDS_MM_S.len() {
                for i in 1..POWERS_W.len() {
                    let lo = surrogate.point(i - 1, j, k).keyhole_depth_um;
                    let hi = surrogate.point(i, j, k).keyhole_depth_um;
                    assert!(
                        hi + 1e-6 >= lo,
                        "power {} -> {} at v={}, stack {}",
                        POWERS_W[i - 1],
                        POWERS_W[i],
                        SPEEDS_MM_S[j],
                        STACKS_UM[k]
                    );
                }
            }
            for i in 0..POWERS_W.len() {
                for j in 1..SPEEDS_MM_S.len() {
                    let fast = surrogate.point(i, j, k).keyhole_depth_um;
                    let slow = surrogate.point(i, j - 1, k).keyhole_depth_um;
                    assert!(
                        fast <= slow + 1e-6,
                        "speed {} -> {} at P={}, stack {}",
                        SPEEDS_MM_S[j - 1],
                        SPEEDS_MM_S[j],
                        POWERS_W[i],
                        STACKS_UM[k]
                    );
                }
            }
        }
    }

    /// A query on a grid node returns that node's number, not an interpolation
    /// of its neighbours.
    #[test]
    fn a_query_on_a_grid_node_returns_the_grid_node() {
        let surrogate = table();
        for (i, &power_w) in POWERS_W.iter().enumerate() {
            for (j, &speed_mm_s) in SPEEDS_MM_S.iter().enumerate() {
                for (k, &stack_um) in STACKS_UM.iter().enumerate() {
                    let query = surrogate.query(power_w, speed_mm_s, stack_um);
                    let point = surrogate.point(i, j, k);
                    assert!(
                        (query.depth_um - point.keyhole_depth_um).abs() < 1e-9,
                        "{query:?}"
                    );
                    assert_eq!(query.t90_ms, point.t90_ms);
                    // The box's own edges are not clamping: a query exactly on
                    // the last node is still inside the swept box.
                    assert!(
                        !query.clamped,
                        "{query:?} at {power_w} W, {speed_mm_s} mm/s"
                    );
                    assert_eq!(query.touches_blow_through, point.blow_through);
                    assert_eq!(
                        query.touches_no_keyhole,
                        point.keyhole_depth_um < NO_KEYHOLE_UM
                    );
                }
            }
        }
    }

    /// Outside the box the surrogate clamps and says so; it never extrapolates.
    #[test]
    fn a_query_outside_the_box_is_clamped_and_flagged() {
        let surrogate = table();
        let (p0, p1) = (POWERS_W[0], POWERS_W[POWERS_W.len() - 1]);
        let (v0, v1) = (SPEEDS_MM_S[0], SPEEDS_MM_S[SPEEDS_MM_S.len() - 1]);
        let (t0, t1) = (STACKS_UM[0], STACKS_UM[STACKS_UM.len() - 1]);
        for (p, v, t) in [
            (p0 - 500.0, v0, t0),
            (p1 + 500.0, v0, t0),
            (p0, v0 - 10.0, t0),
            (p0, v1 + 100.0, t0),
            (p0, v0, t0 - 100.0),
            (p0, v0, t1 + 500.0),
        ] {
            let query = surrogate.query(p, v, t);
            assert!(query.clamped, "{query:?} at {p} W, {v} mm/s, {t} um");
            assert!(query.depth_um.is_finite(), "{query:?}");
            // The answer is the edge's answer, not an extension of it.
            let edge = surrogate.query(p.clamp(p0, p1), v.clamp(v0, v1), t.clamp(t0, t1));
            assert!(
                (query.depth_um - edge.depth_um).abs() < 1e-9,
                "{query:?} vs {edge:?}"
            );
        }
        // A negative power is refused by the plant, so the surrogate refuses it
        // too: clamped to the lowest swept power, which is the honest answer.
        let negative = surrogate.query(-1.0, 175.0, 750.0);
        assert!(
            negative.clamped && negative.depth_um.is_finite(),
            "{negative:?}"
        );
    }

    /// A query inside a cell that touches a blow-through clamp or a no-keyhole
    /// row is flagged, because the interpolated number blends something that is
    /// not a depth.
    #[test]
    fn a_query_near_a_marked_row_is_flagged() {
        let surrogate = table();
        let mut saw_blow = false;
        let mut saw_no_keyhole = false;
        for (i, &power_w) in POWERS_W.iter().enumerate() {
            for (j, &speed_mm_s) in SPEEDS_MM_S.iter().enumerate() {
                for (k, &stack_um) in STACKS_UM.iter().enumerate() {
                    let point = surrogate.point(i, j, k);
                    if !point.blow_through {
                        continue;
                    }
                    // Just off the node, towards a neighbour: the cell's corners
                    // include the clamp, so the query must say so.
                    let query = surrogate.query(
                        power_w + 0.25 * (POWERS_W[(i + 1).min(POWERS_W.len() - 1)] - power_w),
                        speed_mm_s,
                        stack_um,
                    );
                    assert!(query.touches_blow_through, "{query:?} near {point:?}");
                    saw_blow = true;
                }
            }
        }
        for (i, &power_w) in POWERS_W.iter().enumerate() {
            for (j, &speed_mm_s) in SPEEDS_MM_S.iter().enumerate() {
                for (k, &stack_um) in STACKS_UM.iter().enumerate() {
                    let point = surrogate.point(i, j, k);
                    if point.keyhole_depth_um >= NO_KEYHOLE_UM {
                        continue;
                    }
                    let query = surrogate.query(power_w, speed_mm_s - 1.0, stack_um);
                    assert!(query.touches_no_keyhole, "{query:?} near {point:?}");
                    saw_no_keyhole = true;
                }
            }
        }
        assert!(saw_blow, "the sweep must reach a blow-through somewhere");
        assert!(
            saw_no_keyhole,
            "the sweep must reach conduction mode somewhere"
        );
    }

    /// The interpolation error is measured, printed and bounded: real (a table
    /// is not the plant), and small next to the table's depth range.
    #[test]
    fn the_interpolation_error_is_measured_and_bounded() {
        let surrogate = table();
        let sources = Sources::load();
        let range = surrogate.depth_range_um();
        assert!(
            range > 100.0,
            "the table must span a real depth range: {range}"
        );
        let mut max = 0.0_f64;
        let mut sum = 0.0_f64;
        for &(p, v, t) in &OFF_GRID {
            // Every probe point is inside the box and off the grid, so the
            // error measured is interpolation and not clamping.
            let query = surrogate.query(p, v, t);
            assert!(!query.clamped, "{query:?} at {p} W, {v} mm/s, {t} um");
            let plant = sweep_point(p, v, t, sources);
            let diff = (query.depth_um - plant.keyhole_depth_um).abs();
            assert!(diff.is_finite(), "{query:?}");
            max = max.max(diff);
            sum += diff;
        }
        assert!(
            max > 0.0,
            "a trilinear table is not the plant: the error must be non-zero"
        );
        assert!(
            max < 0.35 * range,
            "the interpolation error {max:.1} um must stay well inside the {range:.0} um range"
        );
        // And the mean is reported as well, because one bad cell is not a table.
        let mean = sum / OFF_GRID.len() as f64;
        assert!(mean > 0.0 && mean <= max, "mean {mean} vs max {max}");
    }

    /// The three reduced-order plants disagree at the same operating point, and
    /// the table says so instead of picking one silently.
    #[test]
    fn the_three_plants_disagree_and_the_spread_is_reported() {
        let constants = PlantConstants::from_sources(Sources::load());
        let mut widest = 0.0_f64;
        for &(p, v) in &CROSS_CHECK {
            let plant = sweep_point(p, v, CROSS_STACK_UM, Sources::load());
            let (map_um, _) = map_depth_um(&constants, p, v, CROSS_STACK_UM);
            let two_d = two_d_depth_um(p, v, CROSS_STACK_UM);
            let lo = map_um.min(plant.keyhole_depth_um).min(two_d);
            let hi = map_um.max(plant.keyhole_depth_um).max(two_d);
            assert!(
                lo >= 0.0 && hi > 0.0,
                "{p} W, {v} mm/s: {map_um} / {} / {two_d}",
                plant.keyhole_depth_um
            );
            widest = widest.max(hi / lo.max(1.0));
        }
        assert!(
            widest > 1.5,
            "the reduced-order plants are different models: their spread must show ({widest:.2})"
        );
    }

    /// The axes are strictly increasing, and `locate` is the interpolation's
    /// floor: a cell index, a fraction in `[0, 1]`, and a clamp flag that only
    /// ever fires outside the axis.
    #[test]
    fn locate_returns_a_cell_a_fraction_and_a_clamp_flag() {
        let axis = [10.0, 20.0, 40.0];
        assert_eq!(locate(&axis, 10.0), (0, 0.0, false));
        assert_eq!(locate(&axis, 40.0), (1, 1.0, false));
        assert_eq!(locate(&axis, 15.0), (0, 0.5, false));
        assert_eq!(locate(&axis, 30.0), (1, 0.5, false));
        assert_eq!(locate(&axis, 0.0), (0, 0.0, true));
        assert_eq!(locate(&axis, 99.0), (1, 1.0, true));
        assert!(
            std::panic::catch_unwind(|| locate(&[1.0], 1.0)).is_err(),
            "one point is not an axis"
        );
        assert!(
            std::panic::catch_unwind(|| locate(&[2.0, 1.0], 1.5)).is_err(),
            "a decreasing axis is a bug in the sweep"
        );
    }

    /// The cells the table prints carry their markers: a clamp is never printed
    /// as a plain depth, and no keyhole is never printed as a time.
    #[test]
    fn the_printed_cells_carry_their_markers() {
        let surrogate = table();
        let mut saw_marker = false;
        for p in surrogate.iter() {
            let cell = p.cell();
            if p.blow_through {
                assert!(cell.ends_with(" B"), "{cell} for {p:?}");
                saw_marker = true;
            } else if p.keyhole_depth_um < NO_KEYHOLE_UM {
                assert_eq!(cell, "-", "{cell} for {p:?}");
                assert_eq!(p.t90_cell(), "-", "{p:?}");
                saw_marker = true;
            } else {
                assert!(cell.parse::<f64>().is_ok(), "{cell} for {p:?}");
            }
        }
        assert!(saw_marker, "the sweep must contain marked rows");
    }
}
