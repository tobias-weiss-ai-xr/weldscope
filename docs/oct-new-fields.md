# OCT across new markets — from e-mobility to data centres

Why the coaxial-OCT depth-sensor story does not stop at battery welding, and
what it means for WeldScope's scenario set. The market observations below are
documented public TRUMPF material (sources at the end); the WeldScope side is,
as always, a **model-level synthetic demonstration** — no measured sensor data.

## 1. The site context: diversifying away from automotive

The TRUMPF Laser site at Schramberg grew up on solid-state lasers whose
flagship application is e-mobility (disk lasers for battery-cell and
e-motor manufacturing). By the site's own press briefings (Oct 2025 / Oct
2026), e-mobility delivered good revenue but "did not grow as much as
thought", while the 2025/26 order recovery was driven by **data centres**
(sheet-metal enclosures *and* connector welding for server cabling) and
**semiconductors** (wafer processing, cooling channels). The stated strategy
is explicit diversification "alongside the automotive sector".

For a traceability/quality-assurance product this is the interesting part:
the *new* markets pull exactly the QA stack that OCT anchors.

## 2. OCT as a platform, not a battery niche

The sensor family (public product pages) is modular, industry-agnostic:

| Module | Role |
|---|---|
| VisionLine Detect | 2D feature recognition, optional AI filter for contrast/material variation |
| VisionLine OCT Detect | 3D feature measurement (height steps, Z-gaps), focus adaptation |
| VisionLine OCT Check | real-time capillary/weld-depth measurement + seam-geometry scan, 100 % per-seam documentation (QDS) |
| VisionLine Inspect | post-weld AI seam inspection (EasyModel AI no-code training) |

Two facts generalise OCT beyond its e-mobility origin:

* **Compatibility**: OCT Check is specified for TruDisk (1030 nm **and
  515 nm green**) *and* TruFiber — i.e. it survives the fiber-laser
  generation transition the site is publicly undergoing.
* **2025 platform upgrade**: a June 2025 TRUMPF system solution adds
  laser-to-part **distance/focus-position monitoring** to the OCT's duties
  ("ensures the focus position and prevents weld defects"), alongside
  VisionLine Inspect AI seam checks. OCT moves from "depth gauge for
  busbars" toward universal process surveillance.

## 3. Data-centre connector welding — the documented pull

TRUMPF markets this publicly and specifically:

* A dedicated white paper, *Data Center Connector Welding*: green lasers +
  AI-based image processing for miniature copper connectors (200 Gbit/s
  class), with VisionLine and EasyModel AI detecting wires/positions,
  adjusting parameters and classifying good vs. defective parts inline
  (>99 % finished-part yield as the marketing claim).
* The VisionLine product page lists **"welding copper wires for data
  centres"** as a named application: stranded-wire joints need
  micrometre-accurate beam placement, and the AI filter compensates
  contrast differences between materials.
* The physics is the hard part: copper reflects IR, wire gauges are
  24–32 AWG (little margin), plastics nearby are heat-sensitive, and
  data-centre volumes demand very short cycles with high yield.

Why depth monitoring is *necessary* there, not optional: at these volumes
destructive spot checks (metallography) cannot scale; every connector is a
signal-integrity component, so the only viable QA is 100 % inline depth
documentation — exactly the OCT Check value proposition, now in a
non-automotive market.

## 4. Where OCT carries over unchanged

* **Stationary battery storage** — same cell/module/pack welding logic as
  e-mobility; the busbar scenario logic applies as-is.
* The official OCT Check application list already goes beyond batteries:
  general copper welding, deep welding of AIMg3 castings, drivetrain
  components, scanner welding on car seats.

## 5. Honest boundary: where OCT (publicly) does *not* apply

* **Through-glass vias / advanced packaging** (UKP glass modification +
  etching): no keyhole welding, so the OCT Check product does not map
  directly. OCT as *depth metrology for drilling in transparent materials*
  is an active research topic — see `docs/oct-research`.
* **Brake-disc coating** (laser cladding): melt-pool/layer monitoring is a
  different sensor class; OCT is not publicly positioned there.
* **Display/smartphone cutting** (UKP): camera-based QA, not OCT.

## 6. WeldScope demonstration

The `dc-connector` scenario (`config/presets/scenarios/dc-connector.json`)
extends the scenario set from e-mobility to data-centre electronics: copper
stranded-wire connector welding on the same 250 kHz reference time base,
with pore and spatter defects and the same synthetic physics block. The
traceability claim ("every seam documented, stored, hash-stable") carries
over market boundaries — that is the point of this document.

## Sources (public, retrieved Dec 2026)

* TRUMPF white paper landing page: *Data Center Connector Welding*
  (trumpf.com, en_CA landing-pages)
* TRUMPF landing page: *Green Laser Welding with AI-Assisted Vision System*
  (trumpf.com, en_US)
* TRUMPF product pages: VisionLine sensor system for welding; VisionLine
  OCT Check (spec table: TruDisk 1030/515 nm, TruFiber; PFO 33; 250 kHz
  measurement rate; 12 µm axial resolution)
* TRUMPF press release 24.06.2025: system solution with OCT focus-position
  monitoring + VisionLine Inspect (LASER World of Photonics)
* TRUMPF/SCHMID press release 01.04.2025: through-glass vias (advanced
  packaging)
* Site briefings: buntspecht-schramberg.de 19.10.2026 (Dymke/Roscher:
  data-centre order boom, e-mobility "did not grow as thought");
  nrwz.de Nov 2025 (brake-disc coating, fiber-laser transition)
