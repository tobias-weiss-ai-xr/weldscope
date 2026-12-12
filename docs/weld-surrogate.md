# Reduced-order weld surrogate for the OCT e2e loop

**Example:** `crates/pipeline/examples/weld_surrogate.rs` —
`cargo run -q -p pipeline --example weld_surrogate` (add `-- --json` for the
same table as JSON)
**Plant behind it:** `multiphysics::StationModel` (the 1-D column) for the table,
`multiphysics::StationModel2D` and `sim`'s empirical map for the cross-check
**Gate:** `python scripts/gates/gate_t74_weld_surrogate.py`
**State:** synthetic and reduced-order, not calibrated, no full CFD run, no
predicted weld penetration.
**Dependencies added:** none — no crate, no solver, no data set, no training
step, nothing in `config/sources.json`.

> **Synthetic, reduced-order, not calibrated, no full CFD run, no predicted
> weld penetration.** The surrogate is a parameter sweep of a reduced-order
> model, sampled from that model and interpolated. It is **not full CFD** and it
> was **not trained on LaserbeamFoam data** — there is no CFD data in this
> repository, no case file, no mesh, no solver field and no extracted depth, so
> there is nothing to train on and nothing was trained. No constant was adjusted
> to make a row agree with a cross-section, a published figure or another model,
> so the table is **not calibrated**, and no number in it is a **predicted weld
> penetration**: every depth below is the keyhole depth this model's energy
> balance produces, in micrometres, labelled as the model's own.

## 1. Why a surrogate, and what the word means here

The OCT e2e loop needs one keyhole depth per A-scan. At the reference preset's
250 kHz that is one answer every 4 µs — and the thing that would actually know
the answer, a full welding simulation, costs minutes to days of wall time per
operating point (`docs/full-weld-reference.md`). Between those two numbers there
is no compromise to be had, only a stand-in:

```text
   full welding simulation            the reference. NOT RUN, and no case exists
   (LaserbeamFoam / beamWeldFoam)     (config/reference/ holds a schema only)
              |
              v
   reduced-order plant                multiphysics::StationModel: a 1-D thermal
   the model this repo does have      column, a melt front with its latent-heat
                                      sink, a boiling-isotherm keyhole. ~1 ms of
                                      wall time per simulated ms: about real time,
                                      so 160 operating points cost ~6 s, and it
                                      cannot be run per A-scan.
              |
              |  parameter sweep      8 powers x 5 speeds x 4 stacks = 160 cold
              v                      runs, 40 ms of simulated time each
   SURROGATE TABLE                    keyhole depth (um) and t90 (ms) per
                                      operating point, trilinear between them
              |
              v
   one query                          eight corners of arithmetic: nanoseconds,
                                      no allocation, no plant call
```

So "surrogate" here means exactly one thing: **the reduced-order plant's own
answers, tabulated once and interpolated forever after.** Nothing is fitted and
nothing is trained. The table is a sweep, the interpolation is arithmetic, and
the only error the surrogate adds on top of the plant is the interpolation error
— which §5 measures instead of assuming.

Two neighbours are worth distinguishing, because both are called "surrogate"
elsewhere in this repository:

* `docs/machine-error.md` §4.3 **declines** "a surrogate *for* the plant",
  meaning a trained model replacing the plant's arithmetic: no training data
  exists, and a network would add a dependency and remove the ledger's
  provenance. This table is not that. The plant stays, its constants stay
  `sourced` / `derived` / `assumption` in `config/sources.json`, and every entry
  of the table is the plant's own output — the provenance is unchanged, and what
  is added is a measured interpolation error.
* `docs/design-fpga-ai.md` §8.3 states the rule for the FPGA area surrogate: a
  surrogate that is not calibrated against ground truth silently misleads, and a
  surrogate that disagrees with its reference is a bug in the surrogate, not a
  discount on the reference. The same rule is why this table prints its limits
  (§5) and claims no accuracy.

## 2. Architecture

Four pieces, in the order the data flows:

| Piece | Where | What it does |
|---|---|---|
| plant | `multiphysics::StationModel` over `StationConfig::lap(Al, Cu, sources)` | one cold run per operating point: 40 ms of simulated time at a 100 µs control step, each step marched in 25 µs implicit sub-steps |
| sweep | `Surrogate::build()` in the example | walks the 8 x 5 x 4 grid, records the settled keyhole depth, `t90`, the melt-pool depth, the peak temperature and the blow-through flag per point |
| table | `Surrogate` (row-major over power, speed, stack) | 160 `GridPoint`s, and `query(power_w, speed_mm_s, stack_um)` |
| query | `Surrogate::query` | trilinear interpolation over the eight corners of the cell the query falls in, plus three flags |

The query's return type is the contract an e2e loop would program against:

| Field | Meaning |
|---|---|
| `depth_um` | the interpolated **optical keyhole** depth: the boiling isotherm the A-scan would show, never the melt-pool depth |
| `t90_ms` | the interpolated time from laser-on to 90 % of the settled depth, or `None` when a corner that contributes has no keyhole to time |
| `clamped` | the query fell outside the swept box and was answered at its edge — the surrogate never extrapolates |
| `touches_blow_through` | a corner that contributes is a blow-through clamp, so the number mixes a clamp in and is not a depth |
| `touches_no_keyhole` | a corner that contributes is conduction mode, so the number straddles the keyhole's onset |

A corner of weight zero contributes nothing — neither its number nor its flags —
which is what makes a query on a grid node answer with that node exactly. The
example's test module asserts that, the clamping, the two flags, the monotonicity
of the table in power and speed, and the interpolation error's bounds
(`cargo test -p pipeline --example weld_surrogate`, 9 tests).

**Not wired into the loop yet.** `pipeline::run_closed_loop` still chooses
between its three plants (`PlantKind::Map`, `Physical`, `Physical2D`); the table
is delivered as an example with its own API, and giving the loop a
`PlantKind::Surrogate` that answers from the table is a follow-up in
`crates/pipeline/src/plant.rs`, not something this change claims.

## 3. Inputs

Three axes, and every value on them is either a ledger entry or a labelled sweep
point. **None of them is a weld recipe.**

| Axis | Values | Where the anchor values come from |
|---|---|---|
| `power_w` | 200 / 300 / 400 / 500 / 650 / 800 / 1000 / 1200 W | 650 W is `joint.alcu.core_min_w`, 800 W is `core_min_w + laser.power_step_limit_w`, 1200 W a sweep point above both; the ledger labels all three `assumption` (doi:10.2351/7.0000336) |
| `speed_mm_s` | 50 / 100 / 175 / 250 / 350 mm/s | 175 is `joint.alcu.speed_mm_s` (`assumption`, same DOI); the rest bracket it, and the slow end is where the keyhole outruns the joint |
| `stack_um` | 500 / 750 / 1000 / 1400 µm total | 750 is `joint.alcu.top_um + joint.alcu.bottom_um` (450 + 300, `sourced`); the other three are the sweep asking how a thinner or a thicker joint behaves |

The stack axis carries the anchor joint's Al:Cu ratio of 60:40 fixed, so the
sweep has **one** thickness axis. That is geometry and nothing else: the ledger
holds thermal constants for the Al/Cu pair and for no other partner
(`material.al.*`, `material.cu.*`, all `assumption`), so a different stack here
is a thinner or thicker Al/Cu joint and never a different material.

Fixed model choices of the sweep, all labelled as choices and none of them a
station dimension:

| Choice | Value | Why |
|---|---|---|
| `SETTLE_S` | 40 ms | the field's own refresh is `L_adv / v` = 320 µm / 175 mm/s ≈ 1.8 ms, so 40 ms is more than twenty time constants: a row carries a settled depth and not a transient of the switch-on |
| `STEP_S` | 100 µs | finer than that refresh time, coarse enough for 160 runs to stay cheap; it sets the resolution of the `t90` column |
| `T90_FRACTION` | 0.9 | "90 % of the way there" is a definition, stated so two readers agree on what `t90` is |
| `NO_KEYHOLE_UM` | 1 µm | below this the model reports conduction mode: the field never reached aluminium's boiling point, so there is no cavity for the OCT beam to look down |
| `TWO_D_SETTLE_S` | 20 ms | the 2-D cross-check's window; its keyhole depth is flat by 10 ms |

## 4. Outputs

Per operating point the table carries:

* **`keyhole_depth_um`** — the optical keyhole: the boiling isotherm on the beam
  axis, clamped to the stack's thickness. This is the quantity an OCT beam looks
  down; the melt-pool depth is a different isotherm and is never reported as the
  keyhole.
* **`t90_ms`** — the time from laser-on (cold) to 90 % of that settled depth, or
  nothing where there is no keyhole. At the reference preset's 250 kHz
  (4 µs per A-scan, a sensor-class figure of
  `config/presets/coaxial-oct-250khz.json`, not a measurement) the table's
  1.6–18.3 ms is 400–4575 A-scans: the plant's memory, which is what a
  controller's integral term actually fights.
* **`melt_pool_depth_um`** and **`peak_temperature_c`** — printed for
  orientation and carried in the JSON. The peak temperature is clamped by the
  model at the local boiling point.
* **`blow_through`** — the boiling isotherm reached the back face, so the row's
  number is the stack's thickness and a clamp, not a depth.

The human-readable table prints one depth matrix and one `t90` matrix per stack.
An excerpt, exactly as this machine printed it (the model's own numbers, not
measurements):

```text
stack 750 um (Al 450 / Cu 300)
  keyhole depth um:
    P W / v       50      100      175      250      350  mm/s
     200 W     295.9     96.7     43.9        -        -
     400 W     454.1    319.3    155.3    102.5     73.2
     800 W      750 B    454.1    383.8    278.3    196.3
    1200 W      750 B     750 B    454.1    407.2    319.3
  t90 ms (laser-on to 90% of the settled depth):
     200 W      10.80     8.50     7.10        -        -
     800 W       3.80     3.20     4.00     3.60     1.90
```

`B` marks a blow-through clamp and `-` conduction mode. The full run prints all
four stacks (160 rows), the off-grid probe table, the limits and the cost block;
`-- --json` prints the same 160 rows with the axes, the limits and the
cross-check, for the site or for anything that wants to reuse the table.

## 5. The limits, measured rather than asserted

The example prints four, and each is a measurement on the table itself.

**1. The interpolation error against its own plant.** Twelve operating points
strictly inside the box and off every grid node are run through the plant and
through the table:

```text
  max |diff| = 55.3 um (5.53% of the table's 1000 um depth range),
  mean 17.9 um over 12 off-grid points
```

That is the error the *table* adds on top of the reduced-order plant. It is not
the error of the plant against a weld, which this repository cannot measure: it
has no cross-section, no measured A-scan and no CFD case.

**2. What the table cannot resolve.** Counted on its own 160 rows: **16** are
blow-through clamps, **8** have no keyhole at all, and **30** sit on the Al/Cu
interface step. That step is the model's own physics showing through: aluminium
boils at 2470 °C and copper at 2562 °C (`multiphysics::material`, an in-crate
model choice, because the ledger has no boiling entry), so the boiling isotherm
waits at the boundary until the field is hot enough to cross it. Thirty rows
carry the same number, and no interpolation inside that band means anything —
which is why a query near a clamp or near the onset is flagged instead of
silently blended.

**3. It does not extrapolate.** Outside 200–1200 W, 50–350 mm/s or 500–1400 µm
a query is answered at the box's edge with `clamped` set. A surrogate that
extrapolates is a surrogate that invents.

**4. The three reduced-order plants disagree, and that is the dominant limit.**
At the anchor stack, the same operating point through all three:

| Power | Speed | `sim` map | 1-D column (this table) | 2-D axisymmetric | spread max/min |
|---|---|---|---|---|---|
| 400 W | 100 mm/s | 750 B | 319.3 µm | 41.0 µm | 18.3 |
| 800 W | 175 mm/s | 680.0 µm | 383.8 µm | 87.9 µm | 7.7 |
| 1200 W | 50 mm/s | 750 B | 750 B | 169.9 µm | 4.4 |
| 650 W | 250 mm/s | 451.9 µm | 213.9 µm | 64.5 µm | 7.0 |

The map is `sim`'s quarter-power law anchored on the published 0.68 mm figure
(`joint.alcu.pwc_core_only_mm`, doi:10.2351/7.0000336); the column is the plant
behind this table; the 2-D field adds `k(T)`, `cp(T)`, recoil pressure, Marangoni
spread and plume attenuation (`docs/plan-multiphysics2d.md`). All three are
reduced-order, none is calibrated, and none is a weld. Their spread — a factor of
4 to 18 at one operating point — is orders of magnitude larger than the
interpolation error in limit 1, which is the whole argument for reading the
table's absolute depths as the model's own and **no predicted weld penetration**.
The published anchor sits closest to the map because the map is the only one of
the three anchored on it; the physical models are anchored on nothing, and
`docs/validation.md` prints that residual rather than closing it.

## 6. What it is not

* **Not full CFD.** No solver was run, no OpenFOAM case exists, no mesh, no
  solver field, no extracted depth, no log file. The plant behind the table
  solves one depth column with a phase-change sink; a CFD run would solve a
  vapour cavity with a free surface, recoil pressure and multiple reflections.
  They share the shape of an energy balance and nothing more.
* **Not trained on LaserbeamFoam data**, or on any data. There is no CFD data in
  this repository, no training step in the example, and no fitted parameter: a
  sweep is not a fit.
* **Not calibrated.** No constant was tuned to make a row agree with anything.
  The published 0.68 mm anchor is neither reproduced by the plant nor used to
  fit it.
* **No predicted weld penetration**, in either direction: the depths are the
  model's keyhole depths, not a penetration, not a weld recipe, and not a number
  to weld by.
* **Not measured, and not a sensor.** No A-scan, no cross-section and no
  experiment is behind any entry.
* **Not a replacement for the reference interface.**
  `docs/full-weld-reference.md` defines how an offline full simulation would hand
  this project a case; that interface still has zero case files, and this table
  does not fill one.
* **Not comparable with the empirical map's depths.** The map is anchored on a
  published figure and the plant is not; §5's fourth limit is the size of that
  difference, printed rather than averaged away.

## 7. How a future full-CFD reference could fit it

Nothing here is calibrated today, and the honest order of operations matters:
a reference case **adds a residual first** and may change the table only after
that residual has been read. The interface a case would arrive through already
exists (`config/reference/full-weld-cases.schema.json`, and §7 of
`docs/full-weld-reference.md` for the five steps from "get the run" to "commit
the record and its reader in the same change").

**Step 1 — the residual, which is the deliverable.** A case's
`keyhole_depth_um.steady_mean_um` at its `(power_w, speed_mm_s, thickness_um)`
is compared with what the table interpolates there, and the residual is printed
next to the model-vs-published residual of `docs/validation.md` with the
uncertainty terms of `docs/measurement-uncertainty.md` and the modality gap
stated. Agreement is not the deliverable; the residual is.

**Step 2 — the definition check, before any number is compared.** The schema
refuses a depth without a `definition`, and that field is where this comparison
lives or dies: the table's depth is *the boiling-point isotherm on the beam
axis*, while a CFD extraction may be *the deepest gas cell on the axis*, and two
solvers' "keyhole depth" differ by exactly that. A residual between two different
quantities is not a residual, so the case's `definition` and `datum` are read
before its number is.

**Step 3 — a trend check, which is what one case can actually support.** Does the
resolved keyhole deepen with power and shallow with speed in the direction the
table does (§5's monotonicity), and by what ratio? One case gives one point on
that trend; a sweep of cases gives the exponent.

**Step 4 — only then, a fit, and re-labelled as one.** With cases spanning the
axes, two things could be fitted, and both change what the table is:

* the **labelled model choices** the table is most sensitive to — the effective
  deposition radius
  (`multiphysics::station::EFFECTIVE_DEPOSITION_RADIUS_UM`, a choice and not a
  station dimension), the keyhole growth-speed band, the recoil ratio — could be
  re-chosen against the residuals;
* or the table's **entries** could be re-sampled from interpolated case records
  instead of from the plant, which makes the table a fitted surrogate for CFD
  rather than a sweep of a reduced-order model.

Either way the surrogate becomes **calibrated**, and the label has to move with
it: `docs/weld-surrogate.md` and the example's status block would have to say
`calibrated: true` with the case ids and residuals attached, `config/sources.json`
would carry the fitted constants as `assumption` entries with their evidence, and
no fitted value could be reported as a predicted weld penetration. A case can
never become a `sourced` entry's evidence — `sourced` means a number printed by
an abstract inside `docs/oct-research/papers.json`, and `gate_t56` refuses
anything else.

**What may not happen at any step:** fitting a constant to one case and keeping
the "not calibrated" label; presenting a case as measured data; letting a case
overwrite a joint thickness, a scenario amplitude or a ledger label; or citing
this table as a CFD result. A surrogate that disagrees with its reference is a
bug in the surrogate, not a discount on the reference.

## 8. Reproducing it

```sh
cargo run -q -p pipeline --example weld_surrogate            # the table and its limits
cargo run -q -p pipeline --example weld_surrogate -- --json  # the same rows as JSON
cargo test -p pipeline --example weld_surrogate              # the 9 tests of the table
python scripts/gates/gate_t74_weld_surrogate.py              # the gate
```

The whole example takes about 9 s on the machine it was written on — ~6 s to
build the table (160 cold plant runs, ~36 ms each), the rest the off-grid probes
and the 2-D cross-check. Those are wall times of one machine, not benchmarks.

The gate checks that this page exists and states its status (surrogate,
reduced-order, not full CFD, not calibrated, no predicted weld penetration,
synthetic), and that the example runs and prints the same five statements. It
checks the shape of the claim, not the accuracy of the table — because there is
nothing here to check accuracy against.
