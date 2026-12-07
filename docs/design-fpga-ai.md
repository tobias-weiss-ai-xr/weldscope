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
A-scan interval is 4 µs *(= 1/250 kHz, pure arithmetic)*; at 312 kHz it is
~3.2 µs. A general-purpose CPU can hit these *throughput* rates in a
batch/threaded pipeline (WeldScope's Rust does, native), but it cannot give
**bounded per-frame latency with line-rate jitter** — which is what closing a
weld-power feedback loop needs. A streaming FPGA gives throughput = engine ×
butterfly parallelism, and latency = pipeline scheduling (~N clocks for a
2048-point streaming FFT — see §8.2); it is not "a few µs" automatically.
This is the classic OCT-FPGA division of labour: capture + k-resample + FFT +
peak live on silicon; classification, file and history on the host.

Per-A-scan input data rate is also non-trivial: 2048 samples × 16 bit ×
250 kHz = **≈8.2 Gbps (≈1.0 GB/s)** *(our arithmetic for a 16-bit
line/spectrometer camera: 2048 × 2 B × 250 000 /s = 1.02 GB/s; the earlier
"2 Gbps" was a transposed figure and is corrected here)*. That is one
10G-class SERDES lane — the optics must hand the raw spectrum to silicon at
the sensor, not through a host bus. If the camera delivers 8-bit or decimated
samples, the rate falls proportionally; that is a sensor fact, not ours.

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

- A 2048-point R2C FFT is **11 radix-2 stages × 1024 butterflies each =
  11 264 butterflies**; a butterfly is one complex multiply (4 real mults)
  plus two complex adds, so **≈45 000 real MACs + ≈45 000 adds per A-scan**.
  The earlier "66 MACs" figure was a hand estimate and is superseded by the
  code-derived ledger in §8.1. BRAM delay lines: ~11 stages × up to 1024
  complex words ≈ 90 kB — real, but a few percent of a mid-range part.
- Sustained throughput at 250 kHz: the engine must supply 11 264 butterflies
  per 4 µs frame, i.e. **≈2.8e9 butterfly-ops/s**, or ≈47 MACs/clock at 250
  MHz ⇒ **~45–50 DSP48s** of sustained MAC throughput per 250 kHz engine. That
  is a few percent of a 2000+ DSP part, as the original claim said — but the
  MAC count behind it is ~45k, not 66.
- **Latency ≠ throughput:** a streaming radix-2 FFT's per-transform latency is
  ~N clocks (delay lines ≈ N/2 + N/4 + … ≈ N), i.e. **≈8.2 µs at 250 MHz —
  about two frames**, unless the butterflies are fully spatialized (~11k units,
  impractical). So the 4 µs figure is a *throughput* budget; a per-frame
  deadline is a separate, unsourced constraint (§6, §8.2).
- The real area cost is **inter-engine bandwidth and the k-LUT / FIFO BRAMs**,
  not the MAC volume — the "local SRAM" story below still holds.
- Latency is **scheduling-dependent**: fully spatial (11 stage hops, tens of
  clocks) is ≪1 µs; time-multiplexed systolic is ~11 264 clocks. §2's earlier
  "2–5 µs" was an optimistic hand estimate; §8.2 replaces it with the
  latency/throughput trade-off the optimizer must solve.
- Today's k-resample is a **linear identity grid** (`crates/core`: `grid =
  0..spec_bins`), so interpolation costs 0 MACs in v1; the 2048-bin
  interpolate-by-LUT cost appears only once a non-linear sensor calibration
  curve is supplied. The k-LUT is a calibration knob, not a fixed cost.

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

- **objective 1:** throughput ≥ 250 kHz (one A-scan per 4 µs) after
  parallelization,
- **objective 2:** latency ≤ the loop's deadline `L` — a parameter, not a
  constant: frame-level (≈2 frames, ~8.2 µs for a 2048-pt streaming FFT) is
  the sourced default; sub-frame `L` is an unsourced requirement (§6, §8.2),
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
   the Pareto front that meets throughput ≥ 250 kHz and latency ≤ L (§8.2).
   Gates per
   §8: predictor recalibrated against synthesis to ≤ ~5%; in-sample *and*
   held-out fronts reported; golden agreement hard; `p`/engine count chosen
   jointly (§8.2); abstain permitted.
4. **In-loop AI.** Online calibration + k-drift refit + threshold adaptation
   (4.3), with the golden as referee; gate: no verdict flip vs golden when
   the optics are in-spec.
5. **Silicon (when/if the project reaches hardware):** streaming capture +
   one butterfly-parallel FFT engine sized per §8.2 (p≈12 at 250 MHz gives
   ~267k A-scans/s throughput; a two-engine p≈6 design is the alternative —
   not a fixed 2-FE pair); WS01 over the host link unchanged.

## 6. What the sources don't say (kept honest, per repo invariant)

- **Control-loop latency requirement.** Whether weld feedback needs sub-frame
  (<4 µs) latency or frame-level latency is not stated by any sourced entry;
  the ICI 312 kHz line documents µs capture and adaptive welding but not the
  loop's deadline. §4.2 therefore keeps `L` as a free parameter (default
  frame-level, ≈2 frames ≈8.2 µs for a 2048-pt streaming FFT, §8.2), and does
  not assume `L < 4 µs`.
- **Interaction-net hardware claims** (thousands of cores, no coherence) are
  directional; no independent large-scale benchmark is public, and we adopt
  the three structural properties, not the claimed performance envelope.
- **Line-camera data rate** (~8.2 Gbps for 16-bit samples at 250 kHz) is our
  arithmetic from the 250 kHz × 2048-bin preset, not a published camera
  figure; the real number depends on the sensor's bit depth and whether it
  decimates before transmission.
- **Resource counts** are now derived from the reference crates (§8.1), but
  they are *operation counts*, not measured hardware: the only synthesis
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
ASL discipline, inherited for free — no new spec language is needed for the
numeric pipeline, because we never left the executable-spec world. We add a
**narrow Lean layer only where a structural claim is abstract** (§9.1): the
cost arithmetic and the confluence lemma, not the floating-point FFT. This
is also the direct answer to "who checks the AI's hardware", which §4.2
needs: the goldens check the numbers, Lean checks the structure, and nothing
is ever allowed to trade golden agreement for an area or latency win.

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
agreement or the throughput/latency constraints (§8.2) is dropped, with
*abstain* as a legal answer — nothing is kept "because it is probably fine".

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

---

## 8. The cost model and surrogate the optimizer actually needs

§4.2's search is only as good as its cost model. Frostbite's ~250% initial
surrogate divergence (Analog 4) is the cautionary case: an uncalibrated
predictor produces a confident, wrong Pareto front. This section derives the
model from the real pipeline rather than from hand estimates, and states what
must be measured before the search is trusted.

### 8.1 Per-A-scan operation ledger (derived from the crates)

Every figure below is counted from `crates/core/src/lib.rs`,
`crates/features/src/lib.rs` and `crates/ai/src/lib.rs` at `SPEC_BINS = 2048`,
`PAD_LEN = 2048` (`depth_bins = 1024`). Nothing is synthesized; these are
*operation counts* of the reference algorithm.

| Stage | Ops per A-scan | Derivation (code anchor) |
|---|---|---|
| background subtract | 2048 sub | `process`: `*s -= *b` per bin |
| k-resample | **0 MAC today** (identity grid), 2048×(sub+mul+add) ≈ 6144 with a calibration curve | `grid = (0..spec_bins).map(i as f32)`; interpolation `s[b]+(g-b)(s[b+1]-s[b])` |
| Hann | 2048 mul | precomputed `window`, `*r *= *w` |
| zero-pad | 0 writes today | `PAD_LEN = SPEC_BINS`, `scratch[n..].fill(0)` is empty |
| R2C FFT | **11 264 butterflies** (1024/stage × 11 stages) ⇒ **45 056 mult + 45 056 add** | `RealFftPlanner` plan on `pad_len = 2048` |
| log-magnitude | 1024 × (1 mul, 1 add, 1 `log2`) ≈ 3072 ops | `profile[i] = K*(p+1).log2()` over `depth_bins` |
| peak + CoM | ≤ 960 compares + ~6 weighted terms ≈ 1000 ops | `peak_depth`: scan `[gmin..gmax]`, then 5-bin CoM |
| features | O(W) per emitted window (W = tens) ⇒ amortized ~W ops/A-scan | `compute()`: mean/std, min/max, pene, spatter pairs, pore crossings, 8 sub-window means |
| verdict | 3 classes × 8 features = 24 MAC + 3 exp ≈ 30 ops | `Classifier::predict` softmax |

**Totals:** ≈45 000 MAC + ≈4 000 other ops per A-scan; the FFT is ~90% of
the compute. In a 4 µs / 1000-clock frame at 250 MHz, that is ~45 MACs per
clock — about 45 DSP48s sustained, plus LUT-based `log2`/`exp` tables. The
optimizer's search is therefore almost entirely an *FFT-scheduling* problem
with small stages around it; fusing Hann into resampling or log-mag into the
last butterfly saves hundreds of ops, not thousands.

### 8.2 The latency/throughput lever (replacing §2's hand estimate)

Two separate quantities must not be conflated:

1. **Throughput (transform completion rate).** One A-scan needs 11 264
   butterflies. With `p` butterfly units each doing one per clock at clock `f`:

   ```
   T_complete(p) = 11264 / (p · f)         throughput = p · f / 11264
   ```

   At 250 MHz: `p = 6 → 7.5 µs` (~133k A-scans/s), `p = 12 → 3.75 µs`
   (~267k/s), `p = 24 → 1.9 µs` (~533k/s). To reach 250 kHz with margin,
   **p ≈ 12**. The original "2–4 engines" corresponds to the lower-parallelism
   point (p≈6, two engines ≈250 kHz) — both are legal design points.

2. **Latency (how stale the depth value is).** A streaming radix-2 FFT's
   per-transform latency is ~N clocks (its delay lines sum to ≈N), i.e.
   **≈8.2 µs at 250 MHz, about two frames** — independent of `p` for that
   scheduling family. Fully spatializing all 11 264 butterflies would cut
   latency to ~log2(N) clocks but is ~11k units and impractical. Therefore
   the 4 µs frame budget is a **throughput** statement; a sub-frame latency
   deadline is a separate, unsourced control-loop requirement (§6) and cannot
   be assumed.

The optimizer's job is to choose `(p, engines, scheduling)` jointly against
DSP/BRAM budget and whatever latency the loop actually needs — not to assume a
fixed engine count or a 4 µs latency. This replaces §2's earlier optimistic
"2–5 µs" with the honest trade-off.

### 8.3 The surrogate, and how it must be calibrated

The repo has **no FPGA/HLS/synthesis tooling** (verified by grep — every
`hls|fpga|verilog|vivado` hit is this document), so the surrogate cannot be
trained today. Its training data must come from **Phase 2's HLS model**, not
from invented synthesis numbers. Concretely:

- **Input:** candidate dataflow graph (fused/pruned stages, `p`, quant widths).
- **Output:** `(area, timing, energy)` per candidate — the three quantities
  the Pareto front needs.
- **Gate before trust:** predictor error vs *measured* synthesis on held-out
  candidates, with the Frostbite analog as the target: recalibrate until
  model–measurement disagreement is ≤ ~5% in the dimensions that drive the
  decision (area/timing), not merely on the tuned set. Frostbite's initial
  ~250% divergence is the failure mode to avoid.
- **Never relaxed:** the golden-agreement constraint (§4.2, §7.3) stays hard;
  a surrogate that "improves" area by disagreeing with the goldens is a
  surrogate bug, not an optimization.
- **Held-out reporting** (Analog 6): report an in-sample and a held-out
  Pareto front; ship only candidates that pass the held-out front.

### 8.4 Quantization gates

- **Classifier (int8):** argmax equality vs the float Rust model on the
  preset/scenario corpus; probability differences in the per-mille range are
  acceptable. This is the existing `test_golden_accuracy` gate retargeted.
- **FFT (fixed point):** log-magnitude compression makes the *peak region*
  the only fidelity-critical part; gate the extracted depth (and CoM) against
  the float golden bit-exactly or within a stated tolerance, per stage. The
  prune action (§4.2) is allowed only if the peak region still matches.
  **§14 makes this gate executable**: an `i16`-in / `i32`-datapath radix-2 FFT
  over the §10 task graph, gated at `MAX_QUANT_ERROR = 5e-3` against the same
  golden.
- **No untested quantization:** each width choice carries its own gate; a
  candidate that passes wide and fails narrow is dropped, not averaged.

### 8.5 Action space and validity rules

Formalize §4.2 as a typed rewrite system so an agent can enumerate candidates:

- `fuse(a,b)` — legal only if b's output is a's single consumer (linearity);
- `parallelize(stage, p)` — legal only if p divides the stage's butterfly
  count and latency budget still holds;
- `quantize(wire, width)` — legal only if the golden gate passes;
- `prune(fft, region)` — legal only if the CoM gate passes;
- `abstain` — a legal answer; the search may return "no rewrite meets the
  budget" rather than forcing a candidate.

Output: a Pareto front over `(area, timing, energy)` with the winning config
bits, plus per-candidate golden agreement. This is the concrete artifact a
future Phase 3 produces.

### 8.6 What is not yet knowable

All §8 numbers are **derived operation counts**, not measured hardware. The
only executable ground truth in this repo is the Rust/WASM pipeline; Phase 2
must turn the ledger into measured cycle/area figures before the surrogate
can be trusted. Until then, §8 is a specification for the AI loop, not a
result of it.

---

## 9. What the oct-research corpus establishes — and what it does not

The sibling repo [`oct-research`](https://github.com/tobias-weiss-ai-xr/oct-research)
holds the machine-readable bibliography (`papers.yaml`, 60 entries,
categories method / application / evaluation / survey) that `docs/literature.md`
samples. Searching that corpus for `fpga`, `gpu`, `asic`, `hardware`,
`accelerat` returns **no dedicated hardware-acceleration paper**. So the FPGA
idea here is an engineering inference from the rates and algorithms the corpus
reports, not a claim the corpus supports.

What the corpus *does* fix:

| Anchor | Value | Source in oct-research (`papers.yaml`) |
|---|---|---|
| Inline coherent imaging line rate | **312 kHz**, µs-duration capture, adaptive kW-class keyhole control | Webster et al. 2014, *Optics Letters*, doi:10.1364/ol.39.006217 |
| ICI validated against synchrotron X-ray | **280 kHz** ICI vs 140 kHz radiography; **>80% within ±14 µm** | Fleming et al. 2023, *Additive Manufacturing*, doi:10.1016/j.addma.2023.103798 |
| Closed-loop penetration control | CLIP monitoring requires real-time analytics + adaptive control architecture; **the loop deadline is not stated** | 2020, *J. Laser Appl.*, doi:10.2351/7.0000086 |
| Real-time quality prediction | OCT depth signal + machine learning correlates with seam surface quality | 2020, *J. Laser Appl.*, doi:10.2351/7.0000077 |
| Scanning-OCT depth algorithms | seven pipelines compared; **intensity accumulation** most accurate for a measurement line | 2022, *Micromachines*, doi:10.3390/mi13122243 |
| Efficient depth extraction | DBSCAN noise removal + percentile filter; **<5%** mean error vs metallography | 2023, *Sensors*, doi:10.3390/s23115223 |
| Lower-rate sensor fusion | OCT + photodiodes at **40 kHz**, 87% classification | 2023, *J. Laser Appl.*, doi:10.2351/7.0000803 |
| Hidden T-joint seam tracking | OCT can predict misalignment before the beam misses the web | 2023, *J. Laser Appl.*, doi:10.2351/7.0001157 |

Consequences for this design, stated honestly:

1. **The rate envelope is sourced; the hardware is not.** 312 kHz (3.2 µs
   interval) and 250 kHz (4 µs) are the corpus's real-time anchors. Every
   FPGA timing/resource figure remains our derivation (§8), not a corpus claim.
2. **Accuracy is externally bounded.** ±14 µm against radiography (>80%)
   is the only published ICI accuracy bound in this corpus; it is a target for
   the golden/corpus gate, not a guarantee of our simulation.
3. **The control deadline stays open.** Paper 51 names closed-loop CLIP
   monitoring but does not state the required latency — which is why §4.2
   keeps `L` as a parameter, §8.2 refuses to assume a 4 µs latency, and §15's
   control law (depth → laser action) claims no deadline either.
4. **Algorithms matter as much as silicon.** Intensity accumulation and
   DBSCAN+percentile (§8.4's peak-region fidelity) are corpus-validated
   extraction methods; the FPGA's prune/quantize actions must preserve the
   chosen extractor's result, not just a pretty curve.
5. **The feasibility simulation should test both anchors.** A 250 kHz
   report is the preset; 312 kHz (3.2 µs) is the corpus's high-rate case and
   is included as a second configuration in §10's simulation.

### 9.1 Lean verification where it makes sense

Frostbite's ASL→Lean 4 stack (800 000+ lines of Lean, contracts as a single
source of truth) is the anti-hallucination device. In this repo we adopt it
**only for the abstract structural claims**, not for the numeric pipeline:

- `proofs/fft_mesh.lean` proves the cost arithmetic (11 stages × 1024 =
  11 264 butterflies; 45 056 MACs; 64 DSP48 for 16 tiles) and the
  **confluence lemma**: two disjoint local updates commute, and a local update
  leaves every other coordinate unchanged. That is the formal version of
  Frostbite's "any rewrite order gives the same result" and of §3.1's
  linearity/locality claim for the mesh simulation.
- `scripts/gates/gate_t10_lean.py` runs the proof and rejects `sorry`/`admit`.
- **What Lean does not verify:** floating-point FFT accuracy, timing/area,
  quantization fidelity, or silicon behaviour. Those stay with the realfft
  goldens and the harness gates; formalizing IEEE rounding and place-and-route
  is disproportionate and would not buy a decision the Rust oracle cannot
  already make.
- **Scale of the claim:** the proof is about the *model* (the scheduler and
  the task graph), not about a manufactured FPGA. It certifies determinism of
  the simulation, not of silicon.

This keeps the Lean layer lean: it answers exactly the question an AI rewrite
search needs ("does fusing/reordering preserve confluence?") and refuses the
questions that need measurement (§8.3).
### 9.2 What a 280 kHz A-scan rate means optically

A 280 kHz rate is a **nominal spectrometer readout rate**, not an effective
depth-measurement rate. Fleming et al. (2023, doi:10.1016/j.addma.2023.103798)
ran ICI at 280 kHz and report **71% "dark" A-lines**, giving an effective
acquisition rate of **81 kHz** (66-97 kHz over 1 ms windows). The nominal rate
is achievable with one high-speed line-scan spectrometer: 250 kHz is a 4 us
frame, and 2 us exposure plus 1.3-2 us readout is the camera dead time that
multiplexing avoids. Four 250 kHz spectrometers with a <50 ns optical switch
reach **1 MHz** (Kocaoglu et al. 2014, 1 MHz AO-OCT; Seong et al. 2021,
doi:10.1109/tim.2021.3073701). Other cutting-edge routes:

- **Space-division multiplexing:** 8 beams x 100 kHz VCSEL = **800 000
  effective A-scans/s** (Zhou et al. 2013, doi:10.1364/oe.21.019219).
- **FDML / MEMS-VCSEL swept sources:** 1 MHz, 1.6-3.2 MHz, and up to 6.7 MHz
  retinal OCT (Multi-MHz retinal OCT, PMC3799654; Britten et al. 2023).
- **Photonic-integrated-circuit spectrometers:** 55 kHz demonstrated, with a
  claimed 16x possible at faster ADC (Springer 2024,
  doi:10.1186/s43074-024-00150-7).

For welding, the binding limits are **light collection, shot noise and dark
A-lines**, not the camera alone. A 280 kHz ICI is demonstrated; 1 MHz is
ophthalmic-lab scale and not welding-proven. So the simulation's 312 kHz is a
nominal-rate design point; the control loop should treat the effective rate as
lower and tolerate dark measurements.
### 9.3 Which parameters are online, and which are not

The component primitives are sourceable; the design's area/timing is not.

| Parameter | Grounded value | Online source |
|---|---|---|
| DSP48E1 multiplier/accumulator | 25 x 18 two's-complement multiplier, 48-bit accumulator, 3-stage pipeline for full-speed multiply | AMD UG479 (7 Series DSP48E1 Slice User Guide) |
| DSP48E1 clock | up to 550 MHz on 7-series parts | AMD DS197 / DS180 |
| Block RAM | 36 Kb dual-port, usable as two independent 18 Kb blocks; synchronous read/write | AMD DS180 and 7 Series Memory Resources UG |
| Line-scan camera | 250 kHz = 4 us interval; 2 us exposure, 1.3-2 us readout; up to 312,000 lines/s (Basler Sprint) | Kocaoglu et al. 2014, doi:10.1364/BOE.5.004186; Povazay et al. 2008, doi:10.1117/12.817399 |
| Multiplexed spectrometer | four 250 kHz cameras + <50 ns optical switch => 1 MHz; space-time-division multiplexing => 1 MHz | Kocaoglu 2014; Seong et al. 2021, doi:10.1109/tim.2021.3073701 |
| Light source / axial resolution | Superlum BLM2D 864 +/- 37 nm; 6 um axial PSF | Fleming et al. 2023, doi:10.1016/j.addma.2023.103798 |
| ICI rates | 312 kHz (Webster 2014); 280 kHz nominal, 81 kHz effective (Fleming 2023) | doi:10.1364/ol.39.006217; doi:10.1016/j.addma.2023.103798 |
| ADC bandwidth | 2048 pixels x 250 kHz = 512 M samples/s (derived; the line camera, not a single ADC, is the component) | derived from the line-camera rate |
| Area, timing, power | not available for this design without synthesis | no source; must be simulated or measured |

So yes: **datasheet primitives and literature rates are online**. What is not online is our design's placed-and-routed area, timing, power and actual SNR; those remain model estimates.

§12 narrows exactly one of those four: the FFT kernel's DSP/BRAM/LUT/FF now
has a **calibrated estimate** fitted to published out-of-context synthesis
rows of a vendor FFT core, with an uncertainty band. That is an estimate of a
*different* design, scaled by our multiplier count — not a synthesis of this
design, and it says nothing about timing or power.

§13 adds two *counting* models on top of §10's schedule — routed tile-network
traffic, and the schedule's activity weighed into relative units — which close
the "counted but never priced" gap for the network and give the optimizer a
schedule-to-schedule power ordering. Neither produces a watt, a joule or a
nanosecond: the row above stays as it is.

§16 brackets the *point outputs* of §10–§15 as **intervals** — clock, latency,
rate and effective rate — which narrows nothing further but stops a single
number from being quoted as though the fabric clock and the dark-A-line
fraction were known. The row above stays as it is.


---

## 10. Mesh simulation result (not silicon)

> **This section is a model simulation, not silicon and not a synthesis
> result.** Nothing was synthesized, placed, routed, simulated at RTL or
> measured on hardware: no FPGA tool exists in this repository (§8.3). Every
> number below is *counted inside a Rust program* (`crates/fpgasim`) that
> models a 4×4 tile mesh as an architectural cartoon. The model's value is
> that it is deterministic, contract-checked and reproducible — run
> `cargo run -p fpgasim -- --report` and you get the same JSON numbers — not
> that it predicts what a real FPGA would do.

### 10.1 What was simulated

The 2048-point R2C FFT that `crates/core` runs on every A-scan (`SPEC_BINS =
PAD_LEN = 2048`, `depth_bins = 1024`), executed as an **interaction-net-style
task graph on a 16-tile mesh**, i.e. the Frostbite machinery that §7 reads as a
set of analogons:

- **Task graph:** 11 radix-2 stages × 1024 butterflies = **11 264** butterfly
  tasks (the §8.1 ledger). Each task names its two producers explicitly
  (the butterflies — or raw samples — that last wrote its two input
  elements), so a task can only issue when both inputs are ready. The graph,
  not a schedule, is what bounds the parallelism.
- **Tile mesh:** 16 tiles in a 4×4 grid, each with 128 words of local sample
  memory and its **own** work queue ([`VecDeque`]). There is no central
  scheduler object in the code: the simulator only advances the clock, and
  every tile decides for itself — run my own ready task, else steal from a
  neighbour with spare capacity, else park.
- **Spatial pipelining:** nothing serialises stages. A butterfly of stage 9
  runs as soon as *its* two parents are done, while other tiles are still
  draining stage 7. In the baseline run, stages 7-10 overlap for 267 clocks
  (448 → 714), and up to **4 different stages retire in the same clock**.
- **Cost model:** one butterfly per tile per clock (a butterfly is one complex
  multiply = 4 real multipliers ⇒ **4 DSP48 per tile, 64 DSP48 total**) at a
  modelled **250 MHz** clock. Cross-tile reads are counted but charged no
  extra clock.

What is *not* in the model, stated plainly: arithmetic is `f64` (a real
implementation would be fixed-point, so quantization error — §8.4 — is not
measured here); **delay-line buffering is not modelled**, so the reported
2.86 µs is a task-graph lower bound, not the ~N-clock latency of a streaming
systolic FFT (§8.2); network contention and routing are counted *after* the
fact (§13) but do not delay anything, and BRAM ports and clock gating are
absent; and the clock is a parameter, not a timing result.

### 10.2 Result at the two rate anchors

Baseline placement (`fpgasim::BASELINE_VARIANT`), 250 MHz, 16 tiles × 4 DSP48:

| Quantity | Value | Derivation |
|---|---|---|
| Butterflies per A-scan | 11 264 | 11 stages × 1024, §8.1 |
| DSP48 estimate | 64 | 16 tiles × 4 real multipliers |
| `clocks_to_complete` (steady state) | **713 clocks / A-scan** | 8 A-scans back-to-back: 5 702 clocks / 8 |
| `latency_clocks` (one isolated A-scan) | **715 clocks = 2.86 µs** | counted from first sample to last bin |
| Mesh utilisation | 98.5 % | 11 264 / (715 × 16) |
| Work stealing | 847 steals | 7.5 % of the butterflies changed hands |
| Idle tile-clocks | 176 (= 11 clocks × 16 tiles) | the whole of the lost parallelism |
| Cross-tile reads | 4 897 of 22 528 inputs (21.7 %) | the four cross-tile stages (7-10) |
| Golden agreement | **max abs error 1.5e-13** | vs `realfft` R2C on the same samples (bound 1e-4) |
| Confluence | byte-identical over 4 schedules | different placements and steal orders |

Against the two rate anchors of §1 and §9:

| Anchor | Frame budget | Mesh throughput | Mesh latency | Verdict |
|---|---|---|---|---|
| **250 kHz preset** (`config/presets/coaxial-oct-250khz.json`, 4.0 µs/frame) | 4.0 µs | 350 631 A-scans/s | 2.86 µs | **met** (1.40× margin) |
| **312 kHz ICI** (Webster et al. 2014, doi:10.1364/ol.39.006217, 3.2 µs/frame) | 3.2 µs | 350 631 A-scans/s | 2.86 µs | **met** (1.12× margin) |

So *inside this model* a 16-tile mesh with local queues and neighbour stealing
does close the OCT rate envelope at 64 DSP48 — roughly 7 % of the 900-DSP48
class part the gate allows, and consistent with §8.2's `p ≈ 12` estimate
(here p = 16, i.e. 11264 / 16 = 704 clocks is the hard floor, and the measured
715 clocks sits 1.6 % above it).

### 10.3 The finding that matters: placement, not the scheduler

The same FFT was run under four different "tile assignment seeds" — where a
butterfly of a cross-tile stage is homed is the only placement freedom the
model has. **All four produce byte-identical output** (the confluence property
of §3.3, checked bit-for-bit rather than to a tolerance), but their timing is
not alike at all:

| Placement | Clocks / A-scan | Latency @250 MHz | Throughput | 250 kHz | 312 kHz | Util. |
|---|---|---|---|---|---|---|
| blocked alternation (baseline) | 715 | 2.86 µs | 350 631 /s | met | met | 98.5 % |
| data-local ("compute where the data is") | 851 | 3.40 µs | 293 772 /s | met | **missed** | 82.7 % |
| data-local, upper output | 848 | 3.39 µs | 294 811 /s | met | **missed** | 83.0 % |
| scattered (hash) | 1017 | 4.07 µs | 245 821 /s | **missed** | **missed** | 69.2 % |

Read as an engineering result: **work stealing recovers most of a bad
placement but not all of it.** With a purely data-local placement the late
stages pile onto the tiles that own the low half of the array (per-tile loads
511…851 butterflies instead of 688…715); stealing pulls the imbalance back
from a potential 960-clock tail to 851 clocks — enough for the 250 kHz preset
but **not** for the 312 kHz ICI anchor. The scattered placement shows real
pipelining across all eleven stages and still loses, because every input
crosses the mesh. The levers are exactly the two Frostbite knobs of §7.2
(breadth = tiles, depth = pipeline) plus one the Frostbite report does not
have: **where the tasks live**.

This is also the honest limit of the claim: the model says a balanced
placement on 16 tiles meets 312 kHz *at 250 MHz with one butterfly per tile
per clock*. It does not say a real device achieves that clock, that a real
network is free, or that 64 DSP48 is the synthesized count — those remain
§8.6's "not yet knowable" until there is RTL to calibrate against.

### 10.4 How to reproduce, and what the gate checks

```sh
cargo test -p fpgasim                                   # 11 tests
cargo run -p fpgasim -- --report                        # one JSON object, last line
python scripts/gates/gate_t9_fpga_sim.py                 # GATE PASS
```

The report has exactly the keys `butterflies, tiles, stolen, clocks,
latency_clocks, dsp, deterministic, max_abs_error, schedule_variants, rates`,
where `rates` carries one row per anchor (`rate_hz`, `latency_us`,
`throughput_ascans_per_s`). The tests assert, independently of the report:

1. the graph has 11 264 butterflies on 11 stages × 16 tiles (§8.1 shape);
2. the mesh agrees with `realfft`'s R2C golden to ≤ 1e-4 (measured 1.5e-13);
3. **no butterfly ever runs before both of its inputs are ready**, no tile
   retires two butterflies in one clock, and no steal leaves the 4×4
   neighbourhood;
4. the same FFT is **byte-identical** across the schedule variants, and the
   variants really do produce different schedules (different steal counts);
5. spatial pipelining is real: ≥ 3 different stages retire in one clock,
   steals and cross-tile reads both happen, utilisation > 80 %;
6. throughput ≥ rate and latency ≤ frame at **both** 250 kHz and 312 kHz,
   DSP48 ≤ 900, and `clocks` never below the 704-clock resource floor.

### 10.5 What this does and does not change in the roadmap

- **Changes nothing about §7.1's negative constraint for the product.** The
  mesh is a *simulation vehicle* for the FFT kernel; the WeldScope pipeline
  stays streaming, single-consumer Rust with no runtime scheduler. §7.1's
  argument — that a fixed streaming kernel should not pay the 26 % network +
  scheduler tax — is *confirmed* by the table above: the best placement is the
  one that keeps 78 % of the butterfly inputs inside their own tile.
- **Gives Phase 2 a concrete contract.** Phase 2's cycle-accurate model can
  inherit the task graph, the golden comparison and the dependency /
  serialisation assertions as-is, and replace the `f64` arithmetic with fixed
  point under §8.4's gates.
- **Does not license a hardware claim.** 312 kHz is Webster et al. 2014's line
  rate (doi:10.1364/ol.39.006217) and 250 kHz is the preset; the ±14 µm
  accuracy bound of Fleming et al. 2023 (doi:10.1016/j.addma.2023.103798) is a
  property of their ICI validation against synchrotron X-ray, not of this
  simulation. The mesh inherits the *rate* envelope from the corpus and
  nothing else.

---

## 11. Post-processing adapter: from simulated spectra to depth profiles

> **This is a model, not silicon.** The adapter is Rust arithmetic
> (`crates/fpgasim/src/post.rs`) applied to the *simulated* spectra of §10.
> Nothing was synthesized, placed, routed or measured, no DSP block or BRAM
> footprint is claimed for it, and the profile it returns is not a depth
> measurement of any weld — it is the deterministic output of a model, in the
> same sense as the §10 mesh numbers.

§10 ends at "the mesh emits the 1024 complex bins of one A-scan". That is not
yet something a downstream step can consume: `crates/features` wants a
depth value per A-scan, `crates/ai` wants a feature vector, and a control loop
wants a number it can threshold. §11 closes that gap with one function, so the
whole chain is callable from a single process:

```rust
use fpgasim::SimConfig;

// 1. shape of the mesh (transform length, tiles, clock, rate anchors)
let config = SimConfig::default();

// 2. the simulated spectrum: 1024 complex bins for the default 2048 points
let spectrum = fpgasim::simulate_spectrum(&config, &config.samples());

// 3. the post-processing adapter: spectrum -> depth profile + dominant peak
let profile = fpgasim::depth_profile(&spectrum).expect("1024 complex bins");
assert_eq!(profile.bins.len(), 1024);          // one bin per spectrum bin
assert!(profile.peak_amp > 0.0);               // the keyhole peak at bin 300
```

`SimConfig` → `simulate_spectrum` → `depth_profile` is the production API of
the crate: the same three calls serve the published 2048-point default and any
other validated shape (`SimConfig { n: 1024, tiles: 8, ..Default::default() }`
simply yields a 512-bin profile), and `depth_profile` is shape-agnostic — it
takes any slice of complex bins, so it works on a `realfft` golden
(`fpgasim::golden_r2c`) or on captured data exactly as it works on the mesh
output. The adapter is the seam the rest of the repo can build against without
touching the mesh: **downstream `features`/`ai`/control code can consume
`DepthProfile` directly** — `bins` is a plain `Vec<f64>` of one value per depth
bin (the same 1024-bin shape as `crates/core`'s `depth_bins`), and
`peak_bin`/`peak_amp` are the two numbers the CoM peak engine of §2 exists to
produce.

### 11.1 The extraction rule (corpus-validated, not invented)

The rule is the one §9 names as corpus-validated ("intensity accumulation and
DBSCAN+percentile"), and it is the same arithmetic the native crates already
run, so the adapter adds no new algorithm to defend:

| Step | Operation | Code anchor | Result |
|---|---|---|---|
| 1. Intensity accumulation | `\|z\|² = re² + im²` per bin | `post::intensities` | power per depth bin |
| 2. Log-magnitude compression | `log2(intensity + 1)` | `post::depth_profile` | finite profile, `0 → 0` |
| 3. Percentile noise floor | nearest-rank `p = 0.75` over the intensities | `post::percentile` (`NOISE_PERCENTILE`) | robust floor |
| 4. Peak gate | argmax must exceed `floor × 2` | `PEAK_MIN_RATIO` | `peak_bin`, `peak_amp = \|z\|` |

Steps 1–2 mirror `crates/core::SdOct::process` (`profile[i] = K·(p+1).log2()`,
the `+1` keeping zero and silence finite); step 3 mirrors
`crates/features::DepthEstimator::Percentile` (nearest-rank, rounded
`p·(len−1)`). Consequences a reader can check in the tests:

* a synthetic spectrum with one dominant bin returns **that** bin and the
  modulus of that bin (amplitude, not power, so `|3 + 4i| → 5.0`);
* a **flat** spectrum reports *no* peak (`peak_amp == 0.0`, check
  `has_peak()`) instead of an arbitrary argmax — the same "no peak → `None`"
  behaviour `crates/core` has, which is what keeps a dark A-scan (§9.2's 71 %
  at 280 kHz) from becoming a fake depth;
* an **empty or too-short** slice is an `Err`, never a silent zero-depth
  measurement: 2 bins is the shortest legal R2C output (`MIN_BINS`), so only a
  truncated buffer is rejected. Non-finite input is rejected for the same
  reason;
* the profile is **deterministic** — same spectrum, byte-identical profile —
  which is what makes it usable as a golden for §8.4's quantization gates.

### 11.2 What the gate checks, and what it does not

```sh
cargo test -p fpgasim                       # 101 tests (9 on the adapter, 17 on §13, 12 on §14, 25 on §15)
python scripts/gates/gate_t13_fpga_post.py   # GATE PASS: POST
```

The gate asserts the adapter exists with its three fields and its
intensity/percentile rule, that `cargo test -p fpgasim` passes, and that this
document keeps the not-silicon disclaimer. It does **not** assert anything
about hardware: no cycle count, no DSP48, no latency is attributed to the
adapter, because none is modelled. On real silicon these four steps are the
log-magnitude and CoM peak engines of §2 (§8.1: 1024 `log2` + ~1000 peak/CoM
ops per A-scan), and a fixed-point implementation of them must pass §8.4's
peak-region fidelity gate against this `f64` reference — the adapter is the
oracle for that gate, not a claim about the gate's outcome.

---

## 12. Area model calibrated to published FFT synthesis (an estimate, not a synthesis)

> **This section is an area *estimate*.** Nothing in it was synthesized,
> placed or routed by us: the two rows it is fitted against are AMD's
> published out-of-context synthesis of their own FFT IP, and our numbers are
> that data scaled by our mesh's multiplier count. The value of the model is
> that it is *grounded* (no invented LUT counts), *cheap* (one function call,
> no tool flow) and *honest about its error* (a ± band on every fitted
> number) — which is precisely what objective 3 of §6 ("DSP/BRAM/LUT
> utilization ≤ budget") and the §8.3 surrogate need as an interim prior
> until real synthesis runs exist.

The model lives in `crates/fpgasim/src/area.rs`
(`fpgasim::area::estimate(&SimConfig)`), uses no new dependency, and returns
`AreaEstimate { dsp, bram36, lut, ff, lut_band, ff_band }`.

### 12.1 What is counted exactly

* **DSP48 = `tiles × dsp_per_tile`** — 64 for the default mesh (16 tiles × 4
  real multipliers). Arithmetic, no band: one butterfly is one complex
  multiply = 4 real multipliers.
* **36 Kb block RAM = `ceil((n·64 + (n/2)·64) bits / 36 864)`** — 6 for
  `n = 2048`. The mesh's sample memory is `n` 64-bit complex words (32-bit
  real + 32-bit imaginary, i.e. 16-bit fixed-point data with guard bits per
  §8.4) plus the `n/2` 64-bit complex bins of the R2C output that
  `crates/core` consumes; a 7-series 36 Kb block RAM is 36 864 bits (UG473 /
  DS180). Arithmetic, no band.

### 12.2 What is fitted, and against what

LUT and flip-flops cannot be counted, so they are fitted to the two published
out-of-context rows of AMD's FFT v9.1 LogiCORE IP (pipelined streaming I/O,
fixed point; PG109, <https://docs.amd.com/r/en-US/pg109-xilinx-fft>):

| n | LUT | FF | DSP48 | BRAM |
|---|-----|----|-------|------|
| 1024 | 3329 | 5690 | 32 | 8 × 18 Kb |
| 8192 | 5009 | 9510 | 50 | 1 × 36 Kb + 67 × 18 Kb |

**The finding that makes the fit defensible:** over that 8× length range the
logic-per-multiplier ratios barely move — 104.0 → 100.2 LUT/DSP48 (−3.7 %) and
177.8 → 190.2 FF/DSP48 (+7.0 %). A pipelined streaming FFT pays for its length
in block RAM, and its logic tracks its multiplier count. So the model has
exactly the two regressors the mesh exposes, and the fit is solved at run time
from the table above (no transcribed constants):

```text
lut = dsp × (116.869 − 1.284 · log2 n)      # LUT per DSP48
ff  = dsp × (136.521 + 4.129 · log2 n)      # FF  per DSP48, dsp = tiles × dsp_per_tile
```

**2048 is held out.** Only the 1024 and 8192 rows enter the fit, so the
default 2048-point mesh is a *prediction* at `log2 n = 11` — one third of the
way along the calibrated span — and the 16-tile replication is an
*extrapolation*: no published row describes a multi-engine mesh. The same
property is what makes the model usable as a prior: `estimate` on a
configuration shaped like a published engine (one tile, the IP's multiplier
count) reproduces that row's LUT/FF to within 1e-9 — the fit is anchored, not
free-floating.

### 12.3 The band

A two-point fit has zero residual by construction, so the band is derived from
what the two rows actually disagree about — the spread of their per-DSP ratios
(±1.9 % LUT, ±3.4 % FF around their mean) — and widened by prediction
direction:

| Configuration | Band | Why |
|---|---|---|
| 1024 ≤ n ≤ 8192 **and** `tiles == 1` | **±10 %** | ~3× the observed per-DSP spread |
| every replicated mesh (`tiles > 1`), or any length outside 1024…8192 | **±20 %** | extrapolation with no published anchor |

±20 % is the contract ceiling (`fpgasim::area::BAND_MAX_FRACTION`): no
reported band is wider. The default mesh is in the second row — its
replication is uncalibrated, so it gets the full allowance.

### 12.4 The default mesh, and how it scales

| Mesh (n / tiles / DSP48 per tile) | DSP48 | BRAM36 | LUT (band) | FF (band) |
|---|---|---|---|---|
| **2048 / 16 / 4 (default)** | **64** | **6** | **6576** (5261…7891) | **11 644** (9315…13 973) |
| 1024 / 8 / 4 | 32 | 3 | 3329 (2663…3995) | 5690 (4552…6828) |
| 2048 / 32 / 4 | 128 | 6 | 13 152 (10 521…15 782) | 23 289 (18 631…27 946) |
| 8192 / 32 / 4 | 128 | 22 | 12 823 (10 258…15 388) | 24 346 (19 476…29 215) |

Read as an engineering statement: at 64 DSP48 the default mesh is modelled at
**≈6.6k LUT and ≈11.6k FF** — a few percent of a mid-range 7-series part,
consistent with §10.2's "roughly 7 % of the 900-DSP48 class part". Note the
1024/8/4 row: it has the same multiplier count as the published 1024-point
core, and the model prices it at exactly that core's logic (3329 LUT / 5690
FF) while its block-RAM count is ours (3 × 36 Kb, not the IP's 8 × 18 Kb) —
the two columns come from different, and stated, places.

Scaling is monotone where the physics says it should be: DSP/LUT/FF grow with
replication (`tiles` or `dsp_per_tile`), block RAM grows linearly with `n`,
FF grow mildly with the stage count, and LUT are near-flat in `n` (published:
−3.7 % over three octaves) — length is paid in BRAM, not LUT.

### 12.5 What is deliberately not in the model

* **The tile network, work-stealing queues and crossbar muxes** are absent:
  no published FFT row contains such structure, so there is nothing to
  calibrate them against. This is the area-side twin of the timing model's
  decision to charge cross-tile reads no extra clock.
* **The published BRAM column is not used.** The IP keeps twiddle ROMs and
  frame buffers in block RAM; our mesh counts only its sample and output
  stores (§12.1). Same order of magnitude, different memory plan, stated
  rather than blended.
* **Nothing about timing.** §9.3's "area, timing, power" row stays partly
  red: only the DSP/BRAM/LUT/FF corner of it is grey. Power has a *counting*
  model since §13 (activity weighed into relative units) but still no watt, so
  that cell is grey at best.

### 12.6 How to reproduce, and what the tests check

```sh
cargo test -p fpgasim            # 11 area unit tests + 2 doctests, among the crate's tests
cargo run -p fpgasim -- --area   # one JSON object, last line
```

The `--area` JSON carries the exact counts, the fitted numbers, both bands, the
band fraction used and the "estimate, not a synthesis result" note, so a search
loop can consume it without reading the source. The tests assert, independently of the report:

1. the default estimate is `dsp = 64`, `bram36 = 6`, with positive LUT/FF;
2. DSP and BRAM36 are exact arithmetic (`tiles × dsp_per_tile`;
   `ceil(96·n / 36 864)` bits) at several lengths;
3. **both published rows are reproduced exactly** when the mesh is configured
   as that engine (one tile, the IP's multiplier count), and 2048 is absent
   from the calibration set — it is a held-out prediction;
4. every band is ordered (`low < estimate < high`), brackets its estimate and
   never exceeds ±20 %, and extrapolated bands (the default) are wider than
   calibrated ones (±10 %);
5. scaling is monotone in replication, block RAM grows with `n`, FF grow with
   the stage count, and LUT drift less than 5 % per octave — the published
   trend;
6. the estimate is a total function of the shape only: clock and rate anchors
   cannot change an area figure.

---

## 13. Routing, power and tile network (a model, not silicon)

> **This section is a model, not silicon.** The two models below contain no
> router, no arbitration, no switching capacitance and no clock tree, because
> no FPGA tool flow exists in this repository (§8.3) and no published row
> describes a multi-engine tile network (§12.5). What they contain is the
> *activity that the §10 schedule implies*, counted and weighed. Every figure
> is in **relative model units or plain counts** — never watts, joules or
> seconds — and every one of them reproduces bit-for-bit from a fixed seed.

§10 said plainly that "network contention, BRAM ports, routing and clock
gating are absent" and that cross-tile reads "are counted but charged no
extra clock". This section closes the *counting* half of that gap without
touching the timing model: `crates/fpgasim/src/network.rs` routes the reads
the mesh already counted, and `crates/fpgasim/src/power.rs` weighs what the
schedule did. Both are **post-hoc** views of a finished [`RunStats`]: they
change no clock, no butterfly and no output bit, and `--report` prints them
next to the §10 numbers as `network` and `power`.

### 13.1 The tile network: directed links, one word per clock

The network is the mesh's own grid — `tile_grid × tile_grid`, 4×4 by default —
with **directed links between Manhattan neighbours**: one link per direction of
every adjacency, so **48 directed links** on the default mesh (24 horizontal +
24 vertical). A non-square tile count keeps a sane topology, because the links
are read out of `Geometry::neighbours` rather than assumed.

Two rules define the cartoon:

1. **A link carries at most one word per clock.** A link is a wire, not a bus.
   Two words that want the same link in the same clock are counted as a
   **conflict** — counted, not serialised, because serialising them would
   change the schedule and the schedule belongs to §10's mesh.
2. **Every remote input read is routed along a Manhattan shortest path.** A
   *remote read* is an input element whose home tile differs from the tile that
   executed the butterfly — exactly the 4 897 reads of §10.2. The route is
   **dimension-ordered** (rows first, then columns): any dimension order is a
   shortest path on a full grid, and fixing one is what makes the traffic a
   function of the schedule alone — no router state, no adaptive choice, no
   randomness. A mesh with missing cells (a non-square tile count) takes a
   shortest path over the links that exist, still deterministic and never
   outside the mesh.

Hop `k` of a read issued in clock `t` occupies its link in clock `t + k`. The
transfer therefore *starts* when the butterfly issues and does not delay it:
this is a traffic model, not a latency model, and §10's 715 clocks are
unchanged.

Two invariants hold by construction and are asserted in the tests:
`sum(link_load) == hops`, and `max_hops <= 2 × (tile_grid − 1)` — i.e. **no
route on the 4×4 mesh is longer than 6 hops**, whatever the schedule does,
because that is the corner-to-corner Manhattan distance.

### 13.2 The traffic of one A-scan, and what placement does to it

Baseline placement (`BASELINE_VARIANT`), one isolated A-scan, 4×4 mesh:

| Quantity | Value | Derivation |
|---|---|---|
| Directed links | 48 | both directions of 24 adjacencies |
| Remote input reads | 4 897 | §10.2 (21.7 % of the 22 528 inputs) |
| **Network hops** | **7 308** | Σ route length over the 4 897 reads |
| **Link conflicts** | **1 730** | Σ over (link, clock) of max(0, words − 1) |
| Longest route (`max_hops`) | **3 hops** | ≤ 6, the mesh diameter |
| Busiest link | 407 words | `link_load` maximum |
| Idle links | 5 of 48 | `link_load == 0` |
| Clocks with traffic | 268 | of 715 (the cross-tile stages 7-10) |

The same FFT under the four §10 placements, one isolated A-scan:

| Placement | Clocks | Idle tile-clocks | Hops | Conflicts | Longest route |
|---|---|---|---|---|---|
| **blocked alternation (baseline)** | **715** | **176** | 7 308 | 1 730 | 3 |
| data-local (lower) | 851 | 2 352 | 6 806 | 1 750 | 3 |
| data-local (upper) | 848 | 2 304 | 6 794 | 1 668 | 3 |
| scattered (deliberately bad) | 1 017 | 5 008 | **56 346** | **39 058** | **6** |

Two readings, both honest:

* **Contention is real even in the good placement.** 1 730 collisions in 268
  clocks means a one-word-per-link mesh would have to arbitrate on ~6 % of the
  busy clocks. The timing model does not charge for that; a Phase 2 model with
  real link bandwidth must.
* **Minimising hops is not the objective.** The two data-local placements move
  *fewer* words (6 806 / 6 794 vs 7 308) and yet are 19 % slower, because they
  overload the tiles that own the low half of the array and idle 13× more
  tile-clocks. The scattered placement is the reductio: 7.7× the hops, 22× the
  conflicts, and it hits the 6-hop diameter. Network traffic is a *symptom* of
  placement, not the placement's score — the same finding as §10.3.

### 13.3 Power: activity counted, then weighed

`power::estimate` builds an activity ledger from the schedule and multiplies it
by five named relative weights. Per **executed butterfly** (11 264 per A-scan):

| Activity | Count per butterfly | Why |
|---|---|---|
| DSP multiplies | **4** | one complex multiply = 4 real multipliers (§8.1, `DSP_PER_TILE`) |
| BRAM reads | **2** | the two inputs `a` and `b` |
| BRAM writes | **2** | the two outputs `a ± w·b`, written in place |

and from the schedule itself: **network hops** (§13.1) and **idle
tile-clocks** (§10.2). Idle is *not* free: a parked tile still clocks its
queues, its steal comparator and its local memory, so it is weighed rather than
ignored — the one place where the power model scores the scheduler instead of
the datapath.

```text
dynamic_units = 1.0 · dsp_multiplies + 0.5 · (bram_reads + bram_writes)
              + 0.2 · network_hops   + 0.1 · idle_tile_clocks
static_units  = 0.05 · tiles · clocks        # every tile-clock, busy or not
total_units   = dynamic_units + static_units
```

| Weight | Value | Relative to a DSP multiply |
|---|---|---|
| `WEIGHT_DSP` | 1.0 | 1 |
| `WEIGHT_BRAM` | 0.5 | ½ |
| `WEIGHT_NETWORK_HOP` | 0.2 | ⅕ |
| `WEIGHT_IDLE_TILE_CLOCK` | 0.1 | ⅒ |
| `WEIGHT_STATIC_TILE_CLOCK` | 0.05 | ⅒, per tile-clock |

**These are model weights, not watts.** They are ordered the way a real design
would be — a multiplier dominates a block-RAM access, which dominates a hop
over a short directed link, which dominates an idle tile-clock — and they are
calibrated against *nothing*: no published row gives a per-activity energy for
a structure nobody has synthesized (§12.5). Their only claim is **relative**:
on the same mesh, a schedule that multiplies less, moves less data and parks
less scores lower.

For the default A-scan: 45 056 DSP multiplies, 22 528 + 22 528 BRAM accesses,
7 308 hops and 176 idle tile-clocks give **dynamic 69 063.2 + static 572.0 =
69 635.2 relative model units**. Across the four placements the totals are
**69 635 / 69 861 / 69 852 / 80 168**, i.e. the power model ranks the
placements exactly as the timing model does (§13.2) — a consistency check, not
an independent result, since both read the same schedule.

### 13.4 What is deliberately not in the model

* **No watts, ever.** Nothing here is comparable to a datasheet's quiescent or
  dynamic power; no figure in `network` or `power` is a measurement.
* **No clock gating, voltage/frequency scaling or leakage physics.**
  `static_units` is a flat per-tile-clock charge — the crudest possible
  stand-in for "the fabric is alive".
* **No network energy or latency.** The hop weight stands in for link
  switching; router buffers, arbitration and clock redistribution are not
  modelled, and a conflict costs no clock.
* **No memory hierarchy.** Every butterfly reads and writes its two words
  once: no caches, no row buffers, no DRAM, no BRAM port contention.
* **No feedback into the schedule.** Both models read a finished `RunStats`;
  neither changes a clock count, a steal decision or an output bit (asserted:
  the §10 numbers are byte-identical with the two views added).

### 13.5 How to reproduce, and what the tests check

```sh
cargo test -p fpgasim                                   # 101 tests (17 on these two models)
cargo run -p fpgasim --bin fpgasim -- --report          # one JSON object, last line
python scripts/gates/gate_t14_fpga_net_power.py          # GATE PASS: NET/POWER
```

`--report` gains two objects beside the §10 keys: `network` (`hops`,
`conflicts`, `max_hops`, `network_clocks`, `links`, `link_load`, `units`) and
`power` (the five counts, `dynamic_units`, `static_units`, `total_units`, the
`weights` they were computed with, and `units`). Both carry their units label
so nothing downstream mistakes a count for a measurement. The library exposes
them as `fpgasim::network_stats(&run)` and `fpgasim::power_estimate(&run)`,
which read the geometry out of the `RunStats` itself.

The tests assert, independently of the report:

1. **Topology**: 48 directed links on the 4×4 mesh, both directions of every
   adjacency present exactly once, nothing outside the mesh on a non-square
   tile count;
2. **Routing**: every route starts and ends where it should, never beats the
   Manhattan distance, is exactly Manhattan-long on a full grid, and steps
   only onto links that exist;
3. **Hops are counted**: `hops >= remote_reads`, `hops <= remote_reads ×
   max_hops`, `sum(link_load) == hops`, and `link_load` has one entry per
   link;
4. **Conflicts are possible**: the baseline already collides (1 730), the
   scattered placement collides 22× more, and conflicts are a *per-clock*
   count — the same load squeezed into one clock conflicts more;
5. **`max_hops <= 6`** on the 4×4 mesh over all four schedule variants, and
   `<= 2 × (tile_grid − 1)` on a 2×2 mesh;
6. **Power counts match the task counts**: `dsp_multiplies == 4 × executed`,
   `bram_reads == bram_writes == 2 × executed`, `network_hops ==
   network.hops`, `idle_tile_clocks == RunStats::idle`, and the three figures
   are exactly the weighted sums of those counts;
7. **The weights are the named ones** (1.0 / 0.5 / 0.2 / 0.1 / 0.05) and are
   ordered as the model claims;
8. **Determinism is unaffected**: two reports are equal, the §10 numbers
   (`clocks == 713`, `latency_clocks == 715`, byte-identical spectra over all
   schedule variants) are unchanged, and both views are pure functions of the
   run.

---

## 14. Fixed-point arithmetic path and the quantization gate (a model, not silicon)

> **This section is a model, not silicon.** There is no netlist, no DSP48
> instantiation, no place-and-route and no timing-closure run behind it: the
> datapath below is *arithmetic executed in Rust* with the widths a fabric
> would use. No number here is a measurement of hardware, none of it is
> synthesis output, and it does not change one clock of §10. What it is, is
> the §8.4 quantization gate made executable: a candidate width is accepted or
> dropped by a test, not by an argument.

§10 stated its own limit plainly: "arithmetic is `f64` — a real implementation
would be fixed-point". The mesh therefore proves the *algorithm* and the
*schedule*, and says nothing about quantization. This section closes that gap
at the only level a repository without a tool flow can close it honestly: by
**executing the same transform in the widths a fabric has**, and gating the
result against the same golden.

```text
samples (f64, peak |x| = 1)
  │ quantize            round(x · 32767), saturating      → i16
  │ integer_fft         radix-2 DIT over the §10 task graph,
  │                     Q15 twiddle ROM, i32 datapath     → i32 bin pairs
  │ fixed_fft           bin / 32767                       → Complex64, n/2 bins
  └ quantization_error  |fixed_fft − simulate_spectrum|∞  → the gate
```

### 14.1 The datapath, and why it is the same transform

| stage | width | what it holds |
|-------|-------|---------------|
| sample | `i16`, full scale `2^15−1` | one block-RAM word per real sample |
| twiddle ROM | `Q15` (`i32` pair) | `cos`/`sin` rounded to 15 fractional bits, unit magnitude |
| datapath | `i32` | every intermediate bin, all `log2(n)` stages |
| multiply-accumulate | `i64` | `i32 × Q15` is a 47-bit product, rounded back to sample scale |

Three choices make the comparison meaningful rather than a second, unrelated
FFT:

1. **It walks the §10 task graph.** `integer_fft` iterates `task_graph(&geom)`
   — the identical butterfly order, the identical bit-reversed load and the
   identical twiddle *angles* (the ROM is `twiddle_tables` rounded to `Q15`) —
   so the only difference between the two paths is the arithmetic. The graph is
   a DAG listed stage by stage, so a sequential pass is a legal execution of
   it; the mesh's scheduling freedom is irrelevant to the answer (§10's
   confluence), which is exactly why it can be flattened here.
2. **It rounds once per butterfly, at the twiddle product.** `p = round(b·w /
   2^15)`, then `a ± p` in `i32`. Every integer bit in between is kept: there is
   no per-stage right shift and no block-floating-point exponent.
3. **The scale is the golden's scale.** Quantizing with `2^15−1` (not `2^15`)
   and dividing by the same number at the end means bin 0 of `n` samples of
   value `v` is `n·v` on both paths, and the stimulus (peak `|x| = 1`) never
   saturates. The `n/2 + 1` integer bins keep the Nyquist bin; `fixed_fft`
   drops it for the same reason `simulate_spectrum` does (§11).

**The headroom is arithmetic, not luck.** An output bin is a sum of at most `n`
full-scale samples, so `|bin| ≤ n·32767` — 67 106 816 at the default shape, 32×
inside `i32::MAX`, and the longest transform that fits is `i32::MAX / 32767` =
65 538 points (65 536 as a power of two). `integer_fft` checks that bound at
entry and refuses a longer shape instead of letting a bin wrap.

### 14.2 The gate: measured error, bound and growth

`quantization_error(config, samples)` is `max_abs_error(fixed_fft,
simulate_spectrum)` — the largest distance between the fixed-point bins and the
`f64` bins of the **same samples**, over the `n/2` complex bins. Measured on the
crate's fixed stimulus (reproduce with `--quant`, §14.4):

| n | measured max abs error | peak bin of the golden | relative error | bound |
|---|------------------------|------------------------|----------------|-------|
| 256 | 5.7e-4 | 36.8 | 1.5e-5 | 5e-3 |
| 512 | 7.7e-4 | 79.0 | 9.7e-6 | 5e-3 |
| 1024 | 1.41e-3 | 160.9 | 8.7e-6 | 5e-3 |
| **2048 (default)** | **2.56e-3** | **311.9** | **8.2e-6** | **5e-3** |
| 4096 | 4.55e-3 | 606.3 | 7.5e-6 | 5e-3, nearly exhausted |

* **`MAX_QUANT_ERROR = 5e-3`** is the published gate, with ≈ 2× headroom at the
  default shape. It is one number for every shape, and a test asserts it at
  1024 and 2048 points; a candidate width that misses it is a **failed**
  candidate, dropped rather than averaged (§8.4's "no untested
  quantization").
* **Where the error comes from.** `1.1e-3` of the 2.56e-3 is the 16-bit input
  quantization alone — measured by transforming the *quantized samples* in
  `f64` and comparing with the golden of the samples — and the remainder is the
  `Q15` twiddle rounding of the `n − 1` butterflies that feed one output bin,
  each rounded to half an LSB.
* **It grows with `n`**, ≈ 1.8× per doubling, because one output bin is fed by
  `n − 1` rounded twiddle products. The *relative* error falls with `n` (the
  golden's peak grows linearly, faster than the error does), but the gate is
  stated in absolute bin units, which is what a downstream comparison sees. At
  4096 that absolute bound is nearly used up, and that is the honest reading of
  the table: a longer transform needs a gate *of its own* (a wider ROM, guard
  bits or a scaled FFT), not a wider tolerance.
* **The peak region survives.** §8.4 makes the peak region the only
  fidelity-critical part once log-magnitude compression is applied, and the
  tests assert the argmax bin of the fixed-point spectrum equals the argmax bin
  of the golden at both 1024 and 2048 points.

### 14.3 What is deliberately not in the model

* **It is not a bit-accurate model of any FFT core.** A real datapath rounds
  where its own pipeline rounds — per stage with guard bits, or a *scaled* FFT
  that shifts right every stage, or block-floating point — and its twiddle ROM
  has the width that core chose. This model rounds only at the twiddle product,
  keeps every integer bit in between and uses one `Q15` ROM. It is a
  *conservative cartoon*: it demonstrates that the hardware path is expressible
  in 16-bit samples and 32-bit intermediates inside a stated error, and it does
  not predict the error of any shipped core.
* **No rounding mode is attributed to a DSP48.** Half-away-from-zero at the
  input, round-half-up on the arithmetic shift, saturation instead of wrap at
  the `i16` ends — chosen because they are pure functions of the input, not
  because a vendor primitive behaves that way.
* **Quantization costs no clock.** The §10 timing model is untouched: 715
  clocks, 713 clocks, the same network traffic and the same power counts.
  Whether a fixed-point datapath meets 250 MHz is a place-and-route question
  this repository cannot ask (§12.5).
* **The mesh itself still runs in `f64`.** `simulate`, `--report` and the §10
  numbers are byte-identical to before this section existed; `quant` is a
  separate path that shares the graph, not a change to the simulator.
* **No dither, no clipping analysis, no stimulus beyond the fixed seed.** The
  stimulus peaks at `|x| = 1` by construction, so saturation is exercised by
  the unit tests (`quantize` on `±2.0`) and never by the reported figure.

### 14.4 How to reproduce, and what the tests check

```sh
cargo test -p fpgasim                                   # 101 tests (12 on this section)
cargo run -q -p fpgasim --bin fpgasim -- --quant        # one JSON object
python scripts/gates/gate_t15_fpga_quant.py             # GATE PASS: QUANT
```

`--quant` prints the gate as one JSON object: `n`, `sample_bits`, `twiddle_bits`,
`bins`, `max_abs_error`, `bound`, `pass` and a `units` label ("absolute
complex-bin error vs the f64 realfft golden"), so nothing downstream can
mistake it for a measurement of silicon. The library exposes the path as
`fpgasim::fixed_fft` / `fpgasim::quantization_error` (re-exported from `lib.rs`)
plus `fpgasim::quant::{quantize, integer_fft, quantize_twiddles,
quantization_report, MAX_QUANT_ERROR}`.

The tests assert, independently of the JSON:

1. **Quantization is exact where it must be**: `±1.0 → ±32767`, `0 → 0`,
   half-away-from-zero rounding, saturation at `±2.0` (never a wrap), and a
   non-finite sample becomes a zero sample;
2. **The ROM is `Q15` and unit magnitude**: one table per stage of length
   `2^stage`, every `|w|²` within one LSB² of `2^30`, the DC twiddle of every
   stage exactly `1 + 0i`;
3. **The transform is an FFT**: an impulse at full scale gives a flat spectrum
   within `log2(n)` LSB per bin, and a constant input gives exactly `n·c` in bin
   0 with every other bin exactly zero;
4. **The default gate holds**: the 2048-point error is finite, `<= 5e-3`,
   non-zero (the path really rounds) and below `1e-4` of the golden's peak;
5. **The non-default shape holds too**: 1024 points, 512 bins, error `<= 5e-3`
   and strictly smaller than the 2048-point error;
6. **The peak bin is preserved** at 1024 and 2048 points (§8.4);
7. **It is deterministic**: repeated runs are bit-identical, the error is
   bit-identical, and `integer_fft` is a pure function of the `i16` samples;
8. **The headroom is arithmetic**: `n·32767` fits `i32` with 32× to spare at
   both published shapes, the measured peak integer is inside that bound, the
   `i32 × Q15` product fits `i64`, `MAX_TRANSFORM == 65 538`, and a 131 072-point
   transform is refused rather than wrapped;
9. **The report carries its verdict and its units**, and the lengths are
   enforced: a wrong-length input panics in `fixed_fft`, `integer_fft` and
   `quantization_error`.

---

## 15. Closed-loop control: from depth profile to laser action (a model, not silicon)

> **This section is a model, not silicon — and not a weld recipe.** Nothing
> here drives a laser, closes a loop on a real machine or holds a validated
> process window. The "actuator" is two `f64` numbers computed from the §11
> depth profile in plain Rust, with gains that were *chosen* and not
> identified from any process. No number in this section is a measurement, a
> datasheet value or a synthesis result, and it changes no clock of §10.

§11 stopped at monitoring: it turned the simulated spectrum into a depth
profile and its dominant peak. That is the last *observation* in the chain, and
a monitor that only observes is not a controller. This section closes the loop
the project is actually about — *measured depth → laser action* — at the only
level this repository can close it honestly: as a **control law on simulated
profiles**, executable and testable, with the plant it would act on left
explicitly out of the model.

```text
SimConfig -> run_mesh -> depth_profile (§11) -> control::step -> ControlAction
  2048 pts     16 tiles      peak_bin, peak_amp      |       laser_power_w (W)
                                         peak deeper? ---->  speed_mm_s (mm/s)
                                         peak shallower?     defect
                                         no peak? hold
```

`fpgasim::control::closed_loop(config, frames, target_bin)` runs that chain
over a sequence of A-scans and returns **one action per frame**;
`fpgasim::control::step(profile, target_bin, base_power_w, base_speed_mm_s)`
is the single-step law for a caller that already holds a profile.

### 15.1 The rule

Depth bins grow with depth, so "the measured peak is deeper than the target" is
`peak_bin > target_bin`. Heat input per millimetre has to fall when the weld
penetrates too far and rise when it does not penetrate far enough, and the two
actuators move heat input in the same direction — power up, or slower travel,
means more energy per millimetre. The law therefore moves **both** knobs
together, by one signed fraction:

| measured peak | `u` | `laser_power_w` | `speed_mm_s` | `defect` |
|---|---|---|---|---|
| deeper than target (`err > 0`) | `+` | below base | above base | `over_penetration` |
| shallower than target (`err < 0`) | `-` | above base | below base | `incomplete_penetration` |
| on target (`err == 0`) | `0` | base | base | `None` |
| **no peak** (dark A-scan) | - | base | base | `None` |

with `err = peak_bin - target_bin` in bins and
`u = clamp(err * GAIN_PER_BIN, +-MAX_ADJUST)`.

| constant | value | status |
|---|---|---|
| `GAIN_PER_BIN` | 0.005 per bin | **chosen**, round, uncalibrated — no source identifies it |
| `MAX_ADJUST` | 0.20 (±20 % per frame) | **chosen**: bounds one frame's demand and keeps both actuators positive |
| `DEAD_BAND_BINS` | 0 | **chosen**: every measurable bin corrects; a real loop would want hysteresis here |
| `BASE_POWER_W` / `BASE_SPEED_MM_S` | 1000 W / 50 mm/s | **an arbitrary model operating point**, not a datasheet value and not a weld recipe |
| `DEFECT_SHALLOW` | `incomplete_penetration` | the repo's own defect class (`crates/sim::Defect::Incomplete`), anchored by Sokolov et al. 2020, doi:10.2351/7.0000086 |
| `DEFECT_DEEP` | `over_penetration` | **this module's symmetric label** for "deeper than target", not a class from the corpus |

Three properties of the rule are asserted rather than argued:

1. **A dark A-scan is not a correction.** When nothing stands above the noise
   floor (§11's `peak_amp == 0`) there is no depth to correct against, so the
   loop holds the operating point and reports `defect = None` instead of
   inventing an error out of an argmax. Whether a *run* of dark frames is a
   fault (optics blocked, keyhole lost) is `crates/detect`'s verdict, not this
   law's.
2. **The law is bounded and scale-free.** The clamp keeps a wild frame from
   demanding an impossible action (never a negative power, never a negative
   speed), and because the law is multiplicative its behaviour does not depend
   on the arbitrary operating point — doubling the base doubles the action and
   changes nothing else.
3. **The result does not depend on the mesh's schedule.** §10's confluence
   carries through: the same frames under any schedule seed give bit-identical
   actions, because the profile is a pure function of the spectrum and the
   spectrum is confluent.

### 15.2 What is deliberately not in the model

* **No plant.** `closed_loop` maps a *given* sequence of A-scans to actions;
  the frames are the input, not the consequence of the previous action. A real
  loop closes through the melt pool — milliseconds of thermal inertia, a laser
  that ramps, a stage that accelerates — and none of that is here, so this
  section says nothing about stability, overshoot, gain margins or settling
  time. `control::ramp_frames`, which `--control` uses, is a *stimulus* (a
  depth ramp crossing the target) in exactly the sense `sample_spectrum` is: it
  is not a weld pool answering the loop.
* **No deadline is claimed.** The decision is arithmetic on the §11 profile and
  adds no clock to the §10 mesh count, but whether decision + actuation fits
  inside the weld's response time is precisely §9's "the control deadline stays
  open" — a real-time claim this repository cannot make.
* **The gains are not identified.** No paper in `docs/literature.md` gives a
  gain for OCT-in-the-loop laser welding, and no experiment here identifies
  one. The constants make the law's *shape* executable and testable; they are
  not a tuning, and the ±20 % clamp is not a process window.
* **No unit conversion, no `physics` block.** The error is in bins and the
  actuators are in W and mm/s because the caller names the operating point.
  Mapping a bin error to micrometres (the optional `physics` block of a recipe)
  and a depth error to a *heat input* error is process knowledge this repo does
  not have, so it is not faked here.
* **Nothing is synthesized.** The law is a handful of multiplies on a value the
  §2 peak/CoM engine already produces; no DSP48, BRAM, LUT or clock is
  attributed to it, and §12's area estimate is unchanged.

### 15.3 How to reproduce, and what the tests check

```sh
cargo test -p fpgasim                                    # 101 tests (25 on this section)
cargo run -q -p fpgasim --bin fpgasim -- --control       # one JSON object, last line
python scripts/gates/gate_t16_fpga_control.py            # GATE PASS: CONTROL
```

`--control` prints the loop over a 9-frame depth ramp that crosses the target
bin (300, the keyhole bin of the crate's own stimulus): four frames shallower
than the target ask for more power and less speed, one frame lands on target
and holds the base action, four deeper frames ask for less power and more
speed. Every action carries `laser_power_w`, `speed_mm_s`, `defect` and a
`units` label ("model operating point (W, mm/s) — not a weld recipe, not
silicon"), and the sequence carries `frames`, `held`, `reduced_power`,
`raised_power`, the gains and a `model` disclaimer, so nothing downstream can
mistake it for a measurement of a laser. The library exposes the law as
`fpgasim::step` / `fpgasim::closed_loop` / `fpgasim::ControlAction` (re-exported
from `lib.rs`) plus `fpgasim::control::{correction, depth_stimulus, ramp_frames,
summary}` and the constants of §15.1.

The tests assert, independently of the JSON:

1. **Deep reduces, shallow raises**: a peak 20 bins deeper than the target
   gives 900 W / 55 mm/s, and a peak 20 bins shallower gives 1100 W / 45 mm/s —
   both actuators, by the same fraction, in opposite directions, and exactly
   mirrored around the base;
2. **A single bin corrects** (`DEAD_BAND_BINS == 0`), and an out-of-range
   target clamps instead of panicking;
3. **A dark profile holds the base action** with `defect == None` — for a
   silent spectrum, a flat spectrum, an empty profile, and a frame whose samples
   are not finite (which degrades to a dark frame instead of aborting the run);
4. **On target holds the base action**, also with `defect == None`;
5. **The correction is bounded** at ±20 % of either actuator, keeps both
   actuators positive, and the two fractions always sum to zero;
6. **The law is scale-free**: the action scales with the operating point and
   its label does not change;
7. **The stimulus is honest**: `depth_stimulus` really puts the peak at the
   requested bin (256 and 2048 points, four depths), reproduces byte for byte,
   and refuses a depth or a length it cannot build;
8. **The loop returns one action per frame**, each equal to the `step` of that
   frame's own profile, and the sequence tracks the ramp (shallower frames
   raise power, deeper ones reduce it, power falls monotonically as the ramp
   deepens, the on-target frame holds);
9. **It is deterministic and confluent**: repeated runs are bit-identical, and
   the same frames under any of the crate's schedule variants give the same
   actions;
10. **It runs on the published default shape**, where the crate's own stimulus
    peaks at bin 300 and the loop therefore holds the base action;
11. **The contract is enforced**: an empty sequence gives no actions, and an
    invalid `SimConfig` or a wrong-length frame panics with the crate's usual
    messages;
12. **The JSON carries its units and its verdict**, and `summary` counts the
    frames and the two directions.

---

## 16. Uncertainty bands: outputs as intervals, not false point estimates (a model, not silicon)

> **This section is a model, not silicon.** The bands below are intervals
> *around* the §10–§15 model outputs, anchored on literature rates and on a
> *stated* engineering clock limit. Nothing was synthesized, placed, routed,
> timed or measured, no band is a confidence interval (no distribution, no
> variance, no sample size stands behind any end of one), and no band changes
> a clock of §10. What the bands do change is how the numbers may be *quoted*.
>
> **The bands are not sensor uncertainty.** They bracket *FPGA model outputs* —
> a clock envelope, a latency derived from one clock count, a nominal and an
> effective A-scan rate — over a modelled fabric and a modelled data path. They
> say nothing about how far a depth sits from the truth. The depth-side terms are
> three separate quantities and none of them is a band of this section: the OCT
> **axial resolution 12 µm** (an instrument scale, `physics.axial_resolution_um`),
> the **keyhole-mapping error 0.11 mm** (a process / placement error, Sokolov
> et al. 2020, doi:10.2351/7.0000336) and the **shape-dependent bias**
> (unmeasured, labelled, no value). They are tabulated and kept apart in
> **`docs/measurement-uncertainty.md`**; quoting a §16 band beside a depth number
> would turn a timing model into a measurement uncertainty, which it is not.

Every earlier section answers with a number: 715 clocks, 2.86 µs, 350 631
A-scans/s, 6576 LUT. Each is honest about being counted in a model — and each
is still a **false point estimate** the moment a reader asks "at which clock?",
"for which sensor?" or "how many of those A-lines were dark?". §12 already
brackets its *fitted* LUT/FF with a band; this section brackets the *point
outputs* with the range of their inputs, which is a different operation and
needs its own anchors.

```text
clock            250 MHz ……………………… 600 MHz     modelled clock → engineering limit
latency          1.19 µs ……………………… 2.86 µs     the SAME 715 clocks, divided by both
rate             250 kHz ……………………… 312 kHz     coaxial OCT preset → Webster 2014
effective rate    81 kHz ……………………… 312 kHz     Fleming 2023 → Webster 2014
```

### 16.1 The four bands, and where each end comes from

| band | low end | high end | what kind of number the ends are |
|---|---|---|---|
| **clock** | 250 MHz = `fpgasim::CLOCK_HZ`, the clock every §10 figure is reported at | 600 MHz = `CLOCK_MAX` of `scripts/fpga_feasibility.py` | an engineering envelope, not a datasheet row |
| **latency** | one isolated A-scan **at 600 MHz** (1.19 µs) | the same A-scan **at 250 MHz** (2.86 µs) | a *derived* band: one clock count, two clocks |
| **rate** | 250 kHz, `config/presets/coaxial-oct-250khz.json` (4 µs frame) | 312 kHz, Webster et al. 2014, doi:10.1364/ol.39.006217 | literature / product-class anchors (§9.3) |
| **effective rate** | 81 kHz, Fleming et al. 2023, doi:10.1016/j.addma.2023.103798 | 312 kHz, Webster et al. 2014 | a *measured effective* rate and a *nominal* line rate |

Three bands are spans of the world — the clock a fabric might close at, the
rate a sensor might demand, the rate a loop might actually get. The latency
band is the interesting one, because it is **propagated rather than guessed**:
the mesh counts clocks, and a clock count is a property of the task graph and
the placement, not of the clock (`run_mesh` never reads `SimConfig::clock_hz`).
So `uncertainty::bands` measures the latency **once** — the same 715 clocks
`simulate` reports — and divides it by both ends of the clock band. No second
simulation, no ±20 % rule of thumb: the band is exactly as wide as the clock
uncertainty that causes it.

**Why 600 MHz is not a timing claim.** AMD's DS197/DS180 quote the DSP48E1
slice at up to 550 MHz on 7-series parts (§9.3), and 600 MHz is the
`CLOCK_MAX` the feasibility sweep already uses as a *conservative DSP-heavy
timing-closure limit*. The band's top therefore sits above the one datasheet
figure in this area **on purpose**: a multiplier toggling at 550 MHz says
nothing about whether *this* mesh closes timing at 600 MHz, and nothing in this
repository claims it does. The band says "anywhere in this range"; it does not
say "we reach the top of it". Likewise 250 MHz is the conservative end — §10.3
shows a 1017-clock placement that already misses 312 kHz at 250 MHz.

**Why the effective-rate band is not the rate band.** §9.2 established the
distinction: Fleming et al. ran inline coherent imaging at a **280 kHz
nominal** rate and report **71 % "dark" A-lines**, i.e. **81 kHz effective**
(66–97 kHz over 1 ms windows). The nominal band is what the sensor delivers;
the effective band is what the loop *gets*. Its upper end is the nominal line
rate itself — the no-dark-A-line case — so the same Webster anchor closes both
bands. Two honest asymmetries, stated rather than smoothed over:

* the low end is the published **mean** effective rate, so a 1 ms window can dip
  to 66 kHz, *below* the band; the per-window spread is a second-order widening
  this model does not fake;
* the two ends are different *kinds* of number (a measured effective rate and a
  nominal line rate), which is why every band carries its anchor labels into
  JSON instead of just its two numbers.

### 16.2 The contract a caller can check

1. **Ordered** — `low <= high` for every band, for every input. `Band::new`
   sorts its ends and collapses a non-finite end to `0.0`, so no NaN can
   produce an inverted interval.
2. **Bracketing** — each band *contains* the point value it brackets: the
   configured clock, the configuration's own rate anchors, the caller's
   effective-rate estimate, and the latency at the configured clock. A point
   outside the anchors **widens** the band (`Band::including`) instead of
   falling out of it, because an interval that excluded its own point estimate
   would be the false precision this section exists to remove.
3. **Deterministic** — the clock count comes from one mesh run of the crate's
   fixed stimulus under `BASELINE_VARIANT`, so the same `SimConfig` gives the
   same bands bit for bit.
4. **Labelled** — `--uncertainty` prints each band as `[low, high]` with its
   unit, its two anchor labels and a `note` that says the bands are not
   silicon, not a synthesis result, not a measurement and not a confidence
   interval.

### 16.3 What the bands do and do not change

* **What changes is the quoting.** "The mesh answers in 2.86 µs" becomes "the
  mesh answers in **1.19–2.86 µs** over the 250–600 MHz envelope", and "the loop
  runs at 312 kHz" becomes "the loop gets **81–312 kHz** of usable A-lines".
  Both are true at once; only the second survives contact with a fabric that
  closes at 400 MHz and a weld that returns 70 % dark A-lines.
* **What does not change is any §10 verdict.** The bands are intervals *over*
  the model, not a re-run of it: 715 clocks, 713 clocks, the traffic counts,
  the power units and the §12 area estimate are byte-identical, and
  `--report`/`--area`/`--quant`/`--control` print what they printed before.
* **The band is not a worst-case analysis.** Nothing combines the bands: a
  600 MHz fabric *and* a 312 kHz rate *and* zero dark A-lines is not a joint
  claim, and the band edges are not simultaneous. Reading them as a corners
  analysis would invent a correlation this repository has no source for.
* **No distribution, no probability.** A value in the middle of a band is not
  more likely than one at its ends; the bands are the furthest-apart defensible
  anchors, which is all the sources support (§6).
* **The bands are not sensor uncertainty.** No band of this section is the OCT
  axial resolution (12 µm, an instrument scale), the keyhole-mapping error
  (0.11 mm, Sokolov et al. 2020, doi:10.2351/7.0000336, a process / placement
  error) or the shape-dependent bias (unmeasured, labelled). Those three terms
  are separated, with their sources, in `docs/measurement-uncertainty.md`; a
  timing band is not an error bar on a depth, and none of the three is a band
  width here.

### 16.4 How to reproduce, and what the tests check

```sh
cargo test -p fpgasim                     # 116 tests (15 on this section) + 12 doctests
cargo run -q -p fpgasim --bin fpgasim -- --uncertainty       # one JSON object, last line
python scripts/gates/gate_t17_fpga_uncert.py                 # GATE PASS: UNCERT
```

The library exposes the bands as `fpgasim::bands` / `fpgasim::Band` /
`fpgasim::UncertaintyReport` (re-exported from `lib.rs`) plus
`fpgasim::uncertainty::{latency_clocks, latency_us, CLOCK_LOW_HZ,
CLOCK_HIGH_HZ, RATE_LOW_HZ, RATE_HIGH_HZ, EFFECTIVE_RATE_LOW_HZ,
EFFECTIVE_RATE_HIGH_HZ}` and the anchor labels. `bands(&config,
effective_rate_hz)` takes the caller's point estimate of the effective rate,
because that estimate is the one input the configuration does not carry.

The tests assert, independently of the JSON:

1. **`low <= high` for every band**, on the default mesh and on five other
   shapes/rates — including a NaN effective rate and an infinite one — and
   every band is non-negative and contains its own ends;
2. **The default bands contain the point values**: the modelled 250 MHz, the
   reported 2.86 µs (equal to `simulate`'s own `latency_us`, and the band's
   high end), both configured rate anchors, and the effective rate passed in;
3. **The effective-rate band is the literature span** — exactly 81 kHz to
   312 kHz, containing both — and the nominal rate band is exactly 250 kHz to
   312 kHz;
4. **The latency band is recomputed, not guessed**: `latency_clocks` is 715 and
   equals `SimReport::latency_clocks`, the band ends are that count divided by
   both ends of the clock band, and the band is a real interval (1.19 µs to
   2.86 µs, not collapsed);
5. **It is deterministic**: two calls are bit-identical (`to_bits` on every
   end) and give the same JSON;
6. **The clock band is the published envelope** — 250…600 MHz, containing the
   550 MHz DSP48E1 figure rather than claiming to beat it — and the latency
   band follows the mesh (a 1024/8 mesh is faster at both ends);
7. **Out-of-band points widen instead of escaping**: a 125 MHz or 700 MHz
   configured clock, a 500 kHz rate anchor and a 500 kHz effective-rate
   estimate each stretch their band and leave the literature anchor inside it;
8. **`Band::new` is total and ordered**: swapped ends are sorted, and a NaN or
   infinite end collapses to `0.0` (`Band::ZERO`) instead of poisoning the
   ordering; `including` never shrinks a band and ignores non-finite values;
9. **An unusable clock has no finite latency**: `latency_us(715, 0)` is `inf`
   rather than a plausible-looking number, while `latency_us(715, 250 MHz)` is
   exactly 2.86 µs;
10. **The JSON carries its units, its anchors and its disclaimer**: both DOIs
    appear in the effective-rate labels, the units are `Hz`/`us`, every band
    serialises as an ordered `[low, high]`, and the note says "not silicon" and
    "not a confidence interval";
11. **The anchors agree with the crate's own constants** (`RATE_PRESET_HZ`,
    `RATE_ICI_HZ`, `CLOCK_HZ`) and name their sources;
12. **An invalid `SimConfig` panics the way the rest of the crate does** instead
    of silently producing bands;
13. **Only the effective band depends on the effective rate**, and Fleming's
    97 kHz window figure widens nothing because it is already inside the
    anchors.

---

## 17. Downstream chain simulation: one A-scan through every stage (a model, not silicon)

> **This section is a model of assumptions, not silicon — and not a weld
> recipe.** `crates/chain` composes stages that each already had a section and
> a gate of their own; it adds no new physics, no new hardware and no new
> claim. The spectrum comes out of the §10 mesh model, the profile out of §11's
> extraction rule, the class out of `ai/weights.json` (a model fitted on
> *simulated* features), and the action out of §15's chosen, uncalibrated law.
> No number below is a measurement, a datasheet value or a synthesis result.

§§10–16 built the downstream path one stage at a time, each with its own gate:
the mesh that produces a spectrum, the adapter that turns a spectrum into a
depth profile, the control law that turns a profile into an action. What none
of them showed is **one A-scan travelling the whole distance** — which is the
only way to see the assumptions the stages make about each other. That is what
`crates/chain` is for:

```text
frame -> simulate_spectrum -> depth_profile -> peak_bin ------> FeatureExtractor
        (§10, 16 tiles)      (§11)             |                (crates/features)
                                               |                       |
                                          Option<f32>             features::to_vec
                                          depth in bins,               |
                                          None if dark           ai::Classifier::predict
                                          (no invented depth)          |
                                                          class + confidence
                                                               |
                                                    fpgasim::control::step (§15)
                                                               |
                                              ControlAction: laser_power_w (W), speed_mm_s (mm/s)
```

`chain::run_chain(config, frames, target_bin)` runs that **once per frame** and
returns one `ChainStep` per frame: the frame index, the profile's peak
(`peak_bin`, `peak_amp`), the feature window the extractor emitted at that
frame (`None` while the window is still filling), the class and confidence the
classifier gave that window (`"warmup"` / `0.0` when there is none), and §15's
`ControlAction` for that frame's own profile. `--report` prints the whole run
as one JSON object (`{"steps": [...]}`) with a `units` label on every step and
a `model` disclaimer on the whole report.

### 17.1 The joints, and the unit at each of them

| joint | value | unit | status |
|---|---|---|---|
| spectrum -> profile | `depth_profile` (§11) | `log2(|z|^2 + 1)` per bin, `peak_amp = |z|` | §11's rule, unchanged |
| profile -> features | `peak_bin as f32`, or `None` when `peak_amp == 0` | **bins** | the repo's own unit; no conversion faked |
| feature window | `FeatureExtractor::new(80, 250.0, 15.0)` | 80 frames, 250 bins, 15 bins | the `features` service's own constants, not new tunables |
| features -> verdict | `ai::Classifier::predict(&features::to_vec(f))` | 8 features in, one of 5 classes out | `ai/weights.json`, compiled in |
| profile -> action | `control::step(profile, target_bin, 1000.0, 50.0)` | W, mm/s | §15's arbitrary operating point and chosen gains |

Three unit facts are worth stating plainly, because they are where such a
chain usually goes wrong:

* **Depth is in bins, everywhere.** `AGENTS.md`'s invariant holds here too:
  micrometres exist only through a recipe's optional `physics` block, which
  this crate does not read. The feature extractor's `250.0` penetration
  threshold and `15.0` spatter delta are therefore **bins**, not micrometres —
  exactly as they are in `crates/features`'s own binary, which feeds
  `peak_of`'s bin index into the same extractor. Nothing in this chain
  multiplies a bin by a scale factor it cannot justify.
* **Confidence is unitless, in `0.0..=1.0`.** It is the softmax probability of
  the predicted class, and it is *not* a probability that the weld is sound:
  the model was fitted on simulated features (assumption 4 below), so its
  confidence measures agreement with that training distribution and nothing
  else.
* **The action is a model operating point.** `1000 W` and `50 mm/s` are §15's
  arbitrary round numbers; every action carries
  `model operating point (W, mm/s) — not a weld recipe, not silicon`.

### 17.2 What the chain assumes (stated, not smuggled in)

1. **The peak *is* the depth.** One `f32` per frame — the peak's bin, no
   averaging, no sub-bin centroid. §11's `peak_bin` is an integer bin; a real
   tracker would follow the peak over time. The simplification is deliberate:
   the chain is about the composition, not a better depth estimator.
2. **A dark A-scan is a missing sample, not a depth.** When nothing stands
   above the noise floor (`peak_amp == 0`) the chain pushes `None` into the
   window — the extractor's own "invalid sample" — instead of inventing a depth
   out of an argmax. A frame whose spectrum is not finite degrades the same way
   rather than aborting the run, matching §15's `closed_loop`.
3. **Windows do not overlap, so a verdict is not per frame.** The extractor
   emits one window per 80 frames, so the first 79 frames of any run are
   `class = "warmup"`, `confidence = 0.0`, `features = None` — and so is every
   frame after a window is emitted while the next one fills. `"warmup"` is
   deliberately **not** one of the model's five classes (`humping`,
   `incomplete`, `ok`, `pore`, `spatter`), so a reader can never mistake "no
   verdict yet" for a prediction. An all-dark stretch *does* close a window
   (every feature is `0.0`) and the model *does* name a class for it — which is
   precisely why a dark run must not be read as a verdict.
4. **The classifier is the repo's model, fitted elsewhere.** `ai/weights.json`
   is written by `harness/scripts/train_model.py`, a multinomial logistic
   regression fitted on features reproduced from `crates/sim`'s KeyholeModel
   depth dynamics, with `config/sim.json` as ground truth (`depth0_bins =
   300`, 80 kHz, 80-frame windows). The chain's peak bins land in that same
   few-hundred-bin range, which is why the verdicts are not noise — but **the
   spectra here come from `fpgasim`'s mesh, not from `crates/sim`**, so this is
   a *distribution assumption*: the chain assumes the two paths produce
   comparable features, and no experiment in this repo tests that assumption.
5. **The frames are the input, not the plant's answer.** `run_chain` maps a
   *given* sequence of A-scans to one action per frame. Frame *i+1* is not
   computed from the action at frame *i*: there is no melt pool, no thermal
   lag, no actuator. `control::ramp_frames` (which `--report` uses) is a
   *stimulus* in the sense `sample_spectrum` is — a depth ramp crossing the
   target, not a weld pool answering the loop (§15.2).
6. **The law's gains are chosen, not calibrated** (`GAIN_PER_BIN = 0.005`,
   `MAX_ADJUST = 0.20`, `DEAD_BAND_BINS = 0`, all from §15). Nothing here
   identifies a gain, and the ±20 % clamp is not a process window.

### 17.3 What is deliberately not in the model

* **No closed physical loop.** The chain ends at an action; nothing feeds the
  action back into the frames. It shows *monitoring -> decision* on simulated
  data, not control of a weld, and it says nothing about stability, overshoot
  or settling time.
* **No latency or deadline claim for the AI stage.** The 80-frame window is a
  *feature latency in frames*; converting it to milliseconds needs an A-scan
  rate and a scheduler this chain does not model, and §9's "the control
  deadline stays open" stays open. The softmax is a handful of multiplies in
  plain Rust — no DSP48, LUT, BRAM or clock is attributed to it, and §12's
  area estimate is unchanged.
* **No fusion with `crates/detect`.** The class here is the classifier's raw
  argmax over one window. Deciding whether a *run* of frames is a fault, and
  what to do about it, is `crates/detect`'s verdict (§15.1); the chain does
  not vote, smooth or threshold its classes.
* **No retraining, no calibration, no held-out split.** `weights.json` is read,
  never written. Whether it generalises outside `config/sim.json`'s recipe is
  `harness/scripts/train_model.py`'s question, not this crate's.
* **No micrometres, no weld recipe.** Depth stays in bins and the action stays
  a model operating point, because mapping a bin error to micrometres and a
  depth error to a *heat input* error is process knowledge this repo does not
  have (§15.2).
* **Nothing is synthesized.** No stage of this chain is hardware: the mesh is a
  schedule model, the classifier is `f32` arithmetic on a host, and the action
  is two numbers. §10's clocks and §12's area estimate are untouched by it.

### 17.4 How to reproduce, and what the tests check

```sh
cargo test -p chain                                     # 16 tests + 1 doctest
cargo run -q -p chain --bin chain -- --report           # one JSON object, last line
cargo run -q -p chain --bin chain                       # human-readable summary
python scripts/gates/gate_t18_chain.py                  # GATE PASS: CHAIN
```

`--report` runs 192 frames of §15's depth ramp around target bin 300 — two
full 80-frame windows and the tail of a third — so the JSON carries two
verdicts (frames 79 and 159) plus the warmup that surrounds each of them, one
action per frame in both directions of §15's rule, per-class counts, and the
`units` / `model` labels. The library exposes `chain::run_chain`,
`chain::ChainStep` (with `ChainStep::to_json`), `chain::report` and the
constants `chain::{WINDOW, PENE_THRESH, SPIKE_DELTA, CLASSES, WARMUP,
WEIGHTS_JSON, UNITS, MODEL}`. No third-party dependency was added: the crate
depends on `fpgasim`, `features`, `ai` and the workspace's `serde_json`.

The tests assert, independently of the JSON:

1. **96 frames yield a verdict from the five classes**: at least one frame is
   classified, its class is one of `ai/weights.json`'s five, and it carries a
   feature window;
2. **A verdict lands once per window and nowhere else**: over 192 frames the
   non-warmup frames are exactly 79 and 159, with `features = Some` on those
   two frames only, and the two windows differ (different halves of the ramp);
3. **Confidence is a probability**: finite and inside `0.0..=1.0` for every
   frame, exactly `0.0` during warmup, strictly positive for a real verdict;
4. **Warmup precedes the first window**: frames `0..79` have `features = None`,
   `class = "warmup"`, `confidence = 0.0`, and frame 79 closes the window;
5. **It is deterministic**: two runs are equal field by field, bit-identical in
   `confidence` and `peak_amp`, and give the same JSON string;
6. **Every step's action is §15's law of that frame's own profile**: the
   actions equal `fpgasim::closed_loop` on the same frames, frame for frame;
7. **The chain adds no state of its own**: replaying the recorded peak bins
   through a fresh `FeatureExtractor::new(80, 250.0, 15.0)` reproduces every
   window bit for bit;
8. **A dark frame has no peak and holds the base action**: 96 silent frames
   give `peak_amp == 0`, `defect == None` and the base W / mm/s on every frame,
   and their one closed window is all-zero features;
9. **A bad frame degrades instead of aborting**: a NaN frame and a silent frame
   in the middle of a run both become dark A-scans with the base action, and
   the run still returns one step per frame;
10. **The target bin moves the action**: the same frames against a target above
    every peak raise power and lower speed on every frame
    (`incomplete_penetration`), against a target below every peak do the mirror
    image (`over_penetration`), and the peaks and classes are unchanged by the
    target — only the law's answer moves;
11. **The ramp drives the action both ways**: some frames raise and some reduce
    power, and power never rises as the keyhole deepens;
12. **The JSON carries its units and its disclaimer**: every step has `frame`,
    `peak_bin`, `peak_amp`, `features`, `class`, `confidence` and `action` plus
    the `units` label, the report has one step per frame, and both the report's
    `model` and the `units` label say "not silicon" / "not a weld recipe";
13. **The contract is enforced**: an empty sequence gives no steps, an invalid
    `SimConfig` panics with the crate's message, and a wrong-length frame
    panics the way `simulate_spectrum` does;
14. **The compiled-in weights are the repo's model**: `WEIGHTS_JSON` is
    byte-identical to `ai/weights.json` on disk, so the crate cannot drift from
    the file the `ai` service loads.

---

## 18. Whole-chain pipeline simulation: sensor → FPGA → API → downstream (a model of assumptions, not silicon)

> **This section is a model of assumptions — not a physical sensor, not
> silicon, not an API implementation and not a weld recipe.** `crates/pipeline`
> composes stages that each already had a section and a gate of their own
> (§10's mesh, §17's chain); it adds no new physics, no new hardware and no new
> claim. What it adds is *timing*: the four latencies of the path and the queue
> that forms when they overrun the frame period. **Three of the four latencies
> are stated assumptions, and none of the numbers below is a measurement, a
> datasheet value or a synthesis result.**

§§10–17 answered one stage at a time whether that stage could keep up. None of
them could answer the question the system actually asks: **with a camera
delivering a frame every 4 µs, does the whole path keep up — and what happens
to a frame when it does not?** `crates/pipeline` answers that, and answers it
in the only honest way available, which is to say which of its inputs are
counted and which are assumed:

```text
camera ----[FIFO]--> FPGA ------------------[FIFO]--> realtime API + chain (§17)
frame i             run_mesh                           api_latency_us + 0.2 us per frame
arrives at          BASELINE_VARIANT                   chain::run_chain, one step per frame
i * 1e6 / rate      fpga_service_us per frame        <- fed by the mesh's departures
                    (fpga_latency_us in flight)
                    |
                    +--> two FIFO servers in tandem, queue_cap frames of waiting room each;
                        a frame that finds its stage's queue full is dropped. Only the
                        slower stage limits the rate: service = max(mesh, api + downstream)
```

`pipeline::run_pipeline(config, frames, target_bin, sensor_rate_hz,
api_latency_us, queue_cap)` runs that once and returns one `PipelineReport`:
the four latencies, the service time they add up to, the queue's high-water
mark and drop count, the verdict `meets_rate`, and §17's steps (one
`ChainStep` per frame — a dropped frame still gets its step, because the drop
models the *queue*, not the chain). `--report` prints the whole run as one JSON
object with a `units` label and a `model` disclaimer.

### 18.1 The four latencies, and the status of each

| stage | value (default mesh) | unit | status |
|---|---|---|---|
| sensor: line-camera exposure + readout | 3.3 | **µs** | **assumption** — `pipeline::SENSOR_LATENCY_US`; no datasheet in `docs/literature.md` states it |
| FPGA: one isolated A-scan through the mesh (a *latency*) | 715 / 250 MHz = **2.86** | **µs** | **counted** by §10's `run_mesh` on `BASELINE_VARIANT` — a model count, not silicon |
| FPGA: one more A-scan in steady state (the mesh's per-frame *demand*) | 713 / 250 MHz = **2.85** | **µs** | **counted**: the batch makespan per frame, §10's `clocks` |
| realtime API: one profile | 0.5 in the demo | **µs** | **assumption** — a caller-supplied argument, not a benchmark of any API |
| downstream: §17's `chain::run_chain` | 0.2 | **µs** | **assumption** — `pipeline::DOWNSTREAM_LATENCY_US`, not a benchmark of that Rust code |
| **service time** of one frame (the slowest stage) | max(2.85, 0.5 + 0.2) = **2.85** | **µs** | derived: the stages overlap, so only the bottleneck limits the rate |
| **end to end** (exposure → action, no queue wait) | 3.3 + 2.86 + 0.5 + 0.2 = **6.86** | **µs** | derived: `end_to_end_us` — the latencies add, the demands do not |

Two things are easy to get wrong here and are therefore written down:

* **The sensor latency is not in the service time.** It delays *every* frame by
  the same amount, so it shifts the answer and changes no rate arithmetic; the
  queue is about the server, which starts when the frame is delivered. Add it
  with `PipelineReport::end_to_end_us` for the latency of one frame.
* **The FPGA has two figures, and they answer different questions.**
  `fpgasim::simulate` measures `latency_clocks` (715) on a *single isolated
  A-scan*; `RunStats::clocks` is the makespan of whatever batch it was given,
  and the makespan per frame (713, §10's `clocks`) is the steady-state cost of
  one more frame. `crates/pipeline` runs the batch (as the frame sequence
  demands) *and* one isolated A-scan, takes the latency from the latter and
  the demand (`fpga_service_us`) from the former. The mesh is pipelined — it
  starts frame i+1 while frame i is still in flight — so 2.85 µs is what a
  frame costs the mesh stage and 2.86 µs is how long it sits in it.
* **Latencies add; demands do not.** The mesh and the API + downstream stage
  are two servers in tandem, each with its own FIFO. The sum
  2.86 + 0.5 + 0.2 = 3.56 µs is how long one frame takes through an empty
  system; it is *not* what the frame period has to beat. The period has to
  beat the slower stage, `max(2.85, 0.7) = 2.85 µs`. An earlier revision of
  this section charged the sum as the demand, which made the mesh wait for
  the API — a shared-resource assumption that suits one CPU doing both jobs,
  not an FFT engine handing profiles to a separate consumer. That model
  dropped frames at 312 kHz; this one does not, and the difference is the
  model, not the hardware.

* **The 0.5 µs API figure is a guess, and it is now a flag.** A real realtime
  hop is 10–100 µs, not sub-microsecond; with 50 µs the pipeline misses the
  4 µs frame period and drops frames. The CLI can state that explicitly:
  `cargo run -q -p pipeline --bin pipeline -- --api-latency-us 50 --report`.
  The 250 kHz conclusion rests on the assumption that the API streams **one
  depth value per frame**, not a whole profile; that is the design decision the
  model exposes rather than hides.

### 18.1a API-cost ablation (sound values, documented)

`cargo run -q -p pipeline --bin pipeline -- --api-sweep` runs the same 80-frame
chain at twelve **documented** costs. The set is chosen so every row has a reason,
not a magic number:

* **0 µs** — lower bound, no API cost at all;
* **0.5 µs** — the model's original assumption, still unsourced;
* **1 / 2 µs** — local sub-microsecond hops;
* **2.65 µs** — where `api + 0.2 µs` equals the mesh's 2.85 µs demand; beyond
  this the API becomes the slower stage;
* **3.8 µs** — the exact 250 kHz threshold (`4.0 − 0.2` µs downstream);
* **4 µs** — just over the 4 µs period, the first failing value;
* **10 / 50 / 100 µs** — the realistic hardware-hop band (an engineering
  assumption; **no paper or datasheet in the corpus measures an API hop**);
* **20 / 50 ms** — the **LAN HTTP** operating assumption. These are not the
  hardware-hop values: an HTTP request/response to a processing host on a LAN
  is a different regime, and no cited paper measures a weld-processing HTTP
  round trip.

| API cost | why | service time | meets 4 µs period | drops | max sustained rate |
|---|---|---|---|---|---|
| 0 µs | lower bound | 2.85 µs | yes | 0 | 350,631 Hz |
| 0.5 µs | original assumption | 2.85 µs | yes | 0 | 350,631 Hz |
| 1 µs | local hop | 2.85 µs | yes | 0 | 350,631 Hz |
| 2 µs | local hop | 2.85 µs | yes | 0 | 350,631 Hz |
| 2.65 µs | mesh/API balance | 2.85 µs | yes | 0 | 350,631 Hz |
| 3.8 µs | 250 kHz threshold | 4.00 µs | yes | 0 | 250,000 Hz |
| 4 µs | just over period | 4.20 µs | **no** | 6 | 238,095 Hz |
| 10 µs | realistic hop | 10.20 µs | **no** | 113 | 98,039 Hz |
| 50 µs | realistic hop | 50.20 µs | **no** | 172 | 19,920 Hz |
| 100 µs | realistic hop | 100.20 µs | **no** | 180 | 9,980 Hz |
| 20,000 µs (20 ms) | LAN HTTP assumption | 20,000.20 µs | **no** | 187 | 50 Hz |
| 50,000 µs (50 ms) | LAN HTTP assumption | 50,000.20 µs | **no** | 187 | 20 Hz |

The ablation is therefore a falsifiable statement, not an extreme stunt: the
250 kHz result holds only for a **sub-4 µs API** and assumes **one depth value
per frame**, not a full profile. The **LAN HTTP** rows are a separate operating
point: at 20 ms the chain sustains **50 Hz**, at 50 ms **20 Hz**, and both drop
187 of 192 frames. A per-A-scan HTTP request at 250 kHz is physically
impossible; if the API is HTTP, it must be batched/asynchronous and cannot sit
inside the 250 kHz control path.

The published evidence for those regimes is in `docs/literature.md` and the
ledger: Karcher 2020 measured a **482 ns** local endpoint API and a **254–274 µs**
gRPC client over Ethernet (`arXiv:2011.00112`); Denzler et al. 2021 measured a
**15.4 µs** FPGA-to-FPGA Ethernet hardware hop and **642 µs** full OPC UA PubSub
end-to-end (`doi:10.1109/wfcs46889.2021.9483614`); de Graaf 2007 reports ~**0.1 ms**
robot Ethernet communication and ~0.6 ms jitter (`doi:10.4108/ICST.ROBOCOMM2007.2089`).
So 0.5 µs is justified only as a **local endpoint call**, 10–100 µs as a
**hardware/network hop**, and a remote software API is actually ~**0.25–0.64 ms**.
The sensor's 3.3 µs is supported by a Teledyne line-scan paper (0.9 µs ADC,
3.7 µs line time at 270 kHz), while the 0.2 µs downstream cost is a local Rust
path, not CNN inference (Knaak 2021 measured 1.1 ms). A realistic 10–100 µs hop drops frames by
3–25×. The drop counts saturate at 180 of 192 frames because the queue holds
only 4 profiles.

Rates are in **Hz**, frame periods in **µs**, depth in **bins**, and the action
in **W and mm/s** — `chain::UNITS`, unchanged. No micrometre, millisecond or
weld-recipe conversion is faked anywhere in the crate.

### 18.2a The 330 MHz / 330 kHz variant

Raising the model clock from 250 MHz to **330 MHz** changes the mesh figures
to 715 / 330 = **2.17 µs** of latency and 713 / 330 = **2.16 µs** of demand;
the **330 kHz** frame period is **3.03 µs**, so the queue stays empty and no
frame is dropped. Under the tandem model this clock is *margin, not
necessity*: the mesh demand alone needs 713 / 3.03 µs ≈ **235 MHz** to
sustain 330 kHz, so 250 MHz already covers it with 0.18 µs to spare (the
earlier serial model had put the minimum at 306 MHz). The variant stays as a
test of the clock knob, not as the recommended operating point — §18.2 says
where the margin is. 330 MHz remains a chosen operating point, not a
timing-closure measurement.

### 18.2b EtherCAT as a control-link candidate (a model, not silicon)

EtherCAT is a real-time industrial Ethernet fieldbus (IEC 61158), not HTTP. It
is promising **for a control link**, but not for a 250 kHz per-A-scan path.

Published figures:

* cycle times **≤100 µs**, jitter **≤1 µs**, no TCP/IP stack (ETG);
* minimum cycle **50 µs**, 100 µs typical; I/O response **85–185 µs**; 1 MHz
  oversampling (Beckhoff XFC);
* slave forwarding **~450 ns** (sum both directions), PHY **≤500 ns** at
  100 Mbps (Prytz 2008, `doi:10.1109/ETFA.2008.4638425`);
* per-slave relay **0.59 µs** average (0.57–0.61 µs), DC skew **<1 µs**;
  controller DMA/task jitter dominates end-to-end (Sung 2013,
  `doi:10.15837/ijccc.2013.4.384`);
* 100 % on-time at a **250 µs** deadline, sub-µs jitter in a 2026 Monte Carlo
  study (Hussein & Majeed, `journal3.um.ac.id/.../9118`).

A few metres of cable adds ~**5 ns/m**, negligible. The cycle time and
controller stack dominate.

Consequences:

* EtherCAT can carry **one depth value/profile per 80-frame window** (320 µs)
  in 3–6 cycles at 50–100 µs, but **cannot carry one value per 4 µs A-scan**.
* At best it gives a **1–10 kHz** control/monitoring link, not 250 kHz
  per-A-scan.
* If the processing unit is a few metres away, EtherCAT is a better control
  link than HTTP — deterministic, low jitter, standard fieldbus — but the
  **250 kHz loop still has to be FPGA/SoC-local**. EtherCAT cannot close the
 4 µs loop through a separate host.
* In the discrete e2e model, a 100 µs EtherCAT cycle is below the 320 µs
  window, so it rounds to zero window delay; a 250 µs cycle is one window late.
  That is a coarse model, not a cycle-accurate EtherCAT simulation.

### 18.2 The queue, and what a drop means

Two servers in tandem, each first in first out with room for `queue_cap`
waiting frames: the mesh at `fpga_service_us` per frame, then the API +
downstream at `api + downstream` per frame, fed by the mesh's departures.
Frame `i` arrives at `i * 1e6 / sensor_rate_hz` µs; in either stage, if the
previous service is still running it waits, and if `queue_cap` frames are
already waiting it is **dropped** —
counted in `drops`, never served, and it consumes no server time. `queue_max`
is the high-water mark of frames *waiting* (a frame being served is not
waiting), so `queue_max <= queue_cap` holds for every capacity, and a chain
that keeps up reports `queue_max = 0`. `meets_rate` is
`service_time_us <= frame_period_us && drops == 0`.

On the default mesh with 192 frames of §15's ramp, an API cost of 0.5 µs and a
four-frame queue:

| sensor rate | frame period | mesh demand | API demand | service time | queue cap | queue max | drops | meets rate |
|---|---|---|---|---|---|---|---|---|
| 250 kHz (§1 preset) | 4.000 µs | 2.852 µs | 0.7 µs | 2.852 µs | 4 | 0 | 0 of 192 | **yes** |
| 312 kHz (§1 inline coherent imaging) | 3.205 µs | 2.852 µs | 0.7 µs | 2.852 µs | 4 | 0 | 0 of 192 | **yes** |
| 400 kHz (no source asks for it) | 2.500 µs | 2.852 µs | 0.7 µs | 2.852 µs | 4 | 4 | 20 of 192 | **no** |

The reading is the one §10 already gave, now with the queue made explicit:
both literature anchors fit at the 250 MHz model clock, because the mesh stage
sustains 250 MHz / 713 = **350,631 A-scans/s** and the API stage is nowhere
near being the bottleneck. The 250 kHz preset leaves 1.15 µs of slack per
frame in the mesh stage, the 312 kHz line rate 0.35 µs, and a 400 kHz line
(no source asks for one) overruns it: the backlog grows by 0.35 µs per frame,
the four-frame queue is full from about frame 34, and from then on the queue
loses **one frame in eight** (20 of the 192 in this run). **That is a property
of the counted mesh and the assumed API cost, not of any hardware.** The
arithmetic worth stating plainly: the API stage becomes the bottleneck only
when `api_latency_us + 0.2` exceeds 2.852 µs, so an API cheaper than 2.65 µs
per profile changes nothing about the rate — spend the effort on the clock or
the tiles, not on shaving the API. Where the headroom sits at this operating
point, and whether it is the right place: 1.40× throughput at the preset
(1.12× at 312 kHz), 29 % of clock before the preset is missed (the mesh meets
250 kHz down to 178 MHz — insurance against a timing closure below 250 MHz),
and 64 of the 900-DSP48 budget of `scripts/fpga_feasibility.py`. That is
generous on the two things no model here can verify (timing closure, API
cost) and lean on the one nobody asked for (rate above 350 kHz); 32 tiles
would double the DSP count for a rate no source in the corpus names.

### 18.3 What is deliberately not in the model

* **No sensor.** Frame `i` arriving at `i * 1e6 / sensor_rate_hz` is a
  constant-rate line camera with no jitter, no exposure overlap and no
  readout pipeline; the 3.3 µs is an estimate, not a measurement.
* **No API.** `api_latency_us` is a number the caller supplies. Nothing here
  models a transfer, a driver, a zero-copy path, a kernel bypass or a
  scheduler; the realtime API is a service time and nothing more.
* **No queueing theory.** Two deterministic FIFO servers in tandem, each with
  a finite waiting room: no burstiness, no priority, no reordering, no
  back-pressure into the sensor (a real camera would be told to stop, not
  silently lose frames), and no cost for the hand-off between the stages.
* **No cost for the drop.** A dropped frame costs nothing downstream and the
  chain still produces its step, so the report shows what the *queue* lost and
  not what the control loop would have done without that frame.
* **No plant.** The frames are §15's stimulus: no weld pool answers the action
  (§15.2), so the pipeline monitors and decides; it does not close a physical
  loop, and its end-to-end latency is not an actuation deadline.
* **No measurement anywhere.** The FPGA term is counted inside a mesh model,
  the other three are assumptions, and the classifier's weights were fitted on
  simulated features (§17).

### 18.4 How to reproduce, and what the tests check

```sh
cargo test -p pipeline                                     # 10 tests + 1 doctest
cargo run -q -p pipeline --bin pipeline -- --report        # one JSON object, last line
cargo run -q -p pipeline --bin pipeline                    # human-readable summary
python scripts/gates/gate_t19_pipeline.py                  # GATE PASS: PIPELINE
```

`--report` runs 192 frames of §15's depth ramp around target bin 300 at the
250 kHz preset, with an API cost of 0.5 µs and a four-frame queue, so the JSON
carries every latency, both stages' demands, the service time, the queues'
high-water mark and drop count, the `meets_rate` verdict, one step per frame with its own `units` label,
and the `model` disclaimer. The library exposes `pipeline::run_pipeline`,
`pipeline::PipelineReport` (with `end_to_end_us` and `to_json`) and the
constants `pipeline::{SENSOR_LATENCY_US, DOWNSTREAM_LATENCY_US, UNITS, MODEL}`.
No third-party dependency was added: the crate depends on `fpgasim`, `chain`
and the workspace's `serde_json`.

The tests assert, independently of the JSON:

1. **250 kHz meets the rate and drops nothing**: the service time fits the
   4.000 µs frame, `meets_rate` is set, `drops == 0` and `queue_max == 0`;
2. **312 kHz fits too, and 400 kHz does not**: the mesh demand (2.852 µs)
   fits the 3.205 µs frame with nothing queued, and overruns a 2.5 µs frame —
   `meets_rate` cleared, `drops > 0`, a non-empty backlog;
3. **The queue cap is respected**: for capacities 0, 1, 2, 4 and 8 the
   high-water mark never exceeds the capacity, a wider queue never drops more
   frames than a tighter one, capacity 0 drops the frames that arrive behind a
   busy server but still serves the first of each lull, and a chain that keeps
   up reports `(queue_max, drops) == (0, 0)` at every capacity;
4. **`frames == steps.len()`**, frame by frame, and the steps are exactly §17's
   (`chain::run_chain` on the same input) — including for a run that drops
   frames;
5. **The service time is the slowest stage and `end_to_end_us` the sum**: the
   demand equals `max(fpga_service_us, api + downstream)` to within 1e-12, the
   latency adds all four terms, the sensor and downstream terms are the
   published constants, the FPGA latency is `run_mesh`'s clock count of one
   isolated A-scan and the FPGA demand is the batch makespan per frame, at the
   config's clock;
6. **It is deterministic**: two runs are equal field by field, give the same
   JSON string, and agree bit for bit in `confidence` and `peak_amp`;
7. **The JSON carries its units and its disclaimer**: every field is present,
   `frames` / `drops` / `meets_rate` match the report, there is one step per
   frame with the chain's `units` label on it, and `model` says "not a sensor"
   and "not a weld recipe";
8. **The queue model is one FIFO server per stage**: hand-checked arrival,
   service, waiting and drop sequences, including a capacity that is one frame
   too narrow and one that is just wide enough, and a second stage fed by the
   first one's departures that never queues while it is the faster one;
9. **The contract is enforced**: an empty sequence gives no steps and no
   queueing but still measures the FPGA latency, a wrong-length frame panics
   the way `run_mesh` does, and a non-positive rate or a negative API cost is
   refused.

---

## 19. Closed loop on one seam: reactive plant, battery joint, G1–G3 (a model, not silicon)

> **Model, not silicon.** Nothing in this section is a weld recipe, a laser, a
> sensor, a measurement or a synthesis result, and **no molten metal is
> simulated anywhere in it**: the "weld pool" is a first-order ODE on a
> three-anchor depth map, the "laser" is a 24 ms first-order lag, and the
> "cell" is one thermal time constant against a 65 °C limit. Every number is
> either read from `config/sources.json` or labelled as a model choice in the
> prose. **This is not a weld recipe**, and nothing here predicts a weld
> penetration.

§15 produced a `ControlAction` and stopped; §17 carried one A-scan through
every stage and stopped at the action; §18 timed that path and stopped at the
queue. Each of them ended at the same place — **"the frames are the input, not
the plant's answer"** — which is the honest way to say that no loop had been
closed. `crates/sim`'s reactive plant and `crates/pipeline`'s closed loop close
it, on one seam, with the KPIs of a model that knows what it is:

```text
        ┌──────────────── one window: 80 A-scans = 320 us at 250 kHz ────────────────┐
        │                                                                             │
        │  sim::KeyholeModel::advance_with_input(P_delivered, v)                      │
        │     d_dot = (d_ss - d) / tau,  d_ss = clamp(k P^1/4 (v/v_a)^-1, 0, t1 + t2)  │
        │     80 A-scans of that keyhole                                               │
        │            │                                                                 │
        │            v                                                                 │
        │  pipeline::run_pipeline (mesh -> API -> features -> ai -> control)           │
        │     one action per window:  fpgasim::control::step(profile, target_bin, ...)  │
        │            │                                                                 │
        └────────────┤                                                                 ▼
                     └──> sim::Actuator::request(W)  ──  first-order lag 24 ms,  -30 W offset,
                          per-step clamp ±20 % of base  ──►  next window's delivered power
```

### 19.1 Reactive keyhole plant

The plant is `crates/sim`'s `KeyholeModel`, and the legacy path is untouched:
`KeyholeModel::advance() -> Vec<f32>` still reads `config/sim.json`'s script
(`depth0_bins`, `osc_amp_bins`, the defect windows) for the browser demo, the
presets and every test that existed before. What is new is one method,
**`advance_with_input(power_w, speed_mm_s) -> Vec<f32>`**, which reads the
power and speed the loop just asked for and moves the keyhole towards the
depth they imply. No new dependency was added to the crate.

```text
d_ss(P, v) = k * P^p * (v / v_anchor)^q        p = 1/4   (plant.depth_exponent_p)
             clamped to [0, top_um + bottom_um]  q = -1   (plant.depth_exponent_v)
d_dot      = (d_ss - d) / tau
tau        = d_ss / v*        when the keyhole grows (v* = keyhole.growth_speed_min_m_s)
            = sqrt(r0^3 rho / gamma) = 55 us when it collapses (Kroos et al. 1993)
```

* **`p = 1/4` is Semak's**, carried as a labelled assumption: the paper is
  outside the embedded corpus snapshot and the corpus holds no `d(P)` law at
  all. `q = -1` is derived in the ledger from `d = v* t_i` with an interaction
  time `t_i ~ D_spot / v_feed`. **No map was fitted**: the corpus gives three
  anchors for the Al-Cu battery tab — 650 W penetrates, 800 W core-only gives
  0.68 ± 0.03 mm, 650 W core + 900 W ring gives 0.78 ± 0.02 mm — and `k` is
  fixed by **one** of them (800 W, 175 mm/s → 680 µm). Three anchors are the
  maximum, and the third one (the ring) is deliberately *not* on the map; the
  plant's own test asserts that the map does not claim it.
* **The map is clamped to the joint it is drilling.** `d_ss` saturates at
  `top_um + bottom_um`, and the plant reports that as *blow-through* — the
  keyhole has left the joint — which the verdict treats as scrap rather than as
  a depth.
* **Two time constants, and they are not symmetric.** Growth is limited by the
  growth front (`tau_up = d_ss / v*`, 300 µs for a 450 µm keyhole at 1.5 m/s);
  collapse is capillary (`tau_down = 55 µs`). Collapse outruns growth, which
  the plant's tests assert.
* **Fail closed, with the name.** Every constant comes from
  `config/sources.json` (compiled in with `include_str!`, so a missing file does
  not build) and `KeyholeModel::new` resolves all of them before anything else
  exists: **a missing required key panics with `config/sources.json: required
  key '<name>' is absent`**. There is no default and no fallback anywhere in
  the crate — `sim::sources` has no `unwrap_or` on a ledger value.
* **The measurement is quantised** to the loop mesh's depth bin (8 µm), the
  same order as the ±14 µm ICI-vs-X-ray agreement the ledger carries
  (`oct.error_vs_xray_um`).
* **`osc_hz = 120` in `config/sim.json` is an unsourced script** — a fixed
  120 Hz keyhole oscillation that no paper in the corpus states and that the
  ledger does not carry. It stays exactly as it is, because it is the legacy
  behaviour the demo and the presets are built on (`AGENTS.md`'s backward
  compatibility invariant), and the reactive plant does **not** use it: it gets
  its dynamics from `d_ss` and the two time constants instead.

### 19.2 Battery joint and scenarios

Two joints, both battery-tab architectures, both read from `config/joints/` at
run time and **verified against the ledger** (`joint.verify` refuses a joint
whose figures disagree with `config/sources.json`):

| joint | top | bottom | target | status |
|---|---|---|---|---|
| `alcu-foil` | Al 1050 **450 µm** | Ni-plated Cu **300 µm**, lap | 450 + 50 % of 300 = **600 µm** | **sourced**: Sokolov et al. 2020, doi:10.2351/7.0000336 (in the corpus snapshot). The 50 % is a **model choice** — the paper states no target percentage, so the model aims at the middle of the acceptance window and says so |
| `busbar-21700` | busbar **900 µm** | 21700 cell terminal **300 µm** | 900 + 63 % of 300 = **1089 µm** | **labelled assumption**: Kumar et al. 2024, doi:10.1016/j.jmrt.2024.10.012 (outside the snapshot). 63 % of the bottom sheet is penetrated; full penetration leads to electrolyte leakage and thermal runaway. The map is **not** anchored on this joint, so any KPI on it is a statement about the model |

Seven scenarios in `config/scenarios/`, each with `joint`, `seam_mm`,
`speed_mm_s`, `duration_s`, `disturbances [{at_s, kind, amount}]`, `tcrit_c`
and `notes` naming its sources:

| scenario | seam | what hits the seam | what the model does with it |
|---|---|---|---|
| `thickness-step` | 6.3 mm / 36 ms | at 24 ms the joint steps 450/300 → **400/225 µm** | the acceptance window moves from [450, 750] to [400, 625] µm under the loop. **The step itself is a model choice** — no paper in the corpus welds this joint with a step in it |
| `cu-to-al` | 8.4 mm / 48 ms | at 12 ms the bottom sheet becomes **2 mm Al 1050** | the geometry is sourced (doi:10.2351/7.0000803); no material factor is invented for `d_ss`, so the target (1450 µm) is unreachable and the loop saturates high |
| `gap` | 8.4 mm / 48 ms | at 10 ms the interface disappears (`bottom_um` → 2000) | the window's upper edge runs away; the loop aims at 1450 µm, saturates, and the seam scraps on temperature |
| `power-drift` | 4.2 mm / 24 ms | at 8 ms the delivery drifts a further **−30 W** | the open loop's depth falls and stays; the closed loop does **not** reject it (it is already at the band floor) — stated plainly rather than claimed as a win |
| `open-warmup` | 10.5 mm / 60 ms | none; the first **50 ms** are open loop | the loop holds the nominal power until 50 ms and only then engages |
| `beam-offset` | 4.2 mm / 24 ms | at 8 ms the OCT spot moves **34 µm** off the keyhole | the returning light scales with the leftover overlap (`max(0, 1 − (offset/spot)²)`, §19.10C), the A-scans go dark at the keyhole and keep only the detector floor, §15's law holds the operating point and the loop stops closing |
| `spatter` | 4.2 mm / 24 ms | at 8 ms the keyhole depth starts moving **±60 µm at 1.2 kHz** (§19.10D) | the plant superimposes a deterministic depth excursion; the laser is **not** disturbed, so the loop chases a pool that moves on its own and `kpis.mean_confidence` falls (0.9994 → 0.9979) |

Every scenario states `tcrit_c = 65 °C` (the ledger's `cell.tcrit_c`, Kaufmann
et al. 2023, doi:10.3390/ma16031069 — outside the snapshot, so a labelled
assumption); `run_closed_loop` **refuses** a scenario whose `T_crit` is not the
ledger's, because a scenario must not be able to invent its own thermal limit.
An unknown disturbance `kind` panics instead of running as an undisturbed seam.

### 19.3 The actuator

`sim::Actuator` is the laser as the loop sees it: **a first-order lag on power,
24 ms** (`laser.step_response_s`, Schmoeller et al. 2022, doi:10.3390/pr10071422
— a labelled assumption), **a −30 W delivery offset** (`laser.power_offset_w`,
same paper) and **two clamps** — a single step may move the command by at most
`±20 %` of the base operating point (the band §15's law can ask for,
`control::MAX_ADJUST`) and at most `laser.power_step_limit_w` = 150 W (the
largest single power change Sokolov's published window supports, 800 − 650 W).
When either clamp binds the actuator reports `saturated`, which is a KPI and
never a silently clipped action. **Travel speed is not actuated**: `v` is a
scenario constant per seam, so the loop takes the power half of §15's action.

### 19.4 Closed loop: G1–G3 status

`pipeline::run_closed_loop(config, joint, scenario, controller,
loop_latency_us) -> ClosedLoopReport` runs one seam: per window it applies the
disturbances that have fired, generates 80 A-scans with
`advance_with_input` at the delivered power, runs `run_pipeline` over them
(the whole §18 chain: mesh → API → features → ai → control), turns the window's
last profile into one action, and hands that action to the actuator
`loop_latency_us` late. `Controller` is `Open` (hold the joint's nominal
power), `P` (§15's `control::step`, once per window) or `PI` (the same plus an
integral term, `KI_PER_BIN`, chosen round and uncalibrated like every other
gain). The chain runs on a **256-point / 4-tile mesh** (`LOOP_MESH_N`) — a
compute-budget choice, not a hardware claim: the reference 2048-point mesh
costs ~1 s of host time per window inside this discrete-event model, which no
test could afford.

Measured KPIs on the shipped scenarios (`--controller p` unless stated), all
**relative statements between controllers on the same seam**:

| scenario | controller | samples | in_tolerance | mean abs error | saturation | peak T | verdict |
|---|---|---|---|---|---|---|---|
| `thickness-step` | **P** | 8960 | **1.000** | 50.3 µm | 0.929 | 63.2 °C | **pass** |
| `thickness-step` | open | 8960 | 0.679 | 62.0 µm | 0.000 | 63.2 °C | scrap (blow-through) |
| `cu-to-al` | P | 12000 | 1.000 | 608.2 µm | **0.933** | **65.8 °C** | **scrap** (over `T_crit`) |
| `gap` | P | 12000 | 1.000 | 638.0 µm | 0.933 | 66.2 °C | scrap (over `T_crit`) |
| `power-drift` | P / open | 6000 | 1.000 / 1.000 | 20.9 / 32.8 µm | 0.893 / 0 | 63.2 °C | pass / pass |
| `beam-offset` | P / open | 6000 | 1.000 / 1.000 | 26.5 / 38.0 µm | 0.227 / 0 | 63.2 °C | pass / pass |
| `open-warmup` | P | 14960 | 1.000 | 37.3 µm | 0.112 | 63.2 °C | pass |

* **G1 — the closed loop holds the window where the open loop does not
  (thickness step): MET.** 1.000 against 0.679 on the same seam, and the open
  loop's miss is a real one: its depth (638 µm at the nominal power with the
  actuator's −30 W offset) ends up above the thinned joint's total thickness
  (625 µm), so the map clamps it and reports blow-through. The closed loop's
  trimmed depth (616 µm when the step lands, 611 µm at the end of the seam)
  sits inside the new window `[400, 625]`. **The corridor is narrow**: it
  clears the upper edge by ~9 µm at the step, because with a quarter-power
  depth law the actuator's ±20 % band moves the depth by only about ±5 % — that
  is all the separation any controller can buy on this seam, and it is stated
  rather than hidden.
* **G2 — Cu→Al drives the controller into saturation and the run completes:
  MET.** `saturation_frac = 0.933`, verdict `scrap` (the delivered power rises
  above the anchor and the model has no thermal headroom above `T_crit`), and
  the run still returns one record per A-scan to the end of the seam. That is
  the model saying "no map for this joint", not a prediction about an
  Al-bottom weld.
* **G3 — the FPGA loop latency changes no KPI, a software loop does: MET.**
  `loop_latency_us` is applied as an extra delay in **whole control windows**,
  which is the only unit the loop has. The published whole-chain figure
  **6.86 µs** (§18's `end_to_end_us`) is a 47th of a 320 µs window, so it
  rounds to zero windows and the KPIs are *identical* to a 0 µs run — that is
  the G3 claim, and it is why FPGA-only and 0 µs are the same run. A **50 ms**
  software loop is **156 windows late**, and it changes them: `in_tolerance`
  falls from 1.000 to 0.679 and the verdict flips to scrap, i.e. the loop is
  answering the seam it saw 50 ms ago. The same holds at **20 ms** (62 windows
  late): the `http_lan_loop_is_too_late_for_the_thickness_step` test asserts
  that both 20 ms and 50 ms blow through. This is the honest consequence of
  putting a LAN HTTP API in the closed loop.

### 19.5 The KPI definitions, and the units

| KPI | definition |
|---|---|
| `samples` | A-scans in the run = `windows × 80` (one record per A-scan, whatever the queue did) |
| `in_tolerance_frac` | fraction of A-scans whose **true** depth is inside the joint's acceptance window `[t1, t1 + t2)` **and** not blow-through |
| `mean_abs_error_um` | mean `abs(true depth − target)`, with `target = t1 + t2 · bottom_penetration_pct / 100` |
| `saturation_frac` | fraction of control windows in which the actuator clipped the law's request |
| `verdict` | `pass` iff every A-scan was inside the window and no A-scan was above `T_crit`; else `scrap` |
| `peak_temp_c` | highest probe temperature of the seam |
| `mean_confidence` | mean **softmax confidence** of the classifier's predicted class over the windows it classified (`0.0` when it classified none, §19.10E) — the classifier's own `0..1` scale, no new unit and no claim about correctness |
| `dark_frac` | fraction of A-scans with **no measured depth** (`measured_depth_um` absent, i.e. no return above the minimum detectable depth of §19.10B) over `samples`, in `0..1` — a **model availability** statistic, not a sensor statistic and not a weld result (§19.13) |
| `sources` | DOIs of every ledger entry the run used — each one must resolve in `config/sources.json` (the gate enforces it) |
| `disclaimer`, `model` | what the run is *not*: "not a weld recipe, not silicon, not real sensor data", "model, not silicon" |

Units: **depth in µm, power in W, speed in mm/s, time in s, temperature in °C,
latency in µs** (`pipeline::LOOP_UNITS`). This is the one place in the repo
where a micrometre is meaningful, and only because the loop's recipe carries a
`physics.depth_bin_um`; the rest of the chain still speaks bins, and the target
bin the chain is given is `target_um / depth_bin_um`.

### 19.6 The `config/sources.json` ledger

Every constant the end-to-end model uses is an entry in
`config/sources.json` — value, unit, `kind` (`sourced` / `derived` /
`assumption`) and a `doi` or an explicit "the sources are silent". The model
**reads it and fails closed**; no crate can grow a private constant the ledger
does not know about. The entries this section's loop reads:

| key | value | kind | source |
|---|---|---|---|
| `keyhole.collapse_time_s` | 5.5e-5 s | derived | Kroos et al. 1993, doi:10.1088/0022-3727/26/3/022 — `sqrt(r0^3 rho / gamma)`, r0 = 100 µm (a model choice: no paper states the keyhole radius) |
| `keyhole.growth_speed_min_m_s` | 1.5 m/s | assumption | Semak 1994, doi:10.2351/1.5058872 (outside the snapshot) |
| `plant.depth_exponent_p` | 0.25 | assumption | Semak 1994 — `d ~ P^1/4`; the corpus holds no `d(P)` law |
| `plant.depth_exponent_v` | −1 | derived | `d = v* t_i`, `t_i ~ D_spot / v_feed` |
| `plant.thermal_tau_s` | 0.02 s | assumption | no source; a model choice, labelled |
| `laser.step_response_s` | 0.024 s | assumption | Schmoeller et al. 2022, doi:10.3390/pr10071422 |
| `laser.power_offset_w` | −30 W | assumption | same |
| `laser.power_step_limit_w` | 150 W | derived | Sokolov 2020: 800 − 650 W, the largest change the published window supports |
| `joint.alcu.*` | 450 / 300 µm, 175 mm/s, 650 W, 0.68 mm, 0.78 mm | **sourced** | Sokolov et al. 2020, doi:10.2351/7.0000336 (in the corpus snapshot) |
| `joint.cual.bottom_um` | 2000 µm | **sourced** | Brežan et al. 2023, doi:10.2351/7.0000803 (in the snapshot) |
| `joint.busbar.*` | 900 / 300 µm, 63 % | assumption | Kumar et al. 2024, doi:10.1016/j.jmrt.2024.10.012 (outside the snapshot) |
| `cell.tcrit_c` | 65 °C | assumption | Kaufmann et al. 2023, doi:10.3390/ma16031069 |
| `sensor.oct_spot_um` | 34 µm | derived | Dib et al. 2026, doi:10.1016/j.jajp.2026.100396 |
| `spatter.excursion_amp_um` | 60 µm | assumption | Will et al. 2022, doi:10.3390/mi13111937 — the paper couples spatter to melt-pool fluctuation and states **no** excursion amplitude (§19.10D) |
| `spatter.osc_freq_hz` | 1200 Hz | assumption | same: no frequency for a keyhole-depth excursion is stated anywhere in the corpus |

The rule the ledger follows: a `sourced` entry must cite a DOI that resolves
inside the embedded corpus snapshot; papers that are real but outside it are
carried as `assumption` (or `derived` where the arithmetic is shown), so the
ledger never claims a corpus verification it does not have.

### 19.7 What is deliberately not in the model — the honest caveat

* **The plant is only as honest as `d_ss(P, v)` — the corpus has three anchors,
  not a map; every seam KPI is a RELATIVE statement between controllers, not a
  predicted penetration.** The quarter-power shape is an assumption that joins
  two anchors; it is not fitted, not validated away from the Al-Cu tab, and it
  says nothing about any other joint. A reader who wants "will 650 W penetrate
  450 µm of Al?" is asking a question this model cannot answer.
* **No molten metal, no fluid dynamics, no plasma, no multiple-scattering
  chain, no keyhole instability *physics*.** The "pool" is one ODE; the
  "keyhole" is one depth. §19.10 adds a *surface* return, *one* secondary return
  at twice the depth, a detector floor and a *scripted* spatter excursion — four
  model choices with chosen amplitudes, not a model of the light path or of the
  pool. Spatter, humping and pores otherwise exist only as `crates/sim`'s
  scripted defects on the legacy path, and the classifier's verdicts are a
  distribution assumption (§17.2) — the spectra here come from `fpgasim`'s mesh,
  not from the plant.
* **The thermal path is one line, anchored at `T_crit`.** `T_ss(P) = T_amb +
  (T_crit − T_amb) · P / P_anchor` makes the nominal power sit *exactly* at
  `T_crit`, so the loop has no thermal headroom: every watt it adds to chase
  depth is bought with cell temperature. That is a deliberate, labelled model
  choice, not a thermal model of a cell.
* **The gains are chosen, not calibrated** (`GAIN_PER_BIN = 0.005`,
  `MAX_ADJUST = 0.20`, `KI_PER_BIN = 0.0005`). No paper identifies them and no
  experiment in this repo does either.
* **The loop is one seam long.** 24–60 ms per scenario: long enough for the
  laser's 24 ms lag to matter, too short for a settling-time or
  disturbance-rejection claim. `power-drift` says so in its own notes.
* **The browser demo is a playback of a deterministic model run — not real
  time, not a weld pool, not a weld recipe.** The demo's frames come from
  `config/sim.json`'s script through `KeyholeModel::advance()`, which this
  section leaves untouched: the demo shows what the model computes, once per
  frame, at whatever rate the browser repaints — never a live weld, never a
  molten pool, and never a parameter set a machine could run.
* **Nothing is synthesized, nothing is measured.** The mesh is a discrete-event
  model, the plant is an ODE, the actuator is a lag and the KPIs are arithmetic
  on all three.

### 19.8 How to reproduce, and what the tests check

```sh
cargo test -p sim -p pipeline                 # 86 tests: 54 in sim (16 on the reactive plant and its realism amplitudes), 32 in pipeline
cargo run -q -p pipeline --bin e2e -- --scenario thickness-step --controller p --report
cargo run -q -p pipeline --bin e2e -- --scenario spatter --controller p --report   # §19.10
cargo run -q -p pipeline --bin e2e -- --scenario spatter --controller p \
    --spatter-trials 3 --spatter-seed 17 --report                            # §19.12a
cargo run -q -p pipeline --bin e2e -- --list  # the scenarios
python scripts/gates/gate_t21_e2e.py           # GATE PASS: E2E
python scripts/gates/gate_t23_sim_realism.py   # GATE PASS: SIM-REALISM
```

`e2e --report` prints **one JSON object on the last line**: `samples`,
`windows`, `kpis` (§19.5), `sources`, `chain` (§18's timing of the last
window), one `trace` point per control window, `units`, `model` and the
`disclaimer`. Flags: `--scenario <name>`, `--controller open|p|pi`,
`--loop-latency-us <us>` (default 6.86 µs; 0 for the FPGA-only comparison) and
`--report`. No third-party dependency was added: `crates/pipeline` gained the
workspace's own `sim` crate (the plant) and the workspace's `serde` next to
`fpgasim`, `chain` and `serde_json`; `crates/sim` itself gained nothing.

The tests assert, independently of the JSON:

1. **G1: the closed loop beats the open loop on the thickness step** — 1.000
   against 0.679, the open loop's miss is a blow-through, and the chain's
   measured depth tracks the plant's true depth to within two depth bins;
2. **G3: the latency knob is live but the FPGA latency is not** — 6.86 µs and
   0 µs give *identical* KPIs, 50 ms is 156 windows late and changes them, and
   a negative or NaN latency is refused;
3. **G2: Cu→Al saturates the loop** — `saturation_frac > 0`, the target really
   moved to the 2 mm plate, and the run completes;
4. **The plant answers energy input**: the depth is **monotone in `P`** and
   **monotone in `v`**, a step up deepens the keyhole and a step back down
   shallows it reversibly, the keyhole lags a power step (it moves within one
   A-scan but does not arrive), and collapse outruns growth;
5. **Fail closed**: the real ledger with any one required key removed makes
   `KeyholeModel::new` panic with **that key's name** and the ledger's path —
   for every key the plant needs, not one example;
6. **The actuator saturates at ±20 % of base**: a wild request is clipped to
   `base ± 20 %`, a single step may move at most that, and the clip is reported
   rather than silently applied;
7. **The joint clamps the map** and the clamp reads as blow-through;
8. **The PI controller is live and stays inside the band** — its KPIs differ
   from the P controller's and no command leaves `base ± 20 %` in either;
9. **The report carries its KPIs, units, sources and disclaimer**, and every
   DOI it cites is a ledger DOI;
10. **A blind loop is not the open loop** — after the spot leaves the keyhole
    nothing is measured, the command freezes, nothing is clipped, the depth
    only follows the laser's own lag, and it differs from the open loop's
    answer to the nominal power;
11. **The contract is enforced**: an open-loop warm-up holds the nominal power
    until it ends, the busbar joint reports that it is outside the map, an
    unknown disturbance kind and a non-ledger `T_crit` are refused, and a
    recipe without a `physics` block cannot be welded in;
12. **§19.10's realism is real and is a model** — the emitted A-scan carries a
    surface peak at bin 0 and a secondary peak at exactly `2z` with the keyhole
    still dominant, a reflector past the profile extent does not alias back in,
    a dark A-scan keeps its detector noise and loses the keyhole by two orders
    of magnitude, the overlap law is dark at exactly one spot diameter, the
    legacy `advance()` is *bit-identical* with the realism amplitudes at zero
    and at 100, old recipes parse onto the documented defaults, the spatter
    excursion is deterministic and bounded by its own amplitude, the loop's
    minimum detectable depth sits 3× above the noise peak and 100× below a real
    one, and the spatter seam's `mean_confidence` is a probability below 1.0;
13. **The spatter band is audited, not assumed** (§19.12a) — three trials read
    `0.5x/1.0x/1.5x` of the scenario file's own amplitude and the frequency the
    other way round, so both ends of both knobs are reached; the middle trial is
    the deterministic default run KPI for KPI; every trial has a verdict; the
    confidence range is ordered, inside `0..1` and **below 1.0**; the verdicts
    stay stable while the mean absolute error moves; a scenario with no
    `spatter`/`instability` disturbance is refused, and so is a factor that would
    switch the excursion off.

---

### 19.9 LAN HTTP Monte Carlo (probabilistic errors)

The deterministic 20/50 ms result is one draw. `e2e` now also runs a Monte Carlo
over the HTTP operating point:

```sh
cargo run -q -p pipeline --bin e2e -- --scenario thickness-step --controller p   --http-min-ms 20 --http-max-ms 50 --http-drop 0.05 --http-noise-um 20   --http-power-offset-w 10 --trials 5 --seed 7 --report
```

Per control window the model draws:

* **latency** uniformly in 20–50 ms (a LAN HTTP request/response assumption);
* **drop** with probability 0.05 — the action is lost, so the laser keeps its
  previous command;
* **measurement noise** ±20 µm (~2.5 depth bins) added to the profile the
  controller sees;
* **command error** ±10 W per trial.

The five seeded trials all report **scrap**, **blow-through = 1.0**, mean
`in_tolerance_frac` **0.679**, mean `|error|` **~62 µm**, and `drop_frac`
**0.0625**. The dominant failure is the latency itself: 20–50 ms is 62–156
control windows late. Drops and noise do not rescue it.

This is a model of stated assumptions, not an HTTP implementation and not a
network trace. If the API is HTTP to a processing host, the real-time control
loop cannot meet 250 kHz; the FPGA/SoC must carry the control, and HTTP is for
monitoring or slow supervisory updates. A persistent gRPC/WebSocket/HTTP-2
stream with a binary payload is the low-latency standard-protocol option, but
even that is 0.1–1 ms and still does not close a 4 µs-period loop.

---

### 19.10 Surface and secondary reflections, detector noise, spatter, confidence (model choices, not silicon)

§19.1's A-scan was one point reflector at the keyhole bottom. A real coaxial
OCT A-scan of a keyhole is not: the workpiece **surface** reflects, the
keyhole's own walls and the sheet under it give **secondary** returns, the
**detector** adds noise whether or not light came back, and the keyhole depth
itself moves when the pool spatters. All four are now in the reactive plant, and
**all four are model choices** — this subsection says which, and what the
sources do and do not state. Nothing here is silicon, nothing is a measurement,
and none of it changes a single KPI's meaning: every seam KPI stays a *relative*
statement between controllers on the same seam.

```sh
cargo run -q -p pipeline --bin e2e -- --scenario spatter --controller p --report
```

**A. Three reflectors in the depth domain** (`KeyholeModel::emit_reactive`).
The A-scan is now the inverse transform of
`R[b] = peak_amp · ( G(b − z) + surface_amp · G(b) + secondary_amp · G(b − 2z) )`
— the keyhole bottom at `z` (amplitude 1.0, still the **dominant** peak, so
§11's argmax returns the keyhole and not bin 0), the surface at bin 0
(`surface_amp = 0.25`) and a second-surface return at **twice** the depth
(`secondary_amp = 0.15`). Three consequences a reader should know:

* **The surface reflection is the A-scan's one DC term.** A reflector at depth
  bin 0 *is* a constant, so the reactive A-scan is no longer zero-mean — it is
  zero-mean *apart from* the surface return, whose amplitude is exactly
  `surface_amp · peak_amp`. The legacy `advance()` recipe (the demo's contract)
  is untouched and keeps its own `dc_level` pedestal instead.
* **A reflector past the profile's depth extent is not imaged.** A real-valued
  A-scan carries only `spectrum_bins / 2` independent depth bins, so the
  secondary return is emitted only while `2z` lies inside them. On the loop's
  256-point mesh (128 bins × 8 µm = 1.024 mm) the keyhole at ~640 µm puts `2z`
  out of range and the secondary return is simply absent — **out of the
  measuring range, not aliased back into it**, which the plant's tests assert.
* **Both amplitudes are model choices.** Fleming et al. 2023
  (doi:10.1016/j.addma.2023.103798) report that inline coherent imaging throws
  outliers "from multiple reflections" — that is the corpus's entire statement
  on the subject, and it states no amplitude. Nothing is fitted here.

**B. Detector noise after the gain.** `detector_noise_amp = 2.0` (~1.7 % of
`peak_amp = 120`) is added to every emitted A-scan **after** the measurement
gain multiplies the returning light, so it is *not* scaled by it:

```text
A[n] = ( x[n] + noise_amp·N(0,1) ) · measurement_gain + detector_noise_amp·N(0,1)
```

That ordering is the whole point. A spot that has left the keyhole loses the
keyhole peak and **keeps the detector floor**, which is what an offset A-scan
looks like; scaling the noise with the gain would make a dark A-scan digitally
silent, which no detector is. Boley et al. 2019
(doi:10.1016/j.optlaseng.2019.03.014) and Xie et al. 2023
(doi:10.3390/s23115223) both have to *classify* a noise floor out of real OCT
depth data, which is the corpus's way of saying the floor exists — **neither
states its amplitude**, so 2.0 is a labelled choice, not a datasheet figure.
It also has a consequence the loop has to handle: §11's peak search reports the
strongest bin above the 75th-percentile floor, and white noise is not flat, so
*a noise-only A-scan always has one* (measured on the reference recipe: an
offset A-scan's "peak" is ~60–100 against ~30 500 for a keyhole). The loop
therefore applies the rule a real instrument has — a peak below
`pipeline::MIN_MEASURABLE_FRACTION` = 1 % of the full-scale keyhole return
(`peak_amp · transform_length`, the model's own scale, not a new tunable) is the
detector floor and not a depth, and §15's law holds the operating point on it.
The margin is 3× against noise and 100× for a real return, both asserted.

**C. The overlap law is a parabola.** `measurement_gain` is now
`max(0, 1 − (offset_um / spot_um)²)` (`sim::spot_overlap`) instead of the
earlier `1 − offset/spot`. **A model choice, not a measured
reflectivity-versus-offset curve**: the corpus states the spot
(`sensor.oct_spot_um` = 34 µm, Dib et al. 2026, doi:10.1016/j.jajp.2026.100396)
and that a spot which misses the keyhole returns nothing usable — no paper
states the falloff. The parabola is the simplest law with the two properties the
model needs: full return at zero offset and **exactly dark at one spot
diameter** (the `beam-offset` scenario's 34 µm), monotone in between, where it
now keeps 75 % at half a spot instead of the old line's 50 %.

**D. The `spatter` scenario.** `config/scenarios/spatter.json` is a fourth
disturbance on the Al-Cu tab: at **8 ms** the keyhole depth starts moving on its
own, **±60 µm at 1.2 kHz**, and keeps moving to the end of the 24 ms seam. The
plant superimposes a **deterministic** excursion on its own depth state — half a
sine at `freq_hz`, half a per-frame jitter drawn from the same `[0,1)` hash the
legacy scripted `Defect::Spatter` uses — so the seam replays bit for bit and no
RNG enters the closed loop. The **laser is not disturbed**: the power the loop
commands is untouched, which is the honest signature of spatter (a disturbance
of the pool, not of the delivery). Will et al. 2022
(doi:10.3390/mi13111937) couple spatter to melt-pool fluctuation with scanning
OCT, which is the mechanism modelled; **the amplitude and the frequency are
model choices** — the corpus states neither — and both are carried in
`config/sources.json` as `spatter.excursion_amp_um` and `spatter.osc_freq_hz`
(kind `assumption`) as well as labelled in the scenario file.

**E. `kpis.mean_confidence`.** Every closed-loop report now carries the mean
classifier confidence over the windows the chain classified: the **softmax
probability of `ai/weights.json`'s predicted class**, in `0.0..=1.0`, averaged
over the frames whose class is not `warmup`, and `0.0` when a seam classified no
window at all. **No new scale and no new claim**: it is the classifier's own
number, it says how *certain* the verdicts were and nothing about whether they
were *right*, and every pre-existing KPI key and unit is unchanged. On the
reference seam it reads 0.9994 (`thickness-step`, P controller) against **0.9979**
on the spatter seam — the disturbed depth is classified less confidently, which
is the observable consequence of the excursion, and the gate asserts
`mean_confidence < 1.0` rather than any particular value.

**What is still not in the model** (§19.7 stands, with one item now partly
addressed): multiple *reflections* are modelled as one secondary return at twice
the depth with a chosen amplitude — not as the real multiple-scattering chain —
and the surface return ignores the angle, the roughness and the plasma that
dominate a real keyhole's light path. **Model-level only: not a weld recipe, not
silicon, not real sensor data, and no predicted weld penetration.**

### 19.11 Assumption sensitivity, focal offset, and what is still not modelled

The realism added in §19.10 is **not** a new measurement chain. It is a set of
model choices that make the simulated A-scan look more like an OCT A-scan:

* surface and secondary reflector fractions (`surface_amp`, `secondary_amp`);
* detector-noise amplitude (`detector_noise_amp`);
* spatter amplitude/frequency (`spatter.excursion_amp_um`, `spatter.osc_freq_hz`);
* focal-offset blur (`defocus.offset_um`).

The mitigation is a **sensitivity audit**, not a claim that the assumptions are
true. `crates/pipeline` now runs the thickness-step seam at six bands of those
assumptions (`surface 0..0.5`, `secondary 0..0.3`, detector noise `0..10`) and
checks that the relative conclusion still holds: the P loop's
`in_tolerance_frac` beats the open loop in every band. That is a *model-level*
robustness statement, not a weld result.

The new `defocus` scenario comes from Brezan et al. 2023
(`doi:10.2351/7.0000803`), who name focal offset as a disturbance in Cu-to-Al
remote laser welding. The model applies a chosen **20 µm blur** by adding
`20 / 8 = 2.5` depth bins to every reflector's Gaussian; the paper states no
blur width, so the 20 µm is an `assumption` in `config/sources.json`
(`defocus.offset_um`). The scenario broadens the keyhole peak rather than moving
the spot off it — the separate `beam-offset` seam does that.

```sh
cargo run -q -p pipeline --bin e2e -- --scenario defocus --controller p --report
cargo test -q -p pipeline
```

What is still not modelled, and why the risk remains:

* no measured surface/secondary reflector ratios, no measured detector-noise
  level, no measured spatter amplitude/frequency, and no measured defocus PSF;
* no dispersion compensation, k-space resampling, apodisation or ADC saturation;
* no real optics, thermal field, EMC or sensor calibration;
* `mean_confidence` is the classifier's softmax, not a measurement uncertainty;
* every KPI is a relative statement between controllers on the same model seam,
  never a predicted weld penetration.

**Model-level only: not a weld recipe, not silicon, not real sensor data.**

### 19.12 Natural-variability trials (a distribution, not one number)

The deterministic seam is one sensor realisation — and one set of the realism
assumptions of §19.10/§19.11 that nobody has measured. `e2e` therefore has a
**natural-variability** mode: the same seam and controller, but each trial uses a
different sensor seed **and** a different set of those assumptions, each
interpolated across its stated model band:

| what the trial varies | model band | why the band is that wide |
|---|---|---|
| sensor seed | `seed + trial` | the sensor's own random realisation, kept from the first version of this mode |
| surface reflector fraction `surface_amp` | `0.0 ..= 0.5` | no surface return at all up to **twice** the reference recipe's `0.25` (§19.10); the corpus states no such ratio |
| secondary reflector fraction `secondary_amp` | `0.0 ..= 0.3` | no second-surface return up to **twice** the reference recipe's `0.15` (§19.10); Fleming et al. 2023 report the outliers and no amplitude |
| detector floor `detector_noise_amp` | `0.5x ..= 1.5x` the recipe's value | the floor is a model choice (`sim::DEFAULT_DETECTOR_NOISE_AMP`), so the band is a factor of that choice, not an absolute level |

The interpolation is **deterministic and per trial**
(`pipeline::natural_band_position`): trial 0 sits at the bottom of every band, the
last trial at the top and the ones between evenly spaced, so a run's parameter
values are a function of `(trials, seed)` alone and **no new RNG** is introduced.
A single trial sits in the middle of every band, which is the reference recipe's
own operating point (`0.25`, `0.15`, `1.0x`). Three trials therefore read
`(0.0, 0.25, 0.5)`, `(0.0, 0.15, 0.3)` and `(1.0, 2.0, 3.0)` for the reference
recipe's floor of `2.0` — the values the acceptance gate asserts, not a sample.

The plant map, control law and actuator lag stay fixed, so this is **not** a
Monte Carlo of the weld — it is a check of whether the KPIs move when the sensor's
own noise realisation *and* the three unmeasured realism assumptions move.

```sh
cargo run -q -p pipeline --bin e2e -- --scenario spatter --controller p   --natural-trials 5 --natural-seed 17 --report
```

The report carries `trials`, `pass`/`scrap`, the min/mean/max of
`in_tolerance_frac` and `mean_confidence` (KPI names and units unchanged), and
one row per trial with its seed and the three parameter values it ran at
(`surface_amp`, `secondary_amp`, `detector_noise_amp`). **The seed, the two
reflector fractions and the detector floor are model choices, not measured sensor
statistics or measured reflector ratios**, and no trial predicts weld penetration.
Model, not silicon; no measurement is involved anywhere in this mode.

### 19.12a The spatter amplitude/frequency band audit (a model band, not a measured one)

§19.10D runs the spatter seam at **one** excursion — ±60 µm at 1.2 kHz — and §19.11
lists both figures among the assumptions nobody has measured. One excursion is a
point, not a band, and a point cannot say whether the conclusion depends on it.
`e2e` therefore has a **spatter-sensitivity** mode that runs the *same* seam,
controller, actuator and sensor seed across a deterministic band of both figures:

| what the trial varies | model band | why the band is that wide |
|---|---|---|
| excursion amplitude `amp_um` | `0.5x ..= 1.5x` of the scenario file's value | the file labels its ±60 µm a **model choice** (§19.10D); with no measured amplitude to sweep, the band is a factor of the choice |
| excursion frequency `freq_hz` | `0.5x ..= 1.5x` of the scenario file's value | same status: the corpus couples spatter to melt-pool fluctuation and states no frequency |

The interpolation is the one §19.12 uses (`pipeline::spatter_band_position`):
trial 0 at the bottom, the last trial at the top, evenly spaced in between, a
single trial in the middle — **no new RNG**, so a run's values are a function of
`trials` alone. The amplitude follows the trial's position and the frequency runs
the *other* way, so three trials read `(30 µm, 1.8 kHz)`, `(60 µm, 1.2 kHz)` and
`(90 µm, 0.6 kHz)`: both ends of **both** knobs, with the middle trial at the
scenario file's own figures — i.e. the deterministic default run, asserted KPI for
KPI. Scaling both the same way would only walk the diagonal of the square, and "a
large slow excursion" and "a small fast one" are the two corners an audit of an
unmeasured band should not skip.

Everything else is held fixed, and that is the point: the plant map, the control
law, the actuator lag and the sensor's seed are bit-identical from trial to trial,
so a KPI that moves does so because the excursion did. The scenario file itself is
never edited — the audit clones it and scales the two figures it audits
(`pipeline::spatter_scaled_scenario`), and a seam with no `spatter`/`instability`
disturbance is **refused** rather than run as a quiet seam that would report a
sensitivity the model never tested.

```sh
cargo run -q -p pipeline --bin e2e -- --scenario spatter --controller p \
    --spatter-trials 3 --spatter-seed 17 --report
```

The report carries `trials`, `pass`/`scrap`, the min/mean/max of
`in_tolerance_frac` and `mean_confidence` (KPI names and units unchanged), and one
row per trial with the `amp_um` and `freq_hz` it ran at. On the shipped band the
verdicts are **stable** (three passes, `in_tolerance_frac` 1.0 at every trial)
while the confidence is **not** certain — `min_confidence` 0.9628 against
`max_confidence` 0.9989 — and the mean absolute error moves with the amplitude
(31.5 µm averaged over the band). That is the honest reading: the excursion moves
how *confident* and how *wrong* the loop is, not whether this seam passes, and
`max_confidence < 1.0` is the assertion the gate makes rather than any particular
value.

**Its limits.** This is a sensitivity audit of two model choices, and nothing more:

* the band is a factor of an **unmeasured** figure — `0.5x..1.5x` of ±60 µm is not
  a tolerance anyone measured, and a wider band could move a verdict that this one
  does not;
* it varies the amplitude and the frequency of a **scheduled excursion** and not
  spatter's real physics — droplet ejection, plume attenuation and recoil pressure
  are not modelled (§19.10, §19.7), and the laser's delivery is deliberately
  undisturbed;
* one seam, one joint, one controller: three trials on the Al-Cu tab say nothing
  about another joint, and the KPIs stay **relative** statements between trials of
  one model seam;
* the sensor's noise realisation does not vary here — that is §19.12's job — so a
  stability across this band is a stability against the excursion only.

**Model-level only: the spatter amplitude and frequency are model choices, not
measurements, and no trial predicts weld penetration.**

### 19.13 `dark_frac`: the fraction of A-scans with no measured depth (a model availability KPI)

`mean_confidence` (§19.10E) averages only over the windows the chain
**classified**, and a dark A-scan is not classified at all — so a seam on which
the chain measured nothing can still report a healthy confidence. The KPI that
was missing is the one that says how much of the seam the chain could not
measure:

```text
dark_frac = (A-scans whose measured_depth_um is None) / samples      in 0.0..=1.0
```

A **dark** A-scan is one whose strongest return sits below the loop's minimum
detectable depth (`pipeline::MIN_MEASURABLE_FRACTION` = 1 % of the full-scale
keyhole return, §19.10B): the chain's percentile peak search still reports the
strongest noise bin as a "peak", and the loop refuses to call that a depth. The
rule itself is unchanged — `dark_frac` only counts what it rejects, divided by
`samples`, so it needs no new scale and no new unit. It is a fraction of the
run's own A-scans.

**Why it is useful.** It is the only KPI that separates *the loop had nothing to
measure* from *the loop measured and was wrong*. `in_tolerance_frac`,
`mean_abs_error_um` and the verdict are statements about the **true** depth,
which the plant knows even where the chain is blind, so a blind seam can still
read `pass` (the `beam-offset` seam does). On the seams of the published report:

| scenario | `samples` | dark A-scans | `dark_frac` |
|---|---|---|---|
| `beam-offset` | 6 000 | 4 000 | 0.667 |
| every other seam (`thickness-step`, `spatter`, `defocus`, `gap`, `power-drift`, `cu-to-al`, `open-warmup`) | 6 000 – 14 960 | 0 | 0.0 |

`beam-offset` is the only dark seam, and its fraction is exactly two thirds
rather than 1.0 because the offset fires at **8 ms of a 24 ms seam**: the first
2 000 A-scans belong to an undisturbed seam the chain measures. The limiting
case is asserted separately — the same seam with the disturbance moved to
`t = 0` reads 1.0. `thickness-step` reads a clean 0.0, every A-scan measured,
which is the other end of the same rule (§19.10B).

**Its limits.** `dark_frac` says one thing: *the chain found no depth above the
minimum detectable return on this A-scan*. It does **not** say:

* that **the beam was off** the keyhole — a dark A-scan has several causes
  inside the model (an offset spot, a seam that is not there, a return below the
  floor) and the fraction cannot tell them apart;
* that **the detector was silent** — the opposite is true and asserted: the
  detector floor is *there*, the chain reports a noise peak (~60–100 against
  ~30 500 for a keyhole) and it is the minimum-measurable rule that refuses to
  call it a depth;
* that **the weld was bad** — the plant's true depth is untouched by the
  measurement chain, so `in_tolerance_frac`, `mean_abs_error_um` and the verdict
  of a blind seam are still the plant's own numbers, and no weld result follows
  from `dark_frac`.

It is also a fraction of the run, not a rate: the same blind tail on a seam
twice as long reads half the fraction. **Model availability, not a sensor
statistic and not a weld result.** The report publishes it per controller (open
loop beside closed loop, §20.2) next to the KPIs it complements, and the gate
asserts the two ends of the rule — a clean 0.0 on the undisturbed seam, the
blindable tail on the offset seam — rather than any particular value.

## 20. Browser playback and the published report (a recording, not a live weld)

Two static pages now exist beside the demo. Both are **model-level, synthetic,
not silicon and not a weld recipe**, and neither claims real time.

### 20.1 What the browser actually does

`scripts/report/build_report.py` runs the same `e2e` binary the acceptance gate
runs, once per scenario and controller, and freezes the result into
`web/report/data.json`: the KPIs, one `trace` point per control window, the
joint geometry and the DOIs. `web/e2e-weld.html` loads that recording and
**replays it** window by window — four boxes for the joint, two depth ribbons
(true depth from the plant, measured depth from the OCT chain), the terminal's
top face as the "don't cross" plane, a scrubber and OrbitControls.

It does **not** recompute the seam in the browser. A WASM recomputation of the
36 ms / 9 000 A-scan seam takes minutes (the native binary already takes ~8 s,
and the wasm path was measured at more than 10 minutes in headless Chromium),
so the page plays the recording the gate produced. `webcore` still exports
`run_e2e` for a live recomputation; this page does not call it. That is the
honest split: **one deterministic run at build time, replayed as data**, not a
sensor and not a real-time loop.

### 20.2 The report page

`web/report/index.html` is a static document: per-scenario KPIs (closed loop,
open-loop baseline, latency-0 variant) with each seam's natural-variability band
(§20.2a), the Pareto of depth against `T_crit`, the timescale ladder and the FFT
sweep table. Every figure comes from
`data.json`; every number that came from a paper links its DOI, and the page
links `docs/literature.md`. Each card's KPI table carries `dark_frac` (§19.13)
for the open loop and the closed loop beside the KPIs it complements — the
fraction of A-scans with **no measured depth**, labelled on the page as a model
availability KPI and not a sensor statistic. The report is regenerated on every Pages build
(`pages.yml` runs `python3 scripts/report/build_report.py` before the artifact
upload), and `build_report.py --check` fails the gate when the committed JSON
is stale. The same workflow serves that `web/` directory to Playwright with
Python's standard-library `http.server` (`bunx serve` is not the static-server
package, it resolves to Ray Serve), so the deployed site is the artifact and
nothing else: **no server-side simulation is deployed**. Every simulation runs
at build time in the workflow; the pages replay frozen JSON.

### 20.2a The natural-variability band on the report (a model check)

The deterministic KPIs of §20.2 are one sensor realisation, so the report now
publishes the natural-variability distribution of §19.12 next to them.
`build_report.py` runs one extra `e2e` invocation per scenario —

```sh
cargo run -q -p pipeline --bin e2e -- --scenario <name> --controller p --natural-trials 3 --natural-seed 17 --report
```

— and copies its summary verbatim under a `natural` key of that scenario
(`trials`, `rows`, `pass`/`scrap`/`pass_frac`, and the min/mean/max of
`in_tolerance_frac` and `mean_confidence`, plus the trial `sources`). Every
scenario card renders it as **natural variability (model, not measurement)**:
`in_tolerance` and `confidence` as mean [min, max], the trial count, the
pass/scrap verdicts and one collapsible row per trial with its seed and the three
parameters it ran at — `surface_amp` (0..0.5), `secondary_amp` (0..0.3) and the
detector floor (0.5x..1.5x) — beside a hint that the band varies those surface,
secondary and detector-floor assumptions, not only the seed.

Two things this is not. It is **not a measurement**: the sensor seed, the two
reflector fractions and the detector floor are model choices, no measured sensor
statistic and no measured reflector ratio stands behind the band's width, and
nothing here is a weld result or a predicted penetration — the band is
model variability, and it only says whether the KPIs move when the sensor's own
noise realisation and those three assumptions move. And it **does not replace the
recording**: the deterministic `trace` of each seam is unchanged and stays what
`web/e2e-weld.html` replays; the band is published beside it, never in its
place.

### 20.3 How to reproduce, and what the gate checks

```sh
python3 scripts/report/build_report.py          # (re)write web/report/data.json
python3 scripts/report/build_report.py --check  # stale -> exit 1
python3 scripts/gates/gate_t22_web.py           # GATE PASS: E2E-WEB
python3 scripts/gates/gate_t26_report_variability.py  # GATE PASS: REPORT-VARIABILITY
python3 scripts/gates/gate_t27_measurement_quality.py  # GATE PASS: MEASUREMENT-QUALITY
python3 scripts/gates/gate_t31_simulation_map.py   # GATE PASS: SIMULATION-MAP
```

The gate asserts the playback page's wording ("synthetic", "not real time",
"not a weld pool", "not a weld recipe"), that it draws from the recording, that
every scenario in `data.json` carries KPIs and ledger DOIs, that the report
page renders them, and that the Playwright spec loads one recording and replays
it deterministically. The REPORT-VARIABILITY gate adds the band: that
`build_report.py` calls `e2e --natural-trials`, that every committed scenario
carries a `natural` summary with at least two trials whose `rows` match, an
ordered confidence range inside 0..1, that `report.js` labels it as model
variability, that the page and this document say what the band is not, and that
the committed JSON is what a fresh build produces.

### 20.4 The whole-model map page (illustrative, not a station simulation)

`web/simulation.html` is a third static page beside the demo and the
playback: a **map of the whole model chain**, from the recipe and its preset
through the reactive plant (§19), the synthetic A-scans, the FFT depth profile
(§11), the mesh/API/features/classifier/control stages (§§10, 15, 17, 18) and the
actuator, to the recorded report and its playback (§20.1). Each stage states what
it models and what it does not, and the page carries the site's disclaimers in
one place: **model-level, synthetic, no real sensor, not real time, not a weld
recipe, no predicted weld penetration**, and — for the model chain — **no molten
metal anywhere in it.** The page is linked from the nav of the demo, the playback
and the report, and it links back to all three and to `docs/literature.md`.

Beside the model chain the page maps the **two reduced-order physical chains**
as comparisons that replace exactly one stage, the plant, and nothing else: the
1-D column of §21 (its own diagram and eight stage cards,
`gate_t35_multiphysics_site.py`) and the **2-D axisymmetric chain of §23** — the
depth × radius field, the temperature-dependent properties and the phase change,
the deposition with the plume's taper, the Marangoni radial spread, the melt
pool width, the keyhole radius, the recoil pressure, the spatter and pore flags,
the optical A-scan, the control/actuator and the `multiphysics2d` report — as a
third diagram and eleven stage cards, each with its "models" / "does not" pair.
The 2-D section says what it is in its heading — phenomenological terms, not
validated: four labelled coefficients and no solved field — and it keeps the
non-validation, the no-penetration and the not-to-scale text the rest of the page
carries. The site publishes the 2-D chain as a **comparison**, never as the KPI
source: the report the site publishes (`web/report/data.json`) and the playback
page still replay the default empirical map. `gate_t39_multiphysics2d_site.py`
checks the page's 2-D wording (2-D, axisymmetric, recoil, Marangoni, plume,
keyhole radius, melt pool width, temperature-dependent, not validated) and the
three nav links; it asserts no KPI and no figure.

It is **illustrative, not a physical station simulation**: the diagrams are
chains of models with no geometry, the page draws no station and carries no
number the sections above do not already state. Where the playback page does
draw a station, that drawing stays schematic and not to scale — block sizes,
distances and the station span are drawing choices, not station dimensions; the
2-D field's modelled radius and cell counts are labelled model choices, not
station dimensions either. The gate (`gate_t31_simulation_map.py`) checks the
page's wording, the three nav links and nothing else: it asserts no KPI and no
figure.

---

## 21. Reduced-order multiphysics: design precedent, and what it is not

The physical mode replaces the lumped keyhole map `d_ss(P, v)` of §19 with a
**reduced-order multiphysics model**: a 1-D depth-resolved thermal field, a
melt front with a latent-heat sink, a keyhole depth coupled to that field and
to the laser power/speed, and the OCT observation of that keyhole. The plan
lives in `docs/plan-multiphysics.md`; the constants live in
`config/sources.json`; the literature reading lives in
`docs/literature.md` ("Material and thermal constants", "Similar simulation
projects").

**It is not a validated CFD/FEA simulation, and it does not claim to be one.**
It has no mesh beyond the 1-D grid, no melt-pool convection, no Marangoni flow,
no recoil pressure, no plume attenuation, no measured material data and no
cross-section to calibrate against. It shares with a CFD solver the *shape* of
the energy balance and the phase change — nothing more.

### 21.1 The design precedent (what is adopted, what is not)

| Precedent | Adopted | Not adopted |
|---|---|---|
| LaserbeamFoam (OpenFOAM, GPL-3.0) | the physics checklist: absorbed power, phase change with latent heat, keyhole/recoil, melt pool, spatter/pore mechanisms | the OpenFOAM dependency, the 3-D VOF solver, its runtime cost |
| beamWeldFoam (OpenFOAM, GPL-3.0) | recoil and melt-pool instability as model terms; the compare-with-experiment mindset | the full solver/mesh, and any calibration claim |
| OptiPuls (FEniCS, GPL-3.0) | the PDE/energy-balance structure and explicit time stepping | the FEniCS dependency, the pulse-only scope |
| MALAMUTE (MOOSE, LGPL-2.1) | the phase-front idea: a melt front as explicit state | the MOOSE dependency, thermo-mechanics, 3-D |
| Schmoeller et al. 2020, doi:10.2351/7.0000072 | **keyhole depth ≠ melt-pool depth**: two depths, the OCT A-scan observes the optical keyhole | a metallographic calibration claim |
| Will et al. 2022, doi:10.3390/mi13122243 / doi:10.3390/mi13111937 | the depth-reading structure (segment, integrate in the ROI, reject unstable scans) and the melt-pool-fluctuation reading | a reimplementation of their algorithms, their measured accuracy |
| Webster 2012, doi:10.1364/cleo_at.2012.atu3l.5 | optical depth plus closed-loop feedback framing | hardware/laser calibration |
| WeldCraft (MIT scripts) | provenance-first, open-assumption workflow | the process itself (arc/thick-steel heat flow and hydrogen) |

URLs for the four solvers and the full discussion are in
`docs/literature.md`. Citing them does not make WeldScope validated, and
WeldScope validates none of them. No code is taken from any of them. The reason
OpenFOAM, FEniCS and MOOSE stay out of the build is an engineering one and not
the old blanket rule (§25 relaxes it): a 3-D CFD stack cannot run inside a
250 kHz control loop, and that does not change with the policy.

### 21.2 Where every constant comes from

Every number the physical model uses is a `config/sources.json` entry with a
`kind`, and the material/optical set is **entirely `assumption`**:

* `material.al.rho_kg_m3` 2700, `material.al.k_w_mk` 235, `material.al.cp_j_kgk`
  900, `material.al.melting_c` 660, `material.al.latent_j_kg` 3.97e5;
* `material.cu.rho_kg_m3` 8960, `material.cu.k_w_mk` 385, `material.cu.cp_j_kgk`
  385, `material.cu.melting_c` 1085, `material.cu.latent_j_kg` 2.05e5;
* `laser.absorptivity_al` 0.10, `laser.absorptivity_cu` 0.05 (effective
  absorptivities: the absorbed fraction after reflection, keyhole multiple
  reflections and plume, none of which the model resolves).

They are `assumption` and not `sourced` because **the embedded 60-paper corpus
is silent on material properties**: no abstract in `docs/oct-research/papers.json`
prints a density, conductivity, specific heat, melting point, latent heat or
absorptivity, and the joint papers print none for the Al 1050 / Ni-plated Cu
foils they weld. The values are nominal pure-metal figures, used as constants
(no temperature or alloy dependence), and **no one has measured them for this
model**: they are not calibrated, not validated, and not a claim about any real
foil. The two qualitative statements the corpus does support — absorption is
material- and wavelength-specific (Schmoeller 2019, doi:10.2351/1.5096104), and
copper couples better at 515 nm than in the near infrared (Beck 2021,
doi:10.3390/app11062655) — justify why the copper absorptivity entry is half
the aluminium one, and nothing more.

### 21.3 What the physical model may and may not say

* It may say: with these labelled constants and this energy balance, more power
  deepens the modelled melt and keyhole, more speed shallows them, a thick
  joint clamps the depth, the fields stay finite, and the loop behaves as in §19.
* It may **not** say: that the model is validated, that any figure is a
  measured material property, that the model predicts a weld penetration, or
  that the OCT depth equals the melt-pool depth.
* Everything the physical mode produces is synthetic, model-level data with a
  ledger entry behind every constant — the same rule as the rest of this
  document: `config/sources.json` is the only place a number enters the model,
  and it fails closed when an entry is missing.

### 21.4 How to reproduce, and what the gate checks

`python scripts/gates/gate_t32_multiphysics_sources.py` asserts that the
twelve material/optical keys exist in `config/sources.json`, that each carries
`value`, `unit` and a `kind` of `sourced`/`derived`/`assumption`, that an
`assumption` states its why (and a `sourced` entry its DOI), that
`docs/literature.md` documents the material/thermal constants and the similar
projects (LaserbeamFoam, beamWeldFoam, OptiPuls, Schmoeller), and that this
document states the model is multiphysics and **not a validated** CFD/FEA
simulation. It asserts wording and provenance, no physical result.

### 21.5 The reduced-order core: `crates/multiphysics`

`crates/multiphysics` is the model §21 describes, as a workspace member with no
new third-party dependency (`sim` for the provenance ledger, `serde`/`serde_json`
for the report snapshot). It is a *reduced-order* model: one column of the
workpiece, resolved in depth, not a mesh and not a CFD solver.

| Module | What it is |
|---|---|
| `material` | the Al/Cu constants and their provenance labels |
| `thermal` | the 1-D field, its phase change, its melt front |
| `keyhole` | the optical keyhole and its synthetic A-scan |
| `station` | `StationModel`: all of it behind one plant API |

**The physics, and where each term is a choice rather than a citation:**

```text
rho cp dT/dt = d/dz( k dT/dz ) + q(z) - rho cp (v/L_adv) (T - T_amb)
                              ^^^^^   ^^^^^^^^^^^^^^^^^^^
                 absorbed power,   the lateral refresh of the moving source:
                 spread over the   a labelled model choice that stands in for
                 depth the keyhole the sideways advection a 1-D column cannot
                 has opened        resolve (it is why a faster scan heats a
                                   thinner layer)
```

* **Backward Euler**, one tridiagonal solve per sub-step (a Thomas algorithm in
  the crate, no dependency): implicit, so there is no CFL condition — a test
  drives it at ten times the explicit limit and the field stays finite and
  monotone in depth.
* **Phase change by enthalpy projection**: each cell carries a liquid fraction,
  and after the solve its enthalpy `cp (T - T_amb) + L f` is split back into a
  temperature and a fraction over the solidification interval. The latent heat
  is therefore paid for exactly where it is owed, whatever the step size, in
  both directions (melting and freezing).
* **The keyhole is the boiling isotherm.** No cell may sit above its own boiling
  point; the energy that would have heated it further is counted as a
  vaporisation loss and reported (`vapour_loss_w`), because recoil pressure and
  evaporation are outside the model.
* **Two depths, kept apart**: `depth_um()` is the optical keyhole (what the
  A-scan shows), `melt_pool_depth_um()` the melting isotherm, and
  `melt_film_depth_um()` the molten layer between them — the §21.1 consequence
  of Schmoeller et al. 2020 that keyhole depth ≠ melt-pool depth.
* **The joint clamps the depth.** The field ends at the back face, so when the
  boiling isotherm reaches it the keyhole has left the joint: `depth_um()`
  saturates at the thickness and `blow_through()` says the clamp bound.

**Three numbers in the crate are not ledger entries, and are labelled as
in-crate model choices rather than dressed up as sourced:** the two boiling
points (the ledger's material set stops at the melting point), the
solidification half-width the latent heat is spread over, and the effective
deposition radius of the column. `Material::labels` returns every constant with
its kind and its note, so a report can print the whole set; the material and
optical entries come back as `assumption`, because the corpus is silent on
material properties.

**The API a pipeline uses** (mirroring `sim::KeyholeModel`, so the empirical map
can be swapped for this model):

```rust,ignore
let mut station = StationModel::alcu_tab();
let scan = station.advance_with_input(800.0, 175.0); // one control step -> A-scan
let keyhole_um = station.depth_um();                  // the optical keyhole
let melt_um    = station.melt_pool_depth_um();        // the melt front
let film_um    = station.melt_film_depth_um();        // melt film below the keyhole
let peak_c     = station.temperature_c();             // solved melt-pool peak
let profile    = station.temperature_profile_c(32);   // depth-resolved temperature
let blown      = station.blow_through();              // the joint's clamp bound
```

`scan()` is the depth-domain reflectivity of the modelled cavity — the keyhole
bottom at `depth_um / depth_bin_um`, the workpiece surface at bin 0, a secondary
(melt-film/second-surface) return at twice the depth, plus a detector floor and
deterministic detector noise. It is non-negative and finite by construction, and
it is synthetic: it measures nothing.

### 21.6 What the core's gate checks, and what the tests assert

`python scripts/gates/gate_t33_multiphysics_core.py` asserts that
`crates/multiphysics` exists as a workspace member with `Cargo.lock` updated,
that its source speaks the five terms of the task (`thermal`, `melt`, `phase`,
`keyhole`, `latent`) and exposes `advance_with_input` and `depth_um`, and that
`cargo test -p multiphysics` is green.

The tests assert the *shape* of one reduced-order energy balance, and nothing
else: more power deepens the modelled keyhole, more speed shallows it, a thin
joint clamps the depth and reports a blow-through where a thick one keeps
headroom, the melt pool is never shallower than the keyhole and the melt film
never negative, the fields stay finite and inside `[ambient, boiling]` across a
240-step sweep of the envelope, the A-scan is finite and non-negative with a
surface return, and the latent heat measurably costs both melt depth and
sensible heat. One test records the model's own plateau — at slow speeds the
cavity drills through the 450 µm aluminium foil and stalls where the copper
begins, because copper boils 92 K higher — so nobody reads it as a dead model.

**None of this validates a weld.** The depths those tests compare are the
model's own output at two operating points, never a measured cross-section; the
effective deposition radius is a labelled choice, not a fit to the anchor's
0.68 mm; and no number in the crate is a predicted weld penetration.

## 22. The physical mode in the pipeline: `--physical`, and why the map stays the default

§21 built the reduced-order model. This section is the wire: `crates/pipeline`
can now close the loop through it, behind an explicit flag, with the empirical
map untouched as the default.

```sh
# the default: unchanged, and every gate that reads it still reads the same KPIs
cargo run -q -p pipeline --bin e2e -- --scenario thickness-step --controller p --report
# the comparison: the same seam, the same loop, the physical model as the plant
cargo run -q -p pipeline --bin e2e -- --physical --scenario thickness-step --controller p --report
```

### 22.1 What changes, and what does not

**One thing changes: where the depth comes from.** `LoopConfig::plant`
(`PlantKind::Map` | `PlantKind::Physical`) picks the plant, and the loop body in
`closed_loop::run_loop` is written once. In both modes:

* the chain is the same `fpgasim` mesh, the same `chain::run_chain`, the same
  256-point / 4-tile shape, the same 8 µm depth bins;
* the controller is the same `fpgasim::control::step` (and the same `PI`), the
  actuator the same `sim::Actuator` with its 24 ms lag, its -30 W offset and its
  ±20 % band;
* the window logic, the acceptance window `top .. top + bottom`, the disturbances
  and the KPI definitions are the same code, field for field;
* **even the A-scan is the same recipe**: the depth-domain reflectivity is
  `sim::Reflectors` at the recipe's own amplitudes, reflector width and noise,
  inverse-transformed into a signed interferogram exactly as
  `sim::KeyholeModel::emit_reactive` does it. The station is asked for one number
  per A-scan — the depth its energy balance produced — and nothing else.

So the two modes differ in the depth and in nothing else, which is the only
reason their KPIs can be put side by side at all.

Three details are worth stating because they are choices:

* **The station is pre-heated.** `sim::KeyholeModel::advance_with_input` begins
  mid-seam (its first call sets the depth to the steady state of the power it was
  handed), because a seam is a piece of a longer weld and not a cold start. The
  physical mode makes the same choice explicitly: 25 ms at the delivered power
  and the seam's speed on a coarse step (more than ten refresh time constants),
  then the control step is set to the seam's A-scan period so one call advances
  exactly one A-scan. Without it the KPIs would measure the warm-up instead of
  the controller.
* **A joint that changes thickness keeps its melt pool.** `thickness_step` and
  `gap` rebuild the field over the new layer stack and carry the temperature and
  liquid fraction across by absolute depth
  (`multiphysics::StationModel::set_joint_um`), because rebuilding cold would
  throw away a melt pool the laser has just paid for. The *geometry* moves and
  nothing else: the two materials stay the ledger's Al/Cu pair, since the corpus
  carries thermal constants for no other partner.
* **The cell-temperature criterion is not evaluated.** `tcrit_c` is the ledger's
  `cell.tcrit_c`: 65 °C measured 20 mm from a weld, i.e. a **cell probe** figure.
  The empirical map has a labelled line for it (`PlantConstants::temp_ss_c`); the
  reduced-order model has no probe and no distance from the weld, and its peak
  temperature is the **melt pool's** (about 2470 °C, the aluminium boiling point).
  Comparing that to a cell limit would be a category error, so the physical mode
  reports `temp_criterion: "NOT evaluated …"`, sets `temp_exceeded: false`, and
  lets the verdict rest on the depth window alone. It does not silently report a
  pass on a criterion it cannot see.

### 22.2 What the physical mode reports

Same shape as the default's report, plus the model's identity and its own state:

| Field | Default (map) | `--physical` |
|---|---|---|
| `model` | `model, not silicon` | `multiphysics` |
| `plant` | `empirical map` | `multiphysics` |
| `physical` | `false` | `true` |
| `disclaimer` | the map's | the reduced-order model's, which keeps "not a weld recipe" and "every seam KPI is a RELATIVE statement", and adds "NO PREDICTED WELD PENETRATION" |
| `temp_criterion` | evaluated on the cell-probe line | NOT evaluated (no probe in the model) |
| `station` | absent | the model's own snapshot: keyhole depth, melt-pool depth, melt film between them, solved peak temperature, blow-through |
| `kpis` | identical field set in both modes, finite in both | |

`kpis` keeps the two depths apart on purpose (§21.1): the loop's `true_depth_um`
and the trace are the **optical keyhole**, which is what the OCT beam looks down,
and `station.melt_pool_depth_um` is reported beside it as the melting isotherm.
The model never reports one as the other.

### 22.3 Why it is reduced-order, and what it may not claim

The model is one column of the workpiece resolved in depth: a 1-D conduction
field with backward Euler and an enthalpy phase change, a melt front at the
melting isotherm, a keyhole at the boiling isotherm, and a synthetic A-scan of
that cavity. It has no mesh beyond that column, no melt-pool convection, no
Marangoni flow, no recoil pressure, no plume attenuation, no temperature-dependent
properties, no measured material data and no cross-section to calibrate against
(§21, `docs/plan-multiphysics.md`). Every material constant behind it is an
`assumption` entry, because the embedded corpus prints no material properties at
all.

It may say: the loop closes through this model and stays finite; more power
deepens the modelled keyhole; the P controller moves it; the seam KPIs come out
*as this model computes them*. It may **not** say that the mode predicts a weld
penetration, that any depth is measured or calibrated, that the model is a
validated CFD/FEA simulation, or that anything here validates hardware.

### 22.4 Why the default remains the empirical map

Because the reduced-order model is anchored on **no measured penetration**, and
that shows the moment the two are compared on the same seam.

The empirical map's steady depth is pinned to the anchor's published pairs — 800 W
core-only gives 0.68 mm, 650 W core + 900 W ring gives 0.78 mm
(doi:10.2351/7.0000336) — so on the `alcu-foil` joint its keyhole sits near
638 µm at the nominal power, inside the acceptance window `[450, 750) µm`, and G1
is a meaningful statement: the closed loop holds the window where the open loop
does not.

The physical model's keyhole is whatever its energy balance produces, and at the
same operating point — the 620 W the laser actually delivers at the nominal
command, offset included — it produces about **276 µm** (about 314 µm at the full
650 W): past the aluminium's melting point and nowhere near the published
0.68 mm, because the effective deposition radius is a labelled in-crate choice
and not a fit to that figure. The consequence is visible and honest:

| `thickness-step`, controller `p` | default (map) | `--physical` |
|---|---|---|
| `in_tolerance_frac` | 1.000 | 0.000 |
| `mean_abs_error_um` | 50 | 289 |
| `saturation_frac` | 0.93 | 0.99 |
| `verdict` | pass | scrap |

The physical mode's keyhole never gets past the top sheet, so no controller can
trim it into a window that starts at the top sheet's lower edge: the P loop
spends 99 % of its windows saturated at the top of the actuator's band and still
lands outside. The loop is *live* — the closed loop's mean error is 289 µm
against the open loop's 319 µm, at a keyhole 50 µm deeper — but the KPI it is
judged on cannot be reached from where the model starts.

Making the physical model the default would therefore do two dishonest things at
once: it would silently change every published seam KPI, and it would present a
depth that matches no measurement as if it were the model's answer to "how deep
is the weld". So:

* **the map stays the default**, and every existing gate and KPI reads exactly
  what it read before (`gate_t21_e2e.py`'s G1/G2/G3 are untouched);
* **`--physical` is a comparison**, opt-in per run, named in its own report, with
  its own disclaimer;
* **the two modes' KPIs are not comparable**, and the report says so in
  `disclaimer`. What *is* comparable is the loop: same chain, same controller,
  same actuator, same window logic, and a plant that answers the laser either
  way.

### 22.5 How to reproduce, and what the gate checks

`python scripts/gates/gate_t34_multiphysics_pipeline.py` asserts that
`crates/pipeline/src/bin/e2e.rs` exposes `--physical` and names the
`multiphysics` crate, that

```sh
cargo run -q -p pipeline --bin e2e -- --physical --scenario thickness-step --controller p --report
```

exits 0 and prints one JSON object whose `model` is `multiphysics` (and which
therefore carries `physical: true`), that the report has an `in_tolerance_frac`,
and that `cargo test -p pipeline` is green.

The tests assert what the mode owes and nothing more:

* `plant::the_map_is_the_default_plant` — `LoopConfig::new` yields the map, and
  the physical report is identifiable as physical (name, flag, disclaimer, and
  the "NOT evaluated" temperature criterion);
* `plant::the_physical_ascan_is_the_recipe_shape_and_lands_on_the_modelled_depth`
  — the chain's own peak search measures the depth the model produced, within
  two depth bins, and the return clears the loop's minimum detectable depth, i.e.
  the physical A-scan is at the same radiometric scale as the map's;
* `plant::the_noise_and_the_inverse_transform_are_deterministic` — two identical
  plants emit identical A-scans, and `fpgasim::golden_r2c` over one of them puts
  the peak back on the modelled depth bin;
* `plant::more_power_deepens_the_physical_keyhole_and_the_fields_stay_finite` and
  `plant::the_physical_plant_answers_the_disturbances_the_loop_applies` — the
  shape of the energy balance inside the loop's own plant API (beam offset,
  focal offset, spatter excursion, thickness step, and the refusals);
* `plant::a_seam_on_the_physical_plant_reports_finite_kpis` and
  `closed_loop::the_physical_plant_is_opt_in_and_the_loop_is_live_on_it` — one
  `thickness-step` seam closed loop on the physical model: every KPI finite, the
  same KPI shape as the map's, the plant opt-in (the default run is unchanged and
  reports `physical: false`), and the controller observably moving the plant
  rather than the run being an open loop in disguise.

**None of this validates a weld.** The physical mode's numbers are one reduced-order
model's own output on one seam; the KPI it reports is a relative statement about
a controller on that model; and no number in either mode is a predicted weld
penetration.

---

## 23. The 2-D axisymmetric step: provenance first, and what it still is not

The model of sections 21 and 22 is **one column** of the workpiece resolved in
depth. `docs/plan-multiphysics2d.md` takes the next step: a **2-D axisymmetric**
field (depth `z` x radius `r`) with four phenomenological terms added to the
energy balance — temperature-dependent conductivity and specific heat, recoil
pressure at the keyhole, a radial Marangoni-like melt spread, and a Beer-Lambert
attenuation of the beam by the vapour plume — plus a melt-pool radius and a
keyhole radius beside the two depths.

The provenance of the 2-D terms was fixed **before the code existed**, on
purpose. In this repository a number may enter the model only through
`config/sources.json`, and a term may enter only with its label attached, so the
ledger entries below came first (`MP-2D-SOURCES`), and the implementation
follows them: `field2d` and `StationModel2D` in `crates/multiphysics`
(`MP-2D-CORE`), the `--physical2d` comparison mode in the pipeline
(`MP-2D-PIPELINE`), and the site text (`MP-2D-SITE`: the whole-simulation map of
§20.4 publishes the 2-D chain as a comparison — model-level, not validated, no
predicted penetration). Where a task has not landed, its paragraph describes a
plan and its constants, not a running model.

### 23.1 The terms, and the one number behind each

| Term | Model form | Ledger key | Value | Kind |
|---|---|---|---|---|
| temperature-dependent conductivity | `k(T) = k_w_mk * (1 + k_temp_coeff * (T - 20 degC))`, clamped at a positive floor | `material.al.k_temp_coeff` | -5e-4 1/K | assumption |
| | | `material.cu.k_temp_coeff` | -1e-4 1/K | assumption |
| temperature-dependent specific heat | `cp(T) = cp_j_kgk * (1 + cp_temp_coeff * (T - 20 degC))` | `material.al.cp_temp_coeff` | 2e-4 1/K | assumption |
| | | `material.cu.cp_temp_coeff` | 2e-4 1/K | assumption |
| recoil pressure | `p_eff = recoil.pressure_ratio * p_recoil(T_boil)`, an effective deepening drive at the boiling isotherm | `recoil.pressure_ratio` | 0.55 | assumption |
| Marangoni / radial spread | a radial melt-spread term driven by the gradient magnitude; widens the pool, never drives the depth | `marangoni.gradient` | 1e-4 N/(m K) | assumption |
| plume attenuation | `exp(-coeff * L_plume)` on the beam path above the keyhole | `plume.absorption_coeff_m_inv` | 100 1/m | assumption |
| temperature-dependent absorptivity | `A(T) = A0 * (1 + coeff * (T - 20 degC))`, clamped at a positive floor, per cell | `laser.absorptivity_temp_coeff_1_k` | 3e-4 1/K | assumption |
| grid, depth | depth cells of the axisymmetric field (~12 um per cell over the 750 um joint) | `field2d.cells` | 64 | assumption |
| grid, radius | radial cells of the axisymmetric field | `field2d.radius_cells` | 32 | assumption |
| time step | alternating direction implicit (two implicit half-steps — the 2-D counterpart of the 1-D backward Euler, so no CFL condition): a resolution choice, not a stability one | `field2d.step_s` | 1e-3 s | assumption |

**Every one of them is a model choice, not a measured value.** The embedded
60-paper corpus carries no recoil-pressure, no Marangoni and no plume paper — no
abstract in `docs/oct-research/papers.json` mentions recoil, vapour pressure,
surface tension or attenuation — and no paper prescribes a grid or a time step
for this joint. So all eleven entries are `assumption` with a written why, exactly
like the material constants of section 21.2: the ledger says what each number
stands in for, and no entry dresses a handbook figure as a measurement.

Three consequences are worth writing down, because they are where a 2-D model
quietly becomes dishonest:

* **A linear `k(T)` must be clamped.** Carried to the aluminium boiling point,
  -5e-4 /K would give `1 - 5e-4 * 2450 = -0.225`: a negative conductivity. The
  model clamps the factor at a positive floor and the ledger entry says so; the
  coefficient is a small-signal slope, not a property table.
* **The plume must not be counted twice.** `laser.absorptivity_al` and
  `laser.absorptivity_cu` already fold plume losses into an effective
  absorptivity. The 2-D model therefore uses `plume.absorption_coeff_m_inv` for
  the plume's path-length taper only, and never on top of an absorptivity that
  already includes it.
* **Absorptivity is temperature-dependent now, but not measured.** The 2-D model
  scales each cell's effective absorptivity by `A(T) = A0 * (1 + 0.0003 * (T -
  20 degC))`, a labelled small-signal slope whose idea comes from Aryan et al.
  2026 (doi:10.1016/j.jmatprotec.2026.119292), not a coefficient that paper prints.
  It carries no angle-resolved Fresnel law, no multiple reflections and no
  plume chemistry; the slope is clamped at a positive floor.
* **The incidence angle is a geometric projection, not Fresnel.** A second
  Aryan-inspired term scales delivered power by `cos(theta)`, clamped at zero
  (`Station2DConfig::beam_incidence_rad`, default `0`). This is a scalar
  projection on an axisymmetric field, not their angle-resolved ray trace and not
  a measured path angle. Setting it non-zero makes the station shallower; it is a
  diagnostic of a labelled model choice, not a calibration.
* **The grid is not a convergence statement.** 64 x 32 cells is what keeps the
  field cheap inside a control loop; no mesh study backs it, and none is
  claimed.

### 23.2 What is adopted from the precedent, and what is not

Adopted: the **structure**. LaserbeamFoam and beamWeldFoam (OpenFOAM) and
OptiPuls (FEniCS) establish that recoil, Marangoni flow, plume attenuation and
temperature-dependent properties *belong* in a weld-pool model, and
Schmoeller et al. 2020 (doi:10.2351/7.0000072) establishes that the keyhole and
the melt pool are two different things — which in 2-D gives **two radii** (the
keyhole radius the A-scan looks down, the melt-pool radius at the melting
isotherm) beside the **two depths** of section 21.1. The 2-D model is required to
keep all four apart and never to report one as the other.

Not adopted: the machinery that solves those terms. No VOF free surface, no
Navier-Stokes melt-pool flow, no ray tracing through a resolved plume, no
property database, no OpenFOAM/FEniCS/MOOSE dependency, and no calibration
claim. Each term enters as **one labelled coefficient** with a stated meaning,
which is the difference between *phenomenological* and *solved*, and the whole
point of the step: a 2-D axisymmetric field with four labelled terms can run
inside a control loop at zero runtime dependency; a CFD solver cannot.

### 23.3 What the 2-D model may and may not say

* It may say: with these labelled constants, more power deepens and widens the
  modelled pool and keyhole, more speed shallows and narrows them, the
  keyhole radius stays inside the melt-pool radius, the fields stay finite and
  inside `[ambient, boiling]`, and a thick joint still clamps the depth.
* It may **not** say: that the model is validated, or that more physics brings
  it closer to validation; that any of the ten coefficients is a measured
  property; that the mesh is converged; that the model predicts a weld
  penetration; or that a real plume/recoil/Marangoni configuration was
  reproduced. **It is not a validated CFD/FEA simulation, and the 2-D model is
  not validated against anything either** - adding dimensions adds labelled
  assumptions, not evidence.
* The empirical map of section 19 **stays the default**, for the reason section
  22.4 gives: the 2-D model is anchored on no measured penetration either, so
  `--physical2d` is a comparison beside `--physical`, never a replacement.

### 23.4 How to reproduce, and what the gate checks

`python scripts/gates/gate_t36_multiphysics2d_sources.py` asserts that the ten
keys above exist in `config/sources.json`, that each carries `value`, `unit` and
a `kind` of `sourced`/`derived`/`assumption`, that an `assumption` states its
why (and a `sourced` entry its DOI), that `docs/literature.md` discusses the
2-D axisymmetric model and the recoil, Marangoni and plume terms, and that this
document names the 2-D model and keeps the non-validation claim. It asserts
wording and provenance, **no physical result** — the model itself is built and
tested by `MP-2D-CORE` and its gate.

---

## 24. The 2-D mode in the pipeline: `--physical2d`, and why it is a comparison

§23 built the axisymmetric model. This section is its wire: `crates/pipeline`
closes the loop through it behind a **second** flag, beside `--physical`, with
the empirical map untouched as the default and the 1-D mode untouched next to
it.

```sh
# the default: unchanged, and every gate that reads it still reads the same KPIs
cargo run -q -p pipeline --bin e2e -- --scenario thickness-step --controller p --report
# the first comparison: the 1-D reduced-order column (§22)
cargo run -q -p pipeline --bin e2e -- --physical --scenario thickness-step --controller p --report
# the second comparison: the 2-D axisymmetric field (§23)
cargo run -q -p pipeline --bin e2e -- --physical2d --scenario thickness-step --controller p --report
```

### 24.1 What changes, and what does not

**Exactly what `--physical` changes, and nothing more: where the depth comes
from.** `LoopConfig::plant` (`PlantKind::Map` | `Physical` | `Physical2D`) picks
the plant, and the loop body in `closed_loop::run_loop` is still written once. In
all three modes:

* the chain is the same `fpgasim` mesh, the same `chain::run_chain`, the same
  256-point / 4-tile shape, the same 8 µm depth bins;
* the controller is the same `fpgasim::control::step` (and the same PI), the
  actuator the same `sim::Actuator` with its 24 ms lag, its -30 W offset and its
  ±20 % band;
* the window logic, the acceptance window `top .. top + bottom`, the
  disturbances and the KPI definitions are the same code, field for field;
* **even the A-scan is the same recipe** (§22.1): the depth-domain reflectivity
  is `sim::Reflectors` at the recipe's own amplitudes, reflector width and
  noise, inverse-transformed exactly as `sim::KeyholeModel::emit_reactive` does
  it. The station is asked for one number per A-scan — the keyhole depth its
  energy balance produced — and nothing else.

**One plant body, two stations.** `plant::ReducedOrderStation` is the plant API
both reduced-order stations already offer (`cold`, `set_step_s`,
`advance_for_s`, `advance_with_input`, `depth_um`, `blow_through`,
`temperature_c`, `set_joint_um`, `provenance_labels`, `status`), and
`PhysicalPlant<S>` is written once over it: `--physical` runs
`PhysicalPlant<StationModel>`, `--physical2d` runs
`PhysicalPlant<StationModel2D>`. The trait delegates and adds nothing — there is
no second implementation of a physical result in the pipeline. So the 2-D mode is
not a second loop, not a second chain and not a second set of KPIs: it is the
same loop with a different model behind it, which is the only reason the three
reports can be put on one page at all.

Three details are shared with §22.1, and are the same choices in both physical
modes:

* **The station is pre-heated** — 25 ms at the delivered power and the seam's
  speed on a coarse step, then the control step is set to the seam's A-scan
  period — so the KPIs measure the controller and not the warm-up.
* **A joint that changes thickness keeps its melt pool.** `thickness_step` and
  `gap` rebuild the field and carry the temperature and the liquid fraction
  across by absolute depth, and in 2-D by absolute **radius** too
  (`Field2D::carry_state_from`), so the pool the laser has paid for survives the
  step. The *geometry* moves and nothing else: both modes keep the ledger's Al/Cu
  pair, because the corpus carries thermal constants for no other partner.
* **The cell-temperature criterion is not evaluated**, for the reason §22.1
  gives: `tcrit_c` is a **cell probe** figure 20 mm from the weld, and the 2-D
  model solves a disc a few hundred µm across. Its peak temperature is the melt
  pool's (2470 °C, the aluminium boiling point), so the mode reports
  `temp_criterion: "NOT evaluated …"`, sets `temp_exceeded: false` and lets the
  verdict rest on the depth window alone.

### 24.2 What the 2-D mode reports

Same shape as the default's report, plus the model's identity and its own state:

| Field | Default (map) | `--physical` | `--physical2d` |
|---|---|---|---|
| `model` | `model, not silicon` | `multiphysics` | `multiphysics2d` |
| `plant` | `empirical map` | `multiphysics` | `multiphysics2d` |
| `physical` | `false` | `true` | `true` |
| `station` | `null` | the 1-D snapshot: keyhole depth, melt-pool depth, melt film, peak T, blow-through | the 2-D snapshot: the same four, **plus** the melt-pool width, the keyhole radius, the recoil pressure, the spatter proxy, the pore flag and `pool_at_rim` |
| `disclaimer` | the map's | the reduced-order 1-D model's | the reduced-order 2-D model's: keeps "not a weld recipe", "every seam KPI is a RELATIVE statement" and "NO PREDICTED WELD PENETRATION", and adds "its mesh is not converged" and "comparable neither with the map's nor with the 1-D mode's" |
| `temp_criterion` | evaluated on the cell-probe line | NOT evaluated | NOT evaluated (the 2-D model has no probe either) |
| `kpis` | identical field set in all three modes, finite in all three | | |

`physical: true` is deliberate: both reduced-order models lack a cell probe and
both predict no penetration, so both are flagged as physical. What keeps them
apart is `model`/`plant` and the `model` field inside the station snapshot, all
three of which say `multiphysics2d` — a 2-D report can be read as neither the
map's nor the 1-D mode's. The two flags are refused together (`--physical
--physical2d` exits 2), and both are refused next to the natural-, spatter- and
HTTP-trial operating points, whose "what varied and what was held fixed" lines
are written against the map.

The 2-D snapshot keeps the **four quantities** of §23.2 apart, and the loop reads
one of them: `true_depth_um` and the trace are the **optical keyhole** depth,
which is what the OCT beam looks down; the melt-pool depth is the melting
isotherm; the width is twice the widest melting isotherm; the keyhole radius is
the widest boiling isotherm. The model never reports one as another, and the last
two are the numbers the 1-D column cannot produce at all — which is what the
second dimension bought, and the only thing it bought.

### 24.3 Why it is a comparison, and why it is not validated

Because of §23.3, and because its own output shows it. The ten 2-D constants are
all `assumption` entries; the mesh is not converged (no mesh study is claimed);
`k(T)` is a clamped linear slope and not a property table; the recoil pressure is
a ratio of one atmosphere and not a vapour-pressure law; the Marangoni term is an
inertial stress balance because the ledger carries no viscosity; and no
cross-section was ever measured to calibrate any of it. **Adding a dimension
added labelled assumptions, not evidence.**

The evidence that nothing was validated is that the two reduced-order models
disagree with each other, by an order of magnitude, on the same seam at the same
operating point. On `open-warmup` (no disturbance, open loop, i.e. the 620 W the
laser delivers at the nominal command, offset included):

| at 620 W delivered, 175 mm/s | `--physical` (1-D column) | `--physical2d` (axisymmetric) |
|---|---|---|
| keyhole depth (what the OCT sees) | 243 µm | 18 µm |
| melt-pool depth | 750 µm (clamped: the pool reaches the back face) | 209 µm |
| melt-pool width | not a quantity the column has | 539 µm |
| keyhole radius | not a quantity the column has | 9 µm |

Both are far from the published anchor the empirical map is pinned to (0.68 mm
core-only at 800 W, doi:10.2351/7.0000336), and they are far from *each other*:
the column puts every absorbed watt into one dimension, the disc spreads the same
watts over a Gaussian footprint in radius, and neither deposition geometry is
fitted to a cross-section. A model that had been validated would agree with the
other one and with the measurement; these agree with neither.

The seam KPIs follow, and are honest about it:

| `thickness-step`, controller `p` | default (map) | `--physical` | `--physical2d` |
|---|---|---|---|
| `in_tolerance_frac` | 1.000 | 0.000 | 0.000 |
| `mean_abs_error_um` | 50 | 289 | 547 |
| `saturation_frac` | 0.93 | 0.99 | 0.99 |
| `verdict` | pass | scrap | scrap |

Neither physical keyhole gets past the top sheet, so no controller can trim it
into a window that starts at the top sheet's lower edge: both P loops spend 99 %
of their windows saturated at the top of the actuator's band and still land
outside. Both loops are *live* — the closed loop's mean error differs from the
open loop's on both models, at a keyhole the controller demonstrably moved — but
the KPI they are judged on cannot be reached from where either model starts, and
the two models' KPIs are not comparable with each other either (547 µm against
289 µm of mean error is a statement about two different models, not about two
controllers).

So the three rules of §22.4 hold unchanged, with a fourth added:

* **the map stays the default**, and every existing gate and KPI reads exactly
  what it read before (`gate_t21_e2e.py`'s G1/G2/G3 are untouched);
* **`--physical` and `--physical2d` are comparisons**, opt-in per run, each named
  in its own report, each with its own disclaimer;
* **no two modes' KPIs are comparable**, and every physical report says so in
  `disclaimer`. What *is* comparable is the loop: same chain, same controller,
  same actuator, same window logic, and a plant that answers the laser in all
  three;
* **the 2-D mode is not an upgrade of the 1-D one.** It has more physics in it
  and no more evidence behind it; the numbers above are the demonstration, not a
  failure of the step. A third dimension would add more labelled assumptions too.

### 24.4 What the 2-D mode may and may not say

* It may say: the loop closes through the 2-D axisymmetric model and stays
  finite; the four quantities stay apart and the pool stays inside its keyhole;
  more power deepens and widens the modelled pool and keyhole; the seam KPIs come
  out *as this model computes them*; and — when `pool_at_rim` is `true` — that the
  reported width is a mesh artefact rather than a result.
* It may **not** say: that the 2-D mode is validated, or that a second dimension
  brought it closer to validation; that its depths or its width are measured or
  calibrated against a cross-section; that its mesh is converged; that its KPIs
  are comparable with the empirical map's or with the 1-D mode's; that it predicts
  a weld penetration; or that anything here validates hardware. **It is not a
  validated CFD/FEA simulation, and adding a dimension did not change that.**

### 24.5 How to reproduce, and what the gate checks

`python scripts/gates/gate_t38_multiphysics2d_pipeline.py` asserts that
`crates/pipeline/src/bin/e2e.rs` exposes `--physical2d` and names
`multiphysics::StationModel2D`, that

```sh
cargo run -q -p pipeline --bin e2e -- --physical2d --scenario thickness-step --controller p --report
```

exits 0 and prints one JSON object that names the 2-D model (`multiphysics2d`)
and carries an `in_tolerance_frac`, and that `cargo test -p pipeline` is green.

The tests assert what the mode owes and nothing more:

* `tests/physical2d_e2e.rs::physical2d_runs_thickness_step_and_reports_finite_kpis`
  — **the acceptance test of the mode, through the CLI**: `--physical2d` runs
  `thickness-step` under the P controller, prints one JSON object whose `model`,
  `plant` and station `model` are `multiphysics2d` (and neither the map's nor the
  1-D mode's), reports the same KPI fields as the map's with every number finite
  and every fraction inside `0..1`, carries the disclaimers it owes, does not
  evaluate the temperature criterion it cannot see, and cites only DOIs that are
  in `config/sources.json`;
* `tests/physical2d_e2e.rs::physical2d_is_refused_where_its_kpis_would_be_misread`
  — the refusals that keep the mode honest (`--physical --physical2d`, and
  `--physical2d` next to each trial operating point), and the default run
  untouched by the flag's existence;
* `plant::the_physical2d_plant_is_identifiable_and_never_the_default` — the map is
  still the default, the 2-D name is neither the map's nor the 1-D mode's, and
  the mode owes the physical disclaimers plus the 2-D ones;
* `plant::the_physical2d_ascan_is_the_recipe_shape_and_lands_on_the_modelled_depth`
  — the chain's own peak search measures the depth the 2-D model produced, within
  two depth bins; the four quantities are in the snapshot and finite; the plant
  answers the loop's disturbances (beam offset, thickness step); and its DOIs are
  the ledger's own;
* `plant::more_power_deepens_and_widens_the_physical2d_keyhole` — the shape of the
  2-D energy balance inside the loop's own plant API;
* `closed_loop::the_physical2d_plant_is_opt_in_and_the_loop_is_live_on_it` — one
  `thickness-step` seam closed loop on the 2-D model: every KPI finite, the same
  KPI shape as the map's, the plant opt-in, the controller observably moving it,
  and its KPIs and disclaimer distinct from the 1-D mode's.

**None of this validates a weld.** The 2-D mode's numbers are one reduced-order
model's own output on one seam; the KPI it reports is a relative statement about a
controller on that model; and no number in any of the three modes is a predicted
weld penetration.

## 25. Policy note: justified dependencies and published validation

Sections 1–24 were written under two blanket rules — no new third-party
dependency, and no comparison of the model with anything outside the
repository. Both rules are relaxed by `docs/plan-relax-constraints.md`. What
they protected is kept, and this section says which is which.

**Dependencies are allowed when they do real work.** A crate may enter the
build when it does work the project would otherwise hand-roll badly — a
numerics kernel, a linear-algebra or ODE solver, a codec — provided that it is
declared in `[workspace.dependencies]`, committed in `Cargo.lock`, and
documented where it is used (what it does, why it is the right tool, what it
costs in build time and binary size). Nothing is added "for later", no vendor
lock-in, and every constant such a dependency brings into a model still lands
in the `config/sources.json` ledger. No statement above is retracted by this:
the crates of §10–§24 were built without such a dependency, `crates/multiphysics`
still pulls in no solver, and where a section says "no dependency was added" it
stays true as a statement about what that step did.

**Published validation is allowed.** The model may be compared against
published anchors — a depth a paper reports for a comparable joint (Sokolov
2020, doi:10.2351/7.0000336; Schmoeller et al. 2020, doi:10.2351/7.0000072), a
validation case another group published (LaserbeamFoam, beamWeldFoam). The
comparison prints the model value, the published value, the residual and the
calibration gap it does not close. It is a model-vs-literature statement and
nothing more: **not** a real sensor measurement, not a calibration against a
cross-section, not a validated weld. Every "not validated" sentence in §21–§24
keeps its meaning; what changes is that a residual against a published number
may now be printed instead of avoided, and with it the honest size of the gap.

**Unchanged by the relaxation:** the demo data is synthetic; the source ledger
(`sourced` / `derived` / `assumption` in `config/sources.json`) remains the
provenance of every constant; and no number in any mode — map, 1-D or 2-D — is
a predicted weld penetration.

| Policy | Before | Now |
|---|---|---|
| Third-party crate | forbidden unless already in `[workspace.dependencies]` | allowed when justified: listed in `[workspace.dependencies]`, locked in `Cargo.lock`, documented; never added "for later" |
| Comparing the model with a published number | avoided | allowed; reported as model value, published value, residual and calibration gap |
| Real measured data | none | none — only where real data exists, never fabricated |
| Synthetic demo data | labelled | labelled, unchanged |
| Source ledger, no-penetration claim | kept | kept |

### 25.1 Validation is a published-anchor audit, not a sensor calibration

The first audit under that policy exists and it is a **published-anchor
comparison**, nothing more: `crates/multiphysics/examples/validate_anchors.rs`
prints the 2-D model's keyhole depth next to the depth Sokolov et al. 2020
(doi:10.2351/7.0000336) report for the same joint at the same operating point,
and `docs/validation.md` writes the result down. Both carry the same rule:

* It is **model vs published** — one reduced-order model against one number a
  paper prints. It is not a sensor calibration: no cross-section was measured,
  no OCT trace was taken, and no parameter was fitted to make the two meet. The
  model is **not calibrated** and the audit says so in the same breath as the
  residual.
* The residual is reported, not closed. At 800 W core only, 175 mm/s, 20 ms of
  simulated time the model's keyhole is **0.088 mm against a published
  0.68 ± 0.03 mm: residual −0.592 mm**, about 7.7× too shallow. The audit's
  content is that gap and the labelled assumptions behind it (§23.3, §24.3), not
  an agreement.
* The two numbers are not even the same quantity — the paper's is a
  penetration depth from a cross-section, the model's is the keyhole depth an
  OCT beam sees — and the paper's own OCT-vs-penetration error (0.22 mm) is an
  order of magnitude smaller than the residual, so the modality difference does
  not explain it away.
* The empirical map's agreement with the same anchor is not evidence either: its
  `k` is pinned to the anchor by construction (§19.1, §22.4), which is exactly why a
  pinned map and an uncalibrated model can sit an order of magnitude apart.

What the audit adds to §21–§24 is a number that used to be avoided: the size of
the gap, stated once, with its source, its sign and its no-calibration caveat —
and a gate (`python scripts/gates/gate_t41_validation.py`) that keeps it
compiling and printing.

### 25.2 The site publishes the gap: the simulation page's validation box

The audit is not only a native example and a repository document — the Pages
site publishes it. `web/simulation.html` carries a **validation box**
(`section#validation`) between the 2-D axisymmetric chain and the stage list,
and the box prints the audit's three numbers as a table with a source column
beside each of them:

* the **published anchor** — Sokolov et al. 2020, **0.68 ± 0.03 mm** penetration
  depth at 800 W core only, 175 mm/s (doi:10.2351/7.0000336,
  `joint.alcu.pwc_core_only_mm`, kind `sourced`);
* the **2-D model prediction** — optical keyhole depth **~0.088 mm** at the same
  operating point after 20 ms of simulated time (melt-pool depth 0.318 mm
  there, so the model is shallow in both of its depths);
* the **residual −0.592 mm**, model − published: 87 % of the anchor, 20 × the
  published ±0.03 mm, the model ~7.7 × too shallow — and a fourth row that
  says **not calibrated** in the value column, because that is a value too.

The box's rules are the audit's rules (§25.1), printed in the box rather than
in a footnote: **not calibrated**; a **model-vs-published audit and not a
sensor measurement** — nothing in it was measured by WeldScope, and the
±0.03 mm is Sokolov's spread, not an uncertainty of ours; the two numbers are
not the same quantity, and the paper's own 0.22 mm OCT-vs-penetration error is
an order of magnitude smaller than the residual, so the modality difference
does not explain it; the empirical map's agreement with the same anchor is not
evidence either, because its `k` is pinned to that anchor; and **no predicted
weld penetration** — no depth in the box is a prediction of a real weld, and
quoting a published number beside a model output makes no curve on the site a
measurement. The page's banner, its "what this page is not" list and its
"where to look next" links all point at the box, so a reader cannot reach the
anchor without reaching the caveats.

Two gates keep it that way. `python scripts/gates/gate_t42_validation_site.py`
reads the page as text and requires the anchor, the residual, "not calibrated",
the word validation and the page's synthetic / no-penetration wording.
`web/e2e/simulation.spec.js` reads the box as *rendered* text in a browser: it
asserts the four table rows (anchor, prediction, residual, calibration), the
sign of the residual, the box's link to the audit document and the two gates,
and that the box contains none of the wording that would turn the audit into a
claim ("agrees with the published", "validated the model", a validation that
"passed"). The existing simulation-map tests are unchanged, including the
assertion that the page's local link set is exactly the eight site pages —
which is why the box links the audit document as an external GitHub link and
adds no local page.
