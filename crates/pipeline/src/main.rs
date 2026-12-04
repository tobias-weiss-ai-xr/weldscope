//! `pipeline` — the whole chain, from frame arrival to control action, as a
//! report.
//!
//! ```
//! cargo run -q -p pipeline --bin pipeline -- --report   # one JSON object on the last line
//! cargo run -q -p pipeline --bin pipeline -- --api-sweep # API-cost ablation, JSON
//! cargo run -q -p pipeline --bin pipeline               # human-readable summary
//! ```
//!
//! The demo feeds the chain 192 deterministic A-scans of a depth ramp that
//! crosses the target bin (§15's `ramp_frames`, target 300 — the keyhole bin of
//! the crate's own stimulus) at the 250 kHz preset line rate, with a realtime
//! API cost of 0.5 µs per profile and a four-frame queue. The first 79 frames
//! fill the 80-frame feature window of §17's chain and report `warmup`; the
//! frames that close a window get a class, a confidence and a control action.
//!
//! **A model of assumptions, not a sensor, not silicon, not an API
//! implementation and not a weld recipe**: the frames come out of a stimulus
//! generator, the spectrum out of the §10 mesh model, the class out of
//! `ai/weights.json`, the action out of §15's chosen, uncalibrated law, and the
//! sensor, API and downstream latencies are stated assumptions
//! (`pipeline::SENSOR_LATENCY_US`, the run's `api_latency_us`,
//! `pipeline::DOWNSTREAM_LATENCY_US`). Depth is in bins, every latency is in µs,
//! every rate is in Hz, and the action is a model operating point in W and mm/s.
//! The report says so in `units` and `model`.

use fpgasim::control::DEFAULT_TARGET_BIN;

/// Frames of the demo: two full feature windows (80 frames each) plus the tail
/// of a third, so the report shows two verdicts and the warmup that surrounds
/// them — the same stimulus §17's `chain` binary runs.
const DEMO_FRAMES: usize = 192;

/// Line rate of the demo: the 250 kHz preset (`config/presets/coaxial-oct-250khz.json`,
/// 4 µs per A-scan).
const DEMO_SENSOR_RATE_HZ: f64 = 250_000.0;

/// Realtime-API cost of one profile in the demo, in µs — an assumption.
const DEMO_API_LATENCY_US: f64 = 0.5;

/// Frames the demo's realtime queue can hold behind the one being served.
const DEMO_QUEUE_CAP: usize = 4;

fn flag_value(args: &[String], name: &str) -> Option<String> {
    let at = args.iter().position(|a| a == name)?;
    args.get(at + 1).cloned()
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let config = fpgasim::SimConfig::default();
    let target = DEFAULT_TARGET_BIN;
    let frames = fpgasim::control::ramp_frames(&config, target, DEMO_FRAMES);
    // 0.5 µs is the demo's stated assumption, not a measured hop. A real
    // realtime hop is 10-100 µs, which the CLI can now model explicitly.
    let api_latency_us = flag_value(&args, "--api-latency-us")
        .map(|v| v.parse::<f64>().expect("--api-latency-us must be a number"))
        .unwrap_or(DEMO_API_LATENCY_US);
    let report = pipeline::run_pipeline(
        &config,
        &frames,
        target,
        DEMO_SENSOR_RATE_HZ,
        api_latency_us,
        DEMO_QUEUE_CAP,
    );

    if args.iter().any(|a| a == "--api-sweep") {
        // Ablation of the realtime-API assumption, from 0 to an absurd extreme.
        // Each row is the same 80-frame chain with a different per-profile cost.
        // Sound values, not absurd extremes:
        // 0 is the lower bound; 0.5 is the model's original assumption;
        // 2.65 is where api+downstream equals the mesh demand (2.85);
        // 3.8 is the 250 kHz threshold; 10/50/100 are the realistic hop band.
        let values = [
            (0.0, "lower bound (no API cost)"),
            (0.5, "original model assumption"),
            (1.0, "sub-microsecond local hop"),
            (2.0, "sub-microsecond local hop"),
            (2.65, "mesh demand / API balance"),
            (3.8, "250 kHz period threshold"),
            (4.0, "just over the 4 us period"),
            (10.0, "realistic realtime hop"),
            (50.0, "realistic realtime hop"),
            (100.0, "realistic realtime hop"),
            (20_000.0, "LAN HTTP assumption (20 ms)"),
            (50_000.0, "LAN HTTP assumption (50 ms)"),
        ];
        let mut rows = Vec::new();
        for (api_us, why) in values {
            let r = pipeline::run_pipeline(
                &config,
                &frames,
                target,
                DEMO_SENSOR_RATE_HZ,
                api_us,
                DEMO_QUEUE_CAP,
            );
            rows.push(serde_json::json!({
                "api_latency_us": api_us,
                "why": why,
                "service_time_us": r.service_time_us,
                "frame_period_us": r.frame_period_us,
                "meets_rate": r.meets_rate,
                "max_rate_hz": 1.0e6 / r.service_time_us,
                "drops": r.drops,
                "queue_max": r.queue_max,
                "end_to_end_us": r.end_to_end_us(),
            }));
        }
        let sweep = serde_json::json!({
            "sensor_rate_hz": DEMO_SENSOR_RATE_HZ,
            "frame_period_us": 1.0e6 / DEMO_SENSOR_RATE_HZ,
            "queue_cap": DEMO_QUEUE_CAP,
            "frames": DEMO_FRAMES,
            "units": "us (latency), Hz (rate), frames (drops/queue)",
            "model": "model, not silicon",
            "disclaimer": "Model-level only: API cost is a stated assumption, not a benchmark; not silicon, not an API implementation, not a weld recipe.",
            "rows": rows,
        });
        println!("{sweep}");
        return;
    }

    if args.iter().any(|a| a == "--report") {
        // Exactly one JSON object on the last line — the acceptance gate parses
        // the last `{`-prefixed line of stdout.
        let mut json = report.to_json();
        json["queue_cap"] = serde_json::json!(DEMO_QUEUE_CAP);
        json["sensor_latency_model"] = serde_json::json!(
            "exposure + readout estimate, a model assumption — not a measurement"
        );
        println!("{json}");
        return;
    }

    let geom = config.geometry();
    println!(
        "WeldScope whole-chain pipeline: {} A-scans on a {}-pt / {}-tile mesh (model — not silicon)",
        report.frames,
        geom.n,
        geom.tiles
    );
    println!(
        "  stages    : frame arrival -> fpgasim::run_mesh -> realtime API -> chain (features/ai/control)"
    );
    println!("  units     : {}", pipeline::UNITS);
    println!(
        "  sensor    : {} Hz, {:.3} us per frame, exposure + readout {:.1} us (assumption, not a measurement)",
        report.sensor_rate_hz as u64,
        report.frame_period_us,
        report.sensor_latency_us
    );
    println!(
        "  fpga      : {:.3} us ({} clocks at {:.0} MHz — a model count, not silicon)",
        report.fpga_latency_us,
        (report.fpga_latency_us * config.clock_hz * 1.0e-6).round() as u64,
        config.clock_hz * 1.0e-6
    );
    println!(
        "  fpga job  : {:.3} us per frame in steady state ({} clocks — the mesh pipelines, \
                 so this, not the latency, is its demand)",
        report.fpga_service_us,
        (report.fpga_service_us * config.clock_hz * 1.0e-6).round() as u64
    );
    println!(
        "  stages    : mesh {:.3} vs api {:.3} + downstream {:.3} us per frame; the slower, \
                 {:.3} us, is the demand; end to end {:.3} us without queueing",
        report.fpga_service_us,
        report.api_latency_us,
        report.downstream_latency_us,
        report.service_time_us,
        report.end_to_end_us()
    );
    println!(
        "  queue     : capacity {} frames, high-water mark {}, {} dropped",
        DEMO_QUEUE_CAP, report.queue_max, report.drops
    );
    println!(
        "  rate      : {} — service {:.3} us {} a {:.3} us frame, {} drops",
        if report.meets_rate {
            "MEETS the line rate"
        } else {
            "MISSES the line rate"
        },
        report.service_time_us,
        if report.service_time_us <= report.frame_period_us {
            "fits"
        } else {
            "overruns"
        },
        report.frame_period_us,
        report.drops
    );
    println!(
        "  chain     : {} steps, {} classified, {} warmup (window {} frames)",
        report.steps.len(),
        report
            .steps
            .iter()
            .filter(|s| s.class != chain::WARMUP)
            .count(),
        report
            .steps
            .iter()
            .filter(|s| s.class == chain::WARMUP)
            .count(),
        chain::WINDOW
    );
    for s in report.steps.iter().filter(|s| s.class != chain::WARMUP) {
        println!(
            "  frame {:>3} : peak bin {:>4} (|z| = {:.3}) -> {:<11} conf={:.3} -> {:.0} W, {:.1} mm/s, defect {}",
            s.frame,
            s.peak_bin,
            s.peak_amp,
            s.class,
            s.confidence,
            s.action.laser_power_w,
            s.action.speed_mm_s,
            s.action.defect.as_deref().unwrap_or("none")
        );
    }
    println!(
        "  stimulus  : {} frames walking the +-{}-bin ramp span around target bin {} (a stimulus, not a weld pool)",
        DEMO_FRAMES,
        fpgasim::control::RAMP_SPAN_BINS,
        target
    );
    println!("  ({})", pipeline::MODEL);
}
