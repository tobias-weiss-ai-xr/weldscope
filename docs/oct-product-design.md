# OCT product design-space sweep — software-only, synthetic, not calibrated

**Model name:** `oct-product-design-sweep` (constant set v1)
**Code:** `crates/pipeline/examples/oct_product_sweep.rs`
**Command:** `cargo run -q -p pipeline --example oct_product_sweep`
(add `-- --json` for the same rows as one JSON object)
**Gate:** `python scripts/gates/gate_t61_oct_product_design.py`

> **No hardware exists.** This page is a **design tool**, not a sensor
> validation. There is no camera, no spectrometer, no FPGA board, no bitstream,
> no synthesis run and no timing report behind any number here. The A-scans are
> **synthetic** (a deterministic depth ramp), the mesh clocks are *model* counts
> and the resources are an estimate fitted to published synthesis rows. Nothing
> on this page is **calibrated** against a cross-section, nothing is a measured
> product accuracy, and there is **no predicted weld penetration** — the sweep
> sizes a compute pipeline and says nothing about how deep a weld goes.

## 1. The question it answers

No hardware exists, so the cheapest product-improvement step is the one that
costs nothing but CPU time: **sweep the design space in software and find where
the compute pipeline stops keeping up.**

The question is narrow and answerable: *given the reference 2048-point mesh of
`fpgasim`, which A-scan rate can which tile / DSP / clock combination serve
without dropping frames, and what does each combination cost in DSP48, BRAM36
and fitted LUT/FF?* The answer is a table and a Pareto front, both arithmetic on
models the repo already had: `fpgasim::SimConfig` (the mesh),
`fpgasim::control::ramp_frames` (the stimulus), `pipeline::run_pipeline` (the
timing) and `fpgasim::area::estimate` (the resources). The sweep adds **no new
model constant and no third-party dependency** — it is a loop over four
existing APIs.

## 2. The design space

| Axis | Values | Kind | Why these values |
|---|---|---|---|
| A-scan rate | 40 k, 100 k, **250 k**, 312 k Hz | swept, `sourced` context | 250 kHz is the sensor class of `config/presets/coaxial-oct-250khz.json` (`docs/literature.md` "Product reference"); 40 kHz is the published acquisition rate of an OCT + photodiode study (Brežan 2023, `doi:10.2351/7.0000803`); 312 kHz is the second anchor of the published `fpgasim` contract. None is a rate this repo measured |
| Stress anchor | 500 kHz | `assumption` (design point) | beyond the sensor class, swept only to show where the modelled envelope ends — the rows that drop frames live here. No sensor in `docs/literature.md` runs at 500 kHz and no product claim is attached to it |
| Tiles | 16, 32, 64 | swept | each must divide `n = 2048` so every tile owns an equal slice of local memory (`SimConfig::validate`) |
| DSP48 per tile | 4, 8 | swept | one complex multiply needs four, so both keep the mesh model's one-butterfly-per-tile-per-clock assumption; the difference between them is area, not timing |
| Clock | 250 MHz, 600 MHz | swept, `assumption` | 250 MHz is the published `fpgasim` contract clock; **600 MHz is a labelled design point** — a clock a modern FPGA family reaches on paper, not a figure this repo closed timing on |

Held fixed for every row, so the sweep varies only what a product designer can
choose without changing the optical recipe:

| Fixed | Value | Kind |
|---|---|---|
| Transform length `n` | 2048 bins (the preset's raw spectrum length) | `sourced` (recipe) |
| Stimulus | 32 frames of `ramp_frames`, target bin 300 | `assumption` (a stimulus, not a weld pool) |
| Realtime API cost | 0.5 µs per profile | `assumption` (not a benchmark) |
| Downstream chain cost | 0.2 µs per frame (`pipeline::DOWNSTREAM_LATENCY_US`) | `assumption` |
| Queue capacity | 4 frames | `assumption` |
| Sensor latency | 3.3 µs (`pipeline::SENSOR_LATENCY_US`) | `assumption`; shifts every frame equally, so it is reported but is **not** part of the demand |

## 3. The metrics

Every column of the table is a model output or a labelled assumption. None is a
measurement.

| Column | Definition | Where it comes from | Kind |
|---|---|---|---|
| `rate` | A-scans per second | input | swept |
| `period` | `1e6 / rate`, in µs | arithmetic | `derived` |
| `fpga` | the mesh's per-frame demand in steady state: batch makespan per frame (`PipelineReport::fpga_service_us`) | counted by `fpgasim::run_mesh` at the config's clock | model count, not silicon |
| `demand` | the slowest stage's demand: `max(fpga, api + downstream)` (`service_time_us`) — the stages overlap, so only the bottleneck limits the rate | `pipeline::run_pipeline` | model + assumptions |
| `meets` | `demand <= period && drops == 0` | `PipelineReport::meets_rate` | `derived` |
| `drops` | frames dropped because the queue was full when they arrived | the pipeline's tandem-FIFO model | `derived` |
| `DSP` | `tiles * dsp_per_tile` | `SimConfig::dsp_total` | exact arithmetic |
| `BRAM36` | `ceil((n*64 + (n/2)*64) / 36 864)` | `fpgasim::area::bram36_count` | exact arithmetic |
| `LUT`, `FF` | `dsp * fitted-per-DSP`, fitted to two published AMD FFT v9.1 out-of-context synthesis rows | `fpgasim::area::estimate` (PG109, <https://docs.amd.com/r/en-US/pg109-xilinx-fft>) | **estimate, ±20 % band, not a synthesis result** |

Two properties of this model are worth stating before the numbers are read,
because both shape the trade-off:

* **`BRAM36` never moves.** It depends only on `n` (2048 bins → 6 blocks), and
  `n` is fixed, so the whole sweep reports 6. Block RAM is not a lever here; the
  levers are tiles, DSP per tile and clock.
* **The demand does not depend on the rate.** Only the period does. A design has
  one demand and one modelled ceiling `1e6 / demand`; the rate rows of one design
  differ only in how much slack that demand has.

## 4. The sensor-class reference

The header of every run reprints the reference figures of the sensor class, read
at run time from `config/presets/coaxial-oct-250khz.json` (never hard-coded in
the example):

| Quantity | Reference figure | Status |
|---|---|---|
| A-scan rate | 250 kHz | **sensor-class** reference, not a measurement |
| Axial resolution | 12 µm | **sensor-class** reference, not a measurement |
| Measuring range | 0.5–5 mm | sensor-class reference |
| Wavelength | 820–860 nm | sensor-class reference |
| Depth bin | 5 µm (1024 bins × 5 µm = 5.12 mm) | a WeldScope model choice, not a datasheet figure |

**The 12 µm axial resolution is a sensor-class reference figure carried for
orientation, and no row of the sweep depends on it**: the mesh works in bins, and
axial resolution never enters the timing arithmetic. It is not a resolution this
repo achieves, not a calibrated depth error, and not a product accuracy claim.
`docs/literature.md` records that none of the snapshot abstracts prints an OCT
axial resolution at all, and the embedded corpus is silent on the same point.

## 5. Example output

An excerpt of a real run (`cargo run -q -p pipeline --example
oct_product_sweep`, about 20 s): the four swept rates plus the stress anchor for
two of the twelve designs, then both Pareto fronts. The full table has 60 rows =
12 designs × 5 rates and is reproduced by the command.

```text
OCT product design-space sweep — software-only, synthetic, not calibrated

Sensor-class reference (read from config/presets/coaxial-oct-250khz.json):
  A-scan rate 250000 Hz | axial resolution 12 um | measuring range 0.5-5 mm | wavelength 820-860 nm | depth bin 5 um
  The 12 um axial resolution is a sensor-class reference figure, not a measurement, and no row of this sweep depends on it: the mesh works in bins.

  rate    period     fpga   demand  meets  drops   DSP BRAM36      LUT       FF  band tiles  dsp clock
   kHz        us       us       us                                                          /tile   MHz
     40    25.000    2.852    2.852    yes      0    64      6     6576    11644   20%    16    4   250
    100    10.000    2.852    2.852    yes      0    64      6     6576    11644   20%    16    4   250
    250     4.000    2.852    2.852    yes      0    64      6     6576    11644   20%    16    4   250
    312     3.205    2.852    2.852    yes      0    64      6     6576    11644   20%    16    4   250
*   500     2.000    2.852    2.852     NO      6    64      6     6576    11644   20%    16    4   250
     40    25.000    0.308    0.700    yes      0   256      6    26303    46577   20%    64    4   600
    100    10.000    0.308    0.700    yes      0   256      6    26303    46577   20%    64    4   600
    250     4.000    0.308    0.700    yes      0   256      6    26303    46577   20%    64    4   600
    312     3.205    0.308    0.700    yes      0   256      6    26303    46577   20%    64    4   600
*   500     2.000    0.308    0.700    yes      0   256      6    26303    46577   20%    64    4   600

Pareto front per clock (minimise DSP48 and LUT, maximise the modelled ceiling 1e6 / demand):

  250 MHz (the published fpgasim contract clock):
    DSP BRAM36      LUT       FF tiles  dsp    ceiling highest swept   serves
                                       /tile kHz (model)   kHz served   all 4?
     64      6     6576    11644    16    4        351          312      yes
    128      6    13152    23289    32    4        674          312      yes
    256      6    26303    46577    64    4       1351          312      yes

  600 MHz (a labelled design point — no timing closure behind it):
     64      6     6576    11644    16    4        842          312      yes
    128      6    13152    23289    32    4       1429          312      yes

Cheapest design per swept rate (least DSP48 that serves it with no drops):
      40 kHz -> tiles 16 x  4 DSP @ 250 MHz =  64 DSP48, 6 BRAM36, ~6576 LUT / ~11644 FF
     250 kHz -> tiles 16 x  4 DSP @ 250 MHz =  64 DSP48, 6 BRAM36, ~6576 LUT / ~11644 FF  <- the preset's sensor-class rate
     312 kHz -> tiles 16 x  4 DSP @ 250 MHz =  64 DSP48, 6 BRAM36, ~6576 LUT / ~11644 FF

Bottleneck note: above 1429 kHz the API + downstream stage (0.7 us, an assumption) is slower than every mesh here, so no tile count or clock lifts the ceiling further.
```

## 6. Pareto / trade-off reading

The front is printed **per clock**, because the two clocks are not the same
question: 250 MHz is the contract clock of the published model, 600 MHz is a
labelled design point with no timing closure behind it. A reader who does not
believe 600 MHz should read the 250 MHz front only.

| Observation | What it says | What it does **not** say |
|---|---|---|
| **The cheapest design serves every swept rate.** 16 tiles × 4 DSP @ 250 MHz (64 DSP48, 6 BRAM36) has a modelled demand of 2.852 µs against a 4 µs period at 250 kHz — 29 % slack | within this model, no tile count, DSP count or clock is needed to cover the 40–312 kHz range; the product question "how much FPGA do I need for 250 kHz" has the answer "the smallest mesh here" | that 64 DSP48 is enough in silicon. The 2.852 µs is a *model* count of the mesh, and no place-and-route has been run |
| **Headroom is bought with tiles.** 32 tiles: 674 kHz ceiling for 128 DSP48; 64 tiles: 1351 kHz for 256 DSP48 — roughly linear in DSP | if a faster sensor class arrives, the mesh scales by replication, and the price is known before any hardware is bought | that the scaling survives a real memory interface: the model's mesh reads and writes local memory with no contention, arbitration or NoC latency |
| **The 8-DSP-per-tile designs are dominated everywhere.** They double DSP48 and the fitted LUT/FF with *no* timing change | within the model, extra multipliers per tile buy nothing, because the mesh retires one butterfly per tile per clock either way | that 8 DSP per tile is useless in a real design — the model simply does not represent the sub-butterfly parallelism a second multiplier bank could retire |
| **The stress anchor shows the edge.** At 500 kHz (2 µs period) the 16-tile, 250 MHz designs drop 6 of 32 frames; the 600 MHz designs drop none | the failure mode is *queueing*, not a wrong answer: dropped frames are counted, never served, and `meets_rate` goes false | that 500 kHz is a product rate. It is a labelled stress anchor, and the rows that fail are the point of it |
| **The API becomes the ceiling.** Above ≈1429 kHz the API + downstream stage (0.7 µs, an assumption) is slower than every mesh in the sweep | beyond that point, no tile count or clock helps; the next lever is the API assumption itself | that a real realtime API costs 0.5 µs. A real hop is 10–100 µs (see `pipeline --api-sweep`), which would move the ceiling by two orders of magnitude |

The one-line product reading: **at the 250 kHz sensor class the design is not
compute-bound in this model, so the sweep's value is the *shape* of the
trade-off (tiles buy headroom, DSP-per-tile buys nothing, BRAM is fixed), not a
reason to buy a bigger part.**

## 7. What is possible without hardware

* **The envelope of a design space.** Which combinations keep up, which drop
  frames, and how the failure appears (queue growth, then drops).
* **The cost side of the trade-off**, exactly where it is arithmetic: DSP48 and
  BRAM36 counts are counts, and they are trustworthy as counts of *this mesh
  plan*, if not of a placed design.
* **The sensitivity of the ceiling to each lever**, so that a hardware budget is
  spent on the lever that matters (tiles, clock) and not on the one that does not
  (DSP per tile, at ≥4).
* **The bottleneck order.** The sweep shows where the mesh stops being the
  limiting stage (the API assumption at ≈1429 kHz), which is what decides whether
  the next engineering hour goes into the FPGA or into the host path.
* **A reproducible baseline** to compare a real synthesis against, once hardware
  exists: the same `SimConfig` is what `fpgasim` reports, so a measured bitstream
  can be compared row for row with this table.

## 8. What is not possible without hardware

* **Timing closure.** No clock here is proven achievable. 600 MHz is a design
  point, and even 250 MHz has no place-and-route behind it.
* **A synthesis result.** LUT/FF are a two-point fit to published AMD FFT v9.1
  rows with a ±20 % band; DSP48 and BRAM36 are counts of *our* memory plan, not
  of a routed design. No BRAM estimate covers twiddle ROMs or frame buffers.
* **A measured A-scan or a measured product rate.** Every A-scan here is
  synthetic, and no rate was measured on any device.
* **A calibrated depth, a depth error, an accuracy.** The sweep has no depth
  output at all; `docs/calibration.md` records that hardware calibration is
  blocked, and `docs/validation.md` records the model-vs-published residual that
  is still open.
* **A weld-penetration prediction.** Nothing here predicts weld penetration, in
  any process, at any rate.
* **Real-time software cost.** The 0.5 µs API figure is an assumption; the
  downstream 0.2 µs is not a benchmark of the Rust chain.
* **A power figure.** This sweep reports no power; `fpgasim`'s power module is
  the place that model lives, and it is a model too.

## 9. Hardware-ready path

The sweep is **hardware-ready** in the sense that matters: nothing in it has to be
rewritten when hardware arrives — only labelled constants get replaced by
measured ones, in the crates that already carry them. The path, in order:

1. **Pick a part and synthesize.** Take the Pareto design of §6 (16 tiles ×
   4 DSP @ 250 MHz to start) into AMD Vivado, run out-of-context synthesis on the
   2048-point core, and replace `fpgasim::area::CALIBRATION`'s two published rows
   with the *measured* LUT/FF of that build. `area::estimate` then reports the
   real fit and its band, with no code change beyond the calibration rows.
2. **Close timing at the claimed clock.** Replace the modelled `clock_hz` with
   the clock the placed design actually meets (WNS ≥ 0). Until then 250 MHz is a
   contract figure and 600 MHz is a design point; afterwards both are data.
3. **Measure the mesh demand.** Run the bitstream on a batch of known A-scans and
   time it: `fpga_service_us` (2.852 µs at 16 tiles / 250 MHz here) becomes a
   measurement, and the per-frame clocks replace `run_mesh`'s count.
4. **Measure the API and downstream costs.** `run_pipeline`'s `api_latency_us`
   argument and `pipeline::DOWNSTREAM_LATENCY_US` are the two numbers a real host
   replaces first — and §6 shows the API is the ceiling above ≈1429 kHz, so this
   is the measurement that decides the next design round.
5. **Then, and only then, the sensor.** A real OCT front end replaces
   `ramp_frames`; the sensor-class figures of §4 become measured ones, and the
   axial resolution stops being a reference figure. The depth calibration that
   follows is a separate protocol (`docs/calibration.md`) and is out of scope of
   this sweep.
6. **Re-run the same sweep.** Every step above changes a constant, not a line of
   the design-space logic, so the table and both fronts stay comparable across the
   whole path from model to hardware.

What the hardware path will **not** change: the sweep is and stays a design tool.
A measured bitstream makes the timing columns data; it does not make the A-scans
real, it does not calibrate a depth, and it never turns into a weld-penetration
prediction.

## 10. Provenance

* Code: `crates/pipeline/examples/oct_product_sweep.rs`, composing
  `fpgasim::SimConfig`, `fpgasim::control::ramp_frames`,
  `pipeline::run_pipeline` and `fpgasim::area::estimate`. No new dependency, no
  new model constant.
* Sensor-class reference: `config/presets/coaxial-oct-250khz.json`, whose
  `physics` block carries the 250 kHz / 12 µm / 0.5–5 mm / 820–860 nm figures
  with their provenance; `docs/literature.md` "Product reference" quotes them and
  states that the snapshot abstracts print no OCT axial resolution.
* Resource calibration: AMD PG109 (FFT v9.1) out-of-context synthesis rows, as
  used by `fpgasim::area`; the ±20 % band is the model's own statement of what it
  does not know.
* Timing: `fpgasim::run_mesh` on `BASELINE_VARIANT` — a model count of a
  work-stealing tile mesh, not silicon timing.
* **Status of every number on this page: synthetic, not calibrated, an estimate
  where it is not a count, and with no predicted weld penetration.**
