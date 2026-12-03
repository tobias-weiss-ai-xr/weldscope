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
//! camera ----> FPGA -----------> realtime API ----> chain / features / ai / control
//! frame i     run_mesh           api_latency_us    chain::run_chain
//! at          BASELINE_VARIANT   per profile       (§17: one ChainStep per frame)
//! i * 1e6      latency_clocks
//! / rate_hz    / clock_hz
//! ```
//!
//! [`run_pipeline`] runs that once and returns one [`PipelineReport`]: the four
//! latencies, the service time they add up to, and the queue that forms when
//! the service time exceeds the frame period. Nothing here is a measurement:
//! the frames come out of `fpgasim::control::ramp_frames`, the spectrum out of
//! the §10 mesh model, the class out of `ai/weights.json`, the action out of
//! §15's chosen, uncalibrated law, and **every latency below is either counted
//! by the mesh model or a stated assumption** (see "Units and assumptions").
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
//!   gives the clocks of one isolated A-scan, and
//!   `fpga_latency_us = latency_clocks / clock_hz * 1e6`. It is a *model*
//!   count, not silicon.
//! * **API** ([`PipelineReport::api_latency_us`]) is the caller's stated cost
//!   of one realtime-API profile, in µs. An assumption, supplied per run.
//! * **Downstream** ([`DOWNSTREAM_LATENCY_US`] = 0.2 µs) is the assumed cost
//!   of §17's `chain::run_chain` (spectrum → profile → features → ai →
//!   control) for one frame. An assumption: the crate measures nothing, and
//!   0.2 µs is not a benchmark of that Rust code.
//! * **Queue**: one server, FIFO, service time
//!   `fpga + api + downstream` per frame. A frame that arrives while the
//!   previous service is still running waits; when `queue_cap` frames are
//!   already waiting, the newcomer is **dropped** (counted, never served, and
//!   it consumes no server time). `queue_max` is the high-water mark of frames
//!   *waiting* (a frame being served is not waiting), so `queue_max <=
//!   queue_cap` always. [`PipelineReport::meets_rate`] is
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

/// One whole-chain run: the four latencies, the service time, the queue and
/// §17's per-frame steps.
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
    /// Realtime-API cost of one profile, in µs (an input, an assumption).
    pub api_latency_us: f64,
    /// Downstream `chain::run_chain` cost of one frame, in µs
    /// ([`DOWNSTREAM_LATENCY_US`], an assumption).
    pub downstream_latency_us: f64,
    /// `fpga + api + downstream`, in µs: what one frame costs the server.
    pub service_time_us: f64,
    /// High-water mark of frames *waiting* in the queue (never above the
    /// queue capacity, and 0 whenever the chain keeps up).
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
    /// `sensor_latency_us + service_time_us`, **excluding** any queue wait.
    /// The sensor term is an assumption and the rest is counted by the model.
    pub fn end_to_end_us(&self) -> f64 {
        self.sensor_latency_us + self.service_time_us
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

    // API + downstream: one service per frame.
    let downstream_latency_us = DOWNSTREAM_LATENCY_US;
    let service_time_us = fpga_latency_us + api_latency_us + downstream_latency_us;

    // The queue, over the arrival times the sensor model implies.
    let (queue_max, drops) =
        simulate_queue(frames.len(), frame_period_us, service_time_us, queue_cap);

    // §17's chain: one step per frame, whatever the queue did.
    let steps = chain::run_chain(config, frames, target_bin);

    PipelineReport {
        frames: frames.len(),
        sensor_rate_hz,
        frame_period_us,
        sensor_latency_us: SENSOR_LATENCY_US,
        fpga_latency_us,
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

/// The queue of one FIFO server fed by `frames` frames `frame_period_us` apart,
/// each costing `service_time_us`: returns `(queue_max, drops)`.
///
/// A frame is dropped — counted, never served, and it consumes no server time —
/// when `queue_cap` frames are already waiting at the instant it arrives. A
/// frame that finds the server idle never queues, so a capacity of zero drops
/// only the frames that arrive behind a busy server.
fn simulate_queue(
    frames: usize,
    frame_period_us: f64,
    service_time_us: f64,
    queue_cap: usize,
) -> (usize, usize) {
    // Finish times of the frames in the system: the oldest is being served,
    // the rest are waiting behind it.
    let mut in_system: VecDeque<f64> = VecDeque::new();
    let mut free_at = 0.0f64;
    let mut queue_max = 0usize;
    let mut drops = 0usize;

    for i in 0..frames {
        let arrival = i as f64 * frame_period_us;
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
        queue_max = queue_max.max(in_system.len().saturating_sub(1));
    }

    (queue_max, drops)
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
        // 96 frames of section 15's ramp: long enough for a 312 kHz backlog to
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
    fn three_twelve_khz_misses_the_rate_and_drops() {
        let r = default_run(fpgasim::RATE_ICI_HZ, 4);
        assert_eq!(r.frame_period_us, 1.0e6 / 312_000.0);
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
            let r = small_run(1_000_000.0, 0.5, cap);
            assert!(
                r.service_time_us > r.frame_period_us,
                "the load must overrun for this test to say anything"
            );
            assert!(
                r.queue_max <= cap,
                "queue_max {} above the capacity {cap}",
                r.queue_max
            );
            assert!(r.drops > 0, "capacity {cap} still overruns at 1 MHz");
            assert!(r.drops <= previous, "a wider queue cannot drop more");
            previous = r.drops;
        }
        // Capacity 0 keeps nothing: only the frame being served is in the
        // system, so every frame that arrives behind a busy server is dropped
        // (here every other one — the service is ~1.7 us against a 1 us frame).
        let r = small_run(1_000_000.0, 0.5, 0);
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
        let d = default_run(fpgasim::RATE_ICI_HZ, 0);
        assert!(d.drops > 0);
        assert_eq!(d.frames, d.steps.len());
    }

    #[test]
    fn service_time_is_the_sum_of_the_three_stages() {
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
        assert!(
            (r.service_time_us - (r.fpga_latency_us + 0.75 + DOWNSTREAM_LATENCY_US)).abs() < 1e-12
        );
        assert!((r.end_to_end_us() - (r.sensor_latency_us + r.service_time_us)).abs() < 1e-12);
        // The FPGA term is the mesh's own clock count, in us at the config's
        // clock - an isolated A-scan, as `fpgasim::simulate` measures it.
        let single = run_mesh(&config, std::slice::from_ref(&frames[0]), BASELINE_VARIANT);
        assert_eq!(
            r.fpga_latency_us,
            single.clocks as f64 / config.clock_hz * 1.0e6
        );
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

    #[test]
    fn the_queue_model_is_one_fifo_server() {
        // Hand-checked: 5 frames, 1 us apart, 2.5 us of service each. Frame 0
        // is served at once (0 -> 2.5); frames 1 and 2 arrive while it runs and
        // wait; frame 3 arrives after frame 0 retired, so one frame is waiting
        // and it is served; frame 4 finds two frames waiting and is dropped at
        // capacity 2.
        assert_eq!(simulate_queue(5, 1.0, 2.5, 2), (2, 1));
        // The same load, one frame of slack: nothing is dropped, and the
        // high-water mark is the whole backlog.
        assert_eq!(simulate_queue(5, 1.0, 2.5, 3), (3, 0));
        // A server that keeps up never queues, at any capacity.
        assert_eq!(simulate_queue(6, 4.0, 3.0, 0), (0, 0));
        // A server that never keeps up drops everything but the first frame.
        assert_eq!(simulate_queue(5, 1.0, 10.0, 0), (0, 4));
        assert_eq!(simulate_queue(0, 4.0, 3.0, 4), (0, 0));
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

    /// Optimised 330 MHz / 330 kHz variant: the same 715-clock task graph at a
    /// higher clock closes the 330 kHz frame period with a 0.5 us API.
    #[test]
    fn optimised_330_mhz_meets_330_khz() {
        let config = SimConfig::default().with_clock_hz(330.0e6);
        let frames = ramp_frames(&config, DEFAULT_TARGET_BIN, 96);
        let r = run_pipeline(&config, &frames, DEFAULT_TARGET_BIN, 330_000.0, 0.5, 4);
        assert!((r.frame_period_us - 1.0e6 / 330_000.0).abs() < 1e-9);
        assert!((r.fpga_latency_us - 715.0 / 330.0).abs() < 1e-9);
        assert!((r.service_time_us - (715.0 / 330.0 + 0.5 + 0.2)).abs() < 1e-9);
        assert!(r.meets_rate);
        assert_eq!(r.drops, 0);
        assert_eq!(r.queue_max, 0);
        assert_eq!(r.frames, r.steps.len());
    }

}
