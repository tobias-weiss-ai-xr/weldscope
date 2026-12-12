# Production-station KPIs: the e2e loop run as a batch of joints

**Model name:** `production-station` (constant set v1)
**Code:** `crates/pipeline/examples/production_station.rs`
**Command:** `cargo run -q -p pipeline --example production_station`
**Gate:** `python scripts/gates/gate_t76_production_kpi.py`
**Tests:** 23 unit tests inside the example
(`cargo test -p pipeline --example production_station`), plus the 10 relations the
station asserts on its own output before it prints anything (§7)
**Dependencies added:** none — it composes `pipeline::run_closed_loop` (the
plant, the chain, the controller, the actuator, the verdict rule and the
per-A-scan record), the two joint files and the scenario files of `config/`, and
the natural-variability bands the `pipeline` crate already publishes. No new
physics, no new constant of the weld, no new crate.
**State:** synthetic, not calibrated, no hardware validation, no predicted weld
penetration.

> **Synthetic seams. Not measured factory data. Not calibrated. No hardware
> validation. No predicted weld penetration.** Nothing on this page was welded,
> timed on a line, counted off a conveyor or measured with a sensor. Every joint
> of the batch is `pipeline::run_closed_loop` replaying a scenario file of
> `config/scenarios` through the empirical depth map, the mesh chain, §15's law
> and a first-order actuator, and every KPI below is **that model's own
> arithmetic on those replays**. The one number on this page that is not the
> model's — the non-weld time per joint — is a labelled assumption (§6), printed
> next to the sensitivity that shows it owns the throughput KPI. A real station's
> throughput is set by its handling equipment, its uptime and its crew, none of
> which this repository models.

## 1. What this page adds, and what it reuses

`cargo run -p pipeline --bin e2e` already prints one seam's KPIs: in-tolerance
fraction, mean error, saturation, dark A-scans, drops, verdict. A station does
not answer in seams, it answers in **joints per hour and first-pass yield**, and
no single seam can give it that: a yield is a count over a batch, a cycle time
needs the non-weld part of a takt, and a scrap rate needs a cause per scrapped
part. So this example adds the **station's point of view** and nothing else:

```text
  config/scenarios/<seam>.json     config/joints/<joint>.json
        (the seam: length, speed,        (the part: two sheets,
         what goes wrong and when)        its acceptance window)
                 │                               │
                 └───────────────┬───────────────┘
                                 ▼
        ┌─────────────────────────────────────────────────────────┐
        │ ONE JOINT = one run of pipeline::run_closed_loop        │
        │   plant → chain → controller → actuator                 │
        │   → Verdict (pass / scrap)                              │
        │   → one FrameRecord per A-scan                          │
        └─────────────────────────────────────────────────────────┘
                                 │
                                 │  x REPEATS per (seam, joint), each repeat at
                                 │  its own position in the pipeline's published
                                 │  natural bands (no RNG: a joint replays)
                                 ▼
        ┌─────────────────────────────────────────────────────────┐
        │ BATCH — this file                                       │
        │   pass / scrap / first-pass yield / scrap cause         │
        │   cycle time = weld s + handling s (assumed)            │
        │   throughput = 3600 / cycle time                        │
        │   dark A-scans, saturation, blow-through, T_crit        │
        └─────────────────────────────────────────────────────────┘
```

Nothing in the lower box re-decides anything the loop decided: the verdict, the
three flags and the per-A-scan records are `run_closed_loop`'s, read back off
`ClosedLoopReport` and added up. A KPI that disagrees with the loop is a bug in
this file, and §7's checks say so before anything prints.

## 2. The batch

| | | |
|---|---|---|
| seams | `spatter`, `power-drift`, `beam-offset`, `gap` | one disturbance family each, so a KPI is attributable rather than blended |
| parts | `alcu-foil` (3 joints per seam), `busbar-21700` (1 joint on three of the four) | 15 joints, two parts |
| controller | `p` — §15's law, once per control window | a station runs one controller; `open` and `pi` appear once, on one seam, in the A/B block |
| per-joint variation | sensor seed `17 + repeat`, and the surface / secondary reflector fractions and the detector floor at that repeat's position in `NATURAL_SURFACE_BAND`, `NATURAL_SECONDARY_BAND`, `NATURAL_DETECTOR_FACTOR_BAND` | the pipeline's own deterministic interpolation — **no RNG**, so joint *i* of a job replays bit for bit (§7) |
| what does *not* vary | the weld, the plant, the controller, the actuator, the seam | **part-to-part variation is not modelled**: two joints of one job differ only in the sensor |

The seams are a **stimulus set, not a product mix**. No source states how often
an air gap or a −30 W drift occurs on a line, so the batch does not weight its
jobs by a frequency nobody measured; a reader who wants a different mix changes
`SEAMS` and reads a different model.

**The second part borrows its seams.** Every scenario file in the repo names
`alcu-foil`, so the three `busbar-21700` rows run that joint on the *seam
geometry* of three published scenarios. `run_closed_loop` takes the joint and
the seam separately and its report names both, so the row below says
`busbar-21700` next to a seam file whose `joint` field says `alcu-foil`. The
mismatch is printed rather than hidden, and the joint's own file says the rest:
the ledger carries no busbar power or speed, the depth map is anchored on the
Al-Cu tab only, and any KPI on this joint is a statement about the model.

## 3. The KPI definitions

Every KPI is arithmetic on `ClosedLoopReport`. `samples` = A-scans,
`windows` = control windows (80 A-scans = 320 µs at the preset's 250 kHz).

| KPI | Definition | Unit | What it is **not** |
|---|---|---|---|
| pass / scrap | the loop's own `Verdict`: `Pass` when every A-scan sat inside the joint's acceptance window *and* below the ledger's `cell.tcrit_c`, else `Scrap` | joints | not a quality record: nothing was re-inspected, reworked or returned |
| first-pass yield | `passed / attempted` | fraction | not a field yield: no part was measured after the weld |
| scrap rate | `scrapped / attempted` = `1 − first-pass yield` | fraction | — |
| scrap by cause | scrapped joints that left the window, blew through, or exceeded `T_crit` — **counted per cause, so they overlap** | joints | not an attribution: a seam that blew through also left the window |
| cycle time | `mean weld s + HANDLING_S`, where the weld is `scenario.duration_s` (= `seam_mm / speed_mm_s`) | s / joint | not a measured takt; the handling term is an assumption (§6) |
| throughput | `3600 / cycle time` | joints / h | not a station's output: it moves with the assumption, not with the weld |
| good joints / h | `throughput × first-pass yield` | joints / h | not a saleable-output figure: no rework loop is modelled (§8) |
| cycle per good joint | `cycle time / first-pass yield`, `n/a` when nothing passed | s | not a cost: no scrap carries a price here |
| seam-only bound | `3600 / mean weld s` | joints / h | the only throughput the model can state without assuming a station — and it is absurd on purpose (§5) |
| dark A-scan fraction | A-scans whose `measured_depth_um` is `None` (the strongest return under `MIN_MEASURABLE_FRACTION`) / `samples` | fraction | not a sensor availability measurement and not a weld result: the chain found nothing above its own floor, and this says nothing about why |
| actuator saturation | A-scans of windows in which the actuator clipped the law's request / `samples` | fraction | not a laser's duty cycle: it is how often the loop asked for a power outside the ±20 % band |
| blow-through | joints with any A-scan past the joint's total thickness | joints | not a measured penetration — a model's keyhole leaving a model's joint |
| temp-exceeded | joints with any A-scan at or above the ledger's `T_crit` | joints | not a thermocouple reading: the plant's own cell-probe line |
| in-tolerance fraction | A-scans whose **true** depth sat inside the window / `samples`, summed over the batch (never a mean of seam fractions) | fraction | not the pass criterion on its own — the temperature verdict binds too |
| mean \|error\| | `Σ(seam mean × seam A-scans) / Σ A-scans` | µm | not an accuracy: the "true" depth is the plant's own keyhole |
| chain share | `end_to_end_us / window_us` | fraction | not a measured latency: 5.03 µs of it is a model count plus two assumptions |

Two rules the arithmetic follows, both because a batch mixes seams of different
lengths (24 ms and 48 ms here): **fractions are summed as counts, never averaged
as fractions**, and the mean error is **weighted by each seam's A-scans**. An
unweighted mean of seam means would let a 24 ms seam count as much as a 48 ms
one.

## 4. What it prints, and what the numbers said on this machine

15 joints, one controller, debug build, 135 s of wall time (§9). An excerpt,
exactly as this machine printed it — the model's own numbers, not measurements:

```text
  seam          joint             n  pass  scrap   dark    sat  blow  temp  err um   in-tol  weld ms
  spatter       alcu-foil         3     3      0  0.000  0.689     0     0    30.9    1.000     24.0
  power-drift   alcu-foil         3     3      0  0.000  0.876     0     0    20.9    1.000     24.0
  beam-offset   alcu-foil         3     3      0  0.667  0.222     0     0    26.5    1.000     24.0
  gap           alcu-foil         3     0      3  0.000  0.924     0     3   638.0    1.000     48.0
  spatter       busbar-21700      1     0      1  0.000  0.973     0     1   440.8    0.000     24.0
  beam-offset   busbar-21700      1     0      1  0.667  0.320     0     1   439.6    0.000     24.0
  gap           busbar-21700      1     0      1  0.000  0.987     0     1  1275.8    0.000     48.0
  BATCH         all jobs         15     9      6  0.140  0.746     0     6   394.5    0.789     30.4

  pass / scrap       : 9 / 6 of 15 attempted — first-pass yield 0.600, scrap rate 0.400
  scrap by cause     : 3 out-of-window, 0 blow-through, 6 temp-exceeded (they overlap: a seam can name two)
  yield per part     : alcu-foil 9/12 (0.750), busbar-21700 0/3 (0.000)
  cycle time         : weld 0.0304 s (scenario files: seam_mm / speed) + handling 1.50 s (ASSUMPTION) = 1.5304 s per joint
  throughput         : 2352 attempted joints/h, 1411 good joints/h at that yield; 2.55 s of cycle per good joint
  seam-only bound    : 118421 joints/h if a joint were nothing but its weld — the weld is 2.0 % of the cycle, so the throughput is the handling assumption's
  availability       : dark A-scan fraction 0.140 (16000/114000), so 0.860 of the batch's A-scans carried a depth
  actuator saturation: 0.746 of A-scans (85040/114000 in a window that clipped the law's request)
  joint limits       : 0 blow-through(s), 6 joint(s) above T_crit, hottest A-scan 68.3 degC
  chain vs cycle     : exposure to action 5.03 us against a 320 us window = 1.57 % of a control window; 0 frame(s) dropped, line rate met

  handling s      cycle s       joints/h    good joints/h
        0.00       0.0304         118421            71053   <- weld only: the bound the model states without a station
        1.50       1.5304           2352             1411   <- this page's assumption
        3.00       3.0304           1188              713

  ctrl      n  pass  scrap   dark    sat  err um   in-tol
  open      2     2      0  0.000  0.000    38.8    1.000
  pi        2     2      0  0.000  0.907    30.7    1.000
```

Seven things in that table are findings and not decoration:

1. **The throughput KPI is the handling assumption's.** The weld is 30.4 ms of a
   1.53 s cycle — 2.0 % — so `2352 joints/h` is `3600 / 1.5` with a rounding
   error, and the model contributed almost nothing to it. The top row of the
   sensitivity block is the honest counterpoint: with no handling time at all
   the same batch gives 118 421 joints/h, which is nobody's station. Both rows
   are printed because a single throughput figure without its assumption would
   read as a capability claim.
2. **This batch's scrap is a temperature verdict, not a depth verdict.** The
   `gap` seam scraps 3 of 3 with an in-tolerance fraction of **1.000**: an air
   gap replaces the 300 µm bottom sheet with 2000 µm of material, the window's
   upper edge runs away to 2450 µm, the loop chases a 1450 µm target its ±20 %
   band cannot reach, saturates high (0.924), and the seam goes over the
   ledger's `cell.tcrit_c` of 65 °C. A station that tracked only its depth KPI
   would have passed those three joints; the model's verdict rule is what
   refuses them. That is a finding about the *rule*, and it is why
   `in-tolerance` and `pass` are separate KPIs.
3. **The second part scraps every joint the model can run on it.** All three
   `busbar-21700` joints fail: the joint's target is 900 + 63 % of 300 = 1089 µm
   against a depth map anchored on the Al-Cu tab alone, so the seam is out of
   the window from the first A-scan (in-tolerance 0.000) and over `T_crit` by
   the end. This is not a statement about busbar welding — the joint file itself
   says its power and speed are borrowed and its KPIs are the model's. It is the
   model saying *it has no operating point for this part*, which is a more
   useful answer than a yield of 0.000 silently averaged into the batch. Hence
   `yield per part` is its own line.
4. **A blind station passes its joints.** On `beam-offset` the measuring spot
   moves one spot diameter off the keyhole at 8 ms and two thirds of the seam's
   A-scans come back dark (0.667) — and all three joints **pass**, because the
   disturbance moves the measurement and not the weld: the true depth stays in
   the window, §15's law holds the operating point on a dark A-scan, and the
   verdict sees a good seam. The KPI that says the station is blind is the dark
   fraction (batch 0.140, i.e. 16 000 of 114 000 A-scans), not the scrap count.
   A station that watched only its yield would not know.
5. **Saturation is high and it is the loop's own band.** 0.746 of the batch's
   A-scans sit in a window whose power request the actuator clipped. The law is
   proportional at 0.5 % per bin and uncalibrated, so a spatter excursion of
   ±7.5 bins drives the request to the edge of the ±20 % band; on the `gap` seam
   it saturates because the target is unreachable. The A/B block shows the
   structural half of that: the **open loop never saturates** (0.000) because it
   makes no request to clip, and §7 asserts it.
6. **A controller moves the error and barely moves the verdict.** On the same
   `spatter` seam, two joints each: `open` 38.8 µm mean |error| against `pi`
   30.7 µm, with both passing every joint and 0.907 against 0.000 saturation.
   That is the honest size of the thing — an 8 µm improvement out of ~35 on a
   seam whose spatter excursion is three times the ledger's 20 µm tolerance —
   and no gain was adjusted to make the table look better.
7. **The per-joint scatter is the sensor's.** 12 distinct (job, mean error)
   pairs over 7 jobs: the three joints of one job do differ, but only because
   their sensor realisation differs. Nothing about the weld varies between them,
   so this scatter is a lower bound on a factory's and not an estimate of it.

## 5. Why the seam-only bound is printed

`3600 / 0.0304 s = 118 421 joints/h` is a real number computed from sourced
lengths and speeds, and it is meaningless as a station KPI. It is printed for
one reason: it is the **only** throughput figure on this page the model can
defend without assuming anything about a factory, and putting it next to the
2 352 joints/h of the assumed cycle shows in one line which of the two the
assumption owns. A reader who replaces `HANDLING_S` with a measured takt gets a
defensible cycle time and keeps everything else on this page unchanged.

## 6. Model choices of this file, labelled as such

The task that produced this page was scoped to `crates/pipeline/examples/**` and
this file, so `config/sources.json` could not be edited: nothing below is in the
ledger, and each row says what it is instead of pretending to be sourced. Every
*other* number on this page — the joint geometries, the seam lengths and speeds,
the disturbance amplitudes, `T_crit`, the depth bin, the window, the bands — comes
from `config/joints/*.json`, `config/scenarios/*.json`, the reference preset and
the `pipeline` crate's own published constants, each of which carries its own
provenance and its own `kind` in the ledger.

| Constant | Value | Why, and what it is not |
|---|---|---|
| `HANDLING_S` | 1.5 s | **a labelled assumption, and the one number here that is not the model's.** No paper in `docs/literature.md` and no ledger entry states a takt, a handling time or an uptime for a battery-tab station, and the corpus is silent, so this file says so rather than citing something. It exists because "joints per hour" needs a cycle and a cycle needs a non-weld part. It is **not** a measured handling time and **not** a target takt |
| `HANDLING_SENSITIVITY_S` | 0.0, 1.5, 3.0 s | the weld-only bound, the assumption, and a station twice as slow — so a reader sees the KPI's whole dependence in three rows |
| `SEAMS` | `spatter`, `power-drift`, `beam-offset`, `gap` | one disturbance family each (weld pool, delivery, measurement, joint). **Not a product mix**: no frequency of occurrence is stated by any source |
| `REPEATS` / `SECOND_JOINT_REPEATS` | 3 / 1 | three because the bands' deterministic interpolation puts one joint at the bottom of every band, one at the reference operating point and one at the top — the smallest set that shows scatter without an RNG. One on the second part: enough to show what the model says, not enough to call it a distribution |
| `CONTROLLER` | `p` | the `e2e` binary's own default. A station runs one controller, so the batch does |
| `AB_SEAM`, `AB_REPEATS` | `spatter`, 2 | the disturbance a controller exists to answer, on the primary joint, twice per controller. **Two joints is not a controller comparison**: it shows the size of the effect and nothing more |
| `NATURAL_SEED` | 17 | the `e2e --natural-seed` default, so a joint of this batch and a trial of that audit are the same kind of object |
| `SECONDS_PER_HOUR` | 3600 | spelled once so no KPI hides a unit conversion |

## 7. The relations the station asserts on its own output

Before any KPI prints, `check_all` reads the batch back and asserts ten
relations. If one fails the run prints the failure, **exits 1 and prints no KPI
at all** — a station whose own arithmetic does not hold does not get to publish a
throughput, and the gate (which runs the example and requires exit 0) cannot pass
on a batch that broke one:

| # | Relation | What it caught if it ever fails |
|---|---|---|
| 1 | pass + scrap = attempted, and the yield is a fraction | a verdict that is neither |
| 2 | every scrap names a cause and no pass names one | a verdict and its flags disagreeing |
| 3 | dark, saturation and in-window are counts ≤ the A-scans actually run | a fraction averaged over seams of different lengths |
| 4 | `throughput × cycle time = 3600` | a unit conversion gone wrong |
| 5 | good joints/h ≤ attempted joints/h | a yield above 1 |
| 6 | with any handling time, throughput < the seam-only bound and the weld < 25 % of the cycle | **the page's headline claim** — that the assumption owns the KPI — stopping being true |
| 7 | the chain answers inside its control window, with no drops | the timing claim of `docs/design-station.md` |
| 8 | the per-joint variation is real (more distinct (job, error) pairs than jobs, unless one joint per job) | a scatter that would be a fiction |
| 9 | joint 0, run again from the same inputs, gives the same KPIs | a replay that does not reproduce |
| 10 | the open loop's saturation is exactly 0.000 | a controller that clips without making a request |

## 8. What a station KPI needs and this model does not have

Stated plainly, because the alternative is a reader filling the gaps with
factory intuition:

- **Part-to-part variation.** The weld is identical on every joint of a job. A
  factory's scatter — fit-up, gap, material batch, tool wear — is not modelled,
  so the batch's scatter is the sensor's, and it bounds nothing about a
  factory's.
- **A rework loop.** A scrapped joint in a real station is reworked or scrapped
  for good. Here a re-run of the same synthetic seam reproduces bit for bit
  (§7, relation 9), so a "rework yield" would be an invented number. The model
  stops at `good joints/h = throughput × first-pass yield` and says so.
- **Uptime, OEE, MTBF, tool changes, window cleaning.** Nothing in the repo
  states any of them. The cycle time has exactly one non-weld term and it is the
  assumption of §6.
- **A measured takt.** See `HANDLING_S`.
- **Measured factory data.** There is none anywhere in this loop: no weld, no
  machine, no sensor, no conveyor. Every figure is a model's, and a KPI that
  looks like a production number is a model's number wearing a station's name.
- **A calibrated plant.** The depth map is three published anchors and a
  quarter-power shape, fitted to nothing (`docs/validation.md`), and the control
  law's gain is chosen and uncalibrated. Nothing here is **calibrated**.
- **Hardware validation.** None. No FPGA, no spectrometer, no welding machine
  and no cross-section stands behind any figure.
- **Weld penetration.** The model predicts **no weld penetration**: every depth
  is a model's keyhole depth, never a penetration, a weld recipe or a number to
  weld by.

## 9. What it costs, and how to re-run it

`cargo run -q -p pipeline --example production_station` runs 20 closed loops (15
batch joints + 4 A/B joints + 1 replay) and takes **~135 s on this machine in a
debug build**, ~6.7 s per joint, essentially all of it in the mesh's FFT
emulation. The gate runs the debug build; a release build is several times
faster and changes no KPI. Everything is deterministic — no RNG, no clock, no
filesystem order — so the same commit prints the same batch, which is why the
excerpt of §4 is quotable.

To change the batch, change `SEAMS`, `REPEATS`, `SECOND_JOINT_SEAMS`,
`CONTROLLER` or `HANDLING_S` in the example: each is a labelled constant at the
top of the file with its reasoning beside it, and the checks of §7 re-run against
whatever the new batch produces.
