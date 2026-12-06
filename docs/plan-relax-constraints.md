# Plan: relax the zero-dependency and model-only constraints

The project can keep its reproducibility and provenance discipline without
pretending that a dependency-free, unvalidated model is the only option.

## Relaxed policy

1. **Dependencies are allowed when they do real work.**
   - Add the crate to `[workspace.dependencies]`.
   - Commit `Cargo.lock`.
   - Document why the dependency is needed.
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

## Tasks

### `RELAX-CONSTRAINTS`
Update `AGENTS.md`, `README.md` and `docs/design-fpga-ai.md`; add this policy
page. Keep the source ledger and synthetic-data disclaimer.

### `VALIDATION-ANCHORS`
Add `crates/multiphysics/examples/validate_anchors.rs` and `docs/validation.md`:
compare the 2-D model at 650/800 W, 175 mm/s against the published 0.68 mm
anchor; print predicted depth, published depth, residual and “not calibrated”.

### `VALIDATION-SITE`
Add a validation box to `web/simulation.html`: published anchor vs model
prediction, residual, and the calibration gap. Keep synthetic/model-level text.
