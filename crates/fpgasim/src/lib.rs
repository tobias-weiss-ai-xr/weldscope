//! # fpgasim — a Frostbite-style tile-mesh model of the WeldScope FFT
//!
//! **This is a model, not silicon.** Nothing here is synthesized, placed,
//! routed or measured: every number the crate reports is counted inside a
//! deterministic discrete-event simulation of an *architectural cartoon* of a
//! tile mesh. The crate exists to answer one question honestly — *can a
//! 16-tile mesh with local queues, work stealing and spatial pipelining
//! execute the 2048-point real FFT that `crates/core` needs inside the OCT
//! rate envelope, using a resource estimate that stays inside a plausible
//! FPGA budget?* — and to answer it with a contract that a reader can check:
//! the mesh output must agree with `realfft`'s R2C golden, and the result must
//! not depend on how the mesh happened to schedule the work.
//!
//! ## The production API
//!
//! The model is parameterised by [`SimConfig`] (transform length, tile count,
//! clock, A-scan rates, DSP48 per tile, number of schedule variants). The
//! published 2048-point / 16-tile / 250 MHz numbers are simply
//! [`SimConfig::default()`], so the defaults are unchanged and every other
//! shape is one struct literal away:
//!
//! ```
//! let report = fpgasim::simulate(&fpgasim::SimConfig::default());
//! assert_eq!(report.butterflies, 11_264);
//! assert_eq!(report.tiles, 16);
//!
//! // The same mesh, one octave shorter and half as wide.
//! let small = fpgasim::SimConfig { n: 1024, tiles: 8, ..Default::default() };
//! let report = fpgasim::simulate(&small);
//! assert_eq!(report.butterflies, 10 * 512);
//!
//! // One A-scan's spectrum, for a downstream post-processing step.
//! let samples = fpgasim::sample_spectrum(0x5EED_2048);
//! let bins = fpgasim::simulate_spectrum(&fpgasim::SimConfig::default(), &samples);
//! assert_eq!(bins.len(), 1024);
//! ```
//!
//! * [`simulate`] runs the whole contract (graph, clocks, golden agreement,
//!   confluence over the schedule variants) and returns a [`SimReport`].
//! * [`simulate_spectrum`] returns the `n/2` complex bins of one A-scan.
//! * [`depth_profile`] is the post-processing adapter: spectrum → depth
//!   profile ([`DepthProfile`], 1024 bins by default) plus the dominant peak,
//!   which is what downstream feature/ai/control code consumes. **The profile
//!   is a model output, not silicon**: it is computed from the simulated
//!   spectrum with the corpus-validated intensity + percentile rule of
//!   `docs/design-fpga-ai.md` §11.
//! * [`step`] / [`closed_loop`] are the control link: one profile → one
//!   [`ControlAction`] (laser power, travel speed, deviation label). A peak
//!   deeper than the target reduces power and raises speed, a shallower one
//!   does the opposite, and a dark A-scan holds the base action
//!   (`docs/design-fpga-ai.md` §15). **A control law on simulated profiles, not
//!   silicon and not a weld recipe**: no plant, no thermal lag and no
//!   actuation deadline are modelled.
//! * [`run_mesh`] is the mesh itself: any batch of frames, any schedule seed,
//!   with the full [`RunStats`] schedule record.
//! * [`report`] / [`report_string`] are the JSON view of
//!   `simulate(&SimConfig::default())` that `--report` prints.
//! * [`area::estimate`] is the resource view of a [`SimConfig`]: exact
//!   DSP48 and block-RAM counts plus LUT/FF fitted to published AMD FFT v9.1
//!   synthesis rows, each with a ± uncertainty band (`docs/design-fpga-ai.md`
//!   §12). **An estimate, not a synthesis result.**
//! * [`network_stats`] is the tile-network view of a [`RunStats`]: every
//!   remote input read is routed over the mesh's directed links along a
//!   Manhattan shortest path, and the hops, the per-clock link conflicts, the
//!   longest route and the per-link load are counted (`network`).
//!   **A traffic model, not a NoC.**
//! * [`power_estimate`] is the activity view of a [`RunStats`]: 4 DSP
//!   multiplies, 2 BRAM reads and 2 BRAM writes per butterfly, plus the
//!   network hops and the idle tile-clocks, weighed with named *relative*
//!   weights into `*_units` (`power`). **Relative model units, never watts.**
//! * [`fixed_fft`] is the *arithmetic* view: the same samples quantized to
//!   `i16`, transformed by an integer radix-2 FFT over the same task graph
//!   (`Q15` twiddle ROM, `i32` datapath) and scaled back to `f64` bins;
//!   [`quantization_error`] is its distance from [`simulate_spectrum`], gated
//!   by [`quant::MAX_QUANT_ERROR`] (`quant`). **A model of the hardware
//!   arithmetic, not silicon** — the mesh itself still runs in `f64`.
//! * [`bands`] is the *uncertainty* view of a [`SimConfig`]: the point
//!   outputs as intervals — the clock band (250…600 MHz), the latency band
//!   (the same clock count recomputed at both ends of it), the rate band
//!   (250…312 kHz) and the effective-rate band (81 kHz Fleming et al. 2023 …
//!   312 kHz Webster et al. 2014) ([`uncertainty`]). **Anchors on literature
//!   and on stated engineering limits — not a measurement, not a synthesis
//!   result, and not a confidence interval.**
//!
//! ## What is modelled
//!
//! * **Task graph.** An `log2(n)`-stage radix-2 DIT FFT over `n` real samples
//!   is `log2(n) × n/2` butterflies (`butterflies`). Every butterfly is a
//!   task with two explicit dependencies: the tasks (or raw samples) that last
//!   wrote its two input elements. A task can only be issued when both inputs
//!   are ready, so the graph — not a global schedule — is what limits
//!   parallelism ([`task_graph`]).
//! * **Tile mesh.** `tiles` tiles in a near-square grid ([`Geometry`]). Each
//!   tile owns a slice of the sample memory (`n / tiles` complex words) and
//!   its own [`VecDeque`] work queue. There is **no central scheduler**:
//!   [`TileMesh`] only advances the clock; every tile decides for itself
//!   whether to run its own ready task, steal from a neighbour with spare
//!   capacity, or park.
//! * **Spatial pipelining.** Nothing in the model serialises stages. A stage-1
//!   butterfly runs as soon as *its* two parents are done, so butterflies of
//!   many different stages are in flight in the same clock
//!   ([`RunStats::max_stage_spread`]).
//! * **Confluence.** Each element is written exactly once per frame and every
//!   butterfly computes `a ± w·b` from fixed inputs, so the numeric result is
//!   independent of the execution order. [`simulate`] verifies that by running
//!   the same FFT under `schedule_variants` different tile-assignment and
//!   steal-order seeds and requiring bit-identical output.
//! * **Golden contract.** The mesh output is compared against `realfft`'s R2C
//!   of the same samples; [`MAX_ABS_ERROR`] is the acceptance bound.
//! * **Timing.** One butterfly per tile per clock (`dsp_per_tile` real
//!   multiplies ⇒ [`DSP_PER_TILE`] = 4 DSP48 per tile, `dsp` = 64 for the
//!   default mesh). Clocks are counted, never assumed:
//!   `throughput = clock_hz / clocks`, `latency = latency_clocks / clock_hz`.
//! * **Tile network.** [`network`] routes every remote input read (task input
//!   tile ≠ executing tile) over the `tile_grid × tile_grid` mesh's directed
//!   links along a Manhattan shortest path, one word per link per clock, and
//!   counts hops, per-clock link conflicts, the longest route and the
//!   per-link load. It is a *post-hoc* traffic count over the finished
//!   schedule: it feeds nothing back into the timing.
//! * **Power.** [`power`] turns the schedule's activity — 4 DSP multiplies,
//!   2 BRAM reads and 2 BRAM writes per butterfly, the network hops and the
//!   idle tile-clocks — into relative model units with named weights
//!   (DSP 1.0, BRAM 0.5, hop 0.2, idle 0.1). **Not watts.**

//! ## What is *not* modelled (kept honest)

//! * **The mesh's arithmetic is `f64`.** The mesh checks the *algorithm and
//!   the schedule*, not quantization; quantization is a separate path
//!   ([`quant`]), which walks the same task graph in `i16`/`i32` and is gated
//!   against the same golden. Its rounding convention (round at the twiddle
//!   product, keep every integer bit in between, one `Q15` ROM) is a
//!   *conservative cartoon*, not the datapath of any shipped FFT core: a real
//!   one rounds per stage with guard bits or block-floating point.
//! * Network contention is *counted*, not simulated: [`network`] reports how
//!   often two words wanted the same link in the same clock, but it does not
//!   serialise them and it changes no clock count. Cross-tile reads are
//!   counted ([`RunStats::remote_reads`]) and routed
//!   ([`RunStats::hops`](network::NetworkStats::hops)) but still cost no
//!   extra clock beyond the butterfly; BRAM ports, clock gating and routing
//!   congestion are not in the timing model at all.
//! * Power is an *activity* model ([`power`]): five counts times five named
//!   relative weights. The weights are not calibrated against any silicon, so
//!   no figure in `power` is a watt, a joule or a measurement — only a
//!   schedule-to-schedule comparison inside one mesh.
//! * `clocks` is a steady-state amortised figure (a batch of A-scans run
//!   back-to-back) and `latency_clocks` is measured on a single isolated
//!   A-scan; neither is a measured hardware latency.
//! * Area comes from [`area`]: DSP48 and block RAM are exact arithmetic, but
//!   LUT/FF are *fitted* to published FFT synthesis rows and carry a band;
//!   the tile network, queues and crossbars are not in any published row, so
//!   they are not in the model either.
//!
//! Reproducibility: the input samples come from a fixed LCG
//! ([`sample_spectrum`]) and the schedule from a fixed variant index, so the
//! same binary always prints the same JSON numbers for a given [`SimConfig`].

#![forbid(unsafe_code)]

mod post;

/// Calibrated area/resource model: exact DSP48 and block-RAM counts plus
/// LUT/FF fitted to published AMD FFT v9.1 synthesis rows, with an
/// uncertainty band. **An estimate, not a synthesis result.**
pub mod area;

/// Tile-network traffic model: every remote input read is routed over the
/// mesh's directed links along a Manhattan shortest path, and the hops, the
/// per-clock link conflicts and the per-link load are counted. **A traffic
/// model, not a NoC.**
pub mod network;

/// Activity-based power model: the schedule's multiplies, block-RAM accesses,
/// network hops and idle tile-clocks, weighed with named *relative* weights.
/// **Relative model units, never watts.**
pub mod power;

/// The fixed-point arithmetic path: `i16` samples, a `Q15` twiddle ROM, an
/// `i32` integer radix-2 FFT over the crate's own task graph, and the
/// quantization gate that compares it with the `f64` golden. **A model of the
/// hardware arithmetic, not silicon.**
pub mod quant;

/// Uncertainty bands over clock, latency, rate and effective rate: the crate's
/// point outputs as intervals anchored on the modelled clock, a stated
/// engineering clock limit and the literature rate anchors. **Anchors, not a
/// measurement, not a synthesis result and not a confidence interval.**
pub mod uncertainty;

/// Closed-loop control: one [`DepthProfile`] per frame → one
/// [`ControlAction`] (laser power, travel speed, deviation label), which is
/// the monitoring → control link the crate exists to close. **A control *law*
/// on simulated profiles, not silicon and not a weld recipe**: no plant, no
/// thermal lag and no actuation deadline are modelled.
pub mod control;

pub use control::{closed_loop, step, ControlAction};
pub use network::NetworkStats;
pub use power::PowerEstimate;
pub use quant::{fixed_fft, quantization_error};
pub use uncertainty::{bands, Band, UncertaintyReport};

use std::collections::VecDeque;

use num_complex::Complex64;
use realfft::{RealFftPlanner, RealToComplex};

pub use post::{
    depth_profile, intensities, percentile, DepthProfile, DEFAULT_BINS as DEPTH_BINS, LOG_FLOOR,
    MIN_BINS, NOISE_PERCENTILE, PEAK_MIN_RATIO,
};

// ---------------------------------------------------------------------------
// Contract constants (the published defaults, and nothing more)
// ---------------------------------------------------------------------------
//
// Every number below is a *default*. The model itself reads them out of
// [`SimConfig`], so a different transform length, tile count or clock needs
// no recompilation and no second copy of the simulator.

/// Default transform length. Mirrors `crates/core::SPEC_BINS` (and `PAD_LEN`).
pub const N: usize = 2048;
/// log2 of the default transform length.
pub const LOG2_N: u32 = 11;
/// Default radix-2 stages: 11.
pub const STAGES: usize = LOG2_N as usize;
/// Default butterflies per stage: 1024.
pub const BINS: usize = N / 2;
/// Default total butterflies per A-scan: 11 × 1024 = 11 264 (§8.1 of the
/// design doc).
pub const BUTTERFLIES: usize = STAGES * BINS;
/// Default tiles in the mesh: 16, arranged as a 4×4 grid.
pub const TILES: usize = 16;
/// Side length of the default 4×4 tile grid.
pub const TILE_GRID: usize = 4;
/// Complex words of local sample memory per tile (2048 / 16).
pub const TILE_MEM: usize = N / TILES;
/// Default modelled clock: 250 MHz.
pub const CLOCK_HZ: f64 = 250.0e6;
/// Real multipliers per tile: one complex multiply = 4 real mults, so a tile
/// retires one butterfly per clock.
pub const DSP_PER_TILE: usize = 4;
/// Total DSP48 estimate for the default mesh: 16 × 4 = 64.
pub const DSP_TOTAL: usize = DSP_PER_TILE * TILES;
/// Largest allowed |mesh − realfft| over the R2C outputs.
pub const MAX_ABS_ERROR: f64 = 1e-4;
/// 250 kHz A-scan preset (`config/presets/coaxial-oct-250khz.json`), 4 µs.
pub const RATE_PRESET_HZ: f64 = 250_000.0;
/// 312 kHz inline coherent imaging line rate (Webster et al. 2014), 3.2 µs.
pub const RATE_ICI_HZ: f64 = 312_000.0;
/// Both default rate anchors that the report must satisfy.
pub const RATES_HZ: [f64; 2] = [RATE_PRESET_HZ, RATE_ICI_HZ];
/// A-scans run back-to-back for the steady-state throughput measurement.
pub const STEADY_STATE_FRAMES: usize = 8;
/// Default number of tile-assignment / steal-order seeds compared for
/// confluence.
pub const SCHEDULE_VARIANTS: usize = 4;
/// Seed of the synthetic stimulus, fixed so every reported number reproduces.
pub const DEFAULT_SEED: u64 = 0x5EED_2048;
/// Sentinel for "no dependency" (input sample, ready at t = 0).
pub const NONE: u32 = u32::MAX;
/// Variant reported by [`report`] (fixed, so the numbers are reproducible).
pub const BASELINE_VARIANT: usize = 0;

// ---------------------------------------------------------------------------
// Configuration
// ---------------------------------------------------------------------------

/// Everything the simulator needs to know about the mesh it should model.
///
/// The published WeldScope contract is [`SimConfig::default()`]: 2048 points,
/// 16 tiles, 250 MHz, 250 kHz and 312 kHz, 4 DSP48 per tile, 4 schedule
/// variants. Any field may be changed; [`simulate`] validates the combination
/// before it runs and refuses shapes the model cannot build (a non power-of-two
/// length, a tile count that does not divide the array, a non-positive clock).
///
/// ```
/// use fpgasim::SimConfig;
/// let c = SimConfig::default();
/// assert_eq!((c.n, c.tiles), (2048, 16));
/// assert_eq!(c.clock_hz, 250.0e6);
/// assert_eq!(c.rates_hz, vec![250_000.0, 312_000.0]);
/// assert_eq!((c.dsp_per_tile, c.schedule_variants), (4, 4));
/// ```
#[derive(Clone, Debug, PartialEq)]
pub struct SimConfig {
    /// Transform length `n`: a power of two that `tiles` divides, so every
    /// tile owns `n / tiles` elements of local memory.
    pub n: usize,
    /// Number of tiles in the mesh (need not be a perfect square).
    pub tiles: usize,
    /// Modelled clock, in Hz.
    pub clock_hz: f64,
    /// A-scan rates the report must anchor, in Hz (default 250 kHz, 312 kHz).
    /// The JSON report exposes each entry as a `rate_hz` row.
    pub rates_hz: Vec<f64>,
    /// Real multipliers (DSP48) per tile; one complex multiply needs 4, so a
    /// tile with `dsp_per_tile >= 4` retires one butterfly per clock.
    pub dsp_per_tile: usize,
    /// Number of tile-assignment / steal-order seeds compared for confluence.
    pub schedule_variants: usize,
}

impl Default for SimConfig {
    fn default() -> Self {
        Self {
            n: N,
            tiles: TILES,
            clock_hz: CLOCK_HZ,
            rates_hz: RATES_HZ.to_vec(),
            dsp_per_tile: DSP_PER_TILE,
            schedule_variants: SCHEDULE_VARIANTS,
        }
    }
}

impl SimConfig {
    /// `self` with a different transform length.
    pub fn with_n(mut self, n: usize) -> Self {
        self.n = n;
        self
    }

    /// `self` with a different tile count.
    pub fn with_tiles(mut self, tiles: usize) -> Self {
        self.tiles = tiles;
        self
    }

    /// `self` with a different modelled clock (Hz).
    pub fn with_clock_hz(mut self, clock_hz: f64) -> Self {
        self.clock_hz = clock_hz;
        self
    }

    /// `self` with a single A-scan rate anchor (Hz).
    pub fn with_rate_hz(mut self, rate_hz: f64) -> Self {
        self.rates_hz = vec![rate_hz];
        self
    }

    /// Reject every combination the model cannot build, with the reason.
    ///
    /// * `n` must be a power of two (radix-2 DIT) of at least 4, so that the
    ///   R2C output has a complex bin.
    /// * `tiles` must divide `n` (each tile owns an equal slice of local
    ///   memory) and leave at least one element per tile.
    /// * `clock_hz`, `dsp_per_tile`, `schedule_variants` and every rate must be
    ///   positive; the clock and the rates must be finite.
    pub fn validate(&self) -> Result<(), String> {
        if self.n < 4 {
            return Err(format!("n must be at least 4, got {}", self.n));
        }
        if !self.n.is_power_of_two() {
            return Err(format!(
                "n = {} is not a power of two (radix-2 DIT)",
                self.n
            ));
        }
        if self.tiles == 0 {
            return Err("tiles must be at least 1".to_string());
        }
        if self.n % self.tiles != 0 {
            return Err(format!(
                "n = {} is not divisible by tiles = {}; every tile needs an equal \
                 slice of local memory",
                self.n, self.tiles
            ));
        }
        if !(self.clock_hz.is_finite() && self.clock_hz > 0.0) {
            return Err(format!(
                "clock_hz must be positive and finite, got {}",
                self.clock_hz
            ));
        }
        if self.dsp_per_tile == 0 {
            return Err("dsp_per_tile must be at least 1".to_string());
        }
        if self.schedule_variants == 0 {
            return Err("schedule_variants must be at least 1".to_string());
        }
        for rate in &self.rates_hz {
            if !(rate.is_finite() && *rate > 0.0) {
                return Err(format!("rate_hz must be positive and finite, got {rate}"));
            }
        }
        Ok(())
    }

    /// Total DSP48 estimate of the mesh: `dsp_per_tile * tiles`.
    pub fn dsp_total(&self) -> usize {
        self.dsp_per_tile * self.tiles
    }

    /// The derived geometry, validated. Panics on a combination that
    /// [`SimConfig::validate`] rejects (the message says which field).
    pub fn geometry(&self) -> Geometry {
        if let Err(e) = self.validate() {
            panic!("invalid SimConfig: {e}");
        }
        Geometry::new(self.n, self.tiles)
    }

    /// The deterministic stimulus for this configuration: `n` real samples
    /// with the same keyhole-like shape at every length.
    pub fn samples(&self) -> Vec<f64> {
        sample_spectrum_for(self.n, DEFAULT_SEED)
    }
}

// ---------------------------------------------------------------------------
// Geometry
// ---------------------------------------------------------------------------

/// The shape of one mesh, derived from a [`SimConfig`].
///
/// All the addressing arithmetic of the model lives here, so a second
/// transform length is a different [`Geometry`] and not a second simulator.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Geometry {
    /// Transform length.
    pub n: usize,
    /// log2 of the transform length == number of radix-2 stages.
    pub log2_n: u32,
    /// Radix-2 stages.
    pub stages: usize,
    /// Butterflies per stage (`n / 2`).
    pub bins: usize,
    /// Total butterflies per A-scan (`stages * bins`).
    pub butterflies: usize,
    /// Tiles in the mesh.
    pub tiles: usize,
    /// Side length of the near-square tile grid (`ceil(sqrt(tiles))`).
    pub tile_grid: usize,
    /// Complex words of local sample memory per tile (`n / tiles`).
    pub tile_mem: usize,
}

impl Geometry {
    /// Derive the geometry of an `(n, tiles)` pair. Use [`SimConfig::geometry`]
    /// to get a validated one.
    pub fn new(n: usize, tiles: usize) -> Self {
        let log2_n = n.trailing_zeros();
        let stages = log2_n as usize;
        let bins = n / 2;
        let mut tile_grid = 1;
        while tile_grid * tile_grid < tiles {
            tile_grid += 1;
        }
        Self {
            n,
            log2_n,
            stages,
            bins,
            butterflies: stages * bins,
            tiles,
            tile_grid,
            tile_mem: n / tiles,
        }
    }

    /// The default 2048-point, 16-tile geometry.
    pub const fn default_mesh() -> Self {
        Self {
            n: N,
            log2_n: LOG2_N,
            stages: STAGES,
            bins: BINS,
            butterflies: BUTTERFLIES,
            tiles: TILES,
            tile_grid: TILE_GRID,
            tile_mem: TILE_MEM,
        }
    }

    /// Which tile owns element `e`: contiguous `tile_mem`-word slices of
    /// local memory.
    pub fn tile_of(&self, element: usize) -> usize {
        element / self.tile_mem
    }

    /// Which slot of its tile's local memory holds element `e`.
    pub fn slot_of(&self, element: usize) -> usize {
        element % self.tile_mem
    }

    /// Manhattan neighbours of a tile in the near-square grid. Edges are not
    /// wrapped, and cells beyond `tiles` simply do not exist, so a mesh with a
    /// non-square tile count still gets a sane topology.
    pub fn neighbours(&self, tile: usize) -> Vec<usize> {
        let (row, col) = (tile / self.tile_grid, tile % self.tile_grid);
        let mut n = Vec::with_capacity(4);
        if row > 0 {
            n.push(tile - self.tile_grid);
        }
        if row + 1 < self.tile_grid {
            n.push(tile + self.tile_grid);
        }
        if col > 0 {
            n.push(tile - 1);
        }
        if col + 1 < self.tile_grid {
            n.push(tile + 1);
        }
        n.retain(|&t| t < self.tiles);
        n
    }

    /// Butterflies per placement block: one tile's worth of work.
    pub fn placement_block(&self) -> usize {
        self.tile_mem
    }

    /// Total DSP48 estimate for a mesh with `dsp_per_tile` multipliers per tile.
    pub fn dsp_total(&self, dsp_per_tile: usize) -> usize {
        dsp_per_tile * self.tiles
    }
}

// ---------------------------------------------------------------------------
// Report
// ---------------------------------------------------------------------------

/// One row of the `rates` array: what the mesh does at one A-scan rate.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RateRow {
    /// The A-scan rate this row talks about, in Hz.
    pub rate_hz: f64,
    /// Time budget per A-scan at that rate, in microseconds.
    pub frame_us: f64,
    /// Steady-state clocks per A-scan.
    pub clocks_per_ascan: u64,
    /// Sustained A-scans per second at the modelled clock.
    pub throughput_ascans_per_s: f64,
    /// Clocks from the first sample to the last bin of one isolated A-scan.
    pub latency_clocks: u64,
    /// The same latency in microseconds.
    pub latency_us: f64,
    /// Whether the mesh sustains the rate *and* answers within one frame.
    pub meets_rate: bool,
}

impl RateRow {
    /// Evaluate the mesh against one rate anchor.
    pub fn new(rate_hz: f64, clocks: u64, latency_clocks: u64, clock_hz: f64) -> Self {
        let throughput_ascans_per_s = clock_hz / clocks as f64;
        let latency_us = latency_clocks as f64 / clock_hz * 1.0e6;
        Self {
            rate_hz,
            frame_us: 1.0e6 / rate_hz,
            clocks_per_ascan: clocks,
            throughput_ascans_per_s,
            latency_clocks,
            latency_us,
            meets_rate: throughput_ascans_per_s >= rate_hz && latency_us <= 1.0e6 / rate_hz,
        }
    }

    /// The JSON object the report prints for this row.
    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "rate_hz": self.rate_hz as u64,
            "frame_us": self.frame_us,
            "clocks_per_ascan": self.clocks_per_ascan,
            "throughput_ascans_per_s": self.throughput_ascans_per_s,
            "latency_clocks": self.latency_clocks,
            "latency_us": self.latency_us,
            "meets_rate": self.meets_rate,
        })
    }
}

/// One row of the `rates` array at the default clock (kept for callers that
/// only have the clock count).
pub fn rate_row(rate_hz: f64, clocks: u64, latency_clocks: u64) -> serde_json::Value {
    RateRow::new(rate_hz, clocks, latency_clocks, CLOCK_HZ).to_json()
}

/// The result of [`simulate`]: the whole contract for one [`SimConfig`].
#[derive(Clone, Debug, PartialEq)]
pub struct SimReport {
    /// Transform length the report was produced with.
    pub n: usize,
    /// Butterflies per A-scan: `log2(n) * n / 2` (11 264 by default).
    pub butterflies: usize,
    /// Tiles in the mesh (16 by default).
    pub tiles: usize,
    /// The modelled clock, in Hz.
    pub clock_hz: f64,
    /// Steady-state clocks per A-scan (713 by default).
    pub clocks: u64,
    /// Clocks of one isolated A-scan (715 by default).
    pub latency_clocks: u64,
    /// DSP48 estimate: `dsp_per_tile * tiles` (64 by default).
    pub dsp: usize,
    /// All schedule variants produced bit-identical output.
    pub deterministic: bool,
    /// Largest |mesh − realfft| over the R2C outputs.
    pub max_abs_error: f64,
    /// How many schedule variants were compared.
    pub schedule_variants: usize,
    /// One row per entry of [`SimConfig::rates_hz`].
    pub rates: Vec<RateRow>,
    /// Tasks retired by a tile other than their home tile (baseline run).
    pub stolen: u64,
    /// Fraction of tile-clocks that retired a butterfly (baseline run).
    pub utilisation: f64,
    /// Tile-network traffic of the baseline A-scan: hops, link conflicts,
    /// longest route and per-link load ([`network::analyze`]). **Model counts,
    /// not a NoC measurement.**
    pub network: NetworkStats,
    /// Activity-based power of the baseline A-scan, in relative model units
    /// ([`power::estimate`]). **Never watts.**
    pub power: PowerEstimate,
}

impl SimReport {
    /// The JSON object that `--report` prints.
    ///
    /// The keys are the published ones (`butterflies`, `tiles`, `clocks`,
    /// `latency_clocks`, `dsp`, `deterministic`, `max_abs_error`,
    /// `schedule_variants`, `rates`, `stolen`) plus `n`, `clock_hz` and
    /// `utilisation`, which a parameterised report has to carry, plus the two
    /// model views `network` and `power`.
    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "n": self.n,
            "butterflies": self.butterflies,
            "tiles": self.tiles,
            "clock_hz": self.clock_hz,
            "stolen": self.stolen,
            "clocks": self.clocks,
            "latency_clocks": self.latency_clocks,
            "dsp": self.dsp,
            "utilisation": self.utilisation,
            "deterministic": self.deterministic,
            "max_abs_error": self.max_abs_error,
            "schedule_variants": self.schedule_variants,
            "rates": self
                .rates
                .iter()
                .map(RateRow::to_json)
                .collect::<Vec<serde_json::Value>>(),
            "network": self.network.to_json(),
            "power": self.power.to_json(),
        })
    }

    /// [`SimReport::to_json`] as a compact single-line string.
    pub fn to_json_string(&self) -> String {
        self.to_json().to_string()
    }
}

// ---------------------------------------------------------------------------
// Task graph
// ---------------------------------------------------------------------------

/// One radix-2 butterfly of the FFT.
///
/// `lo` and `hi` are element indices in the (natural-order) output array;
/// the butterfly computes `x[lo] ± w·x[hi]` in place, with
/// `w = exp(-2πi·twiddle / 2^(stage+1))`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Butterfly {
    /// Stage 0..stages (0 = first, operates on the bit-reversed input).
    pub stage: usize,
    /// Element index of the `a` input/output.
    pub lo: usize,
    /// Element index of the `b` input/output (`lo + 2^stage`).
    pub hi: usize,
    /// Twiddle index within the stage.
    pub twiddle: usize,
    /// Tasks that produced `lo` and `hi`; [`NONE`] means "raw input sample".
    pub deps: [u32; 2],
}

/// Bit-reverse an `n`-bit index.
pub fn bit_reverse(mut i: usize, bits: u32) -> usize {
    let mut r = 0usize;
    for _ in 0..bits {
        r = (r << 1) | (i & 1);
        i >>= 1;
    }
    r
}

/// Build the `stages × n/2`-butterfly task graph of one radix-2 DIT FFT.
///
/// Elements are addressed in natural output order; the input is loaded
/// bit-reversed ([`bit_reverse`]), so stage `s` pairs `lo` and `lo + 2^s`
/// inside aligned blocks of size `2^(s+1)`. Each element is written by exactly
/// one butterfly per stage, so `deps` is exact and the graph is a DAG.
pub fn task_graph(geom: &Geometry) -> Vec<Butterfly> {
    let n = geom.n;
    let mut writer = vec![NONE; n];
    let mut tasks = Vec::with_capacity(geom.butterflies);
    for stage in 0..geom.stages {
        let m = 1usize << stage;
        let mut start = 0usize;
        while start < n {
            for twiddle in 0..m {
                let lo = start + twiddle;
                let hi = lo + m;
                let id = tasks.len() as u32;
                let deps = [writer[lo], writer[hi]];
                writer[lo] = id;
                writer[hi] = id;
                tasks.push(Butterfly {
                    stage,
                    lo,
                    hi,
                    twiddle,
                    deps,
                });
            }
            start += 2 * m;
        }
    }
    debug_assert_eq!(tasks.len(), geom.butterflies);
    tasks
}

/// Per-stage twiddle tables: `twiddles[s][j] = exp(-2πi·j / 2^(s+1))`.
///
/// Precomputing them once per stage (not per task) is what makes the result
/// independent of the execution order: every butterfly multiplies by exactly
/// the same `f64` pair whichever tile runs it.
pub fn twiddle_tables(geom: &Geometry) -> Vec<Vec<Complex64>> {
    (0..geom.stages)
        .map(|stage| {
            let m = 1usize << stage;
            (0..m)
                .map(|j| Complex64::from_polar(1.0, -std::f64::consts::PI * j as f64 / m as f64))
                .collect()
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Tile mesh
// ---------------------------------------------------------------------------

/// A butterfly instantiated for one A-scan frame, with its home tile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Task {
    /// Which A-scan this butterfly belongs to.
    pub frame: usize,
    /// FFT stage.
    pub stage: usize,
    /// Element index of the `a` input/output.
    pub lo: usize,
    /// Element index of the `b` input/output.
    pub hi: usize,
    /// Twiddle index within the stage.
    pub twiddle: usize,
    /// Tile whose local queue the task is pushed to when it becomes ready.
    pub home: usize,
    /// Global task ids of the two producers ([`NONE`] = raw sample).
    pub deps: [u32; 2],
}

/// Butterflies per placement block at the default shape: one tile's worth of
/// work (128 = the number of butterflies a tile can hold in local memory).
pub const PLACEMENT_BLOCK: usize = TILE_MEM;

/// Home-tile assignment for a butterfly, i.e. the "tile assignment seed".
///
/// A butterfly of a cross-tile stage writes one output into the tile that owns
/// `lo` and one into the tile that owns `hi`, so either tile is a legal home.
/// Where it is homed is the only placement freedom the model has.
///
/// * `0` - **blocked alternation** (reported baseline): butterflies are dealt
///   in blocks of `geom.tile_mem` alternately to the lower-output and the
///   upper-output tile. The cross-tile stages are balanced over the whole mesh
///   (no tile is structurally overloaded) but *bursty* in time, which is what
///   makes the steal path do real work and puts several stages in flight at
///   once. Intra-tile stages (`lo` and `hi` on the same tile) are data-local.
/// * `1` - **data-local**: always the lower element's tile, i.e. "compute
///   where the data is". Structurally overloaded on the tiles that own the
///   low half of the array at the late stages; stealing recovers most of it.
/// * `2` - data-local on the upper element's tile (the mirror image).
/// * `3` - **scattered**: a fixed hash of `(stage, twiddle)`. Every read
///   crosses the mesh, so it maximizes network traffic - a deliberately bad
///   placement that exercises the scheduler.
///
/// Variants wrap modulo the configured `schedule_variants`. All of them
/// produce byte-identical output ([`simulate`] asserts it); only the timing,
/// the steal count and the cross-tile traffic differ.
pub fn home_tile(
    geom: &Geometry,
    stage: usize,
    lo: usize,
    hi: usize,
    twiddle: usize,
    variants: usize,
    variant: usize,
) -> usize {
    let (t_lo, t_hi) = (geom.tile_of(lo), geom.tile_of(hi));
    match variant % variants.max(1) {
        0 => {
            if (twiddle / geom.placement_block()) % 2 == 0 {
                t_lo
            } else {
                t_hi
            }
        }
        1 => t_lo,
        2 => t_hi,
        _ => (stage.wrapping_mul(2_654_435_761) ^ twiddle.wrapping_mul(40_503)) % geom.tiles,
    }
}

/// Steal-order seed: each tile scans its neighbours in a rotated (and, for odd
/// variants, reversed) order. Different seeds give different steal decisions
/// and hence different schedules — the confluence test rests on that.
fn steal_order(geom: &Geometry, tile: usize, variant: usize) -> Vec<usize> {
    let mut n = geom.neighbours(tile);
    if n.is_empty() {
        return n;
    }
    if variant % 2 == 1 {
        n.reverse();
    }
    let rot = (tile + variant * 3) % n.len();
    n.rotate_left(rot);
    n
}

/// Order in which tiles are given their clock slot within a tick.
fn tile_order(geom: &Geometry, variant: usize) -> Vec<usize> {
    let mut order: Vec<usize> = (0..geom.tiles).collect();
    order.rotate_left((variant * 5) % geom.tiles);
    order
}

/// Everything the simulation counted for one mesh run.
#[derive(Clone, Debug)]
pub struct RunStats {
    /// The shape that was run.
    pub geom: Geometry,
    /// Clocks until the last task of the batch retired. For a single-frame
    /// run this *is* the A-scan latency in clocks.
    pub clocks: u64,
    /// Tasks retired by a tile other than their home tile.
    pub stolen: u64,
    /// Tile-clocks in which a tile had no own work and could not steal.
    pub idle: u64,
    /// Cross-tile input reads (an input living in another tile's memory).
    pub remote_reads: u64,
    /// Butterflies actually executed (== tasks in the graph).
    pub executed: usize,
    /// Largest number of *different* FFT stages retired in the same clock.
    pub max_stage_spread: usize,
    /// Retired butterflies per stage.
    pub per_stage: Vec<usize>,
    /// Issue clock of every task (global id order).
    pub start: Vec<u64>,
    /// Retire clock of every task (global id order).
    pub finish: Vec<u64>,
    /// Tile that actually executed every task (home tile unless stolen).
    pub exec_tile: Vec<usize>,
    /// The task instances that were run.
    pub tasks: Vec<Task>,
    /// Mesh output: one vector of `n/2 + 1` complex bins per frame (the last
    /// one is the real Nyquist bin).
    pub bins: Vec<Vec<Complex64>>,
}

impl RunStats {
    /// Fraction of tile-clocks that retired a butterfly.
    pub fn utilization(&self) -> f64 {
        let slots = self.clocks as f64 * self.geom.tiles as f64;
        if slots == 0.0 {
            0.0
        } else {
            self.executed as f64 / slots
        }
    }

    /// The `n/2` complex bins of frame `frame`, i.e. what a downstream
    /// post-processing step consumes (the real Nyquist bin is dropped).
    pub fn spectrum(&self, frame: usize) -> &[Complex64] {
        &self.bins[frame][..self.geom.bins]
    }

    /// Verify the dependency contract of the recorded schedule: every task
    /// must have been issued *strictly after* both of its producers retired,
    /// and no task may run twice. Returns the first violation as a string.
    pub fn check_dependencies(&self) -> Result<(), String> {
        let mut seen = vec![false; self.tasks.len()];
        for (id, task) in self.tasks.iter().enumerate() {
            let id = id as u32;
            if self.start[id as usize] > self.finish[id as usize] {
                return Err(format!("task {id} started after it finished"));
            }
            if seen[id as usize] {
                return Err(format!("task {id} executed twice"));
            }
            seen[id as usize] = true;
            for dep in task.deps {
                if dep == NONE {
                    continue;
                }
                if self.start[id as usize] <= self.finish[dep as usize] {
                    return Err(format!(
                        "task {id} (stage {}) issued at clock {} but producer {dep} \
                         retired at clock {}",
                        task.stage, self.start[id as usize], self.finish[dep as usize]
                    ));
                }
            }
        }
        Ok(())
    }

    /// Work stealing is neighbour-only: every task runs on its home tile or on
    /// a tile adjacent to it in the grid. No remote "any tile" pool.
    pub fn check_steal_locality(&self) -> Result<(), String> {
        for (id, task) in self.tasks.iter().enumerate() {
            let ran_on = self.exec_tile[id];
            if ran_on == task.home {
                continue;
            }
            if !self.geom.neighbours(task.home).contains(&ran_on) {
                return Err(format!(
                    "task {id} homed on tile {} ran on non-neighbour tile {ran_on}",
                    task.home
                ));
            }
        }
        Ok(())
    }

    /// A tile retires at most one butterfly per clock (4 DSP48 per tile).
    pub fn check_tile_serialisation(&self) -> Result<(), String> {
        let mut per_tick = std::collections::HashMap::new();
        for (id, _task) in self.tasks.iter().enumerate() {
            let key = (self.exec_tile[id], self.finish[id]);
            *per_tick.entry(key).or_insert(0usize) += 1;
        }
        for ((tile, clock), count) in per_tick {
            if count > 1 {
                return Err(format!(
                    "tile {tile} retired {count} tasks in clock {clock}"
                ));
            }
        }
        Ok(())
    }
}

/// The mesh itself: `tiles` tiles, each with a local queue and local memory.
///
/// There is deliberately no scheduler object here. `TileMesh::tick` only
/// advances the clock; every tile makes its own decision in
/// `TileMesh::step`.
pub struct TileMesh {
    geom: Geometry,
    tasks: Vec<Task>,
    succ: Vec<u32>,
    succ_off: Vec<u32>,
    remaining: Vec<u32>,
    queues: Vec<VecDeque<u32>>,
    /// Local sample memory: `[frame][tile][slot]`.
    mem: Vec<Vec<Vec<Complex64>>>,
    twiddles: Vec<Vec<Complex64>>,
    tile_order: Vec<usize>,
    nbr_order: Vec<Vec<usize>>,
    start: Vec<u64>,
    finish: Vec<u64>,
    exec_tile: Vec<usize>,
    stolen: u64,
    idle: u64,
    remote_reads: u64,
    max_stage_spread: usize,
    per_stage: Vec<usize>,
}

impl TileMesh {
    /// Instantiate the mesh for `frames` A-scans (all samples available at
    /// clock 0) under tile-assignment / steal-order seed `variant`.
    pub fn new(config: &SimConfig, frames: &[Vec<f64>], variant: usize) -> Self {
        let geom = config.geometry();
        assert!(
            frames.iter().all(|f| f.len() == geom.n),
            "every frame must hold {} real samples",
            geom.n
        );
        let template = task_graph(&geom);
        let ntasks = template.len() * frames.len();

        // Successor lists in CSR form.
        let mut remaining = vec![0u32; ntasks];
        let mut tasks = Vec::with_capacity(ntasks);
        let mut mem = Vec::with_capacity(frames.len());
        for (f, samples) in frames.iter().enumerate() {
            let base = f * template.len();
            for b in &template {
                let id = tasks.len() as u32;
                let deps = [
                    if b.deps[0] == NONE {
                        NONE
                    } else {
                        b.deps[0] + base as u32
                    },
                    if b.deps[1] == NONE {
                        NONE
                    } else {
                        b.deps[1] + base as u32
                    },
                ];
                for d in deps {
                    if d != NONE {
                        remaining[id as usize] += 1;
                    }
                }
                tasks.push(Task {
                    frame: f,
                    stage: b.stage,
                    lo: b.lo,
                    hi: b.hi,
                    twiddle: b.twiddle,
                    home: home_tile(
                        &geom,
                        b.stage,
                        b.lo,
                        b.hi,
                        b.twiddle,
                        config.schedule_variants,
                        variant,
                    ),
                    deps,
                });
            }
            // Local memory, loaded bit-reversed so that stage 0 reads samples.
            let mut tile_mem = vec![vec![Complex64::new(0.0, 0.0); geom.tile_mem]; geom.tiles];
            for e in 0..geom.n {
                let v = samples[bit_reverse(e, geom.log2_n)];
                tile_mem[geom.tile_of(e)][geom.slot_of(e)] = Complex64::new(v, 0.0);
            }
            mem.push(tile_mem);
        }
        // Successor CSR: succ_off[d]..succ_off[d+1] lists the tasks that wait
        // on producer d. This is the only "global" structure in the model and
        // it is static data, not a scheduler.
        let mut succ_off = vec![0u32; ntasks + 1];
        for t in &tasks {
            for d in t.deps {
                if d != NONE {
                    succ_off[d as usize + 1] += 1;
                }
            }
        }
        for i in 0..ntasks {
            succ_off[i + 1] += succ_off[i];
        }
        let mut succ = vec![NONE; succ_off[ntasks] as usize];
        let mut fill = succ_off.clone();
        for (id, t) in tasks.iter().enumerate() {
            for d in t.deps {
                if d != NONE {
                    succ[fill[d as usize] as usize] = id as u32;
                    fill[d as usize] += 1;
                }
            }
        }

        // Every task with no producer is ready at clock 0.
        let mut queues: Vec<VecDeque<u32>> = (0..geom.tiles).map(|_| VecDeque::new()).collect();
        for (id, t) in tasks.iter().enumerate() {
            if remaining[id] == 0 {
                queues[t.home].push_back(id as u32);
            }
        }

        Self {
            geom,
            tasks,
            succ,
            succ_off,
            remaining,
            queues,
            mem,
            twiddles: twiddle_tables(&geom),
            tile_order: tile_order(&geom, variant),
            nbr_order: (0..geom.tiles)
                .map(|t| steal_order(&geom, t, variant))
                .collect(),
            start: vec![0; ntasks],
            finish: vec![0; ntasks],
            exec_tile: vec![usize::MAX; ntasks],
            stolen: 0,
            idle: 0,
            remote_reads: 0,
            max_stage_spread: 0,
            per_stage: vec![0; geom.stages],
        }
    }

    /// One tile's decision for this clock: own ready work, else steal, else
    /// park. This is the whole scheduling policy — there is no global view.
    /// Returns the stage that was retired, if any.
    fn step(&mut self, tile: usize, clock: u64, newly_ready: &mut Vec<u32>) -> Option<usize> {
        if let Some(id) = self.queues[tile].pop_front() {
            return Some(self.execute(tile, id, clock, newly_ready));
        }
        let n = self.nbr_order[tile].len();
        for i in 0..n {
            let victim = self.nbr_order[tile][i];
            // "Spare capacity": the victim keeps one task for itself.
            if self.queues[victim].len() > 1 {
                if let Some(id) = self.queues[victim].pop_back() {
                    self.stolen += 1;
                    return Some(self.execute(tile, id, clock, newly_ready));
                }
            }
        }
        self.idle += 1;
        None
    }

    /// Retire one butterfly on `tile`. Outputs are visible to dependants only
    /// from the *next* clock (a butterfly takes one clock).
    fn execute(&mut self, tile: usize, id: u32, clock: u64, newly_ready: &mut Vec<u32>) -> usize {
        let task = self.tasks[id as usize];
        let w = self.twiddles[task.stage][task.twiddle];
        let (t_lo, s_lo) = (self.geom.tile_of(task.lo), self.geom.slot_of(task.lo));
        let (t_hi, s_hi) = (self.geom.tile_of(task.hi), self.geom.slot_of(task.hi));
        if t_lo != tile {
            self.remote_reads += 1;
        }
        if t_hi != tile {
            self.remote_reads += 1;
        }
        let frame = &mut self.mem[task.frame];
        let a = frame[t_lo][s_lo];
        let b = frame[t_hi][s_hi];
        frame[t_lo][s_lo] = a + w * b;
        frame[t_hi][s_hi] = a - w * b;

        self.start[id as usize] = clock;
        self.finish[id as usize] = clock;
        self.exec_tile[id as usize] = tile;
        self.per_stage[task.stage] += 1;
        let (lo, hi) = (self.succ_off[id as usize], self.succ_off[id as usize + 1]);
        for s in &self.succ[lo as usize..hi as usize] {
            let r = &mut self.remaining[*s as usize];
            *r -= 1;
            if *r == 0 {
                newly_ready.push(*s);
            }
        }
        task.stage
    }

    /// Advance the mesh by one clock. Returns how many tiles retired work and
    /// the bitmask of FFT stages that were active in this clock.
    fn tick(&mut self, clock: u64, newly_ready: &mut Vec<u32>) -> (usize, u64) {
        newly_ready.clear();
        let mut mask = 0u64;
        let mut retired = 0usize;
        let order = std::mem::take(&mut self.tile_order);
        for tile in &order {
            if let Some(stage) = self.step(*tile, clock, newly_ready) {
                retired += 1;
                mask |= 1u64 << stage;
            }
        }
        self.tile_order = order;
        // Newly ready tasks enter their *home* tile's queue at the clock edge.
        for id in newly_ready.iter() {
            let home = self.tasks[*id as usize].home;
            self.queues[home].push_back(*id);
        }
        (retired, mask)
    }

    /// Run to completion and return everything that was counted.
    pub fn run(mut self) -> RunStats {
        let total = self.tasks.len();
        let mut newly_ready: Vec<u32> = Vec::with_capacity(64);
        let mut clock = 0u64;
        let mut done = 0usize;
        while done < total {
            let (retired, mask) = self.tick(clock, &mut newly_ready);
            self.max_stage_spread = self.max_stage_spread.max(mask.count_ones() as usize);
            done += retired;
            clock += 1;
        }
        let bins = self
            .mem
            .iter()
            .map(|frame_mem| {
                (0..=self.geom.bins)
                    .map(|e| frame_mem[self.geom.tile_of(e)][self.geom.slot_of(e)])
                    .collect::<Vec<Complex64>>()
            })
            .collect();
        RunStats {
            geom: self.geom,
            clocks: clock,
            stolen: self.stolen,
            idle: self.idle,
            remote_reads: self.remote_reads,
            executed: done,
            max_stage_spread: self.max_stage_spread,
            per_stage: self.per_stage.clone(),
            start: self.start,
            finish: self.finish,
            exec_tile: self.exec_tile,
            tasks: self.tasks,
            bins,
        }
    }
}

/// Simulate `frames` A-scans on the configured mesh under schedule seed
/// `variant`, and return the full schedule record.
pub fn run_mesh(config: &SimConfig, frames: &[Vec<f64>], variant: usize) -> RunStats {
    TileMesh::new(config, frames, variant).run()
}

/// [`run_mesh`] on the default mesh (a convenience for the published shape).
pub fn simulate_frames(frames: &[Vec<f64>], variant: usize) -> RunStats {
    run_mesh(&SimConfig::default(), frames, variant)
}

// ---------------------------------------------------------------------------
// Stimulus and golden
// ---------------------------------------------------------------------------

/// Deterministic synthetic OCT-like spectrum (`n` real samples, peak |x| = 1).
///
/// A keyhole-like cosine, a weaker second interface and a low-frequency term,
/// Hann-windowed and with a little LCG noise — the same shape `crates/core`'s
/// tests use. The generator is a fixed LCG, so the samples (and therefore every
/// reported number) are reproducible. The components sit at the same *relative*
/// frequencies at every length (bin 300, 700 and 45 at `n = 2048`).
pub fn sample_spectrum_for(n: usize, seed: u64) -> Vec<f64> {
    assert!(n >= 8, "the stimulus needs at least 8 samples, got {n}");
    let mut state = seed ^ 0x9E37_79B9_7F4A_7C15;
    let mut lcg = move || {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        ((state >> 11) as f64 / (1u64 << 53) as f64) * 2.0 - 1.0
    };
    let two_pi = std::f64::consts::TAU;
    // Bin numbers, scaled from the 2048-point reference shape (exactly 1.0 for
    // the default length, so the published numbers are untouched).
    let scale = n as f64 / N as f64;
    let (keyhole, interface, low) = (300.0 * scale, 700.0 * scale, 45.0 * scale);
    let mut out = vec![0.0f64; n];
    for i in 0..n {
        let t = i as f64 / n as f64;
        let hann = 0.5 * (1.0 - (two_pi * i as f64 / n as f64).cos());
        let v = (two_pi * keyhole * t).cos()
            + 0.45 * (two_pi * interface * t).cos()
            + 0.25 * (two_pi * low * t).cos()
            + 0.02 * lcg();
        out[i] = v * hann;
    }
    let peak = out.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    for v in &mut out {
        *v /= peak;
    }
    out
}

/// [`sample_spectrum_for`] at the default 2048 points.
pub fn sample_spectrum(seed: u64) -> Vec<f64> {
    sample_spectrum_for(N, seed)
}

/// `realfft` R2C golden for the same samples: `n/2 + 1` complex bins
/// (`n/2` complex bins plus the real Nyquist bin).
pub fn golden_r2c(samples: &[f64]) -> Vec<Complex64> {
    let n = samples.len();
    assert!(
        n >= 2 && n.is_power_of_two(),
        "golden needs a power-of-two input, got {n}"
    );
    let mut planner = RealFftPlanner::<f64>::new();
    let plan: std::sync::Arc<dyn RealToComplex<f64>> = planner.plan_fft_forward(n);
    let mut input = samples.to_vec();
    let mut output = vec![Complex64::new(0.0, 0.0); plan.complex_len()];
    plan.process(&mut input, &mut output)
        .expect("realfft R2C on a power-of-two input");
    output
}

/// Largest absolute difference between two complex spectra.
///
/// Spectra of different lengths are never "close": the result is `inf`, so a
/// caller cannot accidentally pass a truncated spectrum.
pub fn max_abs_error(a: &[Complex64], b: &[Complex64]) -> f64 {
    if a.len() != b.len() {
        return f64::INFINITY;
    }
    a.iter()
        .zip(b.iter())
        .map(|(x, y)| (x - y).norm())
        .fold(0.0f64, f64::max)
}

/// Bit-for-bit equality of two complex spectra (the confluence check).
pub fn bit_identical(a: &[Complex64], b: &[Complex64]) -> bool {
    a.len() == b.len()
        && a.iter()
            .zip(b.iter())
            .all(|(x, y)| x.re.to_bits() == y.re.to_bits() && x.im.to_bits() == y.im.to_bits())
}

// ---------------------------------------------------------------------------
// Simulation entry points
// ---------------------------------------------------------------------------

/// Run the whole contract for `config` and return the report.
///
/// * `clocks` is the **steady-state** cost: a batch of [`STEADY_STATE_FRAMES`]
///   A-scans is run back-to-back and the makespan is divided by the batch size.
/// * `latency_clocks` is measured on a **single isolated A-scan** (first
///   sample available at clock 0 → last bin written).
/// * `deterministic` compares all `config.schedule_variants` schedules
///   bit-for-bit (confluence: the answer must not depend on the schedule).
/// * `max_abs_error` is the largest distance from `realfft`'s R2C golden of
///   the same samples, which must stay inside [`MAX_ABS_ERROR`].
///
/// Panics if [`SimConfig::validate`] rejects the configuration.
pub fn simulate(config: &SimConfig) -> SimReport {
    let geom = config.geometry();
    let samples = config.samples();
    let golden = golden_r2c(&samples);

    // Latency: one A-scan alone on the mesh.
    let single = run_mesh(config, std::slice::from_ref(&samples), BASELINE_VARIANT);
    let latency_clocks = single.clocks;

    // Throughput: STEADY_STATE_FRAMES A-scans back-to-back.
    let batch: Vec<Vec<f64>> = (0..STEADY_STATE_FRAMES).map(|_| samples.clone()).collect();
    let steady = run_mesh(config, &batch, BASELINE_VARIANT);
    let clocks = (steady.clocks as f64 / STEADY_STATE_FRAMES as f64).ceil() as u64;

    // Confluence: the same FFT under different tile/steal seeds.
    let variants: Vec<RunStats> = (0..config.schedule_variants)
        .map(|v| run_mesh(config, std::slice::from_ref(&samples), v))
        .collect();
    let deterministic = variants
        .iter()
        .all(|r| bit_identical(&r.bins[0], &single.bins[0]));

    SimReport {
        n: geom.n,
        butterflies: geom.butterflies,
        tiles: geom.tiles,
        clock_hz: config.clock_hz,
        clocks,
        latency_clocks,
        dsp: config.dsp_total(),
        deterministic,
        max_abs_error: max_abs_error(&single.bins[0], &golden),
        schedule_variants: config.schedule_variants,
        rates: config
            .rates_hz
            .iter()
            .map(|&r| RateRow::new(r, clocks, latency_clocks, config.clock_hz))
            .collect(),
        stolen: single.stolen,
        utilisation: single.utilization(),
        network: network::analyze(&geom, &single),
        power: power::estimate(&geom, &single),
    }
}

/// The tile-network traffic of one mesh run ([`network::analyze`] on the run's
/// own geometry): hops, per-clock link conflicts, longest route, busy clocks
/// and per-link load. **A traffic model, not a NoC measurement.**
pub fn network_stats(stats: &RunStats) -> NetworkStats {
    network::analyze(&stats.geom, stats)
}

/// The activity-based power estimate of one mesh run
/// ([`power::estimate`] on the run's own geometry), in **relative model
/// units — not watts**.
pub fn power_estimate(stats: &RunStats) -> PowerEstimate {
    power::estimate(&stats.geom, stats)
}

/// Design-space sweep of the mesh FFT: 4/8/16/32 tiles × 250/300/330/400/500
/// MHz at n = 2048, each row carrying the steady-state clocks, the isolated
/// A-scan latency in clocks and µs, the utilisation, the exact DSP/BRAM
/// counts, the calibrated LUT/FF estimates, the throughput in A-scans/s, and
/// whether the point meets the 250 kHz preset. One mesh run per row — a
/// design-space report, not silicon and not timing closure.
pub fn sweep_json() -> serde_json::Value {
    let base = SimConfig::default().with_rate_hz(RATE_PRESET_HZ);
    let mut rows = Vec::new();
    for &tiles in &[4usize, 8, 16, 32] {
        for &mhz in &[250.0f64, 300.0, 330.0, 400.0, 500.0] {
            let c = base.clone().with_tiles(tiles).with_clock_hz(mhz * 1e6);
            let r = simulate(&c);
            let a = area::estimate(&c);
            let thr = c.clock_hz / r.clocks as f64;
            rows.push(serde_json::json!({
                "tiles": tiles,
                "clock_mhz": mhz,
                "clocks": r.clocks,
                "latency_clocks": r.latency_clocks,
                "latency_us": r.latency_clocks as f64 / c.clock_hz * 1e6,
                "utilisation": r.utilisation,
                "dsp": a.dsp,
                "bram36": a.bram36,
                "lut": a.lut,
                "ff": a.ff,
                "throughput_ascans_per_s": thr,
                "meets_250khz": thr >= RATE_PRESET_HZ,
            }));
        }
    }
    serde_json::json!({
        "model": "mesh FFT design-space sweep on simulated A-scans — not silicon, not synthesis, not timing closure",
        "n": base.n,
        "rate_hz": RATE_PRESET_HZ,
        "rows": rows,
    })
}

/// The `n/2` complex bins of one A-scan (1024 bins for the default 2048-point
/// transform), for a downstream post-processing step.
///
/// The mesh produces `n/2 + 1` R2C outputs; the last one is the real Nyquist
/// bin, which carries no phase and no depth information, so this adapter drops
/// it. Use [`run_mesh`] and [`RunStats::bins`] if you need it.
///
/// Panics if `samples` does not hold exactly [`SimConfig::n`] samples.
pub fn simulate_spectrum(config: &SimConfig, samples: &[f64]) -> Vec<Complex64> {
    let geom = config.geometry();
    assert_eq!(
        samples.len(),
        geom.n,
        "simulate_spectrum needs exactly {} real samples, got {}",
        geom.n,
        samples.len()
    );
    let frames: Vec<Vec<f64>> = vec![samples.to_vec()];
    run_mesh(config, &frames, BASELINE_VARIANT)
        .spectrum(0)
        .to_vec()
}

/// Run the whole contract on the default mesh and return the report as a JSON
/// object (what `--report` prints).
pub fn report() -> serde_json::Value {
    simulate(&SimConfig::default()).to_json()
}

/// [`report`] as a compact single-line string (what `--report` prints).
pub fn report_string() -> String {
    report().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn samples() -> Vec<f64> {
        sample_spectrum(DEFAULT_SEED)
    }

    fn default_report() -> SimReport {
        simulate(&SimConfig::default())
    }

    // ---- configuration ----------------------------------------------------

    /// The defaults *are* the published contract: 2048 points, 16 tiles,
    /// 250 MHz, 250 kHz + 312 kHz, 4 DSP48 per tile, 4 schedule variants.
    #[test]
    fn default_config_is_the_published_shape() {
        let c = SimConfig::default();
        assert_eq!(c.n, N);
        assert_eq!(c.tiles, TILES);
        assert_eq!(c.clock_hz, CLOCK_HZ);
        assert_eq!(c.rates_hz, vec![250_000.0, 312_000.0]);
        assert_eq!(c.dsp_per_tile, DSP_PER_TILE);
        assert_eq!(c.schedule_variants, SCHEDULE_VARIANTS);
        assert_eq!(c.dsp_total(), DSP_TOTAL);
        c.validate().expect("the default config must be valid");
        let geom = c.geometry();
        assert_eq!(geom, Geometry::default_mesh());
        assert_eq!(geom.butterflies, BUTTERFLIES);
        assert_eq!(geom.stages, STAGES);
        assert_eq!(geom.bins, BINS);
        assert_eq!(geom.tile_mem, TILE_MEM);
        assert_eq!(geom.tile_grid * geom.tile_grid, geom.tiles);
    }

    /// Shapes the model cannot build are refused with a reason, not a panic in
    /// the middle of a run.
    #[test]
    fn invalid_configs_are_rejected() {
        assert!(SimConfig::default().validate().is_ok());
        assert!(SimConfig {
            n: 2047,
            ..Default::default()
        }
        .validate()
        .is_err());
        assert!(SimConfig {
            n: 2,
            ..Default::default()
        }
        .validate()
        .is_err());
        assert!(SimConfig {
            tiles: 0,
            ..Default::default()
        }
        .validate()
        .is_err());
        // 2048 / 12 is not an integer: no equal slice of local memory.
        assert!(SimConfig {
            tiles: 12,
            ..Default::default()
        }
        .validate()
        .is_err());
        assert!(SimConfig {
            clock_hz: 0.0,
            ..Default::default()
        }
        .validate()
        .is_err());
        assert!(SimConfig {
            clock_hz: f64::NAN,
            ..Default::default()
        }
        .validate()
        .is_err());
        assert!(SimConfig {
            dsp_per_tile: 0,
            ..Default::default()
        }
        .validate()
        .is_err());
        assert!(SimConfig {
            schedule_variants: 0,
            ..Default::default()
        }
        .validate()
        .is_err());
        assert!(SimConfig {
            rates_hz: vec![-1.0],
            ..Default::default()
        }
        .validate()
        .is_err());
        // Every legal power-of-two / divisor pair is accepted.
        for (n, tiles) in [
            (2048usize, 16usize),
            (1024, 8),
            (4096, 32),
            (512, 4),
            (256, 1),
        ] {
            let c = SimConfig {
                n,
                tiles,
                ..Default::default()
            };
            c.validate()
                .unwrap_or_else(|e| panic!("{n}/{tiles} rejected: {e}"));
            let geom = c.geometry();
            assert_eq!(geom.n, n);
            assert_eq!(geom.tiles, tiles);
            assert_eq!(geom.tile_mem * geom.tiles, n);
            assert_eq!(geom.stages, n.trailing_zeros() as usize);
            assert_eq!(geom.butterflies, geom.stages * geom.bins);
        }
    }

    /// The builder helpers produce the same configuration as a struct literal.
    #[test]
    fn builder_helpers_agree_with_the_struct_literal() {
        let built = SimConfig::default()
            .with_n(1024)
            .with_tiles(8)
            .with_clock_hz(125.0e6)
            .with_rate_hz(500_000.0);
        assert_eq!(
            built,
            SimConfig {
                n: 1024,
                tiles: 8,
                clock_hz: 125.0e6,
                rates_hz: vec![500_000.0],
                ..Default::default()
            }
        );
        let r = simulate(&built);
        assert_eq!((r.n, r.tiles, r.clock_hz), (1024, 8, 125.0e6));
        assert_eq!(r.rates.len(), 1);
        assert_eq!(r.rates[0].rate_hz, 500_000.0);
        assert_eq!(r.to_json()["rates"][0]["rate_hz"], 500_000);
    }

    /// A non-square tile count still gets a sane topology: no neighbour
    /// outside the mesh, and every tile keeps its Manhattan neighbours.
    #[test]
    fn non_square_mesh_topology_stays_inside_the_mesh() {
        let geom = Geometry::new(1024, 8);
        assert_eq!(geom.tile_grid, 3);
        for tile in 0..geom.tiles {
            for nb in geom.neighbours(tile) {
                assert!(nb < geom.tiles, "tile {tile} lists {nb} outside the mesh");
                assert_ne!(nb, tile);
                assert!(
                    geom.neighbours(nb).contains(&tile),
                    "neighbourhood of {tile} and {nb} is not symmetric"
                );
            }
        }
        assert_eq!(Geometry::default_mesh().neighbours(0), vec![4, 1]);
        assert_eq!(Geometry::default_mesh().neighbours(5), vec![1, 9, 4, 6]);
    }

    // ---- default report ---------------------------------------------------

    /// The published report, produced through the parameterised API, still
    /// carries the same numbers and the same keys.
    #[test]
    fn default_report_matches_the_published_contract() {
        let r = default_report();
        assert_eq!(r.n, 2048);
        assert_eq!(r.butterflies, 11_264);
        assert_eq!(r.tiles, 16);
        assert_eq!(r.dsp, 64);
        assert_eq!(r.clocks, 713);
        assert_eq!(r.latency_clocks, 715);
        assert_eq!(r.schedule_variants, 4);
        assert!(r.deterministic, "schedule variants disagree");
        assert!(
            r.max_abs_error <= MAX_ABS_ERROR,
            "max_abs_error {}",
            r.max_abs_error
        );
        assert!(r.stolen > 0, "no work stealing in the baseline schedule");
        assert!(
            r.utilisation > 0.9 && r.utilisation <= 1.0,
            "utilisation {}",
            r.utilisation
        );
        assert_eq!(r.clock_hz, CLOCK_HZ);
        let rates: Vec<f64> = r.rates.iter().map(|row| row.rate_hz).collect();
        assert_eq!(rates, vec![250_000.0, 312_000.0]);
        for row in &r.rates {
            assert!(row.meets_rate, "{} Hz not met", row.rate_hz);
            assert_eq!(row.clocks_per_ascan, r.clocks);
            assert_eq!(row.latency_clocks, r.latency_clocks);
        }
    }

    /// `--report` prints one JSON object with the published keys and values.
    #[test]
    fn report_json_has_the_published_keys_and_values() {
        let a = report();
        let b = report();
        assert_eq!(a, b, "report is not reproducible");
        for key in [
            "butterflies",
            "tiles",
            "clocks",
            "latency_clocks",
            "dsp",
            "deterministic",
            "max_abs_error",
            "schedule_variants",
            "rates",
            "stolen",
            "utilisation",
            "n",
            "clock_hz",
            "network",
            "power",
        ] {
            assert!(a.get(key).is_some(), "report missing {key}");
        }
        assert_eq!(a["butterflies"], BUTTERFLIES);
        assert_eq!(a["tiles"], TILES);
        assert_eq!(a["clocks"], 713);
        assert_eq!(a["latency_clocks"], 715);
        assert_eq!(a["dsp"], DSP_TOTAL);
        assert_eq!(a["deterministic"], true);
        assert!(a["max_abs_error"].as_f64().unwrap() <= MAX_ABS_ERROR);
        assert_eq!(a["schedule_variants"].as_u64().unwrap(), 4);
        let rates = a["rates"].as_array().unwrap();
        assert_eq!(rates.len(), 2);
        let mut anchors: Vec<f64> = rates
            .iter()
            .map(|r| r["rate_hz"].as_f64().unwrap())
            .collect();
        anchors.sort_by(|x, y| x.partial_cmp(y).unwrap());
        assert_eq!(anchors, vec![250_000.0, 312_000.0]);
        for row in rates {
            let rate = row["rate_hz"].as_f64().unwrap();
            assert!(row["throughput_ascans_per_s"].as_f64().unwrap() >= rate);
            assert!(row["latency_us"].as_f64().unwrap() <= 1.0e6 / rate);
        }
        // The typed report and the JSON view agree.
        let typed = default_report().to_json();
        assert_eq!(typed, a);
    }

    // ---- non-default configuration ---------------------------------------

    /// A shorter transform on a narrower mesh runs the same contract: the graph
    /// is rebuilt from `n`, the clocks are recounted, the golden still agrees
    /// and the schedule is still irrelevant.
    #[test]
    fn non_default_n_and_tiles_run_the_same_contract() {
        let config = SimConfig {
            n: 1024,
            tiles: 8,
            ..Default::default()
        };
        let r = simulate(&config);
        assert_eq!(r.n, 1024);
        assert_eq!(r.butterflies, 10 * 512);
        assert_eq!(r.tiles, 8);
        assert_eq!(r.dsp, 4 * 8);
        assert!(r.deterministic, "1024/8 schedule variants disagree");
        assert!(
            r.max_abs_error <= MAX_ABS_ERROR,
            "max_abs_error {}",
            r.max_abs_error
        );
        // Resource floor: 5120 butterflies / 8 tiles = 640 clocks.
        assert!(
            r.clocks >= 640,
            "clocks {} below the resource floor",
            r.clocks
        );
        assert!(
            r.latency_clocks >= r.clocks,
            "a lone A-scan cannot beat the steady state"
        );
        assert!(r.utilisation > 0.0 && r.utilisation <= 1.0);
        assert_eq!(r.rates.len(), 2);
        // Fewer butterflies on fewer tiles than the default, so it is cheaper.
        let d = default_report();
        assert!(r.butterflies < d.butterflies);
        assert!(r.clocks < d.clocks);
    }

    /// The same transform on a different number of tiles changes the timing and
    /// the resource estimate but never the answer.
    #[test]
    fn tile_count_changes_timing_not_the_answer() {
        let base = SimConfig::default();
        let wide = SimConfig {
            tiles: 32,
            ..Default::default()
        };
        let narrow = SimConfig {
            tiles: 4,
            ..Default::default()
        };
        let (rb, rw, rn) = (simulate(&base), simulate(&wide), simulate(&narrow));
        assert_eq!(rb.butterflies, rw.butterflies);
        assert_eq!(rb.butterflies, rn.butterflies);
        assert_eq!(rw.dsp, 128);
        assert_eq!(rn.dsp, 16);
        assert!(rw.deterministic && rn.deterministic);
        assert!(
            rn.clocks > rb.clocks && rb.clocks >= rw.clocks,
            "clocks narrow {} base {} wide {}",
            rn.clocks,
            rb.clocks,
            rw.clocks
        );
        let s = base.samples();
        let spectra = [rb, rw, rn].map(|r| {
            // Same answer through the public API, whatever the tile count.
            let cfg = SimConfig {
                tiles: r.tiles,
                ..Default::default()
            };
            simulate_spectrum(&cfg, &s)
        });
        assert!(bit_identical(&spectra[0], &spectra[1]));
        assert!(bit_identical(&spectra[0], &spectra[2]));
    }

    /// The clock and the rate anchors are configuration, not constants.
    #[test]
    fn clock_and_rates_are_configuration() {
        let config = SimConfig {
            clock_hz: 500.0e6,
            rates_hz: vec![500_000.0],
            ..Default::default()
        };
        let r = simulate(&config);
        assert_eq!(r.clock_hz, 500.0e6);
        assert_eq!(r.rates.len(), 1);
        let row = r.rates[0];
        assert_eq!(row.rate_hz, 500_000.0);
        // Same 713 clocks, twice the clock: the throughput doubles.
        assert!((row.throughput_ascans_per_s - 500.0e6 / 713.0).abs() < 1e-6);
        assert!(row.meets_rate);
        assert!(row.latency_us <= 1.0e6 / 500_000.0);
        // ... and the JSON row carries the rate_hz that was asked for.
        let json = r.to_json();
        assert_eq!(json["rates"][0]["rate_hz"], 500_000);
    }

    // ---- tile network and power ------------------------------------------

    /// The report carries both model views, and they are the ones the
    /// `network`/`power` modules compute for the *same* baseline A-scan.
    #[test]
    fn report_carries_the_network_and_power_views() {
        let r = default_report();
        let json = r.to_json();
        let net = &json["network"];
        let pwr = &json["power"];
        for key in [
            "hops",
            "conflicts",
            "max_hops",
            "network_clocks",
            "link_load",
            "links",
        ] {
            assert!(net.get(key).is_some(), "network view missing {key}");
        }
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
            assert!(pwr.get(key).is_some(), "power view missing {key}");
        }
        // Hops are counted on the 4x4 mesh, and the longest route is inside
        // the mesh diameter.
        assert!(net["hops"].as_u64().unwrap() > 0);
        assert!(net["max_hops"].as_u64().unwrap() <= 6);
        assert_eq!(net["links"].as_u64().unwrap(), 48);
        assert_eq!(net["link_load"].as_array().unwrap().len(), 48);
        // Power counts are the task counts of one A-scan.
        assert_eq!(
            pwr["dsp_multiplies"].as_u64().unwrap(),
            4 * BUTTERFLIES as u64
        );
        assert_eq!(pwr["bram_reads"].as_u64().unwrap(), 2 * BUTTERFLIES as u64);
        assert_eq!(pwr["bram_writes"].as_u64().unwrap(), 2 * BUTTERFLIES as u64);
        assert_eq!(
            pwr["network_hops"].as_u64().unwrap(),
            net["hops"].as_u64().unwrap()
        );
        assert!(pwr["total_units"].as_f64().unwrap() > 0.0);
        // ... and both views say what they are.
        assert!(net["units"].as_str().unwrap().contains("not silicon"));
        assert!(pwr["units"].as_str().unwrap().contains("not watts"));
    }

    /// The public wrappers take a `RunStats` and use its own geometry, so a
    /// caller of `run_mesh` needs no `SimConfig` to get the two views.
    #[test]
    fn network_and_power_wrappers_read_the_run_geometry() {
        let config = SimConfig::default();
        let s = samples();
        let run = run_mesh(&config, std::slice::from_ref(&s), BASELINE_VARIANT);
        let net = network_stats(&run);
        let pwr = power_estimate(&run);
        assert_eq!(net, network::analyze(&config.geometry(), &run));
        assert_eq!(pwr, power::estimate(&config.geometry(), &run));
        assert_eq!(net.link_load.len(), network::link_count(&run.geom));
        assert_eq!(net.hops, pwr.network_hops);
        assert_eq!(pwr.idle_tile_clocks, run.idle);
        assert_eq!(pwr.dsp_multiplies, 4 * run.executed as u64);
        // A non-default mesh goes through the same wrappers unchanged.
        let small = SimConfig {
            n: 1024,
            tiles: 8,
            ..Default::default()
        };
        let s2 = small.samples();
        let run2 = run_mesh(&small, std::slice::from_ref(&s2), BASELINE_VARIANT);
        assert_eq!(network_stats(&run2), network::analyze(&run2.geom, &run2));
        assert!(network_stats(&run2).hops > 0);
        assert_eq!(
            power_estimate(&run2).dsp_multiplies,
            4 * run2.executed as u64
        );
    }

    /// Adding the two views changed no number that was already published: the
    /// clocks, the golden agreement and the schedule-independence are the same,
    /// and the two views are themselves reproducible.
    #[test]
    fn network_and_power_do_not_disturb_determinism() {
        let a = default_report();
        let b = default_report();
        assert_eq!(a, b, "the report is no longer reproducible");
        assert_eq!(a.clocks, 713);
        assert_eq!(a.latency_clocks, 715);
        assert!(a.deterministic, "schedule variants disagree");
        assert!(a.max_abs_error <= MAX_ABS_ERROR);
        assert_eq!(a.network, b.network);
        assert_eq!(a.power, b.power);
        // The views are a function of the run only: recompute them from a
        // fresh baseline run and they agree with the report's copies.
        let config = SimConfig::default();
        let s = samples();
        let run = run_mesh(&config, std::slice::from_ref(&s), BASELINE_VARIANT);
        assert_eq!(a.network, network::analyze(&config.geometry(), &run));
        assert_eq!(a.power, power::estimate(&config.geometry(), &run));
        // Schedule variants all stay inside the mesh diameter, and none of
        // them can change the answer.
        for v in 0..SCHEDULE_VARIANTS {
            let run = run_mesh(&config, std::slice::from_ref(&s), v);
            let net = network_stats(&run);
            assert!(net.max_hops <= network::MAX_HOPS_4X4, "variant {v}");
            assert!(net.hops >= run.remote_reads, "variant {v}");
            assert!(power_estimate(&run).total_units > 0.0);
            assert!(bit_identical(
                &run.bins[0],
                &run_mesh(&config, std::slice::from_ref(&s), 0).bins[0]
            ));
        }
    }

    // ---- task graph -------------------------------------------------------

    /// 11 stages × 1024 butterflies, 16 tiles — the shape the design doc
    /// (§8.1) derives from `crates/core`.
    #[test]
    fn graph_has_11264_butterflies_on_16_tiles() {
        let geom = Geometry::default_mesh();
        let g = task_graph(&geom);
        assert_eq!(g.len(), BUTTERFLIES);
        assert_eq!(BUTTERFLIES, 11_264);
        assert_eq!(STAGES * BINS, 11_264);
        for stage in 0..STAGES {
            assert_eq!(
                g.iter().filter(|b| b.stage == stage).count(),
                BINS,
                "stage {stage} must hold 1024 butterflies"
            );
        }
        assert_eq!(TILES, 16);
        assert_eq!(TILE_GRID * TILE_GRID, TILES);
        assert_eq!(TILE_MEM * TILES, N);
        assert_eq!(DSP_TOTAL, 64);
        // Every element is written exactly once per stage.
        let mut writes = vec![0usize; N];
        for b in &g {
            writes[b.lo] += 1;
            writes[b.hi] += 1;
        }
        assert!(writes.iter().all(|&w| w == STAGES));
    }

    /// The graph is built from `n`: log2(n) stages, n/2 butterflies each, and
    /// every element still written exactly once per stage.
    #[test]
    fn graph_scales_with_n() {
        for n in [256usize, 512, 1024, 4096] {
            let geom = Geometry::new(n, 8);
            let g = task_graph(&geom);
            assert_eq!(g.len(), geom.butterflies, "n = {n}");
            assert_eq!(g.len(), geom.stages * n / 2);
            let mut writes = vec![0usize; n];
            for b in &g {
                assert!(b.hi < n && b.lo < n);
                assert_eq!(b.hi, b.lo + (1 << b.stage));
                writes[b.lo] += 1;
                writes[b.hi] += 1;
            }
            assert!(writes.iter().all(|&w| w == geom.stages), "n = {n}");
            // Dependencies point backwards into the graph (or at a raw sample).
            for (id, b) in g.iter().enumerate() {
                for d in b.deps {
                    assert!(
                        d == NONE || (d as usize) < id,
                        "n = {n}: forward edge {d} -> {id}"
                    );
                }
            }
        }
    }

    /// Twiddle tables are per stage and exact, at any length.
    #[test]
    fn twiddle_tables_are_unit_magnitude() {
        for n in [64usize, 1024, 2048] {
            let geom = Geometry::new(n, 8);
            let t = twiddle_tables(&geom);
            assert_eq!(t.len(), geom.stages);
            for (stage, row) in t.iter().enumerate() {
                assert_eq!(row.len(), 1 << stage);
                for w in row {
                    assert!((w.norm() - 1.0).abs() < 1e-12, "n = {n} stage {stage}: {w}");
                }
                assert_eq!(row[0], Complex64::new(1.0, 0.0));
            }
        }
    }

    // ---- correctness ------------------------------------------------------
    /// The mesh reproduces realfft's R2C golden well inside 1e-4.
    #[test]
    fn agrees_with_realfft_golden() {
        let s = samples();
        let mesh = run_mesh(
            &SimConfig::default(),
            std::slice::from_ref(&s),
            BASELINE_VARIANT,
        );
        let golden = golden_r2c(&s);
        assert_eq!(mesh.bins[0].len(), BINS + 1);
        assert_eq!(golden.len(), BINS + 1);
        let err = max_abs_error(&mesh.bins[0], &golden);
        assert!(
            err <= MAX_ABS_ERROR,
            "max abs error {err:e} > {MAX_ABS_ERROR}"
        );
        // Sanity: the synthetic keyhole peak lands in bin 300.
        let peak = mesh.bins[0]
            .iter()
            .enumerate()
            .take(BINS)
            .max_by(|a, b| a.1.norm().partial_cmp(&b.1.norm()).unwrap())
            .unwrap();
        assert!((peak.0 as i32 - 300).abs() <= 1, "peak at bin {}", peak.0);
    }

    /// The spectrum adapter hands downstream exactly the n/2 complex bins of
    /// one A-scan, and they are the golden ones.
    #[test]
    fn simulate_spectrum_returns_the_complex_bins() {
        let config = SimConfig::default();
        let s = samples();
        let bins = simulate_spectrum(&config, &s);
        assert_eq!(bins.len(), 1024);
        assert_eq!(bins.len(), config.n / 2);
        let golden = golden_r2c(&s);
        assert!(max_abs_error(&bins, &golden[..1024]) <= MAX_ABS_ERROR);
        // The peak the stimulus was built around is where it belongs.
        let peak = bins
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.norm().partial_cmp(&b.1.norm()).unwrap())
            .unwrap();
        assert!((peak.0 as i32 - 300).abs() <= 1, "peak at bin {}", peak.0);
        // Any other length works the same way.
        let small = SimConfig {
            n: 1024,
            tiles: 8,
            ..Default::default()
        };
        let s2 = small.samples();
        let bins2 = simulate_spectrum(&small, &s2);
        assert_eq!(bins2.len(), 512);
        let g2 = golden_r2c(&s2);
        assert!(max_abs_error(&bins2, &g2[..512]) <= MAX_ABS_ERROR);
    }

    #[test]
    #[should_panic(expected = "simulate_spectrum needs exactly")]
    fn simulate_spectrum_rejects_a_wrong_length() {
        let s = samples();
        let _ = simulate_spectrum(
            &SimConfig {
                n: 1024,
                ..Default::default()
            },
            &s,
        );
    }

    /// Confluence: different tile assignments and steal orders must give
    /// byte-identical output, not merely the same value within a tolerance.
    #[test]
    fn deterministic_across_schedules() {
        let config = SimConfig::default();
        let s = samples();
        let runs: Vec<RunStats> = (0..config.schedule_variants)
            .map(|v| run_mesh(&config, std::slice::from_ref(&s), v))
            .collect();
        assert!(SCHEDULE_VARIANTS >= 3);
        for (i, r) in runs.iter().enumerate() {
            for (j, other) in runs.iter().enumerate().skip(i + 1) {
                assert!(
                    bit_identical(&r.bins[0], &other.bins[0]),
                    "variants {i} and {j} disagree"
                );
            }
        }
        // The schedules really are different: the steal counts differ.
        let mut counts: Vec<u64> = runs.iter().map(|r| r.stolen).collect();
        counts.sort_unstable();
        counts.dedup();
        assert!(counts.len() >= 2, "variants produced identical schedules");
    }

    /// No butterfly may run before both of its inputs are ready.
    #[test]
    fn respects_dependencies() {
        let s = samples();
        let run = run_mesh(
            &SimConfig::default(),
            std::slice::from_ref(&s),
            BASELINE_VARIANT,
        );
        run.check_dependencies().expect("dependency violation");
        run.check_tile_serialisation()
            .expect("tile retired two tasks in one clock");
        run.check_steal_locality()
            .expect("a steal left the neighbourhood");
        assert_eq!(run.executed, BUTTERFLIES);
        // Stage s cannot start before stage s-1 produced something.
        let mut first_start = vec![u64::MAX; STAGES];
        for (id, t) in run.tasks.iter().enumerate() {
            first_start[t.stage] = first_start[t.stage].min(run.start[id]);
        }
        for s in 1..STAGES {
            assert!(first_start[s] >= 1, "stage {s} started at clock 0");
        }
        assert!(first_start[STAGES - 1] > first_start[0]);
    }

    /// Dependency ordering holds on a non-default mesh too.
    #[test]
    fn respects_dependencies_on_a_small_mesh() {
        let config = SimConfig {
            n: 1024,
            tiles: 8,
            ..Default::default()
        };
        let s = config.samples();
        for v in 0..config.schedule_variants {
            let run = run_mesh(&config, std::slice::from_ref(&s), v);
            run.check_dependencies().expect("dependency violation");
            run.check_tile_serialisation()
                .expect("tile retired two tasks in one clock");
            run.check_steal_locality()
                .expect("a steal left the neighbourhood");
            assert_eq!(run.executed, config.geometry().butterflies);
            assert_eq!(run.per_stage.len(), config.geometry().stages);
            let mut first_start = vec![u64::MAX; config.geometry().stages];
            for (id, t) in run.tasks.iter().enumerate() {
                first_start[t.stage] = first_start[t.stage].min(run.start[id]);
            }
            assert!(
                first_start.iter().all(|&c| c != u64::MAX),
                "a stage never ran"
            );
            for s in 1..config.geometry().stages {
                assert!(first_start[s] >= 1, "stage {s} started at clock 0");
            }
        }
    }

    /// Spatial pipelining: many stages are genuinely in flight at once, and
    /// the tiles do real work (steals happen, nothing deadlocks).
    #[test]
    fn spatially_pipelined() {
        let s = samples();
        let run = run_mesh(
            &SimConfig::default(),
            std::slice::from_ref(&s),
            BASELINE_VARIANT,
        );
        assert!(
            run.max_stage_spread >= 3,
            "only {} stages overlapped",
            run.max_stage_spread
        );
        assert!(run.stolen > 0, "no work stealing happened");
        assert!(run.remote_reads > 0, "no cross-tile reads happened");
        assert!(run.utilization() > 0.8, "utilization {}", run.utilization());
    }

    /// Timing and resource limits at 250 kHz and 312 kHz.
    #[test]
    fn timing_inside_rate_envelope() {
        let config = SimConfig::default();
        let s = samples();
        let single = run_mesh(&config, std::slice::from_ref(&s), BASELINE_VARIANT);
        let batch: Vec<Vec<f64>> = (0..STEADY_STATE_FRAMES).map(|_| s.clone()).collect();
        let steady = run_mesh(&config, &batch, BASELINE_VARIANT);
        let clocks = (steady.clocks as f64 / STEADY_STATE_FRAMES as f64).ceil() as u64;
        let latency_clocks = single.clocks;

        assert_eq!(config.dsp_total(), 64);
        assert!(
            config.dsp_total() <= 900,
            "DSP48 estimate above the 900 budget"
        );
        for rate in &config.rates_hz {
            let frame_us = 1.0e6 / rate;
            let throughput = config.clock_hz / clocks as f64;
            let latency_us = latency_clocks as f64 / config.clock_hz * 1.0e6;
            assert!(
                throughput >= *rate,
                "throughput {throughput:.0} < {rate} A-scans/s"
            );
            assert!(
                latency_us <= frame_us,
                "latency {latency_us:.3} us > frame {frame_us:.3} us at {rate} Hz"
            );
        }
        // The work floor: 11 264 butterflies / 16 tiles = 704 clocks.
        assert!(clocks >= 704, "clocks below the resource floor");
        // ... and the reported figures are these ones.
        let r = default_report();
        assert_eq!(r.clocks, clocks);
        assert_eq!(r.latency_clocks, latency_clocks);
    }

    /// An impulse in, a flat spectrum out: a transform-independent check that
    /// the bit-reversed load, the twiddle tables and the graph are consistent.
    #[test]
    fn impulse_transforms_to_flat_spectrum() {
        for n in [16usize, 1024, 2048] {
            let config = SimConfig {
                n,
                ..Default::default()
            };
            let mut s = vec![0.0; n];
            s[0] = 1.0;
            let bins = simulate_spectrum(&config, &s);
            assert_eq!(bins.len(), n / 2);
            for (k, bin) in bins.iter().enumerate() {
                assert!(
                    (*bin - Complex64::new(1.0, 0.0)).norm() < 1e-9,
                    "n = {n} bin {k} = {bin}, expected 1+0i"
                );
            }
        }
    }

    /// A batch of A-scans is independent: every frame reproduces the
    /// single-A-scan result bit-for-bit.
    #[test]
    fn batch_frames_are_independent() {
        let config = SimConfig::default();
        let s = sample_spectrum(0xC0FF_EE01);
        let single = run_mesh(&config, std::slice::from_ref(&s), BASELINE_VARIANT);
        let batch: Vec<Vec<f64>> = (0..4).map(|_| s.clone()).collect();
        let multi = run_mesh(&config, &batch, BASELINE_VARIANT);
        assert_eq!(multi.bins.len(), 4);
        assert_eq!(multi.executed, 4 * BUTTERFLIES);
        for (f, bins) in multi.bins.iter().enumerate() {
            assert!(bit_identical(bins, &single.bins[0]), "frame {f} differs");
        }
        // Amortised over the batch, an A-scan never costs more clocks than on
        // an empty mesh.
        assert!(multi.clocks as f64 / 4.0 <= single.clocks as f64 + 1.0);
    }

    /// Placement is a real design knob: the data-local placement is measurably
    /// slower than the blocked one, and both are correct. This is the finding
    /// that §10 of the design doc reports.
    #[test]
    fn placement_changes_timing_not_the_answer() {
        let config = SimConfig::default();
        let s = sample_spectrum(DEFAULT_SEED);
        let blocked = run_mesh(&config, std::slice::from_ref(&s), 0);
        let local = run_mesh(&config, std::slice::from_ref(&s), 1);
        let scattered = run_mesh(&config, std::slice::from_ref(&s), 3);
        assert!(bit_identical(&blocked.bins[0], &local.bins[0]));
        assert!(bit_identical(&blocked.bins[0], &scattered.bins[0]));
        assert!(local.clocks > blocked.clocks);
        assert!(scattered.clocks > blocked.clocks);
        assert!(scattered.remote_reads > local.remote_reads);
    }

    /// The golden generator itself is deterministic and normalised, at every
    /// length.
    #[test]
    fn samples_are_reproducible() {
        let a = sample_spectrum(7);
        let b = sample_spectrum(7);
        assert_eq!(a.len(), N);
        assert!(a
            .iter()
            .zip(b.iter())
            .all(|(x, y)| x.to_bits() == y.to_bits()));
        assert!(!(a == sample_spectrum(8)), "different seeds must differ");
        let peak = a.iter().fold(0.0f64, |m, v| m.max(v.abs()));
        assert!((peak - 1.0).abs() < 1e-12, "peak {peak}");
        // The 2048-point stimulus is byte-identical through both entry points.
        assert!(a
            .iter()
            .zip(sample_spectrum_for(N, 7))
            .all(|(x, y)| x.to_bits() == y.to_bits()));
        // ... and a shorter transform gets its own normalised stimulus.
        let s = sample_spectrum_for(1024, 7);
        assert_eq!(s.len(), 1024);
        let peak = s.iter().fold(0.0f64, |m, v| m.max(v.abs()));
        assert!((peak - 1.0).abs() < 1e-12, "peak {peak}");
    }
}
