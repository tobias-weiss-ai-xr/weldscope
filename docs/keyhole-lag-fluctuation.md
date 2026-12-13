# Keyhole lag and fluctuation

**Code:** `crates/pipeline/examples/keyhole_lag_fluctuation.rs`
**Command:** `cargo run -q -p pipeline --example keyhole_lag_fluctuation`
**Gate:** `python scripts/gates/gate_t85_keyhole_lag.py`
**Data source:** embedded `docs/oct-research/` snapshot through `config/sources.json`.
**Dependencies added:** none.

> **Model-level only. Synthetic. Not calibrated. No hardware validation. No
> predicted weld penetration.** The lag coefficient and fluctuation amplitude are
> labelled model choices, not measured machine or process values.

## 1. What was added

- `KeyholeModel::set_keyhole_lag_um_per_mm_s(coeff)` models the keyhole lagging
  behind the processing beam: `lag_um = coeff * speed_mm_s`.
- `KeyholeModel::set_keyhole_fluctuation_std_um(std)` adds a deterministic
  per-frame depth fluctuation with the configured standard deviation.
- Both default to `0.0`; existing model tests are unchanged.
- The observed depth is `map_depth - lag + fluctuation + scheduled spatter`.

## 2. Published grounding

- Keyhole lag: the OCT morphology paper says the keyhole lags behind the beam and
  the lag increases proportionally with welding speed, but prints no coefficient.
  The model uses **0.10 µm/(mm/s)** as a labelled assumption.
- Fluctuation: the Ti80 paper prints **0.59–0.70 mm** standard deviation under
  linear welding and **0.35–0.51 mm** under oscillation. The model uses **20 µm**
  for the Al-Cu joint as a smaller labelled choice, not a transfer.

## 3. Example output

```text
  speed mm/s   map depth um   lag um   shown low   shown high
       175.0           645.6      17.5       608.1       648.1
       300.0           376.6      30.0       326.6       366.6
       500.0           226.0      50.0       156.0       196.0
       800.0           141.2      80.0        41.2        81.2
```

The shown range is the map depth minus lag plus the ±20 µm fluctuation.

## 4. Insights

- Lag grows linearly with speed: 17.5 µm at 175 mm/s and 80 µm at 800 mm/s.
- The fluctuation spreads the shown depth but does not change the plant’s map
  state, so it is a measurement/model observation, not a weld-depth law.
- The published Ti80 numbers are not transferred; the 20 µm amplitude is a
  labelled choice for this joint.
- The lag coefficient is not measured; the paper prints the proportionality, not
  a value.

## 5. Caveats

- No measured lag or fluctuation for the Al-Cu battery tab.
- No calibration; no hardware validation; no predicted weld penetration.
- The 20 µm fluctuation is a model choice, not a tolerance or uncertainty band.
