//! `fpgasim` — Frostbite-style tile-mesh FFT simulation for WeldScope.
//!
//! ```
//! cargo run -p fpgasim --bin fpgasim -- --report    # one JSON object on the last line
//! cargo run -p fpgasim --bin fpgasim                # human-readable summary
//! ```
//!
//! Everything printed here is counted inside a model of a tile mesh. It is
//! not silicon, not synthesis and not a measurement. The shape is
//! [`fpgasim::SimConfig`]: `--report` prints the default (2048 points,
//! 4×4 mesh).

use num_complex::Complex64;

fn main() {
    let report_requested = std::env::args().any(|a| a == "--report");
    let config = fpgasim::SimConfig::default();
    let report = fpgasim::simulate(&config);
    let value = report.to_json();

    if report_requested {
        // Exactly one JSON object on the last line — the acceptance gate
        // parses `line.strip().splitlines()[-1]`.
        println!("{value}");
        return;
    }

    let geom = config.geometry();
    let samples = config.samples();
    let single = fpgasim::run_mesh(&config, std::slice::from_ref(&samples), fpgasim::BASELINE_VARIANT);

    println!(
        "WeldScope {}-pt R2C FFT on a {}x{} tile mesh ({} tiles, model — not silicon)",
        geom.n,
        geom.tile_grid,
        geom.tile_grid,
        geom.tiles
    );
    println!(
        "  butterflies: {} ({} stages x {})",
        geom.butterflies, geom.stages, geom.bins
    );
    println!(
        "  one A-scan : {} clocks, {} stolen, {} idle tile-clocks, {} cross-tile reads",
        single.clocks, single.stolen, single.idle, single.remote_reads
    );
    println!(
        "  utilization: {:.1}%  (max {} stages in flight in one clock)",
        single.utilization() * 100.0,
        single.max_stage_spread
    );
    println!(
        "  golden     : max |mesh - realfft| = {:.3e} (bound {:.0e})",
        report.max_abs_error,
        fpgasim::MAX_ABS_ERROR
    );
    println!(
        "  dsp48      : {} ({} real multipliers per tile)",
        report.dsp, config.dsp_per_tile
    );
    println!("  clock      : {:.0} MHz", config.clock_hz / 1.0e6);
    for row in &report.rates {
        println!(
            "  rate {:>6.0} Hz: frame {:>4.1} us, throughput {:>9.0} A-scans/s, latency {:>4.2} us -> {}",
            row.rate_hz,
            row.frame_us,
            row.throughput_ascans_per_s,
            row.latency_us,
            if row.meets_rate { "MET" } else { "MISSED" },
        );
    }
    println!(
        "  deterministic across {} schedule variants: {}",
        report.schedule_variants, report.deterministic
    );

    // First bins, so a reader can eyeball the transform.
    let bins: Vec<&Complex64> = single.bins[0].iter().take(4).collect();
    print!("  bins 0..4: ");
    for b in bins {
        print!("{b:.4} ");
    }
    println!();
    println!("  (model simulation: not synthesis, not hardware, f64 arithmetic)");
}
