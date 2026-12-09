# Validation audit — the 2-D model against a published anchor

> **Status: model-vs-published comparison. Not calibrated.** Nothing on this
> page is a real sensor measurement, none of it was taken by WeldScope, and no
> number here is a predicted weld penetration. The model **does not reproduce**
> the published anchor; the residual below is the finding, and it is reported
> rather than closed.

* Executable: `crates/multiphysics/examples/validate_anchors.rs`
  (`cargo run -p multiphysics --example validate_anchors`)
* Acceptance gate: `python scripts/gates/gate_t41_validation.py`
* Policy: `docs/plan-relax-constraints.md` §"What a published validation may and
  may not say"; design note: `docs/design-fpga-ai.md` §25.1
* Ledger: `config/sources.json` (`sim::Sources` is its only reader)
* Uncertainty boundary: `docs/measurement-uncertainty.md` — the 12 µm axial
  resolution, the 0.11 mm keyhole-mapping error and the unmeasured
  shape-dependent bias are three separate terms, not one uncertainty
* Bayesian uncertainty layer: `docs/bayesian-uncertainty.md` — credible intervals
  over labelled priors, not calibration and not a weld tolerance
* Dependencies: none added — the audit uses `multiphysics` and `sim`, both
  workspace members already, and prints with `std`

## What is compared

| Side | What it is | Where it comes from |
|---|---|---|
| Published | weld **penetration depth** of an Al 1050 450 µm / Ni-plated Cu 300 µm lap joint, **800 W core only, 175 mm/s → 0.68 ± 0.03 mm** | Sokolov et al. 2020, "Applying optical coherence tomography for weld depth monitoring in remote laser welding of automotive battery tab connectors", *J. Laser Appl.* **32**, 1; **doi:10.2351/7.0000336** — carried by the ledger as `joint.alcu.pwc_core_only_mm` (`kind: sourced`, value 0.68 mm) |
| Model | **optical keyhole depth** of `multiphysics::StationModel2D::alcu_tab()` at 800 W, 175 mm/s, after 20 ms of simulated time | `crates/multiphysics`, the reduced-order axisymmetric 2-D model (`multiphysics2d`) |

The two numbers are **not the same quantity**, and the audit says so rather than
hiding it: the paper's number is a cross-section's penetration depth, the
model's is the depth the OCT beam looks down (the boiling isotherm on the axis).
The paper itself measures that gap: its average weld-penetration-depth error
with a single OCT beam on the keyhole bottom is **0.22 mm**
(`joint.alcu.wpd_error_core_mm`, doi:10.2351/7.0000336). That is the size of the
*modality* mismatch — an order of magnitude smaller than the residual below, so
the quantity difference does **not** explain the gap.

## Why a 20 ms run (a model choice, not a weld dwell time)

* Sokolov's weld is a continuous seam; the paper states no dwell time to
  compare against, so none is claimed. 20 ms is **our** choice.
* It is the ledger's own `plant.thermal_tau_s` — 20 ms, a labelled `assumption`
  for the melt pool's thermal time constant — so the run length is one ledger
  number and not a tuning knob.
* The depth is a plateau long before 20 ms. The example prints the history:
  **5 ms → 0.088 mm, 10 ms → 0.088 mm, 20 ms → 0.088 mm**. The keyhole itself
  relaxes on `d_ss / v*` = 88 µm / 1.5 m/s ≈ 59 µs
  (`keyhole.growth_speed_min_m_s`, an `assumption`), so the wait is for the
  thermal field, not for the cavity.
* 20 ms at 175 mm/s is 3.5 mm of seam travel (arithmetic, nothing more), and it
  is the same run length the crate's own tests and `scratch2d` use, so the audit
  and the tests read one model at one operating point.

## The result

The example's output, on the current model (re-run the command to regenerate
it; if the model changes, this page changes with it):

```text
  power   speed   keyhole depth   melt-pool depth   published    residual (model - published)
    800 W   175         0.088 mm           0.318 mm       0.680 mm      -0.592 mm
          the residual is 0.592 mm = 87% of the anchor, 20x the published +/- 0.03 mm
    650 W   175         0.064 mm           0.273 mm       (none)    (no core-only anchor in the ledger)
```

| Quantity | Value | Status |
|---|---|---|
| Published penetration depth, 800 W core only | 0.68 ± 0.03 mm | `sourced`, doi:10.2351/7.0000336 |
| Model keyhole depth (what the OCT sees), 20 ms | 0.088 mm | model output |
| Model melt-pool depth (melting isotherm), 20 ms | 0.318 mm | model output |
| **Residual, model − published** | **−0.592 mm** | computed: 0.088 − 0.680 |
| Residual in units of the published uncertainty | 20 × ±0.03 mm | computed |
| Model keyhole depth vs anchor | 7.7× too shallow | computed |
| Published OCT-vs-penetration error (context) | 0.22 mm | `sourced`, doi:10.2351/7.0000336 |

Three things the table is careful about:

1. **The residual is negative** because the model is shallower than the anchor.
   It is a calibration **gap**, not an accuracy figure and not an error bar: no
   measurement of ours enters it.
2. **Both of the model's depths are short** (keyhole 0.088 mm, melt pool
   0.318 mm), so this is not a melt-pool-versus-keyhole reporting mix-up. The
   model is shallow in the quantity it was asked for and in the wider one.
3. **650 W has no core-only anchor.** In the paper, 650 W appears as the minimum
   that penetrates and next to a 900 W ring (0.78 ± 0.02 mm,
   `joint.alcu.pwc_core_ring_mm`) — a modality this model does not represent. The
   example prints the 650 W prediction and compares it with nothing, rather than
   borrowing the 800 W anchor for it.

## Uncertainty and calibration statement

* **Not calibrated.** No cross-section, no sensor trace and no fit was used to
  make these numbers meet. The residual is the distance between an uncalibrated
  model and a published number, and it is left at that distance on purpose.
* **The published uncertainty is not ours to claim.** ±0.03 mm is Sokolov's
  spread on their penetration-depth measurement. WeldScope has no measurement,
  so it has no measurement uncertainty to report next to it; what it has is the
  residual above.
* **The model's own uncertainty is not quantified.** Its mesh is not converged
  and no mesh study is claimed; `k(T)` is a clamped linear slope and not a
  property table; the recoil term is a ratio of one atmosphere and not a
  vapour-pressure law; the Marangoni term is an inertial stress balance because
  the ledger carries no viscosity. A sensitivity band is now computed
  (`crates/multiphysics/examples/validate_band.rs`), but it is a band of
  **labelled model choices**, not a measurement uncertainty and not a calibration.
* **Nothing here validates, calibrates or verifies** the model, a weld recipe or
  any hardware. Nothing here is a real sensor trace, and none of it is a
  predicted weld penetration.

## Three depth terms, kept apart

Three numbers that used to be quoted next to each other as if they were one
"uncertainty" are three different quantities on three different scales. The
table, the sources and the reasoning live in `docs/measurement-uncertainty.md`;
this page only fixes the boundary:

| Term | Value | What it is | What it is not |
|---|---|---|---|
| OCT axial resolution | **12 µm** | instrument scale (`physics.axial_resolution_um`, vendor-neutral sensor-class reference in `docs/literature.md`) | **12 µm is not process accuracy** |
| keyhole-mapping error | **0.11 mm** | process / placement error, Sokolov et al. 2020, doi:10.2351/7.0000336 (`joint.alcu.wpd_error_ring_mm`) | **0.11 mm is not model uncertainty** |
| shape-dependent bias | **unmeasured** | a labelled, unquantified geometry error | not a number — no value exists for it |

* **12 µm is not process accuracy.** The axial resolution is the smallest depth
  step the OCT instrument separates: a property of the sensor class, not an
  error on a weld depth and not the accuracy of anything on this page. The
  residual above (−0.592 mm) is about 49× larger than it, and the residual is a
  calibration **gap**, not an accuracy figure.
* **0.11 mm is not model uncertainty.** It is Sokolov et al.'s measured average
  weld-penetration-depth error with the ARM laser and keyhole mapping (their
  0.22 mm halved), doi:10.2351/7.0000336. It belongs to their process and their
  beam placement; no model number of ours carries it and no band on this page is
  its width.
* **The shape-dependent bias is unmeasured and labelled.** No paper in the
  corpus states it, the ledger carries no entry for it, and this page gives it
  no value. An unmeasured term is reported as unmeasured, never estimated.

None of the three is a measurement, a calibration or a predicted weld
penetration of ours, and no combination of them is computed anywhere in this
repository. See `docs/measurement-uncertainty.md`.

## Sensitivity band (a diagnostic, not a calibration)

`crates/multiphysics/examples/validate_band.rs` varies the effective
absorptivity of both foils from `0.5x` to `8x` of the ledger's `assumption`
values, at the same 800 W / 175 mm/s / 20 ms operating point. It does **not**
change the default model, fit a parameter, or claim a measurement.

```text
factor   keyhole depth   residual (model - published)
0.50         0.029 mm       -0.651 mm
0.75         0.053 mm       -0.627 mm
1.00         0.088 mm       -0.592 mm
1.25         0.111 mm       -0.569 mm
1.50         0.146 mm       -0.534 mm
2.00         0.193 mm       -0.487 mm
3.00         0.287 mm       -0.393 mm
4.00         0.346 mm       -0.334 mm
8.00         0.416 mm       -0.264 mm
```

The residual band is **−0.651 .. −0.264 mm**, and even at `8x` absorptivity the
model remains **0.264 mm shallow**. That is the diagnostic finding: no
absorptivity factor in this band closes the gap. It is **not calibrated** and it
is **not** a predicted weld penetration.


## Beam-incidence projection (another diagnostic, not a Fresnel law)

`crates/multiphysics/examples/validate_angle.rs` sweeps the modelled incidence
angle `theta` from `0` to `75 deg` at the same 800 W / 175 mm/s / 20 ms operating
point. The model scales delivered power by `cos(theta)`, clamped at zero — a
geometric projection, not Aryan 2026's angle-resolved Fresnel + ray-tracing
solver and not a measured path angle.

```text
theta   cos(theta)   keyhole depth   melt-pool depth   residual (model - published)
  0.0      1.0000        0.088 mm         0.318 mm      -0.592 mm
 30.0      0.8660        0.076 mm         0.292 mm      -0.604 mm
 60.0      0.5000        0.029 mm         0.211 mm      -0.651 mm
 75.0      0.2588        0.000 mm         0.094 mm      -0.680 mm
```

The sweep is a diagnostic of one labelled model choice. It is **not a Fresnel
law, not a calibration and not a measurement uncertainty**, and no number in it
is a predicted weld penetration. At `75 deg` the modelled keyhole is `0.000 mm`,
which is a projection effect, not evidence that a tilted real weld has no
keyhole.

## Roadmap decision

The roadmap's phase 2 posed an either/or: recalibrate the empirical map from
published anchors, or keep the reduced-order model and say plainly that it is
not calibrated. **Decision: keep the reduced-order model; do not fit `d_ss` to
all three Sokolov anchors.** The calibration gap is reported, not closed.

| Number | What it is |
|---|---|
| predicted 0.088 mm | model keyhole depth at 800 W, 175 mm/s, 20 ms (model output) |
| published 0.68 ± 0.03 mm | Sokolov et al. 2020 penetration depth (`joint.alcu.pwc_core_only_mm`, `sourced`, doi:10.2351/7.0000336) |
| residual −0.592 mm | computed: 0.088 − 0.680 (model − published) |
| 7.7× too shallow | computed: 0.68 / 0.088 |

* **Not calibrated.** No fit, no cross-section and no sensor trace was used to
  close the gap; `d_ss` is not fitted to the Sokolov anchors.
* **Not a sensor measurement.** Nothing on this page was measured by WeldScope.
* **No predicted weld penetration.** The model reports optical keyhole depth;
  it predicts no weld penetration.
* **The model remains a comparison, not a validated simulator.** These numbers
  keep their model-level meaning; the residual is the finding.

This decision supersedes the "recalibrate" branch of the roadmap's phase 2. See
`docs/roadmap.md` for the phase-2 pointer.

## Why the gap is this large (stated, not explained away)

The 2-D model has no free parameter that was ever fitted to a cross-section, so
its distance from the anchor is a statement about its labelled assumptions, not
about a fit that went wrong:

* the **effective deposition radius** (40 µm, `EFFECTIVE_DEPOSITION_RADIUS_UM_2D`)
  spreads the absorbed power over a Gaussian footprint, where the 1-D column
  puts every absorbed watt into one depth;
* the **absorptivities** are `assumption` entries (0.10 Al, 0.05 Cu) because the
  corpus prints no absorptivity for either foil; the 2-D model now applies a
  labelled temperature-dependent slope from the Aryan 2026 idea, not a measured
  Fresnel law;
* the **recoil drive** is 0.55 of one atmosphere, an `assumption` with no
  vapour-pressure law behind it;
* the mesh is not converged, and no mesh study backs any of it.

For contrast, the **empirical map** (`PlantConstants::k_um` in
`crates/sim/src/plant.rs`) sits on the anchor by construction — its constant `k` is fixed so that
`d_ss(800 W, 175 mm/s) = 680 µm`. The map therefore agrees with the paper
because it was pinned to it, and that agreement is not evidence either. Two
models, one pinned and one uncalibrated, disagreeing by an order of magnitude on
the same seam, is the honest state of the repository (see
`docs/design-fpga-ai.md` §24.3).

## How to reproduce

```sh
cargo run -p multiphysics --example validate_anchors
python scripts/gates/gate_t41_validation.py
```

The example reads every number of the comparison from the ledger — the anchor,
its unit, its DOI and its evidence text, the travel speed, the joint thicknesses
and the anchor's 800 W operating point (650 W minimum core + the ledger's 150 W
power step) — and fails closed if the anchor entry stops citing
doi:10.2351/7.0000336. The one number the ledger carries only as text, the
anchor's ±0.03 mm, is read from the anchor entry's own `evidence` field and
printed next to it; where that text did not carry it, the example would print
"not stated" instead of inventing a number.

## Ledger entries this page uses

| Key | Value | Kind | DOI |
|---|---|---|---|
| `joint.alcu.pwc_core_only_mm` | 0.68 mm (±0.03 mm in its evidence text) | `sourced` | 10.2351/7.0000336 |
| `joint.alcu.pwc_core_ring_mm` | 0.78 mm (context only: 650 W + 900 W ring) | `sourced` | 10.2351/7.0000336 |
| `joint.alcu.wpd_error_core_mm` | 0.22 mm (context only: OCT vs penetration) | `sourced` | 10.2351/7.0000336 |
| `joint.alcu.wpd_error_ring_mm` | 0.11 mm (context only: Sokolov's keyhole-mapping error, a process/placement error — **not model uncertainty**) | `sourced` | 10.2351/7.0000336 |
| `joint.alcu.core_min_w` | 650 W | `sourced` | 10.2351/7.0000336 |
| `laser.power_step_limit_w` | 150 W (800 W − 650 W) | `derived` | 10.2351/7.0000336 |
| `joint.alcu.speed_mm_s` | 175 mm/s | `sourced` | 10.2351/7.0000336 |
| `joint.alcu.top_um` / `joint.alcu.bottom_um` | 450 µm / 300 µm | `sourced` | 10.2351/7.0000336 |
| `plant.thermal_tau_s` | 20 ms | `assumption` | — |
| `keyhole.growth_speed_min_m_s` | 1.5 m/s | `assumption` | 10.2351/1.5058872 (cited, band not corroborated) |
| `laser.absorptivity_al` / `laser.absorptivity_cu` | 0.10 / 0.05 | `assumption` | — |
| `recoil.pressure_ratio` | 0.55 | `assumption` | — |
