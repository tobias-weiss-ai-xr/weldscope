//! Report of the batched fibre/EtherCAT depth transport model
//! (`fibre-ethercat-batched-depth`, `io::transport::MODEL_NAME`).
//!
//! Prints the labelled operating point, the batch size at 250 kHz, the
//! effective update rate and the byte budget, and the boundary: the link
//! carries batched depth values on a 50–100 µs cycle and cannot close the
//! 4 µs per-A-scan loop. This is a model built from labelled constants and the
//! `Frame` codec — not a network trace, not silicon, not a measurement, and it
//! predicts no weld penetration.
//!
//! Run: `cargo run -q -p io --example transport_report`

use io::transport::{batch_depth_frames, DepthBatch, TransportModel, MODEL_NAME};
use io::{codec, Frame, FrameType};

fn main() {
    let m = TransportModel::labelled();
    println!(
        "WeldScope depth transport model: {MODEL_NAME} (v{})",
        m.version()
    );
    println!(
        "  local loop: {} A-scans/s = {:.2} us per A-scan (FPGA/SoC-local)",
        thousands(m.ascan_rate_hz),
        m.ascan_period_us()
    );
    println!(
        "  link cycle: {:.0} us (labelled band {:.0}-{:.0} us)",
        m.cycle_us,
        io::transport::LINK_CYCLE_MIN_US,
        io::transport::LINK_CYCLE_MAX_US
    );
    println!(
        "  link latency: {:.0} us (labelled assumption: one cycle + {:.0} us forwarding)",
        m.link_latency_us,
        io::transport::FORWARDING_US
    );
    println!();
    println!("  cycle_us  ascans/cycle  batch  update_Hz  ratio_vs_250kHz  wire_bytes  wire_us  keeps_up");
    for step in 0..=10 {
        let s = m.with_cycle_us(50.0 + 5.0 * step as f64);
        println!(
            "{:9.1} {:13.1} {:6} {:10.0} {:16.1} {:11} {:8.1} {:9}",
            s.cycle_us,
            s.ascans_per_cycle(),
            s.batch_size(),
            s.update_rate_hz(),
            s.rate_ratio(),
            s.batch_wire_bytes(),
            s.serialization_us(),
            if s.keeps_up() { "yes" } else { "no" },
        );
    }
    println!();
    let frames: Vec<Frame> = (0..25)
        .map(|i| {
            Frame::new(
                FrameType::DepthTrace,
                i,
                i * 4000,
                codec::depth_enc(&[0.001 * i as f32]),
            )
        })
        .collect();
    let (batches, skipped) = batch_depth_frames(&frames, &m);
    let b = &batches[0];
    println!(
        "  one 100 us cycle: {} depth frames, {} skipped, {} wire bytes",
        b.len(),
        skipped,
        b.wire_bytes
    );
    println!(
        "  per-A-scan latency (local, unchanged by batching): {:.2} us",
        b.per_ascan_latency_us
    );
    println!(
        "  delivery latency (local + cycle wait + link):       {:.2} us",
        b.delivery_latency_us
    );
    println!("  loop periods late: {:.0} x 4 us", m.loop_periods_late());
    println!(
        "  raw 2048-bin spectra instead: {} bytes = {:.0} us of wire (does not fit the cycle)",
        m.raw_spectrum_batch_wire_bytes(),
        m.raw_spectrum_serialization_us()
    );
    // the wire buffer is the codec's own envelope stream
    let wire = b.encode_all();
    let back = DepthBatch::decode_all(&wire).expect("batch wire buffer must decode");
    println!(
        "  wire roundtrip: {} bytes -> {} DepthTrace frames, byte-identical payloads: {}",
        wire.len(),
        back.len(),
        back.iter()
            .zip(b.frames.iter())
            .all(|(x, y)| x.seq == y.seq && x.payload == y.payload)
    );
    println!();
    println!(
        "The {} loop closes FPGA/SoC-locally; the batched fibre/EtherCAT link",
        thousands(m.ascan_rate_hz)
    );
    println!(
        "updates at {} and cannot close the 4 us per-A-scan loop.",
        thousands(m.update_rate_hz())
    );
    println!("Model only: not a network trace, not silicon, not a measurement,");
    println!("no predicted weld penetration. See docs/transport.md.");
}

/// `250000.0 -> "250 000"` (space-separated thousands, no locale, no dep).
fn thousands(v: f64) -> String {
    let digits = format!("{v:.0}");
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(' ');
        }
        out.push(c);
    }
    out
}
