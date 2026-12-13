//! `fpgasim` — Frostbite-style tile-mesh FFT simulation for WeldScope.
//!
//! ```
//! cargo run -p fpgasim --bin fpgasim -- --report    # one JSON object on the last line
//! cargo run -p fpgasim --bin fpgasim -- --area      # the calibrated area estimate, as JSON
//! cargo run -p fpgasim --bin fpgasim -- --quant     # the fixed-point gate, as JSON
//! cargo run -p fpgasim --bin fpgasim -- --control   # the closed loop on a depth ramp, as JSON
//! cargo run -p fpgasim --bin fpgasim -- --uncertainty # the clock/latency/rate bands, as JSON
//! cargo run -p fpgasim --bin fpgasim -- --sweep      # the tiles × clock design space, as JSON
//! cargo run -p fpgasim --bin fpgasim                # human-readable summary
//! ```
//!
//! Everything printed here is counted inside a model of a tile mesh. It is
//! not silicon, not synthesis and not a measurement. The shape is
//! [`fpgasim::SimConfig`]: `--report` prints the default (2048 points,
//! 4×4 mesh), including its `network` (routed tile-network traffic, counted)
//! and `power` (activity weighed into relative model units, never watts);
//! `--quant` prints the fixed-point arithmetic path's error against the same
//! golden; `--control` prints the laser actions the closed loop asks for on a
//! synthetic depth ramp (a control law on simulated profiles — no plant, no
//! weld recipe); `--uncertainty` prints those point outputs as intervals
//! (clock, latency, rate, effective rate).

use num_complex::Complex64;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let config = fpgasim::SimConfig::default();

    // One JSON object, same last-line contract as `--report`. The area
    // estimate needs no simulation, so it never runs the mesh.
    if args.iter().any(|a| a == "--area") {
        println!("{}", fpgasim::area::estimate(&config).to_json());
        return;
    }

    // The fixed-point path against the f64 golden: widths, measured error,
    // bound and verdict. Also no mesh run — `quant` is arithmetic only.
    if args.iter().any(|a| a == "--quant") {
        let samples = config.samples();
        println!("{}", fpgasim::quant::quantization_report(&config, &samples));
        return;
    }

    // The design-space view: the FFT at 4/8/16/32 tiles × 250…500 MHz
    // against the 250 kHz preset, one JSON row per design point.
    if args.iter().any(|a| a == "--sweep") {
        println!("{}", fpgasim::sweep_json());
        return;
    }

    // The uncertainty view: the same point outputs as intervals — the clock
    // envelope, the latency recomputed at both of its ends, and the two rate
    // bands (nominal and effective). One mesh run, for the clock count.
    if args.iter().any(|a| a == "--uncertainty") {
        let u = fpgasim::bands(&config, fpgasim::uncertainty::EFFECTIVE_RATE_LOW_HZ);
        println!("{}", u.to_json());
        return;
    }

    // The closed loop: one action per A-scan on a deterministic depth ramp
    // that crosses the target bin. One mesh run over the whole sequence, then
    // one `control::step` per frame's depth profile.
    if args.iter().any(|a| a == "--control") {
        let target = fpgasim::control::DEFAULT_TARGET_BIN;
        let frames = fpgasim::control::ramp_frames(&config, target, fpgasim::control::RAMP_FRAMES);
        let actions = fpgasim::closed_loop(&config, &frames, target);
        println!("{}", fpgasim::control::summary(&actions));
        return;
    }

    let report = fpgasim::simulate(&config);
    let value = report.to_json();

    if args.iter().any(|a| a == "--report") {
        // Exactly one JSON object on the last line — the acceptance gate
        // parses `line.strip().splitlines()[-1]`.
        println!("{value}");
        return;
    }

    let geom = config.geometry();
    let samples = config.samples();
    let single = fpgasim::run_mesh(
        &config,
        std::slice::from_ref(&samples),
        fpgasim::BASELINE_VARIANT,
    );

    println!(
        "WeldScope {}-pt R2C FFT on a {}x{} tile mesh ({} tiles, model — not silicon)",
        geom.n, geom.tile_grid, geom.tile_grid, geom.tiles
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
    println!(
        "  fixed point: max |i16/i32 fft - f64 golden| = {:.3e} (bound {:.0e}) — arithmetic model, not silicon",
        fpgasim::quantization_error(&config, &samples),
        fpgasim::quant::MAX_QUANT_ERROR
    );
    let net = &report.network;
    println!(
        "  network    : {} hops over {} directed links, {} link conflicts, longest route {} hops, busy {} clocks (traffic model, not a NoC)",
        net.hops,
        net.link_load.len(),
        net.conflicts,
        net.max_hops,
        net.network_clocks
    );
    let power = &report.power;
    println!(
        "  power      : {:.1} relative model units (dynamic {:.1}, static {:.1}) from {} DSP mults, {}+{} BRAM accesses, {} hops, {} idle tile-clocks (model weights, not watts)",
        power.total_units,
        power.dynamic_units,
        power.static_units,
        power.dsp_multiplies,
        power.bram_reads,
        power.bram_writes,
        power.network_hops,
        power.idle_tile_clocks
    );
    let area = fpgasim::area::estimate(&config);
    println!(
        "  area est.  : {:.0} LUT [{:.0}..{:.0}], {:.0} FF [{:.0}..{:.0}], {} BRAM36 (estimate, not synthesis)",
        area.lut,
        area.lut_band.0,
        area.lut_band.1,
        area.ff,
        area.ff_band.0,
        area.ff_band.1,
        area.bram36
    );
    println!("  clock      : {:.0} MHz", config.clock_hz / 1.0e6);
    let u = fpgasim::bands(&config, fpgasim::uncertainty::EFFECTIVE_RATE_LOW_HZ);
    println!(
        "  uncertainty: clock {:.0}..{:.0} MHz, latency {:.2}..{:.2} us, rate {:.0}..{:.0} kHz, effective rate {:.0}..{:.0} kHz (bands on literature anchors and a stated clock limit — not a measurement)",
        u.clock_band.low / 1.0e6,
        u.clock_band.high / 1.0e6,
        u.latency_band.low,
        u.latency_band.high,
        u.rate_band.low / 1.0e3,
        u.rate_band.high / 1.0e3,
        u.effective_rate_band.low / 1.0e3,
        u.effective_rate_band.high / 1.0e3,
    );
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

    // The control link: what the closed loop asks for on this very A-scan.
    let profile = fpgasim::depth_profile(single.spectrum(0)).expect("default spectrum");
    let action = fpgasim::step(
        &profile,
        fpgasim::control::DEFAULT_TARGET_BIN,
        fpgasim::control::BASE_POWER_W,
        fpgasim::control::BASE_SPEED_MM_S,
    );
    println!(
        "  control    : peak bin {} vs target {} -> {:.0} W, {:.1} mm/s, defect {} (control law on a model profile, not a weld recipe)",
        profile.peak_bin,
        fpgasim::control::DEFAULT_TARGET_BIN,
        action.laser_power_w,
        action.speed_mm_s,
        action.defect.as_deref().unwrap_or("none")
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
