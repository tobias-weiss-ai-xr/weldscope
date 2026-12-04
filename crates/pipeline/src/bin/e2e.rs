//! `e2e` — run one seam closed loop and report what happened.
//!
//! ```text
//! cargo run -q -p pipeline --bin e2e -- --scenario thickness-step --controller p --report
//! cargo run -q -p pipeline --bin e2e -- --list
//! ```
//!
//! `--scenario <name>` picks a seam out of `config/scenarios/`, `--controller
//! open|p|pi` picks what closes the loop (default `p`), `--loop-latency-us <us>`
//! adds an extra per-window delay (default [`pipeline::FPGA_LOOP_LATENCY_US`],
//! the published whole-chain figure), and `--report` prints **one JSON object on
//! the last line** — the acceptance gate parses it. Without `--report` the same
//! run prints a human-readable summary.
//!
//! **Model-level only. Not a weld recipe, not silicon, not real sensor data.**
//! The plant is a three-anchor map with a quarter-power shape, the gains are
//! chosen and uncalibrated, the laser lag is a labelled assumption, and every
//! KPI is a *relative* statement between controllers — never a predicted weld
//! penetration. The report says so in `disclaimer`, `model` and `units`.

use std::path::Path;
use std::process::exit;

use pipeline::{
    reference_recipe, run_closed_loop, Controller, LoopConfig, Scenario, FPGA_LOOP_LATENCY_US,
};

/// Repository root, resolved from this crate's manifest directory so the binary
/// finds its config no matter which directory it is started from.
fn repo_root() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
}

const USAGE: &str = "e2e — one seam, closed loop, honest KPIs (a model, not silicon)

USAGE:
    e2e [--scenario <name>] [--controller open|p|pi]
        [--loop-latency-us <us>] [--report]
    e2e --list

FLAGS:
    --scenario <name>        seam to run (config/scenarios/<name>.json);
                             default: thickness-step
    --controller <c>         open | p | pi  (default: p)
    --loop-latency-us <us>   extra loop delay per control window
                             (default: 6.86 us, the published whole-chain figure;
                              0 for the FPGA-only comparison)
    --report                 print one JSON object on the last line
    --list                   print the scenarios the model knows
    -h, --help               this text

Model-level only: not a weld recipe, not silicon, not real sensor data.
Every KPI is a relative statement between controllers, not a predicted penetration.
";

fn main() {
    let mut scenario_name: Option<String> = None;
    let mut controller = Controller::P;
    let mut loop_latency_us = FPGA_LOOP_LATENCY_US;
    let mut report = false;

    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--scenario" => scenario_name = Some(need(&args, &mut i, "--scenario")),
            "--controller" => {
                let raw = need(&args, &mut i, "--controller");
                controller = Controller::parse(&raw).unwrap_or_else(|| {
                    eprintln!("e2e: --controller must be open, p or pi, got '{raw}'");
                    exit(2);
                });
            }
            "--loop-latency-us" => {
                let raw = need(&args, &mut i, "--loop-latency-us");
                loop_latency_us = raw.parse::<f64>().unwrap_or_else(|_| {
                    eprintln!("e2e: --loop-latency-us must be a number, got '{raw}'");
                    exit(2);
                });
            }
            "--report" => report = true,
            "--list" => {
                println!("scenarios in {}:", Scenario::dir(repo_root()).display());
                for name in Scenario::available(repo_root()) {
                    let s = Scenario::load(&name, repo_root());
                    println!("  {name:<16} joint {:<14} {:>5.0} ms  {:>4.1} mm", s.joint, s.duration_s * 1e3, s.seam_mm);
                }
                return;
            }
            "-h" | "--help" => {
                print!("{USAGE}");
                return;
            }
            other => {
                eprintln!("e2e: unknown flag '{other}'\n\n{USAGE}");
                exit(2);
            }
        }
        i += 1;
    }

    let name = scenario_name.unwrap_or_else(|| "thickness-step".to_string());
    let scenario = Scenario::load(&name, repo_root());
    let joint = sim::Joint::load(&scenario.joint, repo_root());
    let config = LoopConfig::new(reference_recipe());
    let run = run_closed_loop(&config, &joint, &scenario, controller, loop_latency_us);

    if report {
        // Exactly one JSON object on the last line — the gate parses it.
        println!("{}", run.to_json());
        return;
    }

    println!(
        "WeldScope e2e: seam '{}' on the {} joint, controller {} (a model — not silicon)",
        run.scenario, run.joint, run.controller.as_str()
    );
    println!(
        "  seam      : {} A-scans = {} control windows of {} frames, {:.3} us per window",
        run.samples,
        run.windows,
        run.window_frames,
        config.window_s() * 1e6
    );
    println!(
        "  loop      : latency {:.2} us = {} extra windows; chain end to end {:.2} us, {} drops",
        run.loop_latency_us,
        run.latency_windows,
        run.pipeline.end_to_end_us(),
        run.pipeline.drops
    );
    println!(
        "  plant     : d_ss(P, v) = k P^{} (v/v_a)^{} clamped to the joint; tau_up = d_ss/v*, tau_down = {:.0} us",
        run_kpis_p(),
        run_kpis_v(),
        5.5e-5 * 1e6
    );
    println!(
        "  KPIs      : in_tolerance {:.3}, mean |error| {:.1} um, saturation {:.3}, peak T {:.1} degC, verdict {}",
        run.in_tolerance_frac,
        run.mean_abs_error_um,
        run.saturation_frac,
        run.peak_temp_c,
        run.verdict.as_str()
    );
    println!("  samples   : {}", run.samples);
    println!("  sources   : {}", run.sources.join(", "));
    println!("  ({})", pipeline::DISCLAIMER);
}

fn need<'a>(args: &'a [String], i: &mut usize, flag: &str) -> String {
    *i += 1;
    match args.get(*i) {
        Some(v) => v.clone(),
        None => {
            eprintln!("e2e: {flag} needs a value\n\n{USAGE}");
            exit(2);
        }
    }
}

fn run_kpis_p() -> f64 {
    sim::PlantConstants::from_sources(sim::Sources::load()).depth_exponent_p
}

fn run_kpis_v() -> f64 {
    sim::PlantConstants::from_sources(sim::Sources::load()).speed_exponent
}
