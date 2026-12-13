# OCT anchor sensitivity: published data beside model assumptions

**Code:** `crates/pipeline/examples/oct_anchor_sensitivity.rs`
**Command:** `cargo run -q -p pipeline --example oct_anchor_sensitivity`
**Gate:** `python scripts/gates/gate_t83_oct_anchors.py`
**Data source:** embedded `docs/oct-research/` snapshot, read through `config/sources.json`.
**Dependencies added:** none.

> **Model-level only. Synthetic. Not calibrated. No hardware validation. No
> predicted weld penetration.** The table compares published anchors with model
> assumptions; it does not calibrate the model, measure a sensor, or predict a weld.

## 1. What is being compared

The example reads `sourced` entries from `config/sources.json` and puts them beside
the model's own labelled choices:

| Anchor | Published | Model choice | Residual | Meaning |
|---|---:|---:|---:|---|
| ICI line rate | 312 kHz | 250 kHz | -62 kHz | published line-rate anchor; not a sensor measurement |
| fusion acquisition rate | 40 kHz | 250 kHz | +210 kHz | published acquisition rate; not the model's operating rate |
| OCT vs synchrotron X-ray | +/-14 um | 5 um bin | -9 um | published agreement bound; the bin is not an accuracy |
| published OCT MAE | 106.548 um | 5.7 um software-HIL worst error | -101.548 um | published ML-assisted OCT error; not calibration |
| published depth error | 5 % | 0.93 % of 615.1 um | -4.07 points | published metallography comparison; not sensor measurement |
| OCT + photodiode classification | 87 % | 90 % station pass | +3 points | published classifier accuracy; not a station yield |
| SWIR/audio gas-tightness classification | 96 % | 90 % station pass | -6 points | published classifier accuracy; not a station yield |
| seam-localization RMSE | 22.2 um | 0 um | -22.2 um | published edge-localization error; not OCT depth error |
| single-mode OCT weld speed | 800 mm/s | 175 mm/s | -625 mm/s | published operating speed; not a model limit |

This **mitigates** the biggest unmeasured assumption - the station inspection split -
by showing that published classifier accuracy is not a station pass yield. It also
puts the model's 250 kHz rate and 5 um bin beside published OCT rates and error
bounds.

## 2. What remains an assumption

- station pass/rework/scrap splits;
- the 5 um depth bin;
- the 5.7 um software-HIL worst depth error;
- the 175 mm/s operating speed.

None is calibrated. The residuals are comparisons, not measurement uncertainty and
not tolerances. No value is a predicted weld penetration.

## 3. Why this is not calibration

The published anchors come from different materials, sensors, algorithms and
operating envelopes. A residual between them and this model is a **gap**, not a
correction. The model does not fit the anchors, and the ledger keeps the published
numbers as `sourced` context, not as model constants that the plant reads.

## 4. Caveats

- The oct-research snapshot carries abstracts only, not full text.
- Published classifier accuracy is not a production yield.
- Published OCT depth error is not this model's error.
- The model's depth bin is a quantisation choice, not an accuracy claim.
- No hardware validation and no predicted weld penetration.
