# Plan: relax the zero-dependency and model-only constraints

The project can keep its reproducibility and provenance discipline without
pretending that a dependency-free, unvalidated model is the only option.

Status: policy adopted. `AGENTS.md` states it, `README.md` and
`docs/design-fpga-ai.md` (§25) carry the note, and
`python scripts/gates/gate_t40_relax_constraints.py` is its acceptance gate.
No dependency is added by the policy itself; the tasks below decide case by
case.

## Relaxed policy

1. **Dependencies are allowed when they do real work.**
   - Add the crate to `[workspace.dependencies]`.
   - Commit `Cargo.lock` (a dependency that is not locked is not reproducible).
   - Document why the dependency is needed, where it is used and what it costs.
   - No dependency is added "for later"; no vendor lock-in.

2. **Published validation is allowed.**
   - The model may be compared against published anchors (Sokolov 2020,
     Schmoeller 2020, LaserbeamFoam/beamWeldFoam validation cases).
   - A validation result is a model-vs-published comparison, not a real sensor
     measurement.
   - Residuals, calibration gaps and uncertainty are reported explicitly.

3. **Real measured data is allowed only when it exists.**
   - No fabricated sensor traces.
   - UI text must distinguish synthetic demo output from validation anchors.
   - “No predicted weld penetration” remains.

4. **Model-level remains the honest frame.**
   - The model can be physically structured and validated against literature,
     but it is still not silicon, not a weld recipe and not a hardware claim.

## What a dependency must satisfy (checklist)

A new third-party crate is accepted when **all** of the following hold:

| Check | What it means in practice |
|---|---|
| Real work | it replaces code the project would otherwise hand-roll worse (a numerics kernel, a solver, a codec) — not a convenience wrapper and not a transitive-only want |
| Declared | it is listed in `[workspace.dependencies]` and inherited by the crates that use it, not repeated with divergent versions |
| Locked | `Cargo.lock` is committed and updated in the same change |
| Documented | the crate or doc that needs it says what it does, why it is the right tool, and what it costs (build time, binary size, licence) |
| Provenanced | every constant the dependency brings into a model gets a `config/sources.json` entry with a `kind` |
| Not “for later” | the change that adds it also uses it |

A dependency that fails one of these is not added yet; the hand-rolled path
stays, with its documented limits, until the case is real.

## What a published validation may and may not say

* **May print:** model value, published value, residual (model − published),
  the published uncertainty where the source states one, and the calibration gap
  the comparison does not close; plus the anchor's own citation.
* **May not say:** that the model is validated, calibrated or verified; that the
  published number is a measurement *we* took; that a residual is an accuracy
  figure; that the comparison validates hardware or a weld recipe.
* **Never:** a real sensor trace that does not exist, or a predicted weld
  penetration.

## Unchanged by this policy

* The demo data is synthetic, and the UI says so.
* Every number carries its source: `config/sources.json` (`sourced` /
  `derived` / `assumption`) and `docs/literature.md` (DOI or vendor URL); where
  the sources are silent, the text says so.
* No number in any mode is a predicted weld penetration.
* UI and docs are in English; commits follow conventional commits.
* The reference recipe `config/sim.json` stays backward compatible, and the demo
  status line `WASM fft computed <n> ascans` keeps its wording.

## Tasks

### `RELAX-CONSTRAINTS` (this change)
Update `AGENTS.md`, `README.md` and `docs/design-fpga-ai.md`; add this policy
page and its gate. Keep the source ledger and synthetic-data disclaimer, and
state that the model may be compared with published anchors while remaining
model-level. Acceptance:
`python scripts/gates/gate_t40_relax_constraints.py`.

### `VALIDATION-ANCHORS`
Add `crates/multiphysics/examples/validate_anchors.rs` and `docs/validation.md`:
compare the 2-D model at 650/800 W, 175 mm/s against the published 0.68 mm
anchor; print predicted depth, published depth, residual and “not calibrated”.
Acceptance: `python scripts/gates/gate_t41_validation.py`.

### `VALIDATION-SITE`
Add a validation box to `web/simulation.html`: published anchor vs model
prediction, residual, and the calibration gap. Keep synthetic/model-level text.
Acceptance: `python scripts/gates/gate_t42_validation_site.py`.

### `DOCS-SWEEP` (follow-up, out of this task's file scope)
Two documents still describe the old rule as an invariant and should be reworded
to "the build currently adds no such dependency" plus a pointer here:
`docs/literature.md` (the LaserbeamFoam row cites a “zero-runtime-dependency
invariant”) and `docs/plan-multiphysics.md` (“No new third-party
dependencies.”). Neither is a code change and neither blocks this policy.
