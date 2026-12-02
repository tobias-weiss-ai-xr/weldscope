//! `fpgasim` — Frostbite-style tile-mesh FFT simulation for WeldScope.
//!
//! ```
//! cargo run -p fpgasim -- --report    # one JSON object on the last line
//! cargo run -p fpgasim                # human-readable summary
//! ```
//!
//! Everything printed here is counted inside a model of a 4×4 tile mesh. It is
//! not silicon, not synthesis and not a measurement.

use num_complex::Complex64;

fn main() {
    let report_requested = std::env::args().any(|a| a == "--report");
    let value = fpgasim::report();

    if report_requested {
        // Exactly one JSON object on the last line — the acceptance gate
        // parses `line.strip().splitlines()[-1]`.
        println!("{value}");
        return;
    }

    let samples = fpgasim::sample_spectrum(0x5EED_2048);
    let single = fpgasim::simulate(std::slice::from_ref(&samples), fpgasim::BASELINE_VARIANT);
    let golden = fpgasim::golden_r2c(&samples);

    println!(
        "WeldScope {}-pt R2C FFT on a {}x{} tile mesh ({} tiles, model — not silicon)",
        fpgasim::N,
        fpgasim::TILE_GRID,
        fpgasim::TILE_GRID,
        fpgasim::TILES
    );
    println!(
        "  butterflies: {} ({} stages x {})",
        fpgasim::BUTTERFLIES, fpgasim::STAGES, fpgasim::BINS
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
        fpgasim::max_abs_error(&single.bins[0], &golden),
        fpgasim::MAX_ABS_ERROR
    );
    println!(
        "  dsp48      : {} ({} real multipliers per tile)",
        fpgasim::DSP_TOTAL, fpgasim::DSP_PER_TILE
    );
    println!(
        "  clock      : {:.0} MHz",
        fpgasim::CLOCK_HZ / 1.0e6
    );
    for row in value["rates"].as_array().expect("rates") {
        println!(
            "  rate {:>6.0} Hz: frame {:>4.1} us, throughput {:>9.0} A-scans/s, latency {:>4.2} us -> {}",
            row["rate_hz"].as_f64().unwrap(),
            row["frame_us"].as_f64().unwrap(),
            row["throughput_ascans_per_s"].as_f64().unwrap(),
            row["latency_us"].as_f64().unwrap(),
            if row["meets_rate"].as_bool().unwrap() { "MET" } else { "MISSED" },
        );
    }
    println!(
        "  deterministic across {} schedule variants: {}",
        value["schedule_variants"],
        value["deterministic"]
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
