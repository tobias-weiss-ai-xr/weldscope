# OCT software bench: the virtual OCT bench

**Model name:** `oct-virtual-bench` (constant set v1)
**Code:** `crates/core/examples/virtual_oct_bench.rs`
**Command:** `cargo run -q -p core --example virtual_oct_bench`
**Gate:** `python scripts/gates/gate_t68_virtual_oct.py`
**Tests:** 5 unit tests inside the example
(`cargo test -p core --examples`), plus the relations the bench asserts on its
own output before it prints anything (§8)
**Dependencies added:** none — the bench uses `core`'s existing `SdOct`,
`PAD_LEN` and `SPEC_BINS`, and a 20-line deterministic LCG for its noise

**Second example on this page — the sensitivity sweep (§10):**
**Code:** `crates/core/examples/oct_sensor_sensitivity.rs`
**Command:** `cargo run -q -p core --example oct_sensor_sensitivity`
**Gate:** `python scripts/gates/gate_t69_oct_sensitivity.py`
**Tests:** 7 unit tests inside the example (`cargo test -p core --examples`)
**Dependencies added:** none

**Third example on this page — the software-in-the-loop replay (§11):**
**Code:** `crates/pipeline/examples/oct_software_hil.rs`
**Command:** `cargo run -q -p pipeline --example oct_software_hil`
**Gate:** `python scripts/gates/gate_t70_oct_software_hil.py`
**Tests:** 6 unit tests inside the example (`cargo test -p pipeline --examples`)
**Dependencies added:** none — it composes `pipeline::run_pipeline`,
`pipeline::run_closed_loop` and `fpgasim::control::depth_stimulus`, all of which
the `pipeline` crate already depends on

> **Synthetic. Not calibrated. No hardware validation.**
> **No predicted weld penetration.**
> There is no spectrometer, no camera, no light source, no
> sample arm, no FPGA and no acquisition behind any number on this page. The
> **virtual OCT bench** *invents* its spectrometer, its source spectrum, its
> noise and its sample arm out of labelled model choices, writes
> **synthetic** A-scans for known **synthetic** depths, and pushes them through
> the real processing chain. It is **not calibrated** — no measured k-grid, no
> measured A-scan, no reference artefact and no cross-section is used anywhere
> — so its residuals are processing-chain residuals and **not** a sensor
> accuracy, **not** a depth calibration and **not** a validation. There is
> **no hardware validation** for anything here, and the bench makes
> **no predicted weld penetration**: its depth targets are numbers typed into
> a constant, not weld pools.

## 1. What a virtual OCT bench is

The repo's depth chain (`core::SdOct`: reference subtraction → k-resampling →
Hann window → real FFT → log-compressed depth profile → `peak_depth`) is
normally fed by `crates/sim`'s depth-domain mesh, which generates A-scans by an
inverse FFT *from* a depth profile. That is a fine simulation, but it never
asks the question a bench exists to ask: *if I write a physical interferogram
at a known depth, does the chain give me that depth back, and how far off is
it?*

The **virtual OCT bench** answers it without hardware:

```text
   model choices              synthetic A-scans                the real chain
  ┌──────────────────┐   ┌───────────────────────────┐   ┌──────────────────────────────┐
  │ k-grid (860->820 │   │ sample: src(k)·(1+R·cos   │   │ SdOct::with_grid(grid, ref)  │
  │ nm, N = 2048)    │──>│        2·n·z·k))           │──>│  - reference A-scan          │
  │ source (Gaussian)│   │ + read + shot noise        │   │  - k-resample onto uniform k │
  │ noise (read+shot)│   │ reference: src(k) + noise  │   │  - Hann, real FFT, 10·log10  │
  │ refractive index │   │ (independent realisation)  │   │  - peak_depth (gate + blind) │
  │ depth targets    │   └───────────────────────────┘   └──────────────────────────────┘
  └──────────────────┘                     │                                │
                                    known depth z                measured depth z'
                                                                         │
                                                       residual z' - z, uncertainty band
```

Every arrow is software. The bench is the cheapest possible regression test of
the depth chain's *fidelity* (does it return the depth it was given?) and the
cheapest possible demonstration of *why the k-grid hook exists* (§7).

## 2. The inputs

Every input is a labelled model choice in the example file. **No constant on
this page is attributed to a paper or a product datasheet**, so none carries a
DOI or a `config/sources.json` entry: they are `assumption`s a reader can
change in the file, and the bench re-derives everything downstream. They are
not model constants read by the pipeline; anyone who reuses one elsewhere has
to give it its own ledger entry.

| Input | Value | Kind | Why this value |
|---|---|---|---|
| k-grid | `N = 2048` pixels spanning 860 → 820 nm, resampled onto `N` **uniform-k** samples | `assumption` | a synthetic spectrometer with the repo's reference mesh length (`core::SPEC_BINS`); the span is a 40 nm window around the source, in the neighbourhood of the sensor-class figures `config/presets/coaxial-oct-250khz.json` carries for orientation — a choice, not a datasheet |
| Source spectrum | Gaussian in wavelength, centre 840 nm, FWHM 20 nm | `assumption` | a smooth, single-line source; nothing about a real SLD or swept laser is claimed |
| Sample-arm reflectivity | 0.35 of the source DC | `assumption` | one strong reflector, so the peak stands ~43 dB over the floor and the peak picker is never in doubt |
| Refractive index | group index 1.5 of the synthetic sample arm | `assumption` | a **model choice**, not a weld-pool, alloy or plasma value; §6 explains why it cancels inside the bench |
| Detector noise | read noise `σ_read = 1 %` of the mean source level **plus** shot noise `σ² = α·S` with `α = 0.1 %`, added independently to the sample A-scan and to its reference A-scan | `assumption` | two independent realisations, because a real background is a second acquisition and not the same noise subtracted from itself |
| Depth bin | **derived, not assumed**: `depth_bin_um = π / (n · Δk · N)` = 5.8738 µm | `derived` | follows from the k-grid and the refractive index; it is printed, never typed in |
| Depth targets | 250, 500, 750, 1000, 1500, 2000 µm | `assumption` | six synthetic depths spread over the range; 2000 µm is the repo's nominal keyhole depth, quoted as an anchor and nothing more |
| Noise seeds | 8 independent realisations per target, from a deterministic LCG | `assumption` | enough to estimate the scatter, cheap enough to run 48 measurements |
| Control spectrometer | 900 → 780 nm, FWHM 40 nm, same chain, noise-free | `assumption` | a *control*, not a second design proposal: it exists to show what k-resampling buys (§7) |

Held fixed by the chain itself and not chosen by the bench: the Hann window,
the zero-padding (`PAD_LEN = SPEC_BINS`, i.e. none), the `10·log10`
compression and the centre-of-mass peak picker, all in `crates/core/src/lib.rs`.

## 3. The signal model

With `k = 2π/λ` in µm⁻¹, `z` the depth in µm and `n` the group index of the
synthetic sample arm, one reflector at depth `z` writes the round-trip phase
`2·n·z·k` into the sample arm:

```text
sample(k)    = src(k) · (1 + R · cos(2·n·z·k))  + read + shot noise
reference(k) = src(k)                          + read + shot noise   (independent)
src(k)       = Gaussian in λ, mean normalised to 1
```

`SdOct::process` subtracts the reference, resamples the result onto the
uniform-k grid, applies the Hann window and takes the real FFT, so the peak of
one reflector lands at bin

```text
m = n · z · Δk · N / π        ⟺        z = m · depth_bin_um
```

which is exactly the derived depth bin of §2. The bench computes `depth_bin_um`
from `Δk` and `n` and never from a target: the targets are only used to *write*
the interferograms, so the residual is a genuine prediction error of the chain.

## 4. The k-grid is explicit, and it is not a measured grid

`SdOct::with_grid(spec_bins, pad_len, bg, grid)` takes, for every uniform-k
output sample, the **fractional index of the native pixel** it comes from. The
bench builds that vector from its own spectrometer model:

```text
k_j      = k_min + j · Δk                          (j = 0 .. N-1, uniform in k)
λ_j      = 2π / k_j
grid[j]  = (λ_max - λ_j) / Δλ                      (fractional pixel index)
```

Two facts about it are printed by the run and worth reading:

* it spans the whole pixel grid (`grid[0] = 0`, `grid[N-1] = N-1`) and is
  monotonic, so the resampling never folds;
* it sits up to **24.37 pixels** away from a linear grid, i.e. the
  wavelength→k mapping of a 40 nm span is nonlinear enough that treating the
  native pixels as uniform in `k` is an approximation. That skew is what
  `with_grid` is asked to undo.

**This is a synthetic k-grid, not a measured one.** It comes from an assumed
pixel-wavelength mapping, not from a spectrometer calibration; the real
calibration curve, its fit and its drift are the first thing a hardware build
would have to replace.

## 5. What the run prints

The command prints the inputs, the per-target table, the control of §7 and the
reading. The table as this page was written (deterministic: the same numbers
come out on every run):

```text
   known um  known bin  measured um   residual    scatter   u_total   |r|/u band   blind promin.
                                            um         um        um                agree      dB
      250.0     42.562       249.86     -0.136      0.068     2.938    0.05  yes    100%    43.1
      500.0     85.124       499.99     -0.008      0.053     2.937    0.00  yes    100%    43.7
      750.0    127.686       749.91     -0.088      0.113     2.939    0.03  yes    100%    43.3
     1000.0    170.248      1000.12     +0.124      0.093     2.938    0.04  yes    100%    43.3
     1500.0    255.371      1500.20     +0.201      0.151     2.941    0.07  yes    100%    42.8
     2000.0    340.495      2000.01     +0.011      0.016     2.937    0.00  yes    100%    42.0
```

How to read the columns:

* **known um / known bin** — the synthetic depth that was written, and the bin
  it should land on. Known because the bench put it there.
* **measured um / residual** — the mean recovered depth over 8 noise
  realisations, and its difference from the known depth. Worst case over the
  six targets: **0.201 µm = 0.034 depth bin**.
* **scatter** — the standard deviation of the recovered depth across the 8
  independent noise realisations. Worst case **0.151 µm = 0.026 depth bin**,
  i.e. detector noise moves the peak by far less than one bin.
* **u_total / band** — the uncertainty band of §6 and whether the residual
  falls inside it. It does, with a worst ratio of **0.07**.
* **blind agree** — how often a *blind* peak search over the whole profile
  (bins 8…1024, no gate at all) lands inside the gate window. 100 %: nothing —
  residual DC, window skirt or noise — outgrows the target peak.
* **promin. dB** — the peak level above the profile's median floor, ~43 dB.

The bench also prints the residual's structure: it is a *processing-chain*
residual, made of the peak picker's sub-bin bias and the noise scatter, and it
is bounded by the depth bin.

## 6. The uncertainty band, and what is not in it

The band is a quadrature sum of the two things the synthetic bench can actually
see:

```text
u_total = sqrt( (0.5 · depth_bin_um)² + scatter² )
        = sqrt( 2.937² + scatter² )  µm          (synthetic self-check band)
```

* `0.5 · depth_bin_um = 2.937 µm` — half a depth bin, the quantisation a
  centre-of-mass peak picker over ±2 bins cannot resolve. This term dominates
  and is deliberately **conservative**: it is ~15× the worst residual measured.
* `scatter` — the noise term, estimated from the 8 independent realisations.

**This is a synthetic self-check band, not a measurement uncertainty of any
sensor**, and it is not a coverage claim about a physical instrument. Three
systematics sit *outside* it, and the bench prints them for exactly that
reason:

| Not in the band | Why the bench cannot see it | Size, for orientation |
|---|---|---|
| Group **refractive index** | the generator and the extractor share `n = 1.5`, so a wrong index cancels: it scales the written and the recovered depth identically | a 1 % index error would move the 2000 µm target by **20 µm = 6.8× the band** |
| k-grid / pixel wavelengths | assumed exact; a real spectrometer calibration carries its own curve, fit and drift | not estimable without a measured grid |
| Source bandwidth and dispersion | assumed exact and non-dispersive; a real source has a shape and a real sample arm disperses | not estimable without a measured spectrum |

So the honest reading is narrow: *the chain returns the depth it is given to a
few hundredths of a depth bin, at this source bandwidth, with this index, on a
synthetic grid.* It is not a statement about any instrument, and it is not a
statement about any weld.

That table is not the end of it. **§10 sweeps the refractive index and the k-grid
instead of assuming them away**, adds detector and source noise and a calibration
bias on top, and reports the band those labels being wrong would produce. Source
bandwidth and dispersion stay outside both, as they do here.

## 7. The control: what the explicit k-grid buys

One extra run makes the k-grid hook non-decorative. The same noise-free sample
arm, the same chain, the same peak picker — once through `SdOct::with_grid`
with the explicit grid, and once through `SdOct::new`'s identity grid, which
pretends the native pixels are already uniform in `k`:

```text
  spectrometer   skew px   depth um    depth bin  k-grid resid identity resid
    860-820 nm      24.4       1504        5.874        -0.001       -0.056
    860-820 nm      24.4       3007        5.874        -0.007       -0.032
    860-820 nm      24.4       4511        5.874        -0.038       -5.855
    900-780 nm      73.2        499        1.949        -0.001       -3.888
    900-780 nm      73.2        998        1.949        -0.002       -5.847
    900-780 nm      73.2       1497        1.949        -0.006       -9.744
```

The identity grid turns the k nonlinearity into a depth **scale** error: it
stays under the peak picker's quantisation at shallow depth on the narrow span,
and reaches whole depth bins on the wider span — 9.744 µm = 5 depth bins at
1497 µm — while the explicit k-grid stays orders of magnitude below it. That is
the whole argument for `with_grid`, measured on synthetic data instead of
asserted.

## 8. How it is checked

Inside the example, before it prints its PASS line:

* every one of the 6 × 8 measurements finds a peak in its gate;
* the worst `|residual| / u_total` over the six targets is ≤ 1 (measured 0.07);
* the worst noise scatter is sub-bin (measured 0.151 µm);
* the blind, ungated search agrees with the gated one on every measurement.

Unit tests (`cargo test -p core --examples`, 5 tests):

1. `k_grid_is_monotonic_and_spans_the_pixel_grid` — spans pixels 0…N-1, never
   folds, is genuinely nonlinear (skew > 1 px), and stays inside the range
   `with_grid` validates.
2. `depth_bin_follows_from_the_k_grid_and_the_refractive_index` — the printed
   bin equals `π / (n · Δk · N)`, a larger index compresses the scale, the wider
   control span gives a finer bin, and every target lies inside the range.
3. `noise_is_deterministic_per_seed_and_changes_with_the_seed` — same seed
   reproduces both A-scans byte for byte, a new seed changes them, and the noise
   stays a perturbation (noise power < 5 % of signal power).
4. `every_target_is_recovered_and_the_blind_search_agrees` — every target is
   recovered within half a depth bin, the blind search agrees, and every peak
   stands more than 6 dB over the floor.
5. `the_explicit_k_grid_beats_the_identity_grid` — the identity grid is the
   worse estimator on both spans, and on the wide control span it is off by
   more than one whole depth bin.

## 9. What would falsify the bench, and what it cannot do

* **Falsified by** any target whose residual leaves its band, by a blind search
  that disagrees with the gated one, by a scatter that is not sub-bin, or by a
  change in `SdOct` that moves a peak without moving the derived depth bin.
* **Blind to** the refractive index (it cancels), to the k-grid's own
  calibration (it is assumed exact), to dispersion, to a real source shape, and
  to everything downstream of the depth profile: the chain's classification,
  the demo and the report never see a synthetic target from here. (§11 pushes
  synthetic A-scans through the classification and the controller from the
  other end, with `fpgasim`'s writer and the `pipeline` chain — a different
  chain, and a different question.)
* **Not a substitute for** a measured grid, a reference artefact, a
  cross-section or any hardware validation. When hardware exists, every
  constant in §2 becomes a measurement to replace and every residual in §5
  becomes a number to compare against, not a claim to keep.

## 10. The sensitivity sweep: what one wrong label does to the depth

**Code:** `crates/core/examples/oct_sensor_sensitivity.rs`
**Command:** `cargo run -q -p core --example oct_sensor_sensitivity`
**Gate:** `python scripts/gates/gate_t69_oct_sensitivity.py`
**Dependencies added:** none

§6 lists three systematics this bench **cannot see**, because the generator and
the extractor share them: the refractive index cancels, and the k-grid and the
source are assumed exact. The **sensitivity sweep** stops assuming them away.
It keeps the six synthetic targets, the chain, the peak picker and the §2 labels as
its nominal set — plus a 0.2 % source-noise term, which the bench does not model
and this sweep does — and moves **one labelled sensor assumption at a time**
by a stated amount, writing the interferogram with the *true* label and reading
the depth back with the *believed* one. What comes out is a **sensitivity band**:
the range the recovered depth moves over when the model's own labels are wrong
by the stated amounts.

Every swept value is a labelled model choice typed into the example file
(`assumption`, nothing sourced, nothing fitted):

| Axis | What is moved | Swept values | Why it is a *scale* or an *offset* |
|---|---|---|---|
| k-grid misalignment | the pixel→wavelength span the k-grid *believes*, while the interferogram is written on the true pixel grid | −2 %, −1 %, nominal, +1 %, +2 % of the 40 nm span | a wrong `Δk` makes the derived depth bin wrong by the same fraction, so it scales the depth |
| detector noise | read noise `σ_read` and shot noise `σ² = α·S`, scaled together | 0.2×, 1×, 3×, 5× the nominal level | neither: noise scatters a peak, it does not move its mean |
| source noise | multiplicative per-pixel source fluctuation, independent in the sample and the reference arm | 0 %, 0.2 %, 1 %, 3 % of the source level | neither, as above |
| sample-arm refractive index | the group index that *writes* the round-trip phase, while the depth scale keeps assuming 1.5 | 1.44, 1.47, 1.53, 1.56 against an assumed 1.50 | the written phase scales with `n`, so the label stops cancelling and scales the depth |
| calibration bias | the depth-scale factor and the zero offset a biased depth calibration would apply to every reported depth | scale 0.99 / 1.01, offset −20 / +20 µm | scale bias multiplies the depth, offset bias shifts it by a constant |

### 10.1 What the run prints

The sweep, as this page was written (deterministic — the same numbers come out
on every run, 8 noise realisations per target and variant):

```text
SENSITIVITY SWEEP: one labelled axis moved at a time (depth shift = recovered - known)
  axis                           label                          shift min   shift max worst |shift|   scatter   promin.
                                                                       um          um            um        um        dB
  nominal                        all labels nominal                 -0.17       +0.12          0.17     0.130      42.0
  k-grid misalignment            believed span -2%                  +5.16      +42.75         42.75     0.179      43.0
  k-grid misalignment            believed span -1%                  +2.46      +20.99         20.99     0.166      42.6
  k-grid misalignment            believed span +1%                 -20.45       -2.72         20.45     0.142      42.7
  k-grid misalignment            believed span +2%                 -40.98       -5.20         40.98     0.096      43.0
  detector noise                 read+shot x0.2                     -0.17       +0.14          0.17     0.058      45.2
  detector noise                 read+shot x3.0                     -0.17       +0.11          0.17     0.235      38.0
  detector noise                 read+shot x5.0                     -0.17       +0.18          0.18     0.318      35.7
  source noise                   0.0% of the source level           -0.17       +0.11          0.17     0.130      42.0
  source noise                   0.2% of the source level           -0.17       +0.12          0.17     0.130      42.0
  source noise                   1.0% of the source level           -0.17       +0.14          0.17     0.130      41.7
  source noise                   3.0% of the source level           -0.14       +0.18          0.18     0.144      39.3
  sample-arm refractive index    n = 1.44 written, 1.50 assumed      -80.03       -9.99         80.03     0.107      42.9
  sample-arm refractive index    n = 1.47 written, 1.50 assumed      -40.15       -5.10         40.15     0.153      42.6
  sample-arm refractive index    n = 1.53 written, 1.50 assumed       +5.14      +40.12         40.12     0.174      42.4
  sample-arm refractive index    n = 1.56 written, 1.50 assumed      +10.07      +80.03         80.03     0.126      42.6
  calibration bias               scale x0.99                       -19.97       -2.67         19.97     0.129      42.0
  calibration bias               scale x1.01                        +2.32      +20.03         20.03     0.131      42.0
  calibration bias               offset -20 um                     -20.17      -19.88         20.17     0.130      42.0
  calibration bias               offset +20 um                     +19.83      +20.12         20.12     0.130      42.0
```

and the band it produces, per synthetic target:

```text
SENSITIVITY BAND per synthetic target (envelope of the whole sweep, um)
   known um    nominal um     band min     band max    band width  width/dep
                                    um           um            um          %
      250.0        249.83       -20.17       +19.83         40.00      16.00
      500.0        499.99       -20.07       +20.03         40.10       8.02
      750.0        749.92       -30.13       +29.98         60.11       8.01
     1000.0       1000.07       -39.86       +40.01         79.86       7.99
     1500.0       1500.12       -59.96       +59.82        119.78       7.99
     2000.0       2000.03       -80.03       +80.03        160.06       8.00
```

```text
BAND BY AXIS (worst |depth shift| over the six targets, um)
  sample-arm refractive index        80.03  =  13.62 depth bins
  k-grid misalignment                42.75  =   7.28 depth bins
  calibration bias                   20.17  =   3.43 depth bins
  source noise                        0.18  =   0.03 depth bins
  detector noise                      0.18  =   0.03 depth bins
```

### 10.2 How to read it

* **The band is ±4 % of depth at 2000 µm** — `−80.03 … +80.03 µm` around the
  2000 µm target, a half width of 80.03 µm. That is **27× the processing-chain
  band** of §6 (half a depth bin, 2.94 µm), and the whole point of the sweep is
  that ratio: the labelled assumptions dominate, the chain's own residual does
  not.
* **Depth-proportional axes dominate.** A wrong index (±4 %), a misaligned
  k-grid (±2 %) and a scale-biased calibration (±1 %) all multiply the depth by
  `(1 + ε)`, so the shift grows with the target: 5.16 µm at 250 µm becomes
  42.75 µm at 2000 µm for the same 2 % k-grid error.
* **The additive axis dominates where it can.** At 250 µm the band is 40 µm
  wide — 16 % of the depth — because the ±20 µm zero-offset bias is a fixed
  number while every other axis is proportional. From 750 µm out the
  proportional axes take over and the band settles at ±4 % of depth. **A
  sensitivity band is only meaningful next to the depth it was taken at.**
* **The noise axes do not bias the depth, they widen it.** Detector noise at 5×
  the nominal level and source noise at 3 % move the *mean* recovered depth by
  0.18 µm = 0.03 depth bins, while the scatter grows from 0.058 µm to 0.318 µm
  and the peak prominence falls from 45.2 dB to 35.7 dB. Noise is a precision
  term here, not an accuracy term — at these levels.
* **The `0.2 %` source-noise row *is* the nominal row**, reached by a second
  path: same labels, same seeds, identical down to the last digit. That is the
  determinism check of §10.5 item 6, visible in the table itself.
* **The nominal row is the reference, not a result.** With every label at its
  nominal value the sweep agrees with §5: worst shift 0.17 µm here against
  0.201 µm there, the difference being other noise seeds plus the 0.2 %
  source-noise term. Every other row is that same chain with one label wrong.

### 10.3 What the band is, and what it is not

> **Diagnostic of labelled model choices. Not calibration. Not measurement
> uncertainty. No predicted weld penetration.**

* **Diagnostic, not calibration.** No measured k-grid, no measured A-scan, no
  reference artefact and no cross-section enters the sweep, and no label is
  fitted to anything. The sweep says *"if the label is wrong by ε, the depth
  moves by this much"*; it does not say what ε is, because nothing here has
  been **calibrated** — it is **not calibration**.
* **Not measurement uncertainty.** The band is the *envelope of a sweep over
  stated label errors*: it carries no probability, no coverage, no degrees of
  freedom and no distribution. Nothing here is a repeated measurement of a
  physical quantity, so the band is **not measurement uncertainty** of any
  instrument and must not be quoted as one.
* **No predicted weld penetration.** The six targets are numbers typed into a
  constant. An 80 µm shift on a synthetic 2000 µm target says nothing about how
  deep any weld goes, and the sweep is not a weld model.
* **Not a hardware claim.** There is no spectrometer, no camera, no source, no
  sample arm, no FPGA and no acquisition behind any number above; no hardware
  validation exists for anything on this page.

### 10.4 What the band is for

One thing only: **to rank the labels by how much they matter.** The sweep says
a 4 % refractive-index error is worth ~80 µm at 2000 µm, a 2 % k-grid error
~43 µm, a 1 % depth-scale bias ~20 µm, and detector or source noise at any
level swept here well under a depth bin. That ordering is a statement about
*this model*, and it is the ordering a hardware build would have to spend money
to change: an index measurement and a spectrometer calibration first, a
low-noise detector last. It is also falsifiable — see below.

### 10.5 How it is checked

Inside the example, before it prints its PASS line:

* the nominal labels still recover every target inside half a depth bin
  (measured 0.17 µm);
* neither noise axis biases the depth by more than half a depth bin
  (measured 0.18 µm);
* the swept labels move the depth outside the processing-chain band
  (measured 80.03 µm against a 2.94 µm half bin), i.e. the sweep exercises
  something.

Unit tests (`cargo test -p core --examples`, 7 tests):

1. `the_nominal_labels_recover_every_target_inside_half_a_depth_bin` — the
   reference row is the §5 result, not a new claim.
2. `a_wrong_refractive_index_is_a_depth_scale_error_that_grows_with_depth` —
   the shift follows `z·(n_true/n_assumed − 1)` within 1 µm, its sign follows
   the index error and its magnitude grows with the target.
3. `a_misaligned_k_grid_is_a_depth_scale_error` — a 2 % span error moves the
   depth by 2 % of the target, in the opposite direction of the span error, and
   the deepest target moves more than four times the shallowest one.
4. `a_calibration_bias_is_reproduced_on_every_target` — the scale bias
   reproduces `0.01·z` and the offset bias reproduces `20 µm` on all six
   targets; the multiplicative one grows with depth, the additive one does not.
5. `detector_and_source_noise_scatter_the_peak_but_do_not_bias_it` — the
   loudest noise variants stay inside half a depth bin, cost more scatter than
   the quiet ones, and keep a findable peak.
6. `the_sweep_is_deterministic` — the same variant run twice reproduces every
   shift and scatter bit for bit.
7. `the_swept_labels_move_the_depth_outside_the_processing_band` — the sweep
   as a whole moves the depth by more than ten processing-chain bands.

### 10.6 What would falsify it

* a swept label that does *not* move the depth when the model says it should
  (e.g. a refractive-index change that leaves the shift at zero);
* a noise axis that biases the mean depth rather than widening the scatter;
* a band that shrinks to the processing-chain band, which would mean the sweep
  is not exercising the labels it claims to;
* any change in `SdOct` that moves a peak without moving the derived depth bin.

## 11. The software-in-the-loop replay: the whole loop, no hardware

**Code:** `crates/pipeline/examples/oct_software_hil.rs`
**Command:** `cargo run -q -p pipeline --example oct_software_hil`
**Gate:** `python scripts/gates/gate_t70_oct_software_hil.py`
**Dependencies added:** none

§1-§10 put a synthetic interferogram in front of a depth chain and asked what
the chain made of it. §11 goes one step further and replaces the **hardware**
in hardware-in-the-loop with software, end to end: the sensor, the FFT, the
depth rule, the classifier, the controller, the actuator *and* the plant are
all models, and the loop is closed through them.

> **Synthetic A-scans. Software-in-the-loop, not hardware-in-the-loop.**
> **Not calibrated. No hardware validation. No predicted weld penetration.**
> Every A-scan below is written by a model and no real sensor data is read,
> replayed or imitated. There is no spectrometer, no camera, no light source,
> no sample arm, no FPGA, no acquisition, no laser and no weld in this loop.
> Nothing here is **calibrated** against anything, **no hardware validation**
> exists for any figure on this section, and **no predicted weld penetration**
> is stated or implied: the KPIs are relative statements between two
> controllers on one seam.

### 11.1 What replaces the hardware

```text
 LEG A - the sensor replay (the chain and the per-frame action, no plant)
 ┌──────────────────────────────┐
 │ fpgasim::control::            │  a deterministic synthetic A-scan written
 │ depth_stimulus(n, bin, seed)  │  at a depth this file chose: one cosine at
 └──────────────┬───────────────┘  the depth bin, one at bin 8, Hann, noise
                │ n = 256 samples  = the synthetic A-scan
                ▼
 ┌───────────────────────────────────────────────────────────────────────┐
 │ pipeline::run_pipeline (the real chain, one step per A-scan)           │
 │   fpgasim::run_mesh  : the §10 mesh model's real FFT                   │
 │   depth_profile      : |z|², log2(x+1), percentile floor, peak         │
 │   features           : the 80-frame window (chain::WINDOW)             │
 │   ai                 : ai/weights.json -> class + confidence           │
 │   control::step      : §15's law -> ControlAction (W, mm/s)            │
 └───────────┬────────────────────────────────────────────┬───────────────┘
             │ estimated depth + class + action           │ (printed, not fed back)
             ▼
 LEG B - the closed loop (the same chain, a plant in software, the action fed back)
 ┌──────────────────────────────┐
 │ pipeline::run_closed_loop     │  per 80-A-scan window:
 │   Plant::advance_with_input   │    the plant answers the delivered power
 │   (sim::KeyholeModel, the     │    -> one synthetic A-scan + a true depth
 │    empirical depth map)       │    run_pipeline over the window's A-scans
 │   sim::Actuator (24 ms lag)   │    control::step on the window's last profile
 └──────────────┬───────────────┘    the action reaches the laser 6.86 us late
                │ true depth z  ─────────────────┐
                ▼                               │  the replay prints z and z'
          estimated depth z', class, action W ──┘  side by side, window by window
```

**Leg A** answers the sensor question with the depth as an *input*: a
deterministic synthetic A-scan is written at a bin the file chose, the chain
reads it back, and the two are printed side by side. The per-frame action is
computed by the chain and **not fed back to anything** — there is no plant, so
this leg is a replay of the sensor and the chain, not of the loop.

**Leg B** closes the loop: the plant (the empirical depth map of `crates/sim`)
answers the power the actuator delivers, the chain measures the A-scan the
plant wrote, the controller turns the window's freshest profile into one
action, and that action goes back to the plant through `sim::Actuator`
`FPGA_LOOP_LATENCY_US` = 6.86 µs late. Here the depth is a plant's *output*,
which is why the trace prints it as **model depth** and the chain's answer as
**estimated depth**.

**Why not the §3 interferogram writer?** `crates/core/examples/virtual_oct_bench.rs`
writes physical interferograms for `core`'s `SdOct` chain. The `pipeline` crate
does not depend on `core`, so reaching for that writer would add a dependency to
a replay whose own tree already contains a deterministic synthetic A-scan writer
(`fpgasim::control::depth_stimulus`, the writer behind `ramp_frames` and
`--control`). No new dependency is allowed here, so leg A uses the writer the
chain already owns and names it. The two benches ask different questions
anyway: §1-§10 ask whether a *depth chain* returns a depth it was given, §11
asks whether the *loop* still runs end to end.

### 11.2 The inputs (model choices, plus one seam that sources its own)

| Input | Value | Kind | Why |
|---|---|---|---|
| Synthetic A-scans of leg A | `fpgasim::control::depth_stimulus` at depth bins `target − 12`, `target`, `target + 12` (504, 600, 696 µm at the loop's 8 µm bin) | `assumption` | three levels are the smallest set that exercises both directions of the law and the on-target hold |
| A-scans per level | 80 = `chain::WINDOW` | derived | one level closes exactly one feature window, so each level gets a class verdict instead of a row of `warmup` |
| Mesh | the closed loop's own: 256 samples, 4 tiles, 128 depth bins of 8 µm (`LOOP_MESH_N`, `LOOP_MESH_TILES`, `LOOP_DEPTH_BIN_UM`) | `assumption` | the compute-budget shape of `docs/design-fpga-ai.md` §22; it changes the timing figures and nothing about the depth KPIs |
| Seam of leg B | `config/scenarios/thickness-step.json`: the `alcu-foil` joint, 6.3 mm at 175 mm/s = 36 ms, one thickness step at 24 ms | `sourced` and `assumption`, per the file | the scenario labels every figure itself: the joint, the speed and the window definition carry a DOI, the step's two thicknesses are declared a model choice |
| Controller | `p` (§15's law), with the **open loop** run beside it as the baseline | `assumption` | a controller's action means nothing without the same seam and no controller |
| Loop latency | 6.86 µs (`FPGA_LOOP_LATENCY_US`) | `assumption` | the published local-endpoint figure; a 47th of a window, so it changes nothing |
| Trace rows | every 16th window, plus the first, the last and the disturbance's own neighbourhood | `assumption` | a trace that misses the disturbance misses the point |

Apart from the seam — whose file carries its own DOIs and its own `sources` —
no constant here is attributed to a paper or a datasheet, so none of them
carries a DOI or a new `config/sources.json` entry: the levels, the mesh shape
and the row spacing are choices a reader can change in the file.

### 11.3 What the run prints

Deterministic — the same numbers come out on every run.

Leg A, the sensor replay (six rows of a 240-A-scan leg):

```text
  frame   bin written um     est um   err um   conf class        action W    mm/s  law
      0    63      504.0      504.0     +0.0  0.000 warmup         1060.0    47.0  incomplete_penetration
     79    63      504.0      504.0     +0.0  0.999 incomplete     1060.0    47.0  incomplete_penetration
     80    75      600.0      600.0     +0.0  0.000 warmup         1000.0    50.0  hold
    159    75      600.0      600.0     +0.0  0.999 incomplete     1000.0    50.0  hold
    160    87      696.0      696.0     +0.0  0.000 warmup          940.0    53.0  over_penetration
    239    87      696.0      696.0     +0.0  0.999 incomplete      940.0    53.0  over_penetration
```

Leg B, the closed loop (eleven rows of a 112-window seam):

```text
   win  frame      t us   model um     est um   err um class          cmd W   del W  sat in win
     0     79     316.0      638.0      640.0     +2.0 incomplete     650.0   620.0   no    yes
    16   1359    5436.0      633.0      632.0     -1.0 incomplete     520.0   600.5  yes    yes
    32   2639   10556.0      627.3      624.0     -3.3 incomplete     520.0   579.3  yes    yes
    48   3919   15676.0      622.6      624.0     +1.4 incomplete     520.0   562.1  yes    yes
    64   5199   20796.0      618.7      616.0     -2.7 incomplete     520.0   548.3  yes    yes
    74   5999   23996.0      616.7      616.0     -0.7 incomplete     520.0   541.0  yes    yes
    75   6079    24316.0      616.5      616.0     -0.5 incomplete     520.0   540.3  yes    yes
    76   6159    24636.0      616.3      616.0     -0.3 incomplete     520.0   539.6  yes    yes
    80   6479    25916.0      615.6      616.0     +0.4 incomplete     520.0   537.1  yes    yes
    96   7759   31036.0      612.9      616.0     +3.1 incomplete     520.0   528.0  yes    yes
   111   8959    35836.0      610.9      608.0     -2.9 incomplete     520.0   521.1  yes    yes
```

and the only comparison the loop supports:

```text
                               controller p    open loop
  in-tolerance fraction               1.000        0.679
  mean |depth - target| um             50.3         62.0
  saturated windows                   0.929        0.000
  verdict                              pass        scrap
```

### 11.4 How to read it

* **Leg A: the chain returns the depth it was given.** Worst
  `|estimated − written|` over all 240 synthetic A-scans: **0.0 µm = 0.00 depth
  bins**. The peak picker lands on the bin the cosine was written at, at all
  three levels. That is a *self-consistency* statement about the mesh and the
  profile rule — the writer and the reader share the same bin scale — and it is
  **not** an accuracy of any sensor: §10 shows one wrong label moving this same
  chain by up to 80 µm.
* **Leg A: the law points the lawful way.** The shallow level (504 µm) asks for
  1060 W and 47 mm/s, the deep level (696 µm) for 940 W and 53 mm/s, and the
  on-target level holds the base 1000 W / 50 mm/s with no deviation label. All
  160 off-target A-scans carry a correcting action, all 80 on-target ones hold.
  The base is `fpgasim::control`'s own `BASE_POWER_W` / `BASE_SPEED_MM_S` — the
  law's operating point, not a weld recipe.
* **Leg B: the estimate tracks the model depth.** Worst
  `|estimated − model|` over all 8960 A-scans: **5.7 µm = 0.71 depth bins**,
  i.e. the chain reads the plant's depth back to within one 8 µm bin. The
  residual is the peak picker's quantisation plus the keyhole's motion inside
  one A-scan, and it is a chain-consistency figure, not a measurement
  uncertainty.
* **Leg B: the controller's action is not decoration.** Its command spans
  **520.0-650.0 W** against the joint's nominal 650 W, the actuator clips it in
  **92.9 %** of the windows (the ±20 % band is all the authority the law has),
  and on this seam the closed loop's 1.000 in-tolerance fraction beats the open
  loop's 0.679, whose verdict is `scrap`. **That is a relative statement
  between two controllers on one seam** — the plant is a three-anchor map, the
  gains are chosen and uncalibrated, and it predicts no penetration.
* **The class column is reported, not interpreted.** `ai/weights.json` was
  fitted elsewhere in this repository, not on this data; on these
  constant-depth synthetic windows it says `incomplete` at all three levels and
  on every window of the seam, with a mean confidence of 0.999. Nothing in this
  replay validates the classifier, and a confident wrong label would look
  exactly like this.

### 11.5 How it is checked

Inside the example, before it prints its PASS line:

* every one of leg A's 240 synthetic A-scans comes back within **half a depth
  bin** of the depth it was written at (measured 0.00 bins), none reads back
  dark, and no frame is dropped by the realtime queue;
* every off-target A-scan carries an action in the lawful direction (deeper ⇒
  less power and more speed, shallower ⇒ the mirror image) and the on-target
  level holds the base action on all 80 of its A-scans;
* the chain's estimate never leaves **two depth bins (16 µm)** of the plant's
  own depth over leg B (measured 0.71 bins);
* the controller actually moved the power off the joint's nominal, and its seam
  does not lose to the open loop's on the in-tolerance KPI.

Unit tests (`cargo test -p pipeline --examples`, 6 tests, ~0.2 s):

1. `trace_windows_cover_the_seam_and_the_disturbance` — the trace prints the
   first and the last window, an even spread, and the window the disturbance
   fires in; sorted, unique, inside the seam.
2. `the_sensor_levels_straddle_the_target` — the middle level *is* the target,
   the outer two straddle it, and every level is a bin `depth_stimulus` accepts.
3. `the_sensor_trace_keeps_the_rows_that_carry_a_verdict` — the A-scan that
   closes a window, and with it the class, is in the trace.
4. `the_chain_returns_the_depth_it_was_given` — leg A end to end: no dark
   A-scan, residual inside half a bin, both directions of the law.
5. `the_closed_loop_replay_carries_depth_class_action_and_model_depth` — leg B
   end to end on a two-window seam: every record carries a model depth, an
   estimated depth, a class and an action.
6. `the_open_loop_baseline_holds_the_nominal_power` — the baseline really is
   open loop: it holds the joint's nominal power on every A-scan.

### 11.6 What would falsify it, and what it cannot do

* **Falsified by** a synthetic A-scan whose depth does not come back, an action
  that points the wrong way, an estimate that drifts off the plant's depth, a
  controller that never moves the power, or a closed loop that loses to the open
  loop on the seam it was tuned for.
* **Blind to** everything the models are blind to: the plant's map, the
  actuator's lag, the classifier's fitting and the mesh's timing are all
  labelled assumptions, and a change in any of them moves the trace without
  making it more true.
* **Not a substitute for** hardware-in-the-loop. When hardware exists, this
  replay becomes the regression test the real loop is compared against, and
  every figure above becomes a number to compare, not a claim to keep.

## 12. Related

* `crates/pipeline/examples/oct_software_hil.rs` — the software-in-the-loop
  replay of §11: synthetic A-scans through the mesh FFT, the depth rule, the
  classifier, the controller and the plant, with the loop closed in software.
* `crates/pipeline/src/closed_loop.rs` — the loop leg B replays
  (`run_closed_loop`), and `crates/pipeline/src/lib.rs` — the chain composition
  (`run_pipeline`) both legs run.
* `crates/core/src/lib.rs` — the chain under test (`SdOct::with_grid`,
  `process`, `peak_depth`).
* `crates/core/examples/oct_sensor_sensitivity.rs` — the sensitivity sweep of
  §10: one labelled sensor assumption moved at a time over the same synthetic
  targets, reported as a depth-shift range and a band.
* `crates/core/examples/calibrate_synthetic.rs` — the synthetic two-target
  depth-scale self-check on the *default linear* grid; this bench is the
  explicit-grid, physical-interferogram counterpart.
* `docs/calibration.md` — what a real two-target depth calibration would need.
* `docs/literature.md` — the bibliography. Nothing in §1-§10 cites it,
  because nothing there is sourced: the bench is model choices all the way down,
  and says so. §11 is the exception that proves the rule: it replays a scenario
  and a joint whose own figures carry their DOIs in `config/scenarios/` and
  `config/joints/`, and adds no sourced number of its own.
