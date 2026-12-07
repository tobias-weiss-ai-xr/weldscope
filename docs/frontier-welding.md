# The 2025–2026 frontier: OCT weld-depth monitoring and general welding

> **Status: literature orientation, not a measurement.** Every number on this
> page was printed by someone else's paper. Nothing here was measured by
> WeldScope, nothing here is a real sensor trace, and nothing here is a
> predicted weld penetration. The WeldScope demo stays **synthetic**; the
> papers below supply anchors, operating regimes and method ideas only.
> This is **not a measurement**.

* Corpus: `docs/oct-research/` — the embedded `oct-research` snapshot
  (1593 curated papers, MIT License, `docs/oct-research/SNAPSHOT.md` for the
  upstream commit). Every DOI below resolves inside
  `docs/oct-research/papers.json`; the OCT-KG gate checks that.
* Ledger: `config/sources.json` — the numbers that are defensible enough to
  quote next to a model are carried there with a `kind`
  (`sourced` / `derived` / `assumption`). §"What WeldScope takes" lists them.
* Plan and modality verdict: `docs/plan-frontier.md`, `docs/plan-modality.md`,
  `docs/modality-audit.md`.
* Acceptance gates: `python scripts/gates/gate_t43_oct_frontier.py` (the papers
  are in the snapshot and on this page) and
  `python scripts/gates/gate_t56_literature_verify.py` (the quoted numbers are
  printed by the snapshot abstracts, and the rest is labelled `assumption`).

## What changed in 2025–2026

Three things, and none of them replaces the sensor:

1. **The OCT signal is being read better, not abandoned.** Adaptive maximum
   intensity projection, axial-evidence retrieval and paired OCT/metallography
   supervision all *post-process* the OCT A-lines and B-scans.
2. **The measurement geometry is being automated.** Autonomous calibration of
   the OCT lag distance inside the keyhole replaces a manual, expert,
   repetitive alignment procedure.
3. **The neighbouring modalities are being fused, not substituted.** SWIR
   imaging, audio, IR thermography and high-speed cameras are fused with OCT
   or with each other, and the ML that sits on them is trained against
   cross-sections or against OCT-derived labels.

The verdict is written out in `docs/modality-audit.md`: **OCT is not
superseded** — it stays the only direct-depth signal in the keyhole — and
**ML augments** it.

## The 22 papers of the frontier (all in the embedded corpus)

### OCT and in-process depth (12 papers)

| # | Paper (authors, venue, date) | DOI | One-line relevance |
|---|---|---|---|
| 1 | Dib & Demir, *Depth monitoring protocol for OCT in laser welding with single-mode core and ring beam configurations*, J. Adv. Joining Processes, 2026-03 | `10.1016/j.jajp.2026.100396` | 34 µm OCT beam aligned to a 40 µm core / 285 µm ring fibre laser on 5 mm EN AW-1050; fine alignment is the sensitivity, keyhole depth followed up to 800 mm/s. |
| 2 | Dib, Maggioni, Colombo & Demir, *Autonomous calibration of OCT lag distance for the monitoring of the laser weld depth*, Procedia CIRP, 2026-08 | `10.1016/j.procir.2026.07.100` | Autonomous calibration: focal-distance recognition, scanner-head/OCT synchronisation and lag-distance extraction run iteratively with no manual intervention, faster than human process development. |
| 3 | Pordzik, Reinheimer, Möbus & Seefeld, *Enhancement of OCT signal interpretability in deep penetration laser welding of aluminum*, J. Adv. Joining Processes, 2026-02 | `10.1016/j.jajp.2026.100385` | On-line X-ray next to OCT; 3-D keyhole shapes clustered into archetypes that correlate with the OCT point distribution beyond the mere keyhole depth. |
| 4 | Ma, Lyu, Wang, Hoe, Luo, Deng, Shu, Jiang & Wang, *Online monitoring and process knowledge database-based feedback control of penetration depth … coherent optical sensing*, Optics & Laser Technology, 2026-08 | `10.1016/j.optlastec.2026.116093` | Empirical-mode decomposition on the coherent keyhole-depth trace plus a process-knowledge database closes the loop; monitoring-control latency 0.2–0.4 s. |
| 5 | He, Shu, Li, Jiang, Geng & Deng, *Penetration depth monitoring in laser welding via end-to-end deep learning with a spatial–intensity representation of optical coherence tomography*, Optics & Laser Technology, 2026-10 | `10.1016/j.optlastec.2026.116583` | End-to-end deep learning on a spatial–intensity representation of OCT (the snapshot carries the title and metadata, no abstract). |
| 6 | Shen, Zhang, Lan & Yang, *Robust OCT-based weld-depth estimation in laser welding using spatial-temporal context and axial evidence*, Optics Express, 2026-10 | `10.1364/oe.618704` | Depth from degraded B-scans (keyhole instability, spatter, multiple reflections): MAE 106.548 µm, RMSE 141.168 µm, R² 0.9738 on 21 labelled B-scans. |
| 7 | Yao, Zhang, Zhu, Bian & Yang, *Signal enhancement for OCT weld-depth monitoring via adaptive maximum intensity projection*, SPIE High-Power Laser Materials Processing XV, 2026-03 | `10.1117/12.3079846` | Adaptive maximum intensity projection: a closed-form window rule trades SNR against temporal responsiveness and updates online. |
| 8 | Ding, Zhang, Zhu, Bian & Yang, *Real-time laser weld depth sensing with deep learning trained on paired OCT and metallography cross sections*, SPIE High-Power Laser Materials Processing XV, 2026-03 | `10.1117/12.3079832` | Pixel-level, longitudinally registered OCT/metallography pairs supervise a lightweight Transformer — the labels are cross-sections, the signal is OCT. |
| 9 | Li, Zhang, Gu, Zhu, Bian & Yang, *Needle-beam OCT with diffractive phase design for real-time keyhole depth measurement in laser welding*, SPIE High-Power Laser Materials Processing XV, 2026-03 | `10.1117/12.3079617` | A needle-shaped OCT beam from a multi-level diffractive phase plate extends the depth of focus so the keyhole bottom stays visible without refocusing. |
| 10 | Xie, Ma, Zhang, Wang, Li, Hu, Yan, Fu & Yu, *Keyhole morphology monitoring in laser welding using optical coherence tomography*, Chinese Optics Letters 23, 2025-03 | `10.3788/col202523.031201` | Scanned OCT reconstructs keyhole morphology; the keyhole lag behind the beam grows proportionally with welding speed, on steel and aluminium alike. |
| 11 | Zhang & Yang, *Online perception for penetration depth of laser welding based on OCT-longitudinal metallographic registration (invited)*, Infrared and Laser Engineering 55(3), 2026-03 | `10.3788/IRLA20250589` | The journal version of the OCT-longitudinal-metallography registration idea: dense, continuous labels instead of sparse cross-sections (the snapshot carries no abstract). |
| 12 | Lin, Xie, Ma, Zhang, Pan, Fu & Yu, *Laser Welding Online Monitoring Method Based on Dual-Channel OCT*, Chinese Journal of Lasers 53(16), 2026-08 | `10.3788/cjl251418` | Two OCT channels monitor the weld online in one setup (the snapshot carries the title and metadata, no abstract). |

### General cutting-edge welding (10 papers)

These are not OCT papers. They are in the corpus under `application/other`
because they fix the process regimes, the defect physics and the neighbouring
modalities the frontier box on the simulation page talks about.

| # | Paper (authors, venue, date) | DOI | One-line relevance |
|---|---|---|---|
| 13 | Klaiber, Schwarzkopf, Stambke, Jahn, Neudeck & Michalowski, *Low-latency seam localization for narrow-gap laser welding on industrial edge hardware*, Optics & Laser Technology, 2026-10 | `10.1016/j.optlastec.2026.116735` | STDC-Net segmentation plus stateful sub-pixel tracking: 22.2 µm RMS seam error, inside a 5.00 ms inter-frame budget at 200 frames/s, by offline replay — no closed loop. |
| 14 | Klaiber, Hartmann, Hermani, Jahn & Michalowski, *Multimodal sensor fusion with SWIR imaging and audio for inline gas-tightness monitoring in laser-welded bipolar plates*, Optics & Laser Technology, 2025-06 | `10.1016/j.optlastec.2025.113441` | SWIR images plus airborne audio in recurrent nets: 96 % gas-tightness classification and 47 % fewer pressure-drop tests. |
| 15 | Meng, Bachmann, Yang & Rethmeier, *Universal physics-informed machine learning framework for the prediction of porosity defects in high-power laser beam welding with different metallic materials*, J. Laser Appl. 38, 2026-10 | `10.2351/7.0002164` | Dimensionless physical features (Stokes number, keyhole aspect ratio) predict porosity across Al and steel with a general RMSE of 1.35. |
| 16 | Meena, Lassila, Lönn, Salomonsson, Wang, Nielsen & Bayat, *Effect of sheet-thickness ratio on fluid flow and keyhole dynamics in laser wobble lap welding of AA1050 aluminum*, J. Adv. Joining Processes, 2026-08 | `10.1016/j.jajp.2026.100426` | The battery-tab interface position (1–3, 1.5–2.5, 2–2 mm) decides melt-pool convection and keyhole stability — the joint geometry WeldScope's scenarios model. |
| 17 | Aryan, Orr, Hetrick, Zhang & Zhang, *Experimental and computational study of temperature- and angle-dependent laser absorption in keyhole welding of copper along non-linear paths*, J. Mater. Process. Technol., 2026-03 | `10.1016/j.jmatprotec.2026.119292` | Copper absorptivity from temperature- and angle-dependent Fresnel relations in a VOF + ray-tracing solver, validated on hairpin welds along an elliptical path. |
| 18 | Chetan, Courtois, Cadiou, Carin, Nain, Machi & Ferreira, *Unified model integrating level set and modified ray-tracing methods for laser welding simulation*, J. Laser Appl., 2026-07 | `10.2351/7.0002060` | Level-set free surface and ray tracing in one temporal solver: 3-D keyhole and melt pool, and a prediction of porosity formation. |
| 19 | Yan, Hou, Wu, Wang, Gao, Lu & Zhang, *Numerical investigation of keyhole dynamics, molten pool flow, and bubble evolution in oscillating laser welding of Ti–6Al–2Zr–1Mo–3Nb alloy*, J. Mater. Process. Technol., 2026-10 | `10.1016/j.jmatprotec.2026.119558` | Beam oscillation changes bubble fate: zigzag and circular oscillation widen the keyhole opening (7.65 and 10.96 mm²) against 3.55–5.13 mm² for linear welding. |
| 20 | Tao, Gao, Li, Deng, Wang & Zhang, *Numerical simulation of audible sound generation from keyhole dynamics in oscillation laser welding of Ti-6Al-4V alloy*, Welding in the World, 2026-04 | `10.1007/s40194-026-02443-w` | Sound as an indirect keyhole proxy: the audible signal is generated by keyhole dynamics and attenuates with depth (the snapshot carries no abstract). |
| 21 | Solovev, Klokov, Krasnov & Sokolov, *Advancing Defect Detection in Laser Welding: A Machine Learning Approach Based on Spatter Feature Analysis*, Sensors 26(6), 2026-03 | `10.3390/s26061825` | IR thermography plus physically interpretable spatter features, a hybrid CNN-transformer, mAP 0.85 for multi-label defect detection on 09G2S pipeline steel. |
| 22 | Aminzadeh, Karganroudi, Omidi, Barka & El Ouafi, *Data-driven porosity monitoring in aluminum laser welding: integration of high-speed imaging and machine learning*, Optics & Laser Technology, 2025-12 | `10.1016/j.optlastec.2025.114545` | High-speed imaging plus ML for porosity in aluminium laser welding — camera-based, cross-section-labelled (the snapshot carries no abstract). |

**Reading rule.** Where the table says "the snapshot carries no abstract", the
entry is title-level only: the corpus records the paper's metadata, and this
page claims nothing about its content beyond the title. Where a number appears
in the table, it is printed in that paper's abstract as the snapshot carries it.
A snapshot record carries `title`, `authors`, `date`, `category`, `subcategory`,
`venue`, `url` and `abstract`, and **no volume, no issue, no page range and no
full text**: the volumes in the citations above (the `Procedia CIRP 143` of
paper 2, the `J. Laser Appl. 38` of paper 15, the `55(3)` of paper 11) are
Crossref/OpenAlex metadata given as context, never a snapshot verification, and
**no abstract on this page states an OCT axial resolution, a measuring range or
a wavelength**, so nothing here grounds a resolution figure.

### Verification of the two Dib 2026 entries

Rows 1 and 2 are the frontier papers the ledger quotes, so they were rechecked
field by field against the embedded snapshot — the same recheck as
`docs/literature.md` §"Verification of the named entries":

| Field | Dib & Demir 2026, `10.1016/j.jajp.2026.100396` | Dib, Maggioni, Colombo & Demir 2026, `10.1016/j.procir.2026.07.100` |
|---|---|---|
| DOI | resolves in `docs/oct-research/papers.json` (J. Adv. Joining Processes, 2026-03) | resolves in the snapshot (Procedia CIRP, 2026-08) |
| Volume / pages | not carried by the snapshot — a record has no volume, issue or page field | not carried; the `143` of the citation is Crossref metadata, given as context |
| Axial resolution | not stated in the abstract (nor a measuring range, nor a wavelength) | not stated in the abstract |
| Evidence text | the abstract prints the 34 µm OCT beam, the 40 µm / 285 µm core and ring foci, the 5 mm EN AW-1050 plate and the 800 mm/s, so `sensor.oct_spot_um` = 34 µm is `sourced` | the abstract describes the autonomous extraction — focal-distance recognition, scanner-head/OCT synchronisation, no manual intervention — and prints no tolerance and no lag distance, so `oct.lag_calibration_tolerance_um` = 15 µm stays `assumption` |

No number on this page changed. The only labels the recheck moved anywhere in
the corpus were Sokolov 2020's, in `config/sources.json` and
`docs/literature.md`: nine entries whose figures that abstract does not print
went from `sourced` to `assumption`, values untouched.

## TRUMPF: authors and patent publications

The frontier is not only academic. The industrial side of it — the
line-scan/histogram geometry, the vapour-capillary measurement, the measurement
setup — is published as patent literature, and several authors of the papers
above appear on it.

**TRUMPF authors in the corpus.** The embedded snapshot records authors but no
affiliations, so the company attribution follows `docs/plan-frontier.md` and the
inventor lists below, which overlap with the author lists of the two
`Klaiber et al.` papers:

| Paper | DOI | Authors named as TRUMPF authors |
|---|---|---|
| Klaiber et al. 2026, seam localization on edge hardware | `10.1016/j.optlastec.2026.116735` | Martin Stambke, Andreas Jahn, Sebastian Neudeck |
| Klaiber et al. 2025, SWIR + audio gas-tightness | `10.1016/j.optlastec.2025.113441` | Jan-Patrick Hermani, Andreas Jahn |

**Patent publications** (publication number, publication date, inventors). They
are **not** in the embedded corpus — a patent publication has no DOI and no
peer review, so it can never be a `sourced` ledger entry. They are listed
because they show which measurement geometries an industrial OCT weld-depth
vendor is claiming, not because WeldScope takes a number from them:

| Publication | Date | Inventors | Subject |
|---|---|---|---|
| WO2025088106A1 | 2025-05-01 | Jakob von Essen, Jan-Patrick Hermani | line scans, height profile, deepest point, histogram/percentile |
| WO2026052430A1 | 2026-03-12 | Jan-Patrick Hermani, Jakob von Essen, Kai Rösch | vapour-capillary measurement, parallel/offset scans |
| WO2026052460A1 | 2026-03-12 | Jakob von Essen, Marcel Beck | measurement geometry for the penetration depth |
| WO2026087268A1 | 2026-04-30 | Philipp Scheible, Patrick Haug, Nicolai Speker, Tim Hesse | longitudinal line scan → measurement position |
| US20260316180A1 | 2026-10-15 | Jakob von Essen, Jan-Patrick Hermani | sliding intensity-weighted average, percentile/histogram |

Naming TRUMPF here is provenance, nothing else: the site and the presets stay
vendor-neutral (`config/presets/` names a sensor *class*, not a brand), no
vendor figure is a WeldScope measurement, and no patent is implemented.

## What WeldScope takes from the frontier

Almost nothing, on purpose. The papers are 2025–2026 process and monitoring
work; WeldScope is a model-level simulation with a synthetic demo. What is
defensible is a small set of numbers, and each one is in `config/sources.json`
with its kind:

| Ledger key | Value | Kind | DOI |
|---|---|---|---|
| `sensor.oct_spot_um` | 34 µm | `sourced` | 10.1016/j.jajp.2026.100396 |
| `edge.seam_localization_ms` | 5.00 ms at 200 frames/s | `sourced` | 10.1016/j.optlastec.2026.116735 |
| `edge.seam_rms_error_um` | 22.2 µm | `sourced` | 10.1016/j.optlastec.2026.116735 |
| `oct.shen_mae_um` | 106.548 µm | `sourced` | 10.1364/oe.618704 |
| `oct.shen_rmse_um` | 141.168 µm | `sourced` | 10.1364/oe.618704 |
| `control.ma_latency_min_s` / `control.ma_latency_max_s` | 0.2 s / 0.4 s | `sourced` | 10.1016/j.optlastec.2026.116093 |
| `fusion.gas_tightness_accuracy_pct` | 96 % | `sourced` | 10.1016/j.optlastec.2025.113441 |
| `ml.porosity_rmse` | 1.35 | `sourced` | 10.2351/7.0002164 |
| `ml.defect_map` | 0.85 | `sourced` | 10.3390/s26061825 |
| `oct.lag_calibration_tolerance_um` | 15 µm | `assumption` | 10.1016/j.procir.2026.07.100 (cited; the snapshot abstract states no tolerance) |
| `oct.zhang_rmse_um` / `_mae_um` / `_aline_rate_hz` | 59 µm / 146 µm / 34,133 A-lines/s | `assumption` | 10.3788/IRLA20250589 (cited; the snapshot abstract is empty) |
| `modality.multi_camera_mae_mm` | 0.041 mm | `assumption` | — (adjacent ML-only work, no DOI in the snapshot; see `docs/modality-audit.md`) |
| `modality.pinn_mae_mm` | 0.1136 mm | `assumption` | — (same) |
| `modality.multitask_error_mm` | 1.79 mm | `assumption` | — (same) |
| `modality.transfer_multisensor_mae_mm` | 0.049 mm | `assumption` | — (same) |

The `assumption` rows are the honest half of the table: a number that the
snapshot's abstract does not print, or a number from a paper that is not in the
snapshot at all, is carried as a labelled assumption and **not** as a
corpus-verified constant. None of the rows is a WeldScope measurement, and none
of them is used to predict a weld penetration.

### A frontier term now in the model: temperature-dependent absorptivity

Aryan et al. 2026 (`10.1016/j.jmatprotec.2026.119292`) resolves copper
absorptivity as a function of temperature and angle in a VOF + ray-tracing
solver. WeldScope does **not** implement that solver. It takes only the idea and
carries a labelled small-signal slope:

`A(T) = A0 * (1 + 0.0003 * (T - 20 degC))`, ledger key
`laser.absorptivity_temp_coeff_1_k`, kind `assumption`. The paper prints no
coefficient in the snapshot, so this is a model choice, not a measured optical
constant. The model still has no angle-resolved Fresnel law, no multiple
reflections and no plume chemistry; the separate scalar incidence projection
below is geometric, not an angle-resolved absorption law. It changes the modelled
keyhole depth and melt-pool depth; it is not a calibration and predicts no weld
penetration.


### A second adopted term: scalar incidence projection

Aryan et al. 2026 also reports angle-dependent absorption along non-linear
paths. WeldScope does **not** implement the VOF + ray-tracing solver. It carries
a second, smaller labelled term: delivered power scales by `cos(theta)`, clamped
at zero, with `theta` the modelled incidence angle on the local normal
(`Station2DConfig::beam_incidence_rad`, default `0`). This is a scalar geometric
projection on an axisymmetric field — not a Fresnel law, not an angle-resolved
ray trace and not a measured path angle. A diagnostic example
(`crates/multiphysics/examples/validate_angle.rs`) shows the modelled keyhole
falling from `0.088 mm` at normal incidence to `0.000 mm` at `75 deg`; that is a
diagnostic of one labelled model choice, not a calibration and predicts no weld
penetration.


## What this page does not claim

* **Not a measurement.** No A-scan, no B-scan, no cross-section and no sensor
  trace on this page is WeldScope's. The demo is synthetic.
* **Not implemented.** Adaptive maximum intensity projection, axial-evidence
  retrieval, needle-beam optics, OCT/metallography registration and autonomous
  lag calibration are *published methods*. WeldScope's depth extractor is a
  gated peak search with a background-subtracted, percentile-style profile; the
  frontier methods are candidates, not features.
* **Not a calibration.** Quoting a 106 µm MAE next to a simulated trace does not
  give that trace an accuracy. WeldScope is not calibrated against any
  cross-section.
* **No predicted weld penetration.** Nothing here, and nothing in the ledger,
  predicts how deep a weld will go.
