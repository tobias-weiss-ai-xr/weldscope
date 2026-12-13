//! Batched fibre/EtherCAT depth transport — a deterministic **model**, not a
//! hardware claim.
//!
//! What this module answers: the FPGA/SoC-local loop closes 250 kHz (one
//! A-scan per 4 µs), while a fibre/EtherCAT link carries **batched** depth
//! values on a 50–100 µs cycle and therefore cannot close a 4 µs per-A-scan
//! loop. The model is arithmetic on labelled constants plus the existing
//! [`Frame`] codec: it builds real `DepthTrace` envelopes so the byte budget is
//! the codec's byte budget, and it invents no network trace.
//!
//! What it is not (see `docs/transport.md`):
//!
//! * **not a network trace** — no EtherCAT frame, no fibre link and no host
//!   stack was captured; every timing figure is a labelled assumption or a
//!   published specification figure, never a WeldScope measurement;
//! * **not silicon** — no bitstream, no timing closure, no PHY;
//! * **not a weld recipe** and it predicts no weld penetration.
//!
//! Constants carry their provenance in the doc comments; the corresponding
//! ledger keys live in `config/sources.json` (`ethercat.*`, `api.*`).

use crate::{codec, Frame, FrameType, HDR_LEN};

/// Name of this transport model, as the docs and the gate refer to it.
pub const MODEL_NAME: &str = "fibre-ethercat-batched-depth";

/// Version of the model's constant set (bump when a labelled constant moves).
pub const MODEL_VERSION: u8 = 1;

/// A-scan rate the FPGA/SoC-local loop closes: the 250 kHz preset
/// (`config/presets/coaxial-oct-250khz.json`, `physics.ascan_rate_hz`).
/// Kind: `sourced` (preset / line-camera class), not measured here.
pub const ASCAN_RATE_HZ: f64 = 250_000.0;

/// One A-scan period at [`ASCAN_RATE_HZ`]: `1e6 / 250 000 = 4 µs`.
/// Kind: `derived` (pure arithmetic).
pub const ASCAN_PERIOD_US: f64 = 1_000_000.0 / ASCAN_RATE_HZ;

/// Nominal fibre/EtherCAT link cycle. Kind: `assumption` — the EtherCAT
/// operating band is 50–100 µs (ledger `ethercat.cycle_us_min`,
/// `ethercat.cycle_us_typical`); 100 µs is the typical cycle, not a measured
/// weld-station cycle.
pub const LINK_CYCLE_US: f64 = 100.0;

/// Lower end of the labelled link-cycle band. Kind: `assumption`.
pub const LINK_CYCLE_MIN_US: f64 = 50.0;

/// Upper end of the labelled link-cycle band. Kind: `assumption`.
pub const LINK_CYCLE_MAX_US: f64 = 100.0;

/// Forwarding term added to one cycle to get the link latency: PHY
/// (≤500 ns) + slave forwarding (~450 ns, Prytz 2008,
/// `doi:10.1109/ETFA.2008.4638425`) + jitter budget (≤1 µs), rounded up to a
/// whole microsecond. Kind: `assumption` (specification figures, not a
/// measurement of our link).
pub const FORWARDING_US: f64 = 1.0;

/// One-way latency of a batched frame across the link, at the nominal cycle:
/// one cycle plus the forwarding term. Kind: `assumption` (labelled, see
/// [`FORWARDING_US`]).
pub const LINK_LATENCY_US: f64 = LINK_CYCLE_US + FORWARDING_US;

/// Wire rate of the link: 100BASE-TX EtherCAT, 100 Mbit/s. Kind: `sourced`
/// (fieldbus specification), used only for the byte budget.
pub const LINK_RATE_BPS: f64 = 100_000_000.0;

/// FPGA/SoC-local per-A-scan production latency: the tandem model of
/// `docs/design-fpga-ai.md` §18 (2.86 µs mesh + 0.5 µs local endpoint API +
/// 0.2 µs downstream). Kind: `assumption` (model count, not silicon timing).
pub const LOCAL_ASCAN_LATENCY_US: f64 = 3.56;

/// How many depth values the batched link carries per A-scan: one compact
/// depth value, not a raw spectrum (`docs/design-station.md` §4).
pub const DEPTH_VALUES_PER_ASCAN: usize = 1;

/// Raw samples per A-scan in the 250 kHz preset; used only for the
/// "raw spectra do not fit" side of the byte budget.
pub const RAW_BINS_PER_ASCAN: usize = 2048;

/// The transport model: a labelled operating point plus the arithmetic it
/// implies. Deterministic, no I/O, no clock.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TransportModel {
    /// A-scan rate the local loop closes (Hz).
    pub ascan_rate_hz: f64,
    /// Link cycle, i.e. one batched update every `cycle_us` (µs).
    pub cycle_us: f64,
    /// Labelled one-way link latency (µs).
    pub link_latency_us: f64,
    /// Wire rate of the link (bit/s), for the byte budget only.
    pub link_rate_bps: f64,
    /// Local per-A-scan production latency (µs), unchanged by batching.
    pub local_latency_us: f64,
    /// Depth values carried per A-scan.
    pub depth_values_per_ascan: usize,
}

impl TransportModel {
    /// The documented operating point: 250 kHz local loop, 100 µs link cycle,
    /// 101 µs labelled link latency, 100 Mbit/s wire.
    pub fn labelled() -> Self {
        TransportModel {
            ascan_rate_hz: ASCAN_RATE_HZ,
            cycle_us: LINK_CYCLE_US,
            link_latency_us: LINK_LATENCY_US,
            link_rate_bps: LINK_RATE_BPS,
            local_latency_us: LOCAL_ASCAN_LATENCY_US,
            depth_values_per_ascan: DEPTH_VALUES_PER_ASCAN,
        }
    }

    /// Same model at another labelled link cycle; the link latency follows the
    /// cycle (one cycle + the forwarding term), so a swept cycle is a swept
    /// latency and never a silent re-labelling.
    pub fn with_cycle_us(mut self, cycle_us: f64) -> Self {
        self.cycle_us = cycle_us;
        self.link_latency_us = cycle_us + FORWARDING_US;
        self
    }

    /// The model's name (`MODEL_NAME`).
    pub fn name(&self) -> &'static str {
        MODEL_NAME
    }

    /// Version of the constant set.
    pub fn version(&self) -> u8 {
        MODEL_VERSION
    }

    /// Period of one A-scan at the local loop rate (µs): 4 µs at 250 kHz.
    pub fn ascan_period_us(&self) -> f64 {
        1_000_000.0 / self.ascan_rate_hz
    }

    /// A-scans produced during one link cycle, fractional: 25 at 100 µs,
    /// 12.5 at 50 µs. Kind: `derived`.
    pub fn ascans_per_cycle(&self) -> f64 {
        self.cycle_us / self.ascan_period_us()
    }

    /// Batch size: whole A-scans per link cycle (floor of
    /// [`ascans_per_cycle`](Self::ascans_per_cycle)). 25 at the nominal cycle,
    /// 12 at 50 µs.
    pub fn batch_size(&self) -> usize {
        self.ascans_per_cycle().floor() as usize
    }

    /// Effective update rate of the link: one batched update per cycle, so
    /// `1e6 / cycle_us` — 10 kHz at 100 µs, 20 kHz at 50 µs.
    pub fn update_rate_hz(&self) -> f64 {
        1_000_000.0 / self.cycle_us
    }

    /// How many times slower than the local loop the link updates:
    /// `250 000 / 10 000 = 25` at the nominal cycle.
    pub fn rate_ratio(&self) -> f64 {
        self.ascan_rate_hz / self.update_rate_hz()
    }

    /// Aggregate A-scan rate the batches carry: `batch_size * update_rate`,
    /// 250 kHz at the nominal cycle (the bandwidth is there; the latency is
    /// not).
    pub fn carried_rate_hz(&self) -> f64 {
        self.batch_size() as f64 * self.update_rate_hz()
    }

    /// Does the link deliver one update per A-scan period? Never true inside
    /// the 50–100 µs band: that is the whole point of the model.
    pub fn closes_ascan_loop(&self) -> bool {
        self.update_rate_hz() + 1e-9 >= self.ascan_rate_hz
    }

    /// Can the batching keep up with the arrival rate, i.e. does one batch per
    /// cycle hold every A-scan of that cycle? True at 100 µs (25 of 25), false
    /// at 50 µs (12 of 12.5).
    pub fn keeps_up(&self) -> bool {
        self.batch_size() as f64 + 1e-9 >= self.ascans_per_cycle()
    }

    /// A-scans of backlog accumulated per cycle when the batch cannot hold a
    /// full cycle: 0 at 100 µs, 0.5 at 50 µs.
    pub fn backlog_per_cycle_ascans(&self) -> f64 {
        (self.ascans_per_cycle() - self.batch_size() as f64).max(0.0)
    }

    /// Payload bytes of one batched A-scan on the wire, from the codec:
    /// `HDR_LEN + depth_enc(values).len()`.
    pub fn wire_bytes_per_ascan(&self) -> usize {
        HDR_LEN + self.depth_payload_bytes()
    }

    /// `codec::depth_enc` payload size for one A-scan's depth values.
    fn depth_payload_bytes(&self) -> usize {
        let values = vec![0.0f32; self.depth_values_per_ascan];
        codec::depth_enc(&values).len()
    }

    /// Wire bytes of one full batch: `batch_size * wire_bytes_per_ascan`.
    pub fn batch_wire_bytes(&self) -> usize {
        self.batch_size() * self.wire_bytes_per_ascan()
    }

    /// Time the batch occupies the wire at [`LINK_RATE_BPS`]: 750 bytes at
    /// 100 Mbit/s is 60 µs. A budget figure, not an added latency term — the
    /// cycle already contains the transmission.
    pub fn serialization_us(&self) -> f64 {
        (self.batch_wire_bytes() * 8) as f64 / self.link_rate_bps * 1e6
    }

    /// Fraction of the cycle the batch's transmission occupies (0.6 at the
    /// nominal cycle).
    pub fn utilisation(&self) -> f64 {
        self.serialization_us() / self.cycle_us
    }

    /// Does the batch fit its own cycle on the wire? Depth values do; raw
    /// spectra do not (see [`raw_spectrum_batch_wire_bytes`]).
    pub fn batch_fits_cycle(&self) -> bool {
        self.serialization_us() <= self.cycle_us
    }

    /// Wire bytes one A-scan would need if the link carried raw 2048-bin
    /// spectra instead of compact depth values: `24 + 2 + 4096 = 4122` bytes.
    /// Kind: `derived` (codec arithmetic).
    pub fn raw_spectrum_bytes_per_ascan(&self) -> usize {
        let bins = vec![0.0f32; RAW_BINS_PER_ASCAN];
        HDR_LEN + codec::spectrum_enc(&bins).len()
    }

    /// Wire bytes a whole batch would need with raw spectra: 25 × 4122 =
    /// 103 050 bytes, i.e. 8.24 ms of wire at 100 Mbit/s. Derived; the reason
    /// the link carries depth values and not spectra.
    pub fn raw_spectrum_batch_wire_bytes(&self) -> usize {
        self.batch_size() * self.raw_spectrum_bytes_per_ascan()
    }

    /// Time that raw-spectrum batch would occupy the wire (µs).
    pub fn raw_spectrum_serialization_us(&self) -> f64 {
        (self.raw_spectrum_batch_wire_bytes() * 8) as f64 / self.link_rate_bps * 1e6
    }

    /// **Per-A-scan latency: the local production latency, and batching does
    /// not change it.** Batch size, cycle and link latency are transport
    /// terms; they delay when a value is *seen*, never how long it took to
    /// *make* it.
    pub fn per_ascan_latency_us(&self) -> f64 {
        self.local_latency_us
    }

    /// Worst-case batching wait: a value produced just after a cycle boundary
    /// waits one whole cycle before its batch leaves.
    pub fn batch_wait_us(&self) -> f64 {
        self.cycle_us
    }

    /// When a depth value is usable at the far end: local production + batch
    /// wait + link latency. 204.56 µs at the nominal cycle.
    pub fn delivery_latency_us(&self) -> f64 {
        self.per_ascan_latency_us() + self.batch_wait_us() + self.link_latency_us
    }

    /// How many 4 µs loop periods late a delivered value is: ~51 at the
    /// nominal cycle.
    pub fn loop_periods_late(&self) -> f64 {
        self.delivery_latency_us() / self.ascan_period_us()
    }
}

/// One batched link cycle: the frames it carries and the transport terms it
/// adds. `frames` are the codec's own [`Frame`]s; nothing is re-encoded into a
/// private format. `Frame` carries no `PartialEq`, so a batch is compared
/// through its wire bytes (`encode_all`), which is the stronger statement.
#[derive(Clone, Debug)]
pub struct DepthBatch {
    /// Cycle index of this batch (0-based).
    pub index: usize,
    /// Link cycle the batch occupies (µs).
    pub cycle_us: f64,
    /// The `DepthTrace` frames of this batch, in arrival order.
    pub frames: Vec<Frame>,
    /// Wire bytes of the batch: `frames.iter().map(encode().len()).sum()`.
    pub wire_bytes: usize,
    /// Time the batch occupies the wire (µs).
    pub serialization_us: f64,
    /// Per-A-scan production latency (µs) — independent of this batch's size.
    pub per_ascan_latency_us: f64,
    /// Worst-case wait for the cycle boundary (µs).
    pub wait_us: f64,
    /// Labelled one-way link latency (µs).
    pub link_latency_us: f64,
    /// Local + wait + link (µs).
    pub delivery_latency_us: f64,
}

impl DepthBatch {
    /// Number of A-scans (frames) in this batch.
    pub fn len(&self) -> usize {
        self.frames.len()
    }

    /// True when the batch carries no frame (an empty trailing cycle).
    pub fn is_empty(&self) -> bool {
        self.frames.is_empty()
    }

    /// The batch on the wire: every frame encoded with `Frame::encode` and
    /// concatenated, exactly as a byte-oriented link would ship it.
    pub fn encode_all(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.wire_bytes);
        for f in &self.frames {
            out.extend_from_slice(&f.encode());
        }
        out
    }

    /// Walk a concatenated wire buffer back into frames with `Frame::decode`.
    /// Returns `None` if the buffer is not a whole number of valid envelopes.
    pub fn decode_all(buf: &[u8]) -> Option<Vec<Frame>> {
        let mut out = Vec::new();
        let mut off = 0usize;
        while off < buf.len() {
            let f = Frame::decode(&buf[off..])?;
            off += HDR_LEN + f.payload.len();
            out.push(f);
        }
        Some(out)
    }
}

/// Split `DepthTrace` frames into one batch per link cycle, at most
/// `model.batch_size()` frames each, in arrival order, and drop nothing.
/// Frames of another type (spectra, verdicts, hello/bye) are not depth
/// transport: they are skipped and counted in the second return value.
pub fn batch_depth_frames(frames: &[Frame], model: &TransportModel) -> (Vec<DepthBatch>, usize) {
    let mut batches: Vec<DepthBatch> = Vec::new();
    let chunk = model.batch_size().max(1);
    for group in frames.iter().filter(|f| f.ty == FrameType::DepthTrace) {
        if batches.is_empty() || batches.last().is_some_and(|b| b.len() >= chunk) {
            batches.push(DepthBatch {
                index: batches.len(),
                cycle_us: model.cycle_us,
                frames: Vec::new(),
                wire_bytes: 0,
                serialization_us: 0.0,
                per_ascan_latency_us: model.per_ascan_latency_us(),
                wait_us: model.batch_wait_us(),
                link_latency_us: model.link_latency_us,
                delivery_latency_us: model.delivery_latency_us(),
            });
        }
        let b = batches.last_mut().expect("a batch was just pushed");
        b.wire_bytes += HDR_LEN + group.payload.len();
        b.frames.push(group.clone());
    }
    for b in &mut batches {
        b.serialization_us = (b.wire_bytes * 8) as f64 / model.link_rate_bps * 1e6;
    }
    let skipped = frames.len() - batches.iter().map(|b| b.len()).sum::<usize>();
    (batches, skipped)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn depth_frames(n: usize, model: &TransportModel) -> Vec<Frame> {
        (0..n)
            .map(|i| {
                let values = vec![0.001 * i as f32; model.depth_values_per_ascan];
                Frame::new(
                    FrameType::DepthTrace,
                    i as u64,
                    (i as f64 * model.ascan_period_us()) as u64 * 1000,
                    codec::depth_enc(&values),
                )
            })
            .collect()
    }

    /// The nominal operating point: 25 A-scans of 4 µs per 100 µs cycle, one
    /// update per cycle.
    #[test]
    fn labelled_cycle_batches_25_ascans_at_250khz() {
        let m = TransportModel::labelled();
        assert_eq!(m.name(), MODEL_NAME);
        assert_eq!(m.ascan_period_us(), 4.0);
        assert_eq!(m.ascans_per_cycle(), 25.0);
        assert_eq!(m.batch_size(), 25);
        assert_eq!(m.cycle_us, LINK_CYCLE_US);
        assert_eq!(m.link_latency_us, LINK_LATENCY_US);
    }

    /// Batching changes *when* a value is seen, never *how long it took to
    /// make* it: the per-A-scan latency is the local latency for every cycle
    /// in the labelled band and every batch size.
    #[test]
    fn batching_does_not_change_the_per_ascan_latency() {
        let m = TransportModel::labelled();
        for cycle in [50.0f64, 62.5, 100.0] {
            let swept = m.with_cycle_us(cycle);
            assert_eq!(
                swept.per_ascan_latency_us(),
                m.per_ascan_latency_us(),
                "cycle {cycle} µs must not change the per-A-scan latency"
            );
            assert_eq!(swept.per_ascan_latency_us(), LOCAL_ASCAN_LATENCY_US);
            for batch in [1usize, 2, 12, 25] {
                let mut b = DepthBatch {
                    index: 0,
                    cycle_us: cycle,
                    frames: Vec::new(),
                    wire_bytes: 0,
                    serialization_us: 0.0,
                    per_ascan_latency_us: m.per_ascan_latency_us(),
                    wait_us: swept.batch_wait_us(),
                    link_latency_us: swept.link_latency_us,
                    delivery_latency_us: 0.0,
                };
                b.frames = depth_frames(batch, &m);
                b.per_ascan_latency_us = m.per_ascan_latency_us();
                assert_eq!(b.len(), batch);
                assert_eq!(b.per_ascan_latency_us, LOCAL_ASCAN_LATENCY_US);
                // the transport terms stay additive and separate
                let want = b.per_ascan_latency_us + b.wait_us + b.link_latency_us;
                assert_eq!(swept.delivery_latency_us(), want);
                assert!(
                    b.wait_us > 0.0 && b.link_latency_us > 0.0,
                    "the batch must carry its own wait and link terms"
                );
            }
        }
        // and batching never makes a value arrive before it was produced
        assert!(m.delivery_latency_us() > m.per_ascan_latency_us());
    }

    /// The link's effective update rate is far below the 250 kHz loop, for
    /// every cycle in the labelled band and far outside it.
    #[test]
    fn effective_update_rate_is_below_250khz() {
        let m = TransportModel::labelled();
        assert_eq!(m.update_rate_hz(), 10_000.0);
        assert!(m.update_rate_hz() < m.ascan_rate_hz);
        assert!(!m.closes_ascan_loop());
        assert_eq!(m.rate_ratio(), 25.0);
        for cycle in [50.0f64, 62.5, 80.0, 100.0, 250.0, 1000.0] {
            let swept = m.with_cycle_us(cycle);
            assert!(
                swept.update_rate_hz() < ASCAN_RATE_HZ,
                "a {cycle} µs cycle must update below 250 kHz"
            );
            assert!(!swept.closes_ascan_loop());
        }
        // even the fastest labelled cycle is an order of magnitude too slow
        let fastest = m.with_cycle_us(LINK_CYCLE_MIN_US);
        assert_eq!(fastest.update_rate_hz(), 20_000.0);
        assert_eq!(fastest.rate_ratio(), 12.5);
        // and no cycle inside the band can hold one A-scan's 4 µs period
        assert!(LINK_CYCLE_MIN_US > ASCAN_PERIOD_US);
    }

    /// A 50 µs cycle is the band's fast end: 12 whole A-scans of 12.5, so the
    /// batcher falls half an A-scan behind every cycle.
    #[test]
    fn fifty_microsecond_cycle_holds_12_and_falls_behind() {
        let m = TransportModel::labelled().with_cycle_us(LINK_CYCLE_MIN_US);
        assert_eq!(m.ascans_per_cycle(), 12.5);
        assert_eq!(m.batch_size(), 12);
        assert!(!m.keeps_up());
        assert_eq!(m.backlog_per_cycle_ascans(), 0.5);
        assert_eq!(m.carried_rate_hz(), 240_000.0);
        let nominal = TransportModel::labelled();
        assert!(nominal.keeps_up());
        assert_eq!(nominal.backlog_per_cycle_ascans(), 0.0);
        assert_eq!(nominal.carried_rate_hz(), 250_000.0);
    }

    /// The batches are the codec's own frames: concatenated envelopes decode
    /// back to the same frames, nothing is lost, nothing is re-formatted.
    #[test]
    fn batched_frames_roundtrip_through_the_frame_codec() {
        let m = TransportModel::labelled();
        let frames = depth_frames(103, &m);
        let (batches, skipped) = batch_depth_frames(&frames, &m);
        assert_eq!(skipped, 0);
        assert_eq!(batches.len(), 5); // 25, 25, 25, 25, 3
        assert!(batches[..4].iter().all(|b| b.len() == 25));
        assert_eq!(batches[4].len(), 3);
        for (i, b) in batches.iter().enumerate() {
            assert_eq!(b.index, i);
            assert_eq!(b.cycle_us, m.cycle_us);
            assert_eq!(
                b.wire_bytes,
                b.frames.iter().map(|f| f.encode().len()).sum::<usize>()
            );
            let wire = b.encode_all();
            assert_eq!(wire.len(), b.wire_bytes);
            let back = DepthBatch::decode_all(&wire).expect("wire buffer must decode");
            assert_eq!(back.len(), b.len());
            for (x, y) in b.frames.iter().zip(back) {
                assert_eq!(y.ty, FrameType::DepthTrace);
                assert_eq!(y.seq, x.seq);
                assert_eq!(y.ts_ns, x.ts_ns);
                assert_eq!(y.payload, x.payload);
            }
        }
        // no A-scan is dropped by batching
        assert_eq!(batches.iter().map(|b| b.len()).sum::<usize>(), frames.len());
        assert!(DepthBatch::decode_all(&[0x57]).is_none());
    }

    /// The byte budget is honest: compact depth values fit their cycle, raw
    /// 2048-bin spectra do not — which is why the link carries depth values.
    #[test]
    fn depth_batch_fits_the_cycle_raw_spectra_do_not() {
        let m = TransportModel::labelled();
        assert_eq!(m.wire_bytes_per_ascan(), HDR_LEN + 2 + 4); // 30 bytes
        assert_eq!(m.batch_wire_bytes(), 25 * 30);
        assert_eq!(m.serialization_us(), 60.0);
        assert!(m.batch_fits_cycle());
        assert_eq!(m.utilisation(), 0.6);
        // raw spectra: 25 * (24 + 2 + 4096) bytes, 8.24 ms of wire
        assert_eq!(
            m.raw_spectrum_bytes_per_ascan(),
            HDR_LEN + 2 + 2 * RAW_BINS_PER_ASCAN
        );
        assert_eq!(
            m.raw_spectrum_batch_wire_bytes(),
            25 * (HDR_LEN + 2 + 2 * RAW_BINS_PER_ASCAN)
        );
        assert!(m.raw_spectrum_serialization_us() > 8_000.0);
        assert!(m.raw_spectrum_serialization_us() > m.cycle_us);
        // a batch that lost one byte on the wire is rejected, not half-decoded
        let frames = depth_frames(3, &m);
        let (batches, _) = batch_depth_frames(&frames, &m);
        let wire = batches[0].encode_all();
        assert!(DepthBatch::decode_all(&wire[..wire.len() - 1]).is_none());
    }

    /// Only `DepthTrace` frames are depth transport; spectra, verdicts and
    /// hello/bye frames are skipped and counted, never silently shipped.
    #[test]
    fn non_depth_frames_are_not_batched() {
        let m = TransportModel::labelled();
        let mut frames = depth_frames(30, &m);
        frames.push(Frame::new(
            FrameType::Verdict,
            999,
            0,
            codec::verdict_enc(3, 0.9),
        ));
        frames.push(Frame::new(FrameType::Hello, 1000, 0, Vec::new()));
        frames.push(Frame::new(
            FrameType::Spectrum,
            1001,
            0,
            codec::spectrum_enc(&[1.0, 2.0, 3.0]),
        ));
        let (batches, skipped) = batch_depth_frames(&frames, &m);
        assert_eq!(skipped, 3);
        assert_eq!(batches.len(), 2);
        assert_eq!(batches.iter().map(|b| b.len()).sum::<usize>(), 30);
        assert!(batches
            .iter()
            .all(|b| b.frames.iter().all(|f| f.ty == FrameType::DepthTrace)));
    }

    /// The model is deterministic and dependency-free: two labelled models are
    /// the same model, and the wire figures are pure functions of it.
    #[test]
    fn model_is_deterministic() {
        let a = TransportModel::labelled();
        let b = TransportModel::labelled();
        assert_eq!(a, b);
        assert_eq!(a.delivery_latency_us(), b.delivery_latency_us());
        assert_eq!(a.delivery_latency_us(), 3.56 + 100.0 + 101.0);
        assert_eq!(a.loop_periods_late(), a.delivery_latency_us() / 4.0);
        assert_eq!(a.version(), MODEL_VERSION);
    }
}
