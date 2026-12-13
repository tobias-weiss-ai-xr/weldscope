# OCT error propagation: four sensor errors through the station loop

**Model name:** `oct-error-propagation` (constant set v1)
**Code:** `crates/pipeline/examples/oct_error_propagation.rs`
**Command:** `cargo run -q -p pipeline --example oct_error_propagation`
**Gate:** `python scripts/gates/gate_t80_oct_error_propagation.py`
**Tests:** 10 unit tests inside the example
(`cargo test -p pipeline --example oct_error_propagation`), plus the 11 relations
the run asserts on its own output before it prints anything (§6)
**Dependencies added:** none — it composes four things the `pipeline` crate
already depends on: `pipeline::{run_pipeline, Plant, LoopConfig}` (the chain and
the empirical plant), `sim::{Actuator, Joint, Sources}` (the laser, the joint and
the ledger), `fpgasim::control::step` (§15's law) and `chain::{WINDOW, CLASSES}`
(the feature window and the class names). The virtual OCT and its four error
knobs are written inside the example: an analytic interferogram needs no
transform and no crate.
**State:** synthetic A-scans, software-in-the-loop, **not calibrated**, **not
measurement uncertainty**, no hardware validation, **no predicted weld
penetration**.

> **Diagnostic of labelled model choices. Not calibrated. Not measurement
> uncertainty. No hardware validation. No predicted weld penetration.**
> There is no spectrometer, no camera, no light source, no sample arm, no FPGA,
> no acquisition, no laser and no weld anywhere in this loop. The **plant** is
> the repository's empirical depth map, the **virtual OCT** writes synthetic
> A-scans out of labelled model choices, the **laser** is a first-order lag and
> the **law** is §15's proportional control. Nothing here is **calibrated** — no
> measured k-grid, no measured A-scan, no reference artefact and no cross-section
> enters the loop — there is **no hardware validation** behind any figure on this
> page, and the model makes **no predicted weld penetration**: every depth below
> is a model's keyhole depth, never a penetration, a weld recipe or a number to
> weld by.

## 1. The question, and the loop it runs on

`docs/oct-software.md` §10 sweeps the *sensor's* labels on a bench and reports how
far the recovered depth moves. That is the cheap half of the question. A station
does not act on a recovered depth: it acts on a **reported** depth, a **class**
and a **control action**, and it is judged on KPIs — in-tolerance fraction, dark
fraction, saturation, confidence. So this page takes four sensor errors, injects
each into the same station loop `docs/oct-station-e2e.md` closes, and reports
what arrives at the other end.

```text
  ┌───────────────────────────────────────────────────────────────────┐
  │ PLANT  pipeline::Plant (the repo's empirical depth map)           │
  │   answers the delivered power with a keyhole depth in um          │
  └───────────────▲───────────────────────────┬───────────────────────┘
     delivered W, │                           │ true depth um
     mm/s         │                           ▼
  ┌───────────────┴────────────┐   ┌───────────────────────────────────┐
  │ ACTUATOR  sim::Actuator     │   │ ERROR INJECTION (this file)       │
  │  24 ms lag, -30 W offset,   │   │  1 k-grid misalignment: dk scale  │
  │  +-20 % band, 130 W step    │   │  2 k-grid nonlinearity: quadratic │
  └───────────────▲────────────┘   │  3 sample noise                    │
                  │                │  4 calibration bias (um, on the    │
                  │                │    reported number only)           │
                  │                │  x depth-bin quantisation (um/bin) │
                  │                └───────────────┬───────────────────┘
                  │                                │ one synthetic A-scan
                  │                                │ (n = 256 k-samples)
                  │                                ▼
                  │                ┌───────────────────────────────────┐
                  │                │ CHAIN  pipeline::run_pipeline      │
                  │                │  fpgasim mesh FFT -> depth profile │
                  │                │  -> 80-frame features -> ai/weights│
                  │                └───────────────┬───────────────────┘
                  │                                │ peak bin, peak amp, class,
                  │                                │ confidence, drops
                  │                                ▼
                  │                ┌───────────────────────────────────┐
                  └────────────────│ LAW  fpgasim::control::step        │
                                   │  once per 80-A-scan control window │
                                   └───────────────────────────────────┘
```

One turn of that loop per **control window** — `chain::WINDOW` = 80 A-scans,
320 µs of seam at the preset's 250 kHz. Every run uses the **same seam, the same
plant, the same setpoint, the same noise seed and the same controller**; only the
sensor model changes, so a difference between two rows is the sensor error's
doing and nothing else.

Two modelling decisions inside that loop matter for reading the tables:

* **The law acts on the reported depth.** The calibration bias is applied to the
  reported number *before* the controller sees it, because that is what a
  station's loop reads. `oct_station_e2e` applies the bias to its *record* and
  lets the law read the raw bin, so a bias there moves the reported depth and
  nothing else; here it moves the action, the plant and the KPIs, which is the
  propagation this page is about.
* **The laser is stepped once per window, exactly.** The command is constant
  inside a window, so one exponential step of the actuator's first-order lag
  over 320 µs *is* the ODE's solution and not an approximation of it. That is
  what makes a 24-window seam affordable: the plant still advances once per
  A-scan, the laser does not need to.

## 2. The four errors, and the fifth thing that is not one

| Axis | What is varied | Levels | Kind |
|---|---|---|---|
| **k-grid misalignment** | the spectrometer's k-step against the k-step the processing assumes: a relative scale error `eps` on `dk`. A reflector at depth `z` returns at `z·(1+eps)`, so this is a depth **scale** error and grows with the keyhole | −2 %, −1 %, 0, +1 %, +2 % | `assumption` (a synthetic spectrometer) |
| **k-grid nonlinearity** | a quadratic term `nu` on the k-grid — the chirp a real k-linearisation leaves behind. The reflector's frequency sweeps `±nu·z` depth bins across the band, so its return is smeared over that width and its peak drops | 0, 1 %, 2 %, 5 %, 10 % | `assumption` |
| **noise** | Gaussian sample noise on the interferogram, as a fraction of the keyhole's amplitude | 0.1 %, 1 %, 10 %, 50 %, 200 % | `assumption` |
| **calibration bias** | a constant added to the **reported** depth in µm — exactly `sim::MachineError::calibration_bias_um`'s definition, "the reported number only" | −320 … +320 µm | `assumption` |
| **depth-bin quantisation** | µm per depth bin of the chain's axis. **Not an error**: it is the sensor's own resolution, and the k-grid is *derived* from it (`dz = π / (n_g Δk N)`), so a finer bin is a narrower imaged range | 4, 8, 16, 32 µm | `derived` |
| **stacked** | all four at once: a *plausible* stack (+1 % k-step, 2 % nonlinearity, 10 % noise, +80 µm bias on the 8 µm bin) and a *worst* stack (+2 %, 10 %, 200 %, +320 µm on the 4 µm bin) | 2 rows | `assumption` |

Every level is a **labelled model choice** typed into the example: no
spectrometer was calibrated to produce it, no detector was measured, and no
cross-section was compared with anything. The nominal value of each knob is the
one the repository's other pages run on (the loop's own 8 µm bin, an aligned
k-grid, 1 % noise — the level `oct_station_e2e` runs on — and no bias).

The levels are chosen to **span a transition**, not to be plausible: the noise
axis runs to twice the keyhole's amplitude and the nonlinearity to 10 % because
that is where the station's answer changes character, and a sweep that stops
before the transition can only report "nothing happened".

## 3. What this is: a diagnostic of model choices

> **Diagnostic of labelled model choices. Not calibration. Not measurement
> uncertainty. No predicted weld penetration.**

* **Diagnostic, not calibration.** No measured k-grid, no measured A-scan, no
  reference artefact and no cross-section enters the sweep, and no label is
  fitted to anything. It says *"if the label is wrong by ε, that KPI moves by
  this much"*; it does not say what ε **is**, because nothing here has been
  calibrated — it is **not calibrated**, and no row is a depth calibration, a
  sensor accuracy or a validation of the chain, the classifier or the plant.
* **Not measurement uncertainty.** Each row is one deterministic run at one
  stated label error: no probability, no coverage, no degrees of freedom, no
  distribution, no repeated measurement of any physical quantity. The `scatter`
  column is the standard deviation of one run's A-scans — a *model output* — and
  it is **not measurement uncertainty** of any instrument, of any sensor and of
  any weld. It must not be quoted as one, and it is not comparable with a
  repeatability figure.
* **No predicted weld penetration.** The depths are a model's keyhole depths on
  a synthetic seam. Nothing here says how deep any weld goes, in either
  direction, and the repository's rule is unchanged: **no predicted weld
  penetration** is stated, implied or supported by anything on this page.
* **No hardware claim.** There is no spectrometer, no camera, no source, no
  sample arm, no FPGA, no acquisition and no laser behind any number here, and
  no hardware validation exists for anything on this page.

## 4. Inputs, and where each one comes from

| Input | Value | Provenance |
|---|---|---|
| joint, speed, nominal power | Al 450 µm on Cu 300 µm, 175 mm/s, 650 W | `config/joints/alcu-foil.json` → `joint.alcu.*` (`sourced` for the two thicknesses, `assumption` for speed and power, doi:10.2351/7.0000336) |
| the one disturbance kept | spatter 60 µm at 1.2 kHz, from the first A-scan | `config/scenarios/machine-error.json` → `spatter.excursion_amp_um`, `spatter.osc_freq_hz` (both `assumption`); the amplitude and the frequency are read out of the file, not retyped |
| laser dynamics | 24 ms lag, −30 W delivery offset, 130 W step, 520–780 W band | `laser.step_response_s`, `laser.power_offset_w`, `laser.power_step_limit_w` (all `assumption`/`derived`) |
| the plant | the empirical depth map | `pipeline::Plant` with `PlantKind::Map` (`docs/oct-software.md` §11) |
| in-tolerance band | 20 µm | `joint.alcu.oct_window_um` (`sourced`) |
| depth bin, window, mesh | 8 µm, 80 A-scans, n = 256 | `pipeline::{LOOP_DEPTH_BIN_UM, LOOP_MESH_N}` and `chain::WINDOW`, the loop's own published constants |
| time base | 250 kHz | `config/presets/coaxial-oct-250khz.json` → `physics.ascan_rate_hz` |
| the law | 0.005 per bin, clamped to ±0.20 | `fpgasim::control::{GAIN_PER_BIN, MAX_ADJUST}` (§15, published and uncalibrated) |

Model choices of **this** file, labelled as such and added to no ledger (the task
that produced it was scoped to `crates/pipeline/examples/**` and this page, so
`config/sources.json` could not be edited — see §8):

| Constant | Value | Why, and what it is not |
|---|---|---|
| `WINDOWS` | 24 | 1920 A-scans = 7.68 ms of seam = 0.32 of the laser's 24 ms time constant: enough for the actuator to move and for the loop's answer to reach the plant, cheap enough to run 30 times. **Not** a seam length anyone welds |
| `GROUP_INDEX` | 1.0 (air) | the plume's index is not modelled, so the depth axis is geometric; it enters through `dz = π / (n_g Δk)`. **Not** a weld-pool or alloy measurement |
| `CENTRE_WAVELENGTH_NM` | 840 nm | the middle of the preset's 820–860 nm class band; the band the grid actually spans is printed next to it (818–862 nm) |
| `MIN_MEASURABLE_FRACTION` | 0.01 | `pipeline`'s own minimum-detectable-depth rule, restated because it is not exported; taken of *this* bench's own full return (61.5 at the setpoint) |
| `WRONG_BINS` | 2.0 | the wrong-depth rule: further than two bins from the depth the A-scan was written at. **A choice of this file**, not a tolerance of any joint — the joint's 20 µm tolerance is the `in-tol` column |
| `BAND_EDGE_W` | 1.0 W | when a command counts as sitting at the actuator's band edge (1 W out of a 260 W band) |
| `NOISE_SEED` | `0x0C7E_2026` | **common random numbers**: every level draws the same standard-normal deviates at the same k-sample, so a difference between two rows is the level's doing and not the seed's |
| every axis level | §2 | the sweep's grid: labelled `assumption`, chosen to span each transition |

### The KPI columns, defined once

| Column | Definition |
|---|---|
| `shift um` | mean `reported − shown` over the A-scans that measured: what the error did to the depth it was given, before the loop answered |
| `scatter um` | one standard deviation of that difference over the run. **A model output, not measurement uncertainty** |
| `wrong frac` | fraction of the A-scans whose reported depth sits further than `WRONG_BINS` bins from the depth the A-scan was written at |
| `class chg` / `action chg` | windows (of 24) whose verdict / whose law action differs from the nominal run's at the same window |
| `clip frac` / `band frac` | fraction of the windows where the actuator clipped the law's request / where the command sat at the band edge |
| `dark frac` | fraction of the A-scans with no usable depth (peak below 1 % of the bench's full return) |
| `clamp frac` | fraction of the A-scans whose reflector was clamped to the imaged range: a **saturated** depth |
| `conf` | mean classifier confidence over the windows with a verdict |
| `in-tol frac` | fraction of the A-scans reported inside the joint's 20 µm tolerance of the setpoint; a dark A-scan counts as outside |
| `peak frac` | mean peak amplitude as a fraction of the bench's full return: how much of the return the error left in the peak |

## 5. What it prints, and what the numbers said on this machine

Thirty runs: 28 swept levels, the nominal run and its replay. An excerpt, exactly
as this machine printed it — the model's own numbers, not measurements:

```text
     the class column is pinned at `incomplete` on this seam, and that is a property
     of the chain rather than of the sensor: `chain::PENE_THRESH` is 250 bins of the
     legacy 5 um scale (1.25 mm) while this keyhole sits at bin 80 of the loop's 8 um
     axis, so the window's penetration ratio is 0 on every row ...

     level                 shift um   scatter     wrong   class  action    clip    band    dark   clamp  conf  in-tol
     -2.0 %                   -12.9       2.4     0.116       0      24   0.042   0.042   0.000   0.000  0.98   0.234
     0.0 % (nominal)           -0.2       2.3     0.000       0       0   0.000   0.000   0.000   0.000  0.98   0.218
     +2.0 %                    12.9       2.5     0.117       0      24   0.000   0.000   0.000   0.000  0.98   0.214

     level                 shift um   scatter     wrong   class  action    clip    band    dark   clamp  conf  in-tol
     -320 um                 -320.0       2.3     1.000       0      24   0.958   0.958   0.000   0.000  0.98   0.000
      0 um (nominal)           -0.2       2.3     0.000       0       0   0.000   0.000   0.000   0.000  0.98   0.218
     +320 um                  320.0       2.3     1.000       0      24   0.958   1.000   0.000   0.000  0.98   0.000

     level                 true end  reported   stn err mean|err|  command span   peak deliv. W
     -320 um                  646.3     322.9    -319.2     320.0   763.8-780.0   0.99    654.2
      0 um (nominal)          638.2     638.6       0.6       2.0   633.8-674.2   0.99    620.8
     +320 um                  629.0     954.2     320.8     320.0   520.0-520.0   0.99    585.7

     KPI                             largest axis / level                           nominal -> level
     depth shift [um]               -387.678 k-grid nonlinearity / 10 %           -0.165 -> -387.842
     depth scatter [um]             +331.972 k-grid nonlinearity / 10 %             2.285 -> 334.257
     wrong-depth fraction             +1.000 calibration bias / -320 um (tied with 7 more)   0.000 -> 1.000
     class changes [windows]         +24.000 noise / 200 % (tied with 1 more)            0.000 -> 24.000
     action changes [windows]        +24.000 k-grid misalignment / -2.0 % (tied with 15 more)  0.000 -> 24.000
     band-edge saturation             +1.000 k-grid nonlinearity / 10 % (tied with 1 more)   0.000 -> 1.000
     mean confidence                  -0.034 k-grid nonlinearity / 10 %               0.977 -> 0.943
     in-tolerance fraction            -0.218 calibration bias / -320 um (tied with 4 more)   0.218 -> 0.000
     peak fraction                    -0.462 k-grid nonlinearity / 10 %               0.987 -> 0.526
```

Six things in those tables are findings and not decoration:

1. **A k-grid misalignment is a depth scale error, and the loop answers it.**
   ±2 % of k-step is ±12.9 µm at this 638 µm keyhole (±1.6 bins), the sign
   follows the error, and the loop — reading a depth that is wrong by 1.6 bins —
   changes its action in **24 of 24** windows and drives the true depth 4.2 µm
   the *other* way (634.0 µm against 638.2 µm at +2 %). The station reports a
   depth it believes and welds a depth nobody asked for. The shift is the depth
   times the error, so the same 2 % is worth twice as much on a twice-as-deep
   keyhole: **a k-grid tolerance is only meaningful next to the depth it was
   taken at**.
2. **A k-grid nonlinearity up to 5 % is invisible to everything except the
   peak.** The depth does not move (−0.2 µm), no class changes, no action
   changes, the in-tolerance fraction is the nominal one — and the peak falls
   from 0.99 to 0.72 of the full return. The **peak fraction is the one KPI that
   sees this error at all**, which is an argument for monitoring the return and
   not only the depth.
3. **Past that, the station does not go dark — it goes wrong.** At 10 %
   nonlinearity the keyhole's smeared peak falls under the workpiece-surface
   return at bin 0 (a zero-depth reflector keeps its peak, having no frequency to
   chirp), the argmax returns bin 0, and 57 % of the A-scans report a wrong depth
   with a peak the station believes: 0.94 mean confidence, 0 % dark, 96 % of the
   windows clipping the law's request. **The dark fraction is not a
   wrong-depth detector**, and the wrong-depth fraction is the KPI that catches
   this one.
4. **Noise is invisible to this station until it competes with the peak.** Up to
   50 % sample noise nothing moves at all — not the shift (−0.1 µm), not the
   scatter (2.3 µm), not one action — because a depth is a whole bin and a
   perturbation smaller than the gap between two bins cannot move the argmax. At
   200 % (the noise twice the keyhole's amplitude) one A-scan in six reports a
   wrong depth, the class changes on 24 of 24 windows and 29 % of the windows
   clip. **The step, not the slope, is the finding**: noise is a precision term
   right up to the point where it is a false-depth term, with almost nothing in
   between.
5. **A calibration bias is the one error the loop cannot see, and it propagates
   furthest.** The report moves by *exactly* the bias (−320.0 and +320.0 µm)
   while the chain's own measurement does not move at all — the separation
   `docs/machine-error.md` defines and a test asserts. Because the law acts on
   the report, the loop then drives the true depth 8–9 µm away from where it was
   and sits at the band's edge on 83–100 % of its windows, asking for 520 W to
   correct an error that is not there. The in-tolerance fraction goes to 0.000
   while the reported depth looks fine. **Of the four errors this is the only one
   that moves the weld rather than the measurement**, and it is the one no
   amount of signal processing can remove.
6. **The depth bin is a resolution, and the 4 µm row is a saturation that hides
   from the controller.** 16 and 32 µm quantise the report to half a bin (4.8 and
   9.2 µm of scatter) without moving the mean, and they *quieten* the loop: the
   command span shrinks from 633.8–674.2 W to 646.3–653.2 W, because a coarser
   bin smooths the spatter the law reacts to. 4 µm cannot image a 639 µm keyhole
   in a 461 µm range: every A-scan clamps, **the setpoint clamps with it**, so
   the law sees no error at all and holds 650.0 W while the report is 178 µm
   wrong and the in-tolerance fraction is 0.000. A finer bin is not a better
   sensor at a fixed transform length — it is a narrower one, and the range it
   loses can cost the depth entirely.

The stacked rows answer the question a station actually asks — *do the errors add
up?* — and the answer is no, in both directions. The plausible stack is its bias
(+80 µm of the +86 µm shift) with the other three errors lost inside it. The
worst stack's clamp (100 % of the A-scans) hands the controller a depth it
trusts, so the bias stops propagating: **the errors do not add, they hide**. A
budget that sums four error terms would have been wrong in both rows.

Cost, measured on this machine and not a benchmark: **66.2 s** for the whole
example, of which 66.1 s is the 30 runs (57 600 A-scans through the mesh FFT, the
feature window and the classifier, plus the plant's own 57 600 advances).
Nothing was tuned to make a row look better: no gain, no threshold and no level
was adjusted after the first complete run.

## 6. The checks the run asserts before it prints anything

Eleven relations, on the runs it just produced; a failing one aborts the run with
the list of failures, so nothing above can be read as a result when one is red.
In short, with the measured figure of this run:

* **the chain reads the depth it was written** — worst `|reported − shown|`
  4.0 µm = 0.50 bins over 1920 A-scans (bound 2 bins);
* **the nominal sensor neither darkens nor misplaces a depth** (0 and 0 of 1920);
* **a k-step scale error is a depth scale error** — the shift follows `z·ε` within
  1.5 bins and takes ε's sign, over 4 levels;
* **a k-grid nonlinearity spends the return and barely moves the depth** — the
  peak fraction falls below the nominal 0.987 at every level, and the shift stays
  inside 1.5 bins up to 5 %;
* **noise widens the depth and does not bias it** — the scatter never falls below
  the nominal 2.3 µm, and the shift stays inside 1 bin up to 50 % noise;
* **a calibration bias moves the report exactly and the chain's own measurement
  not at all** — the reported shift follows the bias within 1.5 bins while
  `measured − shown` stays inside 1.5 bins, over 6 levels;
* **the depth bin quantises the report and trades range for resolution** — every
  reported depth is a whole multiple of its bin, and the 4 µm bin clamps at least
  90 % of the seam (range 461 µm against a 638.6 µm keyhole);
* **the chain answered every A-scan of every run, and the queue kept up** (1920
  A-scans and 24 windows per run, 0 drops);
* **no axis here silences the station** — 0 dark A-scans on every row, which is
  the negative result finding 3 rests on;
* **the station reproduces itself** — the nominal seam run twice, identical
  depths, peaks, classes and actions;
* **the sweep exercises something** — 1920 wrong-depth A-scans on the worst row.

The 10 unit tests cover the pieces on their own, and each one is cheap enough to
run on a handful of A-scans:

1. `the_k_grid_is_derived_from_the_depth_bin` — `dz = π/(n_g Δk N)` closes on
   itself at four bins, and every band is a real interval.
2. `a_k_grid_misalignment_is_a_depth_scale_error` — the peak lands on the nearest
   bin to `z·(1+ε)`, the move follows `z·ε` within 1.5 bins, its sign follows ε,
   and it halves when the depth halves.
3. `a_k_grid_nonlinearity_spends_the_return` — up to 5 % the depth does not move
   while the peak falls monotonically; at 10 % the peak is bin 0's and it is
   still a peak (wrong, not dark).
4. `noise_widens_the_depth_and_does_not_bias_it` — 16 seeds at 636 µm (half a bin
   from 80, where a perturbation *can* move the argmax): the mean does not move,
   the variance grows.
5. `the_noise_is_common_random_numbers` — the same seed reproduces an A-scan bit
   for bit, and doubling the level doubles the deviation from the noise-free scan
   at every k-sample.
6. `a_calibration_bias_moves_the_report_and_nothing_upstream_of_it` — the chain's
   peak is untouched, the report moves by exactly the bias.
7. `the_depth_bin_quantises_the_report_and_trades_range_for_resolution` — half a
   bin of rounding at 8, 16 and 32 µm; 4 µm clamps a 640 µm keyhole to 460 µm and
   says so.
8. `the_dark_rule_sits_between_noise_and_a_full_return` — silence stays under the
   floor, a full return clears it by 100×.
9. `the_law_acts_on_the_reported_depth` — on target the law holds its operating
   point; +160 µm of report is "deeper than target", i.e. less power, by exactly
   20 bins × 0.005.
10. `a_meaningless_sensor_is_refused` — a zero, negative or non-finite knob never
    writes an A-scan.

## 7. Caveats — each one changes a number above

* **The virtual OCT is not a spectrometer.** The k-grid is explicit but its
  nonlinearity is one quadratic term — a real k-linearisation residual is
  measured, not analytic. The source envelope is a Hann window (a real source's is
  roughly Gaussian), and there is no sensitivity roll-off, no dispersion, no plume
  attenuation and no group index beyond air. The k-grid is *derived* from the loop's
  depth bin, which makes its band 818–862 nm against the preset's 820–860 nm class
  figure: a derived choice, not a datasheet band and not a calibration.
* **The surface return at bin 0 is what finding 3 rests on.** Its amplitude
  (`sim::DEFAULT_SURFACE_AMP` = 0.25 of the keyhole) is a model choice — no paper
  in the corpus states how bright the workpiece surface is next to the keyhole
  bottom — so the level at which a nonlinearity hands the peak to bin 0 (between
  5 % and 10 % here) is a property of *this* model. What is not a model choice is
  the mechanism: a zero-depth reflector has no frequency to chirp, so any
  chirp-smearing model will cross that line somewhere.
* **The laser's 24 ms lag bounds what a 7.68 ms seam can show.** The actuator
  moves 27 % of the way to a new command in 24 windows, so the plant's answer to a
  changed action is partial (4–9 µm here) and the true-depth column is a lower
  bound on the propagation, not its limit. The action columns are *not* affected:
  the law answers in the window it reads.
* **The setpoint is the nominal operating point's depth, not the joint's
  acceptance window** (638 µm against a 450–750 µm window), for the reason
  `docs/oct-station-e2e.md` §5 finding 1 gives: a setpoint no controller can hold
  makes every KPI a saturation flag.
* **The class column is pinned, and that is the chain's doing.** `chain::PENE_THRESH`
  is 250 bins of the legacy 5 µm scale (1.25 mm) while this keyhole sits at bin 80
  of the loop's 8 µm axis, so the window's penetration ratio is 0 on every row and
  the verdict rests on the mean and the scatter alone. A scale mismatch between
  the chain's bin-domain thresholds and the loop's depth axis, printed rather than
  tuned away — and the reason the `class chg` column moves only where a level
  changes the *shape* of a window (the 10 % nonlinearity and the 200 % noise rows).
* **`wrong frac` counts a bias as wrong.** The rule is "further than two bins from
  the depth the A-scan was written at", so a systematic 1.6-bin k-grid error puts
  12 % of its A-scans over the line on the rounding tail, and every biased row
  reads 1.000. That is what a station's scrap logic would do with the same report,
  and it is why `shift um` is printed next to it.
* **The dark rule's scale is this bench's, not the error's.** The floor is 1 % of
  the full return of an *aligned, noise-free* A-scan at the same depth bin, so a
  misaligned or noisy sensor is judged against the bench it should have been and
  not against itself. It is `pipeline`'s rule, but its scale is this writer's, so
  it is not comparable with a dark fraction measured on another writer.
* **One seam, one operating point, one stack, one controller.** The P law is the
  loop's; an integral term would answer the same errors differently (it integrates
  a bias, which is worse), and no claim here transfers to the `pi` controller or to
  another joint.
* **`in-tol frac` is low everywhere because of the spatter, not the sensor.** A
  ±60 µm excursion against a 20 µm tolerance puts the nominal run at 0.218 before
  any error is injected, so the column is read as a *change* from 0.218 and never
  as a quality verdict.

## 8. What it is not, and the follow-ups it leaves

* **Not measured, and not a sensor.** No A-scan, no cross-section and no
  experiment is behind any row.
* **Not calibrated, and no hardware validation.** Nothing here is a depth
  calibration, a sensor accuracy or a validation of the chain, the classifier, the
  plant or the law.
* **Not measurement uncertainty.** No row carries a probability, a coverage or a
  distribution, and the scatter column is a model output.
* **No predicted weld penetration**, in either direction. The depths are a model's
  keyhole depths on a synthetic seam.
* **Not a station design.** No cycle time, no throughput, no scrap rate.

Follow-ups, in the order they matter:

1. **Ledger entries for this file's own constants** (`config/sources.json`):
   `WINDOWS`, `GROUP_INDEX`, `CENTRE_WAVELENGTH_NM`, `WRONG_BINS`, `BAND_EDGE_W`
   and `NOISE_SEED` are labelled model choices in the code and on this page, but
   they are not in the ledger, because the task that produced this file was scoped
   to `crates/pipeline/examples/**` and this document. Each needs an `assumption`
   entry, and the arithmetic of the k-grid is in §4.
2. **A longer seam, or a faster chain, so the loop can settle.** 24 windows is
   0.32 of the laser's time constant; the plant's answer to a biased report is
   therefore a lower bound. `docs/oct-station-e2e.md` §8 already names the faster
   chain path as the follow-up that would make a settling study affordable.
3. **A class column that can move.** `chain::PENE_THRESH` is in bins of the legacy
   scale while the loop runs an 8 µm axis; a threshold in µm (or a rescaled
   feature extractor) would let the classifier see the depth this loop actually
   measures, and the `class chg` column would start carrying information.
4. **An integral controller through the same sweep.** A PI term integrates a
   calibration bias; the propagation would be worse and worth printing.
5. **The other four machine errors through the same loop.** `docs/machine-error.md`
   separates eight sources; this page propagates the four that live in the sensor.
   A tracking offset (which *does* blind the station), a defocus, a speed error and
   a power drift belong in the same table, with the same columns.

## 9. Related pages

* `docs/oct-software.md` — the virtual OCT bench in `core` (§1–§9), the
  software-only sensitivity band (§10) this page extends from depth to KPIs, and
  the decision matrix (§11).
* `docs/oct-station-e2e.md` — the station loop this page injects errors into, its
  three controllers and its own KPIs.
* `docs/machine-error.md` — the eight separated machine error sources, and the
  definition of the calibration bias this page propagates.
* `docs/measurement-uncertainty.md` — what a real uncertainty statement needs,
  which is exactly what the scatter column here is not.
* `docs/design-fpga-ai.md` §15 — the control law both loops apply, and why its
  gains are published and uncalibrated.
