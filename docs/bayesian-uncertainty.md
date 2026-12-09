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
* Priors: absorptivity multiplier and modality offset, both labelled
* Boundary: `docs/measurement-uncertainty.md` keeps axial resolution, process
  error and shape bias separate; `docs/validation.md` keeps the deterministic
  residual separate from this posterior

## Why one anchor, not three

The repository has **one usable published depth anchor** for this model: the
800 W core-only penetration depth, 0.68 ± 0.03 mm. The 650 W core-only point has
no anchor, and the 0.78 mm figure is a core-plus-ring operating point the 2-D
model does not represent. Forcing the ring anchor into this model would compare
two different modalities and manufacture a fit. The Bayesian layer therefore
starts with **one depth anchor plus two labelled priors**, and says so.

## The model

Let:

* `a` = effective absorptivity multiplier, prior log-uniform over `[0.5, 16]`
* `delta` = assumed modality offset, prior uniform over `[0, 0.44]` mm
* `y` = published anchor, `0.68` mm with likelihood sigma `0.03` mm
* `d(a)` = model keyhole depth at 800 W, 175 mm/s, 20 ms simulated time

Posterior weight:

```text
w(a, delta) = prior(a) * prior(delta) * exp(-0.5 * ((d(a) + delta - y) / 0.03)^2)
```

The reported **discrepancy** is:

```text
d(a) + delta - y
```

That is not the deterministic validation residual `-0.592 mm`. It includes an
assumed modality offset, so it must not be quoted as a model accuracy figure.

## Output on the current model

```text
  posterior, 95% credible intervals:
    a           [2.19, 14.86]  median 4.24
    delta       [0.220, 0.440] mm  median 0.330 mm
    discrepancy [-0.065, +0.054] mm  median -0.004 mm

  prior sensitivity (normal prior centred at a=1, sd=0.5):
    a           [1.63, 2.73]  median 2.19
    discrepancy [-0.095, +0.000] mm  median -0.047 mm
```

## What this shows

1. **The anchor does not identify `a`.** The 95% interval for `a` runs from
   `2.19` to `14.86`; a median of `4.24` is a posterior over a labelled
   multiplier, not a fitted optical constant.
2. **The prior matters.** Changing the `a` prior from log-uniform to a normal
   centred at `1` moves the posterior median from `4.24` to `2.19` and changes
   the discrepancy interval. The result is prior-dominated.
3. **The near-zero discrepancy is not validation.** It comes from allowing
   `delta` to absorb the anchor gap. Without that offset, the deterministic
   residual remains `-0.592 mm`.
4. **No credible interval is a weld tolerance.** It is a statement about the
   stated assumptions and the one anchor, not about a real joint.

## What must stay outside the claim

* No cross-section, no sensor trace, no reference target, and no fit was used.
* The `delta` prior is a labelled model choice, not a measured modality error.
* The posterior does not make the model calibrated.
* The posterior does not predict weld penetration.
* The axial resolution `12 µm`, the `0.11 mm` process error and the unmeasured
  shape bias remain separate terms; they are not merged into this posterior.

## Gate

`gate_t58_bayesian_claims.py` checks that the example exists, that the doc says
“not calibrated”, “not a measurement”, “prior-dominated”, and “no predicted
weld penetration”, and that the executable runs. It does not turn the posterior
into validation.
