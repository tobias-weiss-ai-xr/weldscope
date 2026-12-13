# Science-grounded parameter ranges

**Code:** `crates/pipeline/examples/science_ranges.rs`
**Command:** `cargo run -q -p pipeline --example science_ranges`
**Gate:** `python scripts/gates/gate_t84_science_ranges.py`
**Data source:** embedded `docs/oct-research/` snapshot through `config/sources.json`.
**Dependencies added:** none.

> **Model-level only. Synthetic. Not calibrated. No hardware validation. No
> predicted weld penetration.** The ranges are published anchors; the model
> position inside them is a comparison, not a calibration.

## 1. Published ranges and model position

| Range | Published low | Published high | Model | Inside? |
|---|---:|---:|---:|---|
| OCT A-scan rate | 40 kHz | 312 kHz | 250 kHz | yes |
| weld speed | 175 mm/s | 800 mm/s | 175 mm/s | yes, at lower bound |
| OCT depth error | 14 µm | 220 µm | 5.7 µm HIL error | no, below band |
| classifier accuracy | 87 % | 96 % | 90 % pass split | yes |
| micro-weld depth range | 0 µm | 1000 µm | 645.6 µm | yes |

## 2. Speed sweep

At 650 W and the Al 450 / Cu 300 joint, the reduced-order map gives:

```text
  speed mm/s   steady depth um   blow-through
       175             645.6         false
       300             376.6         false
       500             226.0         false
       800             141.2         false
```

This is the empirical map's `d ~ P/v` shape, not a validated weld at 800 mm/s.

## 3. Further insights

- **250 kHz is inside 40–312 kHz**, but the model does not validate timing, SNR,
  optical closure or drop behaviour at that rate.
- **175 mm/s is the lower bound** of the published 175–800 mm/s range. The model
  extrapolates to 800 mm/s but no published case at that speed validates it.
- **5.7 µm HIL error is below the published 14–220 µm band**; the model is
  optimistic, not calibrated.
- **90 % pass is inside 87–96 % classifier accuracy**, but classifier accuracy is
  not a station yield and not a production pass rate.
- **Keyhole fluctuations (0.35–0.70 mm) and keyhole lag increasing with speed**
  are published observations now modelled as labelled choices (0.10 µm/(mm/s) lag, 20 µm fluctuation), not as transferred Ti80 values.

## 4. Caveats

- The ranges combine different materials, sensors, algorithms and operating
  envelopes; they are not a single uncertainty band.
- No value is a calibration, measurement, tolerance or a predicted weld penetration; no predicted weld penetration is made.
- The model's 645.6 µm is the empirical map's depth, not a validated keyhole.
