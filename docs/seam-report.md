# Seam report — the per-seam quality record

One immutable JSON document per simulated seam: depth statistics in
micrometres, the defect events with their time windows, a verdict and a
stable record hash. It is WeldScope's answer to the traceability claim of
commercial coaxial-OCT systems — the vendor documents the welding depth for
100 % of every seam and stores the result in its quality data suite (a
coaxial-OCT weld-depth sensor class; the reference is carried by the
`coaxial-oct-250khz` preset's `physics.source`). WeldScope produces
the same *kind* of artefact from simulated data, and the browser demo lets you
download it.

> All numbers in a WeldScope record come from the **synthetic** simulator
> (`crates/sim`). They demonstrate the traceability workflow; they are not
> sensor measurements and the example physics block below is illustrative,
> not a calibrated instrument.

* Crate: `crates/report` (depends on `serde`/`serde_json` only)
* Browser entry point: `seam_report_json(sim_json, profiles)` in
  `crates/webcore/src/report_binding.rs`
* Reference: `Boley et al. 2019, doi:10.1016/j.optlaseng.2019.03.014` and
  `Xie et al. 2023, doi:10.3390/s23115223` (`docs/literature.md`): percentile
  filtering is the robust depth estimator for OCT weld-depth data — which is
  why the record reports percentiles, not only a mean.

## How a record is produced

```
recipe (SimConfig JSON, optional physics block, expected defect windows)
  └─ KeyholeModel: one interferometric spectrum per A-scan        (crates/sim)
      └─ SdOct::process: one log-power depth profile per A-scan   (crates/core)
          └─ SdOct::peak_depth(profile, 0, depth_bins): keyhole depth in bins
              └─ × physics.depth_bin_um (1.0 when physics is absent) → µm
                  └─ report::build(seam_id, SeamInput { .. }) → SeamReport
                      └─ SeamReport::to_json() → the downloadable document
```

The browser binding `seam_report_json` takes the very recipe string the demo
passed to `process_run` and the row-major profile buffer it returned, takes
the profile width from `SdOct::new(SPEC_BINS, PAD_LEN, vec![50.0; SPEC_BINS]).depth_bins`,
reads `ascan_rate_hz` from the `physics` block (80 000 Hz without one),
derives the seam id from the recipe seed (`seam-<seed>`) and stamps
`started_unix_s = 0` (the browser adds its own clock). If anything cannot be
interpreted — not JSON, not a `SimConfig`, a profile buffer whose length is not
a multiple of the profile width — it returns `{"error": "..."}` instead of
panicking.

## Fields

| Field | Type | Meaning |
|---|---|---|
| `schema_version` | number | `1`; bumped on incompatible changes. |
| `seam_id` | string | Identifies the seam. Browser binding: `seam-<recipe seed>`. |
| `recipe` | string | The recipe document, verbatim, as JSON text. Reproducing the record needs nothing else than this text. |
| `started_unix_s` | number | UNIX seconds of the seam start. `0` from the browser (the demo stamps its own clock). |
| `ascan_rate_hz` | number | `physics.ascan_rate_hz`, or `80000` for a recipe without `physics`. |
| `n_ascans` | number | Number of A-scans in the seam. |
| `duration_ms` | number | `n_ascans / ascan_rate_hz * 1000`. |
| `depth_um` | object | Depth statistics, see below. Micrometres with a `physics` block, bins without one. |
| `defects` | array | Defect events, see below. Expected windows first (recipe order), then detected events in time order. |
| `verdict` | object | `{"value": "ok" \| "nok", "reason": "..."}`, see below. |
| `record_hash` | string | 16 lowercase hex digits, see "Record hash". |

### Depth statistics (`depth_um`)

| Field | Meaning |
|---|---|
| `min`, `max` | Smallest and largest depth of the seam. |
| `p05`, `median`, `p95` | Nearest-rank percentiles of the sorted trace: the `ceil(p/100 · n)`-th smallest sample (1-based), clamped to `[1, n]`. No interpolation, no averaging: a percentile is always a measured value. |
| `mean` | Arithmetic mean (for comparison with the literature, which reports mean depth errors). |

Why percentiles: keyhole-depth traces contain dropouts and spatter spikes,
and the literature's validated estimators for OCT weld depth are percentile
filters (Boley et al. 2019, Xie et al. 2023, both in `docs/literature.md`).
`p05`/`p95` bound the stable part of the distribution; a mean alone is pulled
by every outlier.

### Defect events (`defects[]`)

| Field | Type | Meaning |
|---|---|---|
| `kind` | string | `spatter`, `pore`, `incomplete`, `humping` for expected windows (the recipe's names); `incomplete` for detected events. |
| `start_ms`, `end_ms` | number | Time window in milliseconds from the seam start. |
| `expected` | bool | `true`: taken from the recipe's `defects` windows (`start_s`/`end_s` × 1000). `false`: detected in the depth trace. |

Detection rule for unexpected events: an A-scan whose depth is **more than
30 % below the median of the preceding up to 32 A-scans** counts as an
incomplete-penetration event; consecutive flagged scans are merged into one
event spanning `[first scan, last scan + 1)` so that a single bad A-scan
still has a width. The rule is a *step* detector: a gradual ramp that stays
within 30 % of its local reference is not flagged (the expected window and the
`p05`/`min` statistics still show it). An A-scan with no detectable peak
reads as depth `0`, i.e. as incomplete.

### Verdict

`value` is `nok` when at least one defect event — expected **or** detected —
exists, otherwise `ok`. `reason` names the kinds found (`"defects found:
spatter, incomplete"`) or states that the seam is defect free
(`"seam is defect free"`). The verdict is deliberately conservative: an
expected defect the simulation injected is a defect of the seam whether or not
the detector found it.

## Record hash

`record_hash` is a 64-bit **FNV-1a** over the **canonical JSON** of the record
*without* the `record_hash` field, printed as 16 lowercase hex digits:

1. Serialize the record as JSON, drop the `record_hash` member.
2. Canonicalise: object keys sorted (recursively), no whitespace at all,
   arrays keep their order, strings JSON-escaped, numbers in serde_json's
   shortest round-trip form (32-bit fields are widened to 64-bit first, so
   `616.1245` is hashed as `616.12451171875`).
3. FNV-1a: `h = 14695981039346656037`; for every UTF-8 byte `b`:
   `h = (h XOR b) * 1099511628211` (wrapping multiplication, 64 bit).
4. Print with `{:016x}`.

Implemented inline in `crates/report` (no dependency) and covered against the
published FNV-1a test vectors. Recomputing the hash from a stored document
reproduces the stored value (`record_hash` is excluded, so the document is
self-verifying). It is a **stability check** — the same recipe and seed always
yield the same hash and any changed value changes it — not a cryptographic
signature: FNV-1a is not collision resistant.

## Mapping to the traceability claim

| Claim (commercial in-process OCT quality monitoring) | WeldScope |
|---|---|
| Every seam gets one quality record. | One `SeamReport` per `seam_report_json` call, i.e. per demo run; the demo downloads it as JSON. |
| The welding depth of 100 % of the seam is documented. | `depth_um` summarises *every* A-scan of the run (`n_ascans` of them); percentiles bound the whole seam, not a sample. |
| The record names the defects and the result. | `defects[]` with time windows and `verdict` with an explicit reason. |
| The stored record is attributable and reproducible. | The record embeds the recipe (`recipe`) and the seed (`seam_id`, `recipe.seed`); `sim` is deterministic per seed, so the same recipe reproduces the same depth trace, the same document and the same `record_hash`. |
| Data integrity. | `record_hash` lets a storage side verify that a document is unchanged. |

Reproduce a record: keep the recipe JSON text (it is inside the document),
run `generate_spectra`/`process_run` with it for `n_ascans` A-scans, call
`seam_report_json` with the same profile buffer and compare `record_hash`.
`started_unix_s` is the only field that is not a function of the recipe; the
browser binding therefore fixes it to `0`.

## Example document

Produced in the browser pipeline (seed 7, 256 A-scans, `noise_amp` 4.0,
`depth0_bins` 300, `osc_amp_bins` 10, `osc_hz` 120) from this recipe, whose
`physics` block is **illustrative**: 80 kHz, 2 µm per bin, so the nominal
depth is 600 µm. Its windows lie inside the 256-A-scan span (3.2 ms):
spatter 0.2–0.4 ms, incomplete 0.6–0.9 ms.

```json
{"seed":7,"noise_amp":4.0,"dc_level":50.0,"peak_amp":120.0,"peak_width_bins":4.0,
 "depth0_bins":300.0,"osc_amp_bins":10.0,"osc_hz":120.0,
 "defects":[[0.0002,0.0004,"spatter"],[0.0006,0.0009,"incomplete"]],
 "physics":{"name":"example","source":"docs/seam-report.md (illustrative)",
            "ascan_rate_hz":80000.0,"depth_bin_um":2.0}}
```

```json
{
  "schema_version": 1,
  "seam_id": "seam-7",
  "recipe": "{\"seed\":7,\"noise_amp\":4.0,\"dc_level\":50.0,\"peak_amp\":120.0,\"peak_width_bins\":4.0,\"depth0_bins\":300.0,\"osc_amp_bins\":10.0,\"osc_hz\":120.0,\"defects\":[[0.0002,0.0004,\"spatter\"],[0.0006,0.0009,\"incomplete\"]],\"physics\":{\"name\":\"example\",\"source\":\"docs/seam-report.md (illustrative)\",\"ascan_rate_hz\":80000.0,\"depth_bin_um\":2.0}}",
  "started_unix_s": 0,
  "ascan_rate_hz": 80000.0,
  "n_ascans": 256,
  "duration_ms": 3.2,
  "depth_um": {
    "min": 1.8965391,
    "p05": 350.1939,
    "median": 616.1245,
    "mean": 588.0549,
    "p95": 619.9994,
    "max": 659.79663
  },
  "defects": [
    {
      "kind": "spatter",
      "start_ms": 0.2,
      "end_ms": 0.4,
      "expected": true
    },
    {
      "kind": "incomplete",
      "start_ms": 0.6,
      "end_ms": 0.9,
      "expected": true
    },
    {
      "kind": "incomplete",
      "start_ms": 0.675,
      "end_ms": 0.9,
      "expected": false
    },
    {
      "kind": "incomplete",
      "start_ms": 1.1875,
      "end_ms": 1.2,
      "expected": false
    }
  ],
  "verdict": {
    "value": "nok",
    "reason": "defects found: spatter, incomplete"
  },
  "record_hash": "790b7e7da36dc30d"
}
```

Reading the example:

* `median` 616 µm sits around the 600 µm nominal depth: the keyhole
  oscillation (±10 bins = ±20 µm at 120 Hz) is slow compared with the 3.2 ms
  seam, so the trace rises from 600 µm towards 620 µm and `p95` 620 µm is its
  upper band.
* The recipe's two windows appear as the two `expected: true` events, in
  milliseconds.
* The simulated incomplete window ramps the keyhole down to 35 % of its
  nominal depth. The step detector flags the scans from 0.675 ms — the point
  where the ramp has crossed the 30 % threshold — to the end of the window:
  one merged event, `expected: false`, lying inside the expected window.
* `min` 1.9 µm and the one-scan event at 1.1875–1.2 ms come from a single
  A-scan outside every recipe window on which the keyhole peak was weaker than
  the residual near-surface lobe at bin 0 of the profile, so the peak picker
  reported a depth of about one bin. The record keeps it (a real system must
  show its false positives too); a consumer that wants only sustained events
  can filter by width.
* `p05` 350 µm is the footprint of the incomplete ramp: 5 % of the seam lies
  below 350 µm although the median is 616 µm — exactly the kind of statement a
  mean (588 µm) hides.

## Contract summary

* Input to `report::build`: `SeamInput { recipe, ascan_rate_hz, depth_um:
  one depth per A-scan, expected: [(start_s, end_s, kind)], started_unix_s }`.
* Output: the `SeamReport` above, serialisable and deserialisable
  (`serde`), snake_case field names, `verdict.value` is `"ok"` or `"nok"`.
* `report::build` is pure: identical inputs give an identical document and
  an identical hash on every platform (wasm32 and host builds alike).
