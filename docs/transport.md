# Depth transport: batched fibre/EtherCAT link (a model, not a measurement)

**Model name:** `fibre-ethercat-batched-depth` (constant set v1)
**Code:** `crates/io/src/transport.rs`, integration tests in
`crates/io/tests/transport.rs`, report in
`crates/io/examples/transport_report.rs`
**Gate:** `python scripts/gates/gate_t55_transport_model.py`

This page turns the transport decision into a small deterministic model. The
claim it models is narrow: **the FPGA/SoC-local loop closes 250 kHz (one A-scan
per 4 µs), and a fibre/EtherCAT link that carries *batched* depth values on a
50–100 µs cycle cannot close that 4 µs per-A-scan loop.** The model is
arithmetic on labelled constants plus the existing `Frame` codec. It is not a
hardware claim.

> **No measurement was taken for this page.** There is no EtherCAT trace, no
> fibre link capture, no host-stack timing and no bitstream behind any number
> here. Every timing figure is a labelled assumption or a published
> specification figure. This is **not a network trace**, **not silicon**,
> **not a measurement**, **not a weld recipe**, and it predicts
> **no weld penetration**. The repo has **no measured A-scan**, no measured
> network trace and no measured link latency; where the sources are silent, this
> page says so.

## 1. Constants

Every constant carries its kind: `sourced` (a published or specification
figure), `derived` (pure arithmetic on other constants) or `assumption` (a
labelled operating point, not measured here). The cycle, jitter and forwarding
figures already live in `config/sources.json` under `ethercat.*`; the three
model-derived terms this page introduces are marked `transport.*` in the table
and are labelled here in full.

| Constant | Value | Kind | Where it comes from |
|---|---|---|---|
| `ASCAN_RATE_HZ` | 250 000 Hz | `sourced` | `config/presets/coaxial-oct-250khz.json`, `physics.ascan_rate_hz` (the 250 kHz line-camera class, `docs/design-fpga-ai.md` §1) |
| `ASCAN_PERIOD_US` | 4 µs | `derived` | `1e6 / 250 000` — pure arithmetic |
| `LINK_CYCLE_US` | 100 µs | `assumption` | typical EtherCAT cycle; ledger `ethercat.cycle_us_typical` (ETG: cycles ≤100 µs, jitter ≤1 µs) |
| `LINK_CYCLE_MIN_US` | 50 µs | `assumption` | ledger `ethercat.cycle_us_min` (Beckhoff XFC minimum cycle) |
| `LINK_CYCLE_MAX_US` | 100 µs | `assumption` | same band as above; the model sweeps the whole band |
| `FORWARDING_US` | 1 µs | `assumption` | PHY ≤500 ns + slave forwarding ~450 ns (Prytz 2008, `doi:10.1109/ETFA.2008.4638425`) + jitter ≤1 µs (`ethercat.jitter_us`, `ethercat.slave_forward_ns`), rounded up |
| `LINK_LATENCY_US` | 101 µs | `assumption` | **labelled link latency**: one cycle + the forwarding term; `transport.link_latency_us` |
| `LINK_RATE_BPS` | 100 Mbit/s | `sourced` | 100BASE-TX EtherCAT wire rate; used for the byte budget only |
| `LOCAL_ASCAN_LATENCY_US` | 3.56 µs | `assumption` | the tandem model of `docs/design-fpga-ai.md` §18: 2.86 µs mesh + 0.5 µs local endpoint API + 0.2 µs downstream; `transport.local_ascan_latency_us`. A model count, not silicon timing |
| `DEPTH_VALUES_PER_ASCAN` | 1 | `assumption` | the link ships one compact depth value per A-scan, not a profile (`docs/design-station.md` §4) |
| `RAW_BINS_PER_ASCAN` | 2048 | `sourced` | the preset's raw spectrum length, for the "spectra do not fit" side of the budget |
| `HDR_LEN` | 24 bytes | `derived` | the `Frame` envelope header in `crates/io/src/lib.rs` |

No constant is a WeldScope measurement. The 3.56 µs local latency and the
101 µs link latency are the two figures a real station would replace first.

## 2. The arithmetic

At 250 kHz one A-scan takes `1e6 / 250 000 = 4 µs`. A 100 µs link cycle spans
`100 / 4 = 25` A-scans, so the batch size is **25 A-scans per cycle** (floor of
`cycle / period`). The link delivers **one batched update per cycle**, so the
effective update rate is `1e6 / 100 = 10 kHz` — **25× below** the 250 kHz loop
it cannot close.

| Quantity | 100 µs cycle | 50 µs cycle | Relation |
|---|---|---|---|
| A-scans per cycle | 25 | 12.5 | `cycle_us / ascan_period_us` |
| Batch size (whole A-scans) | 25 | 12 | `floor(cycle / period)` |
| Effective update rate | 10 000 Hz | 20 000 Hz | `1e6 / cycle_us` |
| Ratio against the local loop | 25× slower | 12.5× slower | `ascan_rate_hz / update_rate_hz` |
| Aggregate rate carried | 250 000 Hz | 240 000 Hz | `batch_size × update_rate` |
| Batching keeps up | yes | no | `batch_size >= ascans_per_cycle` |
| Backlog per cycle | 0 A-scans | 0.5 A-scans | `ascans_per_cycle − batch_size` |

Two readings, both deliberate:

* **Bandwidth is not the problem.** At the nominal cycle the batches carry the
  full 250 000 A-scans/s in aggregate — the link moves every value, one cycle
  late.
* **Latency is the problem, and the fast end of the band is worse.** A 50 µs
  cycle updates faster (20 kHz) but only holds 12 of the 12.5 A-scans it
  receives, so the batcher falls half an A-scan behind every cycle: the
  "faster" cycle needs a batch of 13 every second cycle, which the model
  reports as `keeps_up = false`. The nominal 100 µs cycle is the operating
  point because it holds a whole cycle's A-scans.

## 3. Latency: batching moves *when*, not *how long*

**Batching does not change the per-A-scan latency.** Producing one depth value
costs the local 3.56 µs whether it is shipped alone or as one of 25. The
transport terms are separate and additive: they delay when a value is *seen*,
never how long it took to *make* it.

| Term | 100 µs cycle | What it is |
|---|---|---|
| Per-A-scan latency (local, unchanged by batching) | 3.56 µs | model count from `docs/design-fpga-ai.md` §18 |
| Batch wait (worst case: produced just after a boundary) | 100 µs | one whole cycle |
| Link latency (labelled assumption) | 101 µs | one cycle + 1 µs forwarding |
| **Delivery latency** (local + wait + link) | **204.56 µs** | ≈ 51 loop periods of 4 µs |

`tests/transport.rs::batching_keeps_the_per_ascan_latency` and the unit test of
the same name pin this: the per-A-scan figure is identical for cycles of 50,
62.5 and 100 µs and for batch sizes 1, 2, 12 and 25, while the delivery latency
stays exactly `per_ascan + wait + link`.

## 4. Byte budget: depth values fit, raw spectra do not

The batches are the codec's own frames — `DepthTrace` envelopes built with
`codec::depth_enc` and shipped with `Frame::encode`, nothing re-formatted. One
A-scan is `24` header bytes + `2` count bytes + `4` value bytes = **30 bytes**;
a 25-frame batch is **750 bytes**, i.e. **60 µs of wire** at 100 Mbit/s, 60 % of
the cycle.

| Payload | Bytes per batch | Wire time at 100 Mbit/s | Fits a 100 µs cycle? |
|---|---|---|---|
| Compact depth values (25 A-scans) | 750 | 60 µs | **yes** |
| Raw 2048-bin spectra (25 A-scans) | 103 050 | 8 244 µs (8.24 ms) | **no** (82 cycles) |

That is the whole reason the link carries compact depth values and not raw
spectra (`docs/design-station.md` §4), and it is also why the byte budget is
*not* the reason the link cannot close the loop: 750 bytes fit comfortably.
Only the cycle time is in the way.

## 5. The band, swept

`cargo run -q -p io --example transport_report` prints the sweep (5 µs steps
across the labelled 50–100 µs band); every row updates below 250 kHz:

| cycle µs | A-scans/cycle | batch | update Hz | ratio | wire bytes | wire µs | keeps up |
|---|---|---|---|---|---|---|---|
| 50 | 12.5 | 12 | 20 000 | 12.5× | 360 | 28.8 | no |
| 60 | 15.0 | 15 | 16 667 | 15.0× | 450 | 36.0 | yes |
| 80 | 20.0 | 20 | 12 500 | 20.0× | 600 | 48.0 | yes |
| 100 | 25.0 | 25 | 10 000 | 25.0× | 750 | 60.0 | yes |

Even a 1 000 µs cycle is 1 kHz, and a 50 µs cycle — the fastest the band
allows — is 20 kHz. **No cycle in the band reaches 250 kHz, and no cycle in the
band is anywhere near the 4 µs period: the smallest cycle is 12.5 periods
long.** The loop therefore stays FPGA/SoC-local, exactly as
`docs/design-station.md` §1 and `docs/design-fpga-ai.md` §18.2b argue.

## 6. What the model proves, and what it does not

**Proves (arithmetic on labelled constants):**

* 25 A-scans of 4 µs fit a 100 µs cycle; the batched link updates at 10 kHz,
  25× below the 250 kHz loop.
* Batching is free in per-A-scan latency: it adds wait and link terms, it does
  not touch the 3.56 µs production figure.
* The byte budget is not the constraint for compact depth values (60 % of a
  cycle) and is decisively the constraint for raw spectra (82 cycles).
* A 50 µs cycle cannot hold a full cycle of A-scans, so the nominal operating
  point is 100 µs.

**Does not claim:**

* no measured EtherCAT/fibre trace, no measured link latency, no measured
  jitter — **no measurement was taken**;
* no silicon, no bitstream, no timing closure, no PHY or EMC result;
* no weld recipe, no process window, no predicted weld penetration;
* nothing about HTTP in the loop: HTTP is supervisory (20–50 ms, ledger
  `api.http_lan_min_ms` / `api.http_lan_max_ms`) and is not modelled here.

## 7. How it is checked

```sh
cargo test -p io                                   # unit + integration tests
cargo run -q -p io --example transport_report      # the tables above
python scripts/gates/gate_t55_transport_model.py   # the acceptance gate
```

Tests added by this model (all deterministic, no I/O, no clock, no dependency):

| Test | Pins |
|---|---|
| `labelled_cycle_batches_25_ascans_at_250khz` | 4 µs period, 25 A-scans, 25-frame batch at the nominal cycle |
| `batching_does_not_change_the_per_ascan_latency` | per-A-scan latency identical across cycles and batch sizes; transport terms additive |
| `effective_update_rate_is_below_250khz` | update rate < 250 kHz for the whole band and far outside it |
| `fifty_microsecond_cycle_holds_12_and_falls_behind` | 12 of 12.5, backlog 0.5 A-scans/cycle |
| `batched_frames_roundtrip_through_the_frame_codec` | batches decode back through `Frame::decode`, no A-scan lost |
| `depth_batch_fits_the_cycle_raw_spectra_do_not` | 750 B / 60 µs fits; 103 050 B / 8.24 ms does not |
| `non_depth_frames_are_not_batched` | spectra/verdicts/hello are skipped and counted |
| `model_is_deterministic` | two labelled models are the same model |
| `batching_keeps_the_per_ascan_latency` (integration) | the same claim through the public API |
| `update_rate_stays_below_the_250khz_loop` (integration) | 10–20 kHz across the band, monotone in the cycle |
| `batch_wire_bytes_roundtrip_and_fit_the_cycle` (integration) | 750 wire bytes, codec roundtrip, budget |

## 8. What would falsify the model

* A **measured** link latency well under 4 µs for a per-A-scan value (a cycle
  ≤4 µs, or a cut-through link with no cycle). Nothing in the corpus or the
  fieldbus specifications offers one: the fastest labelled cycle is 50 µs.
* A **measured** local per-A-scan latency far above 3.56 µs would move the
  local figure, not the conclusion — batching still adds its terms on top.
* A decision to ship raw spectra would move the byte budget, not the update
  rate: 8.24 ms per batch is 82 cycles.

Replacing the two assumption rows (`LOCAL_ASCAN_LATENCY_US`,
`LINK_LATENCY_US`) with station measurements is the follow-up this page is
waiting for; until then they stay labelled assumptions.

## 9. Related

* `docs/design-station.md` — the head/processing-unit split, fibre and
  EtherCAT in the loop, HTTP supervisory only.
* `docs/design-fpga-ai.md` §18 and §18.2b — the tandem queue model the 3.56 µs
  figure comes from, and the EtherCAT control-link argument.
* `docs/literature.md` — Prytz 2008 `doi:10.1109/ETFA.2008.4638425`, Denzler et
  al. 2021 `doi:10.1109/wfcs46889.2021.9483614`, Karcher 2020
  `arXiv:2011.00112`.
* `config/sources.json` — ledger keys `ethercat.*` and `api.*`.
