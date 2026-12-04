# Sound station design for in-process OCT weld monitoring

**Model-level design only. Not a weld recipe, not silicon, not a real sensor
installation, and not a predicted weld penetration.** The numbers below are
either model counts, vendor/specification figures, or labelled assumptions.

## 1. The topology

```text
                       high-current / spatter zone
  battery joint  ────────────────────────────────
      │
   laser head + OCT head (close to the weld)
      │  optics, line camera, ADC
      │  FPGA: preprocessing → FFT → depth extraction → quality flag
      │
      │  fibre / EtherCAT: compact depth values, not raw spectra
      │
   processing unit (a few metres away)
      │  temporal filtering, features, classifier, records
      │
   HTTP / UI / plant network: monitoring and supervisory traffic
```

The **control loop** is the important split:

- **FPGA/SoC at the head** closes the 250 kHz loop.
- **Processing unit a few metres away** does monitoring, classification and slow
  supervisory work.
- **EtherCAT** carries batched depth results to the processing unit.
- **HTTP** carries records/verdicts to the plant network; it is not in the
  real-time loop.

## 2. Why this split is sound

| Stage | Sound figure | Status |
|---|---|---|
| OCT sensor exposure + readout | ~3.3 µs | assumption; a Teledyne line-scan paper gives 0.9 µs ADC and 3.7 µs line time at 270 kHz |
| FPGA FFT/depth service | ~2.85 µs per frame at 250 MHz | model count from the mesh, not silicon |
| FPGA isolated A-scan latency | ~2.86 µs | model count |
| Local endpoint API | ~0.5 µs | local function/endpoint regime; Karcher measured 482 ns |
| EtherCAT cycle | 50–100 µs, jitter ≤1 µs | fieldbus spec/vendor; Prytz measured ~450 ns slave forwarding, Sung measured 0.59 µs relay |
| Processing host / edge stage | ~0.1–1 ms | engineering assumption; Knaak measured 1.1 ms CNN inference, Klaiber 5 ms seam-localization budget |
| HTTP LAN | 20–50 ms | stated operating assumption, not a cited measurement |

A 250 kHz A-scan rate is **4 µs per A-scan**. The FPGA-local chain is the only
part that can act on that period. EtherCAT at 50–100 µs already batches several
A-scans; HTTP at 20–50 ms is thousands of periods late.

## 3. Preprocessing stages that make sense

### Before the FFT (FPGA/head)

| Stage | Why it makes sense | Caveat |
|---|---|---|
| Background/reference subtraction | removes DC and camera dark level | needs a reference/dark frame |
| Normalisation | comparable peak heights across A-scans | do not hide real signal loss |
| Dispersion compensation | corrects nonlinear phase; sharper peak | only if the spectrometer is not linearised |
| k-space resampling | uniform wavenumber before FFT | needs calibration |
| Apodisation/windowing | reduces sidelobes and spurious peaks | widens the peak; resolution trade-off |
| Zero-padding/interpolation | better peak localisation | does **not** create real axial resolution |
| Bad-frame rejection | drop saturated/dark/low-SNR frames | must not turn a bad frame into a valid depth |

### After the FFT (FPGA)

| Stage | Why it makes sense | Caveat |
|---|---|---|
| Depth calibration | bin → µm, refractive index | calibration must be fixed and auditable |
| Peak detection | gated max, centre-of-mass, percentile | global max is unsafe for weld OCT |
| Surface/keyhole separation | a weld has a surface return and a keyhole return | the keyhole can be bimodal or multiple-reflection |
| Quality/confidence flag | peak amplitude, SNR, width, bimodality | “indistinct” must be a valid outcome, not a fake depth |

### Across A-scans (FPGA or edge)

| Stage | Why it makes sense | Caveat |
|---|---|---|
| Median/percentile filter | rejects spatter spikes | can lag real keyhole motion |
| Temporal tracking | smooths depth over windows | needs a time constant |
| Bimodality/instability check | detects beam not at keyhole bottom | model-dependent |
| Window aggregation | one profile/verdict per control window | 80 frames at 250 kHz = 320 µs |

### Features and decision (edge/host or FPGA)

| Stage | Why it makes sense | Caveat |
|---|---|---|
| Feature vector | depth, width, contrast, slope, confidence, bimodality | features must be defined before classifier training |
| Classifier | OK / incomplete / pore / spatter | needs labelled data; synthetic labels are not weld truth |
| Control law | closes the loop | must run on FPGA/SoC for 250 kHz |
| Provenance record | sources, model, flags, verdict | keeps the output auditable |

## 4. Transport and data rates

- Raw 2048-bin A-scans at 250 kHz: `2048 × 250 000 × 16 bit ≈ 8.2 Gbps`.
- Depth-only values: `250 000 × 4–8 bytes ≈ 1–2 MB/s`.
- EtherCAT at 100 µs cycle: 25 A-scans per cycle, ~100 bytes of depth values;
  aggregate 250 kHz is possible, but latency is 100 µs, not 4 µs.
- Do **not** put HTTP request-per-A-scan in the loop. HTTP is records/supervision.

## 5. Practical constraints

- The OCT/laser head is close to high currents, spatter, EMI and thermal load.
- Use **fibre** where possible for the sensor/raw-data link; shield copper
  EtherCAT near the weld; provide galvanic isolation.
- The processing unit can be a few metres away; propagation is negligible
  (~5 ns/m), so the protocol and host stack dominate the latency.
- Calibration, reference frames and bad-frame logic are part of the design, not
  optional afterthoughts.

## 6. What this design does not claim

- No optics, ADC, FPGA timing closure, thermal design or EMC measurement.
- No real sensor data and no weld recipe.
- No HTTP/EtherCAT implementation; the latency figures are model assumptions or
  vendor/specification figures.
- No predicted penetration: every e2e KPI is a relative statement between
  controllers on the same model seam.

## 7. Where the numbers come from

- OCT/weld sources: `docs/literature.md`, `docs/oct-research/`, `config/sources.json`.
- Latency sources: Karcher `arXiv:2011.00112`; Denzler `doi:10.1109/wfcs46889.2021.9483614`;
  de Graaf `doi:10.4108/ICST.ROBOCOMM2007.2089`; Prytz `doi:10.1109/ETFA.2008.4638425`;
  Sung `doi:10.15837/ijccc.2013.4.384`; Cena `doi:10.1109/TII.2011.2172434`.
- Vendor/spec: EtherCAT Technology Group, Beckhoff XFC, Teledyne line-scan paper.
- CNN/edge contrast: Knaak `doi:10.3390/s21124205`; Klaiber `doi:10.1016/j.optlastec.2026.116735`.
