# FPGA design for the WeldScope optics, and how AI optimizes it

> **Status: design study, not implementation.** No hardware has been built or
> simulated; nothing here was synthesized. Numbers that come from a source in
> this repo are cited; everything else is a design target or an engineering
> estimate and is labelled as such. This document is ground for a future
> build-out, in the same way `docs/literature.md` grounds the simulator.
>
> Motivation to read with: Tendrils, *On Interaction Nets* (2026-04-26),
> https://tendrils.co/blog/2026-04-26/on-inets — a general-purpose architecture
> claim based on interaction nets (locality, parallelism, linearity). This
> document asks: **what does that thesis say about a *domain-specific* FPGA
> for a real-time OCT weld monitor, and where does AI actually move the
> needle on that FPGA?**

---

## 1. The hard envelope: what the optics force

The WeldScope signal chain (per README, `crates/core`, `crates/features`,
`crates/ai`):

```
spectrum (2048 bins) → k-resample → Hann → 2048-pt R2C FFT → log-mag
  → depth profile (1024 bins) → CoM peak → keyhole depth (per A-scan)
  → depth-trace features → softmax verdict (ok / incomplete / pore / ...)
```

Sensor-class anchors that the repo already carries (all sourced in
`config/presets/`, repeated in `docs/literature.md`):

| Anchor | Value | Source |
|---|---|---|
| Reference measuring rate | 250 kHz A-scans/s | `config/presets/coaxial-oct-250khz.json` (representative production sensor class) |
| Literature acquisition rate | 40 kHz | Brezan, Franciosa, Jezersek et al. 2023, doi:10.2351/7.0000803 |
| High-end adaptive-welding line rate | 312 kHz | `docs/literature.md` ICI entry (µs capture, kW-class keyhole welding) |
| Wavelength / axial res. / range | 820–860 nm / 12 µm / 0.5–5 mm | `config/presets/coaxial-oct-250khz.json` |
| Spectral bin count | 2048 | `crates/core` `SPEC_BINS` |
| Depth profile bins | 1024 (= SPEC_BINS/2) | `crates/core` `PAD_LEN = SPEC_BINS`, `depth_bins = pad_len/2` |

**Why an FPGA at all (design argument, no source needed):** at 250 kHz the
frame budget is 4 µs per A-scan *(= 1/250 kHz, pure arithmetic)*; at 312 kHz it
is ~3.2 µs. A general-purpose CPU can hit these rates in a batch/threaded
pipeline (WeldScope's Rust does, native), but it cannot give **per-frame
bounded latency with line-rate jitter** — which is what closing a weld-power
feedback loop in the same frame requires. A streaming FPGA gives latency =
pipeline depth (a few µs, fixed) and throughput = engine count. This is the
classic OCT-FPGA division of labour: capture + k-resample + FFT + peak live on
silicon; classification, file and history on the host.

Per-A-scan input data rate is also non-trivial: 2048 samples × 16 bit ×
250 kHz ≈ **2 Gbps** *(estimate: 2048 × 2 B × 250 000 /s = 1.02 GB/s, labelled
estimate for a 16-bit line/spectrometer camera)*. That is exactly one
SERDES/lane pair — the optics must hand the raw spectrum to silicon at the
sensor, not through a host bus.

## 2. Baseline architecture: a dataflow fabric of small engines

The whole pipeline is **streaming, single-pass, single-consumer**. That is the
entire design lever. Each stage owns its input, consumes it once, emits once.

```
 [line camera / digitiser]
   → k-resample engine   (BRAM LUT interpolation, per-sensor calibration curve)
   → background-subtract + Hann            (multiply-by-window, one MAC/bin)
   → R2C FFT engine      (2048-pt SDF, 11 radix-2 stages, twiddle ROMs)
   → log-magnitude       (log2 via small ROM/piecewise, no FPU)
   → CoM peak engine     (sliding max + centroid over profile[lo..hi])
   → keyhole-depth trace FIFO  (one 1024-bin profile consumed → one f32 depth)
   → feature engine      (sliding-window mean/std/percentile + oscillation
                          zero-crossing counter + spatter-spike gate)
   → verdict engine      (fixed-point softmax, classes×features dot-product)
   → WS01 record emitter + host link (PCIe/UART/10G)
```

Fabric-feasibility rough estimates *(labelled as estimates; nothing
synthesized)*:

- A 2048-point R2C SDF FFT is **11 butterfly stages ≈ 66 real MACs (22 complex
  mults), ~11 BRAMs of delay line** — small. One engine pipelines one transform
  per 2048 clocks; at 250 MHz that is ~122k A-scans/s, so **2–4 FFT engines**
  cover 250 kHz with headroom at a 200–250 MHz clock. This is a few percent of
  a mid-range Kintex/Arria-class part (2000+ DSP48s).
- The real cost is **not compute, it is inter-engine bandwidth and the k-LUT
  / FIFO BRAMs** — which is precisely the "local SRAM" story below.
- Critical path (latency) ≈ fixed small constant: ~50–100 pipeline stages
  across the whole chain ⇒ **2–5 µs deterministic**, inside the 4 µs frame at
  250 kHz *(estimate; exact depth is a synthesis-time constant)*.

## 3. Why the interaction-nets thesis is the right lens (and where it isn't)

The Tendrils post sells interaction nets as a *general* architecture. For
**this** domain, three of its properties are not a gimmick — they are the
spec:

1. **Linearity (data used exactly once).** The OCT chain is linear by
   construction: a spectrum is consumed by resample, never read again; a depth
   profile is consumed by the peak engine. Therefore every FIFO/BRAM in §2 has
   exactly one producer and one consumer.
   → **No in-fabric arbitration, no mutex, no cache-coherence traffic** —
   the post's "data lives in local SRAM, no coherence needed" argument, stated
   for thousands of cores, collapses to a *chip-level fact* here because the
   domain is streaming. This is the single most useful idea in the post for
   us: OCT FPGAs already do dataflow, but doing it *with a linearity guarantee*
   kills an entire class of integration bugs (deadlock, overrun, torn reads)
   by construction.

2. **Locality → placement is nearly free.** Each engine's state is its BRAMs.
   tiling the design by "engine owns its buffers" makes floorplanning a
   one-liner — an RL place-and-route is unnecessary at tile granularity, which
   matters because AI effort should go where it pays (§4).

3. **Confluence → a determinism certificate.** No matter how the fabric
   schedules active pairs, the result is identical. For a weld-safety path
   this is worth more than throughput: it gives a **provable worst-case depth
   (WCET) and bit-exact reproducibility** — which lets the FPGA be checked
   against the native Rust goldens byte-for-byte. The post's "breadth vs
   depth" framing maps 1:1 onto our two real-time figures:
   - **breadth** = number of A-scan engines in flight → throughput ≥ line rate,
   - **depth** = pipeline span → latency ≤ frame budget,
   and the confluence property is what lets those two be engineered
   independently without a global scheduler.

**Where the thesis is NOT our answer:** the post's headline claim — replacing
the von-Neumann CPU — is unverified at scale and irrelevant to us; a streaming
DSP kernel never benefits from graph-rewrite *reductions* on a general fabric
(some benefits, but a dataflow FPGA is already the specialization). We take
the three structural properties, not the architecture.

## 4. How AI optimizes the FPGA

Three different things all get called "AI on the FPGA". Separating them is the
heart of this design.

### 4.1 AI *in* the silicon (the verdict engine)

The classifier is already part of WeldScope (`crates/ai`: multinomial logistic
softmax, `classes × features` weights). On silicon this is a fixed-point
dot-product array — trivially DSP-friendly. The AI question is **fidelity vs
the native float model**: quantize weights/activations (int8) and measure the
verdict agreement rate against the Rust goldens across the preset/scenario
corpus. A few-per-mille disagreement on the *probability* with identical
*argmax* is acceptable; the gate is argmax equality on the benchmark corpus,
like the existing `test_golden_accuracy` gate but against the goldens shipped
with the AI crate.

Optional depth: replace the sliding-window feature+linear model with a small
1D conv over the 1024-bin profile window (fixed-point, pruned) *if and only
if* the corpus shows the linear feature model plateauing on a production
defect set. AI-in-silicon is a *replacement candidate*, not a default.

### 4.2 AI as the design tool (this is "optimize the FPGA with AI", properly)

The interaction-net insight reframes FPGA design as a **rewrite/schedule
search**: start from the faithful linear dataflow graph of §2 (each node a
typed engine, wires = single-consumer streams), then the design choices are
all rewrites:

- **fuse** two stages into one (e.g. Hann folded into the k-resample MAC;
  log-magnitude folded into the FFT output stage),
- **parallelize** an engine k-fold (more A-scan engines = more breadth),
- **quantize** a stage (int8 vs int16 vs float, per-wire scale),
- **prune** the FFT: replace selected twiddle butterflies by a learned
  fixed-coefficient FIR bank that reproduces only the *magnitude/peak region*
  the CoM needs (the peak engine only reads a window of the profile), cutting
  MACs on the dominant stage.

An **RL/evolutionary search** over that action space, with a fast learned
predictor (GNN over the dataflow graph → area/timing/energy, trained on a
small set of real synthesis runs) in place of full place-and-route per sample,
finds the Pareto front:

- **objective 1:** critical-path depth ≤ 4 µs (frame budget at 250 kHz),
- **objective 2:** throughput ≥ 250 kHz after parallelization,
- **objective 3:** DSP/BRAM/LUT utilization ≤ budget,
- **hard constraint:** bit-exact (or argmax-exact) agreement with the native
  golden on the corpus — the confluence guarantee is preserved through every
  rewrite, so the search never has to re-derive correctness.

This is the post's "the compiler preserves dependency information instead of
throwing it away" turned into *an optimizer objective rather than a
runtime-hardware feature*: because the IR is a dependency graph, the AI's job
is to pick which interactions to fuse and in what order, and the locality/
linearity of the IR makes each candidate cheap to evaluate.

Complementary AI-for-hardware that is *not* worth it here (YAGNI, will note in
code if ever built): RL placement/floorplanning at tile granularity (§3.2
makes it near-trivial), and learned power models — the fabric is dominated by
a handful of engines whose power is estimable analytically.

### 4.3 AI as runtime self-optimization (in the loop)

The optics drift; the FPGA can adapt. Three concrete in-loop services, all
with the golden pipeline as referee:

- **Online calibration**: a monitor computes residual error between FPGA depth
  trace and a slow-side golden (host Rust, or a spare engine at reduced rate)
  and tunes per-wire fixed-point scale factors and the CoM window — the
  `docs/literature.md` ICI adaptive-welding entry already assumes µs-scale
  adaptivity in this sensor class.
- **k-calibration from drift**: mirror/lens contamination changes the
  k-resample LUT; a small learned estimator (or plain LMS on the residual)
  re-fits the LUT from in-situ spectra rather than shipping the sensor out.
- **Threshold adaptation**: defect-window thresholds (spatter-spike gate,
  oscillation zero-crossing count) tuned against the recent trace statistics
  per joint type — the feature engine's `DepthEstimator::{Mean, Percentile}`
  semantics already in `crates/features` map directly to tunable silicon
  constants.

In all three, **the FPGA only ever runs quantized inference / small
arithmetic; training lives on the host.** The model is: silicon executes, host
learns, and the update is a register/coefficient load — never a bitstream
rebuild.

## 5. Roadmap (phased, each phase gated by the existing harness language)

1. **Goldens frozen.** Export bit-exact depth-trace + verdict vectors from the
   native crates (`sim`→`core`→`features`→`ai`) on the preset/scenario corpus —
   same corpus the Python harness already exercises. This is the oracle for
   every later step. (Verification-only; no hardware.)
2. **Cycle/bit-accurate HLS model.** Build the §2 dataflow in HLS
   (or a linear-dataflow IR in Rust) on the corpus; gate per stage: `stage_out
   == golden_stage_out` bit-exact. Port the harness's
   `test_golden_accuracy`, `test_live_latency_below_bound`,
   `test_soak_no_crash_no_frame_loss` and `test_restartable_after_kill`
   semantics to the model — same acceptance language, new target.
3. **Rewrite search (AI design tool).** Train the GNN predictor on ~100 real
   synthesis runs of fused/quantized/parallel variants; RL over actions; emit
   the Pareto front that meets depth ≤ 4 µs / throughput ≥ 250 kHz.
4. **In-loop AI.** Online calibration + k-drift refit + threshold adaptation
   (4.3), with the golden as referee; gate: no verdict flip vs golden when
   the optics are in-spec.
5. **Silicon (when/if the project reaches hardware):** streaming capture +
   2-FE engine pair on a mid-range part; WS01 over the host link unchanged.

## 6. What the sources don't say (kept honest, per repo invariant)

- **Control-loop latency requirement.** Whether weld feedback needs sub-frame
  (<4 µs) or frame-level latency is not stated by any sourced entry; the ICI
  312 kHz line documents µs capture and adaptive welding but not the loop's
  deadline. Until a source or a partner test stands in, 4.2 optimizes to
  *≤ frame*, not *≤ anything tighter*.
- **Interaction-net hardware claims** (thousands of cores, no coherence) are
  directional; no independent large-scale benchmark is public, and we adopt
  the three structural properties, not the claimed performance envelope.
- **Line-camera data rate** (~2 Gbps) is our arithmetic from the 250 kHz ×
  2048-bin preset, not a published camera figure; the real number depends on
  the sensor the optics end up behind.
- All §2 resource counts are planning estimates; the only synthesis
  ground-truth in this repo is the WASM/native Rust pipeline, which the design
  keeps as its verification reference throughout.
