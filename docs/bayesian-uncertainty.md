# Bayesian uncertainty layer — credible intervals over assumptions

> **Status: uncertainty quantification, not validation.** This page reports a
> posterior conditioned on one published depth anchor and labelled priors. It is
> not a calibration, not a sensor measurement, and no number here is a predicted
> weld penetration. The posterior is **prior-dominated**; its credible intervals
> are intervals over model assumptions, not weld tolerances.

* Executable: `crates/multiphysics/examples/validate_bayes.rs`
  (`cargo run -p multiphysics --example validate_bayes`)
* Acceptance gate: `python scripts/gates/gate_t58_bayesian_claims.py`
* Anchor: `joint.alcu.pwc_core_only_mm` = 0.68 ± 0.03 mm
  (doi:10.2351/7.0000336, published model-vs-published anchor)
* Priors: absorptivity multiplier, beam divergence, incidence angle and modality
  offset, all labelled model choices
* Boundary: `docs/measurement-uncertainty.md` keeps axial resolution, process
  error and shape bias separate; `docs/validation.md` keeps the deterministic
  residual separate from this posterior

## Why one anchor, not three

The repository has **one usable published depth anchor** for this model: the
800 W core-only penetration depth, 0.68 ± 0.03 mm. The 650 W core-only point has
no anchor, and the 0.78 mm figure is a core-plus-ring operating point the 2-D
model does not represent. Forcing the ring anchor into this model would compare
two different modalities and manufacture a fit. The Bayesian layer therefore
starts with **one depth anchor plus four labelled priors**, and says so.

## The model

Let:

* `a` = effective absorptivity multiplier, prior log-uniform over `[0.5, 16]`
* `div` = beam divergence, prior uniform over `[0, 0.15]` m/m
* `inc` = beam incidence angle, prior uniform over `[0, 1.0]` rad
* `delta` = assumed modality offset, prior uniform over `[0, 0.44]` mm
* `y` = published anchor, `0.68` mm with likelihood sigma `0.03` mm
* `d(a, div, inc)` = model keyhole depth at 800 W, 175 mm/s, 20 ms simulated time

Posterior weight:

```text
w(a, div, inc, delta) =
  prior(a) * prior(div) * prior(inc) * prior(delta) *
  exp(-0.5 * ((d(a, div, inc) + delta - y) / 0.03)^2)
```

The reported **discrepancy** is:

```text
d(a, div, inc) + delta - y
```

That is not the deterministic validation residual `-0.592 mm`. It includes an
assumed modality offset, so it must not be quoted as a model accuracy figure.

## Output on the current model

```text
  base priors:
    a           [2.21, 16.00]  median 5.94
    divergence  [0.000, 0.150] m/m  median 0.037
    incidence   [0.00, 1.00] rad  median 0.50
    delta       [0.189, 0.440] mm  median 0.377
    discrepancy [-0.064, +0.055] mm  median -0.004

  a-prior sensitivity (normal centred at a=1, sd=0.5):
    a           [1.35, 2.21]  median 2.21
    divergence  [0.000, 0.112] m/m  median 0.000
    incidence   [0.00, 0.75] rad  median 0.25
    delta       [0.377, 0.440] mm  median 0.440
    discrepancy [-0.094, +0.035] mm  median -0.023

  divergence-prior sensitivity (normal centred at 0.05, sd=0.02):
    a           [2.21, 16.00]  median 3.62
    divergence  [0.000, 0.075] m/m  median 0.037
    incidence   [0.00, 1.00] rad  median 0.25
    delta       [0.189, 0.440] mm  median 0.377
    discrepancy [-0.064, +0.055] mm  median -0.011
```

## What this shows

1. **The anchor does not identify the parameters.** The 95% interval for `a`
   runs from `2.21` to `16.00`; divergence and incidence stay wide because one
   anchor cannot constrain four parameters.
2. **The priors matter.** Changing the `a` prior from log-uniform to a normal
   centred at `1` moves the median from `5.94` to `2.21`. Changing the
   divergence prior narrows that interval but shifts the median. The result is
   prior-dominated.
3. **The near-zero discrepancy is not validation.** It comes from allowing
   `delta` to absorb the anchor gap. Without that offset, the deterministic
   residual remains `-0.592 mm`.
4. **No credible interval is a weld tolerance.** It is a statement about the
   stated assumptions and the one anchor, not about a real joint.

## What must stay outside the claim

* No cross-section, no sensor trace, no reference target, and no fit was used.
* The `delta` prior is a labelled model choice, not a measured modality error.
* The divergence and incidence priors are labelled model choices, not measured
  beam geometry.
* The posterior does not make the model calibrated.
* The posterior does not predict weld penetration.
* The axial resolution `12 µm`, the `0.11 mm` process error and the unmeasured
  shape bias remain separate terms; they are not merged into this posterior.

## Gate

`gate_t58_bayesian_claims.py` checks that the example exists, that the doc says
“not calibrated”, “not a measurement”, “prior-dominated”, and “no predicted
weld penetration”, and that the executable runs. It does not turn the posterior
into validation.
