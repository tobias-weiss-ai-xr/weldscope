//! `e2e` — run one seam closed loop and report what happened.
//!
//! ```text
//! cargo run -q -p pipeline --bin e2e -- --scenario thickness-step --controller p --report
//! cargo run -q -p pipeline --bin e2e -- --scenario spatter --spatter-trials 3 --spatter-seed 17 --report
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
//! `--physical` swaps the plant: the loop closes through the **reduced-order
//! physical model** of `crates/multiphysics` (`StationModel`: a 1-D thermal
//! field, a melt front with its latent-heat sink, and the optical keyhole at the
//! boiling isotherm) instead of the empirical depth map. The chain, the
//! controller, the actuator, the window logic and the KPI definitions are the
//! same code, and only the source of the depth changes. The report names its
//! plant (`model: "multiphysics"`, `plant`, `physical: true`) and carries the
//! physical model's own disclaimer. It is a **comparison, not a replacement**:
//! the default stays the empirical map, because the physical model's keyhole
//! depth is anchored on no measured cross-section and its KPIs are therefore not
//! comparable with the map's (`docs/design-fpga-ai.md` §22).
//!
//! **Model-level only. Not a weld recipe, not silicon, not real sensor data.**
//! The default plant is a three-anchor map with a quarter-power shape, the gains
//! are chosen and uncalibrated, the laser lag is a labelled assumption, and
//! every KPI is a *relative* statement between controllers — never a predicted
//! weld penetration. The physical model is reduced-order and predicts no
//! penetration either. The report says so in `disclaimer`, `model` and `units`.

use std::path::Path;
use std::process::exit;

use pipeline::{
    reference_recipe, run_closed_loop, run_http_trials, run_natural_trials, run_spatter_trials,
    Controller, HttpApiModel, LoopConfig, PlantKind, Scenario, FPGA_LOOP_LATENCY_US,
    NATURAL_DETECTOR_FACTOR_BAND, NATURAL_SECONDARY_BAND, NATURAL_SURFACE_BAND,
    SPATTER_FACTOR_BAND,
};

/// Repository root, resolved from this crate's manifest directory so the binary
/// finds its config no matter which directory it is started from.
fn repo_root() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
}

const USAGE: &str = "e2e — one seam, closed loop, honest KPIs (a model, not silicon)

USAGE:
    e2e [--scenario <name>] [--controller open|p|pi]
        [--loop-latency-us <us>] [--physical] [--report]
    e2e --scenario <name> --http-min-ms <ms> --http-max-ms <ms>
        [--http-drop <p>] [--http-noise-um <um>] [--http-power-offset-w <w>]
        [--trials <n>] [--seed <n>] --report
    e2e --scenario <name> --natural-trials <n> [--natural-seed <n>] --report
    e2e --scenario <name> --spatter-trials <n> [--spatter-seed <n>] --report
    e2e --list

FLAGS:
    --scenario <name>        seam to run (config/scenarios/<name>.json);
                             default: thickness-step
    --physical               close the loop through the reduced-order physical
                             model (crates/multiphysics) instead of the empirical
                             depth map; the same chain, controller, actuator and
                             window logic. A comparison, not a replacement: the
                             model's keyhole depth is anchored on no measured
                             cross-section, so its KPIs are its own and are not
                             comparable with the default's. It predicts no
                             penetration and validates no hardware. The natural-,
                             spatter- and HTTP-trial operating points do not take
                             it: they are written against the map.
    --controller <c>         open | p | pi  (default: p)
    --loop-latency-us <us>   extra loop delay per control window
                             (default: 6.86 us, the published local-endpoint figure;
                              0 for the FPGA-only comparison)
    --http-min-ms <ms>       LAN HTTP minimum request/response latency
    --http-max-ms <ms>       LAN HTTP maximum request/response latency
    --http-drop <p>          probability a window's action is lost (default 0.05)
    --http-noise-um <um>     measurement-noise amplitude (default 20 um)
    --http-power-offset-w <w> command-error amplitude (default 10 W)
    --trials <n>             Monte Carlo trials (default 5)
    --seed <n>               random seed (default 7)
    --natural-trials <n>     natural-variability trials: different sensor seed,
                             surface/secondary reflector fractions and detector
                             floor on the same seam (deterministic per-trial
                             interpolation, no new RNG)
    --natural-seed <n>       first seed for natural trials (default 17)
    --spatter-trials <n>     spatter-sensitivity trials: the amplitude and the
                             frequency of every scheduled spatter/instability
                             excursion scaled across 0.5x..1.5x of the scenario
                             file's own figures on the same seam (deterministic
                             per-trial interpolation, no new RNG); the scenario
                             must carry a spatter or instability disturbance
    --spatter-seed <n>       sensor seed, held fixed across spatter trials so only
                             the excursion moves (default: the reference recipe's
                             own seed, so the 1.0x trial is the default run)
    --report                 print one JSON object on the last line
    --list                   print the scenarios the model knows
    -h, --help               this text

Model-level only: not a weld recipe, not silicon, not real sensor data.
Every KPI is a relative statement between controllers, not a predicted penetration.
--physical is a reduced-order physical model, not a validated CFD/FEA simulation.
";

fn main() {
    let mut scenario_name: Option<String> = None;
    let mut controller = Controller::P;
    let mut loop_latency_us = FPGA_LOOP_LATENCY_US;
    let mut report = false;
    let mut http_min_ms: Option<f64> = None;
    let mut http_max_ms: Option<f64> = None;
    let mut http_drop = 0.05;
    let mut http_noise_um = 20.0;
    let mut http_power_offset_w = 10.0;
    let mut trials = 5usize;
    let mut seed = 7u64;
    let mut physical = false;
    let mut natural_trials: Option<usize> = None;
    let mut natural_seed = 17u64;
    let mut spatter_trials: Option<usize> = None;
    // The reference recipe's own seed, so the middle (1.0x) spatter trial is the
    // deterministic default run and the audit is a band around it.
    let mut spatter_seed = u64::from(reference_recipe().seed);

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
            "--http-min-ms" => {
                let raw = need(&args, &mut i, "--http-min-ms");
                http_min_ms = Some(raw.parse::<f64>().unwrap_or_else(|_| {
                    eprintln!("e2e: --http-min-ms must be a number, got '{raw}'");
                    exit(2);
                }));
            }
            "--http-max-ms" => {
                let raw = need(&args, &mut i, "--http-max-ms");
                http_max_ms = Some(raw.parse::<f64>().unwrap_or_else(|_| {
                    eprintln!("e2e: --http-max-ms must be a number, got '{raw}'");
                    exit(2);
                }));
            }
            "--http-drop" => {
                let raw = need(&args, &mut i, "--http-drop");
                http_drop = raw.parse::<f64>().unwrap_or_else(|_| {
                    eprintln!("e2e: --http-drop must be a number, got '{raw}'");
                    exit(2);
                });
            }
            "--http-noise-um" => {
                let raw = need(&args, &mut i, "--http-noise-um");
                http_noise_um = raw.parse::<f64>().unwrap_or_else(|_| {
                    eprintln!("e2e: --http-noise-um must be a number, got '{raw}'");
                    exit(2);
                });
            }
            "--http-power-offset-w" => {
                let raw = need(&args, &mut i, "--http-power-offset-w");
                http_power_offset_w = raw.parse::<f64>().unwrap_or_else(|_| {
                    eprintln!("e2e: --http-power-offset-w must be a number, got '{raw}'");
                    exit(2);
                });
            }
            "--trials" => {
                let raw = need(&args, &mut i, "--trials");
                trials = raw.parse::<usize>().unwrap_or_else(|_| {
                    eprintln!("e2e: --trials must be an integer, got '{raw}'");
                    exit(2);
                });
            }
            "--seed" => {
                let raw = need(&args, &mut i, "--seed");
                seed = raw.parse::<u64>().unwrap_or_else(|_| {
                    eprintln!("e2e: --seed must be an integer, got '{raw}'");
                    exit(2);
                });
            }
            "--natural-trials" => {
                let raw = need(&args, &mut i, "--natural-trials");
                natural_trials = Some(raw.parse::<usize>().unwrap_or_else(|_| {
                    eprintln!("e2e: --natural-trials must be an integer, got '{raw}'");
                    exit(2);
                }));
            }
            "--natural-seed" => {
                let raw = need(&args, &mut i, "--natural-seed");
                natural_seed = raw.parse::<u64>().unwrap_or_else(|_| {
                    eprintln!("e2e: --natural-seed must be an integer, got '{raw}'");
                    exit(2);
                });
            }
            "--spatter-trials" => {
                let raw = need(&args, &mut i, "--spatter-trials");
                spatter_trials = Some(raw.parse::<usize>().unwrap_or_else(|_| {
                    eprintln!("e2e: --spatter-trials must be an integer, got '{raw}'");
                    exit(2);
                }));
            }
            "--spatter-seed" => {
                let raw = need(&args, &mut i, "--spatter-seed");
                spatter_seed = raw.parse::<u64>().unwrap_or_else(|_| {
                    eprintln!("e2e: --spatter-seed must be an integer, got '{raw}'");
                    exit(2);
                });
            }
            "--physical" => physical = true,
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
    let mut config = LoopConfig::new(reference_recipe());
    // The plant is the one thing --physical changes: everything downstream of it
    // (the chain, the controller, the actuator, the window logic, the KPIs) is
    // the same code, and the report names the plant it ran on.
    config.plant = if physical {
        PlantKind::Physical
    } else {
        PlantKind::Map
    };

    // Three separate operating points, one per run: they answer different
    // questions and their reports are not comparable row for row.
    let modes = [
        ("--natural-trials", natural_trials.is_some()),
        ("--spatter-trials", spatter_trials.is_some()),
        ("--http-min-ms", http_min_ms.is_some()),
    ];
    let active: Vec<&str> = modes.iter().filter(|(_, on)| *on).map(|(f, _)| *f).collect();
    if active.len() > 1 {
        eprintln!(
            "e2e: {} are separate operating points; run one at a time",
            active.join(" and ")
        );
        exit(2);
    }
    // The trial audits are written against the empirical map: their "what varied
    // and what was held fixed" lines, and their summaries, name the map's plant.
    // Refused rather than run, so a physical trial can never report itself as a
    // map one (or the other way round).
    if physical && !active.is_empty() {
        eprintln!(
            "e2e: --physical runs the single-seam operating point and does not take {}; \
             run the trial audits without it",
            active.join(" and ")
        );
        exit(2);
    }

    if let Some(n) = spatter_trials {
        let summary =
            run_spatter_trials(&config, &joint, &scenario, controller, n, spatter_seed);
        if report {
            println!("{}", summary.to_json());
            return;
        }
        println!(
            "WeldScope spatter-sensitivity e2e: seam '{}' on the {} joint, controller {} (a model — not silicon)",
            scenario.name, joint.name, controller.as_str()
        );
        println!(
            "  trials    : {} — pass {} / scrap {}, blow-through {}, temp exceeded {}",
            summary.trials, summary.pass, summary.scrap, summary.blow_through, summary.temp_exceeded
        );
        println!(
            "  KPIs      : in_tolerance {:.3} (min {:.3}, max {:.3}), confidence {:.4} (min {:.4}, max {:.4}), mean |error| {:.1} um",
            summary.mean_in_tolerance_frac, summary.min_in_tolerance_frac,
            summary.max_in_tolerance_frac, summary.mean_confidence,
            summary.min_confidence, summary.max_confidence, summary.mean_abs_error_um
        );
        // What each trial actually ran: the excursion's amplitude and frequency,
        // i.e. the two model choices this audit sweeps (no draw, no new RNG).
        for row in &summary.rows {
            println!(
                "  trial {}   : amp_um {:.1} ({:.2}x), freq_hz {:.0} ({:.2}x)",
                row["trial"], row["amp_um"], row["amp_factor"],
                row["freq_hz"], row["freq_factor"]
            );
        }
        println!(
            "  varied    : spatter amp_um and freq_hz, {}x..{}x of the scenario file's own figures \
             (model choices, not measured spatter statistics)",
            SPATTER_FACTOR_BAND.0, SPATTER_FACTOR_BAND.1
        );
        println!("  fixed     : plant map, controller, actuator, sensor seed {spatter_seed}");
        return;
    }

    if let Some(n) = natural_trials {
        let summary = run_natural_trials(&config, &joint, &scenario, controller, n, natural_seed);
        if report {
            println!("{}", summary.to_json());
            return;
        }
        println!(
            "WeldScope natural-variability e2e: seam '{}' on the {} joint, controller {} (a model — not silicon)",
            scenario.name, joint.name, controller.as_str()
        );
        println!(
            "  trials    : {} — pass {} / scrap {}, blow-through {}, temp exceeded {}",
            summary.trials, summary.pass, summary.scrap, summary.blow_through, summary.temp_exceeded
        );
        println!(
            "  KPIs      : in_tolerance {:.3} (min {:.3}, max {:.3}), confidence {:.4} (min {:.4}, max {:.4}), mean |error| {:.1} um",
            summary.mean_in_tolerance_frac, summary.min_in_tolerance_frac,
            summary.max_in_tolerance_frac, summary.mean_confidence,
            summary.min_confidence, summary.max_confidence, summary.mean_abs_error_um
        );
        // What the trials varied, per trial: the seed and the three realism
        // assumptions the audit interpolates (no draw, no new RNG).
        for row in &summary.rows {
            println!(
                "  trial {}   : seed {}, surface_amp {}, secondary_amp {}, detector floor {}",
                row["trial"], row["seed"], row["surface_amp"],
                row["secondary_amp"], row["detector_noise_amp"]
            );
        }
        println!(
            "  varied    : sensor seed, surface_amp {}..{}, secondary_amp {}..{}, detector floor {}x..{}x (model bands, not measurements)",
            NATURAL_SURFACE_BAND.0, NATURAL_SURFACE_BAND.1,
            NATURAL_SECONDARY_BAND.0, NATURAL_SECONDARY_BAND.1,
            NATURAL_DETECTOR_FACTOR_BAND.0, NATURAL_DETECTOR_FACTOR_BAND.1
        );
        return;
    }

    if let Some(min_ms) = http_min_ms {
        let api = HttpApiModel {
            min_ms,
            max_ms: http_max_ms.unwrap_or(min_ms),
            drop_prob: http_drop,
            noise_um: http_noise_um,
            power_offset_w: http_power_offset_w,
            seed,
        };
        let summary = run_http_trials(&config, &joint, &scenario, controller, api.clone(), trials);
        if report {
            println!("{}", summary.to_json());
            return;
        }
        println!(
            "WeldScope HTTP e2e: seam '{}' on the {} joint, controller {} (a model — not silicon)",
            scenario.name, joint.name, controller.as_str()
        );
        println!(
            "  HTTP      : {:.0}..{:.0} ms per window, drop {:.2}, noise {:.0} um, command error {:.0} W",
            api.min_ms, api.max_ms, api.drop_prob, api.noise_um, api.power_offset_w
        );
        println!(
            "  trials    : {} — pass {} / scrap {}, blow-through {}, temp exceeded {}",
            summary.trials, summary.pass, summary.scrap, summary.blow_through, summary.temp_exceeded
        );
        println!(
            "  KPIs      : in_tolerance {:.3} (min {:.3}, max {:.3}), mean |error| {:.1} um, mean peak T {:.1} degC, drops {:.3}",
            summary.mean_in_tolerance_frac, summary.min_in_tolerance_frac,
            summary.max_in_tolerance_frac, summary.mean_abs_error_um,
            summary.mean_peak_temp_c, summary.drop_frac
        );
        return;
    }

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
    match run.station.as_ref() {
        // The physical model reports its own two depths, and keeps them apart:
        // the OCT observes the keyhole, not the melt pool.
        Some(station) => {
            println!(
                "  plant     : multiphysics — 1-D thermal field, melt front with its latent-heat \
                 sink, keyhole = the boiling isotherm ({} cells, joint {:.0}+{:.0} um)",
                multiphysics_cells(),
                station.joint_um.0,
                station.joint_um.1
            );
            println!(
                "  depths    : keyhole {:.0} um, melt pool {:.0} um, melt film {:.0} um, \
                 solved peak T {:.0} degC, blow-through {}",
                station.keyhole_depth_um,
                station.melt_pool_depth_um,
                station.melt_film_depth_um,
                station.peak_temperature_c,
                station.blow_through
            );
            println!(
                "  note      : these depths are this model's own, anchored on no measured \
                 cross-section; they predict no weld penetration"
            );
        }
        None => println!(
            "  plant     : d_ss(P, v) = k P^{} (v/v_a)^{} clamped to the joint; tau_up = d_ss/v*, tau_down = {:.0} us",
            run_kpis_p(),
            run_kpis_v(),
            5.5e-5 * 1e6
        ),
    }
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
    println!("  ({})", run.disclaimer());
}

/// Depth cells of the physical model's field, for the human-readable summary.
fn multiphysics_cells() -> usize {
    multiphysics::StationModel::alcu_tab().field().cells()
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
