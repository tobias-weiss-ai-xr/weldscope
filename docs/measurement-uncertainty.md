# Measurement uncertainty — three terms, kept apart

> **Status: a boundary, not a measurement. Not calibrated.** Nothing on this
> page was measured by WeldScope: there is no sensor trace, no cross-section, no
> reference target and no hardware calibration behind any number here. Two of
> the three terms are **published** figures quoted with their source, the third
> is **unmeasured** and labelled as such. No number on this page is a predicted
> weld penetration, no number on this page is a calibration of anything, and no
> hardware calibration exists behind any of the three rows.

This page exists because three different quantities used to be quoted next to
each other as if they were one "uncertainty". They are not one quantity, they
do not have one source, they live on three different scales, and **they must not
be added, compared or substituted for one another**:

| # | Term | Value | Kind | Source | Scale it belongs to |
|---|---|---|---|---|---|
| 1 | **Axial resolution** | **12 µm** | `sourced` (vendor-neutral sensor-class datasheet, no DOI) | `physics.axial_resolution_um` of `config/presets/coaxial-oct-250khz.json`; `docs/literature.md` §"Product reference: a coaxial-OCT weld-depth sensor class" | **instrument scale** — the smallest depth step the OCT interferometer separates |
| 2 | **Keyhole-mapping error** | **0.11 mm** | `sourced` | Sokolov et al. 2020, *J. Laser Appl.* **32**, 1, **doi:10.2351/7.0000336**; ledger key `joint.alcu.wpd_error_ring_mm` | **process / placement error** — the average weld-penetration-depth error of one OCT beam placed on the keyhole bottom |
| 3 | **Shape-dependent bias** | **unmeasured** — no value exists for it | `labelled`, unmeasured | none: no paper in the embedded corpus states it, `config/sources.json` carries no entry for it, and no sensor trace of ours could | **model / geometry error** — how a depth estimate would move with a keyhole shape nobody has seen |

The three rows are the whole point of the page. Everything below only says why
each row is a different kind of number, and what would have to exist before any
of them could be called an uncertainty of ours.

## Term 1 — axial resolution 12 µm: an instrument scale

* **What it is.** The axial (depth) resolution of the coaxial-OCT sensor class
  the presets borrow: the smallest separation along the optical axis that the
  interferometer can still tell apart. It is quoted as **12 µm**, and it is a
  property of the **instrument** — its source bandwidth and its spectrometer —
  not of the weld and not of the process.
* **Where it comes from.** The vendor-neutral product-class reference in
  `docs/literature.md` ("Product reference: a coaxial-OCT weld-depth sensor
  class": measuring rate 250 kHz, axial resolution 12 µm, measuring range
  0.5–5 mm, wavelength 820–860 nm). The repository keeps the class
  vendor-neutral on purpose, so the figure carries **no DOI** and no brand; it
  is carried by the presets' `physics` block
  (`physics.axial_resolution_um = 12`, asserted by
  `scripts/gates/gate_t1_sim_units.py`) and not by a `config/sources.json`
  entry of its own.
* **What it is not.** **12 µm is not process accuracy**, and it is not the
  accuracy of any depth WeldScope reports. A 12 µm axial resolution says how
  finely the instrument slices depth; it says nothing about how far a reported
  depth sits from the true depth of a keyhole. Resolution is a *scale*, accuracy
  is an *error*; an instrument can have a fine scale and a large error at once.
* **What it is not, second time.** It is also not `depth_bin_um` (5 µm in the
  coaxial preset, 2 µm in the scenarios): the bin is a **WeldScope model
  choice**, the axial resolution is a sensor-class figure, and the two are
  deliberately different numbers in the same `physics` block.

## Term 2 — keyhole-mapping error 0.11 mm: a process / placement error

* **What it is.** Sokolov et al. 2020 (doi:10.2351/7.0000336) report the
  **average weld-penetration-depth measurement error** of an OCT beam placed on
  the keyhole bottom. With a single beam and statistical processing the average
  error is **0.22 mm** (`joint.alcu.wpd_error_core_mm`); with the ARM laser and
  their **"keyhole mapping"** — the procedure that finds the optimal placement
  of the OCT measuring beam — the average error drops to **0.11 mm**
  (`joint.alcu.wpd_error_ring_mm`). Both are `sourced` to the same DOI.
* **What kind of number it is.** A **process / placement error**: it moves with
  the welding process (their ARM laser stabilised the keyhole and halved it) and
  with where the beam was placed relative to the bottom of the keyhole. It is
  their measured average over their welds, their beam placement and their
  cross-sections. It is **not a property of the OCT instrument**, and it is an
  order of magnitude larger than the 12 µm axial resolution — which is exactly
  why the two must not be confused.
* **What it is not.** **0.11 mm is not model uncertainty.** It is not the
  uncertainty of anything WeldScope computes: no WeldScope number was fitted to
  it, no residual of ours is distributed like it, and it enters no model output.
  It is not a weld tolerance either, and it is not the width of any band in
  `docs/design-fpga-ai.md` §16.
* **What it is not, second time.** It is not *our* measurement uncertainty.
  WeldScope has no measurement, so it has no measurement uncertainty to report;
  quoting Sokolov's 0.11 mm beside a model number does not transfer it
  (`docs/validation.md` §"Uncertainty and calibration statement").

## Term 3 — shape-dependent bias: unmeasured, labelled

* **What it is.** The **bias** a depth estimate would carry because the keyhole
  shape it was taken on is not the shape the estimate assumes: the OCT beam
  looks down one line of sight, the keyhole is a three-dimensional, fluctuating
  cavity, and a shallow-wide and a deep-narrow keyhole can return the same
  signal. That dependence on an unseen shape is a separate error term from both
  the axial resolution and the placement error.
* **Its value: none.** It is **unmeasured**. No paper in the embedded corpus
  states a shape-dependent bias for OCT weld-depth monitoring,
  `config/sources.json` carries **no entry** for it, and no measurement of ours
  exists to estimate one. This page therefore **labels it and gives it no
  number** — an invented figure here would be exactly the false precision this
  page exists to remove.
* **What the repository does instead of inventing it.** It states that the term
  exists and is unquantified: the model's own uncertainty is not quantified
  either (`docs/validation.md` §"Uncertainty and calibration statement"), the
  sensitivity band of `docs/validation.md` is a band of labelled model choices
  and not a measurement uncertainty, and the mesh of the 2-D model is not
  converged. A shape-dependent bias would have to be **measured** — paired OCT
  traces and cross-sections over a range of keyhole shapes — before any number
  could be written into row 3.

## Why the three rows cannot be merged

1. **Different scales.** 12 µm is an instrument's depth step; 0.11 mm is a
   process/placement error on a penetration depth; the shape-dependent bias is
   an unquantified geometry error. The first is about nine times smaller than
   the second (0.11 mm / 12 µm ≈ 9), and the third has no size at all.
2. **Different sources.** One vendor-neutral sensor-class datasheet, one
   peer-reviewed DOI, and nothing at all. A single "uncertainty" row would have
   to cite all three or none, and it would inherit the weakest provenance of
   the three while looking like the strongest.
3. **Different owners.** The instrument maker owns the axial resolution, the
   process (laser, speed, beam placement) owns the 0.11 mm, and the model /
   geometry owns the shape-dependent bias. None of the three is WeldScope's.
4. **Nothing combines them.** No quadrature sum, no worst case, no single
   ± figure is computed from them anywhere in this repository, and none may be:
   there is no distribution, no sample size and no correlation behind any end of
   any of them, so a combined number would be invented.

## The boundary, in four sentences

* **12 µm is not process accuracy.** It is the OCT instrument's axial
  resolution — a scale, not an error on a weld.
* **0.11 mm is not model uncertainty.** It is Sokolov et al.'s measured average
  process/placement error (doi:10.2351/7.0000336), not a spread on anything
  WeldScope computes.
* **The shape-dependent bias is unmeasured.** It is labelled, it has no value,
  and no value may be quoted for it.
* **None of the three is a measurement, a calibration or a predicted weld
  penetration of ours.** No hardware calibration exists, no measured A-scan
  exists, and there is no predicted weld penetration anywhere on this page:
  nothing here is a weld-depth prediction.

## The §16 FPGA bands are not sensor uncertainty

`docs/design-fpga-ai.md` §16 brackets *FPGA model outputs* — a clock envelope, a
latency derived from one clock count, a nominal and an effective A-scan rate.
Those bands are intervals over a **model of a fabric and a data path**: no
distribution stands behind them, no silicon was timed, and they say nothing
about how far a depth is from the truth. **They are not sensor uncertainty**, and
they are not any of the three rows above: the sensor's axial resolution
(12 µm), the process/placement error (0.11 mm) and the unmeasured
shape-dependent bias are depth-side quantities that no clock, rate or latency
band touches. Quoting a §16 band next to a depth number would conflate a timing
model with a measurement uncertainty; this page is where the depth-side terms
live instead.

## What would have to exist before any row becomes ours

| Row | What would make it a WeldScope number | Status |
|---|---|---|
| axial resolution | a calibrated spectrometer k-grid, two reference targets, three held-out targets (`docs/calibration.md`) | **blocked** — no camera/bitstream, no measured k-grid, no reference target, no measured A-scan |
| keyhole-mapping error | our own beam placement, our own cross-sections, our own welds | **not done** — no cross-section, no sensor trace; the published 0.11 mm stays theirs |
| shape-dependent bias | paired OCT traces and cross-sections over a range of keyhole shapes | **unmeasured** — no data, no entry, no number |

Until then the three rows stay exactly as they are: two published figures with
their sources, and one labelled gap.

## Gate

```sh
python3 scripts/gates/gate_t54_uncertainty_split.py
```

It reads this page, `docs/validation.md`, `docs/calibration.md`, §16 of
`docs/design-fpga-ai.md`, the presets and the ledger, and fails if the three
terms are merged, if the DOI is dropped, if the shape-dependent bias acquires a
value, or if any of the four pages starts claiming a measurement or a
calibration.

## Pointers

* `docs/validation.md` — the published-anchor audit and its "Uncertainty and
  calibration statement" (the residual is a gap, not an uncertainty of ours).
* `docs/calibration.md` — the hardware-calibration protocol, blocked without
  hardware (axial resolution is reported separately from the depth scale there).
* `docs/design-fpga-ai.md` §16 — the FPGA uncertainty bands (a model of a
  fabric, not sensor uncertainty).
* `docs/literature.md` — the vendor-neutral sensor-class product reference and
  the Sokolov 2020 entry behind doi:10.2351/7.0000336.
* `config/sources.json` — `joint.alcu.wpd_error_core_mm` (0.22 mm),
  `joint.alcu.wpd_error_ring_mm` (0.11 mm), both `sourced`, both
  doi:10.2351/7.0000336.
