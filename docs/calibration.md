# Hardware calibration protocol — not performed

> **Status: protocol only.** No camera, no spectrometer, no reference target and
> no measured A-scan exists in this repository. Nothing here is a calibration,
> a measurement or a predicted weld penetration.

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

## Claim boundary

- **No hardware calibration was performed.**
- **No measured grid, target trace or cross-section is in the repo.**
- The model stays synthetic, model-level, and uncalibrated; see
  `docs/validation.md` and `docs/roadmap.md` phase 7.
