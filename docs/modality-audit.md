# Modality audit — is OCT superseded by cutting-edge ML?

> **Verdict up front: OCT is not superseded. ML augments it.** The 2025–2026
> literature uses machine learning to *read the OCT signal better*, to *fuse*
> OCT with cameras and microphones, or to *infer* penetration from surface
> signals. What it does not do is produce a direct, axial, in-keyhole depth
> measurement from something that is not an OCT beam.
>
> **This is not a measurement.** No number below was measured by WeldScope, no
> number below is a real sensor trace from this repository, and none of it is a
> predicted weld penetration. They are numbers other groups printed, quoted with
> their source, next to a synthetic model.

* Frontier papers and DOIs: `docs/frontier-welding.md`
* Plan: `docs/plan-modality.md` · frontier plan: `docs/plan-frontier.md`
* Ledger: `config/sources.json` (every number below, with a `kind`)
* Acceptance gate: `python scripts/gates/gate_t45_modality_audit.py`

## The four levels of the hierarchy

| Level | Modality | What it actually measures | Verdict |
|---|---|---|---|
| 1 | **Direct depth** — OCT / inline coherent imaging, coaxial or scanned | The keyhole bottom along the optical axis, from the time-of-flight of the back-scattered light. One number per A-scan, in µm, from inside the cavity. | The closest inline signal to a metallographic cross-section. Nothing in 2025–2026 replaces it. |
| 2 | **ML on OCT** — deep learning over A-lines, B-scans, spatial–intensity maps, MIP windows | Still the OCT signal — denoised, windowed, regularised, supervised against cross-sections. | A post-processing layer *on* the direct depth. It raises robustness on degraded input; it does not remove the sensor. |
| 3 | **Indirect depth** — cameras, IR thermography, audio, photodiodes, emitted spectra | Surface, thermal, acoustic or emission correlates of penetration. Cheap, fast, good at surface defects. | A correlation, not an axial depth. It needs labelled cross-sections and it generalises inside its training envelope. |
| 4 | **ML-only** — multi-camera / molten-pool-image / physics-informed models trained on cross-sections | Penetration predicted from images or from dimensionless process features. | Impressive on a narrow, labelled dataset. Still trained on cross-sections — and, in the transfer case below, on OCT labels. |

The distinction that matters is between **level 1 and everything else**: level 1
measures the quantity, levels 2–4 estimate it. Level 2 estimates it *from* the
measurement, levels 3–4 estimate it from correlates.

## The published numbers, side by side

| Method (year) | Reported error / latency | What the number is | Verdict |
|---|---|---|---|
| Multi-camera + VMamba-BiFPN (2026) | MAE **0.041 mm**, RMSE 0.058 mm, 94.2 % of samples within ±0.10 mm, 21.6 ms inference | ML-only penetration from cameras, on a labelled dataset | Accurate inside its envelope; not a direct depth, and not a replacement for an OCT beam in the keyhole |
| Physics-informed CNN-LSTM (2026) | MAE ≤ **0.1136 mm**, 6.67 ms, 0.55 M parameters | ML-only with physical priors, trained on cross-sections | Same: an estimate of penetration, not an axial measurement of the cavity |
| Multi-task spatiotemporal CNN (2026) | penetration error **1.79 mm** | ML-only from top-surface images | An order of magnitude coarser than OCT — the gap the indirect modalities have not closed |
| Transfer learning, multi-sensor (2025) | MAE **0.049 mm** on 780DP steel | ML predicting depth **from OCT-labelled data** | OCT is the *reference the model is trained on*: ML extends OCT's labels, it does not supersede the sensor |
| CNN-LSTM on the dynamic weld pool (2020/2026) | average error 0.3 mm | ML-only from serial images, arc-welding regime | A different process and a coarser number; not keyhole OCT |
| OCT + deep learning, paired metallography (2026), `10.1117/12.3079832` | improved extraction on degraded B-scans (no single error figure in the snapshot abstract) | ML *on* OCT, supervised by cross-sections | Level 2: the OCT signal plus a learned reader |
| Robust OCT depth from degraded B-scans (2026), `10.1364/oe.618704` | MAE **106.548 µm**, RMSE 141.168 µm, R² 0.9738, 21 labelled B-scans | ML *on* OCT with spatial-temporal context | Level 2 again, with a published error on degraded input — an order of magnitude above the 0.041 mm camera figure and *measured in the keyhole* |

Two honest observations about that table:

1. **The camera numbers are smaller than the OCT numbers, and that is not a
   contradiction.** The 0.041 mm and 0.049 mm figures are penetration depths
   against cross-sections on one narrow, labelled dataset each; the 106.548 µm
   figure is a depth trajectory out of *degraded* B-scans. Different quantities,
   different data, different difficulty. Neither is WeldScope's error: WeldScope
   has no measurement and therefore no measurement error.
2. **The 1.79 mm row is the reason the verdict is what it is.** When the
   inference has no axial signal and no physics prior, the error is in
   millimetres. OCT's own published errors are in tens of µm against X-ray
   (`oct.error_vs_xray_um`, 14 µm, doi:10.1016/j.addma.2023.103798) and under
   5 % against metallography (`oct.depth_error_pct`, doi:10.1016/j.optlaseng.2019.03.014).

## Why "ML augments" is the right reading

Every frontier paper that reports a good number has an OCT beam, a
cross-section, or both in the loop:

* **Adaptive maximum intensity projection** (`10.1117/12.3079846`) chooses the
  projection window over OCT A-lines. Input: OCT. Output: a more stable depth.
* **Axial-evidence retrieval** (`10.1364/oe.618704`) reconstructs a depth
  trajectory from degraded OCT B-scans. Input: OCT.
* **Paired OCT/metallography supervision** (`10.1117/12.3079832`,
  `10.3788/IRLA20250589`) uses longitudinal cross-sections as dense labels for
  an OCT reader. Input: OCT; labels: cross-sections.
* **Coherent-optics feedback control** (`10.1016/j.optlastec.2026.116093`)
  closes the loop on a coherent keyhole-depth trace — 0.2–0.4 s of
  monitoring-control latency, on a direct optical depth signal.
* **Needle-beam OCT** (`10.1117/12.3079617`) is an *optical* fix (a diffractive
  phase plate extending the depth of focus), not an algorithmic one: the
  frontier still spends effort on getting the beam to the keyhole bottom.
* **Sensor fusion** (`10.1016/j.optlastec.2025.113441`,
  `10.3390/s26061825`) adds SWIR, audio and IR thermography *next to* the
  existing signal chain — 96 % gas-tightness classification and mAP 0.85 for
  defect labels, neither of which is a depth.

Meanwhile the indirect-only results are the coarse ones (1.79 mm) or the narrow
ones (0.041 mm / 0.1136 mm on their own labelled sets). So the modality
landscape of 2025–2026 is: **one direct depth sensor, several learned readers
around it, and a set of cheaper correlates that estimate what it measures.**

## What WeldScope does with that

* **OCT stays the direct-depth sensor of the model.** The simulated A-scan, its
  FFT depth profile and the depth trace are the model's measurement path; no
  camera or audio surrogate stands in for them.
* **ML is a post-processing/classification layer, not a modality.** `crates/ai`
  reads depth-trace features and returns a verdict. It does not produce depth,
  and it is not presented as one.
* **Degraded-signal behaviour stays in the model.** The dark fraction
  (`dark_frac`) and the unstable-scan behaviour reproduce the *problem* the
  frontier ML papers work on — keyhole instability, spatter, multiple
  reflections — and the model does not claim that a learned reader recovers
  depth that was never measured.
* **The ledger carries the comparison, labelled.** `modality.multi_camera_mae_mm`
  (0.041 mm), `modality.pinn_mae_mm` (0.1136 mm), `modality.multitask_error_mm`
  (1.79 mm) and `modality.transfer_multisensor_mae_mm` (0.049 mm) are
  `assumption` entries: adjacent numbers, not model constants, with no DOI in
  the embedded corpus. The OCT-side numbers are `sourced` where the snapshot
  prints them (`oct.shen_mae_um` 106.548 µm, `oct.shen_rmse_um` 141.168 µm,
  doi:10.1364/oe.618704).

## What this page does not claim

* **Not a measurement, and not an accuracy figure for WeldScope.** Every number
  above is quoted from a publication; the model is synthetic and uncalibrated.
* **No ML modality is implemented.** The verdict is a reading of the
  literature, not a feature list. `crates/ai` ships a linear baseline.
* **No cross-section was consulted.** WeldScope calibrates against
  nothing: it has no hardware, no metallography and no measured material data.
* **No predicted weld penetration**, here or anywhere in the repository.
