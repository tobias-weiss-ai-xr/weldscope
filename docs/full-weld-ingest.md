# Full-weld reference ingest: read the schema, compare only what exists

**Example:** `crates/pipeline/examples/full_weld_ingest.rs` —
`cargo run -q -p pipeline --example full_weld_ingest`
**Gate:** `python scripts/gates/gate_t81_full_weld_ingest.py`
**Reads:** `config/reference/full-weld-cases.schema.json` (always) and
`config/reference/full-weld-cases.json` (only when it exists)
**Case files in this repository:** none — `config/reference/` holds the schema
of `docs/full-weld-reference.md` and **no reference data**
**Dependencies added:** none — `multiphysics`, `sim` and `serde_json`, all
already dependencies of `pipeline`; no `jsonschema`, no solver, no data set

> **A reference ingest that today ingests nothing. No reference data. Not
> calibrated. No full CFD run. No predicted weld penetration.**
> The schema is a promise about the *shape* of a record, and a promise is not
> data. So the ingest reads the schema, looks for the container it declares,
> finds **no reference data**, prints exactly that, and explains what would be
> ingested if a case existed. It prints no CFD row it did not read from a file:
> no depth, no temperature, no spatter count, no placeholder case. There is
> **no full CFD run** behind this page — no OpenFOAM, no case directory, no
> mesh, no solver field — nothing here is **calibrated** against a case, an
> anchor or a cross-section, and no number on this page is a **predicted weld
> penetration**, in either direction.

## 1. The ingest in one picture

```text
   config/reference/full-weld-cases.schema.json        read, always: the required
        |                                              fields, the container it
        |                                              declares, the const-false
        |                                              flags, the status enum
        v
   config/reference/full-weld-cases.json               the container the schema names
        |
        +-- ABSENT --> "no reference data"             what would be ingested, in the
        |               (today's state)                schema's own words, and what
        |                                              that still would not be
        v
   one record per offline run                          shape check, then per record:
        |                                              status, extraction keys, stack
        v
   reduced-order plant at the case's operating point   keyhole depth, melt-pool depth,
        |                                              melt film, peak temperature
        v
   residual = surrogate - case                         printed with its sign, its share
                                                        of the case value, and the
                                                        modality gap beside it
```

The arrow that crosses the boundary carries a *record*, never a field. That is
the whole design of the interface (`docs/full-weld-reference.md`), and the
ingest is its first consumer: the schema has been in the repository since that
page was written (`gate_t73_full_weld_reference.py`), and until now nothing read
it — the page says so itself, and the reader it calls follow-up work is this.

## 2. The ingest format

The container is an **array of case records**, one per offline run, at the file
the schema declares (`x-weldscope.container.file`, today
`config/reference/full-weld-cases.json`). The ingest takes that name from the
schema instead of typing it, so a renamed container follows the schema and not
this example. A path given on the command line overrides it, which is how a case
file is read before it is committed:

```text
cargo run -q -p pipeline --example full_weld_ingest
cargo run -q -p pipeline --example full_weld_ingest -- path/to/cases.json
```

Each record must carry the schema's `required` fields — the ingest reads that
list from the file and prints it in the schema's own words, so this table is a
reading aid and not a second contract:

| Field | Unit | What the ingest does with it |
|---|---|---|
| `schema_version` | — | must be `full-weld-cases/1`; anything else is refused |
| `case_id` | — | printed as the row's name |
| `status` | — | anything but `imported` carries no extracted value, so no residual is printed for it |
| `power_w` | W | the plant's input power, nominal |
| `power_absorbed_w` | W | printed next to the nominal power when stated; **not** substituted for it |
| `speed_mm_s` | mm/s | the plant's travel speed |
| `material` | — | `name` printed; `stack[]` gives the layers, their names and thicknesses |
| `thickness_um` | µm | the stack total, used when the record declares no `stack` |
| `focus` | µm | `defocus_um` read and printed. **Only `0` is compared**: the plant has no focus axis, so a defocused case would be compared as if it were on focus, and an unstated focus is an unlisted parameter |
| `time_series` | s | the time base and columns; **not resampled and not replayed** |
| `keyhole_depth_um` | µm | `steady_mean_um` is the case side of the residual |
| `melt_pool_depth_um` | µm | `steady_mean_um` is the case side of a second, separate residual |
| `temperature_c` | °C | printed with its `location`; not compared (§4) |
| `spatter` | — | printed with its `method`; not compared (§4) |
| `source` | — | the provenance block; its three `const false` flags are enforced |
| `notes` | — | printed, because every case has a caveat |

Two rules the schema states and the ingest enforces, because they are what make
a record worth reading:

1. **A depth travels with its extraction.** `keyhole_depth_um` must carry
   `definition` + `datum` + `steady_window_s` + `steady_mean_um`. A record whose
   depth block is missing one of them is reported as **not compared**, with the
   missing key named — two solvers' "keyhole depth" differ by exactly that, and a
   bare number is not a comparable quantity.
2. **Three flags are `const false`.** `source.openfoam_run_performed_here`,
   `source.measured` and `source.calibrated`. A record that sets any of them to
   `true` — or omits it — is **refused**, not reported: it is claiming a run, a
   measurement or a calibration that this interface exists to deny.

## 3. What the ingest does with one record, in order

Each step is a reason to stop, and stopping is a finding rather than a failure:

| Step | If it fails | What is printed |
|---|---|---|
| 1. shape check | a required field absent, an unlisted field present, a wrong `schema_version`, a `const false` flag set | `REFUSED by the shape check`, one line per fault, no residual |
| 2. `status` | not `imported` | `NOT COMPARED` — a declared parameter set has no extracted value |
| 3. depth keys | `definition`, `datum`, `steady_window_s` or `steady_mean_um` absent | `NOT COMPARED`, the missing key named |
| 4. the values | a depth that is not a non-negative number, a power or a speed that is not positive | `NOT COMPARED` — a NaN residual would read as a comparison that never happened |
| 5. the focus | `defocus_um` is not `0`, or is not stated | `NOT COMPARED` — the plant has no focus axis, so an on-focus depth would answer a different question; the case's own values are still printed |
| 6. stack | not exactly two layers, a layer whose name is neither aluminium nor copper, a layer with no positive thickness | `NOT COMPARED` — the model's joint is a two-layer lap of the ledger's two materials, and a substitute would be a different physics |
| 7. the plant | conduction mode, no keyhole at the operating point | `NOT COMPARED` — there is no depth of the model's to put next to the case's |
| 8. the residual | — | printed, with the terms of §4 |

Step 6 is the narrowest part of the ingest and it is deliberately narrow. The
reduced-order model has thermal constants for **aluminium and copper only**
(`Material::aluminium`, `Material::copper`, the ledger's anchor pair), so the
match reads the *head* of a layer's designation — the part in front of its first
digit, which is where `Al 1050`, `Al 1050-H14` and `Cu-ETP` name their base
metal — and refuses to guess otherwise: `Ni-plated Cu` resolves to copper because
the head has no digit, while `Ti-6Al-4V`, `Steel 304` and `1.4301` do not
resolve at all. A false negative costs a "not compared" row; a false positive
would put a wrong material into a residual, which is not a trade this ingest
makes.

A refused record also makes the run **exit non-zero** (`2`), so a malformed case
file cannot slip past a CI run as a report that merely says little.

## 4. The residual, and what sits next to it

```text
  focus         : +0 um defocus
  keyhole       : 500.0 um steady mean, datum top_surface, window [0.01, 0.04] s
                  definition: SCRATCH deepest gas cell on the beam axis

  surrogate     : multiphysics at this operating point - keyhole 383.8 um, melt pool
                  750.0 um, melt film 366.2 um, peak 2470 C
  residual      : -116.2 um (-0.116 mm) = surrogate - case = 23 % of the case value
                  modality gap 0.220 mm sits next to it, joint.alcu.wpd_error_core_mm:
                  keyhole depth is not penetration depth
  melt pool     : +130.0 um = surrogate - case (a second quantity, kept apart)
```

The numbers above come from a **scratch fixture** used to exercise the code path
(a synthetic record, never written to `config/reference/`), and they are here to
show the *shape* of a row, not to report a case. No real row exists: see §5.

* **`surrogate` is the plant behind the surrogate table** of
  `docs/weld-surrogate.md`, run cold for 40 ms of simulated time at the case's
  own power, speed and stack thickness — the case's stack, not the ledger's. A
  case is one operating point, so the table's interpolation is not needed and its
  measured error term does not apply: this is the plant itself. When the case's
  operating point falls outside the table's swept box (200–1200 W, 50–350 mm/s,
  500–1400 µm) the row says so, because the table would have clamped it instead.
* **`residual` is `surrogate - case`, sign kept.** A surrogate that is too
  shallow and one that is too deep are different findings, and the share of the
  case value gives the size. The residual is a depth against a depth: the case's
  own `definition` and `datum` are printed above it, and a surrogate depth that
  is a blow-through clamp is flagged as not being a depth at all.
* **The modality gap is quoted, never subtracted.**
  `joint.alcu.wpd_error_core_mm` (0.220 mm, `sourced`) is the average
  weld-penetration-depth error of a single OCT beam placed on the keyhole bottom
  — the size of "keyhole depth is not penetration depth". Subtracting it from a
  residual would be a calibration, and nothing here is calibrated.
* **The melt pool is a second quantity.** Keyhole depth and melt-pool depth are
  kept apart by the interface and by this report, because the melt film below the
  keyhole bottom separates them. Two residuals, never one number standing for
  both.
* **A defocused case is printed and not compared.** The plant has no focus axis,
  so the `ref-alcu-800w-defocus-m20` / `-p20` pair of
  `docs/full-weld-reference.md` §4 would both be refused a residual — an on-focus
  depth answers a different question. The two records' own extracted depths are
  still printed, which is what a trend check between them needs: the comparison
  the interface wants there is case against case, and the model is not part of it.
* **Temperature and spatter are printed and not compared.** The plant carries one
  peak temperature, clamped at the boiling point, and no spatter mechanism at
  all; a case's temperature belongs to a stated `location` and its spatter to a
  stated `method`. Comparing them would manufacture agreement out of two numbers
  that do not describe the same quantity — the same refusal
  `docs/full-weld-validation.md` makes for three of its four anchors.

## 5. What is missing: no reference data

This is the whole of today's run:

```text
  container     : config/reference/full-weld-cases.json (ABSENT)
  case records  : 0 — the schema describes a record that does not exist
  schema claims : contains_data=false, container exists=false — a labelled
                  interface, not a data set

  NO REFERENCE DATA: no case record exists, so there is nothing to compare and
  this ingest compares nothing. It prints no CFD row, no depth, no temperature and
  no spatter count: every one of those would have to be invented here, and none is.
```

And what the report then lists, in its own words:

| Missing | What that means |
|---|---|
| **no full CFD run** | nothing in this repository ran a welding simulation: no OpenFOAM, no case directory, no mesh, no solver field, no log file |
| **no case record** | `config/reference/full-weld-cases.json` does not exist; the schema declares as much (`x-weldscope.container.exists: false`) |
| **no extraction** | no versioned script, no isosurface definition, no checksummed record, no `data_sha256` |
| **no validation** | no `jsonschema` validator is a project dependency, so the ingest's shape check is necessary and not sufficient; a record still needs a real validator (`docs/full-weld-reference.md` §7) |
| **no calibration** | not calibrated — nothing is fitted to a case, a published anchor or a cross-section |
| **no measurement** | a case is solver output; `measured` is `const false` and a record that claims otherwise is refused |
| **no site page** | the ingest prints to stdout; nothing in the web demo reads a case |

The six case slots of `docs/full-weld-reference.md` §4 are **not** records and
the ingest does not turn them into rows: they are operating points a future
offline run could fill, with every output column empty because no run exists.
Printing them as cases would be exactly the fabricated CFD row this task refuses
to produce.

## 6. Not calibrated, no full CFD run, no predicted weld penetration

Three statements the ingest prints on every run, and means:

* **Not calibrated.** A case record changes no constant of the model. It adds a
  residual next to the model-vs-published residual of
  `docs/full-weld-validation.md`, and the residual is the deliverable — agreement
  is not. `source.calibrated` is `const false` in the schema, and the ingest
  refuses a record that claims otherwise.
* **No full CFD run.** WeldScope runs no welding simulation: not in this example,
  not anywhere in the repository. The cases this ingest would read are someone
  else's solver output, produced offline on another machine, handed over as a few
  kilobytes of labelled record instead of gigabytes of licence-bound fields.
* **No predicted weld penetration.** The surrogate's depth is the keyhole depth
  this reduced-order model's energy balance produces; the case's depth is a
  solver's extracted quantity with its own definition and datum. Neither is a
  weld penetration, and neither may be reported as one.

## 7. Adding a case, when one exists

1. Get the run from whoever performed it, with the `source` block of
   `docs/full-weld-reference.md` §5 filled in. No commit hash, no case.
2. Extract with a versioned script; keep the fields out of the repository.
3. Validate the record against the schema with a real checker
   (`jsonschema` is not a project dependency — `docs/full-weld-reference.md` §7).
4. Commit the record under `config/reference/`, or read it from where it lives
   with the path argument, and re-run the ingest. A refused record exits `2`.
5. Read the residual next to the model-vs-published residual, with the case's
   own `definition`, `datum` and window, and the modality gap beside it. The
   residual is the finding; it is reported and not closed.

Until step 1 happens the ingest stays what it is now: a reader with nothing to
read, and a report that says so.

## 8. Tests

`cargo test -p pipeline --example full_weld_ingest` — **21 tests**, all passing.
They cover the schema reader (the required list, the four keys of a comparable
depth, the three `const false` flags, the declared container, `contains_data:
false`), the shape check (a complete record passes; a missing required field, an
unlisted field and a claimed calibration are each refused by name), the decision
order of §3 (`planned` → no residual, a depth without its `definition` → no
residual, a depth that is not a number → no residual, a power or speed that is
not positive → no residual, a defocused or unstated focus → no residual while
the case's own values are still printed, a layer with no thickness → no
residual, a single-layer stack → no residual, an unsupported alloy → no
residual), the
independence of the two residuals (a missing melt-pool depth costs only that
line), the material match (aluminium and copper resolve, `Ti-6Al-4V` and steel do
not), the plant answer (finite, with a keyhole, melt pool at least as deep), the
out-of-box flag, the report's refusal to print a bare `NaN`, and the arithmetic of
the residual (`surrogate - case`, sign and share).

The records those tests use are **synthetic fixtures built inside the test
module** — named `test-only-not-a-case`, stamped `TEST FIXTURE` in every free-text
field, never written to `config/reference/` and never printed by the example's
`main`. They exist so the ingest's own logic is exercised without a case file,
and they are not data, not a CFD case and not a reference.

## 9. Gate

`python scripts/gates/gate_t81_full_weld_ingest.py` checks that this page exists
and states its status terms (reference ingest, schema, no reference data, not
calibrated, no full CFD run, no predicted weld penetration), then runs the
example and requires its output to carry the same status. It checks the posture
of the ingest — schema read, no data invented, status printed — because there is
no data to check.
