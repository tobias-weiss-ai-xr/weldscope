# Plan: is OCT superseded by cutting-edge ML?

No. The 2025–2026 papers show ML **augmenting** OCT, not replacing it.

## Modality hierarchy

1. **Direct depth**: OCT / inline coherent imaging measures the keyhole bottom along the optical axis. It is the closest inline signal to a metallographic cross-section.
2. **Indirect depth**: camera, IR thermography, acoustic/event sensors, photodiodes infer penetration or keyhole state from surface/thermal/emission signals. They are cheaper and can detect surface defects, but they are correlations, not direct axial depth.
3. **ML on OCT**: deep learning on A-lines/B-scans improves degraded-signal extraction, adaptive windowing, and paired OCT–metallography supervision. It does not remove the need for an OCT sensor.
4. **ML-only**: multi-camera, molten-pool-image, and physics-informed models can predict penetration with millimetre-to-sub-millimetre errors, but they depend on labelled cross-sections and generalize poorly outside their training envelope.

## Evidence

| Method | Reported error / latency | Verdict |
|---|---|---|
| Multi-camera VMamba-BiFPN, 2026 | MAE **0.041 mm**, RMSE **0.058 mm**, 94.2% within ±0.10 mm; 21.6 ms inference | ML-only can be accurate on a narrow, labelled dataset; not a replacement for direct OCT in the keyhole. |
| Physics-informed CNN-LSTM, 2026 | MAE ≤ **0.1136 mm**, 6.67 ms, 0.55 M parameters | ML-only with physical priors; still trained on cross-sections. |
| Multi-task spatiotemporal CNN, 2026 | penetration error **1.79 mm** | ML-only from top-surface images is much coarser than OCT. |
| CNN-LSTM dynamic weld pool, 2020/2026 | average error **0.3 mm** | ML-only from serial images; arc-welding regime, not keyhole OCT. |
| Transfer-learning multi-sensor, 2025 | MAE **0.049 mm** on 780DP steel, OCT used as reference | ML predicts depth **from OCT-labelled data**; OCT is the training reference. |
| OCT + DL paired metallography, 2026 | improved extraction on degraded B-scans | ML is an OCT post-processing layer. |

## Integration decision

- Keep OCT as the direct-depth sensor in the WeldScope model.
- Add ML as a **post-processing / classification layer**, not a replacement modality.
- Add a modality audit to `docs/modality-audit.md` and the simulation page.
- In the synthetic model, keep `dark_frac` and degraded-signal behaviour; do not claim that ML recovers unmeasured depth.
- No predicted weld penetration; all ML numbers are published operating envelopes, not WeldScope measurements.
