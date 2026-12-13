//! Integration tests of the batched fibre/EtherCAT depth transport model.
//!
//! The model is a model: these tests pin its arithmetic (batch size at
//! 250 kHz, effective update rate, labelled link latency) and the two claims
//! the design rests on — batching leaves the per-A-scan latency alone, and the
//! link's update rate is far below the 250 kHz local loop. No network trace is
//! involved: the bytes come from the `Frame` codec in this crate.

use io::transport::{batch_depth_frames, DepthBatch, TransportModel};
use io::{codec, Frame, FrameType, HDR_LEN};

fn depth_frames(n: usize, m: &TransportModel) -> Vec<Frame> {
    (0..n)
        .map(|i| {
            let depth = vec![0.002 * i as f32; m.depth_values_per_ascan];
            Frame::new(
                FrameType::DepthTrace,
                i as u64,
                (i as f64 * m.ascan_period_us() * 1000.0) as u64,
                codec::depth_enc(&depth),
            )
        })
        .collect()
}

/// Batching at the labelled 100 µs cycle moves nothing in the per-A-scan
/// latency: the local figure is the same for one A-scan and for a full batch,
/// and the transport terms stay separate and additive.
#[test]
fn batching_keeps_the_per_ascan_latency() {
    let m = TransportModel::labelled();
    let frames = depth_frames(m.batch_size(), &m);
    let (batches, skipped) = batch_depth_frames(&frames, &m);
    assert_eq!(skipped, 0);
    assert_eq!(batches.len(), 1);
    let b = &batches[0];
    assert_eq!(b.len(), 25);
    assert_eq!(b.per_ascan_latency_us, m.per_ascan_latency_us());
    assert_eq!(
        b.per_ascan_latency_us,
        io::transport::LOCAL_ASCAN_LATENCY_US
    );
    assert_eq!(
        b.delivery_latency_us,
        b.per_ascan_latency_us + b.wait_us + b.link_latency_us
    );
    assert_eq!(b.wait_us, m.cycle_us);
    assert_eq!(b.link_latency_us, io::transport::LINK_LATENCY_US);
    // a single A-scan, batched alone, costs exactly the same to produce
    let (solo, _) = batch_depth_frames(&frames[..1], &m);
    assert_eq!(solo[0].per_ascan_latency_us, b.per_ascan_latency_us);
}

/// Across the whole labelled 50–100 µs band the link updates at 10–20 kHz:
/// one to two orders of magnitude below the 250 kHz loop it cannot close.
#[test]
fn update_rate_stays_below_the_250khz_loop() {
    let m = TransportModel::labelled();
    let mut prev = f64::INFINITY;
    for step in 0..=10 {
        let cycle = 50.0 + 5.0 * step as f64;
        let swept = m.with_cycle_us(cycle);
        assert!(swept.update_rate_hz() < io::transport::ASCAN_RATE_HZ);
        assert!(!swept.closes_ascan_loop());
        assert!(swept.update_rate_hz() >= 10_000.0 && swept.update_rate_hz() <= 20_000.0);
        assert!(
            swept.update_rate_hz() <= prev,
            "a longer cycle cannot update faster"
        );
        prev = swept.update_rate_hz();
    }
    assert_eq!(m.rate_ratio(), 25.0);
}

/// The batches are the codec's frames: the wire buffer decodes back to the
/// same 25 depth envelopes, byte for byte, and the batch fits its cycle.
#[test]
fn batch_wire_bytes_roundtrip_and_fit_the_cycle() {
    let m = TransportModel::labelled();
    let frames = depth_frames(25, &m);
    let (batches, _) = batch_depth_frames(&frames, &m);
    let wire = batches[0].encode_all();
    assert_eq!(wire.len(), 25 * (HDR_LEN + 2 + 4));
    assert!(wire.starts_with(&io::MAGIC));
    let back = DepthBatch::decode_all(&wire).expect("batch wire buffer must decode");
    assert_eq!(back.len(), 25);
    for (x, y) in frames.iter().zip(back) {
        assert_eq!((y.ty, y.seq, y.ts_ns), (x.ty, x.seq, x.ts_ns));
        assert_eq!(codec::depth_dec(&y.payload), codec::depth_dec(&x.payload));
    }
    assert_eq!(m.serialization_us(), 60.0);
    assert!(m.batch_fits_cycle());
    // raw spectra would not: the link carries depth values, not spectra
    assert!(m.raw_spectrum_serialization_us() > m.cycle_us);
    assert_eq!(m.name(), "fibre-ethercat-batched-depth");
}
