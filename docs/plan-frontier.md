# Plan: 2025–2026 frontier papers and oct-research enrichment

## What to add

### OCT-welding papers for the `oct-research` corpus

| # | Paper | DOI | Why it matters |
|---|---|---|---|
| 1 | Dib & Demir, *Depth monitoring protocol for OCT in laser welding with single-mode core and ring beam configurations* (J. Adv. Joining Processes, 2026-03) | `10.1016/j.jajp.2026.100396` | 34 µm OCT spot, 40/285 µm core/ring, fine alignment; keyhole depth up to 800 mm/s. |
| 2 | Dib et al., *Autonomous calibration of OCT lag distance for the monitoring of the laser weld depth* (Procedia CIRP 143, 2026) | `10.1016/j.procir.2026.07.100` | automated lag/FOV calibration; 2.4 mm OCT vs 2.5 mm cross-section; 15 µm convergence tolerance. |
| 3 | Pordzik et al., *Enhancement of OCT signal interpretability in deep penetration laser welding of aluminum* (J. Adv. Joining Processes, 2026-02) | `10.1016/j.jajp.2026.100385` | X-ray + OCT; archetypical keyhole shapes; OCT beyond depth. |
| 4 | Ma et al., *Online monitoring and process knowledge database-based feedback control of penetration depth ... coherent optical sensing* (Optics & Laser Technology 204, 2026) | `10.1016/j.optlastec.2026.116093` | closed-loop penetration control; 0.2–0.4 s total latency; errors 0.2127 / 1.0802. |
| 5 | He et al., *Penetration depth monitoring ... spatial–intensity representation of OCT* (Optics & Laser Technology, 2026-10) | `10.1016/j.optlastec.2026.116583` | end-to-end DL on OCT spatial-intensity data. |
| 6 | Shen et al., *Robust OCT-based weld-depth estimation ... spatial-temporal context and axial evidence* (Optics Express, 2026-10) | `10.1364/oe.618704` | degraded-signal robustness; MAE 106.548 µm, RMSE 141.168 µm, R² 0.9738. |
| 7 | Yao et al., *Signal enhancement for OCT weld-depth monitoring via adaptive maximum intensity projection* (SPIE, 2026-03) | `10.1117/12.3079846` | adaptive MIP window vs responsiveness trade-off. |
| 8 | Ding et al., *Real-time laser weld depth sensing with deep learning trained on paired OCT and metallography cross sections* (SPIE, 2026-03) | `10.1117/12.3079832` | paired OCT/metallography supervision. |
| 9 | Li et al., *Needle-beam OCT with diffractive phase design for real-time keyhole depth measurement* (SPIE, 2026-03) | `10.1117/12.3079617` | optical design for small keyhole apertures. |
| 10 | Xie et al., *Keyhole morphology monitoring in laser welding using OCT* (Chinese Optics Letters 23, 2025) | `10.3788/col202523.031201` | keyhole lag versus welding speed. |
| 11 | Zhang & Yang, *Online perception for penetration depth ... OCT-longitudinal metallographic registration* (Infrared and Laser Engineering 55(3), 2026) | `10.3788/IRLA20250589` | pixel-level paired labels; Transformer; 59 µm RMSE / 146 µm MAE; 34,133 A-lines/s. |
| 12 | Lin et al., *双通道 OCT 激光焊接在线监测方法* (Chinese Journal of Lasers 53(16), 2026) | `10.3788/cjl251418` | dual-channel OCT online monitoring. |

### Adjacent / general cutting-edge welding papers (also added to `oct-research` under `application/other`)

| Paper | DOI | Integration |
|---|---|---|
| Klaiber et al., *Low-latency seam localization for narrow-gap laser welding on industrial edge hardware* (Optics & Laser Technology, 2026-10) | `10.1016/j.optlastec.2026.116735` | 22.2 µm RMS seam error; 5.00 ms inter-frame at 200 fps; edge-hardware stage. TRUMPF authors: Stambke, Jahn, Neudeck. |
| Klaiber et al., *Multimodal sensor fusion with SWIR imaging and audio ... bipolar plates* (Optics & Laser Technology, 2025-06) | `10.1016/j.optlastec.2025.113441` | 96 % classification; 47 % fewer gas-tightness tests; multi-sensor fusion. |
| Meng et al., *Universal physics-informed ML framework for porosity defects* (J. Laser Appl. 38, 2026-10) | `10.2351/7.0002164` | keyhole aspect ratio / Stokes number; RMSE 1.35. |
| Meena et al., *Sheet-thickness ratio on fluid flow and keyhole dynamics in laser wobble lap welding of AA1050* (J. Adv. Joining Processes, 2026-08) | `10.1016/j.jajp.2026.100426` | battery-tab lap joint; 1-3 vs 1.5-2.5 vs 2-2 mm interface. |
| Aryan et al., *Temperature- and angle-dependent laser absorption in keyhole welding of copper* (J. Mater. Process. Technol., 2026-03) | `10.1016/j.jmatprotec.2026.119292` | copper absorptivity; Fresnel + VOF + ray tracing. |
| Chetan et al., *Unified level-set and modified ray-tracing model* (J. Laser Appl., 2026-07) | `10.2351/7.0002060` | 3-D keyhole/melt-pool/porosity model. |
| Yan et al., *Keyhole dynamics, molten pool flow, bubble evolution in oscillating laser welding* (J. Mater. Process. Technol., 2026-10) | `10.1016/j.jmatprotec.2026.119558` | oscillation-driven bubble/porosity. |
| Tao et al., *Numerical simulation of audible sound generation from keyhole dynamics* (Welding in the World, 2026-04) | `10.1007/s40194-026-02443-w` | sound as keyhole-depth proxy; attenuation with depth. |
| Solovev et al., *Advancing defect detection ... spatter feature analysis* (Sensors 26(6), 2026) | `10.3390/s26061825` | IR thermography + spatter features; mAP 0.85. |
| Aminzadeh et al., *Data-driven porosity monitoring in aluminum laser welding* (Optics & Laser Technology, 2025-12) | `10.1016/j.optlastec.2025.114545` | high-speed imaging + ML porosity. |

### TRUMPF patent publications

| Publication | Date | Inventors | Integration |
|---|---|---|---|
| WO2025088106A1 | 2025-05-01 | Jakob von Essen, Jan-Patrick Hermani | line scans, height profile, deepest point, histogram/percentile |
| WO2026052430A1 | 2026-03-12 | Jan-Patrick Hermani, Jakob von Essen, Kai Rösch | vapor-capillary measurement, parallel/offset scans |
| WO2026052460A1 | 2026-03-12 | Jakob von Essen, Marcel Beck | setup measurement geometry for penetration depth |
| WO2026087268A1 | 2026-04-30 | Philipp Scheible, Patrick Haug, Nicolai Speker, Tim Hesse | longitudinal line scan → measurement position |
| US20260316180A1 | 2026-10-15 | Jakob von Essen, Jan-Patrick Hermani | sliding intensity-weighted average, percentile/histogram |

## Integration decisions

- Add both the OCT-welding papers and the general cutting-edge welding papers to `oct-research` `papers.yaml` under `application/other`; regenerate outputs.
- Refresh WeldScope's embedded snapshot after the upstream commit.
- Add a `docs/frontier-welding.md` table with the above papers, DOIs and one-line relevance.
- Add ledger entries for the defensible numbers (Dib 34 µm / 15 µm lag tolerance, Ma 0.2–0.4 s, Shen MAE/RMSE/R², Klaiber 22.2 µm / 5 ms / 200 fps, Meng RMSE 1.35, Klaiber 2025 96 % / 47 %, Solovev mAP 0.85, Zhang 59 µm / 146 µm / 34,133 A-lines/s).
- Do not claim measured weld data. The demo remains synthetic; papers supply anchors and operating regimes only.
- Update the simulation map with a "2025–2026 frontier" box: adaptive MIP, autonomous lag calibration, line-scan/histogram geometry, closed-loop latency, edge seam localization. Label them as published methods, not implemented measurements.

## Gates

- `gate_t43_oct_frontier.py`: snapshot contains the new OCT DOIs; `docs/frontier-welding.md` lists them; `docs/literature.md` cites them.
- `gate_t44_frontier_site.py`: simulation page publishes the frontier box and terms.

## Modality note

OCT is not superseded by ML; the frontier papers use ML to extract depth from degraded OCT signals, to fuse OCT with cameras, or to infer penetration indirectly. See `docs/plan-modality.md`.
