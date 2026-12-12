# Full-weld / surrogate validation report

**Example:** `crates/multiphysics/examples/validate_full_weld.rs` —
`cargo run -q -p multiphysics --example validate_full_weld`
**Gate:** `python scripts/gates/gate_t77_full_weld_validation.py`
**Compares:** the reduced-order weld surrogate (`docs/weld-surrogate.md`) against
the published anchors of `config/sources.json`
**Full-CFD reference column:** empty — `config/reference/` holds the schema of
`docs/full-weld-reference.md` and **no case record**
**Dependencies added:** none — `multiphysics` and `sim`, both workspace members,
and `std`; no solver, no case reader, no data set

> **A comparison, not a validation success. Not calibrated. No full CFD data
> was available. No predicted weld penetration.**
> The surrogate **does not reproduce** the published anchor: at the one
> operating point where the two can be compared, the residual is
> **−0.296 mm, 44 % of the anchor, 9.9× its published spread**. That residual is
> the finding of this page and it is reported rather than closed. Nothing here
> was fitted — not to a cross-section, not to a published figure, not to another
> model, not to a CFD case — so the model is **not calibrated**. No full CFD
> data was available when this report was produced, so the third column a full
> welding simulation would fill is empty and stays empty. Every depth below is
> the keyhole depth this reduced-order model's energy balance produces, labelled
> as the model's own: there is **no predicted weld penetration** on this page, in
> either direction.

## 1. The three columns, and what fills each today

| Column | What it would be | What exists today |
|---|---|---|
| **published anchor** | a penetration depth printed by a paper | four ledger entries, one of them comparable with the surrogate |
| **surrogate** | the reduced-order plant's own answers, swept and interpolated | 160 grid points of `multiphysics::StationModel`, trilinear between them |
| **full CFD reference** | an extracted LaserbeamFoam / beamWeldFoam case, handed over through `config/reference/full-weld-cases.schema.json` | **nothing** — the schema is present, and **no full CFD data** was available: no run, no case record, no mesh, no solver field, no extracted depth |

The example **counts the case records itself** instead of asserting the count,
so a case file committed later changes the report rather than contradicting it:

```text
  reference schema : config/reference/full-weld-cases.schema.json (present)
  case records     : 0 in config/reference/ — the schema describes a record that does not exist
```

The one dishonest move available to a report like this one would be to fill the
full-CFD column with the surrogate's own number and call the agreement a
validation. The example leaves the column empty and says why.

## 2. Surrogate vs published anchor

The table the example prints, with its two status columns stated per row rather
than once in a footnote:

| Ledger key | Published anchor | Surrogate | Residual | Uncertainty | Calibration | Prediction |
|---|---|---|---|---|---|---|
| `joint.alcu.pwc_core_only_mm` | **0.680 mm**, 800 W core only, 175 mm/s, Al 450 µm / Ni-plated Cu 300 µm — doi:10.2351/7.0000336 | **0.384 mm** (383.8 µm) | **−0.296 mm** = 44 % of the anchor | ±0.03 mm published; five terms in §3 | **not calibrated** | no predicted weld penetration |
| `joint.alcu.pwc_core_ring_mm` | 0.780 mm, 650 W core + 900 W ring, 175 mm/s — same DOI | (none) | **not computed** — the surrogate has no ring axis, so a core-only depth at 650 W answers a different question | ±0.02 mm published | **not calibrated** | no predicted weld penetration |
| `joint.busbar.bottom_penetration_pct` | 63 % of the bottom sheet, busbar 900 µm on a 300 µm 21700 terminal — doi:10.1016/j.jmrt.2024.10.012 | (none) | **not computed** — the ledger carries no busbar power or speed, and a share of a sheet is not a keyhole depth | not stated in the ledger | **not calibrated** | no predicted weld penetration |
| `joint.cual.top_um` (+ `joint.cual.bottom_um`) | Cu 200 µm on Al 1050 2000 µm — doi:10.2351/7.0000803 | (none) | **not computed** — the corpus prints no operating point and no penetration figure for this joint | n/a | **not calibrated** | no predicted weld penetration |

**One residual out of four anchors is a residual report, not a validated
model.** The three rows without a residual are the honest part of the table:
comparing the ring anchor with a core-only model, or the busbar percentage with
an Al/Cu keyhole depth, would manufacture agreement out of two numbers that do
not describe the same quantity. Nothing was fitted to make any row agree — with
the published anchors or with each other — which is why every row reads
**not calibrated** and **no predicted weld penetration**.

Two labels in that table are worth reading twice:

* **The comparable anchor is itself an `assumption`.** The ledger labels
  `joint.alcu.pwc_core_only_mm` (`kind: assumption`), because the embedded
  corpus snapshot of doi:10.2351/7.0000336 carries the abstract only and that
  abstract prints no penetration depth, no power and no speed. A residual
  against an `assumption` is a weaker claim than a residual against a `sourced`
  figure, and the report prints the label next to the number so nobody has to
  look it up.
* **The surrogate's depth is not the anchor's quantity.** The paper's number is
  a cross-section's penetration depth; the surrogate's is the depth an OCT beam
  looks down, the boiling isotherm on the beam axis. §3 sizes that difference.

## 3. Residual and uncertainty, term by term

The example prints each term **separately**, with its share of the residual.
Nothing is folded into a single "uncertainty", because the terms are not the
same kind of thing: one is another experiment's spread, one is the surrogate's
own interpolation error, one is its grid resolution, one is a modality
difference and one is a provenance label.

```text
  surrogate keyhole depth   0.384 mm   (multiphysics, 800 W, 175 mm/s, 750 um stack, 0.040 s simulated)
  published anchor          0.680 mm +/- 0.03
  residual (surrogate - published) -0.296 mm = 44 % of the anchor, 9.9x the published spread
  query flags    clamped=false touches_blow_through=false touches_no_keyhole=false

    published uncertainty   +/- 0.030 mm      10 %   Sokolov's spread on their own cross-section; it is not ours
    surrogate interpolation 55.3 um max      19 %   the error the table adds on top of its own plant, measured at 12 off-grid probes (17.9 um mean)
    table resolution        58.6 / 105.5 / 10.7 um        depth step to the next power / speed / stack node
    modality gap            0.220 mm        74 %   keyhole depth is not penetration depth (joint.alcu.wpd_error_core_mm, sourced)
    anchor label            assumption        the anchor's own ledger kind
```

| Term | Size | Share of \|residual\| | What it is — and what it is not |
|---|---|---|---|
| **Residual** (surrogate − published) | **−0.296 mm** | 100 % | the distance between an uncalibrated reduced-order model and a published number. Not an accuracy figure, not an error bar |
| Published uncertainty | ±0.03 mm | 10 % | Sokolov's spread on **their** penetration-depth measurement. WeldScope has no measurement, so it has no measurement uncertainty to report; this one is quoted, never claimed |
| Surrogate interpolation error | 55.3 µm max, 17.9 µm mean | 19 % | the error the *table* adds on top of its own plant, **measured** at 12 off-grid probes rather than assumed. It says nothing about the plant against a weld |
| Table resolution | 58.6 / 105.5 / 10.7 µm | — | the depth step to the next power / speed / stack node: finer than this the surrogate cannot tell two operating points apart, whatever the residual says |
| Modality gap | 0.220 mm | 74 % | `joint.alcu.wpd_error_core_mm` (`sourced`, same DOI): the average weld-penetration-depth error of a single OCT beam placed on the keyhole bottom. The size of "keyhole depth is not penetration depth" |
| Anchor label | `assumption` | — | the published number's own provenance: the snapshot abstract prints no penetration depth, so the residual compares against a figure quoted from the paper's body |

**The residual is a depth against a depth.** The query at the anchor is not
clamped and blends no blow-through clamp and no conduction-mode corner, so the
residual is not an artefact of the surrogate's flags — the example prints the
three flags and warns if a future model turns one of them on.

**The honest reading.** The modality gap alone is three quarters of the
residual, so **part of the gap is the quantity difference and not the model**:
if that error acted in full towards shallower, 0.076 mm would remain
unexplained. But the modality gap is an *unsigned average error from another
experiment*, so this is an order-of-magnitude reading and **not a correction** —
applying it would be a calibration, and nothing here is calibrated. The
surrogate is too shallow at this operating point either way, and the gap is
reported, not closed.

The interpolation error and the table resolution are the only terms this
repository *measures*; both are about the surrogate against itself. Everything
larger is either someone else's number or a label.

## 4. The model-form term: three reduced-order plants, one operating point

The biggest term is not in the table above, because it is not an uncertainty —
it is the fact that three reduced-order plants in this repository disagree at the
same operating point by more than everything in §3 combined:

| Plant | Depth at 800 W, 175 mm/s, 750 µm | Anchored on the published figure? |
|---|---|---|
| `sim` empirical map (quarter-power law) | 680.0 µm | **yes — by construction**, which makes its agreement circular |
| 1-D column (`multiphysics::StationModel`, the surrogate's plant) | 383.8 µm | no |
| `multiphysics2d` (axisymmetric 2-D field) | 87.9 µm | no |

Spread: **7.7× max/min**. The map agrees with the anchor only because it is
fitted to it, so its agreement is not evidence; the two physical plants are
anchored on nothing and disagree with each other by 4.4×. That spread — not the
interpolation error — is the honest size of this surrogate's absolute depth, and
it is the reason no number on this page is a **predicted weld penetration**.
`docs/validation.md` prints the 2-D plant's own residual against the same anchor
(0.088 mm against 0.680 mm) and reaches the same verdict by a different route.

## 5. What this report is not

* **Not a validation success.** The word "validation" names the comparison, not
  its outcome. The model does not reproduce the published anchor and this page
  says so in its first table.
* **Not calibrated.** No constant was adjusted, no parameter fitted, no row
  tuned. A residual that is left at the distance it is found is the whole point;
  closing it would turn a comparison into a fit and a fit into a false claim.
* **Not all anchors fitted, and deliberately so.** Four anchors, one residual.
  The ring point has no axis in this surrogate, the busbar point has no
  operating point in the ledger and no depth to compare, and the Cu-on-Al joint
  has no penetration figure at all. Fitting all four and calling the result a
  validation is exactly what this page refuses.
* **Not full CFD, and not compared with it.** No OpenFOAM run, no
  LaserbeamFoam or beamWeldFoam case, no mesh, no solver field, no extracted
  depth. The reference interface exists (`docs/full-weld-reference.md`) and holds
  zero case files, so there was nothing to compare the surrogate with and no
  full CFD data entered this report.
* **Not measured.** No A-scan, no cross-section, no experiment, no sensor trace
  is behind any number above. The published side is a paper; the model side is a
  reduced-order energy balance.
* **No predicted weld penetration**, on any row, in either direction: the depths
  are model keyhole depths in micrometres, not a penetration, not a weld recipe
  and not a number to weld by.

## 6. How a case record changes this page, when one exists

The interface is already defined; nothing here anticipates its result.

1. A case record lands under `config/reference/` with the provenance block of
   `docs/full-weld-reference.md` §5 (solver, commit, mesh, extraction, licence,
   checksums, `calibrated: const false`).
2. `case_files()` in the example stops returning zero and the report's fourth
   section says so, with the count and the file names.
3. A **second residual** is printed next to the first — case depth against the
   surrogate's interpolated depth at the case's `(power_w, speed_mm_s,
   thickness_um)` — with the case's `definition`, `datum` and `steady_window_s`
   stated, because two solvers' "keyhole depth" differ by exactly that.
4. Nothing is calibrated by the arrival of a case: `calibrated` is `const false`
   in the schema, and a case may add a column, never close one.

Agreement is not the deliverable in step 3 either. The residual is.

## 7. Reproducing it

```sh
cargo run -q -p multiphysics --example validate_full_weld   # the report, ~7 s
cargo test -p multiphysics --example validate_full_weld     # 9 tests, ~13 s
python3 scripts/gates/gate_t77_full_weld_validation.py      # the acceptance gate
```

The tests pin what the report relies on rather than the model's numbers: a query
on a grid node answers with that node and only that node, the surrogate clamps
and flags instead of extrapolating, the table deepens with power and shallows
with speed away from the clamps, the interpolation error is measured and below
10 % of the table's own depth range, the residual is `surrogate − published`
with the sign that says which side is deeper, the published uncertainty is read
out of the ledger's own provenance text (an entry that quotes none yields
`None`, never an invented number), every anchor is a real ledger entry citing the
DOI it claims, the case-record counter excludes the schema, and the swept axes
carry the ledger's anchor values.

## 8. Related

| Document | What it holds |
|---|---|
| `docs/weld-surrogate.md` | the surrogate itself: axes, interpolation, its four measured limits |
| `docs/full-weld-reference.md` | the reference interface: the schema, the provenance block, the five steps from a run to a committed record |
| `docs/validation.md` | the 2-D plant against the same anchor, and the 20 ms run choice |
| `docs/measurement-uncertainty.md` | the three depth terms (axial resolution, keyhole-mapping error, shape bias) kept apart |
| `docs/calibration.md` | what a calibration would require, and why none was performed |
| `config/sources.json` | the provenance ledger: every number above with its `kind`, its DOI and its text |
