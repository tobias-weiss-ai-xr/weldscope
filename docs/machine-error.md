# Machine error: a simulated welding machine with separated error sources

**Model name:** `machine-error-separated` (constant set v1)
**Code:** `crates/sim/src/machine.rs` (`MachineError`, `WeldingMachine`,
`MachineSample`, `fresnel_absorbance`), exported from `crates/sim/src/lib.rs`
**Gate:** `python scripts/gates/gate_t64_machine_error.py`
**Tests:** 17 unit tests inside `crates/sim/src/machine.rs`
(`cargo test -p sim machine`)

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

## 7. What would falsify the model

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

## 8. Related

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
