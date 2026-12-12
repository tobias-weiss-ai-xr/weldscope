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
  the demo and the report never see a synthetic target from here.
* **Not a substitute for** a measured grid, a reference artefact, a
  cross-section or any hardware validation. When hardware exists, every
  constant in §2 becomes a measurement to replace and every residual in §5
  becomes a number to compare against, not a claim to keep.

## 10. Related

* `crates/core/src/lib.rs` — the chain under test (`SdOct::with_grid`,
  `process`, `peak_depth`).
* `crates/core/examples/calibrate_synthetic.rs` — the synthetic two-target
  depth-scale self-check on the *default linear* grid; this bench is the
  explicit-grid, physical-interferogram counterpart.
* `docs/calibration.md` — what a real two-target depth calibration would need.
* `docs/literature.md` — the bibliography. Nothing on this page cites it,
  because nothing on this page is sourced: the bench is model choices all the
  way down, and says so.
