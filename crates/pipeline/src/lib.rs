//! `pipeline` — the whole chain, from a frame's arrival to its control action,
//! as one model.
//!
//! **This is a model of assumptions, not a physical sensor, not an API
//! implementation and not a weld recipe.** Every stage below already existed as
//! its own crate with its own tests; what this crate adds is the *timing*
//! composition, so the project can answer the question the design doc asks and
//! no single stage could: **does the whole path keep up with the camera, and
//! what happens to a frame when it does not?**
//!
//! ```text
//! camera --> [FIFO] --> FPGA --------> [FIFO] --> realtime API + chain
//! frame i              run_mesh                  api_latency_us + 0.2 us per frame
//! at                   BASELINE_VARIANT         chain::run_chain (§17, one step per frame)
//! i * 1e6              fpga_service_us per frame  <- fed by the mesh's departures
//! / rate_hz            (fpga_latency_us in flight)
//! ```
//!
//! [`run_pipeline`] runs that once and returns one [`PipelineReport`]: the four
//! latencies, the per-frame demand of the slowest stage, and the queues that
//! form when that demand exceeds the frame period. Nothing here is a measurement:
//! the frames come out of `fpgasim::control::ramp_frames`, the spectrum out of
//! the §10 mesh model, the class out of `ai/weights.json`, the action out of
//! §15's chosen, uncalibrated law, and **every latency below is either counted
//! by the mesh model or a stated assumption** (see "Units and assumptions").
//!
//! ## Two plants behind one loop
//!
//! The closed loop of [`run_closed_loop`] closes through a plant that
//! [`LoopConfig::plant`] chooses ([`PlantKind`]): the empirical depth map of
//! `sim`, which is the default, or the **reduced-order physical model** of
//! `crates/multiphysics` behind `e2e --physical` ([`PhysicalPlant`]). The loop is
//! written once — chain, controller, actuator, window logic, KPIs — and only the
//! source of the depth changes. The physical mode is a comparison and not a
//! replacement: its keyhole depth is anchored on no measured cross-section, so
//! its KPIs are its own and are not comparable with the map's. See
//! `docs/design-fpga-ai.md` §22.
//!
//! ## Units and assumptions
//!
//! * **Time is microseconds**, rates are **Hz**, depth is **bins**, the action
//!   is a model operating point in **W and mm/s** (`chain::UNITS`) — no
//!   micrometre, millisecond or weld-recipe conversion is faked anywhere.
//! * **Sensor** ([`SENSOR_LATENCY_US`] = 3.3 µs) is a *line-camera exposure +
//!   readout estimate*: a model assumption, **not a measurement** and not a
//!   vendor datasheet figure. It is the budget a 250 kHz line rate leaves for
//!   exposure and readout (4 µs per A-scan). It delays every frame by the same
//!   amount, so it is **not** part of [`PipelineReport::service_time_us`] (it
//!   changes no rate arithmetic); add it with
//!   [`PipelineReport::end_to_end_us`] for the latency of one frame from
//!   exposure to action.
//! * **FPGA** is the one number here that is *not* an assumption: it is
//!   counted, not guessed — `fpgasim::run_mesh` on [`fpgasim::BASELINE_VARIANT`]
//!   gives the clocks of one isolated A-scan (`fpga_latency_us = latency_clocks /
//!   clock_hz * 1e6`) and, on the batch, the steady-state cost of one more
//!   frame (`fpga_service_us`: 713 clocks on the default mesh, §10's `clocks`).
//!   The mesh is pipelined, so the second figure, not the first, is its
//!   per-frame demand. Both are *model* counts, not silicon.
//! * **API** ([`PipelineReport::api_latency_us`]) is the caller's stated cost
//!   of one realtime-API profile, in µs. An assumption, supplied per run.
//! * **Downstream** ([`DOWNSTREAM_LATENCY_US`] = 0.2 µs) is the assumed cost
//!   of §17's `chain::run_chain` (spectrum → profile → features → ai →
//!   control) for one frame. An assumption: the crate measures nothing, and
//!   0.2 µs is not a benchmark of that Rust code.
//! * **Queue**: two FIFO servers in tandem, each with room for `queue_cap`
//!   waiting frames — the mesh (`fpga_service_us` per frame) feeds the API +
//!   downstream stage (`api + downstream` per frame). A frame that arrives
//!   while its stage's previous service is still running waits; when
//!   `queue_cap` frames are already waiting, the newcomer is **dropped**
//!   (counted, never served, and it consumes no server time). `queue_max` is
//!   the high-water mark over both queues of frames *waiting* (a frame being
//!   served is not waiting), so `queue_max <= queue_cap` always.
//!   [`PipelineReport::service_time_us`] is the demand of the *slowest* stage:
//!   the stages overlap — the mesh starts frame i+1 while the API still holds
//!   frame i — so the latencies add for the end-to-end delay and only the
//!   bottleneck limits the rate. [`PipelineReport::meets_rate`] is
//!   `service_time_us <= frame_period_us && drops == 0`.
//!
//! ```
//! use fpgasim::SimConfig;
//!
//! // A small mesh and eight frames of §15's depth ramp: enough to see the
//! // whole chain answer, cheap enough for a doctest.
//! let config = SimConfig { n: 256, tiles: 4, ..Default::default() };
//! let frames = fpgasim::control::ramp_frames(&config, 60, 8);
//! let report = pipeline::run_pipeline(&config, &frames, 60, 250_000.0, 0.5, 4);
//!
//! assert_eq!(report.frames, frames.len());
//! assert_eq!(report.steps.len(), frames.len());
//! assert_eq!(report.drops, 0);
//! assert!(report.meets_rate, "250 kHz is inside the modelled envelope");
//! assert_eq!(report.sensor_latency_us, pipeline::SENSOR_LATENCY_US);
//! ```

use std::collections::VecDeque;

use fpgasim::{run_mesh, SimConfig, BASELINE_VARIANT};

mod closed_loop;
mod plant;
mod scenario;

pub use closed_loop::{
    natural_band_position, natural_band_values, run_closed_loop, run_http_trials,
    run_natural_trials, run_spatter_trials, spatter_band_factors, spatter_band_position,
    spatter_disturbances, spatter_scaled_scenario, ClosedLoopReport, Controller, FrameRecord,
    HttpApiModel, HttpTrialSummary, LoopConfig, NaturalTrialSummary, SpatterTrialSummary, Verdict,
    DISCLAIMER, FPGA_LOOP_LATENCY_US, KI_PER_BIN, LOOP_API_LATENCY_US, LOOP_DEPTH_BIN_UM,
    LOOP_MESH_N, LOOP_MESH_TILES, LOOP_MODEL, LOOP_QUEUE_CAP, LOOP_UNITS,
    NATURAL_DETECTOR_FACTOR_BAND, NATURAL_SECONDARY_BAND, NATURAL_SURFACE_BAND,
    SPATTER_FACTOR_BAND,
};
pub use plant::{
    PhysicalPlant, Plant, PlantKind, ReducedOrderStation, IMAGED_FRACTION, PHYSICAL2D_DISCLAIMER,
    PHYSICAL_DISCLAIMER, PREHEAT_S, PREHEAT_STEP_S,
};
pub use scenario::{Disturbance, Scenario, SCENARIOS_DIR};

/// The recipe the closed loop runs on: the project's 250 kHz coaxial OCT preset
/// (`config/presets/coaxial-oct-250khz.json`), read at run time from the
/// repository root.
///
/// It supplies the sensor's time base and amplitudes — **not** a weld recipe.
/// The preset's `osc_hz` and defect windows are the legacy script of
/// `KeyholeModel::advance()`; the reactive plant (`advance_with_input`) reads
/// neither, because the keyhole's answer comes from the laser and not from a
/// script.
pub fn reference_recipe() -> sim::SimConfig {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../config/presets/coaxial-oct-250khz.json"
    );
    let text = std::fs::read_to_string(path)
        .unwrap_or_else(|e| panic!("the reference recipe {path} is missing ({e})"));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{path} is not a recipe: {e}"))
}

// ---------------------------------------------------------------------------
// Contract constants (stated assumptions, not new tunables)
// ---------------------------------------------------------------------------

/// Line-camera exposure + readout latency, in **µs**.
///
/// **A model assumption, not a measurement.** No vendor datasheet in
/// `docs/literature.md` states this figure; it is the budget a 250 kHz line
/// rate (4 µs per A-scan) leaves for exposing and reading out one line, chosen
/// so the sensor is *not* the bottleneck of the chain it feeds. It shifts every
/// frame by the same amount, so it is reported next to the service time rather
/// than folded into it.
pub const SENSOR_LATENCY_US: f64 = 3.3;

/// Cost of §17's downstream chain (`chain::run_chain`) for one frame, in
/// **µs**.
///
/// **A model assumption, not a benchmark.** The chain's own cost depends on the
/// host it runs on; 0.2 µs is the standing assumption of this model, published
/// so a reader can see it and change it in one place.
pub const DOWNSTREAM_LATENCY_US: f64 = 0.2;

/// Units label the JSON report carries (`chain::UNITS`): depth in bins, the
/// action in W and mm/s, every latency in µs and every rate in Hz.
pub const UNITS: &str = "us (latency), Hz (rate), bins (depth), W + mm/s (action)";

/// Disclaimer every JSON report carries: what this pipeline is *not*.
pub const MODEL: &str = "model of assumptions on simulated A-scans — not a sensor, not silicon, \
                        not an API implementation, not a measurement, not a weld recipe";

// ---------------------------------------------------------------------------
// The report
// ---------------------------------------------------------------------------

/// One whole-chain run: the four latencies, the two stages' demands, the
/// queues and §17's per-frame steps.
///
/// Every field is a model output or a stated assumption (see the crate docs);
/// none is a measurement. `frames` is the number of frames handed to
/// [`run_pipeline`] and always equals `steps.len()` — a dropped frame still
/// gets its `ChainStep`, because the drop models the *queue*, not the chain.
#[derive(Clone, Debug, PartialEq)]
pub struct PipelineReport {
    /// Frames handed to [`run_pipeline`] (== `steps.len()`).
    pub frames: usize,
    /// Sensor line rate the run was evaluated at, in Hz (an input).
    pub sensor_rate_hz: f64,
    /// Time between two frame arrivals, in µs: `1e6 / sensor_rate_hz`.
    pub frame_period_us: f64,
    /// Line-camera exposure + readout latency, in µs
    /// ([`SENSOR_LATENCY_US`], a model assumption — not a measurement).
    pub sensor_latency_us: f64,
    /// Mesh latency of one isolated A-scan, in µs: `latency_clocks /
    /// clock_hz * 1e6`, counted by `fpgasim::run_mesh` (a model count, not
    /// silicon).
    pub fpga_latency_us: f64,
    /// Mesh demand per frame in steady state, in µs: the batch makespan per
    /// frame (`ceil(RunStats::clocks / frames)`, the same figure as
    /// `fpgasim::simulate`'s `clocks`: 713 on the default mesh) at the
    /// config's clock. The mesh is pipelined, so this, not the latency, is
    /// what one frame costs the mesh stage. Equals the latency for a single
    /// frame, 0 for none.
    pub fpga_service_us: f64,
    /// Realtime-API cost of one profile, in µs (an input, an assumption).
    pub api_latency_us: f64,
    /// Downstream `chain::run_chain` cost of one frame, in µs
    /// ([`DOWNSTREAM_LATENCY_US`], an assumption).
    pub downstream_latency_us: f64,
    /// The per-frame demand of the slowest stage, in µs:
    /// `max(fpga_service_us, api_latency_us + downstream_latency_us)`. The
    /// stages overlap, so this — not the sum of the latencies — is what the
    /// frame period has to beat.
    pub service_time_us: f64,
    /// High-water mark of frames *waiting* in either queue (never above the
    /// queue capacity, and 0 whenever both stages keep up).
    pub queue_max: usize,
    /// Frames dropped because the queue was full when they arrived.
    pub drops: usize,
    /// `service_time_us <= frame_period_us && drops == 0`.
    pub meets_rate: bool,
    /// §17's steps: one [`chain::ChainStep`] per frame.
    pub steps: Vec<chain::ChainStep>,
}

impl PipelineReport {
    /// Latency of one frame from exposure to control action, in µs:
    /// `sensor + fpga + api + downstream` latencies, **excluding** any queue
    /// wait: the latencies add, the demands do not. The sensor term is an
    /// assumption and the rest is counted by the model.
    pub fn end_to_end_us(&self) -> f64 {
        self.sensor_latency_us
            + self.fpga_latency_us
            + self.api_latency_us
            + self.downstream_latency_us
    }

    /// The JSON object that `--report` prints: every field, the per-frame
    /// steps (each with its own `units` label) and the disclaimer that keeps
    /// the run from being read as a measurement.
    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "frames": self.frames,
            "sensor_rate_hz": self.sensor_rate_hz,
            "frame_period_us": self.frame_period_us,
            "sensor_latency_us": self.sensor_latency_us,
            "fpga_latency_us": self.fpga_latency_us,
            "fpga_service_us": self.fpga_service_us,
            "api_latency_us": self.api_latency_us,
            "downstream_latency_us": self.downstream_latency_us,
            "service_time_us": self.service_time_us,
            "end_to_end_us": self.end_to_end_us(),
            "queue_max": self.queue_max,
            "drops": self.drops,
            "meets_rate": self.meets_rate,
            "warmup": self.steps.iter().filter(|s| s.class == chain::WARMUP).count(),
            "classified": self.steps.iter().filter(|s| s.class != chain::WARMUP).count(),
            "steps": self.steps.iter().map(chain::ChainStep::to_json).collect::<Vec<_>>(),
            "units": UNITS,
            "model": MODEL,
        })
    }
}

// ---------------------------------------------------------------------------
// The pipeline
// ---------------------------------------------------------------------------

/// Run the whole chain — sensor → FPGA → API → downstream — over `frames` and
/// return one [`PipelineReport`].
///
/// * **Sensor**: frame `i` arrives at `i * 1e6 / sensor_rate_hz` µs
///   (`frame_period_us`); `sensor_latency_us` is [`SENSOR_LATENCY_US`], a
///   labelled assumption.
/// * **FPGA**: `fpgasim::run_mesh(config, frames, BASELINE_VARIANT)`; the
///   latency in clocks is the makespan of one **isolated** A-scan — exactly how
///   `fpgasim::simulate` measures its `latency_clocks` (`RunStats` itself has
///   no such field: its `clocks` is the makespan of whatever batch it was
///   given). `fpga_latency_us = latency_clocks / clock_hz * 1e6`.
/// * **API / downstream**: `api_latency_us` per profile, plus
///   [`DOWNSTREAM_LATENCY_US`] for §17's `chain::run_chain`, so
///   `service_time_us = fpga + api + downstream`.
/// * **Queue**: one FIFO server. A frame waits if the previous service is not
///   done; when `queue_cap` frames are already waiting the newcomer is dropped
///   (`drops`) and never served. `meets_rate` is
///   `service_time_us <= frame_period_us && drops == 0`.
/// * **Steps**: `steps = chain::run_chain(config, frames, target_bin)` — one
///   step per frame, whatever the queue did.
///
/// An empty `frames` yields no steps and no queueing, and measures the FPGA
/// latency on the config's own stimulus. Panics if [`SimConfig::validate`]
/// rejects `config`, if a frame does not hold exactly `config.n` samples, if
/// `sensor_rate_hz` is not finite and positive, or if `api_latency_us` is not
/// finite and non-negative.
pub fn run_pipeline(
    config: &SimConfig,
    frames: &[Vec<f64>],
    target_bin: usize,
    sensor_rate_hz: f64,
    api_latency_us: f64,
    queue_cap: usize,
) -> PipelineReport {
    config
        .validate()
        .expect("run_pipeline needs a valid SimConfig");
    assert!(
        sensor_rate_hz.is_finite() && sensor_rate_hz > 0.0,
        "sensor_rate_hz must be finite and positive, got {sensor_rate_hz}"
    );
    assert!(
        api_latency_us.is_finite() && api_latency_us >= 0.0,
        "api_latency_us must be finite and non-negative, got {api_latency_us}"
    );

    let frame_period_us = 1.0e6 / sensor_rate_hz;

    // FPGA: the batch the caller handed us, and one isolated A-scan for the
    // latency (the batch makespan is a throughput figure, not a latency).
    let stats = run_mesh(config, frames, BASELINE_VARIANT);
    let latency_clocks = isolated_latency_clocks(config, frames);
    debug_assert!(
        frames.is_empty() || stats.clocks as f64 / frames.len() as f64 <= latency_clocks as f64,
        "a lone A-scan cannot beat the steady state"
    );
    let fpga_latency_us = latency_clocks as f64 / config.clock_hz * 1.0e6;
    // The mesh's per-frame *demand*: the batch makespan per frame, which is
    // `fpgasim::simulate`'s `clocks` (713 on the default mesh). The mesh
    // pipelines, so this, not the latency, is what one frame costs the stage.
    let fpga_service_clocks = if frames.is_empty() {
        0
    } else {
        (stats.clocks as f64 / frames.len() as f64).ceil() as u64
    };
    let fpga_service_us = fpga_service_clocks as f64 / config.clock_hz * 1.0e6;

    // Two servers in tandem: the mesh, then API + downstream fed by the mesh's
    // departures. Latencies add for `end_to_end_us`; only the slower stage
    // limits the rate.
    let downstream_latency_us = DOWNSTREAM_LATENCY_US;
    let api_stage_us = api_latency_us + downstream_latency_us;
    let service_time_us = fpga_service_us.max(api_stage_us);

    let arrivals: Vec<f64> = (0..frames.len())
        .map(|i| i as f64 * frame_period_us)
        .collect();
    let (mesh_queue_max, mesh_drops, mesh_departures) =
        simulate_queue(&arrivals, fpga_service_us, queue_cap);
    let (api_queue_max, api_drops, _) = simulate_queue(&mesh_departures, api_stage_us, queue_cap);
    let queue_max = mesh_queue_max.max(api_queue_max);
    let drops = mesh_drops + api_drops;

    // §17's chain: one step per frame, whatever the queue did.
    let steps = chain::run_chain(config, frames, target_bin);

    PipelineReport {
        frames: frames.len(),
        sensor_rate_hz,
        frame_period_us,
        sensor_latency_us: SENSOR_LATENCY_US,
        fpga_latency_us,
        fpga_service_us,
        api_latency_us,
        downstream_latency_us,
        service_time_us,
        queue_max,
        drops,
        meets_rate: service_time_us <= frame_period_us && drops == 0,
        steps,
    }
}

/// Clocks of one **isolated** A-scan — `fpgasim::simulate`'s own definition of
/// `latency_clocks`, which `RunStats` does not carry (`RunStats::clocks` is the
/// makespan of the batch it was given, so it is only a latency for a batch of
/// one).
fn isolated_latency_clocks(config: &SimConfig, frames: &[Vec<f64>]) -> u64 {
    let probe = frames.first().cloned().unwrap_or_else(|| config.samples());
    run_mesh(config, std::slice::from_ref(&probe), BASELINE_VARIANT).clocks
}

/// The queue of one FIFO server fed by `arrivals` (µs on the run's time axis),
/// each costing `service_time_us`: returns `(queue_max, drops, departures)`,
/// the departures being the service-end time of every frame *served* — the
/// arrival times of the next stage in a tandem.
///
/// A frame is dropped — counted, never served, and it consumes no server time —
/// when `queue_cap` frames are already waiting at the instant it arrives. A
/// frame that finds the server idle never queues, so a capacity of zero drops
/// only the frames that arrive behind a busy server.
fn simulate_queue(
    arrivals: &[f64],
    service_time_us: f64,
    queue_cap: usize,
) -> (usize, usize, Vec<f64>) {
    // Finish times of the frames in the system: the oldest is being served,
    // the rest are waiting behind it.
    let mut in_system: VecDeque<f64> = VecDeque::new();
    let mut free_at = 0.0f64;
    let mut queue_max = 0usize;
    let mut drops = 0usize;
    let mut departures = Vec::with_capacity(arrivals.len());

    for &arrival in arrivals {
        // Retire every frame whose service ended at or before this arrival.
        while in_system.front().is_some_and(|&finish| finish <= arrival) {
            in_system.pop_front();
        }
        let waiting = in_system.len().saturating_sub(1);
        if !in_system.is_empty() && waiting >= queue_cap {
            drops += 1;
            continue;
        }
        let start = arrival.max(free_at);
        free_at = start + service_time_us;
        in_system.push_back(free_at);
        departures.push(free_at);
        queue_max = queue_max.max(in_system.len().saturating_sub(1));
    }

    (queue_max, drops, departures)
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use fpgasim::control::{ramp_frames, DEFAULT_TARGET_BIN};

    /// The default 2048-point / 16-tile / 250 MHz mesh: the published shape, on
    /// which the mesh latency is 715 clocks = 2.86 us and a 250 kHz frame
    /// period is 4 us.
    fn default_run(rate_hz: f64, queue_cap: usize) -> PipelineReport {
        let config = SimConfig::default();
        // 96 frames of section 15's ramp: long enough for a 400 kHz backlog to
        // overflow a four-frame queue, short enough to stay quick.
        let frames = ramp_frames(&config, DEFAULT_TARGET_BIN, 96);
        run_pipeline(
            &config,
            &frames,
            DEFAULT_TARGET_BIN,
            rate_hz,
            0.5,
            queue_cap,
        )
    }

    /// A small, fast shape for the tests that only care about the *shape* of
    /// the pipeline (its ramp spans bins 36..84, all below the 250-bin
    /// threshold of the feature extractor). `rate_hz` is a free model rate
    /// here: nothing about a 256-point mesh is anchored on the literature.
    fn small_run(rate_hz: f64, api_latency_us: f64, queue_cap: usize) -> PipelineReport {
        let config = SimConfig {
            n: 256,
            tiles: 4,
            ..Default::default()
        };
        let frames = ramp_frames(&config, 60, 32);
        run_pipeline(&config, &frames, 60, rate_hz, api_latency_us, queue_cap)
    }

    #[test]
    fn two_fifty_khz_meets_the_rate_and_drops_nothing() {
        let r = default_run(fpgasim::RATE_PRESET_HZ, 4);
        assert_eq!(r.frames, 96);
        assert_eq!(r.frame_period_us, 4.0);
        assert!(r.service_time_us <= r.frame_period_us);
        assert!(
            r.meets_rate,
            "service {} us must fit a 4 us frame",
            r.service_time_us
        );
        assert_eq!(r.drops, 0, "a chain that keeps up drops nothing");
        assert_eq!(r.queue_max, 0, "a chain that keeps up never queues");
        assert!(r.fpga_latency_us > 0.0);
    }

    #[test]
    fn three_twelve_khz_fits_and_four_hundred_khz_drops() {
        // §1's inline-coherent-imaging line rate fits at the 250 MHz model
        // clock: the mesh stage takes 2.852 us of a 3.205 us frame, and the
        // 0.7 us API stage overlaps it instead of adding to it.
        let r = default_run(fpgasim::RATE_ICI_HZ, 4);
        assert_eq!(r.frame_period_us, 1.0e6 / 312_000.0);
        assert!(
            r.service_time_us <= r.frame_period_us,
            "service {} us must fit a {} us frame",
            r.service_time_us,
            r.frame_period_us
        );
        assert!(
            r.meets_rate,
            "312 kHz is inside the 350 kHz the mesh sustains"
        );
        assert_eq!((r.queue_max, r.drops), (0, 0));
        // Above that, the backlog grows until the four-frame queue is full.
        let r = default_run(400_000.0, 4);
        assert!(
            r.service_time_us > r.frame_period_us,
            "service {} us cannot fit a {} us frame",
            r.service_time_us,
            r.frame_period_us
        );
        assert!(
            !r.meets_rate,
            "a chain that overruns the frame cannot meet the rate"
        );
        assert!(r.drops > 0, "an overrun must drop frames at capacity 4");
        assert!(r.queue_max > 0, "an overrun must build a backlog");
    }

    #[test]
    fn the_queue_cap_is_respected() {
        // Every capacity from 0 upwards: the high-water mark never exceeds it,
        // and a tighter queue drops at least as much as a looser one.
        let mut previous = usize::MAX;
        for cap in [0usize, 1, 2, 4, 8] {
            let r = small_run(2_000_000.0, 0.5, cap);
            assert!(
                r.service_time_us > r.frame_period_us,
                "the load must overrun for this test to say anything"
            );
            assert!(
                r.queue_max <= cap,
                "queue_max {} above the capacity {cap}",
                r.queue_max
            );
            assert!(r.drops > 0, "capacity {cap} still overruns at 2 MHz");
            assert!(r.drops <= previous, "a wider queue cannot drop more");
            previous = r.drops;
        }
        // Capacity 0 keeps nothing: only the frame being served is in the
        // system, so every frame that arrives behind a busy server is dropped
        // (the mesh stage alone takes ~1.02 us against a 0.5 us frame).
        let r = small_run(2_000_000.0, 0.5, 0);
        assert_eq!(r.queue_max, 0);
        assert!(
            r.drops > 0 && r.drops < r.frames,
            "capacity 0 must drop some frames and still serve the first of each lull, got {}",
            r.drops
        );
        // And a chain that keeps up never needs the queue, whatever its depth.
        for cap in [0usize, 1, 4] {
            let r = small_run(50_000.0, 0.5, cap);
            assert!(
                r.service_time_us <= r.frame_period_us,
                "the light load must keep up"
            );
            assert_eq!((r.queue_max, r.drops), (0, 0));
            assert!(r.meets_rate);
        }
    }

    #[test]
    fn frames_equal_the_chain_steps() {
        let r = default_run(fpgasim::RATE_PRESET_HZ, 4);
        assert_eq!(r.frames, r.steps.len());
        assert_eq!(r.frames, 96);
        assert_eq!(r.steps[0].frame, 0);
        assert_eq!(r.steps[95].frame, 95);
        // The steps are section 17's, not a copy: the same input gives the same
        // chain.
        let config = SimConfig::default();
        let frames = ramp_frames(&config, DEFAULT_TARGET_BIN, 96);
        assert_eq!(
            r.steps,
            chain::run_chain(&config, &frames, DEFAULT_TARGET_BIN)
        );
        // Dropped frames still get their step: the drop is the queue's, not the
        // chain's.
        let d = default_run(400_000.0, 0);
        assert!(d.drops > 0);
        assert_eq!(d.frames, d.steps.len());
    }

    #[test]
    fn service_time_is_the_slowest_stage_and_end_to_end_the_sum() {
        let r = small_run(250_000.0, 0.75, 4);
        let config = SimConfig {
            n: 256,
            tiles: 4,
            ..Default::default()
        };
        let frames = ramp_frames(&config, 60, 32);
        assert_eq!(r.sensor_latency_us, SENSOR_LATENCY_US);
        assert_eq!(r.downstream_latency_us, DOWNSTREAM_LATENCY_US);
        assert_eq!(r.api_latency_us, 0.75);
        // Two stages in tandem: the demand is the slower one, the latency the sum.
        let api_stage = 0.75 + DOWNSTREAM_LATENCY_US;
        assert!((r.service_time_us - r.fpga_service_us.max(api_stage)).abs() < 1e-12);
        assert!(
            r.fpga_service_us > api_stage,
            "the mesh is this shape's bottleneck"
        );
        assert!(
            (r.end_to_end_us() - (r.sensor_latency_us + r.fpga_latency_us + api_stage)).abs()
                < 1e-12
        );
        assert!(
            r.end_to_end_us() > r.sensor_latency_us + r.service_time_us,
            "latencies add, demands do not"
        );
        // The FPGA latency is the mesh's own clock count of an isolated A-scan,
        // in us at the config's clock; the FPGA demand is the batch makespan
        // per frame - `fpgasim::simulate`'s `clocks` - and no larger.
        let single = run_mesh(&config, std::slice::from_ref(&frames[0]), BASELINE_VARIANT);
        assert_eq!(
            r.fpga_latency_us,
            single.clocks as f64 / config.clock_hz * 1.0e6
        );
        let batch = run_mesh(&config, &frames, BASELINE_VARIANT);
        assert_eq!(
            r.fpga_service_us,
            (batch.clocks as f64 / frames.len() as f64).ceil() / config.clock_hz * 1.0e6
        );
        assert!(r.fpga_service_us <= r.fpga_latency_us);
        assert_eq!(r.frames, 32);
        assert_eq!(r.steps.len(), 32);
    }

    #[test]
    fn the_pipeline_is_deterministic() {
        let a = default_run(fpgasim::RATE_PRESET_HZ, 4);
        let b = default_run(fpgasim::RATE_PRESET_HZ, 4);
        assert_eq!(a, b);
        assert_eq!(a.to_json().to_string(), b.to_json().to_string());
        let c = default_run(fpgasim::RATE_ICI_HZ, 4);
        let d = default_run(fpgasim::RATE_ICI_HZ, 4);
        assert_eq!(c, d);
        assert_eq!(c.to_json().to_string(), d.to_json().to_string());
        // Bit-identical too, not merely equal within a tolerance.
        for (x, y) in a.steps.iter().zip(b.steps.iter()) {
            assert_eq!(x.confidence.to_bits(), y.confidence.to_bits());
            assert_eq!(x.peak_amp.to_bits(), y.peak_amp.to_bits());
        }
    }

    #[test]
    fn the_json_carries_its_units_and_its_disclaimer() {
        let r = small_run(250_000.0, 0.5, 4);
        let json = r.to_json();
        for key in [
            "frames",
            "sensor_rate_hz",
            "frame_period_us",
            "sensor_latency_us",
            "fpga_latency_us",
            "api_latency_us",
            "downstream_latency_us",
            "fpga_service_us",
            "service_time_us",
            "queue_max",
            "drops",
            "meets_rate",
            "steps",
            "units",
            "model",
        ] {
            assert!(json.get(key).is_some(), "the report must carry `{key}`");
        }
        assert_eq!(json["frames"], r.frames);
        assert_eq!(json["drops"], r.drops);
        assert_eq!(json["meets_rate"], r.meets_rate);
        assert_eq!(json["steps"].as_array().map(Vec::len), Some(r.frames));
        let model = json["model"].as_str().unwrap();
        assert!(
            model.contains("not a sensor") && model.contains("not a weld recipe"),
            "{model}"
        );
        let units = json["units"].as_str().unwrap();
        assert!(units.contains("us") && units.contains("bins"), "{units}");
        // Every step carries the chain's own units label.
        assert_eq!(json["steps"][0]["units"], chain::UNITS);
    }

    /// `simulate_queue` on `n` frames `period` us apart — the uniform arrival
    /// pattern every run feeds its first stage — as `(queue_max, drops)`.
    fn uniform(n: usize, period: f64) -> Vec<f64> {
        (0..n).map(|i| i as f64 * period).collect()
    }

    fn sq(n: usize, period: f64, service: f64, cap: usize) -> (usize, usize) {
        let (q, d, _) = simulate_queue(&uniform(n, period), service, cap);
        (q, d)
    }

    #[test]
    fn the_queue_model_is_a_fifo_server_per_stage() {
        // Hand-checked: 5 frames, 1 us apart, 2.5 us of service each. Frame 0
        // is served at once (0 -> 2.5); frames 1 and 2 arrive while it runs and
        // wait; frame 3 arrives after frame 0 retired, so one frame is waiting
        // and it is served; frame 4 finds two frames waiting and is dropped at
        // capacity 2.
        assert_eq!(sq(5, 1.0, 2.5, 2), (2, 1));
        // The same load, one frame of slack: nothing is dropped, and the
        // high-water mark is the whole backlog.
        assert_eq!(sq(5, 1.0, 2.5, 3), (3, 0));
        // A server that keeps up never queues, at any capacity.
        assert_eq!(sq(6, 4.0, 3.0, 0), (0, 0));
        // A server that never keeps up drops everything but the first frame.
        assert_eq!(sq(5, 1.0, 10.0, 0), (0, 4));
        assert_eq!(sq(0, 4.0, 3.0, 4), (0, 0));
        // Tandem: the second stage is fed by the first one's departures, so a
        // stage faster than the one before it never queues, even at capacity 0.
        let (q, d, departures) = simulate_queue(&uniform(5, 1.0), 2.5, 3);
        assert_eq!((q, d), (3, 0));
        assert_eq!(departures, vec![2.5, 5.0, 7.5, 10.0, 12.5]);
        let (q, d, served) = simulate_queue(&departures, 0.7, 0);
        assert_eq!((q, d, served.len()), (0, 0, 5));
    }

    #[test]
    fn the_contract_is_enforced() {
        let config = SimConfig::default();
        let frames = ramp_frames(&config, DEFAULT_TARGET_BIN, 4);
        // An empty sequence: no steps, no queue, still a latency measurement.
        let r = run_pipeline(&config, &[], DEFAULT_TARGET_BIN, 250_000.0, 0.5, 4);
        assert_eq!(
            (r.frames, r.steps.len(), r.queue_max, r.drops),
            (0, 0, 0, 0)
        );
        assert!(r.meets_rate);
        assert!(r.fpga_latency_us > 0.0);
        // A wrong-length frame panics the way run_mesh does.
        let bad = vec![vec![0.0; config.n - 1]];
        let err = std::panic::catch_unwind(|| {
            run_pipeline(&config, &bad, DEFAULT_TARGET_BIN, 250_000.0, 0.5, 4)
        });
        assert!(err.is_err(), "a wrong-length frame must panic");
        // A nonsense rate or API cost is refused.
        let err = std::panic::catch_unwind(|| {
            run_pipeline(&config, &frames[..1], DEFAULT_TARGET_BIN, 0.0, 0.5, 4)
        });
        assert!(err.is_err(), "a zero rate must panic");
        let err = std::panic::catch_unwind(|| {
            run_pipeline(
                &config,
                &frames[..1],
                DEFAULT_TARGET_BIN,
                250_000.0,
                -1.0,
                4,
            )
        });
        assert!(err.is_err(), "a negative API cost must panic");
    }

    /// The API cost is the caller's assumption, and a realistic hop breaks the
    /// 250 kHz frame period: 10-100 us is a real realtime hop, not 0.5 us.
    #[test]
    fn a_realistic_api_hop_fails_the_250_khz_period() {
        let config = SimConfig::default();
        let frames = ramp_frames(&config, DEFAULT_TARGET_BIN, 80);
        let fast = run_pipeline(&config, &frames, DEFAULT_TARGET_BIN, 250_000.0, 0.5, 4);
        assert!(fast.meets_rate);
        let slow = run_pipeline(&config, &frames, DEFAULT_TARGET_BIN, 250_000.0, 50.0, 4);
        assert!(
            !slow.meets_rate,
            "a 50 us API hop must fail the 4 us frame period"
        );
        assert!(slow.service_time_us > slow.frame_period_us);
        assert_eq!(slow.api_latency_us, 50.0);
        assert!(slow.end_to_end_us() > fast.end_to_end_us());
    }

    /// 330 MHz / 330 kHz variant: the same task graph at a higher clock. The
    /// mesh demand needs only 713 / 3.03 us = 235 MHz for 330 kHz, so this is
    /// clock margin, not necessity.
    #[test]
    fn optimised_330_mhz_meets_330_khz() {
        let config = SimConfig::default().with_clock_hz(330.0e6);
        let frames = ramp_frames(&config, DEFAULT_TARGET_BIN, 96);
        let r = run_pipeline(&config, &frames, DEFAULT_TARGET_BIN, 330_000.0, 0.5, 4);
        assert!((r.frame_period_us - 1.0e6 / 330_000.0).abs() < 1e-9);
        assert!((r.fpga_latency_us - 715.0 / 330.0).abs() < 1e-9);
        assert!((r.service_time_us - 713.0 / 330.0).abs() < 1e-9);
        assert!(r.meets_rate);
        assert_eq!(r.drops, 0);
        assert_eq!(r.queue_max, 0);
        assert_eq!(r.frames, r.steps.len());
    }
}
