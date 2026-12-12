# Classifier confidence — synthetic reliability audit

> **Status: synthetic reliability audit, not a measured calibration.** The labels
> come from recipe defect windows, not cross-sections, sensor traces or a real
> weld. No number on this page is a real-world confidence and none is a
> predicted weld penetration.

* Executable: `crates/chain/examples/calibrate_confidence.rs`
  (`cargo run -p chain --example calibrate_confidence`)
* Acceptance gate: `python scripts/gates/gate_t59_classifier_reliability.py`
* Recipe: `config/presets/scenarios/battery-tab.json`
* Method: temperature scaling on the softmax classifier in `ai/weights.json`
* Boundary: confidence is a softmax probability, not a measurement uncertainty
  and not an OCT confidence interval

## What is measured here

The audit runs 2048 synthetic A-scans from the battery-tab recipe through the
chain. Labels are taken from the recipe's defect windows. The feature extractor
closes 25 windows. It reports:

- multiclass Brier score
- temperature-scaled Brier score
- accuracy
- a reliability table (confidence bin vs actual accuracy)

The temperature search is over `0.5 .. 4.5` in `0.05` steps.

## Current output

```text
  Brier  : T=1.00 -> 0.2350; T*=1.90 -> 0.2231
  accuracy: T=1.00 -> 0.880; T*=1.90 -> 0.880

  reliability table at T*=1.90:
  bin     n   mean confidence   accuracy
  -----   --  ---------------   --------
  0.8-0.9    1          0.857      0.000
  0.9-1.0   24          0.946      0.917
```

## What this shows

1. **Temperature scaling softens confidence but barely changes Brier score.**
   The improvement is `0.2350 -> 0.2231`, not a calibration.
2. **The reliability table exposes overconfidence.** The one `0.8–0.9` bin is
   wrong; the `0.9–1.0` bin is mostly right but not perfectly calibrated.
3. **The labels are synthetic recipe windows.** They are not ground truth from a
   cross-section or sensor trace, so the audit cannot support a real-world
   confidence claim.
4. **Accuracy is not calibration.** `0.880` is the fraction of synthetic windows
   whose argmax matches the recipe label, not a probability that a real weld
   verdict is correct.

## What must stay outside the claim

* No measured confidence calibration.
* No real sensor data.
* No cross-section labels.
* No prediction of weld penetration.
* Temperature scaling is a synthetic diagnostic, not a hardware calibration.

## Gate

`gate_t59_classifier_reliability.py` runs the example and checks that the doc
and code say “not calibrated”, “synthetic”, and “no predicted weld penetration”.
