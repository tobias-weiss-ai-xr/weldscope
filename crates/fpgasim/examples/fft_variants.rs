//! FFT design-space sweep: tiles × clock against the 250 kHz preset, to find
//! where the transform is cheap *and* fast enough. Model numbers, not silicon.
//! `cargo run -q -p fpgasim --example fft_variants`
use fpgasim::area::estimate;
use fpgasim::{simulate, SimConfig};

fn main() {
    println!(
        "{:>5} {:>6} {:>7} {:>9} {:>8} {:>7} {:>6} {:>6} {:>8} {:>5}",
        "tiles", "dsp", "clocks", "lat_clk", "lat_us", "util", "lut", "ff", "thr/s", "ok250"
    );
    for tiles in [4usize, 8, 16, 32] {
        for mhz in [250.0f64, 300.0, 330.0, 400.0, 500.0] {
            let c = SimConfig::default()
                .with_tiles(tiles)
                .with_clock_hz(mhz * 1e6)
                .with_rate_hz(250_000.0);
            let r = simulate(&c);
            let a = estimate(&c);
            println!(
                "{:>5} {:>6} {:>7} {:>9} {:>8.2} {:>7.3} {:>6} {:>6} {:>8.0} {:>5}",
                tiles,
                r.dsp,
                r.clocks,
                r.latency_clocks,
                r.latency_clocks as f64 / c.clock_hz * 1e6,
                r.utilisation,
                a.lut as usize,
                a.ff as usize,
                c.clock_hz / r.clocks as f64,
                if c.clock_hz / r.clocks as f64 >= 250_000.0 {
                    "yes"
                } else {
                    "no"
                }
            );
        }
    }
}
