# OCT station end-to-end: surrogate weld → virtual OCT → chain → controller

**Model name:** `oct-station-e2e` (constant set v1)
**Code:** `crates/pipeline/examples/oct_station_e2e.rs`
**Command:** `cargo run -q -p pipeline --example oct_station_e2e`
**Gate:** `python scripts/gates/gate_t75_oct_station_e2e.py`
**Tests:** 20 unit tests inside the example
(`cargo test -p pipeline --example oct_station_e2e`), plus the 18 relations the
station asserts on its own output before it prints anything (§6)
**Dependencies added:** none — it composes four things the `pipeline` crate
already depends on: `multiphysics::StationModel` (the surrogate's plant),
`pipeline::run_pipeline` (the chain), `sim::{Actuator, MachineError,
spot_overlap}` (the laser, the machine's error sources and the spot's overlap)
and `fpgasim::control::step` (§15's law). The virtual OCT is written inside the
example: an analytic interferogram needs no transform and no crate.
**State:** synthetic A-scans, software-in-the-loop, not calibrated, no hardware
validation, no predicted weld penetration.

> **Synthetic A-scans. Software-in-the-loop. Not calibrated. No hardware
> validation. No predicted weld penetration.**
> There is no spectrometer, no camera, no light source, no sample arm, no FPGA,
> no acquisition, no welding machine and no weld anywhere in this loop. The
> **surrogate weld plant** is a parameter sweep of a reduced-order model
> (`docs/weld-surrogate.md`), the **virtual OCT** writes synthetic A-scans out of
> labelled model choices, and the laser and its machine error are a first-order
> lag and eight labelled fields. Everything the loop closes through is software,
> so this is **software-in-the-loop** and not hardware-in-the-loop. Nothing here
> is **calibrated** — no measured k-grid, no measured A-scan, no reference
> artefact and no cross-section enters the loop — there is **no hardware
> validation** behind any figure on this page, and the model makes **no
> predicted weld penetration**: every depth below is a model's keyhole depth,
> never a penetration, a weld recipe or a number to weld by.

## 1. The one loop this page closes

Three pieces already existed on their own: a surrogate weld plant
(`docs/weld-surrogate.md`), a virtual OCT bench
(`docs/oct-software.md` §1–§9), and a closed loop through the *empirical* map
(`docs/oct-software.md` §11). None of them put all of it in one place, and that
is what this example does — one turn of a station-level loop per control window:

```text
  ┌──────────────────────────────────────────────────────────────────────┐
  │ SURROGATE WELD PLANT (multiphysics::StationModel, swept and queried)  │
  │   160 cold runs of a 1-D thermal column with a boiling-isotherm      │
  │   keyhole -> keyhole depth um + t90 ms per operating point           │
  └───────────────▲──────────────────────────────────┬───────────────────┘
     delivered W, │                                  │ settled depth um,
     true mm/s,   │                                  │ t90 ms
     stack um     │                                  ▼
  ┌───────────────┴──────────────┐   ┌───────────────────────────────────┐
  │ MACHINE ERROR + ACTUATOR     │   │ KEYHOLE STATE (this file)         │
  │  sim::Actuator: 24 ms lag,   │   │  first-order approach to the      │
  │  -30 W delivery offset,      │   │  table's settled depth, tau from  │
  │  +-20 % band                 │   │  the table's own t90 column       │
  │  sim::MachineError: power    │   └───────────────┬───────────────────┘
  │  drift, speed error, tracking│                   │ true depth um (the plant's own)
  │  offset, defocus, calibration│                   ▼
  │  bias, spatter               │   ┌───────────────────────────────────┐
  └───────────────▲──────────────┘   │ VIRTUAL OCT (this file)           │
                  │                  │  k-grid, group index, Hann source │
                  │                  │  envelope, 3 reflectors, noise,   │
                  │                  │  gain from sim::spot_overlap      │
                  │                  └───────────────┬───────────────────┘
                  │                                  │ one synthetic A-scan
                  │                                  │ (n = 256 k-samples)
                  │                                  ▼
                  │                  ┌───────────────────────────────────┐
                  │                  │ CHAIN (pipeline::run_pipeline)     │
                  │                  │  fpgasim mesh FFT -> depth profile │
                  │                  │  -> 80-frame features -> ai/weights│
                  │                  │  -> fpgasim::control::step         │
                  │                  └───────────────┬───────────────────┘
                  │                                  │ estimated depth bin, class,
                  │                                  │ confidence, latency, drops
                  │                                  ▼
                  │                  ┌───────────────────────────────────┐
                  └──────────────────│ CONTROLLER (open / P / PI)         │
                   command W         │  once per 80-A-scan control window │
                                     └───────────────────────────────────┘
```

One turn per **control window** — `chain::WINDOW` = 80 A-scans = 320 µs of seam
at the preset's 250 kHz. The loop's inherent delay is therefore one window
(320 µs) plus the chain's 5.03 µs exposure-to-action latency, both printed.

## 2. The five boxes, and what each one promises

| Box | Where | What it does | What it is **not** |
|---|---|---|---|
| surrogate plant | `Surrogate::build` / `query` | 8 powers × 5 speeds × 4 stacks = 160 cold runs of `multiphysics::StationModel`, trilinear between them | not full CFD, not trained, not fitted (`docs/weld-surrogate.md` §6) |
| keyhole state | `Station::advance` step 3 | a first-order approach to the table's settled depth, `tau = t90 / ln(10)` | not a measured transient: `t90` is the table's own definition, and the `ln(10)` is derived from it |
| virtual OCT | `VirtualOct::ascan` | the spectral interferogram of three reflectors on a k-grid, with noise and the spot's overlap | not a spectrometer: no k-linearisation, no roll-off, no dispersion, no plume |
| chain | `pipeline::run_pipeline` | the real mesh FFT, profile rule, feature window, classifier, §15's law, queue model | not silicon, not a measurement, not a validated classifier |
| actuator + machine error | `sim::Actuator`, `sim::MachineError` | a 24 ms first-order lag with a ±20 % band, and eight separated error sources | not a welding machine: every amplitude is a labelled model choice |

## 3. Data flow, in the order the numbers move

Per A-scan (`Station::advance`, the order of `docs/machine-error.md`):

```text
command W --> Actuator::step (24 ms lag) --> + machine power drift --> delivered W
                                                            |  + speed error -> true mm/s
                                                            v
                            Surrogate::query(delivered W, true mm/s, stack um)
                                                            |
                                                            v
                     keyhole state: depth += (settled - depth) * (1 - exp(-dt/tau))
                                                            |
                        true depth um  <--------------------+------>  the weld (never a number
                                                            |          a sensor could report)
                            + spatter tone (what the A-scan SHOWS)
                                                            |
                            x measurement gain (sim::spot_overlap)
                            + defocus width (defocus_um / depth_bin_um)
                                                            v
                                   VirtualOct::ascan  ->  n = 256 k-samples
```

Per control window (`run_station`):

```text
80 A-scans --> run_pipeline --> 80 ChainSteps
                                |  peak_bin, peak_amp  ->  measured depth um (or dark)
                                |                        + calibration bias  ->  reported um
                                |  class, confidence
                                |  end_to_end_us, service_time_us, drops, queue_max
                                v
                     last profile --> control::step / pi_step --> ControlAction
                                |                                    (W, mm/s)
                                v
                     Actuator::request(laser_power_w)   <-- reaches the laser one window later
```

The speed the law returns is **reported, not applied**: this loop actuates power,
never travel, because a seam is welded at one speed (`pipeline`'s own loop makes
the same choice).

## 4. Inputs, and where each one comes from

| Input | Value | Provenance |
|---|---|---|
| joint, speed, nominal power | Al 450 µm on Cu 300 µm, 175 mm/s, 650 W | `config/joints/alcu-foil.json` → `joint.alcu.*` (`sourced` for the two thicknesses, `assumption` for speed and power, doi:10.2351/7.0000336) |
| seam and its disturbances | 36 ms, three staggered machine-like sources at 6 / 12 / 18 ms | `config/scenarios/machine-error.json`, which labels every amplitude it carries |
| laser dynamics | 24 ms lag, −30 W delivery offset, 150 W step limit | `laser.step_response_s`, `laser.power_offset_w`, `laser.power_step_limit_w` (all `assumption`) |
| OCT spot | 34 µm diameter | `sensor.oct_spot_um` (`sourced`, Dib 2026, doi:10.1016/j.jajp.2026.100396) |
| spatter | 60 µm at 1.2 kHz | `spatter.excursion_amp_um`, `spatter.osc_freq_hz` (both `assumption`) |
| in-tolerance band | 20 µm | `joint.alcu.oct_window_um` (`sourced`) |
| depth bin, window, mesh | 8 µm, 80 A-scans, n = 256 | `pipeline::{LOOP_DEPTH_BIN_UM, LOOP_MESH_N}` and `chain::WINDOW`, the loop's own published constants |
| time base | 250 kHz | `config/presets/coaxial-oct-250khz.json` → `physics.ascan_rate_hz` |

Model choices of **this** file, labelled as such and added to no ledger (the
task that produced it was scoped to `crates/pipeline/examples/**` and this page,
so `config/sources.json` could not be edited — see §8):

| Constant | Value | Why, and what it is not |
|---|---|---|
| sweep axes | 200–1200 W, 50–350 mm/s, 500–1400 µm | the axes of `docs/weld-surrogate.md` §3, so the two tables are the same table; **not a weld recipe** |
| `SETTLE_S`, `STEP_S`, `T90_FRACTION`, `NO_KEYHOLE_UM`, `AL_FRACTION` | 40 ms, 100 µs, 0.9, 1 µm, 0.6 | the choices `docs/weld-surrogate.md` §3 states, unchanged |
| `T90_PER_TAU` | `ln(10)` = 2.3026 | **derived**: 90 % of a first-order step is `ln(10)` time constants, so `tau = t90 / ln(10)` |
| `DEFOCUS_TAPS` | 2 (five sub-reflectors) | how a defocused reflector is spread over `sim`'s own defocus width; not a measured point-spread function |
| `NOISE_REL` | 0.01 | half the 0.02 of `fpgasim::control::depth_stimulus`, so the 1 % dark rule separates noise from a full return by 3.6× (measured, §5) |
| `GROUP_INDEX` | 1.0 (air) | the plume's index is not modelled, so the depth axis is geometric; it enters through `dz = π / (n_g Δk)` |
| `CENTRE_WAVELENGTH_NM` | 840 nm | the middle of the preset's 820–860 nm class band; the band the grid actually spans is printed next to it (818–862 nm) |
| `MIN_MEASURABLE_FRACTION` | 0.01 | `pipeline`'s own minimum-detectable-depth rule, restated because it is not exported; taken of *this* bench's measured full return |
| `SHORT_SEAM_S`, `SLOW_API_LATENCY_US` | 2 ms, 20 µs | the two what-ifs of §5: a seam short enough to run three times, and an API slow enough to overflow the queue |

## 5. What it prints, and what the numbers said on this machine

Six runs: the full seam under three controllers (open, P, PI), the same station
blind (the measuring spot one spot diameter off the keyhole) run twice — a
replay that does not reproduce is not a replay — and the same station behind a
slow realtime API. An excerpt, exactly as this machine printed
it — the model's own numbers, not measurements:

```text
  setpoint 296.0 um (bin 37) = the surrogate's own settled keyhole depth at the
  nominal operating point (620.0 W delivered, 175 mm/s, 750 um stack: 293.6 um,
  t90 4.64 ms), rounded to the loop's 8 um bin.

   command W   deliv. W   depth um     t90 ms
       520.0      490.0      208.0       4.88
       650.0      620.0      293.6       4.64
       780.0      750.0      360.4       4.20

   win  frame      t us   true um  shown um    est um   err um class         gain    cmd W
    19   1599   6396.0     293.6     240.1     240.0    -56.0 incomplete   1.000    650.0
    38   3119  12476.0     293.0     282.2     280.0    -16.0 incomplete   1.000    682.2
    57   4639  18556.0     284.2     343.9     344.0    +48.0 incomplete   0.654    780.0

                                               open                p               pi
  in-tolerance fraction                      0.360           0.352           0.353
  mean |err| um after 12 ms                  40.7            38.5            38.6
  command span W                       650.0-650.0     617.6-780.0     520.0-780.0
  dark A-scans                           0 (0.000)       0 (0.000)       0 (0.000)
  drops                            0 (queue max 0) 0 (queue max 0) 0 (queue max 0)
  latency us (exposure to action)             5.03            5.03            5.03
```

Four things in that table are findings and not decoration:

1. **The setpoint is not the joint's acceptance window, and the reach table says
   why.** The whole 520–780 W band reaches 360.4 µm at 175 mm/s on the 750 µm
   stack — 60 % of the window's 600 µm and 80 % of the joint's 450 µm top sheet.
   A setpoint inside the window would be a setpoint no controller could hold, so
   the station aims at the depth the nominal operating point actually produces
   (293.6 µm, bin 37) and reports the window separately. The in-window KPI is
   therefore 0.000 for every controller. That is the model's own answer, and it
   is the spread `docs/weld-surrogate.md` §5 limit 4 prints: at this operating
   point the empirical map's keyhole is about twice the surrogate's.
2. **The spatter dominates the error, for every controller.** A ±60 µm excursion
   is three times the ledger's 20 µm tolerance, so the in-tolerance fraction sits
   near 0.35 everywhere. The KPI that separates the controllers is the one read
   after the power drift lands at 12 ms, and there both closed loops beat the
   open loop — by about 2 µm out of 40, which is the honest size of the thing:
   §15's law is proportional at 0.5 % per bin and uncalibrated, so a 2-bin
   disturbance moves the power by 1 %.
2b. **The integral term winds up on the spatter, and the trace shows it.** The
   `pi` controller's command spans the whole band (520–780 W) and 23 % of its
   windows saturate, against 6 % for `p`: the integral accumulates the spatter's
   +7.5-bin excursions faster than it unwinds them, so an oscillating measurement
   drives an integral term to the band's edge. That is the hazard an integral
   term has on an oscillating signal, printed rather than tuned away — no gain
   was adjusted to make the table look better.
3. **A blind station reports nothing and corrects nothing.** With the spot a
   full spot diameter off the keyhole the gain is 0 and 480 of 480 A-scans are
   dark; the law holds the operating point and the command never moves. The
   classifier still names a class on those windows (`spatter`) — that is noise's
   verdict, not a weld's, and the KPI that says the station is blind is the dark
   fraction, not the error.
4. **Drops are only visible when the queue overflows.** At the nominal 0.5 µs API
   the service time is 1.03 µs against a 4 µs frame period and nothing is
   dropped; at 20 µs the queue fills (high-water 4) and 360 of 480 frames are
   dropped, `meets_rate` goes false, and the seam's other KPIs do not move at all
   — a dropped frame still gets its chain step, because the drop models the queue
   and not the chain. That is exactly why drops are reported on their own.

Cost, measured on this machine and not a benchmark: **6 s** to build the table
(160 cold runs, 38 ms each, once, offline), **24 s** for the six runs (a mesh
FFT per A-scan and a classifier per window), **30 s** for the whole example. One
query is eight corners of arithmetic — no allocation, no plant call — which is
what fits inside a 4 µs A-scan period, and why a table exists at all: a CFD run
costs minutes to days per operating point (`docs/full-weld-reference.md`).

## 6. The checks the station asserts before it prints anything

Eighteen relations, on the runs it just produced; a failing one aborts the run
with the list of failures, so nothing above can be read as a result when one is
red. In short:

* **the chain reads the depth it was written** — worst `|reported − shown|`
  4.0 µm = 0.50 depth bins over 26 880 measured A-scans (bound 2 bins);
* **the open loop holds its operating point**, and **each closed controller moves
  the laser** (command spans 617.6–780 W and 520–780 W, 93 of 112 window actions
  off the nominal power);
* **the closed loop does not lose to the open loop** after the drift (38.5 and
  38.6 µm against 40.7 µm);
* **a blind station reports no depth** (480 of 480) and **holds its operating
  point**;
* **the station reproduces itself** — the blind seam run twice, identical depths,
  peaks and classes;
* **the nominal queue keeps up** (0 drops over 26 880 A-scans) and **a slow API
  drops frames and says so** (360 drops, high-water 4, `meets_rate` false);
* **the surrogate keeps its promises** — a query on a grid node answers with that
  node exactly, a query outside the box clamps instead of extrapolating, and the
  table never gets shallower with more power (43.9 µm at 200 W → 454.1 µm at
  1200 W, 175 mm/s, 750 µm stack);
* **the setpoint is the nominal operating point's own depth** (296.0 µm, bin 37,
  against the table's 293.6 µm);
* **the keyhole has memory** — 293.6 → 301.2 µm in 4 ms, 11 % of a step whose
  settled answer is 360.4 µm: the laser's 24 ms lag dominates and the plant's own
  `tau` is 2.00 ms;
* **the dark rule sits between the noise and a full return** (floor 0.641 = 1 % of
  a 64.1 full return; the strongest of 64 blind noise peaks was 0.176, so the rule
  rejects noise with a 3.6× margin and keeps a real return with a 100× one);
* **the chain answered every A-scan** (26 880, one chain step each).

The 20 unit tests cover the pieces on their own: `locate` (cells, ends, clamps,
a refused non-increasing axis), the table (node-exact queries, clamping, corner
bounds, monotonicity, the fastest `t90`), `tau = t90 / ln 10`, the virtual OCT
(the depth it was asked for, a reproduced A-scan, a dark scan at one spot
diameter, defocus lowering but not moving the peak, the k-grid derived from the
depth bin), the P and PI laws, the sheets' window, and the station (it opens on
the nominal depth, a drift moves the true depth while a tracking offset does not,
the spatter tone is zero-mean and off when unscheduled, an unknown disturbance is
refused, a thickness step moves the stack the surrogate is queried at).

## 7. Caveats — each one changes a number above

* **The surrogate is a settled table, so the plant's memory is a model choice.**
  The state approaches the table's settled depth with `tau = t90 / ln(10)`. A
  corner with no keyhole has no `t90`, so a *closing* keyhole is given the
  table's own fastest `t90` — the model has no measured collapse time.
* **The virtual OCT is not a spectrometer.** The k-grid is sampled linearly in k
  (no k-linearisation resampling), the source envelope is a Hann window (a real
  source's is roughly Gaussian), and there is no sensitivity roll-off, no
  dispersion, no plume attenuation and no group index beyond air. The k-grid is
  *derived* from the loop's depth bin (`dz = π / (n_g Δk)`), which makes its band
  818–862 nm against the preset's 820–860 nm class figure — a derived choice, not
  a datasheet band and not a calibration.
* **Defocus broadens a reflector; it does not blur an image.** `sim`'s own rule
  (`defocus_um / depth_bin_um` extra bins) is applied by splitting the keyhole
  reflector into five sub-reflectors, so a defocused return is lower and wider —
  the same thing `sim::KeyholeModel::emit_reactive` does in the depth domain.
* **The spatter excursion is the tone alone.** `sim`'s plant adds a per-frame
  jitter term on top of `amp × sin(2πft)`; this station reproduces the tone and
  says so, because the tone is the part a reader can check by hand.
* **The setpoint is the nominal operating point's depth, not the joint's
  acceptance window** — see finding 1 of §5 for the reach table that forces it.
* **The machine's error sources are the scenario file's, and only those.** Four of
  the eight (`power drift rate`, `speed error`, `defocus`, `calibration bias`) are
  zero on this seam and the printout says so line by line instead of leaving a
  reader to guess.
* **A dark A-scan is a peak below 1 % of this bench's own full return**, measured
  once through the chain. It is `pipeline`'s rule, not a new one, but its *scale*
  is this bench's, so it is not comparable with a dark fraction measured on
  another writer.
* **The loop actuates power, never travel.** The law's speed term is printed and
  not applied, as in `pipeline`'s own loop.
* **One seam, one operating point, one stack.** The table spans three axes, but
  this seam queries it along one line at 175 mm/s on the 750 µm stack. A
  thickness step moves the stack the surrogate is queried at (`apply_disturbance`
  handles it, and a test asserts it), but no scenario in the repository steps the
  thickness on a seam this short, so the trace does not show one.

## 8. What it is not, and the follow-ups it leaves

* **Not full CFD, not trained, not fitted.** No solver was run, no case file
  exists, no constant was tuned to make a row agree with anything
  (`docs/weld-surrogate.md` §6).
* **Not measured, and not a sensor.** No A-scan, no cross-section and no
  experiment is behind any entry of the table or any sample of the A-scans.
* **Not calibrated, and no hardware validation.** Nothing here is a depth
  calibration, a sensor accuracy or a validation of the classifier, the mesh or
  the machine model.
* **No predicted weld penetration**, in either direction. The depths are a
  model's keyhole depths; the seam KPIs are relative statements between
  controllers on one synthetic seam.
* **Not a station design.** No cycle time, no throughput, no scrap rate: this is
  the loop, not the factory around it.

Follow-ups, in the order they matter:

1. **Ledger entries for this file's own constants** (`config/sources.json`):
   `NOISE_REL`, `GROUP_INDEX`, `DEFOCUS_TAPS`, `CENTRE_WAVELENGTH_NM`,
   `SHORT_SEAM_S`, `SLOW_API_LATENCY_US` and the `ln(10)` of `T90_PER_TAU` are
   labelled model choices in the code and on this page, but they are not in the
   ledger, because the task that produced this file was scoped to
   `crates/pipeline/examples/**` and this document. Each needs an `assumption` or
   `derived` entry; the arithmetic of `T90_PER_TAU` and of the k-grid is in §4.
2. **A `PlantKind::Surrogate` in `pipeline`'s own loop** (`crates/pipeline/src/
   plant.rs`), so `run_closed_loop` can close through this table and the station
   stops carrying its own loop body. `docs/weld-surrogate.md` §2 already names
   that as the follow-up; this example is the demonstration that the loop works
   and the query cost fits the A-scan period.
3. **A scenario that steps the thickness on a short seam**, so the trace shows the
   surrogate's stack axis moving under the loop instead of only the band.
4. **A faster chain path** for long seams: 24 s for 26 880 A-scans is the mesh
   model's cost, not the algorithm's, and a 36 ms seam is already a third of a
   second of wall time.

## 9. Related pages

* `docs/weld-surrogate.md` — the plant behind the table, its limits and its
  cross-check against the other two reduced-order models.
* `docs/machine-error.md` — the eight separated machine error sources, and the
  budget each one moves on its own.
* `docs/oct-software.md` — the virtual OCT bench in `core`, the
  software-in-the-loop replay through the empirical map, and the decision matrix.
* `docs/design-fpga-ai.md` §15 — the control law both closed loops apply, and why
  its gains are published and uncalibrated.
