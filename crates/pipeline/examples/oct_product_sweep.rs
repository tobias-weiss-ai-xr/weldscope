//! OCT **product design-space sweep** — a software-only design tool.
//!
//! ```text
//! cargo run -q -p pipeline --example oct_product_sweep           # the table
//! cargo run -q -p pipeline --example oct_product_sweep -- --json # the same rows as JSON
//! ```
//!
//! No hardware exists, so this is a **design tool, not a sensor validation**.
//! It asks the cheapest product question there is: *given the reference
//! 2048-point mesh of `fpgasim`, which A-scan rate can which tile / DSP /
//! clock combination serve without dropping frames, and what does each
//! combination cost in DSP48, BRAM36 and fitted LUT/FF?* Everything it prints
//! comes out of the model crates that already exist — `fpgasim::SimConfig`,
//! `fpgasim::control::ramp_frames`, `pipeline::run_pipeline` and
//! `fpgasim::area::estimate` — so the sweep adds no new constant, no new
//! dependency and no new claim.
//!
//! # What this is not
//!
//! * **Synthetic.** The A-scans are `ramp_frames`' deterministic depth ramp,
//!   not measured spectra. The mesh clocks are *model* counts, not silicon
//!   timing; the resources are `area::estimate`'s exact DSP/BRAM counts plus a
//!   LUT/FF fit to published AMD FFT v9.1 synthesis rows, not a synthesis
//!   result.
//! * **Not calibrated.** Nothing here is compared with a cross-section, a
//!   measured A-scan or a real bitstream. `meets_rate` means "the modelled
//!   demand of the slowest stage fits under the frame period and the queue
//!   dropped nothing", which is arithmetic on labelled assumptions.
//! * **No predicted weld penetration.** The sweep sizes a compute pipeline. It
//!   says nothing about how deep a weld goes, and nothing about the depth error
//!   of any sensor.
//! * **Sensor-class, not measured.** The reference figures printed in the
//!   header come from `config/presets/coaxial-oct-250khz.json` and describe a
//!   *class* of coaxial OCT sensor (250 kHz, 12 µm axial resolution). The
//!   12 µm is a sensor-class reference figure carried for orientation; it is
//!   not a measurement, not a resolution this repo achieves, and no row below
//!   depends on it — the mesh works in bins, and axial resolution never enters
//!   the timing arithmetic.
//!
//! # What the sweep does
//!
//! Twelve designs (`tiles` x `dsp_per_tile` x `clock`) are each run through
//! [`pipeline::run_pipeline`] at four A-scan rates plus one labelled stress
//! anchor, on the same 32 ramp frames and the same stated API / queue
//! assumptions as the `pipeline` binary. [`pipeline::run_pipeline`] returns the
//! frame period, the mesh's per-frame demand (`fpga_service_us`), the demand of
//! the slowest stage (`service_time_us`), `meets_rate` and `drops`;
//! [`fpgasim::area::estimate`] returns the resources. The Pareto front printed
//! under the table is the reading that matters: per clock, the designs that are
//! not beaten on both resources and modelled ceiling, and the cheapest design
//! per swept rate.

use fpgasim::area::{estimate, AreaEstimate};
use fpgasim::control::{ramp_frames, DEFAULT_TARGET_BIN};
use fpgasim::SimConfig;
use pipeline::{reference_recipe, run_pipeline, MODEL, SENSOR_LATENCY_US};

// ---------------------------------------------------------------------------
// The swept design space (design points, not datasheet figures)
// ---------------------------------------------------------------------------

/// Transform length of every design: the preset's raw spectrum length
/// (`sim::SPEC_BINS` = 2048 bins), held fixed so the sweep varies only what a
/// product designer can choose without changing the optical recipe.
const N: usize = 2048;

/// Frames per run: `ramp_frames`' depth ramp crossing [`DEFAULT_TARGET_BIN`].
/// 32 frames is enough for the queue to show a backlog (a design that cannot
/// keep up drops frames from the second frame on) and cheap enough to run 60
/// times. **A model stimulus, not a weld pool.**
const FRAMES: usize = 32;

/// Frames the realtime queue can hold behind the one being served — the
/// `pipeline` binary's demo assumption, unchanged.
const QUEUE_CAP: usize = 4;

/// Realtime-API cost of one profile in µs — the `pipeline` binary's demo
/// assumption, **not a benchmark** of any host.
const API_LATENCY_US: f64 = 0.5;

/// A-scan rates of the sweep, in Hz. 250 kHz is the sensor class of the
/// reference preset; 40 kHz is the acquisition rate of a published
/// OCT-plus-photodiode study (`docs/literature.md`); 312 kHz is the second
/// anchor of the published `fpgasim` contract. None of them is a rate this
/// repo has measured.
const RATES_HZ: [f64; 4] = [40_000.0, 100_000.0, 250_000.0, 312_000.0];

/// Stress anchor **beyond the sensor class**: 500 kHz is swept only to show
/// where the modelled envelope ends (the rows that drop frames live here). It
/// is a design point of the sweep, not a product claim and not a datasheet
/// figure — no sensor in `docs/literature.md` runs at 500 kHz.
const STRESS_RATE_HZ: f64 = 500_000.0;

/// Tile counts of the sweep. Each must divide [`N`] (every tile owns an equal
/// slice of local memory) — 16, 32 and 64 all divide 2048.
const TILES: [usize; 3] = [16, 32, 64];

/// Real multipliers (DSP48) per tile. One complex multiply needs four, so both
/// values keep the mesh model's one-butterfly-per-tile-per-clock assumption;
/// the difference between them is area, not timing (see the docs).
const DSP_PER_TILE: [usize; 2] = [4, 8];

/// Modelled clocks, in Hz. 250 MHz is the published `fpgasim` contract clock;
/// 600 MHz is a **labelled design point** — a clock a modern FPGA family can
/// reach on paper, not a figure this repo has closed timing on. No synthesis
/// was run and no timing report exists behind either number.
const CLOCKS_HZ: [f64; 2] = [250.0e6, 600.0e6];

/// The disclaimer this sweep prints above its table, and carries into its JSON.
const DISCLAIMER: &str = "synthetic design sweep on simulated A-scans: not calibrated, \
                          not silicon, not a synthesis result, not a measurement; \
                          sensor-class figures are reference values, and there is \
                          no predicted weld penetration";

// ---------------------------------------------------------------------------
// One row of the sweep
// ---------------------------------------------------------------------------

/// One design at one A-scan rate: the timing [`pipeline::run_pipeline`] counted
/// and the resources [`estimate`] returned. Every field is a model output or a
/// labelled assumption; none is a measurement.
#[derive(Clone, Debug)]
struct Row {
    /// A-scan rate of this row, in Hz (an input).
    rate_hz: f64,
    /// `1e6 / rate_hz`, in µs.
    frame_period_us: f64,
    /// Mesh demand per frame in steady state (`PipelineReport::fpga_service_us`).
    fpga_service_us: f64,
    /// Demand of the slowest stage (`PipelineReport::service_time_us`).
    service_time_us: f64,
    /// `service_time_us <= frame_period_us && drops == 0`.
    meets_rate: bool,
    /// Frames the queue dropped.
    drops: usize,
    /// `1e6 / service_time_us`: the rate the modelled demand would sustain.
    max_rate_hz: f64,
    tiles: usize,
    dsp_per_tile: usize,
    clock_hz: f64,
    /// Exact DSP48 count: `tiles * dsp_per_tile`.
    dsp: usize,
    /// Exact 36 Kb block-RAM count of the mesh's sample and output memory.
    bram36: usize,
    /// Fitted look-up tables (estimate, ±`band`).
    lut: f64,
    /// Fitted flip-flops (estimate, ±`band`).
    ff: f64,
    /// Half-width of the LUT/FF band around the point estimate.
    band: f64,
}

/// Run one design at one rate and collect its row.
fn sweep_one(design: &SimConfig, frames: &[Vec<f64>], rate_hz: f64, area: &AreaEstimate) -> Row {
    let report = run_pipeline(
        design,
        frames,
        DEFAULT_TARGET_BIN,
        rate_hz,
        API_LATENCY_US,
        QUEUE_CAP,
    );
    Row {
        rate_hz,
        frame_period_us: report.frame_period_us,
        fpga_service_us: report.fpga_service_us,
        service_time_us: report.service_time_us,
        meets_rate: report.meets_rate,
        drops: report.drops,
        max_rate_hz: 1.0e6 / report.service_time_us,
        tiles: design.tiles,
        dsp_per_tile: design.dsp_per_tile,
        clock_hz: design.clock_hz,
        dsp: area.dsp,
        bram36: area.bram36,
        lut: area.lut,
        ff: area.ff,
        band: area.band_fraction(),
    }
}

/// The [`SimConfig`] of one design: the reference mesh at a chosen tile count,
/// DSP count and clock. [`SimConfig::validate`] runs inside
/// [`run_pipeline`], so a shape the model cannot build panics with the reason
/// instead of printing a bogus row.
fn design(tiles: usize, dsp_per_tile: usize, clock_hz: f64) -> SimConfig {
    SimConfig {
        n: N,
        tiles,
        dsp_per_tile,
        clock_hz,
        // One rate anchor per run: the JSON the mesh would report is not this
        // sweep's output, and a single anchor keeps it honest.
        rates_hz: vec![250_000.0],
        ..SimConfig::default()
    }
}

/// Largest **swept** rate (the four of [`RATES_HZ`]) a design serves with
/// `meets_rate` set — the figure the Pareto front ranks designs by. The stress
/// anchor is deliberately excluded: it is not a sensor class anybody claims.
fn sustained_rate_hz(design_rows: &[Row]) -> Option<f64> {
    RATES_HZ
        .iter()
        .copied()
        .filter(|rate| {
            design_rows
                .iter()
                .any(|r| r.rate_hz == *rate && r.meets_rate)
        })
        .max_by(|a, b| a.total_cmp(b))
}

fn main() {
    let json = std::env::args().any(|a| a == "--json");

    // The sensor-class reference: read at run time from the reference preset,
    // never hard-coded here. It orients the reader; no row depends on it.
    let recipe = reference_recipe();
    let physics = recipe
        .physics
        .as_ref()
        .expect("the reference preset must carry a physics block (sensor-class figures)");
    assert!(
        RATES_HZ.contains(&(physics.ascan_rate_hz as f64)),
        "the preset's sensor-class rate {} Hz is not one of the swept rates",
        physics.ascan_rate_hz
    );

    // One stimulus for every design: the ramp depends only on `n`, which the
    // sweep holds fixed, so all 60 rows see the same 32 synthetic A-scans.
    let stimulus_config = design(TILES[0], DSP_PER_TILE[0], CLOCKS_HZ[0]);
    let frames = ramp_frames(&stimulus_config, DEFAULT_TARGET_BIN, FRAMES);
    assert_eq!(
        frames.len(),
        FRAMES,
        "the sweep needs {FRAMES} frames of the synthetic ramp"
    );

    // ---- the table --------------------------------------------------------
    let mut rows: Vec<Row> = Vec::new();
    let mut designs: Vec<(SimConfig, AreaEstimate)> = Vec::new();
    for &tiles in &TILES {
        for &dsp_per_tile in &DSP_PER_TILE {
            for &clock_hz in &CLOCKS_HZ {
                let config = design(tiles, dsp_per_tile, clock_hz);
                let area = estimate(&config);
                // The area model's DSP count is the config's own arithmetic.
                debug_assert_eq!(area.dsp, config.dsp_total());
                for &rate_hz in RATES_HZ.iter().chain(std::iter::once(&STRESS_RATE_HZ)) {
                    rows.push(sweep_one(&config, &frames, rate_hz, &area));
                }
                designs.push((config, area));
            }
        }
    }

    if json {
        print_json(&rows, &designs, physics);
        return;
    }

    print_header(physics);
    println!(
        "{:>6} {:>9} {:>8} {:>8} {:>6} {:>6} {:>5} {:>6} {:>8} {:>8} {:>5} {:>5} {:>4} {:>5}",
        "rate",
        "period",
        "fpga",
        "demand",
        "meets",
        "drops",
        "DSP",
        "BRAM36",
        "LUT",
        "FF",
        "band",
        "tiles",
        "dsp",
        "clock"
    );
    println!(
        "{:>6} {:>9} {:>8} {:>8} {:>6} {:>6} {:>5} {:>6} {:>8} {:>8} {:>5} {:>5} {:>4} {:>5}",
        "kHz", "us", "us", "us", "", "", "", "", "", "", "", "", "/tile", "MHz"
    );
    for row in &rows {
        let stress = row.rate_hz == STRESS_RATE_HZ;
        println!(
            "{}{:>6.0} {:>9.3} {:>8.3} {:>8.3} {:>6} {:>6} {:>5} {:>6} {:>8.0} {:>8.0} \
             {:>4.0}% {:>5} {:>4} {:>5.0}",
            if stress { "*" } else { " " },
            row.rate_hz / 1_000.0,
            row.frame_period_us,
            row.fpga_service_us,
            row.service_time_us,
            if row.meets_rate { "yes" } else { "NO" },
            row.drops,
            row.dsp,
            row.bram36,
            row.lut,
            row.ff,
            row.band * 100.0,
            row.tiles,
            row.dsp_per_tile,
            row.clock_hz / 1.0e6,
        );
    }
    println!(
        "* {STRESS_RATE_HZ:.0} Hz is a labelled stress anchor beyond the {} Hz sensor class: \
         it exists to show where the modelled envelope ends, and the rows that drop \
         frames are those rows.",
        physics.ascan_rate_hz
    );

    print_pareto(&rows, &designs, physics);
    print_footer();
}

/// The sensor-class reference block and the column legend.
fn print_header(physics: &sim::Physics) {
    println!("OCT product design-space sweep — software-only, synthetic, not calibrated");
    println!();
    println!("DISCLAIMER: {DISCLAIMER}");
    println!();
    println!("Sensor-class reference (read from config/presets/coaxial-oct-250khz.json):");
    println!(
        "  A-scan rate {} Hz | axial resolution {} um | measuring range {}-{} mm | \
         wavelength {}-{} nm | depth bin {} um",
        physics.ascan_rate_hz,
        physics.axial_resolution_um,
        physics.depth_range_mm[0],
        physics.depth_range_mm[1],
        physics.wavelength_nm[0],
        physics.wavelength_nm[1],
        physics.depth_bin_um,
    );
    println!(
        "  The {} um axial resolution is a sensor-class reference figure, not a measurement, \
         and no row of this sweep depends on it: the mesh works in bins.",
        physics.axial_resolution_um
    );
    println!();
    println!(
        "Fixed for every design: n = {N} bins (the preset's raw spectrum length), \
         {FRAMES} synthetic ramp frames, target bin {DEFAULT_TARGET_BIN}, \
         realtime API {API_LATENCY_US} us per profile (an assumption), \
         queue cap {QUEUE_CAP} frames, sensor latency {SENSOR_LATENCY_US} us (an assumption, \
         reported by the pipeline but not part of the demand)."
    );
    println!(
        "Swept: rate {} kHz + a stress anchor | tiles {TILES:?} | DSP per tile {DSP_PER_TILE:?} \
         | clock 250 / 600 MHz.",
        RATES_HZ
            .iter()
            .map(|r| format!("{:.0}", r / 1_000.0))
            .collect::<Vec<_>>()
            .join("/")
    );
    println!();
    println!(
        "Columns: rate = A-scans per second; period = 1e6 / rate; fpga = the mesh's per-frame \
         demand in us; demand = the slowest stage's demand (max of mesh and API + downstream); \
         meets = demand <= period and no drops; drops = frames the queue dropped; \
         DSP / BRAM36 = exact counts; LUT / FF = fitted estimates +- band."
    );
    println!();
}

/// The Pareto reading of the sweep: per modelled clock, the designs no other
/// design at that clock beats on **both** resources (DSP48, LUT) and modelled
/// sustainable A-scan rate, then the cheapest design per swept rate.
///
/// The performance objective is the *modelled ceiling* `1e6 /
/// service_time_us`, not the largest swept rate: every design here serves all
/// four swept rates, so a swept-rate objective collapses the front onto the
/// cheapest design and says nothing. The front is printed **per clock**,
/// because the two clocks are not the same question: 250 MHz is the published
/// `fpgasim` contract clock, 600 MHz is a labelled design point nobody has
/// closed timing on. The ceiling is arithmetic on the same labelled assumptions
/// as the table and is **not** a throughput a real device would reach.
fn print_pareto(rows: &[Row], designs: &[(SimConfig, AreaEstimate)], physics: &sim::Physics) {
    println!();
    println!(
        "Pareto front per clock (minimise DSP48 and LUT, maximise the modelled ceiling \
              1e6 / demand):"
    );

    // Group the rows by design, in the order the designs were swept.
    let per_design: Vec<Vec<Row>> = designs
        .iter()
        .map(|(config, _)| {
            rows.iter()
                .filter(|r| {
                    r.tiles == config.tiles
                        && r.dsp_per_tile == config.dsp_per_tile
                        && r.clock_hz == config.clock_hz
                })
                .cloned()
                .collect()
        })
        .collect();

    // The demand of a design does not depend on the A-scan rate (only the
    // period does), so its ceiling is one number per design.
    let ceiling: Vec<f64> = per_design
        .iter()
        .map(|d| d.iter().map(|r| r.max_rate_hz).fold(0.0, f64::max))
        .collect();
    let served: Vec<Option<f64>> = per_design.iter().map(|d| sustained_rate_hz(d)).collect();
    let lut: Vec<f64> = designs.iter().map(|(_, a)| a.lut).collect();
    let dsp: Vec<usize> = designs.iter().map(|(_, a)| a.dsp).collect();

    for &clock_hz in &CLOCKS_HZ {
        let at_clock: Vec<usize> = (0..designs.len())
            .filter(|&i| designs[i].0.clock_hz == clock_hz)
            .collect();
        let front = pareto_front(&at_clock, &dsp, &lut, &ceiling);
        println!();
        println!(
            "  {} MHz ({}):",
            clock_hz / 1.0e6,
            if clock_hz == CLOCKS_HZ[0] {
                "the published fpgasim contract clock"
            } else {
                "a labelled design point — no timing closure behind it"
            }
        );
        println!(
            "  {:>5} {:>6} {:>8} {:>8} {:>5} {:>4} {:>10} {:>12} {:>8}",
            "DSP", "BRAM36", "LUT", "FF", "tiles", "dsp", "ceiling", "highest swept", "serves"
        );
        println!(
            "  {:>5} {:>6} {:>8} {:>8} {:>5} {:>4} {:>10} {:>12} {:>8}",
            "", "", "", "", "", "/tile", "kHz (model)", "kHz served", "all 4?"
        );
        for &i in &front {
            let (config, area) = &designs[i];
            println!(
                "  {:>5} {:>6} {:>8.0} {:>8.0} {:>5} {:>4} {:>10.0} {:>12.0} {:>8}",
                area.dsp,
                area.bram36,
                area.lut,
                area.ff,
                config.tiles,
                config.dsp_per_tile,
                ceiling[i] / 1_000.0,
                served[i].unwrap_or(0.0) / 1_000.0,
                if served[i].is_some_and(|r| r == RATES_HZ[3]) {
                    "yes"
                } else {
                    "no"
                },
            );
        }
    }

    // The cheapest design per swept rate: the product reading.
    println!();
    println!("Cheapest design per swept rate (least DSP48 that serves it with no drops):");
    for &rate in RATES_HZ.iter() {
        let best = per_design
            .iter()
            .enumerate()
            .filter(|(i, d)| {
                d.iter().any(|r| r.rate_hz == rate && r.meets_rate) && served[*i].is_some()
            })
            .min_by_key(|(i, _)| (dsp[*i], lut[*i] as usize));
        match best {
            Some((i, _)) => {
                let (config, area) = &designs[i];
                println!(
                    "  {:>6.0} kHz -> tiles {:>2} x {:>2} DSP @ {:>3.0} MHz = {:>3} DSP48, \
                     {} BRAM36, ~{:.0} LUT / ~{:.0} FF{}",
                    rate / 1_000.0,
                    config.tiles,
                    config.dsp_per_tile,
                    config.clock_hz / 1.0e6,
                    area.dsp,
                    area.bram36,
                    area.lut,
                    area.ff,
                    if rate == physics.ascan_rate_hz as f64 {
                        "  <- the preset's sensor-class rate"
                    } else {
                        ""
                    },
                );
            }
            None => println!("  {:>6.0} kHz -> no swept design serves it", rate / 1_000.0),
        }
    }

    // The readings the table is for.
    if let Some(i) = (0..designs.len()).min_by_key(|i| (dsp[*i], lut[*i] as usize)) {
        let (config, _) = &designs[i];
        println!();
        println!(
            "Reading: the least-DSP design of the sweep is tiles {} x {} DSP @ {:.0} MHz \
             ({} DSP48, {:.0} kHz modelled ceiling) and it already serves every swept rate, \
             so nothing above it on either front buys A-scan-rate *coverage* — only headroom \
             for a faster sensor class. The 8-DSP-per-tile designs double DSP48 and the \
             fitted LUT/FF for no timing change at all (the mesh model retires one butterfly \
             per tile per clock either way), so they are dominated everywhere they appear.",
            config.tiles,
            config.dsp_per_tile,
            config.clock_hz / 1.0e6,
            dsp[i],
            ceiling[i] / 1_000.0,
        );
    }
    println!();
    println!(
        "Bottleneck note: above {:.0} kHz the API + downstream stage ({:.1} us, an assumption) \
         is slower than every mesh here, so no tile count or clock lifts the ceiling further.",
        1.0e6 / (API_LATENCY_US + pipeline::DOWNSTREAM_LATENCY_US) / 1_000.0,
        API_LATENCY_US + pipeline::DOWNSTREAM_LATENCY_US,
    );
}

/// The non-dominated subset of `candidates` (indices into the sweep), where
/// design `i` dominates `j` when it costs no more DSP48 and no more fitted LUT
/// *and* sustains no less, and beats it on at least one of the three.
fn pareto_front(candidates: &[usize], dsp: &[usize], lut: &[f64], ceiling: &[f64]) -> Vec<usize> {
    let mut front: Vec<usize> = candidates
        .iter()
        .copied()
        .filter(|&i| {
            !candidates.iter().any(|&j| {
                j != i
                    && dsp[j] <= dsp[i]
                    && lut[j] <= lut[i]
                    && ceiling[j] >= ceiling[i]
                    && (dsp[j] < dsp[i] || lut[j] < lut[i] || ceiling[j] > ceiling[i])
            })
        })
        .collect();
    front.sort_by(|&a, &b| (dsp[a], lut[a] as usize).cmp(&(dsp[b], lut[b] as usize)));
    front
}

/// The caveats that close the human-readable table.
fn print_footer() {
    println!();
    println!("Model: {MODEL}");
    println!(
        "Units: us (latency and period), Hz (rate), frames (drops). \
         Resources: exact DSP48 and BRAM36 counts, LUT/FF fitted to published AMD FFT v9.1 \
         out-of-context synthesis rows (+-20% band) — an estimate, not a synthesis result."
    );
    println!(
        "Not possible here, and not claimed: hardware validation, timing closure, a measured \
         A-scan, a calibrated depth, a weld-penetration prediction. \
         Hardware-ready path: docs/oct-product-design.md."
    );
}

/// The JSON view: every row, the reference figures, the disclaimers. Written
/// for the static site, which reprints the table with its caveats.
fn print_json(rows: &[Row], designs: &[(SimConfig, AreaEstimate)], physics: &sim::Physics) {
    let per_design: Vec<Vec<Row>> = designs
        .iter()
        .map(|(config, _)| {
            rows.iter()
                .filter(|r| {
                    r.tiles == config.tiles
                        && r.dsp_per_tile == config.dsp_per_tile
                        && r.clock_hz == config.clock_hz
                })
                .cloned()
                .collect()
        })
        .collect();
    let front: Vec<serde_json::Value> = designs
        .iter()
        .enumerate()
        .map(|(i, (config, area))| {
            serde_json::json!({
                "tiles": config.tiles,
                "dsp_per_tile": config.dsp_per_tile,
                "clock_mhz": config.clock_hz / 1.0e6,
                "dsp": area.dsp,
                "bram36": area.bram36,
                "lut": area.lut,
                "ff": area.ff,
                "band_fraction": area.band_fraction(),
                "swept_rate_served_hz": sustained_rate_hz(&per_design[i]),
            })
        })
        .collect();
    let json = serde_json::json!({
        "kind": "oct-product-design-sweep",
        "disclaimer": DISCLAIMER,
        "model": MODEL,
        "synthetic": true,
        "calibrated": false,
        "predicted_weld_penetration": false,
        "sensor_class": {
            "source": "config/presets/coaxial-oct-250khz.json (reference figures of a sensor class, not a measurement)",
            "ascan_rate_hz": physics.ascan_rate_hz,
            "axial_resolution_um": physics.axial_resolution_um,
            "axial_resolution_note": "sensor-class reference figure, not a measurement; no row depends on it",
            "depth_range_mm": physics.depth_range_mm,
            "wavelength_nm": physics.wavelength_nm,
            "depth_bin_um": physics.depth_bin_um,
        },
        "fixed": {
            "n": N,
            "frames": FRAMES,
            "target_bin": DEFAULT_TARGET_BIN,
            "api_latency_us": API_LATENCY_US,
            "queue_cap": QUEUE_CAP,
            "sensor_latency_us": SENSOR_LATENCY_US,
        },
        "swept": {
            "rates_hz": RATES_HZ,
            "stress_rate_hz": STRESS_RATE_HZ,
            "tiles": TILES,
            "dsp_per_tile": DSP_PER_TILE,
            "clocks_hz": CLOCKS_HZ,
        },
        "units": "us (latency and period), Hz (rate), frames (drops), DSP48/BRAM36/LUT/FF (resources)",
        "rows": rows.iter().map(|r| serde_json::json!({
            "rate_hz": r.rate_hz,
            "frame_period_us": r.frame_period_us,
            "fpga_service_us": r.fpga_service_us,
            "service_time_us": r.service_time_us,
            "meets_rate": r.meets_rate,
            "drops": r.drops,
            "max_rate_hz": r.max_rate_hz,
            "tiles": r.tiles,
            "dsp_per_tile": r.dsp_per_tile,
            "clock_hz": r.clock_hz,
            "dsp": r.dsp,
            "bram36": r.bram36,
            "lut": r.lut,
            "ff": r.ff,
            "band_fraction": r.band,
            "stress_anchor": r.rate_hz == STRESS_RATE_HZ,
        })).collect::<Vec<_>>(),
        "designs": front,
    });
    println!(
        "{}",
        serde_json::to_string_pretty(&json).expect("the sweep's JSON is always serialisable")
    );
}
