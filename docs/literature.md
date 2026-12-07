# Literature grounding for WeldScope

WeldScope is an in-process OCT weld-quality monitor (system class: Precitec
IDM / IPG). The design claims below are grounded in the peer-reviewed
empirical literature on OCT for laser welding. All entries are verified
(DOIs resolve; metadata from OpenAlex/Crossref); the full machine-readable
corpus lives in the sibling repo
[`oct-research`](https://github.com/tobias-weiss-ai-xr/oct-research)
(`papers.yaml`, category `application/other`), which also exports the
concept knowledge graph used for the mappings in this document.

**Embedded corpus: `docs/oct-research/`** — a byte-exact snapshot of
`oct-research` at commit `ccea559bb53e87d36716f49f70aba3f8e1d5ea15`, MIT
License (the `LICENSE` and an attribution line travel with it); 1593 curated
papers + 59 concepts, including the 2025–2026 frontier refresh below;
the generated files are read-only
(`python scripts/kg/snapshot.py --check` exits 1 when the snapshot is stale,
`python scripts/kg/extract.py` writes the concept table into
`docs/kg/concepts.md`). Nothing in it is regenerated here, and nothing in it
is a weld recipe, real sensor data or silicon — the corpus grounds concepts
and orders of magnitude, the simulator produces the signals.

## Why synthetic data (verified, cited)

> "Public in-process weld-OCT data does not exist."

Confirmed as of 2026-09 across arXiv, OpenAlex, Zenodo and GitHub: every
empirical group records in-process coaxial/scanning OCT data with proprietary
industrial systems, and **none publishes the raw recordings**. The Feldman JLA
2020 battery-tab study (Sokolov et al.); the Fraunhofer IFSW cluster
(Stadter/Schmoeller et al.); the JLU/GSI copper-scanning work (Will et al.) —
all keep data in-house. The simulator is therefore the only tractable source
of physically consistent spectra, which is exactly what `crates/sim` provides.

## Verified bibliography (empirical OCT-for-welding)

### Keyhole depth measurement — coaxial OCT (Fraunhofer IFSW / JLA cluster)
- **Boley, Fetzer, Weber & Graf.** "Statistical evaluation method to determine
  the laser welding depth by optical coherence tomography."
  *Optics and Lasers in Engineering*, 2019. doi:10.1016/j.optlaseng.2019.03.014
  → percentile filtering on Poisson-weighted noise classification; mean depth
  error <5% vs metallography. **Anchors WeldScope's percentile-style depth
  extraction and pene_ratio.**
- **Mittelstädt et al.** "Novel approach for weld depth determination … deep
  penetration welding of aluminum and steel." *J. Laser Appl.*, 2019.
  doi:10.2351/1.5082263 → frequency distribution of OCT data has a local
  maximum that correlates with keyhole depth (esp. aluminium). **Anchors
  sub-pixel/peak-shape extraction in `crates/core`.**
- **Stadter, Schmoeller et al.** "Process control and quality assurance in
  remote laser beam welding by optical coherence tomography." *J. Laser
  Appl.*, 2019. doi:10.2351/1.5096103 (OA) → coaxial integration, angular /
  temperature dependence, seam tracking by measuring lines ahead of the
  process zone. **Anchors the coaxial geometry and `seam tracking` concept.**
- **Schmoeller et al.** "Inline weld depth measurement for high brilliance
  laser beam sources…" *J. Laser Appl.*, 2019. doi:10.2351/1.5096104 (OA) →
  OCT measuring spot ≈50 µm vs 55 µm single-mode process spot; Al vs Cu
  signal behaviour. **Anchors measurement-geometry assumptions.**
- **Stadter et al.** "Real-time prediction of quality characteristics … OCT
  and machine learning." *J. Laser Appl.*, 2020. doi:10.2351/7.0000077 →
  ML correlates keyhole-depth signal with weld-seam surface quality on Al, Cu,
  galvanized steel. **Anchors `crates/ai` verdict from depth-trace features.**
- **Xie, Wang et al.** "An Efficient Method for Laser Welding Depth
  Determination Using Optical Coherence Tomography." *Sensors*, 2023.
  doi:10.3390/s23115223 (OA) → DBSCAN noise removal + percentile filter; <5%
  error. **Anchors an alternative depth path (denoise → percentile).**

### Battery-tab / remote laser welding (Precitec ecosystem, ARM lasers)
- **Sokolov, Franciosa et al.** "Applying optical coherence tomography for
  weld depth monitoring … battery tab connectors." *J. Laser Appl.*, 2020.
  doi:10.2351/7.0000336 → Al 1050 foil 450 µm + Ni-plated Cu 300 µm lap joint;
  ARM laser; TwinTec dual-beam OCT (keyhole bottom + surface reference);
  "keyhole mapping" improves accuracy 0.22 → 0.11 mm. **Directly validates
  WeldScope's battery-connector use case and its ~sub-100 µm regime.**
  *Verified against the snapshot:* the record carries the paper's **abstract
  and no full text**. Of the figures the ledger takes from it, that abstract
  prints the two foils, the 0.22 → 0.11 mm error and the 20 µm window, and prints
  **no welding speed, no power level and no penetration depth** — so the ledger
  entries that carry those figures are `assumption`, not `sourced`. Details in
  [Verification of the named entries](#verification-of-the-named-entries-sokolov-2020-brezan-2023-dib-2026).
- **Sokolov et al.** "Keyhole mapping to enable closed-loop weld penetration
  depth control…" *J. Laser Appl.*, 2020. doi:10.2351/7.0000086 (OA) →
  closed-loop penetration-depth control; decouples heat input (in-plane) from
  penetration (out-of-plane). **Anchors the `incomplete penetration` defect
  class and closed-loop concept.**
- **Brežan, Franciosa, Jezeršek et al.** "Fusing optical coherence tomography
  and photodiodes…" *J. Laser Appl.*, 2023. doi:10.2351/7.0000803 (OA) →
  40 kHz acquisition; OCT penetration depth + plasma/back-reflection
  photodiodes; 87% classification of weld scenarios. **Anchors the 100 kHz
  frame-rate target and confirms sensor-fusion headroom.**
  *Verified against the snapshot:* the abstract prints the 0.2 mm Cu foil, the
  2 mm Al 1050 plate, the 40 kHz acquisition and the 87 % accuracy; it states
  **no axial resolution, no measuring range and no wavelength**, so the preset
  built on that 40 kHz leaves those three fields at 0 rather than inventing
  them. Its volume (`35`) is Crossref metadata, not a snapshot field.

### Scanning OCT / melt-pool fluctuations (JLU/GSI, copper)
- **Will, Jeron, Hoelbling et al.** "In-Process Analysis of Melt Pool
  Fluctuations with Scanning Optical Coherence Tomography for Laser Welding
  of Copper." *Micromachines*, 2022. doi:10.3390/mi13111937 (OA) → scanned
  beam separates keyhole/melt-pool; fluctuation feature classifies weld
  status (heat-conduction / stable / unstable deep penetration); spatter
  linkage. **Anchors `spatter_rate`, `humping_index`, and defect↔oscillation
  coupling.**
- **Will, Massieu Garcia et al.** "Algorithms for Weld Depth Measurement …
  Scanning OCT." *Micromachines*, 2022. doi:10.3390/mi13122243 (OA) →
  seven depth pipelines; **intensity accumulation** most accurate for
  scanning lines. **Grounds a second depth extractor in `crates/features`.**

### Inline coherent imaging (high-speed OCT) & X-ray validation
- **Webster et al.** "Automatic laser welding and milling with in situ inline
  coherent imaging." *Optics Letters*, 2014. doi:10.1364/ol.39.006217 (OA) →
  ICI at 312 kHz line rate, µs capture, kW-class keyhole welding, adaptive
  control. **Upper bound for the real-time budget.**
- **Fleming, Clark, Fan et al.** "Synchrotron validation of inline coherent
  imaging for tracking laser keyhole depth." *Additive Manufacturing*, 2023.
  doi:10.1016/j.addma.2023.103798 (OA) → ICI vs synchrotron X-ray: >80% of
  depth samples within ±14 µm; keyhole-sidewall collapse → bubble/pore
  pinch-off; outliers from multiple reflections. **Grounds the `pore` defect
  physical mechanism and error bounds.**

### Polymer / glass (adjacent applications, strength of the modality)
- Schmitt et al., *Physics Procedia*, 2014. doi:10.1016/j.phpro.2014.08.055.
- Kim et al., *IEEE Access*, 2018. doi:10.1109/access.2018.2882527 (OA) —
  860 nm SD-OCT for weld-boundary + porosity in laser transmission welding.

### Process physics, control and cell safety (grounding the e2e model)
The papers below are real and resolved (Crossref), but — with the single
exception of Dib et al. 2026, which the embedded snapshot now carries — they
are **not** part of the embedded snapshot, so their DOIs live in `config/sources.json`
and are quoted here as well. The OCT-KG gate accepts a DOI that is either in
the corpus or in the ledger; in the ledger these papers are carried as
`assumption` (or `derived` where the arithmetic is shown), never as `sourced`,
so no corpus-verification claim is made for them. Each entry states the one number the model takes from it.

- **Kroos, Schuöcker & Fischer.** "Dynamic behaviour of the keyhole in laser
  welding." *J. Phys. D: Appl. Phys.* 26 (1993) 022, doi:10.1088/0022-3727/26/3/022 → capillary collapse time
  tau = sqrt(r0^3 rho / gamma) = 5.5e-5 s for r0 = 100 um, rho = 2700 kg/m^3,
  gamma = 0.9 N/m. **Anchors `keyhole.collapse_time_s`.**
- **Semak.** "Dynamics of penetration depth during laser welding." *ICALEO*
  (1994), doi:10.2351/1.5058872 → keyhole growth speed v* ~ P^(1/4); the absolute 1.5-15 m/s band is
  not corroborated inside the snapshot and stays a labelled assumption.
  **Anchors `plant.depth_exponent_p` (0.25) and the growth band.**
- **Schmoeller et al.** "Inline Weld Depth Evaluation and Control Based on OCT
  Keyhole Depth Measurement and Fuzzy Control." *Processes* 10 (2022) 1422, doi:10.3390/pr10071422 →
  OCT cadence 6 ms, laser step response 24 ms, power offset -30 W, mean
  deviation 1.7-6.1 % on EN AW-6082. **Anchors `control.*` and `laser.*`.**
- **Kaufmann et al.** "Seam Properties of Overlap Welding Strategies from
  Copper to Aluminum Using Green Laser Radiation for Battery Tab Connections
  in Electric Vehicles." *Materials* 16 (2023) 1069, doi:10.3390/ma16031069 → T_crit 65 °C at 20 mm
  from the weld. **Anchors `cell.tcrit_c`.**
- **Dib et al.** "Depth monitoring protocol for OCT in laser welding with
  single-mode core and ring beam configurations." *J. Adv. Joining Processes*
  (2026), doi:10.1016/j.jajp.2026.100396 → OCT spot 34 um, aligned to the laser. **Anchors
  `sensor.oct_spot_um`.** Inside the snapshot since the 2025–2026 refresh, so
  the entry is now `sourced` (it was `derived` while the DOI sat outside it).
- **Harati & Kah.** "Laser welding of aluminum battery tab to variable Al/Cu
  busbars in Li-ion battery joint." *AIMS Materials Science* 9 (2022) 1053, doi:10.3934/matersci.2022053 →
  >120 °C for 4 s is the cell-safety statement; tab welding at 142-175 mm/s.
  **Anchors `cell.t_probe_c` and `cell.t_probe_hold_s`.**
- **Kumar et al.** "In-depth evaluation of laser welding of thick busbar to
  21700 Li-ion cell terminal." *J. Mater. Res. Technol.* (2024), doi:10.1016/j.jmrt.2024.10.012 → 0.9 mm
  busbar on a 0.3 mm terminal, ~63 % of the bottom sheet penetrated; full
  penetration leads to electrolyte leakage and thermal runaway. **Anchors
  `joint.busbar.*`.**
- **Zwicker et al.** "Automotive battery pack manufacturing — a review of
  battery to tab joining." *J. Adv. Joining Processes* 2 (2020) 100017, doi:10.1016/j.jajp.2020.100017 →
  architecture of the tab-to-busbar joints the scenarios model.
- **Grajczak et al.** "Mechanisms of Increasing Weld Depth during Temporal
  Power Modulation in High-Power Laser Beam Welding." *Adv. Eng. Mater.*
  (2024), doi:10.1002/adem.202401386 → power-modulation band 50-200 Hz, keyhole inertia. **Anchors
  `powermod.*`.**
- **Wright, Webster & Fraser.** "Fully-automatic laser welding and
  micro-sculpting with universal inline coherent imaging."
  arXiv:1404.4419 → ICI closed loop reported at tens of microseconds; the
  18 us loop response is the model's assumption, not the paper's number.
  **Anchors `ici.loop_response_s`.**

## 2025-2026 frontier

The embedded snapshot carries a second wave of welding papers: 2025–2026 work on
OCT depth extraction, on the measurement geometry, and on the neighbouring
modalities. Full tables, the TRUMPF author/patent side and the reading rules live
in `docs/frontier-welding.md`; the modality verdict (OCT is not superseded, ML
augments it) is audited in `docs/modality-audit.md`. **Nothing in this section is
a measurement by WeldScope, and none of it is a predicted weld penetration** —
these are other groups' published numbers, quoted with their DOI.

### OCT and in-process depth

- **Dib & Demir.** "Depth monitoring protocol for OCT in laser welding with
  single-mode core and ring beam configurations." *J. Adv. Joining Processes*
  (2026), doi:10.1016/j.jajp.2026.100396 → 34 µm OCT beam aligned to a 40 µm
  core / 285 µm ring fibre laser on 5 mm EN AW-1050; keyhole depth followed up to
  800 mm/s; fine alignment is the sensitivity. **Anchors `sensor.oct_spot_um`
  (`sourced`).**
- **Dib, Maggioni, Colombo & Demir.** "Autonomous calibration of OCT lag
  distance for the monitoring of the laser weld depth." *Procedia CIRP* 143
  (2026), doi:10.1016/j.procir.2026.07.100 → autonomous lag calibration:
  focal-distance recognition, scanner-head/OCT synchronisation and lag-distance
  extraction without manual intervention.
- **Pordzik, Reinheimer, Möbus & Seefeld.** "Enhancement of OCT signal
  interpretability in deep penetration laser welding of aluminum." *J. Adv.
  Joining Processes* (2026), doi:10.1016/j.jajp.2026.100385 → on-line X-ray next
  to OCT; archetypical 3-D keyhole shapes correlate with the OCT point
  distribution beyond the keyhole depth.
- **Ma, Lyu, Wang et al.** "Online monitoring and process knowledge
  database-based feedback control of penetration depth during laser welding
  using coherent optical sensing." *Optics & Laser Technology* (2026),
  doi:10.1016/j.optlastec.2026.116093 → empirical-mode decomposition plus a
  process-knowledge database close the loop on a coherent depth trace; total
  monitoring-control latency 0.2–0.4 s. **Anchors `control.ma_latency_min_s` /
  `control.ma_latency_max_s` (`sourced`).**
- **He, Shu, Li et al.** "Penetration depth monitoring in laser welding via
  end-to-end deep learning with a spatial–intensity representation of optical
  coherence tomography." *Optics & Laser Technology* (2026),
  doi:10.1016/j.optlastec.2026.116583 → end-to-end DL on a spatial–intensity
  representation of OCT (metadata only in the snapshot: no abstract).
- **Shen, Zhang, Lan & Yang.** "Robust OCT-based weld-depth estimation in laser
  welding using spatial-temporal context and axial evidence." *Optics Express*
  (2026), doi:10.1364/oe.618704 → depth trajectories from degraded B-scans: MAE
  106.548 µm, RMSE 141.168 µm, R² 0.9738 on 21 labelled B-scans. **Anchors
  `oct.shen_mae_um` / `oct.shen_rmse_um` / `oct.shen_r2` (`sourced`).**
- **Yao, Zhang, Zhu, Bian & Yang.** "Signal enhancement for OCT weld-depth
  monitoring via adaptive maximum intensity projection." *SPIE High-Power Laser
  Materials Processing XV* (2026), doi:10.1117/12.3079846 → a closed-form
  adaptive MIP window trades SNR against temporal responsiveness.
- **Ding, Zhang, Zhu, Bian & Yang.** "Real-time laser weld depth sensing with
  deep learning trained on paired OCT and metallography cross sections." *SPIE*
  (2026), doi:10.1117/12.3079832 → pixel-level longitudinal OCT/metallography
  pairs supervise a lightweight Transformer.
- **Li, Zhang, Gu et al.** "Needle-beam OCT with diffractive phase design for
  real-time keyhole depth measurement in laser welding." *SPIE* (2026),
  doi:10.1117/12.3079617 → a needle-shaped beam from a diffractive phase plate
  extends the depth of focus, so the keyhole bottom stays visible without
  refocusing.
- **Xie, Ma, Zhang et al.** "Keyhole morphology monitoring in laser welding
  using optical coherence tomography." *Chinese Optics Letters* 23 (2025),
  doi:10.3788/col202523.031201 → scanned OCT reconstructs the keyhole; the
  keyhole lag behind the beam grows with welding speed.
- **Zhang & Yang.** "Online perception for penetration depth of laser welding
  based on OCT-longitudinal metallographic registration (invited)." *Infrared and
  Laser Engineering* 55(3) (2026), doi:10.3788/IRLA20250589 → journal version of
  the OCT-longitudinal-metallography registration (metadata only in the
  snapshot: no abstract, so the entry is `assumption`, not `sourced`).
- **Lin, Xie, Ma et al.** "Laser Welding Online Monitoring Method Based on
  Dual-Channel OCT." *Chinese Journal of Lasers* 53(16) (2026),
  doi:10.3788/cjl251418 → two OCT channels in one online setup (metadata only).

### General cutting-edge welding (process, defects, other modalities)

- **Klaiber, Schwarzkopf, Stambke et al.** "Low-latency seam localization for
  narrow-gap laser welding on industrial edge hardware." *Optics & Laser
  Technology* (2026), doi:10.1016/j.optlastec.2026.116735 → 22.2 µm RMS seam
  error inside a 5.00 ms inter-frame budget at 200 frames/s, by offline replay
  (no closed loop). **Anchors `edge.seam_localization_ms` /
  `edge.seam_rms_error_um` (`sourced`).**
- **Klaiber, Hartmann, Hermani et al.** "Multimodal sensor fusion with SWIR
  imaging and audio for inline gas-tightness monitoring in laser-welded bipolar
  plates." *Optics & Laser Technology* (2025),
  doi:10.1016/j.optlastec.2025.113441 → 96 % classification, 47 % fewer
  pressure-drop tests. **Anchors `fusion.gas_tightness_accuracy_pct` /
  `fusion.gas_tightness_test_reduction_pct` (`sourced`).**
- **Meng, Bachmann, Yang & Rethmeier.** "Universal physics-informed machine
  learning framework for the prediction of porosity defects in high-power laser
  beam welding with different metallic materials." *J. Laser Appl.* 38 (2026),
  doi:10.2351/7.0002164 → dimensionless features (Stokes number, keyhole aspect
  ratio) predict porosity across Al and steel with a general RMSE of 1.35.
  **Anchors `ml.porosity_rmse` (`sourced`).**
- **Meena, Lassila, Lönn et al.** "Effect of sheet-thickness ratio on fluid flow
  and keyhole dynamics in laser wobble lap welding of AA1050 aluminum." *J.
  Adv. Joining Processes* (2026), doi:10.1016/j.jajp.2026.100426 → the battery-tab
  interface position (1–3 / 1.5–2.5 / 2–2 mm) sets melt-pool convection and
  keyhole stability.
- **Aryan, Orr, Hetrick, Zhang & Zhang.** "Experimental and computational study
  of temperature- and angle-dependent laser absorption in keyhole welding of
  copper along non-linear paths." *J. Mater. Process. Technol.* (2026),
  doi:10.1016/j.jmatprotec.2026.119292 → copper absorptivity from Fresnel
  relations in a VOF + ray-tracing solver, validated on hairpin welds.
- **Chetan, Courtois, Cadiou et al.** "Unified model integrating level set and
  modified ray-tracing methods for laser welding simulation." *J. Laser Appl.*
  (2026), doi:10.2351/7.0002060 → level-set free surface and ray tracing in one
  temporal solver, with a porosity prediction.
- **Yan, Hou, Wu et al.** "Numerical investigation of keyhole dynamics, molten
  pool flow, and bubble evolution in oscillating laser welding of
  Ti–6Al–2Zr–1Mo–3Nb alloy." *J. Mater. Process. Technol.* (2026),
  doi:10.1016/j.jmatprotec.2026.119558 → zigzag and circular oscillation widen
  the keyhole opening (7.65 / 10.96 mm² against 3.55–5.13 mm² linear).
- **Tao, Gao, Li et al.** "Numerical simulation of audible sound generation from
  keyhole dynamics in oscillation laser welding of Ti-6Al-4V alloy." *Welding in
  the World* (2026), doi:10.1007/s40194-026-02443-w → sound as an indirect
  keyhole proxy (metadata only in the snapshot: no abstract).
- **Solovev, Klokov, Krasnov & Sokolov.** "Advancing Defect Detection in Laser
  Welding: A Machine Learning Approach Based on Spatter Feature Analysis."
  *Sensors* 26(6) (2026), doi:10.3390/s26061825 → IR thermography plus spatter
  features with a hybrid CNN-transformer, mAP 0.85. **Anchors `ml.defect_map`
  (`sourced`).**
- **Aminzadeh, Karganroudi, Omidi, Barka & El Ouafi.** "Data-driven porosity
  monitoring in aluminum laser welding: integration of high-speed imaging and
  machine learning." *Optics & Laser Technology* (2025),
  doi:10.1016/j.optlastec.2025.114545 → high-speed imaging plus ML for porosity
  (metadata only in the snapshot: no abstract).

### What the frontier does and does not change here

* It changes **which numbers the ledger may call `sourced`**: the Dib 2026 and
  Klaiber 2026 DOIs are inside the snapshot now, so `sensor.oct_spot_um` and
  `edge.seam_localization_ms` moved from `derived`/`assumption` to `sourced`
  with a quoted evidence line. Nothing else moved.
* It adds **adjacent, non-model numbers** as `assumption` entries — the
  camera/ML penetration errors compared in `docs/modality-audit.md`, and the
  figures whose abstract the snapshot does not carry. They are context, never
  model constants, and never a `sourced` claim the corpus cannot back.
* It does **not** turn any of this into a WeldScope measurement, a calibration
  or an implemented method: adaptive MIP, axial-evidence retrieval, needle-beam
  optics, OCT/metallography registration and autonomous lag calibration stay
  published methods, listed as candidates.
* The **TRUMPF patent publications** (WO2025088106A1, WO2026052430A1,
  WO2026052460A1, WO2026087268A1, US20260316180A1) are inventor side of the same
  frontier. They are not in the corpus — a patent publication has no DOI and no
  peer review — so no entry cites one and no number is taken from them; the
  table is in `docs/frontier-welding.md`.

## Material and thermal constants

The reduced-order thermal/melt model behind the physical mode
(`docs/design-fpga-ai.md` §21) needs material data, and **the embedded corpus
snapshot prints no material property value**: no abstract in
`docs/oct-research/papers.json` gives a number for a density, a thermal
conductivity, a specific heat, a melting point, a latent heat or an absorptivity
(Aryan et al. 2026, doi:10.1016/j.jmatprotec.2026.119292, *computes* copper
absorptivity from temperature- and angle-dependent Fresnel relations but prints
no value in its abstract), and the
papers that do report the joint geometry (Sokolov 2020,
doi:10.2351/7.0000336; Brežan 2023, doi:10.2351/7.0000803) print no property
values for the Al 1050 and Ni-plated Cu foils they weld.

So every material and optical constant in `config/sources.json` is an
`assumption` with a written `why`: a nominal pure-metal figure, labelled as
such. **None of them is measured, calibrated or claimed for any real foil**,
and none of them implies a predicted weld penetration.

| ledger key | value | status |
|---|---|---|
| `material.al.rho_kg_m3` | 2700 kg/m^3 | nominal density of pure Al — assumption |
| `material.al.k_w_mk` | 235 W/(m K) | nominal conductivity of pure Al, used as a constant — assumption |
| `material.al.cp_j_kgk` | 900 J/(kg K) | nominal specific heat of pure Al — assumption |
| `material.al.melting_c` | 660 degC | pure-Al melting point; alloys melt over a range — assumption |
| `material.al.latent_j_kg` | 3.97e5 J/kg | latent heat of fusion of pure Al — assumption |
| `material.cu.rho_kg_m3` | 8960 kg/m^3 | nominal density of pure Cu — assumption |
| `material.cu.k_w_mk` | 385 W/(m K) | nominal conductivity of pure Cu, used as a constant — assumption |
| `material.cu.cp_j_kgk` | 385 J/(kg K) | nominal specific heat of pure Cu — assumption |
| `material.cu.melting_c` | 1085 degC | pure-Cu melting point — assumption |
| `material.cu.latent_j_kg` | 2.05e5 J/kg | latent heat of fusion of pure Cu — assumption |
| `laser.absorptivity_al` | 0.10 | effective (folded-in) absorptivity of the Al partner — assumption |
| `laser.absorptivity_cu` | 0.05 | effective absorptivity of the Cu partner — assumption |

Two things the corpus *does* support, and only qualitatively: absorption is
material- and wavelength-specific (Schmoeller 2019, doi:10.2351/1.5096104),
and copper couples better at 515 nm than in the near infrared (Beck 2021,
doi:10.3390/app11062655) — which is why the copper absorptivity entry is half
the aluminium one. The numbers themselves are model choices, and the ledger
says so in each entry rather than dressing a handbook figure as a measurement.

### Similar simulation projects

Open-source weld/melt-pool solvers and the numerical weld-pool literature are
the design precedent for the structure of the reduced-order model. They are
cited for **what they teach**, not for constants, and no code is taken from
them (their GPL/LGPL licences attach to their own repositories, not to
WeldScope).

| Project | What it is | What WeldScope adopts | What WeldScope does not adopt |
|---|---|---|---|
| **LaserbeamFoam** (OpenFOAM, GPL-3.0) — <https://github.com/laserbeamfoam/LaserbeamFoam> | OpenFOAM laser ray-tracing plus melt-pool fluid-flow framework for additive manufacturing. | The **physics checklist** such solvers carry, and WeldScope names term by term: absorbed power, phase change with a latent-heat sink, keyhole/recoil, melt pool, spatter and pore mechanisms. | The OpenFOAM dependency and the 3-D VOF solver: not real-time at a 250 kHz A-scan rate, and a CFD stack contradicts the zero-runtime-dependency invariant. |
| **beamWeldFoam** (OpenFOAM, GPL-3.0) — <https://github.com/tomflint22/beamWeldFoam> | OpenFOAM thermal-fluid dynamics solver for advanced manufacturing: beam heat source, melt-pool flow, phase change. | Recoil and melt-pool instability as model *terms*, plus the habit such solvers follow: compare with experiment before trusting a field. | The full VOF/mesh machinery and the calibration claim: WeldScope has no cross-sections to calibrate against. |
| **OptiPuls** (FEniCS, GPL-3.0) — <https://github.com/optipulsproject/python-optipuls> | Numerical model for single-spot pulsed laser beam welding, used to optimise pulse parameters. | The **PDE/energy-balance structure** (conduction + phase change, explicit time stepping) and the parameter-optimisation mindset. | The FEniCS dependency and the pulse-only scope; WeldScope models a continuous seam behind a control loop. |
| **MALAMUTE** (MOOSE, LGPL-2.1, Idaho National Laboratory) — <https://github.com/idaholab/malamute> | MOOSE application for advanced-manufacturing modelling and simulation: a represented melt surface/phase front plus thermo-mechanics. | The **phase-front/level-set idea** for the melt and keyhole boundary, which is why the model carries a melt front as an explicit state instead of a depth multiplier. | The MOOSE dependency, full thermo-mechanics and 3-D resolution. |
| **Schmoeller et al. 2020**, *J. Laser Appl.* 32, 022036, doi:10.2351/7.0000072 | Numerical weld-pool simulation used to improve the accuracy of inline OCT weld-depth measurement; shows that the OCT keyhole depth and the melt-pool depth differ by a melt film below the keyhole. | **Keyhole depth != melt-pool depth**: the model keeps two depths (melt-pool depth from the thermal field, optical keyhole depth from the vapour cavity) and the OCT A-scan observes the second one. | Any claim that WeldScope's agreement with the published anchors is a metallographic calibration like theirs. |
| **Will et al. 2022**, *Micromachines* 13, 2243, doi:10.3390/mi13122243 (in the corpus) | Depth-measurement algorithms for scanning OCT on copper: intensity accumulation in a region of interest, segmentation, rejection of unstable/dark scans. | The **signal-processing structure** (segment, integrate in the ROI, reject unstable scans) the depth extractor follows, and the melt-pool-fluctuation reading (13, 1937, doi:10.3390/mi13111937) already behind the `spatter` scenario. | A reimplementation of their exact algorithms, and any of their measured accuracy figures as WeldScope accuracy. |
| **Webster 2012** (ICI, CLEO 2012), doi:10.1364/cleo_at.2012.atu3l.5 | Inline coherent imaging: measuring and controlling depth in industrial laser processes. | The **optical-depth-plus-feedback framing**: one depth number per capture, a closed loop on it. | Any hardware or laser calibration. The peer-reviewed journal companion (Webster, Wright & Fraser, *Optics Letters* 39 (2014) 6217, doi:10.1364/ol.39.006217, in the corpus) is the entry the ledger actually cites, as `ici.line_rate_hz`. |
| **WeldCraft** (open-source weld scripts, MIT) | Script collection for heat flow and hydrogen cracking in thick-section steel welding; named as design precedent in `docs/plan-multiphysics.md`. | The **provenance-first workflow**: open scripts, stated assumptions, no black-box constants. | A laser-keyhole model — different process, different physics. No repository URL is pinned here because the name is used by several unrelated repositories and none could be verified as the referenced project. |

What WeldScope takes from them, one line each:

* **Physics checklist** — absorbed power, conduction, phase change with latent
  heat, melt pool, keyhole: every term appears as a named term with a ledger
  entry behind it, or is listed as absent.
* **Keyhole depth vs melt-pool depth** — two depths, one observed (Schmoeller
  et al. 2020).
* **Phase change / latent heat** — a melt front with a latent-heat sink, as in
  the OpenFOAM/FEniCS/MOOSE solvers, at 1-D resolution.
* **Validation posture** — those solvers are built to be compared with
  experiment (their own cases, cross-sections, metallography). WeldScope has no
  hardware, no cross-sections and no measured material data, so it claims
  **no validation at all**: it is a reduced-order, source-labelled physical
  model, **not a validated CFD/FEA simulation**.

What WeldScope does **not** take: OpenFOAM/FEniCS/MOOSE dependencies (no new
dependency, ever), full 3-D CFD (a solved VOF free surface, Marangoni flow, recoil
pressure and plume attenuation as *solved fields* are out of scope - the 2-D step
below carries them as labelled phenomenological coefficients instead), and measured
calibration (there is nothing to calibrate against). Citing these projects does not
make WeldScope validated, and WeldScope validates none of them.

### 2-D axisymmetric modelling: recoil, Marangoni, plume

The second physical step (`docs/plan-multiphysics2d.md`) moves the thermal
field from one depth column to a **2-D axisymmetric** field — depth `z` ×
radius `r` — and adds four phenomenological terms to it: temperature-dependent
conductivity and specific heat, recoil pressure at the keyhole, a radial
Marangoni-like melt spread and a Beer-Lambert attenuation of the beam by the
vapour plume. The plan states what that is and is not: still model-level, no
OpenFOAM/FEniCS/MOOSE, no 3-D VOF free surface, no measured cross-section, and
the empirical map stays the default. This subsection records the *provenance of
the terms*; the implementation (`field2d`, `StationModel2D`, the `--physical2d`
comparison mode) is built by the follow-on tasks of that plan, on top of these
ledger entries.

**What is adopted is the physics structure, not a CFD solver.** Each term
exists in the open-source weld-pool solvers as a *solved field* with its own
property functions; WeldScope carries each as *one labelled coefficient*:

| Term | In a full CFD solver (LaserbeamFoam / beamWeldFoam / OptiPuls) | In WeldScope's 2-D model | Ledger entry | Kind |
|---|---|---|---|---|
| temperature-dependent `k`, `cp` | tabulated `k(T)`, `cp(T)` of the alloy, re-evaluated every step | `k(T) = k0 (1 + c_k (T - 20 degC))`, `cp(T) = cp0 (1 + c_cp (T - 20 degC))`, two coefficients per partner, clamped at a positive floor | `material.al.k_temp_coeff`, `material.al.cp_temp_coeff`, `material.cu.k_temp_coeff`, `material.cu.cp_temp_coeff` | assumption |
| recoil pressure | evaporative recoil from the free surface (Hertz-Knudsen), driving the keyhole | one dimensionless fraction of the recoil scale at the boiling isotherm, applied as a keyhole-deepening drive | `recoil.pressure_ratio` | assumption |
| Marangoni flow | surface-tension-driven flow solved on the free surface with a property database | a radial spread term driven by one gradient magnitude; it widens the pool and never drives the depth | `marangoni.gradient` | assumption |
| plume attenuation | ray tracing through a resolved vapour plume | `exp(-coeff * L_plume)` on the beam path above the keyhole | `plume.absorption_coeff_m_inv` | assumption |
| grid and time step | body-fitted or adaptive mesh, its own time step | 64 depth cells × 32 radius cells, 1 ms step, backward Euler (implicit, so no CFL limit) | `field2d.cells`, `field2d.radius_cells`, `field2d.step_s` | assumption |

**Where the term names come from.** LaserbeamFoam and beamWeldFoam (both
OpenFOAM) carry recoil pressure, Marangoni-driven melt-pool flow and a keyhole
free surface as solved fields, and OptiPuls (FEniCS) carries the conduction +
phase-change structure WeldScope already adopted in 1-D. WeldScope takes the
checklist — *these terms belong in a weld-pool model* — and deliberately leaves
the machinery that solves them alone: no code, no property function and no number
is taken from any of the four.

**Schmoeller et al. 2020** (*J. Laser Appl.* 32, 022036,
doi:10.2351/7.0000072 — real, resolved, and outside the embedded snapshot
(the embedded corpus, and still not one of them), so it contributes no `sourced` number) is the reason the model keeps
**two depths apart, and in 2-D two radii apart**: their numerical weld-pool
simulation, built to improve the accuracy of inline OCT weld-depth measurement,
shows that the OCT keyhole depth and the melt-pool depth differ by a melt film
below the keyhole. In an axisymmetric field the same distinction becomes
radial — a **keyhole radius** (the vapour cavity the A-scan looks down) and a
**melt-pool radius** (the melting isotherm) — and the model never reports one
as the other.

**None of these coefficients is a measurement, and none of them is validated.**
The embedded corpus contains no recoil-pressure, no Marangoni and no plume
paper: no abstract in `docs/oct-research/papers.json` mentions recoil, vapour
pressure, surface tension or attenuation, and the only keyhole-dynamics paper
in the ledger (Semak 1994, doi:10.2351/1.5058872, outside the snapshot) states a
growth law and no pressure. Every coefficient and every grid choice is
therefore an `assumption` entry with a written why — a **model choice, not a
measured value**:

| ledger key | value | status |
|---|---|---|
| `material.al.k_temp_coeff` | -5e-4 1/K | linear `k(T)` slope of the Al partner — assumption |
| `material.al.cp_temp_coeff` | 2e-4 1/K | linear `cp(T)` slope of the Al partner — assumption |
| `material.cu.k_temp_coeff` | -1e-4 1/K | linear `k(T)` slope of the Cu partner — assumption |
| `material.cu.cp_temp_coeff` | 2e-4 1/K | linear `cp(T)` slope of the Cu partner — assumption |
| `recoil.pressure_ratio` | 0.55 | fraction of the boiling-isotherm recoil scale applied as a deepening drive — assumption |
| `marangoni.gradient` | 1e-4 N/(m K) | magnitude of the surface-tension temperature gradient driving the radial spread — assumption |
| `plume.absorption_coeff_m_inv` | 100 1/m | Beer-Lambert coefficient of the plume over the beam path — assumption |
| `field2d.cells` | 64 cells | depth cells of the axisymmetric grid — assumption |
| `field2d.radius_cells` | 32 cells | radial cells of the axisymmetric grid — assumption |
| `field2d.step_s` | 1e-3 s | time step of the 2-D field — assumption |

A full CFD solution of the same seam would produce different numbers, and this
document claims nothing about which of the two is closer to a real weld: there
is no cross-section, no measured material data and no calibrated coefficient to
compare either against. What the 2-D model may say is the shape of one energy
balance — more power deepens and widens, more speed shallows and narrows, the
fields stay finite, the keyhole radius stays inside the melt-pool radius — and
nothing about a weld.

## Product reference: a coaxial-OCT weld-depth sensor class

The simulator has no sensor of its own, so the `coaxial-oct-250khz` preset
borrows the published figures of a commercial coaxial OCT weld-depth sensor
class (a high-rate OCT depth monitor built into laser-welding systems).
These are vendor-published figures, quoted as published, but kept
vendor-neutral on purpose: the class, not a brand, fixes the time base and
length scale of the simulation. Nothing below is a WeldScope measurement or
a WeldScope derivation. (The exact numeric spec of one system in this class:
measuring rate 250 kHz, axial resolution 12 µm, measuring range 0.5–5 mm,
wavelength 820–860 nm — figures representative of coaxial-OCT weld monitors
whose public datasheets all sit in these ranges.)

| Quantity | Reference figure |
|---|---|
| Measuring rate | 250 kHz |
| Axial resolution | 12 µm |
| Typical measuring range for welding depth monitoring | 0.5–5 mm |
| OCT wavelength | 820–860 nm |
| Axial measuring range | ±5 mm |

The figures are the sensor-class specification of coaxial-OCT weld-monitoring
systems as documented in their public product data. They are used here as
numbers only — WeldScope names no vendor and makes no performance claim
beyond the figures a demonstration needs.

The presets use these figures as the time base and length scale of the
simulation: `config/presets/coaxial-oct-250khz.json` carries 250 kHz, 12 µm,
0.5–5 mm and 820–860 nm in its `physics` block (with `docs/literature.md`
as `physics.source`) and rescales the reference recipe of `config/sim.json` onto
them, and the three scenarios in `config/presets/scenarios/` reuse the same
block — while `depth_bin_um` (5 µm, and 2 µm in the scenarios) is a WeldScope
model choice, not a datasheet figure, and every record produced with these
presets remains synthetic data.
## Verification of the named entries (Sokolov 2020, Brezan 2023, Dib 2026)

The three papers the model leans on hardest were rechecked **field by field**
against the embedded snapshot — DOI, volume, resolution and evidence text — and
everything the snapshot cannot confirm was relabeled instead of quietly kept.
The rule is mechanical now, not narrative: `python scripts/gates/gate_t56_literature_verify.py`
reads `docs/oct-research/papers.json` and `config/sources.json` and refuses a
`sourced` entry whose abstract does not print the number it carries.

**What a snapshot record carries.** `title`, `authors`, `date`, `category`,
`subcategory`, `venue`, `url`, `abstract` — nothing else. It carries **no
volume, no issue, no page range and no full text**. Two consequences, stated
once here and applied everywhere below:

* **Volume and pages are context, not verification.** The `J. Laser Appl. 32, 1`
  (Sokolov 2020), `J. Laser Appl. 35, 1` (Brežan 2023) and `Procedia CIRP 143`
  (Dib et al. 2026) that appear in the ledger and in the citations above are
  Crossref/OpenAlex metadata. They identify the paper; the snapshot does not
  confirm them, so no entry is `sourced` *because* of a volume.
* **No OCT axial resolution, measuring range or wavelength appears in any of
  these abstracts** — not Sokolov's, not Brežan's, not Dib's. So no ledger entry
  claims one, and `config/presets/literature-generic.json` (the preset built on
  Brežan's 40 kHz) leaves its axial resolution, measuring range and wavelength
  at 0 rather than inventing them. The 12 µm / 0.5–5 mm / 820–860 nm block used
  by the coaxial preset is a different source — the sensor-class datasheet
  figures above — with its own label.

| Paper | DOI resolves in the snapshot | Volume / pages | Axial resolution |
|---|---|---|---|
| Sokolov, Franciosa et al. 2020, battery-tab OCT | `10.2351/7.0000336` — yes, J. Laser Appl., 2020-12 | not carried (`32, 1` is Crossref metadata) | not stated in the abstract |
| Sokolov, Franciosa, Al Botros & Ceglarek 2020, keyhole mapping for closed-loop control | `10.2351/7.0000086` — yes, J. Laser Appl., 2020-06 | not carried | not stated in the abstract |
| Brežan, Franciosa, Jezeršek & Ceglarek 2023, OCT + photodiodes | `10.2351/7.0000803` — yes, J. Laser Appl., 2023-01 | not carried (`35, 1` is Crossref metadata) | not stated in the abstract |
| Dib & Demir 2026, depth-monitoring protocol | `10.1016/j.jajp.2026.100396` — yes, J. Adv. Joining Processes, 2026-03 | not carried | not stated in the abstract |
| Dib, Maggioni, Colombo & Demir 2026, autonomous lag calibration | `10.1016/j.procir.2026.07.100` — yes, Procedia CIRP, 2026-08 | not carried (`143` is Crossref metadata) | not stated in the abstract |

**The evidence text, entry by entry.** "Printed" means the snapshot's abstract
carries the figure; the gate compares strings, not intentions.

| Ledger key | Value | Kind | Does the abstract of that DOI print it? |
|---|---|---|---|
| `joint.alcu.top_um` | 450 µm | `sourced` | yes — "Al 1050 foil 450 μm" |
| `joint.alcu.bottom_um` | 300 µm | `sourced` | yes — "Ni-plated Cu foil 300 μm" |
| `joint.alcu.wpd_error_core_mm` | 0.22 mm | `sourced` | yes — "from the average error of 0.22 mm" |
| `joint.alcu.wpd_error_ring_mm` | 0.11 mm | `sourced` | yes — "to 0.11 mm" |
| `joint.alcu.oct_window_um` | 20 µm | `sourced` | yes — "is below 20 μm in length" |
| `joint.alcu.speed_mm_s` | 175 mm/s | `assumption` (was `sourced`) | **no** — the abstract prints no welding speed |
| `joint.alcu.core_min_w` | 650 W | `assumption` (was `sourced`) | **no** — no power level in the abstract |
| `joint.alcu.ring_w` | 900 W | `assumption` (was `sourced`) | **no** — same |
| `joint.alcu.pwc_core_only_mm` | 0.68 ± 0.03 mm | `assumption` (was `sourced`) | **no** — no penetration depth in the abstract |
| `joint.alcu.pwc_core_ring_mm` | 0.78 ± 0.02 mm | `assumption` (was `sourced`) | **no** — same |
| `joint.alcu.distinct_error_mm` | 0.15 mm | `assumption` (was `sourced`) | **no** — no 0.15 mm threshold in the abstract |
| `joint.alcu.modality_index_min` | 0.3 | `assumption` (was `sourced`) | **no** — no modality index in the abstract |
| `joint.alcu.oct_window_across_um` | 10 µm | `assumption` (was `sourced`) | **no** — the abstract prints the 20 µm length only |
| `joint.alcu.twintec_path_um` | 150 µm | `assumption` (was `sourced`) | **no** — TwinTec is named, no path length is printed |
| `laser.power_step_limit_w` | 150 W | `derived` | arithmetic 800 − 650 W over two `assumption` inputs, and its derivation says so |
| `joint.cual.top_um` | 200 µm | `sourced` | yes — "0.2 mm thick Cu foils" |
| `joint.cual.bottom_um` | 2000 µm | `sourced` | yes — "2 mm thick Al 1050 plates" |
| `sensor.acquisition_hz` | 40 kHz | `sourced` | yes — "The acquisition frequency of all signals was 40 kHz" |
| `defocus.offset_um` | 20 µm | `assumption` | **no** — focal offset is named, no blur width is printed |
| `sensor.oct_spot_um` | 34 µm | `sourced` | yes — "The OCT beam of 34 µm" |
| `oct.lag_calibration_tolerance_um` | 15 µm | `assumption` | **no** — that abstract states no tolerance |

**What that changes and what it does not.** Nine Sokolov entries lost their
`sourced` label and none of their values: 175 mm/s, 650 W, 900 W, 0.68 mm,
0.78 mm, 0.15 mm, modality index 0.3, 10 µm and 150 µm are the same numbers the
model always read, from the same paper. They are figures of the paper's **body**,
which the snapshot does not hold, so the ledger stops calling them
corpus-verified and says where they come from instead. No model constant moved,
and none may move without a source. The published anchor is unchanged in
character: a model-vs-published residual printed next to a labelled figure,
never a calibration, and never a predicted weld penetration.

The older labels still stand in the tables of `docs/validation.md`,
`docs/measurement-uncertainty.md` and `docs/design-fpga-ai.md`. Those documents
belong to other tasks; the ledger and this page are the authoritative label, and
the mismatch is recorded here rather than left to be discovered.

## Knowledge graph → WeldScope mapping

The `oct-research` concept graph (59 concepts, 113 co-occurrence edges) was
sampled for the concepts WeldScope actually implements. Correspondence table:

| Concept (KG) | WeldScope component | How |
|---|---|---|
| optical coherence tomography / spectral domain | `crates/core` | SD-OCT FFT chain (BG-sub → k-resample → Hann → realfft → log) |
| keyhole / keyhole depth / weld depth / penetration depth | `crates/core` + `Features.mean/std/min/max` | depth trace extraction; pene_ratio |
| spatter / humping | `Features.spatter_rate` / `humping_index` | spike/periodicity detectors (Will et al., FRESH-JLA) |
| pore / porosity | `Features.pore_count` | threshold crossings; sidewall-collapse mechanism (Fleming et al.) |
| incomplete penetration / closed loop | defect class | depth-ramp signature; control headroom (Sokolov et al.) |
| copper / aluminum / galvanized steel | `config/sim.json`, `crates/sim` | material-dependent signal behaviour (Schmoeller et al.; Stadter et al.) |
| battery tab | README use case | Al-foil/Ni-Cu lap joint (Sokolov et al.) |
| seam tracking / process monitoring / quality assurance | roadmap | pre-/post-process OCT features (Stadter et al. 2019) |
| inline coherent imaging | `io` wire format | optional high-rate acquisition variant (Webster et al.) |

## Parameter provenance ledger (`config/sources.json`)

Every constant the end-to-end model uses lives in one ledger,
`config/sources.json`. The model reads its plant constants from there and fails
closed when an entry is missing, so a number cannot drift into the code. The
disclaimer travels with the file: *model-level only, not a weld recipe, not
silicon, not real sensor data; every number is sourced or a labelled assumption
and nothing implies a predicted weld penetration.*

Each entry carries a `value`, a `unit`, a `kind` and its provenance:

| Kind | Meaning | Examples |
|---|---|---|
| `sourced` | a number **printed by the abstract** of a paper **inside** `docs/oct-research/` (DOI + the abstract quoted verbatim) | Al 1050 450 um / Ni-plated Cu 300 um, OCT error 0.22 → 0.11 mm, OCT window 20 um — the five figures the snapshot abstract of Sokolov 2020 prints (doi:10.2351/7.0000336); 0.2 mm Cu foil on 2 mm Al 1050 and 40 kHz acquisition (Brežan 2023, doi:10.2351/7.0000803); OCT spot 34 um (Dib & Demir 2026, doi:10.1016/j.jajp.2026.100396); OCT spot ≈50 um vs 55 um single-mode process spot (Schmoeller 2019, doi:10.2351/1.5096104); ICI 312 kHz line rate (Webster 2014, doi:10.1364/ol.39.006217); >80 % of ICI depth samples within ±14 um of X-ray (Fleming 2023, doi:10.1016/j.addma.2023.103798); <5 % mean depth error (Boley 2019, doi:10.1016/j.optlaseng.2019.03.014) |
| `derived` | computed here, arithmetic shown | `keyhole.collapse_time_s` = sqrt(r0^3 rho / gamma) = 5.5e-5 s (Kroos 1993); `laser.power_step_limit_w` = 800 W − 650 W = 150 W (Sokolov 2020 — over two inputs the ledger itself labels `assumption`, and its derivation says so); `plant.depth_exponent_v` = −1 from d ~ v* · D_spot / v_feed with v* ~ P^(1/4) (Semak 1994) |
| `assumption` | not verifiable against the snapshot: the paper is outside it, or — the paper being inside it — the snapshot's abstract does not print the figure, or the sources are silent | Sokolov 2020's 175 mm/s, 650 W core, 900 W ring, 0.68 mm and 0.78 mm penetration depth, the 0.15 mm / modality-index-0.3 'distinct' threshold, 10 um across the welding direction and the 150 um TwinTec path — the paper is in the snapshot, its abstract prints none of these figures (see "Verification of the named entries"); `laser.step_response_s` 24 ms, `control.oct_cadence_s` 6 ms, `laser.power_offset_w` −30 W, 1.7-6.1 % on EN AW-6082 (Schmoeller 2022 / Kaufmann 2023); `joint.busbar.*` 0.9 mm / 0.3 mm / 63 % (Kumar 2024); `cell.tcrit_c` 65 °C, `cell.t_probe_c` 120 °C for 4 s (Kaufmann 2023, Harati & Kah 2022); `powermod.*` 50-200 Hz (Grajczak 2024); `ici.loop_response_s` 18 us (Wright, arXiv:1404.4419); `plant.thermal_tau_s` 20 ms — **no source states a thermal time constant**, the ledger says so; `material.al.*` / `material.cu.*` densities, conductivities, specific heats, melting points, latent heats and `laser.absorptivity_al` 0.10 / `_cu` 0.05 — **nominal pure-metal figures, the corpus is silent on material properties** (see "Material and thermal constants"); the 2-D axisymmetric set `material.*.k_temp_coeff` -5e-4 / -1e-4 1/K, `material.*.cp_temp_coeff` 2e-4 1/K, `recoil.pressure_ratio` 0.55, `marangoni.gradient` 1e-4 N/(m K), `plume.absorption_coeff_m_inv` 100 1/m, `field2d.cells` 64, `field2d.radius_cells` 32, `field2d.step_s` 1e-3 s — **no recoil, Marangoni or plume paper exists in the corpus, and no paper prescribes a grid: model choices, not measured values** (see "2-D axisymmetric modelling") |

The rule is enforced, not narrative: a `sourced` entry whose DOI is not in
`docs/oct-research/papers.json` fails `python scripts/gates/gate_t20_kg.py`,
and every DOI quoted in these docs must be in the same snapshot. That is why
the papers in the previous section carry their DOIs in the ledger instead of
here.

The concept side of the same snapshot — concept → papers → WeldScope component,
plus the explicit list of what the corpus does **not** contain (no weld
recipes, no raw OCT recordings, no penetration-depth law, no published
d_ss(P,v) map) — is generated into `docs/kg/concepts.md`.

## Latency evidence for the pipeline assumptions

The pipeline's 0.5 µs API cost, 3.3 µs sensor latency and 0.2 µs downstream
cost are model assumptions. Publications justify them only in **specific
regimes**, and the ablation is written to match those regimes:

| assumption | published evidence | verdict |
|---|---|---|
| 0.5 µs API | Karcher 2020, `arXiv:2011.00112`: a bare-metal/endpoint API register read is **482 ns**; a gRPC client over Ethernet is **254–274 µs**. Denzler et al. 2021, `doi:10.1109/wfcs46889.2021.9483614`: FPGA-to-FPGA Ethernet hardware hop **15.4 µs**; full OPC UA PubSub end-to-end **642 µs**. | 0.5 µs is justified only as a **local endpoint call**, not a remote hop. |
| 10–100 µs hop | Denzler: hardware hop 15.4 µs. de Graaf 2007, `doi:10.4108/ICST.ROBOCOMM2007.2089`: robotic-laser-welding Ethernet communication delay **~0.1 ms**, total jitter ~0.6 ms. | 10–100 µs is a **hardware/network hop**; a full stack is 0.1–0.6 ms. |
| 3.3 µs sensor | Teledyne DALSA 2017 line-scan paper (`imagesensors.org/.../R43.pdf`): **0.9 µs** ADC conversion and **3.7 µs** total line time at 270 kHz. | Plausible for exposure+readout; exposure itself is not separately measured there. |
| 0.2 µs downstream | No publication measures this path. Knaak et al. 2021, `doi:10.3390/s21124205`: CNN-GRU weld inference on a Jetson AGX Xavier is **1.1 ms** per frame. | 0.2 µs is a **local Rust feature+classifier+control cost**, not a CNN/edge-inference cost; do not generalise it to an ML API. |
| 5 ms edge processing | Klaiber et al. 2026, `doi:10.1016/j.optlastec.2026.116735`: seam-localization pipeline kept within a **5.00 ms** inter-frame budget at 200 frames/s. | Supports a millisecond-scale edge stage, not a sub-microsecond API. |
| 20–50 ms LAN HTTP | **Stated operating assumption**, not a cited measurement. The cited hardware hop is 15.4 µs and the full OPC UA stack is 642 µs; these do not justify 20–50 ms. | An HTTP request per A-scan at 250 kHz is impossible; HTTP must be batched/asynchronous and outside the realtime control path. |

So the sound ablation values are not arbitrary: **0.5 µs** is the local-endpoint
regime, **2.65 / 3.8 µs** are the model's own thresholds, and **10 / 50 / 100 µs**
is the measured hardware-hop regime. A real remote API at **254–642 µs** would
miss the 4 µs period by roughly **60–160×**. The docs say this plainly; no
number is presented as a weld-process measurement.

## EtherCAT evidence (control-link candidate)

EtherCAT is a real-time industrial Ethernet fieldbus (IEC 61158), not an HTTP
API. It is promising **for a control link**, but not for a 250 kHz per-A-scan
path.

| claim | source | status |
|---|---|---|
| Cycle times ≤ **100 µs**, jitter ≤ **1 µs**, no TCP/IP stack | EtherCAT Technology Group, `ethercat.org/en/technology.html` | vendor/spec; operating figure, not a weld measurement |
| Minimum cycle **50 µs**, 100 µs typical; I/O response **85–185 µs**; oversampling **1 MHz** | Beckhoff XFC presentation (`ethercat.org/2013/belgium/download_seminar/10_beckhoff.pdf`) | vendor; not independent |
| Slave forwarding **~450 ns** (sum both directions), PHY **≤500 ns**, 100 Mbps | Prytz 2008, `doi:10.1109/ETFA.2008.4638425` | peer-reviewed conference paper |
| Per-slave relay **0.59 µs** average (0.57–0.61 µs), DC skew < **1 µs**; controller DMA/task jitter dominates end-to-end delay | Sung et al. 2013, `doi:10.15837/ijccc.2013.4.384` | peer-reviewed measurement |
| Distributed-clock performance/skew | Cena et al. 2011, `doi:10.1109/TII.2011.2172434` | peer-reviewed |
| 50 µs cycle; 100 drives updated every 100 µs; jitter <100 ns | EtherCAT in Space Robotics whitepaper, `ethercat.org/download/documents/EtherCAT-in-Space-Robotics.pdf` | vendor whitepaper |
| EtherCAT 100 % on-time at a **250 µs** deadline, sub-µs jitter; OPC UA/TSN only 75.3 % at 250 µs | Hussein & Majeed 2026, `journal3.um.ac.id/index.php/ft/article/view/9118` | simulation/Monte Carlo, not a hardware measurement |

Practical reading:

* A few metres of cable adds ~**5 ns/m** propagation — negligible. The cycle
  time and the controller/host stack dominate.
* EtherCAT can carry **one depth value/profile per control window** (320 µs)
  in 3–6 cycles at 50–100 µs, but cannot carry one value per **4 µs** A-scan.
  Per-A-scan 250 kHz is below the fieldbus cycle.
* EtherCAT is a better control link than HTTP: deterministic hardware
  forwarding, low jitter, standard fieldbus. It still cannot close a 250 kHz
  loop if the processing host is separate; the FPGA/SoC must carry the control.
* At best, EtherCAT gives a **1–10 kHz** control/monitoring link, not a 250 kHz
  per-A-scan link.

## Grounding gaps currently assumed (avenues for the KG to close)

1. **Depth-extraction algorithms** — WeldScope uses gated max + center-of-mass.
   The literature offers validated alternatives (percentile filter, DBSCAN+
   percentile, intensity accumulation) that could be added as pluggable
   extractors and compared on the synthetic corpus.
2. **Defect↔feature calibration** — thresholds (`thresh`, `spike_delta`) are
   currently engineering constants; the papers report accuracy numbers
   (<5% depth error; 87% classification; ±14 µm vs X-ray) that can calibrate
   acceptable operating envelopes.
3. **Sensor-fusion** — photodiode fusion (Brežan et al.) is a documented
   headroom beyond single-sensor OCT verdicts.
