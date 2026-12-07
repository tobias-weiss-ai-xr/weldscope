# Hardware calibration protocol — not performed

> **Status: protocol only.** No camera, no spectrometer, no reference target and
> no measured A-scan exists in this repository. Nothing here is a calibration,
> a measurement or a predicted weld penetration.

## Hardware prerequisites

Real hardware calibration is **blocked**: it cannot be performed without
hardware, and none of the following exists in this repository. A real depth
calibration requires, at minimum:

- **Two reference targets.** Two reflectors at known axial positions `z1`, `z2`
  in the sample arm, whose reflection peaks `b1`, `b2` define the first-order
  depth scale `depth_bin_um = (z2 - z1) / (b2 - b1)`.
- **A spectrometer k-grid.** A measured source-index-to-wavenumber mapping to
  supply as the `grid` to `core::SdOct::with_grid`. The default linear grid is
  a model default, not a measured calibration curve.
- **A camera and a bitstream.** A real OCT camera with a frame-grabber / FPGA
  bitstream that returns A-scans to the host; without it there are no spectra
  to calibrate.
- **Sample-arm refractive index.** The refractive index of the sample-arm
  medium, stated explicitly, so the depth scale and the axial resolution stay
  separate from any penetration-depth claim.
- **Three held-out targets.** After fitting the two reference targets, the
  scale must be checked against at least three targets that were **not** used
  in the fit; the residuals are the check, not the fit.
- **Measured uncertainty.** A hardware uncertainty for the fit and for each
  held-out residual, reported as hardware uncertainty — not as a model error
  and not as a weld-tolerance claim.

Because none of these items exists here, hardware calibration is not done and
cannot be done in this repository: there is no camera/bitstream, no measured
spectrometer k-grid, no reference target and no measured A-scan. The synthetic
self-check below exercises the processing chain only; it is not hardware
calibration. See `docs/roadmap.md` phase 7.

## What a real OCT depth calibration would do

1. **Two known targets.** Put two reflectors at known axial positions `z1` and
   `z2` in the sample arm. Record their A-scans; estimate each peak bin `b1`,
   `b2`. The first-order depth scale is
   `depth_bin_um = (z2 - z1) / (b2 - b1)`.
2. **Third target, held out.** Repeat at a third known depth and report the
   residual. A two-point fit is not a validation; the held-out target is the
   check.
3. **k-space calibration.** Measure the spectrometer's source-index-to-wavenumber
   mapping and supply it as the `grid` to `core::SdOct::with_grid`. The default
   linear grid is a model default, not a measured calibration curve.
4. **Axial resolution and refractive index.** Report the axial resolution
   separately from the depth scale, and state the sample-arm refractive index.
   Neither number is a penetration-depth measurement. The sensor-class figure
   the presets carry (`physics.axial_resolution_um = 12 um`) is an instrument
   scale: **12 um is not process accuracy**, and it is not an accuracy figure
   for any depth this repository reports.
5. **Uncertainty.** Report the calibration residual as a hardware uncertainty,
   not as a model error and not as a weld-tolerance claim.

## What the repository can do

- `crates/core/src/lib.rs` exposes `SdOct::with_grid(spec_bins, pad_len, bg, grid)`;
  this is the **hook** a measured calibration curve would use.
- The default `SdOct::new` remains linear; no measured grid is shipped.
- Synthetic A-scans from `crates/sim` / `crates/multiphysics` are **not**
  calibration data. They exist to exercise the chain, not to calibrate a sensor.
- `crates/multiphysics/examples/validate_band.rs` is a sensitivity diagnostic,
  not a calibration.

## Three depth terms, kept apart

The protocol above measures a **depth scale**; it does not measure the process
error and it does not measure a shape-dependent bias. Those are three separate
terms, tabulated with their sources in `docs/measurement-uncertainty.md`, and
this page keeps them apart:

| Term | Value | What it is | What it is not |
|---|---|---|---|
| OCT axial resolution | **12 um** | instrument scale (`physics.axial_resolution_um`, vendor-neutral sensor-class reference in `docs/literature.md`) | **12 um is not process accuracy** |
| keyhole-mapping error | **0.11 mm** | process / placement error, Sokolov et al. 2020, doi:10.2351/7.0000336 (`joint.alcu.wpd_error_ring_mm`) | **0.11 mm is not model uncertainty** |
| shape-dependent bias | **unmeasured** | a labelled, unquantified geometry error | not a number — no value exists for it |

* **12 um is not process accuracy.** A calibrated spectrometer k-grid and two
  reference targets would give a depth *scale* (step 1 above); the axial
  resolution is the instrument's own resolving power, reported separately from
  that scale (step 4). Neither is an accuracy of a weld depth, and neither can
  be calibrated in this repository: there is no camera/bitstream, no measured
  spectrometer k-grid, no reference target and no measured A-scan.
* **0.11 mm is not model uncertainty.** That figure is Sokolov et al.'s measured
  average process/placement error (doi:10.2351/7.0000336), not a spread on a
  model output and not a weld tolerance. No hardware calibration was performed
  here, so no uncertainty of ours exists to put next to it.
* **The shape-dependent bias is unmeasured and labelled.** It has no ledger
  entry and no value; a hardware calibration alone would not measure it either,
  because it needs paired traces and cross-sections over a range of keyhole
  shapes.

See `docs/measurement-uncertainty.md` for the full table and the reasoning.

## Synthetic self-check (not hardware calibration)

- `crates/core/examples/calibrate_synthetic.rs` is a **synthetic** two-target
  calibration self-check. It is **not hardware calibration**: no camera, no
  spectrometer, no measured grid and no reference artefact is used.
- It generates two synthetic spectra at two known depths, runs them through
  `SdOct::process` + `SdOct::peak_depth`, and derives
  `depth_bin_um = (z2 - z1) / (b2 - b1)` on the **default linear grid**
  (a measured grid is deliberately not used).
- A **third target is held out**: the two-point scale predicts its depth and
  the example reports the **residual** and an **uncertainty** as a synthetic
  self-check. The ground-truth depth scale is a stated model choice, and the
  numbers are a self-check of the processing chain — not a hardware
  calibration and not a weld-tolerance claim.

## Claim boundary

- **No hardware calibration was performed.**
- **No measured grid, target trace or cross-section is in the repo.**
- The model stays synthetic, model-level, and uncalibrated; see
  `docs/validation.md` and `docs/roadmap.md` phase 7.
- **No measurement uncertainty is reported anywhere in this repository** — not
  for the 12 um axial resolution, not for the 0.11 mm process error and not for
  the unmeasured shape-dependent bias (`docs/measurement-uncertainty.md`).
