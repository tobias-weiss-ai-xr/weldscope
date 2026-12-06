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
   Neither number is a penetration-depth measurement.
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
