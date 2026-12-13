//! # Power model — activity counting with named relative weights
//!
//! **This is a model, not silicon.** There is no transistor, no switching
//! capacitance, no clock tree and no measured current anywhere in here: the
//! crate has no FPGA tool flow, so no honest watt exists. What *does* exist is
//! the activity of the schedule that [`crate::run_mesh`] counted — how many
//! multiplies, block-RAM accesses, network hops and idle tile-clocks an A-scan
//! costs — and the only defensible thing to do with that activity is to weigh
//! it and report **relative model units**.
//!
//! ## The activity ledger
//!
//! Per executed butterfly of one A-scan ([`crate::RunStats::executed`]):
//!
//! | Activity | Count | Where it comes from |
//! |---|---|---|
//! | DSP multiplies | **4** | one complex multiply = 4 real multipliers ([`crate::DSP_PER_TILE`]) |
//! | BRAM reads | **2** | the two inputs `a` and `b` of the butterfly |
//! | BRAM writes | **2** | the two outputs `a ± w·b`, written in place |
//!
//! To that the ledger adds what the schedule itself caused:
//!
//! | Activity | Count | Where it comes from |
//! |---|---|---|
//! | Network hops | [`crate::network::NetworkStats::hops`] | remote input reads, routed over the tile network |
//! | Idle tile-clocks | [`crate::RunStats::idle`] | tile-clocks in which a tile had no own work and could not steal |
//!
//! Idle is *not* free in this model: a parked tile still clocks its queues,
//! its steal comparator and its local memory, so it is weighed at
//! [`WEIGHT_IDLE_TILE_CLOCK`] instead of zero. That is the one place where the
//! power model rewards the scheduler rather than the datapath — the same
//! finding §10.3 of `docs/design-fpga-ai.md` reports on timing.
//!
//! ## The weights
//!
//! Five named constants, all relative, all in the same arbitrary unit:
//!
//! ```text
//! dynamic_units = 1.0 * dsp_multiplies + 0.5 * bram_reads + 0.5 * bram_writes
//!               + 0.2 * network_hops   + 0.1 * idle_tile_clocks
//! static_units  = 0.05 * tiles * clocks          // every tile-clock, busy or not
//! total_units   = dynamic_units + static_units
//! ```
//!
//! They are *model weights* ([`WEIGHT_DSP`], [`WEIGHT_BRAM`],
//! [`WEIGHT_NETWORK_HOP`], [`WEIGHT_IDLE_TILE_CLOCK`],
//! [`WEIGHT_STATIC_TILE_CLOCK`]) chosen to order the activities the way a
//! real design would — a DSP48 multiply dominates a block-RAM access, which
//! dominates a hop over a short directed link, which dominates an idle
//! tile-clock — and **they are not watts, joules or any physical unit**. Their
//! only claim is *relative*: a schedule with fewer remote reads and fewer idle
//! tile-clocks scores lower than one with more, on the same mesh, in the same
//! units.
//!
//! ```
//! use fpgasim::{SimConfig, power};
//!
//! let config = SimConfig::default();
//! let samples = config.samples();
//! let run = fpgasim::run_mesh(&config, std::slice::from_ref(&samples), fpgasim::BASELINE_VARIANT);
//! let p = power::estimate(&config.geometry(), &run);
//!
//! assert_eq!(p.dsp_multiplies, 4 * run.executed as u64);   // 4 per butterfly
//! assert_eq!(p.bram_reads, 2 * run.executed as u64);       // 2 per butterfly
//! assert_eq!(p.bram_writes, 2 * run.executed as u64);      // 2 per butterfly
//! assert!(p.total_units > 0.0);
//! assert!((p.total_units - (p.dynamic_units + p.static_units)).abs() < 1e-9);
//! ```
//!
//! ## What is deliberately not in the model
//!
//! * **No watts.** Nothing here is comparable to a datasheet's quiescent or
//!   dynamic power; the weights are not calibrated against any silicon.
//! * **No clock gating, no voltage/frequency scaling, no leakage physics.**
//!   [`static_units`] is a flat per-tile-clock charge, which is the crudest
//!   possible stand-in for "the fabric is alive".
//! * **No network energy.** The hop weight is a stand-in for link switching;
//!   router buffers, arbitration and clock redistribution are not modelled
//!   (`crates/fpgasim/src/network.rs` counts traffic, it does not time it).
//! * **No memory hierarchy.** Every butterfly reads and writes its two words
//!   once; the model has no caches, no row buffers and no DRAM.

use crate::network;
use crate::{Geometry, RunStats};

// ---------------------------------------------------------------------------
// Activity per butterfly (from the datapath, not from a measurement)
// ---------------------------------------------------------------------------

/// Real multiplies per butterfly: one complex multiply = 4 real multipliers
/// (the same [`crate::DSP_PER_TILE`] the timing model uses to retire one
/// butterfly per clock).
pub const DSP_MULTS_PER_BUTTERFLY: u64 = 4;

/// Block-RAM reads per butterfly: the two inputs `a` and `b`.
pub const BRAM_READS_PER_BUTTERFLY: u64 = 2;

/// Block-RAM writes per butterfly: the two outputs `a + w·b` and `a − w·b`.
pub const BRAM_WRITES_PER_BUTTERFLY: u64 = 2;

// ---------------------------------------------------------------------------
// Model weights (relative units, NOT watts)
// ---------------------------------------------------------------------------

/// Relative weight of one DSP multiply. **A model weight, not watts.**
pub const WEIGHT_DSP: f64 = 1.0;

/// Relative weight of one block-RAM access (read or write). **A model weight,
/// not watts.**
pub const WEIGHT_BRAM: f64 = 0.5;

/// Relative weight of one hop over a directed tile-network link. **A model
/// weight, not watts.**
pub const WEIGHT_NETWORK_HOP: f64 = 0.2;

/// Relative weight of one idle tile-clock (a tile that neither ran own work
/// nor stole). **A model weight, not watts.**
pub const WEIGHT_IDLE_TILE_CLOCK: f64 = 0.1;

/// Relative weight of one tile-clock of static activity, charged for *every*
/// tile-clock of the run whether or not the tile retired a butterfly.
/// **A model weight, not watts.**
pub const WEIGHT_STATIC_TILE_CLOCK: f64 = 0.05;

/// The label every power figure carries, so nothing downstream mistakes these
/// numbers for a measurement.
pub const UNITS_LABEL: &str = "relative model units (model weights, not watts)";

// ---------------------------------------------------------------------------
// The estimate
// ---------------------------------------------------------------------------

/// The activity-based power estimate of one mesh run: five counted activities
/// and three relative figures.
///
/// The counts (`dsp_multiplies`, `bram_reads`, `bram_writes`, `network_hops`,
/// `idle_tile_clocks`) are exact tallies of what the schedule did. The three
/// `*_units` fields are those tallies multiplied by the named weights above.
/// **Relative model units, not watts** — see the module documentation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PowerEstimate {
    /// Real multiplies: `4 × butterflies`.
    pub dsp_multiplies: u64,
    /// Block-RAM reads: `2 × butterflies`.
    pub bram_reads: u64,
    /// Block-RAM writes: `2 × butterflies`.
    pub bram_writes: u64,
    /// Words moved over the tile network ([`network::analyze`]).
    pub network_hops: u64,
    /// Tile-clocks in which a tile had no own work and could not steal.
    pub idle_tile_clocks: u64,
    /// `WEIGHT_DSP·dsp + WEIGHT_BRAM·(reads+writes) + WEIGHT_HOP·hops
    /// + WEIGHT_IDLE·idle`. Relative model units.
    pub dynamic_units: f64,
    /// `WEIGHT_STATIC_TILE_CLOCK × tiles × clocks`. Relative model units.
    pub static_units: f64,
    /// `dynamic_units + static_units`. Relative model units.
    pub total_units: f64,
}

impl PowerEstimate {
    /// The JSON object the report prints for this run.
    ///
    /// The counts, the three figures, the weights they were computed with and
    /// the "not watts" label, so a search loop can compare schedules without
    /// reading the source — and without ever mistaking the number for power.
    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "dsp_multiplies": self.dsp_multiplies,
            "bram_reads": self.bram_reads,
            "bram_writes": self.bram_writes,
            "network_hops": self.network_hops,
            "idle_tile_clocks": self.idle_tile_clocks,
            "dynamic_units": self.dynamic_units,
            "static_units": self.static_units,
            "total_units": self.total_units,
            "weights": {
                "dsp": WEIGHT_DSP,
                "bram": WEIGHT_BRAM,
                "network_hop": WEIGHT_NETWORK_HOP,
                "idle_tile_clock": WEIGHT_IDLE_TILE_CLOCK,
                "static_tile_clock": WEIGHT_STATIC_TILE_CLOCK,
            },
            "units": UNITS_LABEL,
        })
    }
}

/// Count the activity of one mesh run and weigh it into relative model units.
///
/// A pure function of the run (`geom` + [`RunStats`]), so it is as
/// deterministic as the schedule it reads. The network activity is the
/// [`network::analyze`] count of the same run, so
/// `estimate(..).network_hops == analyze(..).hops` always holds.
pub fn estimate(geom: &Geometry, stats: &RunStats) -> PowerEstimate {
    let dsp_multiplies = stats.executed as u64 * DSP_MULTS_PER_BUTTERFLY;
    let bram_reads = stats.executed as u64 * BRAM_READS_PER_BUTTERFLY;
    let bram_writes = stats.executed as u64 * BRAM_WRITES_PER_BUTTERFLY;
    let network_hops = network::analyze(geom, stats).hops;
    let idle_tile_clocks = stats.idle;

    let dynamic_units = dsp_multiplies as f64 * WEIGHT_DSP
        + (bram_reads + bram_writes) as f64 * WEIGHT_BRAM
        + network_hops as f64 * WEIGHT_NETWORK_HOP
        + idle_tile_clocks as f64 * WEIGHT_IDLE_TILE_CLOCK;
    // Every tile-clock of the run is charged, retired or not: the fabric does
    // not stop clocking because a queue is empty.
    let static_units = geom.tiles as f64 * stats.clocks as f64 * WEIGHT_STATIC_TILE_CLOCK;

    PowerEstimate {
        dsp_multiplies,
        bram_reads,
        bram_writes,
        network_hops,
        idle_tile_clocks,
        dynamic_units,
        static_units,
        total_units: dynamic_units + static_units,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{network, run_mesh, SimConfig, BASELINE_VARIANT};

    fn default_run(variant: usize) -> RunStats {
        let config = SimConfig::default();
        let samples = config.samples();
        run_mesh(&config, std::slice::from_ref(&samples), variant)
    }

    /// The five activity counts are the task counts, exactly: 4 multiplies,
    /// 2 reads and 2 writes per executed butterfly, the network hops of the
    /// same run, and the idle tile-clocks the mesh counted.
    #[test]
    fn activity_counts_match_the_task_counts() {
        let geom = Geometry::default_mesh();
        let run = default_run(BASELINE_VARIANT);
        let p = estimate(&geom, &run);
        assert_eq!(run.executed, crate::BUTTERFLIES);
        assert_eq!(p.dsp_multiplies, 4 * run.executed as u64);
        assert_eq!(p.bram_reads, 2 * run.executed as u64);
        assert_eq!(p.bram_writes, 2 * run.executed as u64);
        assert_eq!(
            p.bram_writes, p.bram_reads,
            "the butterfly is read/write symmetric"
        );
        assert_eq!(p.network_hops, network::analyze(&geom, &run).hops);
        assert_eq!(p.idle_tile_clocks, run.idle);
        assert_eq!(DSP_MULTS_PER_BUTTERFLY, crate::DSP_PER_TILE as u64);
    }

    /// The three figures are the weighted sums, in the units the constants
    /// name — and nothing else.
    #[test]
    fn units_are_the_weighted_sums() {
        let geom = Geometry::default_mesh();
        let run = default_run(BASELINE_VARIANT);
        let p = estimate(&geom, &run);
        let expected = p.dsp_multiplies as f64 * 1.0
            + (p.bram_reads + p.bram_writes) as f64 * 0.5
            + p.network_hops as f64 * 0.2
            + p.idle_tile_clocks as f64 * 0.1;
        assert!((p.dynamic_units - expected).abs() < 1e-9);
        assert_eq!(WEIGHT_DSP, 1.0);
        assert_eq!(WEIGHT_BRAM, 0.5);
        assert_eq!(WEIGHT_NETWORK_HOP, 0.2);
        assert_eq!(WEIGHT_IDLE_TILE_CLOCK, 0.1);
        assert!(
            (p.static_units - geom.tiles as f64 * run.clocks as f64 * WEIGHT_STATIC_TILE_CLOCK)
                .abs()
                < 1e-9
        );
        assert!((p.total_units - (p.dynamic_units + p.static_units)).abs() < 1e-9);
        assert!(p.dynamic_units > 0.0 && p.static_units > 0.0 && p.total_units > 0.0);
        // Every figure is finite: no NaN can leak into the report.
        assert!(
            p.dynamic_units.is_finite() && p.static_units.is_finite() && p.total_units.is_finite()
        );
    }

    /// The weights order the activities the way a real design would: a
    /// multiply dominates a BRAM access, which dominates a hop, which
    /// dominates an idle tile-clock.
    #[test]
    fn weights_are_ordered_and_relative() {
        assert!(WEIGHT_DSP > WEIGHT_BRAM);
        assert!(WEIGHT_BRAM > WEIGHT_NETWORK_HOP);
        assert!(WEIGHT_NETWORK_HOP > WEIGHT_IDLE_TILE_CLOCK);
        assert!(WEIGHT_IDLE_TILE_CLOCK > 0.0);
        assert!(
            WEIGHT_STATIC_TILE_CLOCK > 0.0 && WEIGHT_STATIC_TILE_CLOCK < WEIGHT_IDLE_TILE_CLOCK
        );
        assert!(UNITS_LABEL.contains("not watts"));
    }

    /// Fewer butterflies on fewer tiles is less activity, on every count and
    /// on the total.
    #[test]
    fn a_shorter_transform_on_a_narrower_mesh_costs_less() {
        let big = estimate(&Geometry::default_mesh(), &default_run(BASELINE_VARIANT));
        let cfg = SimConfig {
            n: 1024,
            tiles: 8,
            ..Default::default()
        };
        let s = cfg.samples();
        let small = estimate(
            &cfg.geometry(),
            &run_mesh(&cfg, std::slice::from_ref(&s), BASELINE_VARIANT),
        );
        assert!(small.dsp_multiplies < big.dsp_multiplies);
        assert!(small.bram_reads < big.bram_reads);
        assert!(small.bram_writes < big.bram_writes);
        assert!(small.total_units < big.total_units);
    }

    /// The estimate is a pure function of the run: the same schedule gives the
    /// same figures, and it never touches the mesh's answer.
    #[test]
    fn estimate_is_deterministic() {
        let geom = Geometry::default_mesh();
        let run = default_run(BASELINE_VARIANT);
        assert_eq!(estimate(&geom, &run), estimate(&geom, &run));
        assert_eq!(run.executed, crate::BUTTERFLIES);
    }

    /// A single-tile mesh has no network and no idle time to speak of: the
    /// estimate degenerates to the datapath activity plus static units.
    #[test]
    fn a_single_tile_mesh_has_no_network_activity() {
        let cfg = SimConfig {
            n: 64,
            tiles: 1,
            ..Default::default()
        };
        let s = cfg.samples();
        let run = run_mesh(&cfg, std::slice::from_ref(&s), BASELINE_VARIANT);
        let p = estimate(&cfg.geometry(), &run);
        assert_eq!(p.network_hops, 0);
        assert_eq!(p.idle_tile_clocks, 0, "one tile with work never parks");
        assert_eq!(p.dsp_multiplies, 4 * cfg.geometry().butterflies as u64);
        // With no hops and no idle clocks, the dynamic part is the datapath
        // activity alone.
        assert!(
            (p.dynamic_units
                - (p.dsp_multiplies as f64 * WEIGHT_DSP
                    + (p.bram_reads + p.bram_writes) as f64 * WEIGHT_BRAM))
                .abs()
                < 1e-9
        );
    }

    /// The JSON view carries the counts, the figures, the weights and the
    /// "not watts" label.
    #[test]
    fn json_carries_counts_figures_weights_and_label() {
        let geom = Geometry::default_mesh();
        let p = estimate(&geom, &default_run(BASELINE_VARIANT));
        let json = p.to_json();
        for key in [
            "dsp_multiplies",
            "bram_reads",
            "bram_writes",
            "network_hops",
            "idle_tile_clocks",
            "dynamic_units",
            "static_units",
            "total_units",
            "weights",
            "units",
        ] {
            assert!(json.get(key).is_some(), "power json missing {key}");
        }
        assert_eq!(json["total_units"].as_f64().unwrap(), p.total_units);
        assert_eq!(json["weights"]["dsp"].as_f64().unwrap(), WEIGHT_DSP);
        assert_eq!(json["weights"]["bram"].as_f64().unwrap(), WEIGHT_BRAM);
        assert_eq!(
            json["weights"]["network_hop"].as_f64().unwrap(),
            WEIGHT_NETWORK_HOP
        );
        assert_eq!(
            json["weights"]["idle_tile_clock"].as_f64().unwrap(),
            WEIGHT_IDLE_TILE_CLOCK
        );
        assert!(json["units"].as_str().unwrap().contains("not watts"));
        // The weights are part of the contract: 1.0 / 0.5 / 0.2 / 0.1.
        assert_eq!(WEIGHT_DSP, 1.0);
    }
}
