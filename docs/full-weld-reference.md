# Full-weld reference: the offline interface WeldScope does not run

**Interface:** `config/reference/full-weld-cases.schema.json` — a labelled JSON
Schema (draft 2020-12) for one extracted reference case. It is a schema and
nothing else: no values, no case file, no field data.
**Case files in this repository:** none. `config/reference/` holds the schema
only; no file validates against it today, and no crate reads the directory.
**Gate:** `python scripts/gates/gate_t73_full_weld_reference.py`
**State:** external reference interface only.
**Dependencies added:** none — no OpenFOAM, no `jsonschema`, no Rust crate.

> **External reference interface only. No OpenFOAM run. No measured data.
> Not calibrated. No predicted weld penetration.**
> This page defines how an **offline full welding simulation** —
> LaserbeamFoam, beamWeldFoam or an equivalent CFD solver, run somewhere else
> on someone else's machine — would hand WeldScope a reference case. WeldScope
> itself runs no such simulation: there is **no full CFD run** behind this
> page, no case directory, no mesh, no solver fields and no extracted depth,
> temperature or spatter number anywhere in this repository. Nothing here is
> measured, nothing here is calibrated against a cross-section, and no number
> in this interface is a predicted weld penetration. Every depth, temperature
> and spatter figure WeldScope prints today still comes from its own
> reduced-order model and stays labelled `sourced` / `derived` / `assumption`
> in `config/sources.json`.

## 1. Why an interface, and why only an interface

WeldScope's own physics is deliberately small: an axisymmetric 2-D thermal
field with a phase-change sink, a melt front, an optical keyhole depth and an
OCT observation of it (`docs/plan-multiphysics2d.md`). It is fast enough to sit
inside a 250 kHz A-scan loop, and it is honest about being reduced-order.

A full welding simulation is the other end of the trade:

| | WeldScope's reduced-order model | an offline full welding simulation |
|---|---|---|
| Keyhole | one depth on the beam axis, boiling isotherm | a vapour cavity with a VOF free surface, recoil pressure, multiple reflections |
| Melt pool | a melt front on the axis | pool with Marangoni and buoyancy flow, free-surface deformation |
| Spatter | a depth excursion in a scenario file | ligament breakup, resolved droplets, pore and spatter mechanisms |
| Temperature | a cell-centred °C field | a solved field, clamped at the boiling point by the solver's own model |
| Cost | small enough for the in-process pipeline and the WASM demo | minutes to days of wall time, GPL-3.0 OpenFOAM stack |
| Validation posture | model-vs-published residual, never calibration | built to be compared with experiment — and WeldScope has no experiment |

So the two do not compete; they sit at different ends of the same chain. The
reduced-order model needs something *outside itself* to be checked against that
is not the same model wearing another hat, and the published anchors in the
corpus are single scalars (a penetration depth per operating point), not a
time-resolved keyhole. An extracted CFD case is the natural third kind of
reference: **not a measurement** (it is a solver output), **not the model**
(different code, different physics), and **not a calibration** (nothing is
fitted to it).

What WeldScope declines, and why:

* **The solvers themselves.** No OpenFOAM dependency, no vendored solver code,
  no GPL-3.0 code copied in, nothing added to `Cargo.toml`. A CFD stack
  contradicts the dependency policy of `docs/plan-relax-constraints.md` and
  cannot run at a 250 kHz A-scan rate.
* **The claim.** Importing a case does not validate the model, does not
  calibrate it and does not license a penetration number. A case is one more
  labelled input with a stated provenance, and the residual against it is the
  finding.
* **The data.** Nothing was run for this page, so nothing was extracted. The
  schema describes a record that does not exist yet.

## 2. The interface in one picture

```text
   OUTSIDE WeldScope                                INSIDE WeldScope
   ───────────────────                              ────────────────
   LaserbeamFoam / beamWeldFoam / equivalent CFD
        │  offline run (OpenFOAM, another machine)
        ▼
   solver fields (V, alpha, T, p)  ── stays there, never committed
        │  extraction script, versioned, checksummed
        ▼
   one case record  ──────────────►  validate against
   (config/reference/               config/reference/full-weld-cases.schema.json
    full-weld-cases.schema.json)          │
                                          ▼
                                   a reader + a residual report  ← NOT IMPLEMENTED
                                          │
                                          ▼
                                   model-vs-case residual next to the
                                   model-vs-published residual
                                   (never a calibration, never a penetration)
```

The arrow that crosses the boundary carries a *record*, never a field. That is
the whole design: fields are gigabytes and licence-bound, a record is a few
kilobytes with a provenance block, and only the record can be reviewed.

## 3. What one case record must carry

The schema is the contract; this table is its reading order. Units are fixed by
the interface and are not negotiable per case: W, mm/s, µm, °C, s.

| Field | Unit | Required | What it is |
|---|---|---|---|
| `schema_version` | — | yes | `full-weld-cases/1`. A field never changes meaning in place; the suffix moves. |
| `case_id` | — | yes | lower-case hyphenated id of the *run*, never of a weld |
| `status` | — | no (`planned`) | where the case is: `planned` … `imported`. Anything but `imported` carries no extracted value. |
| `power_w` | W | yes | nominal laser power; `power_mode` says cw / pulsed / modulated / core+ring, `power_absorbed_w` what the workpiece absorbed |
| `speed_mm_s` | mm/s | yes | travel speed over the workpiece |
| `material` | — | yes | name, grade, product form, coating, the `stack` of layers along the beam axis, and where the property functions came from |
| `thickness_um` | µm | yes | total stack thickness along the beam axis |
| `focus` | µm | yes | `defocus_um` with a fixed sign convention (positive = focal plane above the top surface), plus spot diameter and beam profile when known |
| `time_series` | s | yes | `time_s` (strictly increasing) and the sampled `columns`, each parallel to it |
| `keyhole_depth_um` | µm | yes | extracted keyhole depth: **`definition` + `datum` + `steady_window_s` + `steady_mean_um`** (std, min, max, transient peak optional) |
| `melt_pool_depth_um` | µm | yes | extracted melt-pool depth with the same four mandatory keys, plus width and length when extracted |
| `temperature_c` | °C | yes | extracted temperature: **`definition` + `location` + `peak_c`** |
| `spatter` | — | yes | **`method` + `count`**; `not-resolved` is a legitimate method, an unstated one is not |
| `source` | — | yes | the provenance block, §5 |
| `notes` | — | yes | the caveats, in the extractor's own words |

Three rules make the record worth reading:

1. **A definition travels with every number.** A bare
   `keyhole_depth_um.steady_mean_um` is not a comparable quantity until the
   record says whether it is *the deepest gas cell on the beam axis* or *the
   boiling-point isotherm on the axis* — two solvers' "keyhole depth" differ by
   exactly that. The schema refuses a depth without a `definition`, a `datum`
   and a `steady_window_s`, because the quasi-steady value of a transient run
   depends on the window.
2. **Keyhole depth and melt-pool depth are two fields.** The melt film below the
   keyhole bottom separates them (Schmoeller et al. 2020, doi:10.2351/7.0000072,
   outside the embedded snapshot), and the interface keeps them apart rather
   than letting one number stand for both. An OCT beam looks down the keyhole;
   a cross-section measures the melt pool.
3. **`additionalProperties: false` everywhere.** An unlisted field is a review
   comment, not a silent extension. New quantities get a schema version.

## 4. Reference cases: the slots, and what fills them today

The parameters below are **not weld recipes**. They are the operating points
the corpus and the provenance ledger already carry for the two joints WeldScope
models, restated as slots a future offline run could fill. The output columns
are empty because **no run exists**: not in this repository, not on a machine
this project has access to, not as a placeholder.

| Case slot (`case_id`) | Power | Speed | Material / stack | Focus | Where the parameters come from | Keyhole depth | Melt-pool depth | Temperature | Spatter |
|---|---|---|---|---|---|---|---|---|---|
| `ref-alcu-650w-core-175` | 650 W core only | 175 mm/s | Al 1050 450 µm on Ni-plated Cu 300 µm | 0 µm (on top surface) | `joint.alcu.core_min_w`, `joint.alcu.speed_mm_s` (`assumption`); `joint.alcu.top_um`, `joint.alcu.bottom_um` (`sourced`), doi:10.2351/7.0000336 | none | none | none | none |
| `ref-alcu-800w-core-175` | 800 W core only | 175 mm/s | same stack | 0 µm | same joint, the 0.68 ± 0.03 mm published pair (`joint.alcu.pwc_core_only_mm`, `assumption`) | none | none | none | none |
| `ref-alcu-650w-core-900w-ring-175` | 650 W core + 900 W ring | 175 mm/s | same stack | 0 µm | `joint.alcu.ring_w` (`assumption`); the 0.78 ± 0.02 mm published pair | none | none | none | none |
| `ref-alcu-800w-defocus-m20` / `-p20` | 800 W core only | 175 mm/s | same stack | −20 µm / +20 µm | `defocus.offset_um` (`assumption`), doi:10.2351/7.0000803 | none | none | none | none |
| `ref-busbar-650w-175` | 650 W | 175 mm/s | busbar (Cu) 900 µm on 21700 cell terminal 300 µm | not anchored | `joint.busbar.top_um`, `joint.busbar.terminal_um` (`assumption`), doi:10.1016/j.jmrt.2024.10.012 — outside the snapshot, and the ledger carries **no** busbar power or speed: the model borrows the Al-Cu operating point and says so | none | none | none | none |
| `ref-cual-200-2000` | not anchored | not anchored | Cu 200 µm on Al 1050 2000 µm | not anchored | `joint.cual.top_um`, `joint.cual.bottom_um` (`sourced`), doi:10.2351/7.0000803 — the corpus gives the thicknesses and no operating point, so this slot cannot even be requested from the ledger | none | none | none | none |

Two of these slots are worth a sentence each, because they are the cases the
interface exists for:

* **`ref-alcu-800w-core-175`** is the operating point of the published anchor
  the 2-D model is already audited against (`docs/validation.md`). A CFD case
  there would let the residual be read three ways at once — published
  cross-section, reduced-order model, full simulation — with the modality gap
  (OCT keyhole depth vs cross-section penetration, 0.22 mm for a single beam on
  the keyhole bottom, `joint.alcu.wpd_error_core_mm`, `sourced`) stated next to
  it. That is the most a case can ever do here: it adds a third column to a
  residual table, it does not close the residual.
* **`ref-alcu-800w-defocus-m20` / `-p20`** is the pair that would show whether
  the defocus sensitivity the scenarios inject by hand
  (`config/scenarios/defocus.json`, a depth-excursion model choice) has the
  sign and order a free-surface simulation gives it. A case pair, not a case, is
  what makes that a comparison rather than an anecdote.

## 5. Provenance: the `source` block is the case

A case record without provenance is an unlabelled number, which is exactly what
the rest of this project refuses to print. `source` is therefore required and
wide, and three of its fields are `const false` so that no record can claim its
way into a stronger status:

| Field | Why it is required |
|---|---|
| `solver`, `solver_version`, `repository`, `commit` | LaserbeamFoam, beamWeldFoam or an equivalent, by name and by commit hash. A case without a commit hash cannot be reproduced and is not a reference. |
| `run_id`, `run_date`, `simulated_time_s`, `wall_time_s` | Which run, when, how much simulated time, and what it cost — the price is part of the honesty of the record. |
| `mesh` | cells, type, min/max cell size. A keyhole depth smaller than the cell size is not resolved, and the record must be able to show that it is. |
| `boundary_conditions`, `input_deck`, `input_deck_sha256` | The thermal boundary conditions and a checksum of the solver input (`constant/`, `system/` of an OpenFOAM case). |
| `extraction`, `extracted_by` | The script, its version and its author. The extraction is part of the result: a different isosurface gives a different depth. |
| `licence` | The solver's licence and the licence of the shared data. Both OpenFOAM weld solvers named here are GPL-3.0; WeldScope copies no solver code and keeps no field data, and records the licence so nobody has to guess. |
| `url`, `data_sha256` | Where the run can be fetched, and a checksum of what was actually read. |
| `published_anchor_doi` | DOIs of published work the case is meant to sit next to. A DOI here makes the case a comparison target, never a measurement of that paper's experiment. |
| `openfoam_run_performed_here` | `const false` — the run happens outside this repository. |
| `measured` | `const false` — the values are solver output; no measured data enters through this interface. |
| `calibrated` | `const false` — importing a case calibrates nothing. |

Provenance has a second direction: the case's *inputs* are labelled too.
`material.ledger_keys` maps a record's parameters onto `config/sources.json`
keys, so a reader can see at a glance that the Al-Cu thicknesses are
corpus-`sourced` while its power and speed are labelled `assumption`. A case
built on guessed parameters is a case about a guessed joint, and the record is
where that has to be visible.

One ledger rule follows and is stated here so it is not discovered later: **a
case file can never be a `sourced` entry's evidence.** `sourced` means "a number
printed by an abstract inside `docs/oct-research/papers.json`"
(`docs/literature.md`); a CFD output is not that, and `gate_t56` refuses it.
A case lands as an `assumption` at best, or — better — as a residual in a
report, which is where a comparison belongs.

## 6. What a case may and may not be used for

Allowed:

* a **third column** next to the published anchor and the reduced-order model,
  with the residual printed and not closed;
* a **trend check** — does the keyhole deepen with power and shallow with speed
  in the same direction the reduced-order model does, and by what ratio;
* a **structure check** — does a resolved free surface keep keyhole depth and
  melt-pool depth apart by a melt film, as the two-depth design assumes;
* a **scale check** — is the spatter mechanism the scenarios inject by hand the
  same order of magnitude as a resolved ligament breakup, or is the scenario
  pure stipulation (it is: see `docs/machine-error.md`).

Refused, by the schema and by this page:

* calibrating any constant of the model against a case (`calibrated` is
  `const false`);
* reporting a case value as a **predicted weld penetration** — the model
  predicts no penetration, and neither does this interface;
* presenting a case as **measured data**, as a sensor trace, as a cross-section
  or as anything a weld cell produced;
* letting a case overwrite a ledger label, a scenario amplitude or a joint
  thickness;
* implying that a reader, a residual report or a site page exists. None is
  implemented: no crate reads `config/reference/`.

## 7. Adding a case, when one exists

1. Get the run from whoever performed it, with the provenance block of §5
   filled in. No commit hash, no case.
2. Extract with a versioned script; keep the fields out of the repository.
3. Validate the record against this schema
   (`jsonschema` is *not* a project dependency — validate with any local
   checker, e.g. `check-jsonschema` or a throwaway `python -m jsonschema`, and
   do not add the import to the harness).
4. Commit the record under `config/reference/` and the reader that consumes it
   in the same change, so a case file is never data without a consumer.
5. Print the residual against the reduced-order model next to the
   model-vs-published residual, with the uncertainty terms of
   `docs/measurement-uncertainty.md` and the modality gap stated. The residual
   is the deliverable; agreement is not.

Until step 5 exists, the schema stays what it is now: a labelled promise about
the shape of data this project does not have.

## 8. What is deliberately absent

* **No run.** No OpenFOAM install, no case directory, no `Allrun`, no mesh, no
  `.foam` file, no field data, no log file. Nothing in this repository executed
  a full welding simulation.
* **No numbers.** No keyhole depth, no melt-pool depth, no temperature, no
  spatter count appears in `config/reference/` — the schema carries types,
  units and descriptions, and no values.
* **No surrogate dressed as CFD.** The reduced-order surrogate and the
  published-anchor comparison are separate deliverables with their own gates
  (`WELD-SURROGATE`, `FULL-WELD-VALIDATION`); neither is a CFD case and neither
  may be cited as one.
* **No dependency.** No OpenFOAM, no GPL code, no `jsonschema` in
  `harness/requirements.txt`, no crate in `Cargo.toml`.
* **No calibration and no penetration claim**, in either direction: the
  interface neither takes a calibration from a case nor produces a weld
  penetration number for a weld.

## 9. Gate

`python scripts/gates/gate_t73_full_weld_reference.py` checks that this page
exists, that it states the eight terms of its status (offline full welding
simulation, LaserbeamFoam, beamWeldFoam, offline, no OpenFOAM run, no measured
data, not calibrated, no predicted weld penetration), and that the schema
defines the required fields (`case_id`, `power_w`, `speed_mm_s`, `material`,
`thickness_um`, `keyhole_depth_um`, `melt_pool_depth_um`, `temperature_c`,
`spatter`, `source`). It checks the shape of the interface, not the data —
because there is no data.
