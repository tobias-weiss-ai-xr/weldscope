# Machine error: a simulated welding machine with separated error sources

**Model name:** `machine-error-separated` (constant set v1)
**Code:** `crates/sim/src/machine.rs` (`MachineError`, `WeldingMachine`,
`MachineSample`, `fresnel_absorbance`), exported from `crates/sim/src/lib.rs`
**Error budget:** `crates/sim/examples/machine_error.rs` — the printed budget
and how to read it, §7
**Scenario:** `config/scenarios/machine-error.json` — three machine-like error
sources on one synthetic seam, §10
**Gates:** `python scripts/gates/gate_t64_machine_error.py` (the model),
`python scripts/gates/gate_t65_machine_error_budget.py` (the budget example),
`python scripts/gates/gate_t66_machine_scenario.py` (the scenario)
**Tests:** 17 unit tests inside `crates/sim/src/machine.rs`
(`cargo test -p sim machine`), plus the ten relations the budget example
asserts on its own output before it prints anything (§7)

This page documents the model-level **machine** the closed loop welds through:
a laser ([`Actuator`]) and a keyhole ([`KeyholeModel`]) with the machine's
error sources in between, one field per source, so a run can say *which*
imperfection moved a depth instead of reporting one opaque "error".

> **Synthetic. Not calibrated. No hardware.**
> There is no welding machine, no laser, no robot and no sensor behind any
> number on this page. Every error amplitude is a **model choice** a scenario
> file carries and labels: the default is an ideal machine (all sources zero),
> no amplitude was measured, identified or fitted, and the module is
> **not calibrated** against anything. It is **synthetic** by construction, it
> is not a weld recipe, not a process window, not silicon, and it makes
> **no predicted weld penetration**: the depth underneath comes from a
> three-anchor map (`docs/literature.md`, Sokolov et al. 2020,
> doi:10.2351/7.0000336), not from a fit to cross-sections.

## 1. What the module adds

Nothing in the plant or in the actuator changes. `WeldingMachine` *wraps* the
two and inserts the machine between them:

```text
            command_w (W)
                 │
                 v
        ┌─────────────────────┐   band +-20 %, step limit, ledger offset -30 W
        │      Actuator       │   first-order lag, tau = laser.step_response_s
        └──────────┬──────────┘
                   │ lagged delivered power
                   v
        ┌─────────────────────┐   power drift      (+ W, and + W/s over a seam)
        │   MachineError      │   speed error      (fraction of the seam's speed)
        │  (this module)      │   tracking offset  (µm off the keyhole -> gain)
        │                     │   defocus          (µm -> wider reflectors)
        │                     │   spatter          (µm at Hz, a depth excursion)
        └──────────┬──────────┘
                   │ delivered W, true mm/s, optics
                   v
        ┌─────────────────────┐   d_ss = k P^(1/4) (v/v_anchor)^-1, two-time-constant ODE
        │     KeyholeModel    │   A-scan = IFFT(depth-domain reflectors) x gain
        └──────────┬──────────┘
                   │ true depth (µm)
                   v
              calibration bias (+ µm, on the *reported* number only)
                   │
                   v
             MachineSample
```

`advance(command_w)` runs that chain in a fixed order, and the order is the
model:

1. `Actuator::request` — the laser clamps the ask to `base ± 20 %` and to one
   step limit, and remembers whether it did (`MachineSample::saturated`).
2. `Actuator::step` — one plant time step of the first-order lag.
3. The machine's **power drift** and **speed error** are applied to what the
   laser delivers and to how fast the seam really travels.
4. The plant's optics are set: **tracking offset**, **defocus**, **spatter**.
5. `KeyholeModel::advance_with_input` — the keyhole answers the delivered
   power and the true speed.
6. The **calibration bias** is added to the reported depth, and to nothing else.

## 2. The error sources, separated

All seven fields live in `MachineError`, all default to `0.0`, and every one of
them is `assumption`-grade: a scenario input, never a measurement. **This
module adds no ledger entry**, precisely because there is nothing to source: the
ledger (`config/sources.json`) keeps the machine's *physics* constants
(`laser.step_response_s`, `laser.power_offset_w`, `sensor.oct_spot_um`, the
plant map's exponents) and this module keeps the machine's *error state*, which
is whatever a scenario says it is.

| Field | Unit | Acts on | Changes the true depth? | Changes the report? | Kind |
|---|---|---|---|---|---|
| `power_drift_w` | W | delivered power | **yes** (`d ~ P^(1/4)`) | yes, through the depth | `assumption` |
| `power_drift_rate_w_s` | W/s | delivered power, integrated per A-scan | **yes** | yes, through the depth | `assumption` |
| `speed_error_frac` | 1 | true travel speed | **yes** (`d ~ 1/v`) | yes, through the depth | `assumption` |
| `tracking_offset_um` | µm | measurement gain only | **no** | only via the lost return | `assumption` |
| `defocus_um` | µm | reflector width only | **no** | only via the blurred peak | `assumption` |
| `calibration_bias_um` | µm | the reported number only | **no** | **yes**, exactly the bias | `assumption` |
| `spatter_amp_um` / `spatter_freq_hz` | µm, Hz | the depth the A-scan shows | **yes** (zero-mean excursion) | yes, with the depth | `assumption` |

The split is the point. **Laser** errors (power drift) and **stage** errors
(travel speed) enter the seam and therefore move the physics: they belong in an
energy balance. **Optics** errors (tracking, defocus) never touch the weld: they
only change what the OCT chain can see of it. **Measurement** errors
(calibration bias) touch neither: they move the number a report prints and leave
the weld, the A-scan and the true depth alone. Folding those four into one
scalar is what makes an error model unfalsifiable: with them separated, a run
can prove that a tracking offset moved *no* depth, and a report can prove that
its depth error is exactly its calibration bias.

`MachineSample` therefore carries both depths — `true_depth_um` (the
keyhole's) and `measured_depth_um` (the report's) — plus `measurement_gain`
(how much keyhole light came back) and every error field that was in force, so
the error budget of a seam can be printed term by term instead of asserted.

## 3. The runtime optical helper

`fresnel_absorbance(n, k, theta)` computes the Fresnel coupling of a surface
with complex index `n + ik` at the incidence angle `theta`:
`A = 1 - (|r_s|^2 + |r_p|^2)/2`, with the transmitted cosine on the branch that
decays (`Im >= 0`), for a passive surface.

* **A runtime optical model, not ray tracing.** No multiple reflections, no
  keyhole wall, no plume, no angle resampling: one flat interface, evaluated
  where it is called.
* **No optical constants are shipped.** The caller passes `n` and `k` and owns
  their provenance — a handbook figure is a labelled assumption, not a
  measurement of the alloy in this joint. The ledger's `laser.absorptivity_al`
  (0.10) and `laser.absorptivity_cu` (0.05) stay what they are: folded-in
  effective absorptivities, kind `assumption`.
* **`1 - R` is the *coupled* fraction.** For `k > 0` the transmitted wave decays
  inside the metal, so it is absorbed. For `k = 0` it is *transmitted*, not
  absorbed: `fresnel_absorbance(1.0, 0.0, 0.0) == 1.0` is vacuum, which absorbs
  nothing. The helper computes the coupling; the caller decides where it goes.
* **Not calibrated.** At normal incidence the helper reproduces the closed form
  `1 - |(m - 1)/(m + 1)|^2` to machine precision (asserted), and its angular
  shape — rising off normal incidence to a maximum, then falling toward grazing
  where a metal mirrors — is asserted qualitatively. No angle of maximum, no
  absolute absorptance and no alloy is claimed.
* **It is not wired into the machine.** The plant's map is anchored on
  *delivered* power (800 W → 0.68 mm, Sokolov et al. 2020), so multiplying that
  power by a coupling factor would silently break the anchor. The helper exists
  so a scenario can *derive* a coupling factor instead of inventing one.

## 4. The top five incorporatable ideas, and what was taken from each

Five ideas from the welding-simulation and monitoring literature are worth
carrying into a model-level machine. Each is listed with what WeldScope takes,
what it declines, and why.

### 4.1 The LaserbeamFoam / beamWeldFoam physics checklist

**LaserbeamFoam** (OpenFOAM, GPL-3.0, <https://github.com/laserbeamfoam/LaserbeamFoam>)
and **beamWeldFoam** (OpenFOAM, GPL-3.0,
<https://github.com/tomflint22/beamWeldFoam>) are open-source weld-pool solvers:
ray-traced beam absorption, a melt pool with a VOF free surface, phase change
with a latent-heat sink, recoil pressure, spatter and pore mechanisms.

* **Taken:** the *checklist*. A credible machine model has to say, term by term,
  which physics it carries and which it leaves out. Here that is the table in
  §2: absorbed power and phase change live in the plant
  (`docs/plan-multiphysics.md`, `docs/plan-multiphysics2d.md`), while the
  machine itself carries only the *imperfections* — the difference between what
  was commanded and what the physics actually received.
* **Taken:** the habit of naming a term before trusting it. Every field of
  `MachineError` is named, unit-carrying and labelled `assumption`.
* **Declined:** the solvers themselves — no OpenFOAM, no FEniCS, no 3-D VOF free
  surface, no property database, and no code. Not real-time at a 250 kHz A-scan
  rate, and a CFD stack would contradict the dependency policy
  (`docs/plan-relax-constraints.md`).
* **Declined:** any validation claim. Those solvers are built to be compared
  with experiment; WeldScope has no hardware and no cross-sections, so it claims
  no validation at all.

### 4.2 The digital-twin error architecture

A digital twin of a weld cell is usually described as three separable parts: a
process model, a **machine state** that drifts away from nominal, and a
measurement chain that reports the process imperfectly.

* **Taken:** the *architecture*, and nothing else. `WeldingMachine` is exactly
  that separation — plant (`KeyholeModel`), machine error state
  (`MachineError`), measurement path (measurement gain + calibration bias) —
  with one sample type (`MachineSample`) that exposes all three at once. A
  consumer can attribute a depth change to the laser, the stage, the optics or
  the report without re-running anything.
* **Declined:** the claim. The corpus carries **no digital-twin paper** (see
  `docs/literature.md`), so nothing here is sourced to one, and this module is
  not a twin of any existing cell: it has no identified parameters, no
  state estimator, no online update from data and no hardware to twin.
* **Declined:** the word "twin" in the model's own name. The module is called a
  simulated machine, because that is what it is.

### 4.3 Surrogate models

Data-driven surrogates of weld quality are all over the recent literature —
Meng et al. 2026 (doi:10.2351/7.0002164, physics-informed porosity prediction
across materials), Solovev et al. 2026 (doi:10.3390/s26061825, spatter features
with a hybrid CNN-transformer, the ledger's `ml.defect_map`), Aminzadeh et al.
2025 (doi:10.1016/j.optlastec.2025.114545, high-speed imaging plus machine
learning for porosity).

* **Taken:** the *principle* a surrogate forces — an error term must be
  separable and observable, or no model, statistical or physical, can attribute
  anything to it. That is why `MachineError` is seven fields and not one, and
  why each `MachineSample` carries the error fields that were in force.
* **Taken:** the discipline `docs/design-fpga-ai.md` §8.3 already states for the
  FPGA surrogate: a surrogate that is not calibrated against ground truth
  silently misleads, and a surrogate that disagrees with its reference is a bug
  in the surrogate, not a discount on the reference. The same rule is why this
  module claims no accuracy.
* **Declined:** any trained model. There is no training data, no measured
  absorptance, no measured tracking error, and no cross-section to regress
  against — a surrogate fitted to nothing would be an invention with a
  confidence interval attached.
* **Declined:** a surrogate *for* the plant. The plant is already a
  reduced-order model that runs in microseconds; replacing arithmetic with a
  network would add a dependency and remove the ledger's provenance.

### 4.4 Welding-robot tracking error

A robot carrying the optics does not put the spot where the program said it
would. The corpus has the two halves of that: de Graaf 2007
(doi:10.4108/ICST.ROBOCOMM2007.2089) measures a robotic-laser-welding
communication delay of ~0.1 ms with ~0.6 ms of jitter, and Stadter et al. 2019
use pre- and post-process OCT features for seam tracking. Sokolov et al. 2020
(doi:10.2351/7.0000336) give the tolerance that matters here: a measuring error
below 0.15 mm for a "distinct" OCT signal.

* **Taken:** the mechanism, as `tracking_offset_um`. A lateral miss costs light
  and not weld: the return falls as `max(0, 1 - (offset / spot)^2)` on the
  ledger's own spot (`sensor.oct_spot_um` = 34 µm, Dib et al. 2026,
  doi:10.1016/j.jajp.2026.100396), is exactly dark at one spot diameter, and the
  **true depth does not move by a micrometre** — asserted in the tests. That is
  the honest version of a tracking error: the weld is fine, the report is blind.
* **Declined:** the robot's *dynamics*. No path lag at corners, no acceleration
  profile, no encoder error, no communication jitter. The offset is a static
  number a scenario sets; a seam that starts centred and drifts off is a
  sequence of those numbers, not a robot model.
* **Declined:** a number for the offset. Neither de Graaf nor Stadter states a
  spot-position error for a welding robot, so the module ships none: any
  non-zero offset is labelled in the scenario that carries it.

### 4.5 ML absorptance

Angle- and temperature-dependent absorptivity is the frontier of weld-pool
modelling: Aryan et al. 2026 (doi:10.1016/j.jmatprotec.2026.119292) compute
copper absorptivity from Fresnel relations inside a VOF + ray-tracing solver,
and Chetan et al. 2026 (doi:10.2351/7.0002060) couple a level-set free surface
with ray tracing. Machine-learned absorptivity closures are the obvious next
step in that literature.

* **Taken:** the *closed form*, as `fresnel_absorbance` (§3). A caller that
  wants an angle-dependent coupling factor can now derive one from an `(n, k)`
  pair it names, instead of inventing a single folded-in number.
* **Declined:** the ray tracing. A keyhole is a curved, moving, multi-reflection
  cavity; one flat Fresnel interface is not that, and the helper says so.
* **Declined:** the learned closure. A network predicting absorptance would need
  measured absorptance to train on and to be validated against; this repository
  has neither, and a predicted absorptance is exactly the kind of unsourced
  constant the ledger rules exist to prevent.
* **Declined:** any change to the plant's anchor. The map is anchored on
  delivered power, so the helper is deliberately *not* wired into
  `WeldingMachine` (asserted in the tests).

## 5. What this is, in one line each

| It is | It is not |
|---|---|
| A synthetic, model-level machine with separated error sources | A welding machine, a laser, a robot, or a claim about one |
| Seven labelled `assumption` fields a scenario can switch on alone | A calibrated error model, an identified parameter set |
| A wrapper that adds errors to the existing actuator and plant | A new plant, a new map, a new depth |
| A runtime Fresnel calculation with caller-supplied `n`, `k` | Ray tracing, a measured optical constant, a predicted absorptance |
| A way to attribute a depth change to one term | A predicted weld penetration, a process window, a validation |
| A printed error budget, one line per source, checked before it is printed (§7) | A measured machine accuracy, an uncertainty budget of a real cell |

## 6. How it is checked

Seventeen unit tests live with the model (`cargo test -p sim machine`):

| Test | What it pins down |
|---|---|
| `an_ideal_machine_is_the_bare_actuator_and_plant` | every error field zero, gain 1, no reported error, not saturated |
| `the_machine_is_the_actuator_and_the_plant_in_sequence` | a bare actuator + plant reproduces the machine's power and depth: the machine wraps, it does not replace |
| `power_drift_changes_the_delivered_power_and_the_depth` | ±100 W moves the delivered power exactly and the depth by the quarter-power map, in the right direction |
| `a_drifting_laser_keeps_drifting` | the drift rate integrates over the seam |
| `a_speed_error_changes_the_travel_speed_and_the_depth` | ±10 % speed moves the depth and leaves the delivered power alone |
| `a_tracking_offset_costs_the_measurement_not_the_weld` | gain 1 / 0.75 / 0 at 0, half and one spot diameter; true and reported depth unchanged |
| `a_defocused_spot_broadens_the_reflectors_only` | defocus changes the A-scan's width and nothing else |
| `a_calibration_bias_shifts_the_measured_depth_and_nothing_else` | ±25 µm moves the report exactly, and no physical quantity at all |
| `spatter_moves_the_true_depth_and_the_report_with_it` | a zero-mean excursion widens the depth trace and leaves the mean |
| `a_request_outside_the_band_is_clipped_and_reported` | saturation is reported, never silent; a non-finite request is refused |
| `machine_errors_stay_finite` | every source on at silly amplitudes over 2 000 A-scans: no NaN, no negative power, no standing seam, depth in range |
| `an_impossible_error_set_is_refused` | each impossible field panics **naming itself**, and no machine is built |
| `the_machine_needs_a_length_scale` | the plant's own precondition survives the wrapper |
| `fresnel_normal_incidence_is_the_closed_form` | `1 - \|(m-1)/(m+1)\|^2` to 1e-12; vacuum couples everything, glass 96 % |
| `fresnel_absorbance_peaks_before_grazing_for_a_metal` | bounded in [0, 1] everywhere, rising to a maximum then falling toward grazing, Brewster for a dielectric |
| `fresnel_absorbance_refuses_a_non_physical_input` | non-finite or non-passive `(n, k, theta)` is refused, not clipped |
| `the_optical_helper_is_not_wired_into_the_machine` | the machine carries no absorptivity field: a delivered watt stays a delivered watt |

The four tests the task names are all there: power drift (delivered power and
depth), tracking offset (measurement gain), calibration bias (measured depth),
and finiteness of the error fields.

The budget example of §7 adds ten more, asserted on the numbers it is about to
print (`cargo run -q -p sim --example machine_error`): the report error is
exactly the calibration bias, alone and with every source on; a tracking offset
and a defocus move no depth; a speed error moves no power; a positive power
drift delivers more and digs deeper; spatter widens the depth and leaves its
mean; an ideal machine delivers the operating point plus the laser's own
offset; and nothing clips at the operating point.

The scenario of §9 adds the third check, and it is the weakest of the three
on purpose: `python scripts/gates/gate_t66_machine_scenario.py` asserts that
`config/scenarios/machine-error.json` exists, carries the three kinds and
labels its amplitudes, and that the pipeline's `e2e` run **accepts** the file
and reports a seam. It proves the scenario is well formed and runnable — not
that its amplitudes are right, which nothing can prove without a machine.

## 7. The error budget: run it and read it

**Example:** `crates/sim/examples/machine_error.rs`
**Gate:** `python scripts/gates/gate_t65_machine_error_budget.py`
**Run:** `cargo run -q -p sim --example machine_error` (about a minute, debug
build; deterministic — the recipe's seed fixes the A-scan noise, and no depth
below depends on it)

§2 separates the error sources; this section is that separation turned into
arithmetic you can read. The example loads
`config/presets/scenarios/battery-tab.json`, resolves every constant from
`config/sources.json` through `sim::Sources`, builds a reactive `KeyholeModel`,
an `Actuator` at the ledger's 650 W operating point
(`joint.alcu.core_min_w`) and a `WeldingMachine` at the ledger's 175 mm/s
(`joint.alcu.speed_mm_s`), applies one labelled `MachineError` — power drift,
speed error, tracking offset, defocus, calibration bias and spatter — and runs
2 500 A-scans (10 ms of seam), reading each run after the first 500 A-scans so
the keyhole's own time constant is not mistaken for an error term.

It builds the budget the only way a budget can be built honestly:

1. **One source at a time.** Every error field is switched on alone, against
   the same seam with every field off. A line is therefore one term's doing and
   nothing else's.
2. **Then all of them together**, because the interesting statement about a
   budget is not its lines but whether they add up.
3. **Checked before it is printed.** Ten relations the separation promises are
   asserted on the numbers first (the report error is exactly the calibration
   bias; a tracking offset moves no depth; a speed error moves no power; the
   ideal machine delivers the operating point plus the laser's own offset;
   nothing clips), so a change to the model that breaks one of them fails the
   example instead of printing a plausible table.

Output, verbatim (the example prints ASCII `um` for µm so its output survives
any console code page):

```text
WeldScope machine error budget - SYNTHETIC
  recipe    : config/presets/scenarios/battery-tab.json
             250000 A-scans/s, 2.0 um per depth bin, 2500 A-scans = 10.0 ms of seam
             read after the first 500 A-scans (2.0 ms), averaged over 2000
  ledger    : joint.alcu.core_min_w = 650 W, joint.alcu.speed_mm_s = 175 mm/s, laser.power_offset_w = -30 W
  joint     : Al 450 um on Ni-plated Cu 300 um (750 um total)
  optics    : sensor.oct_spot_um = 34 um, 1024-sample spectra
  scope     : error budget of a model - synthetic, not calibrated, no hardware.

1. The chain, every error source off (an ideal machine)
   command 650 W -> Actuator band 520-780 W, step limit 130 W, lag 24 ms
   delivered = lagged command + the laser's own -30 W offset + the machine's power drift, never negative
   true depth     = the keyhole's answer to the delivered power and the true speed
   measured depth = true depth + the calibration bias, and nothing else

   cross-check: a bare Actuator + reactive KeyholeModel reproduce the ideal machine
               max |delivered W| deviation = 0.0e0, max |true depth| deviation = 0.0e0 um
   saturation probe (a fresh machine, every error source off):
   A-scan  requested W   command W  delivered W  saturated
        0          650       650.0        620.0      false
        1          900       780.0        620.0       true
        2          900       780.0        620.0       true
        3          650       650.0        620.0      false
   the clamp is immediate, the answer is not: asked for the band's 780 W ceiling, a bare Actuator delivers 702.2 W after one tau (24 ms) and 750.0 W after ten. One tau is 6000 A-scans at this recipe's rate, so a four-A-scan probe shows the clamp and none of the lag; the budget below holds the command, so the lag is settled in every run.

2. The error inputs - every one a labelled model choice, none measured
   (kind: assumption. No amplitude below was measured, identified or fitted,
    and this budget is not calibrated against any machine.)
   power drift                  +60.0 W   delivered power     -> moves the true depth
   power drift rate         +1500.0 W/s   delivered power     -> moves the true depth
   speed error              +0.050 frac   true travel speed   -> moves the true depth
   tracking offset              20.0 um   measurement gain    -> costs light, not weld (gain 0.654 of the 34 um spot)
   defocus                      20.0 um   reflector width     -> widens the peak, no depth
   calibration bias            +25.0 um   the reported number -> moves the report only
   spatter            30.0 um at 500 Hz   the depth an A-scan shows -> a zero-mean excursion

3. The budget: each source alone, then all of them together
   term          input                    delivered W speed mm/s    true um measured um   gain spread um  sat
   ideal         all sources off               620.0     175.0      638.0       638.0  1.000      0.0    0
   power drift   +60 W, +1500 W/s              689.0     175.0      654.9       654.9  1.000      2.9    0
   speed error   +5 %                          620.0     183.8      607.6       607.6  1.000      0.0    0
   tracking      20 um off the keyhole         620.0     175.0      638.0       638.0  0.654      0.0    0
   defocus       20 um focal offset            620.0     175.0      638.0       638.0  1.000      0.0    0
   calibration   +25 um bias                   620.0     175.0      638.0       663.0  1.000      0.0    0
   spatter       30 um at 500 Hz               620.0     175.0      638.0       638.0  1.000     59.4    0
   all on        every source above, together      689.0     183.8      623.7       648.7  0.654     60.6    0

   against the ideal machine (620.0 W delivered, 638.0 um true, 638.0 um reported):
   term                  dW    d true um     d meas um report err um    gain
   power drift      +69.0 W     +16.9 um      +16.9 um       +0.0 um   1.000
   speed error       +0.0 W     -30.4 um      -30.4 um       +0.0 um   1.000
   tracking          +0.0 W      +0.0 um       +0.0 um       +0.0 um   0.654
   defocus           +0.0 W      +0.0 um       +0.0 um       +0.0 um   1.000
   calibration       +0.0 W      +0.0 um      +25.0 um      +25.0 um   1.000
   spatter           +0.0 W      +0.0 um       +0.0 um       +0.0 um   1.000
   sum of terms                 -13.5 um      +11.5 um      +25.0 um       -
   all on           +69.0 W     -14.3 um      +10.7 um      +25.0 um   0.654

   checked: 10 relations asserted on the lines above - the separation promises them, and a model change that breaks one fails this example instead of printing a plausible table.

4. Reading
   * Power drift and speed error are the only terms that move the weld: a mean +69 W delivered (the +60 W drift plus its rate integrated over the read window) moves the true depth +16.9 um, and +5 % speed moves it -30.4 um. Both move the reported depth with them and neither leaves a report error (their report errors are +0.0 and +0.0 um).
   * The tracking offset moves nothing but the light: the true depth is unchanged to 0.0e0 um while the measurement gain falls from 1.000 to 0.654. A report that reads a dark A-scan as a depth is reading noise, which is why the gain travels with every sample.
   * Defocus widens the reflectors and touches no depth at all: true depth unchanged to 0.0e0 um, gain 1.000, report error +0.0 um.
   * The calibration bias is the whole of the report error and nothing but the report error: measured depth +25.0 um, true depth unchanged to 0.0e0 um, report error +25.0 um for a +25 um bias.
   * Spatter widens the true depth (spread 59.4 um against 0.0 um ideal) and leaves its mean where it was (+0.0 um) with the report error at +0.0 um: it is a zero-mean excursion of the depth the A-scan shows, not a bias.
   * The budget is not additive. Summed term by term the true depth moves -13.5 um; all at once it moves -14.3 um. The depth map is a quarter power of the delivered power and inversely proportional to the speed, so a power drift and a speed error do not simply add, and no single scalar 'error' can stand in for the terms.
   * Saturation: 0 of 2500 A-scans clipped in every budget run, because every run asks for the operating point, which sits inside the laser's band. The probe in section 1 asks the same machine for 900 W: clipped to the band's 780 W ceiling and flagged, never silent. Saturation is the laser's clamp, not a machine error.

5. Status
   synthetic   : no machine, no laser, no robot and no sensor behind any number;
                every amplitude above is a labelled model choice (assumption).
   not calibrated: nothing here was fitted to a real cell or to a cross-section,
                and no measured machine accuracy is claimed or implied.
   no predicted weld penetration: the depth is the model's own, from a
                three-anchor map; no line above is a weld recipe or a process window.

   An error budget is a statement about which term moved which number in this model.
   Replace any amplitude with a measured one and the line it belongs to becomes a
   statement about a machine; until then it is a statement about the model.
```

### The reading

| Line | What moved | What did not | Why |
|---|---|---|---|
| power drift (`+60 W`, `+1500 W/s`) | delivered power `+69 W` (the drift plus its rate over the read window), true depth `+16.9 µm` | report error (`+0.0 µm`) | the drift enters the seam, so it moves the physics: `d ~ P^(1/4)`, which is why 69 W buys only 17 µm |
| speed error (`+5 %`) | true speed `183.8 mm/s`, true depth `-30.4 µm` | delivered power, report error | energy per millimetre falls: `d ~ 1/v` |
| tracking (`20 µm` off the keyhole) | measurement gain `1.000 → 0.654` | true depth, reported depth | a lateral miss costs light and not weld; the return falls as `max(0, 1 - (offset/spot)^2)` on the ledger's 34 µm spot |
| defocus (`20 µm`) | the width of every depth reflector | true depth, gain, report error | a blurred peak is still a peak at the same depth |
| calibration bias (`+25 µm`) | measured depth `+25.0 µm` | true depth, power, speed, gain | it is added to the reported number after the physics, and to nothing else |
| spatter (`30 µm` at `500 Hz`) | spread of the true depth `0.0 → 59.4 µm` | the mean of the depth, the report error | a zero-mean excursion: variability, not bias |
| all on | everything above at once | the report error, which is still exactly `+25 µm` | no error source adds report error but the one that is defined on the report |

Three statements are worth keeping:

* **The budget is not additive.** Summed term by term the true depth moves
  `-13.5 µm`; all at once it moves `-14.3 µm`. The depth map is a quarter power
  of the delivered power and inversely proportional to the speed, so a power
  drift and a speed error do not simply add. That is the argument against a
  single scalar "error": it would have to be re-measured for every combination
  of terms.
* **Saturation is not a machine error.** Every budget run clips 0 of 2 500
  A-scans, because every run asks for the operating point and the operating
  point is inside the laser's band. The probe in section 1 of the output asks the
  same machine for 900 W: clipped to the band's 780 W ceiling and flagged, never
  silent. The clamp is immediate; the *answer* is not — one laser time constant
  is 6 000 A-scans at this recipe's rate, which is why the four-A-scan probe
  shows the clamp and none of the lag, and why the budget holds the command
  instead of stepping it.
* **The two depths are the whole point.** `true_depth_um` is the keyhole's,
  `measured_depth_um` is the report's, and their difference is the calibration
  bias and nothing else. A run can therefore prove that a tracking offset moved
  no depth, and a report can prove that its depth error is exactly its
  calibration bias.

### What this budget does not say

* **It is not a measured machine accuracy.** No amplitude in it was measured,
  identified or fitted: each is a round, labelled model choice (`assumption`
  grade) that the example carries in a constant and names in its output. The
  numbers say what the *model* does with those amplitudes, not what any cell
  does.
* **It is not calibrated.** Nothing here is compared with a cross-section, a
  measured A-scan or a real machine, and there is no uncertainty attached to any
  line: an error budget of a model is a decomposition, not a validation.
* **It is not a predicted weld penetration.** Every depth is the model's own,
  from the three-anchor map of §1; the deltas are relative statements between
  two runs of the same model.
* **It is not a scenario or a recipe.** The amplitudes live in the example so
  they cannot be mistaken for a preset; a scenario that wants a machine error
  states its own and labels it — which is what
  `config/scenarios/machine-error.json` does, in §10.

## 8. What would falsify the model

* **A measured machine.** Any measured power drift, spot offset, focal error or
  calibration bias would replace the corresponding `assumption` with a sourced
  figure — and would immediately show whether the model's *shape* (a constant
  offset, a linear drift, a parabolic overlap) survives contact with data.
* **A measured absorptance versus angle** for the alloy in this joint, which
  would either confirm the Fresnel shape or replace the helper with a sourced
  curve.
* **A measured tracking-error spectrum.** If a real robot's lateral error is
  dominated by dynamics rather than by a static offset, the static field is the
  wrong model and should become a time series.

Until one of those exists, the honest statement is the one at the top of the
page: **synthetic, not calibrated, no hardware, and no predicted weld
penetration.**

## 9. The scenario: three machine-like disturbances on one seam

**File:** `config/scenarios/machine-error.json`
**Gate:** `python scripts/gates/gate_t66_machine_scenario.py`
**Run:** `cargo run -q -p pipeline --bin e2e -- --scenario machine-error --controller p --report`

§2 separates the sources and §7 turns them into a printed budget. This section
is the same three sources as a **seam the closed loop actually runs**: one
36 ms weld of the Al-Cu battery tab (Sokolov et al. 2020,
doi:10.2351/7.0000336 — Al 1050 450 µm on Ni-plated Cu 300 µm at 175 mm/s, so
6.3 mm of seam), staggered 6 ms apart so that each one can be read on its own
stretch of seam before the next one lands.

| `at_s` | `kind` | `amount` | What it touches | Where it is applied |
|---|---|---|---|---|
| 0.006 s | `spatter` | `amp_um` 60, `freq_hz` 1200 | the depth the A-scan shows (a zero-mean excursion) | `KeyholeModel::set_spatter` |
| 0.012 s | `power_drift` | `-30.0` (a number in W) | delivered power, and through `d ~ P^(1/4)` the true depth | `Actuator::set_offset_w` |
| 0.018 s | `beam_offset` | `20.0` (a number in µm) | the measurement gain only — never the weld | `KeyholeModel::set_beam_offset_um` |

The amounts are deliberately the three shapes the scenario format carries: an
object with `amp_um` + `freq_hz` for the scheduled excursion, and a bare number
for each scalar disturbance, which is what the `power_drift` and `beam_offset`
kinds are (`crates/pipeline/src/scenario.rs`). A fourth source — the machine's
calibration bias — is not in the file, and cannot be: no scenario `kind` maps
onto it (see the end of this section), and it moves only the reported number,
which a verdict on the depth could not tell from a depth error anyway.

> **Model choices, not measured, synthetic.** Every amplitude above is a
> **model choice**: no machine, laser, robot or sensor was measured to get it,
> none of the three was identified or fitted, and the seam is **synthetic**.
> The 60 µm / 1.2 kHz excursion is the ledger's `spatter.excursion_amp_um` and
> `spatter.osc_freq_hz` (both `kind: assumption`): Will, Jeron, Hoelbling et al.
> 2022 (doi:10.3390/mi13111937) couple spatter to melt-pool *fluctuation*, which
> is the mechanism modelled, and state no amplitude and no frequency for a
> keyhole-depth excursion. The -30 W drift is the magnitude of the ledger's
> `laser.power_offset_w` (Schmoeller et al. 2022, doi:10.3390/pr10071422 —
> outside the embedded corpus snapshot, so a labelled assumption). The 20 µm
> offset is chosen **below one spot diameter** (`sensor.oct_spot_um` = 34 µm,
> Dib et al. 2026, doi:10.1016/j.jajp.2026.100396) so the loop is degraded
> rather than blinded: the overlap law `max(0, 1 - (offset / spot)^2)` is a
> model choice, not a measured reflectivity-versus-offset curve, and it leaves
> about 65 % of the keyhole return at 20 µm. One *full* spot is the separate
> `beam-offset` scenario, and that is the one that goes dark.

### What the run shows, and what it does not

The open loop is the honest trace to read, because it does not trim:

| Stretch of seam | Command → delivered | True depth | Mean \|measured − true\| |
|---|---|---|---|
| 0–6 ms (nothing yet) | 650 → 620 W | flat at 638 µm | 2.0 µm |
| 6–12 ms (spatter on) | 650 → 620 W | 596 … 684 µm, mean 636 µm | 2.6 µm |
| 12–18 ms (drift added) | 650 → 592 W | 574 … 678 µm, mean 629 µm | 2.0 µm |
| 18–36 ms (offset added) | 650 → 590 W | 576 … 686 µm, mean 631 µm | 2.1 µm |

* **The drift moves the weld.** The delivered power loses 30 W (620 → 592 W, on
  top of the actuator's own -30 W offset) and the mean true depth falls by about
  7 µm — a quarter-power law's worth, which is all a 5 % power step can buy.
* **The spatter moves the depth the A-scan shows**, by ±60 µm about a mean that
  barely moves: a zero-mean excursion, exactly as §2 separates it.
* **The offset does not move the weld.** The true depth keeps wobbling on the
  same excursion after 18 ms, and the reading still follows it within ~2 µm:
  `dark_frac` is 0.0 for every controller, because 20 µm costs 35 % of the
  return and not the peak. What the offset would cost at one spot diameter is
  documented by `config/scenarios/beam-offset.json`, not asserted here.
* **The controllers differ, and only relatively.** Mean absolute error on the
  seam is 36.2 µm open, 27.3 µm with the P controller and 27.1 µm with PI; the P
  controller saturates for half its windows and PI for 95 % of them, because the
  loop has been at the floor of its ±20 % band since about 3 ms — long before
  the drift lands — and the drift is one more reason it cannot go lower.
  `in_tolerance_frac` is 1.0 and the verdict is `pass` for all three, with
  `peak_temp_c` 63.2 °C against the scenario's 65 °C limit. Those are
  **relative statements between controllers on a synthetic seam** — not a
  machine accuracy, not a validation, and no predicted penetration.

One thing the run does **not** do: it does not route the seam through
`WeldingMachine`. The pipeline's closed loop drives the same `Actuator` and the
same `KeyholeModel` through its own chain (`apply_disturbance` in
`crates/pipeline/src/closed_loop.rs`), so this file is the *scenario-file
counterpart* of the three separated sources — same fields, same units, same
separation — while the machine wrapper itself is exercised by the error-budget
example of §7. A scenario file therefore cannot switch on a speed error or a
calibration bias: those two live in `MachineError`, and no scenario kind maps
onto them yet.

## 10. Related

* `config/scenarios/machine-error.json` — the seam of §9: the same three
  sources, staggered on one 36 ms weld, every amplitude labelled.
* `config/scenarios/beam-offset.json`, `config/scenarios/spatter.json`,
  `config/scenarios/power-drift.json` — the same three sources one at a
  time, each on its own seam, which is what §9 puts on one weld.
* `docs/literature.md` — every DOI quoted here, and the ledger's `kind` for
  every constant.
* `docs/plan-multiphysics.md`, `docs/plan-multiphysics2d.md` — the physics the
  machine's errors act on.
* `docs/calibration.md` — why a calibration bias is a measurement error and not
  a process error.
* `docs/measurement-uncertainty.md` — the uncertainty split the calibration bias
  belongs to.
* `docs/transport.md` — the same "model, not measurement" discipline applied to
  the depth link.
