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
> needle on that FPGA?** §7 reads the first concrete named instantiation of
> the thesis — Architect Labs' Frostbite (Nov 2026) — as a set of
> *analogons* for this design.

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

The Tendrils post sells interaction nets as a *general* architecture. In
November 2026 the post's thesis got its first named, engineered
instantiation — Architect Labs' Frostbite (see §7). For **this** domain,
three of its properties are not a gimmick — they are the spec:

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
- **Frostbite figures (Architect Labs, Nov 2026) are vendor-reported and
  pre-silicon, against an unnamed modest baseline; this design carries them
  as claims and comparisons, never as design targets** — see §7.

---

## 7. Frostbite (Nov 2026): the thesis instantiated — and six analogons

In November 2026, Palo Alto startup Architect Labs published **Frostbite** —
an AI-designed, general-purpose CPU whose microarchitecture executes
*interaction nets* natively, citing the same Tendrils post (§3) as the
recommended introduction to the model
(architectlabs.com/blog/frostbite — all Frostbite facts below are
vendor-reported and pre-silicon: simulation, synthesis and layout only, no
manufactured part). It is the first named, engineered instantiation of the
thesis this document adopted structurally in §3 — so instead of citing it for
support, we read it for its **analogons**: what its published numbers and
process imply for a *domain-specific* OCT FPGA and its AI-driven optimization.

The architecture, in vendor-reported terms:

- **16 tiles in a 4×4 mesh** (four quads); every tile has its own small local
  memory and a hardware work queue; **no central scheduler**. A tile runs its
  own work first, steals from a neighbour with spare capacity, and gates off
  to save power — a self-balancing behaviour the company says emerged from
  hill-climbing, not human specification.
- **Spatial, not temporal, pipelining:** parallelism is derived at runtime
  from the net state and mapped onto the mesh.
- Stack: **Vine** (a new Rust-like language, open-source Apache-2.0, labelled
  "experimental") → **Ivy** IR (interaction combinators) → **IVM** runtime.
- Verification is a **machine-checkable spec**: the company's **ASL**
  language describes the machine, refines to RTL/UVM/SVA, lowers to the Lean 4
  theorem prover (800 000+ lines of Lean by the end), and backs AI-churned
  changes with contracts. The system model, **Arcmodel**, claims 1–5% power/
  performance accuracy at ~200× the speed of RTL simulation — but initially
  diverged by ~250% from timing-converged, synthesis-clean RTL, and had to be
  **recalibrated by tracing RTL power hotspots back to counters in the formal
  spec** until model and RTL agreed within 5%.
- Claimed results vs an unnamed, silicon-proven, **dual-issue in-order**
  core ("TCPU", 0.895 mm², same 7 nm process; Frostbite quad 0.792 mm²,
  800 MHz at synthesis / 500 MHz in layout): **4.59× performance-per-watt**
  (geometric mean, 25 workloads) and **8.77× performance-per-area**; 6.02× on
  the 10 workloads used to tune the design vs **3.83× on 15 held-out**; best
  23.12× (conv2d, held-out), worst 1.15× (recursive Fibonacci, held-out).
  Energy split (clock distribution excluded): TCPU 57% memory + 27%
  fetch/decode/issue; Frostbite 38% + 6%, paying **26% for the on-chip
  network and scheduler**.
- Process: 4 searches plus an ablation round, **58 design ideas tried, 37
  kept** (fine-grained clock gating on a running tile, smaller L3 tables…),
  with cross-stack moves (a clock-gating trick coupled to a software-runtime
  adjustment) made "in a matter of hours" against the fast calibrated model.
  The 141-page human architecture PDF was **deleted once the first RTL
  existed** — its numbers were "well off what was physically possible".

### 7.1 Analog 1 — the scheduler tax is workload, not thesis

Frostbite spends **26% of energy on network + work-stealing** precisely
because its real workloads are irregular: branching, recursive, unbalanced
(JSON parsing, Huffman, k-d trees, Fibonacci). A weld pipeline is the
opposite: a **fixed, streaming, single-consumer kernel** (§2). Therefore the
entire dynamic-scheduling subsystem — tile mesh, work queues, credit
counters, steals — is deleted from our design by construction, and the 26%
becomes 0% by design, not by good luck. The general machine pays a tax for
workload generality; the domain-specific machine's *only* job is to not pay
it. This makes §2's "each stage owns its input, consumes once" a *quantified*
design reason, not just a style preference.

### 7.2 Analog 2 — spatial pipelining is the same two knobs

Frostbite's "pipelined **spatially** rather than temporally" is §2's fabric
verbatim, and its two design handles are precisely our §3.2 breadth/depth:
tile count = throughput (breadth), pipeline depth = latency (depth). A 2026
engineered machine chosen to sweep these two axes independently — without a
central scheduler — independently confirms we are on the right axis for the
OCT chain. (We add a third knob Frostbite doesn't have: per-stage
quantization, §4.2.)

### 7.3 Analog 3 — the executable spec is the anti-hallucination device

Frostbite's most transferable invention is not the CPU; it is the pipeline
that makes AI-written hardware checkable: **ASL → RTL/UVM/SVA → Lean**, with
AI outputs accepted only against contracts. The 141-page PDF was worthless
because natural language could not carry the architecture; the contract
could. Our equivalent already exists and is byte-for-byte stronger: the
native Rust pipeline (`sim`→`core`→`features`→`ai`) **is** the executable
spec, and the harness gates (`test_golden_accuracy`, `test_live_latency_*`,
`test_soak_*`) are the contracts. Roadmap Phases 1–2 (§5) *are* Frostbite's
ASL discipline, inherited for free — no new specification language, because
we never left the executable-spec world. This is also the direct answer to
"who checks the AI's hardware", which §4.2 needs: the goldens check it, and
nothing is ever allowed to trade golden agreement for an area or latency win.

### 7.4 Analog 4 — the fast model is the multiplier, and the 250% lesson

Arcmodel — ~200× faster than RTL sim, recalibrated to ≤5% — is what let the
agents iterate cross-stack "in hours" instead of days. Our §4.2 surrogate
(GNN over the dataflow graph → area/timing/energy) plays Arcmodel's role.
The cautionary analog is Frostbite's **~250% initial divergence**: a learned
surrogate that is not calibrated against ground truth will silently mislead
the search and produce a confident, wrong Pareto front. Consequence, folded
into the roadmap (§7.7): the surrogate is trusted only after a recalibration
pass against real synthesis runs — the streaming analogue of tracing RTL
power hotspots back to counters — and the golden-agreement hard constraint
is never relaxed to make a surrogate happy. A surrogate that disagrees with
the goldens is a bug in the surrogate, not a discount on the goldens.

### 7.5 Analog 5 — cross-stack co-design is real, and it is disciplined

58 tried / 37 kept, clock gating discovered by hill-climbing, an
RTL+runtime co-adjustment called "near-impossible in a traditional ASIC
flow": this validates §4.2's premise that an agent over a contract-checked
action space finds moves humans miss. Note the discipline, not the wizardry:
every idea was proposed → checked against contracts → modelled → measured →
**kept or dropped**. Our action space (fuse / parallelize / quantize / prune)
is the streaming analogue of their tile/scheduler/clock-gating space, and
the kept/dropped loop maps to our gates: a candidate that fails golden
agreement or the ≤4 µs / ≥250 kHz constraints is dropped, with *abstain* as
a legal answer — nothing is kept "because it is probably fine".

### 7.6 Analog 6 — held-out discipline is measurable, and variance is huge

6.02× in-sample vs 3.83× held-out openly quantifies how much of the reported
advantage comes from optimizing against a known set, and 23.12× vs 1.15×
across kernels shows per-workload variance dwarfs the headline mean. For
us: §4.2 must report **both** an in-sample and a held-out Pareto front, where
held-out means scenarios/defect classes never fed to the search — and a
design is only ever claimed when it passes the *held-out* front. This is the
search-side mirror of how the harness already splits conforming from
non-conforming runs, and it is the single cheapest anti-overfit control the
Frostbite report buys us.

### 7.7 Roadmap deltas (folds back into §5)

- **Phase 3 gains three requirements:** (a) report in-sample *and* held-out
  Pareto fronts (Analog 6); (b) recalibrate the surrogate against real
  synthesis runs before trusting any front (Analog 4); (c) golden agreement
  stays a hard constraint, never an objective (Analogs 3, 5).
- **Phase 5 sanity check:** Frostbite's per-quad split (38% memory / 6%
  issue / 26% network) is a published data point to *test* §4.2's claim that
  our power is engine-analytic and control traffic is negligible. If a
  synthesis run of the §2 fabric shows interconnect/control >10%, revisit;
  until then the YAGNI note in §4.2 stands.
- **New negative constraint for all phases:** no tile mesh, no work
  stealing, no runtime scheduler, and no new programming language — the
  pipeline stays byte-compatible Rust/what it is today. Frostbite's own
  report concedes the historical killer of dataflow machines is software and
  ecosystem (Vine-only programming, a new OS to build); that killer is
  structurally absent here because the goldens exist in Rust and never
  change when silicon arrives. Deploying that advantage is itself an
  upstream design decision worth writing down.

### 7.8 What we deliberately do NOT adopt (kept honest)

- The **4.59× / 8.77× numbers** are carried as vendor claims: pre-silicon,
  vs an unnamed dual-issue in-order core (deliberately modest — not an OoO
  or multicore x86/ARM), on workloads reduced 64× from SPLASH-2. None is a
  design target here; §1's envelope comes from the optics, not from
  Frostbite, and §6's honesty rules apply to its figures like any other
  vendor's.
- The **general reduction fabric** (tile mesh, stealing, dynamic parallelism)
  and the **rewrite-the-world software story** (Vine/Ivy, new OS) — §3's
  "where the thesis isn't our answer" applies to Frostbite's architecture
  exactly; we keep its discipline (contracts, calibrated fast model,
  kept/dropped, held-out reporting) and discard its machinery.
