# WeldScope roadmap

> **Status: model-level.** This is a synthetic, reduced-order monitor: no silicon,
> no sensor, no measured weld data, no predicted penetration. The roadmap is
> ordered by evidence quality, not by feature count.

## North star

An in-process OCT weld-depth monitor whose numbers are traceable: every constant
is `sourced`, `derived` or `assumption`; every claim is either a model output or
a published comparison; no claim is a measurement.

## Priority order

| Phase | Goal | Exit criteria | Gates |
|---|---|---|---|
| **0. Baseline** | Keep the existing model, demo and report honest. | `cargo test --workspace`, Playwright, report build and Pages pass. | `t21_e2e`, `t22_web`, `t30_pages_build`, `t31_simulation_map` |
| **1. Evidence ledger** | Every model constant has a provenance entry and a labelled kind. | No unsourced number appears in docs or report; DOI either in the embedded corpus or ledger. | `t20_kg`, `t40_relax_constraints` |
| **2. Validation gap** | Compare the model against a published anchor and state the residual. **Decided: keep the reduced-order model, not calibrated** (see the "Roadmap decision" subsection of `docs/validation.md`). | Report predicted vs published, residual, uncertainty, and **“not calibrated”**; do not claim validation success. | `t41_validation`, `t42_validation_site`, `t49_validation_band` |
| **3. Transport/control** | Decide the real-time architecture before writing transport code. | FPGA-local 250 kHz loop; fibre/streaming binary or EtherCAT/TSN for a few-metre link; HTTP only monitoring/records. | new `t48_transport` gate |
| **4. FPGA production path** | Turn the FPGA model into a cycle-accurate, resource-bounded design. | Area/timing/power estimates are model-level; exact DSP/BRAM/LUT/FF; no synthesis claim. | `t9_fpga_sim`, `t10_lean`, `t19_pipeline` |
| **5. Multiphysics** | Keep the 1-D/2-D reduced-order physics as a comparison mode, not CFD. | `--physical`/`--physical2d` remain optional; no OpenFOAM/FEniCS/MOOSE; no predicted penetration. | `t32`–`t39` |
| **6. ML modality** | Add OCT post-processing/classification, not ML-only depth sensing. | ML augments OCT; degraded-signal and dark-A-scan behaviour remain explicit; published numbers are not WeldScope measurements. | `t45_modality_audit`, `t46_modality_site` |
| **7. Hardware** | Only after a camera, bitstream, transport and measured cross-sections exist. **Blocked: the repo has no hardware — no camera/bitstream, no measured spectrometer k-grid, no reference target, no measured A-scan — so real hardware calibration is not done and cannot be done here** (see `docs/calibration.md`, "Hardware prerequisites"). | Measured calibration, timing and thermal data replace model assumptions; the repo ships a calibration protocol, a `with_grid` hook and a synthetic self-check, not a calibration. Hardware calibration is **not done**. | `t50_calibration`, `t51_calibration`, `t52_calibration_gap` |

## What to do next, concretely

1. **Close the validation gap first.** `docs/validation.md` shows the model is
   `0.041 mm` against the Sokolov `0.68 ± 0.03 mm` anchor — **16.6× too shallow**.
   **Decision: keep the reduced-order model and say plainly that it is not
   calibrated** (the "Roadmap decision" subsection of `docs/validation.md`
   records it). `d_ss` is **not** fitted to the Sokolov anchors; the residual
   `−0.639 mm` is reported, not closed. Do not fit all three anchors and call it
   validation.
2. **Freeze the transport decision.** Implement a model of the FPGA-local loop
   and a fibre/streaming path; do not put HTTP in the 4 µs per-A-scan loop.
3. **Keep FPGA claims model-level.** Add cycle-accurate timing and area checks;
   real synthesis, mm², watts and thermal behaviour need `vivado`/`yosys`/`nextpnr`
   and a board.
4. **Treat ML as an OCT layer.** Add classifier/degraded-signal tests; do not
   replace the OCT sensor with a camera-only model.
5. **Do not add dependencies “for later.”** A dependency must do real work, be in
   `[workspace.dependencies]`, locked, documented and gated.

## Negative constraints

- No measured calibration claim without measured cross-sections.
- No predicted weld penetration.
- No full 3-D CFD stack.
- No HTTP in the real-time weld loop.
- No feature added before its gate and its evidence entry.
- No dependency added "for later"; a dependency must do real work, be locked, documented and gated.
