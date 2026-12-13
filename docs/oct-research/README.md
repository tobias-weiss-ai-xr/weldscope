<h1 align="center">
  <strong>Optical Coherence Tomography (OCT)</strong>
</h1>
<h3 align="center">Data-driven, auto-validated literature corpus on optical coherence tomography</h3>

### 🔗 Links

- **License**: https://github.com/tobias-weiss-ai-xr/oct-research/blob/main/LICENSE
- **CI**: https://github.com/tobias-weiss-ai-xr/oct-research/actions/workflows/validate.yml
- **Paper browser**: `docs/index.html` — static; serve locally with `python3 -m http.server -d docs`


> ⚕️ **Auto-validated corpus:** a data-driven, agentic literature review of
> optical coherence tomography (OCT). `papers.yaml` is the source of truth;
> the README paper list, corpus statistics, and research reports are generated
> and kept fresh by the pipeline — nothing human-maintained goes stale.
>
> Built on the `*-research` corpus skeleton, so it inherits the same
> guardrailed agentic workflow (see `AGENTS.md`).

## What you get

| Capability | How |
|------------|-----|
| 📄 **Curated corpus** | `papers.yaml` is the source of truth — one structured entry per paper |
| ✅ **Auto-validation** | `scripts/validate_papers.py` checks schema, duplicates, URL normalization, LaTeX artifacts |
| 🧾 **Auto-generated README** | `scripts/generate_readme.py` renders the paper list grouped by your taxonomy |
| 📊 **Statistics & trends** | `scripts/standard_stats.py` → `statistics.json` (momentum, gaps, bursts, venues, authors) |
| 🧱 **Artifact policy / freshness gate** | `scripts/artifacts.py` (what is committed vs intermediate) + `scripts/check_artifacts.py` (`make check`) |
| 🔍 **Literature review report** | `scripts/analysis/generate_reports.py` → `docs/research/literature_review.md` + `trends.md` |
| 🕸️ **Concept graph** | `tools/extract_concepts.py` → `tools/relate_concepts.py` → `tools/analyze_concept_graph.py` → `docs/research/concept_map.md` + `concept_graph_analysis.md` |
| 🔁 **Concept feedback loop** | `tools/feedback_concepts.py` — reads graph centrality back into taxonomy keyword weights |
| 🔗 **Link liveness audit** | `scripts/verify_sources.py` + `verify-sources.yaml` (report-only workflow `verify-sources.yml`) |
| 📎 **Code/project links** | `scripts/fetch/fetch_code_urls.py` — mines abstracts/urls for `code_url`/`project_url` |
| 🧭 **Topic planning** | `tools/topic_planner.py`, `tools/trend_scanner.py`, `tools/landscape_analyzer.py`, `tools/brief_generator.py` |
| 🔎 **New paper discovery** | `scripts/fetch/fetch_new_papers.py` (arXiv), `fetch_other_sources.py` (dblp/crossref/europepmc), `fetch_openalex_bulk.py` |
| 🐙 **GitHub repos discovery** | `scripts/fetch/fetch_github_repos.py` (optional, config-driven via `github_queries` in taxonomy.yaml) |
| 🦊 **GitLab projects discovery** | `scripts/fetch/fetch_gitlab_repos.py` (optional, config-driven via `gitlab_queries` in taxonomy.yaml) |
| 🏠 **Codeberg repos discovery** | `scripts/fetch/fetch_codeberg_repos.py` (optional, config-driven via `codeberg_queries` in taxonomy.yaml) |
| 📰 **News / intelligence digest** | `run_pipeline.py` — RSS/Atom + arXiv + GitHub releases + catalogs (e.g. CISA KEV) → scored, de-duplicated daily digest (`data/latest.md`/`.html`/`.json`) |
| 🖥️ **Paper browser** | `docs/index.html` — searchable, filterable browser of `docs/papers.json`; run `make serve` (an intermediate, so it is not in the repo) |
| 🤖 **Agentic workflow** | `AGENTS.md` + `config/taxonomy.yaml` make this repo agent-friendly by design |

## 🚀 Day-to-day workflow

```bash
# 1. Add or edit a paper in papers.yaml (see "Adding a paper" in AGENTS.md)

# 2. Validate + regenerate all derived outputs
python3 scripts/validate_papers.py && \
python3 scripts/generate_readme.py && \
python3 scripts/standard_stats.py && \
python3 scripts/analysis/generate_reports.py

# 3. Commit — CI re-validates on push and re-checks freshness weekly
git add -A && git commit -m "add OCT paper: <short title>" && git push

# …or let discovery seed the corpus for you:
python3 scripts/fetch/fetch_new_papers.py --months 12 --dry-run  # preview arXiv hits
python3 scripts/fetch/fetch_new_papers.py --local                # append to papers.yaml
```

Or use the task runner:

```bash
make all       # validate → check freshness → generate → test
make generate  # rewrite every derived output (incl. the concept docs)
make check     # fail if any tracked artifact is stale (what CI runs)
make test      # run the pytest suite
make serve     # paper browser on http://localhost:8000/ after generating
make discover  # fetch new arXiv papers & open a PR (needs GH_TOKEN)
make help      # list all targets
```

## 📖 How it works

```
config/taxonomy.yaml ──► papers.yaml ──► validate_papers.py
                          │   ▲              │
                          ▼   └── fetch_* ───┘
                   generate_readme.py ──► README.md paper list (auto)
                          │
                          ▼
                  standard_stats.py ──► statistics.json, docs/papers.json,
                                        README.md corpus statistics (auto)
                          │
                          ▼
              analysis/generate_reports.py ──► docs/research/*.md
```

The generated README sections (paper list + corpus statistics) are
**marker-delimited** (`<!-- BEGIN … -->` … `<!-- END … -->`) and are owned by
the pipeline: `generate_readme.py` and `standard_stats.py` regenerate exactly
their section on every run. Everything else in the README is user-owned prose
and is left untouched. If a repo drops a section entirely (e.g. the paper list
is rendered elsewhere), the owning script skips it gracefully instead
of erroring.

- **Never edit the generated README sections by hand** — run the pipeline.
- The **taxonomy lives in one place** (`config/taxonomy.yaml`); every script reads it via `scripts/research_config.py`, which now validates the config up front so mistakes fail loudly.
- **CI (validate.yml)** runs on every push/PR and weekly to discover new papers. The `validate` job re-checks that all generated outputs are fresh (README, statistics, reports), and a `test` job runs the pytest suite.

## 🧪 Local pipeline (all in one)

```bash
make all          # validate → check freshness → generate → test
# …or run the raw steps:
python3 scripts/validate_papers.py && \
python3 scripts/generate_readme.py && \
python3 scripts/standard_stats.py && \
python3 scripts/analysis/generate_reports.py

# Freshness checks (non-destructive; exit 1 if stale) — used by CI
python3 scripts/generate_readme.py --check
python3 scripts/standard_stats.py --check
python3 scripts/analysis/generate_reports.py --check

# Unit tests
python3 -m pytest
```

## 📰 News / Intelligence Digest (`run_pipeline.py`)

A complementary pipeline that ingests **RSS/Atom feeds**, **arXiv queries**,
**GitHub release feeds**, and **structured catalogs** (e.g. CISA KEV), then
classifies + scores each item, de-duplicates against a seen-history, and renders
a daily digest (`data/latest.md`, `data/latest.html`, `data/raw.json`).

```bash
python3 run_pipeline.py --dry-run   # ingest + score only (no writes)
python3 run_pipeline.py              # full run → writes digest + marks seen
python3 run_pipeline.py --top 30     # smaller digest
```

Sources, weights and keyword classification live in `config/sources.yml`.

### Anti-saturation controls

Without guards, static catalogs (CISA KEV's 1,600+ entry list) and full-archive
feeds (Snyk's 1,600+ post history) recycle old items every run, and one
high-volume feed (e.g. a project blog) can crowd out everything else. Three
config knobs in `config/sources.yml` prevent this:

| Knob | Effect |
|------|--------|
| `recent_days` (per source) / `default_recent_days` | Drop items published/added older than N days. Applied to RSS + catalog sources; **opt in only on archive/catalog feeds** — normal blogs already return recent items, so leave the default at `0` to avoid starving low-frequency, high-signal feeds. |
| `max_items` (per source) | Hard cap on raw items kept from one source (e.g. 15 for an archive feed). |
| `max_source_share` (global) | Hard ceiling on how many digest slots a single source may occupy (default `0.40` → no source takes >40% of the digest). |

> Why `default_recent_days: 0`? Only archive/catalog feeds recycle. A blanket
> window would silently drop infrequent but high-signal feeds (e.g. Project
> Zero, which posts monthly). Set `recent_days` explicitly on the feeds that
> need it.

## 🔎 Discovery & utility scripts

Beyond the core pipeline, several scripts remain available for manual / scheduled use:

| Script | What it does |
|---|---|
| `scripts/fetch/fetch_new_papers.py` | arXiv discovery; `--create-pr` opens a weekly PR (used by CI) |
| `scripts/fetch/fetch_openalex_bulk.py` | OpenAlex bulk discovery per category (`--months`, `--local`) |
| `scripts/fetch/fetch_other_sources.py` | dblp / crossref / Europe PMC / Semantic Scholar discovery |
| `scripts/fetch/fetch_metadata.py` | backfill authors/abstracts/venues for existing arXiv papers |
| `scripts/fetch/saturate_papers.py` | expand queries & loop arXiv until corpus saturates |
| `scripts/fetch/fetch_github_repos.py` / `fetch_gitlab_repos.py` / `fetch_codeberg_repos.py` | discover topic-relevant code repos → `repos.yaml` |
| `scripts/fetch/search_arxiv_html.py` / `search_arxiv_offline.py` | alternate/ad-hoc arXiv search helpers |
| `scripts/export_bibtex.py` | write `paper/references.bib` from `papers.yaml` |
| `scripts/visualize_statistics.py` | visualise `statistics.json` |

The repo-discovery fetchers share rate-limit/backoff + relevance logic in `scripts/fetch/repos_common.py`.

## 🤖 Agentic workflow (AGENTS.md)

This repo is designed to be driven by coding agents (OpenCode, Claude Code, …):

- **Spec-style guardrails** in `AGENTS.md` — agents know the pipeline, never edit README, always re-validate.
- **One config file** to change → one re-run to verify (low context cost for agents).
- **Auto-validation** gives agents an objective pass/fail signal.
- **Weekly discovery** keeps the corpus fresh without human babysitting.

<!-- BEGIN PAPER LIST -->

## 📚 Paper list

- [📚 Methoden & Technikvarianten](#methoden-&-technikvarianten)
  - [Grundlagen & Interferometrie](#grundlagen-&-interferometrie)
  - [Spektraldomänen-OCT (SD-OCT)](#spektraldomänen-oct-(sd-oct))
  - [Swept-Source-OCT (SS-OCT)](#swept-source-oct-(ss-oct))
  - [OCT-Angiographie (OCTA)](#oct-angiographie-(octa))
  - [Polarisations-sensitive OCT (PS-OCT)](#polarisations-sensitive-oct-(ps-oct))
  - [Full-Field & hochauflösendes OCT](#full-field-&-hochauflösendes-oct)
  - [Deep Learning & KI-Bildanalyse](#deep-learning-&-ki-bildanalyse)
  - [Ophthalmologie](#ophthalmologie)
  - [Kardiologie](#kardiologie)
  - [Dermatologie](#dermatologie)
  - [Gastroenterologie](#gastroenterologie)
  - [Neuro & HNO](#neuro-&-hno)
  - [Weitere Anwendungen](#weitere-anwendungen)
  - [Übersichtsarbeiten](#übersichtsarbeiten)
- [📚 Klinische & technische Anwendungen](#klinische-&-technische-anwendungen)
  - [Grundlagen & Interferometrie](#grundlagen-&-interferometrie)
  - [Spektraldomänen-OCT (SD-OCT)](#spektraldomänen-oct-(sd-oct))
  - [Swept-Source-OCT (SS-OCT)](#swept-source-oct-(ss-oct))
  - [OCT-Angiographie (OCTA)](#oct-angiographie-(octa))
  - [Polarisations-sensitive OCT (PS-OCT)](#polarisations-sensitive-oct-(ps-oct))
  - [Full-Field & hochauflösendes OCT](#full-field-&-hochauflösendes-oct)
  - [Deep Learning & KI-Bildanalyse](#deep-learning-&-ki-bildanalyse)
  - [Ophthalmologie](#ophthalmologie)
  - [Kardiologie](#kardiologie)
  - [Dermatologie](#dermatologie)
  - [Neuro & HNO](#neuro-&-hno)
  - [Weitere Anwendungen](#weitere-anwendungen)
- [📚 Evaluation, Datensätze & Benchmarks](#evaluation,-datensätze-&-benchmarks)
  - [Grundlagen & Interferometrie](#grundlagen-&-interferometrie)
  - [Datensätze & Benchmarks](#datensätze-&-benchmarks)
  - [Übersichtsarbeiten](#übersichtsarbeiten)
- [📚 Surveys & Übersichtsarbeiten](#surveys-&-übersichtsarbeiten)
  - [Grundlagen & Interferometrie](#grundlagen-&-interferometrie)
  - [Übersichtsarbeiten](#übersichtsarbeiten)

### Methoden & Technikvarianten

#### Grundlagen & Interferometrie

##### 2026

- [2026] **Real-Time Intracochlear Distance Sensing and Navigation Using a Dual Fiber Optical Coherence Tomography System** *Otology & Neurotology* [[paper](https://doi.org/10.1097/mao.0000000000005105)]
- [2026] **REM sleep behavior disorder in Atypical Parkinsonism is ‘Atypical’: Insights from Optical Coherence Tomography studies.** *Parkinsonism & Related Disorders* [[paper](https://doi.org/10.1016/j.parkreldis.2026.108894)]
- [2026] **Optical coherence tomography as a process analytical technology for oral film formulations** *Journal of Pharmaceutical Sciences* [[paper](https://doi.org/10.1016/j.xphs.2026.104582)]
- [2026] **Flow Diversion for Intracranial Dissecting Aneurysms: Learnings From Neuro-Optical Coherence Tomography Periprocedural Imaging** *Stroke Vascular and Interventional Neurology* [[paper](https://doi.org/10.1161/svin.126.002594)]
- [2026] **A Response to “Longitudinal Optical Coherence Tomography Indices in Pediatric Idiopathic Intracranial Hypertension” [Letter]** *Eye and Brain* [[paper](https://doi.org/10.2147/eb.s670160)]
- [2026] **Magnetic gold nanorods as plasmonic contrast agents in magnetomotive optical coherence tomography** *Optical Materials Express* [[paper](https://doi.org/10.1364/ome.620065)]
- [2026] **Contribution of line-field confocal optical coherence tomography to the diagnosis of tinea capitis in an immunocompromised adult** *Annales de Dermatologie et de Vénéréologie* [[paper](https://doi.org/10.1016/j.annder.2026.103540)]
- [2026] **DINOCT: robust skin surface localization for robotic noncontact dynamic optical coherence elastography** *Figshare* [[paper](https://doi.org/10.6084/m9.figshare.c.8790855)]
- [2026] **Photon efficiency–coherence time product rule for NV-centre and trapped-ion quantum repeater chains** *Physica Scripta* [[paper](https://doi.org/10.1088/1402-4896/aec11b)]
- [2026] **Co-localized OCT and diffuse reflectance spectroscopy in a fiber-optic probe for dosimetry in retinal endolaser photocoagulation** [[paper](https://doi.org/10.1364/opticaopen.34936863)]
- [2026] **Optical Coherence Tomography for Agriculture** [[paper](https://doi.org/10.13140/rg.2.2.33192.33282)]
- [2026] **Optical Coherence Tomography in Ophthalmology: Physical Principles, Image Formation, Resolution and Clinical Applications** *Zenodo (CERN European Organization for Nuclear Research)* [[paper](https://doi.org/10.5281/zenodo.23138949)]
- [2026] **Diagnostic optical coherence tomography findings in arteritic posterior ischemic optic neuropathy: A case report** *American Journal of Ophthalmology Case Reports* [[paper](https://doi.org/10.1016/j.ajoc.2026.102691)]
- [2026] **Adjusting Intraocular Lens Power In Short Eyes Using Anterion Optical Coherence Tomography** *ESCRS Abstracts* [[paper](https://doi.org/10.82333/3cam-5p49)]
- [2026] **Custom optical coherence tomography/confocal scanning laser microscope system for rapid measurement of cell size** *Biomedical Optics Express* [[paper](https://doi.org/10.1364/boe.609760)]
- [2026] **Custom Optical Coherence Tomography / Confocal Scanning Laser Microscope System for Rapid Measurement of Cell Size** *Figshare* [[paper](https://doi.org/10.6084/m9.figshare.c.8730052)]
- [2026] **Prospective frame certification and deterministic spectral mask design for nonuniform Fourier-domain optical coherence tomography** *Research Square* [[paper](https://doi.org/10.21203/rs.3.rs-11423787/v1)]
- [2026] **Multiplexed intravascular molecular imaging using dual-channel near-infrared fluorescence integrated with optical coherence tomography** *Scientific Reports* [[paper](https://doi.org/10.1038/s41598-026-75979-y)]
- [2026] **Phase-noise tolerant fully-coherent optical coherence tomography angiography for high-contrast 3D microvasculature mapping** *bioRxiv (Cold Spring Harbor Laboratory)* [[paper](https://doi.org/10.64898/2026.09.30.755749)]
- [2026] **Longitudinal Analysis Of Epithelial Thickness Parameters Measured By Optical Coherence Tomography In Patients With Progressive And Stable Keratoconus** *ESCRS Abstracts* [[paper](https://doi.org/10.82333/50ek-9h92)]
- [2026] **Anterior Segment Imaging With Optical Coherence Tomography In Strabismus Surgery: How Does The Eye Actually Heal?** *ESCRS Abstracts* [[paper](https://doi.org/10.82333/ttrm-ey94)]
- [2026] **Unsupervised Classification of Wide-Field Swept-Source Optical Coherence Tomography Reveals Patterns Associated With Glaucoma Severity and Progression** *Translational Vision Science & Technology* [[paper](https://doi.org/10.1167/tvst.15.10.25)]
- [2026] **Perceptual-Based Approach to Meso-scale Inhomogeneity Characterization in Optical Coherence Tomography (OCT) Scans** *CyberLeninK (CyberLeninka)* [[paper](https://cyberleninka.ru/article/n/perceptual-based-approach-to-meso-scale-inhomogeneity-characterization-in-optical-coherence-tomography-oct-scans)]
- [2026] **Utilization of intraoperative optical coherence tomography during Descemet stripping automated endothelial keratoplasty: a case report** *Insights in Cataract and Refractive Surgery* [[paper](https://doi.org/10.63375/icrs.26.004)]
- [2026] **POSTMORTEM-OCT: A standardized protocol for portable anterior-segment optical coherence tomography in forensic practice** *Science & Justice* [[paper](https://doi.org/10.1016/j.scijus.2026.101540)]
- [2026] **Foveal granularity of multiple evanescent white dot syndrome in en-face optical coherence tomography** *Indian Journal of Ophthalmology - Case Reports* [[paper](https://doi.org/10.4103/ijo.ijo_2935_25)]
- [2026] **Optical coherence tomography and visual field discordance in optic chiasm compression in patients with pituitary adenomas** *Canadian Journal of Ophthalmology* [[paper](https://doi.org/10.1016/j.jcjo.2026.09.001)]
- [2026] **Quantitative in vivo monitoring of early erosion-associated enamel optical changes using swept-source optical coherence tomography (SS-OCT)** *BMC Oral Health* [[paper](https://doi.org/10.1186/s12903-026-10134-7)]
- [2026] **Optical Coherence Tomography: A Valuable Tool for the Study of Sound-Sensitive Organs in Aquatic Animals** *Springer eBooks* [[paper](https://doi.org/10.1007/978-3-032-05843-0_132)]
- [2026] **TCT-852 AI-Triggered Contrast-Free 400 frames/s Optical Coherence Tomography: A First-in-Human Feasibility Study** *Journal of the American College of Cardiology* [[paper](https://doi.org/10.1016/j.jacc.2026.09.1045)]
- [2026] **Retinal optical coherence tomography angiography and molecular imaging biomarkers in Alzheimer's disease, Lewy body diseases and frontotemporal dementia: a scoping review protocol** *Open Science Framework* [[paper](https://doi.org/10.17605/osf.io/2ca78)]
- [2026] **TCT-189 Optical Coherence Tomography Imaging in Patients with Acute Myocardial Infarction (OPTIMAL): A Prospective, Multicenter, All-Comers Registry Study** *Journal of the American College of Cardiology* [[paper](https://doi.org/10.1016/j.jacc.2026.09.264)]
- [2026] **TCT-1101 aSessing The Outcomes of oRbital atherectomy for calcium Modification based on Optical Coherence Tomography morphology: rationale and design of the STORM Registry** *Journal of the American College of Cardiology* [[paper](https://doi.org/10.1016/j.jacc.2026.09.1317)]
- [2026] **TCT-543 Quantitative Optical Coherence Tomography Assessment of Endoluminal Paclitaxel Crystal Deposition Following Drug-Coated Balloon Treatment: From In Vitro to In Vivo** *Journal of the American College of Cardiology* [[paper](https://doi.org/10.1016/j.jacc.2026.09.677)]
- [2026] **Thermal Tissue Damage and Healing After Laser Excision of Benign Oral Soft‐Tissue Lesions: An Optical Coherence Tomography (OCT)‐Based Comparison of 980‐nm Diode and 1064‐nm Nanosecond‐Pulsed Nd:YAG Laser** *Lasers in Surgery and Medicine* [[paper](https://doi.org/10.1002/lsm.70221)]
- [2026] **Holographic incoherent-light optical diffraction tomography: theoretical equivalence to coherent optical diffraction tomography and simulation-based validation** *Journal of Physics Photonics* [[paper](https://doi.org/10.1088/2515-7647/aebb7d)]
- [2026] **Diffusion-constrained delay-domain selection for rapid enhanced truncated-correlation photothermal coherence tomography imaging of vascular-like structures in the intact mouse head** *Journal of Applied Physics* [[paper](https://doi.org/10.1063/5.0352391)]
- [2026] **Mastering the eye: Clinical paradigm shifts from optical restoration to genomic correction** *Progress in Retinal and Eye Research* [[paper](https://doi.org/10.1016/j.preteyeres.2026.101537)]
- [2026] **Performance of Frontier Multimodal Large Language Models on Ophthalmology Cases** *JAMA Ophthalmology* [[paper](https://doi.org/10.1001/jamaophthalmol.2026.4512)]
- [2026] **Inner ear: Imaging and functional correlation** *Elsevier eBooks* [[paper](https://doi.org/10.1016/b978-0-443-28967-5.00020-4)]
- [2026] **Microhole Metrology Based on Optical Coherence Tomography** *Photonics Global Conference* [[paper](https://doi.org/10.1109/pgc72042.2026.11780482)]
- [2026] **Integrated balanced homodyne detector using CMOS capacitive-feedback TIA for quantum measurements** [[paper](https://arxiv.org/abs/2609.37671)]
- [2026] **Single-shot coherent process tomography and mid-infrared polarimetry with undetected photons** [[paper](https://arxiv.org/abs/2609.31043)]
- [2026] **Optical Coherence Tomography in Airways - The OCT Air Study** [[paper](https://pure.au.dk/portal/en/publications/c75ab2b7-9ba2-4f22-a4a1-ef514ecd8670)]
- [2026] **Insight into phase-sensitive optical coherence tomography displacement measurement** *Nature Communications* [[paper](https://doi.org/10.1038/s41467-026-77549-2)]
- [2026] **Reference Power Optimization for Common-Path Probes in Optical Coherence Tomography** *Journal of Imaging* [[paper](https://doi.org/10.3390/jimaging12090454)]
- [2026] **#249 Use of optical coherence tomography in diagnosing idiopathic intracranial hypertension** *Clinical Neurophysiology* [[paper](https://doi.org/10.1016/j.clinph.2026.2112202)]
- [2026] **Coherence-gated 3D refractive index reconstruction using volumetric quantitative transmission optical coherence tomography** *Scientific Reports* [[paper](https://doi.org/10.1038/s41598-026-71022-2)]
- [2026] **Method for retrospective, respiratory-gated, anatomical optical coherence tomography for airway wall elastography** *UNC Libraries* [[paper](https://doi.org/10.17615/axeg-f725)]
- [2026] **Coherence-Gated 3D Refractive Index Reconstruction Using Volumetric Quantitative Transmission Optical Coherence Tomography - Dataset** *Zenodo (CERN European Organization for Nuclear Research)* [[paper](https://doi.org/10.5281/zenodo.22727473)]
- [2026] **Test-Time Adaptation in Optical Coherence Tomography Using Trajectory-Aligned Time-Independent Flow** *Lecture notes in computer science* [[paper](https://arxiv.org/abs/2606.18876)] [[code](https://github.com/Veit21/tta-flow)]
- [2026] **Birefringence and depolarization characteristics of myelinated retinal nerve fibers assessed with polarization-sensitive optical coherence tomography** *Japanese Journal of Ophthalmology* [[paper](https://doi.org/10.1007/s10384-026-01419-z)]
- [2026] **Optical Coherence Tomography as an Objective Tool for Assessing Ocular Torsion in Fourth Cranial Nerve Palsy** *Journal of Neuro-Ophthalmology* [[paper](https://doi.org/10.1097/wno.0000000000002531)]
- [2026] **Decision letter for "Fibre bundle optical coherence tomography using angled divergent illumination"** *Publons reviews and discussion* [[paper](https://doi.org/10.1088/2040-8986/aeabb3/v3/decision1)]
- [2026] **Measurement of joint geometry and topography of laser-welded joints using optical coherence tomography** *Repository of the University of Ljubljana (University of Ljubljana)* [[paper](https://plus.cobiss.net/cobiss/si/sl/bib/290078979)]
- [2026] **Spatially-offset optical coherence tomography (SO-OCT) for high dynamic range biological imaging at depth** *Biomedical Optics Express* [[paper](https://doi.org/10.1364/boe.607448)]
- [2026] **Stenting the Right, Sparing the Left: Optical Coherence Tomography–Guided Management of Simultaneous Multivessel Coronary Thrombosis** *Catheterization and Cardiovascular Interventions* [[paper](https://doi.org/10.1002/ccd.70892)]
- [2026] **Quantum Optical Coherence Tomography at 1550 nm with high 2.7-micrometre axial resolution and full dispersion cancellation** [[paper](https://doi.org/10.1364/opticaopen.33936019)]
- [2026] **Longitudinal Prediction of Retinal Sensitivity Based on Disease Progression Quantified From Optical Coherence Tomography in Geographic Atrophy** *Investigative Ophthalmology & Visual Science* [[paper](https://doi.org/10.1167/iovs.67.11.28)]
- [2026] **Inter-Eye Symmetry in Geographic Atrophy Across Structural, Spatial, and Lesion-Resolved Optical Coherence Tomography Metrics** *Research Square* [[paper](https://doi.org/10.21203/rs.3.rs-10669934/v1)]
- [2026] **Poster: 155An automated micro-optical coherence tomography analysis pipeline for cystic fibrosis airway functional assessment** *Journal of Cystic Fibrosis* [[paper](https://doi.org/10.1016/j.jcf.2026.07.186)]
- [2026] **Dilator Pupillae Muscle Thickness as a Predictor of Intraoperative Floppy Iris Syndrome: An Anterior Segment Optical Coherence Tomography Study** *Research Square* [[paper](https://doi.org/10.21203/rs.3.rs-10838499/v1)]
- [2026] **Desquamative gingivitis evaluation with line-field confocal optical coherence tomography may support differentiation of pemphigus from pemphigoid** *Research Square* [[paper](https://doi.org/10.21203/rs.3.rs-10950805/v1)]
- [2026] **Quantitative Assessment of Airway Morphology Using Bronchoscopic Optical Coherence Tomography** *European Respiratory Journal* [[paper](https://doi.org/10.1183/13993003.congress-2026.pa3157)]
- [2026] **Optical coherence tomography improves diagnosis of complete tracheal rings in children** *European Respiratory Journal* [[paper](https://doi.org/10.1183/13993003.congress-2026.oa6732)]
- [2026] **Endobronchial optical coherence tomography improves detection of complete tracheal rings beyond CT** *European Respiratory Journal* [[paper](https://doi.org/10.1183/13993003.congress-2026.oa6734)]
- [2026] **Seeded SU(1,1) interferometry for Fourier-domain optical coherence tomography** [[paper](https://arxiv.org/abs/2608.18750)]
- [2026] **Spatially or temporally resolved phase-based optoretinography with actively-tracked point-scanning optical coherence tomography** [[paper](https://arxiv.org/abs/2608.30411)]
- [2026] **OCTooL: Optical Coherence Tomography Tool** *Zenodo (CERN European Organization for Nuclear Research)* [[paper](https://doi.org/10.5281/zenodo.22128110)]
- [2026] **Phase-Locked Time-Stretch Optical Coherence Tomography for Contrast-Enhanced Retinal Microangiography** *https://doi.org/10.1109/TMI.2025.3555112* [[paper](https://arxiv.org/abs/2608.02793)]
- [2026] **Fully Fiber-Integrated 3D-Printed Probes for Plug-and-Play Endoscopic Optical Coherence Tomography** [[paper](https://arxiv.org/abs/2608.13772)]
- [2026] **Dynamic dark-field FFOCT and dynamic reflection differential phase contrast for label-free functional imaging at reflective biomaterial interfaces** [[paper](https://arxiv.org/abs/2606.21314)]
- [2026] **Imaging biofilms in three dimensions: modalities, quantitative readouts, and the path to four-dimensional measurement** [[paper](https://arxiv.org/abs/2606.15254)]
- [2026] **Fully Automated Deep Learning Segmentation of RPE Loss and Ellipsoid Zone Integrity in Geographic Atrophy on Real-World OCT** [[paper](https://arxiv.org/abs/2606.31502)]
- [2026] **Refractive index tomography with optical coherence tomography** *Quantitative Phase Imaging* [[paper](https://doi.org/10.1117/12.3080146)]
- [2026] **内窥光学相干断层成像与光学相干断层扫描血管成像技术（特邀）** *Chinese Journal of Lasers* [[paper](https://doi.org/10.3788/cjl251670)]
- [2026] **Optical coherence tomography (OCT)** *Cairn.info* [[paper](https://stm.cairn.info/fundamentals-of-optics--bdti42448210-e4155-page-19?lang=en)]
- [2026] **Medical and biological imaging with optical coherence tomography** *CRC Press eBooks* [[paper](https://doi.org/10.1201/9781003759805-65)]
- [2026] **功能型内窥光学相干断层成像（特邀）** *Chinese Journal of Lasers* [[paper](https://doi.org/10.3788/cjl251411)]
- [2026] **光学相干层析成像技术在皮肤疾病诊断中的应用（特邀）** *Chinese Journal of Lasers* [[paper](https://doi.org/10.3788/cjl260443)]
- [2026] **自适应曲面补偿光学相干层析血管造影（特邀）** *Chinese Journal of Lasers* [[paper](https://doi.org/10.3788/cjl251559)]

##### 2025

- [2025] **Optical Coherence Tomography for Carotid Free-Floating Thrombus** *JAMA Neurology* [[paper](https://doi.org/10.1001/jamaneurol.2025.4834)]
- [2025] **qtOCT: quantitative transmission optical coherence tomography** *Biomedical Optics Express* [[paper](https://arxiv.org/abs/2405.14315)]
- [2025] **Phase-dependent quantum optical coherence tomography** *Physical Review Research* [[paper](https://arxiv.org/abs/2503.06772)]
- [2025] **Fundamentals of Optical Coherence Tomography** *Springer eBooks* [[paper](https://doi.org/10.1007/978-3-031-99410-4_3)]
- [2025] **Optical Coherence Tomography and Cryosurgery** *Springer eBooks* [[paper](https://doi.org/10.1007/978-3-031-88264-7_9)]
- [2025] **Line-Field Optical Coherence Tomography and Cryosurgery** *Springer eBooks* [[paper](https://doi.org/10.1007/978-3-031-88264-7_10)]
- [2025] **Stretched Optical Coherence Tomography with Data Compression** *International Conference on Optical Communications and Networks (ICOCN)* [[paper](https://doi.org/10.1109/icocn67308.2025.11145532)]
- [2025] **Optical Coherence Tomography in Optic Disc Edema** *Springer eBooks* [[paper](https://doi.org/10.1007/978-3-031-72156-4_9)]
- [2025] **Efficient dispersion compensation in optical coherence tomography** *Journal of Optics* [[paper](https://doi.org/10.1007/s12596-025-02625-7)]
- [2025] **Optical coherence tomography angiography in hypertensive choroidopathy** *Indian Journal of Ophthalmology - Case Reports* [[paper](https://doi.org/10.4103/ijo.ijo_2319_24)]
- [2025] **Optical coherence tomography for noninvasive monitoring of drug delivery** *Advanced Drug Delivery Reviews* [[paper](https://doi.org/10.1016/j.addr.2025.115571)]
- [2025] **OPTICAL COHERENCE TOMOGRAPHY IN DIAGNOSTICS OF OPTIC NERVE PATHOLOGY** *Современная наука и исследования* [[paper](https://inlibrary.uz/index.php/science-research/article/view/75576)]
- [2025] **Optical Coherence Tomography in Motion** *JACC: Cardiovascular Interventions* [[paper](https://doi.org/10.1016/j.jcin.2024.11.004)]
- [2025] **Optical coherence tomography – basic optical principles** *Acta Ophthalmologica* [[paper](https://doi.org/10.1111/aos.16913)]
- [2025] **Robotics and optical coherence tomography: current works and future perspectives [Invited]** *Biomedical Optics Express* [[paper](https://doi.org/10.1364/boe.547943)]

##### 2024

- [2024] **Optical coherence tomography principles and how it works** *Elsevier eBooks* [[paper](https://doi.org/10.1016/b978-0-443-22105-7.00002-3)]
- [2024] **Optical coherence tomography image acquisition and processing** *Elsevier eBooks* [[paper](https://doi.org/10.1016/b978-0-443-22105-7.00004-7)]
- [2024] **Anterior segment optical coherence tomography limitations** *Elsevier eBooks* [[paper](https://doi.org/10.1016/b978-0-443-22105-7.00003-5)]
- [2024] **FILTERING ALGORITHMS FOR OPTICAL COHERENCE TOMOGRAPHY IMAGES** *International Conference Measurement and Control in Complex Systems (MCCS)* [[paper](https://doi.org/10.31649/mccs2024.3-08)]
- [2024] **Donor kidney assessment by robotic optical coherence tomography** *Nature Reviews Bioengineering* [[paper](https://doi.org/10.1038/s44222-024-00254-6)]
- [2024] **The role of optical coherence tomography in neurodegenerative disease** *Journal of Neurology* [[paper](https://doi.org/10.1007/s00415-024-12547-2)]
- [2024] **Introduction to Optical Coherence Tomography** *CRC Press eBooks* [[paper](https://dx.doi.org/10.1201/9781003525455-2)]
- [2024] **Impact of Solar Eclipses on Vision: Insights from Optical Coherence Tomography and Optical Coherence Tomography Angiography Analysis*** *Current Eye Research* [[paper](https://doi.org/10.1080/02713683.2024.2352014)]
- [2024] **Interpretation of the Optical Coherence Tomography Image** *CRC Press eBooks* [[paper](https://dx.doi.org/10.1201/9781003525455-3)]
- [2024] **Optical Coherence Tomography for Neuro-Ophthalmology** *CRC Press eBooks* [[paper](https://dx.doi.org/10.1201/9781003525455-16)]
- [2024] **Anterior Segment Optical Coherence Tomography** *CRC Press eBooks* [[paper](https://dx.doi.org/10.1201/9781003525929-9)]
- [2024] **Intraoperative Optical Coherence Tomography in DALK** *CRC Press eBooks* [[paper](https://dx.doi.org/10.1201/9781003525011-8)]
- [2024] **Visualization of CO2 electrolysis using optical coherence tomography** *Nature Chemistry* [[paper](https://doi.org/10.1038/s41557-024-01465-5)]
- [2024] **Optical Coherence Tomography as a Diagnostic Tool in Retinopathy of Prematurity** *Ophthalmology* [[paper](https://dx.doi.org/10.5114/oku/178075)]
- [2024] **Swept source optical coherence tomography and optical coherence tomography angiography in central serous chorioretinopathy** *Acta Ophthalmologica* [[paper](https://doi.org/10.1111/aos.15898)]
- [2024] **Optical Coherence Tomography Dataset** *TIB Data Manager* [[paper](https://doi.org/10.57702/vj024aho)]
- [2024] **Optical coherence tomography ‐ Basic optical principles** *Acta Ophthalmologica* [[paper](https://dx.doi.org/10.1111/aos.16273)]
- [2024] **Optical coherence tomography technology in clinical applications** *Elsevier eBooks* [[paper](https://doi.org/10.1016/b978-0-44-318840-4.00017-6)]
- [2024] **Advantages and Pitfalls of the Use of Optical Coherence Tomography for Papilledema** *Current Neurology and Neuroscience Reports* [[paper](https://doi.org/10.1007/s11910-023-01327-6)]
- [2024] **Synthetic Fourier Domain Optical Coherence Tomography** *Advanced Photonics Research* [[paper](https://dx.doi.org/10.1002/adpr.202300260)]
- [2024] **An efficient simulation tool for optical coherence tomography** *Optical Coherence Tomography and Coherence Domain Optical Methods in Biomedicine* [[paper](https://doi.org/10.1117/12.3005755)]
- [2024] **Compressive Fourier Domain Optical Coherence Tomography** *Imaging and Applied Optics* [[paper](https://doi.org/10.1364/3d.2024.jth2a.15)]
- [2024] **Visualization of CO₂ electrolysis using optical coherence tomography** *Zenodo (CERN European Organization for Nuclear Research)* [[paper](https://doi.org/10.5281/zenodo.10531470)]

##### 2023

- [2023] **Use of Optical Coherence Tomography in Dentistry** *International Journal of Dentistry* [[paper](https://doi.org/10.1155/2023/4179210)]
- [2023] **A Survey on Optical Coherence Tomography** *IEEE International Conference on Computer Vision and Machine Intelligence (CVMI)* [[paper](https://doi.org/10.1109/cvmi59935.2023.10465056)]
- [2023] **EXPERIENCE OF USING OPTICAL COHERENCE TOMOGRAPHY IN CORNEAL INJURIES** *Medical Science of Ukraine (MSU)* [[paper](https://dx.doi.org/10.32345/2664-4738.4.2023.01)]

##### 2019

- [2019] **What Do We Measure When We Measure Affective Polarization?** *Public Opinion Quarterly* [[paper](https://doi.org/10.1093/POQ/NFZ003)]

##### 2011

- [2011] **Conducting High-Value Secondary Dataset Analysis: An Introductory Guide and Resources** *Journal of general internal medicine* [[paper](https://doi.org/10.1007/s11606-010-1621-5)]

##### 2001

- [2001] **Transactional information systems: theory, algorithms, and the practice of concurrency control and recovery** *SGMD* [[paper](https://doi.org/10.1145/604264.604275)]

##### 1991

- [1991] **Optical Coherence Tomography** *Science* [[paper](https://doi.org/10.1126/science.1957169)]

##### 1988

- [1988] **Security in computing** [[paper](https://doi.org/10.1016/0960-2593(91)90044-a)]

##### 1968

- [1968] **Toward a theory of task motivation and incentives** [[paper](https://doi.org/10.1016/0030-5073(68)90004-4)]

[⬆ Back to top](#paper-list)

#### Spektraldomänen-OCT (SD-OCT)

##### 2026

- [2026] **Within-Family EfficientNet Scaling under Fixed-Resolution Transfer Learning for Spectral-Domain Optical Coherence Tomography Retinal Disease Classification** [[paper](https://arxiv.org/abs/2611.06452)]
- [2026] **Ultradeep optical coherence tomography** *bioRxiv (Cold Spring Harbor Laboratory)* [[paper](https://doi.org/10.64898/2026.10.28.762671)]
- [2026] **Extending a Standard SD-OCT Device to Ocular Biometry with Additional Software: Agreement and Clinical Applicability Compared with Ultrasound and Optical Biometry** *Journal of Clinical Medicine* [[paper](https://doi.org/10.3390/jcm15218673)]
- [2026] **Real-Time 250-kHz Spectral-Domain Optical Coherence Tomography Using a Jetson AGX Orin** [[paper](https://arxiv.org/abs/2611.28423)]
- [2026] **Clinical and Optical Coherence Tomography Characteristics of Torpedo Maculopathy** *Uludağ Üniversitesi Tıp Fakültesi Dergisi* [[paper](https://doi.org/10.32708/uutfd.2011471)]
- [2026] **Influence of age and averaging on band visibility in high-resolution optical coherence tomography** *Scientific Reports* [[paper](https://doi.org/10.1038/s41598-026-73321-0)]
- [2026] **Polarization Sensitive Optical Coherence Tomography for Surgical Margin Assessment for Canine Soft Tissue Sarcoma** *Veterinary and Comparative Oncology* [[paper](https://doi.org/10.1111/vco.70121)]
- [2026] **Diagnostic performance of conventional optical coherence tomography parameters for differentiating pediatric papilledema from pseudopapilledema** *BMC Ophthalmology* [[paper](https://doi.org/10.1186/s12886-026-05420-5)]
- [2026] **Quadrant-specific anatomical architecture of the peripapillary retinal nerve fiber layer: a spectral-domain optical coherence tomography study** *Surgical and Radiologic Anatomy* [[paper](https://doi.org/10.1007/s00276-026-04010-w)]
- [2026] **Deep Learning-Based Automated Detection, Segmentation, and Quantification of Retinal Fluid on Optical Coherence Tomography: A Validation Study** *Diagnostics* [[paper](https://doi.org/10.3390/diagnostics16213497)]
- [2026] **Optical Coherence Tomography for In-Situ Alignment Inspection of Hairpin Ends in EV Stator Laser Welding** *Photonics* [[paper](https://doi.org/10.3390/photonics13111012)]
- [2026] **Correlation-Assisted Dual-Camera Spectral Tiling for Extended-Bandwidth Spectral-Domain Optical Coherence Tomography** *Biomedical Optics Express* [[paper](https://doi.org/10.1364/boe.613289)]
- [2026] **Optical coherence tomography-based cross-sectional measurement of the fovea–Bruch’s membrane opening angle after intraocular pressure-lowering surgery** *British Journal of Ophthalmology* [[paper](https://doi.org/10.1136/bjo-2026-330125)]
- [2026] **Retinal Nerve Fibre Layer Thickness Analysis using Spectral-domain Optical Coherence Tomography in Normal Eyes, Ocular Hypertension, Glaucoma Suspects, and Early Primary Open-Angle Glaucoma: A Cross-sectional Comparative Study** *JOURNAL OF CLINICAL AND DIAGNOSTIC RESEARCH* [[paper](https://doi.org/10.7860/jcdr/2026/91654.24680)]
- [2026] **Quantitation of Stromal Distortion Across the Full Depth of Keratoconic Corneas** *Investigative Ophthalmology & Visual Science* [[paper](https://doi.org/10.1167/iovs.67.12.58)]
- [2026] **Directional OCT Assessment of Henle’s Fiber Layer in Primary Open-Angle Glaucoma** *Korean Journal of Ophthalmology* [[paper](https://doi.org/10.3341/kjo.2026.0131)]
- [2026] **Automated Volumetric Segmentation of Microaneurysms on OCT Using Artificial Intelligence** [[paper](https://arxiv.org/abs/2609.13508)]
- [2026] **False-positive patterns in optical coherence tomography in hyperopic and myopic eyes** *British Journal of Ophthalmology* [[paper](https://doi.org/10.1136/bjo-2025-328340)]
- [2026] **Spectrometer matching for balanced detection in spectral-domain optical coherence tomography by autocorrelation minimization** *Biomedical Optics Express* [[paper](https://doi.org/10.1364/boe.610860)]
- [2026] **Evaluation of the Cornea of Dogs With Dry Eye Disease Using Spectral Domain Optical Coherence Tomography** *Veterinary Ophthalmology* [[paper](https://doi.org/10.1111/vop.70266)]
- [2026] **Optical coherence tomography imaging device comparison study in papilloedema secondary to idiopathic intracranial hypertension** *Eye* [[paper](https://doi.org/10.1038/s41433-026-04823-4)]
- [2026] **Spectral-Domain Optical Coherence Tomography Morphological Characteristics in Patients with Cone Dysfunction Disorders: A Retrospective Case Series** *DOAJ (DOAJ: Directory of Open Access Journals)* [[paper](https://doaj.org/article/ddcb5dcbb7924957a00fcd7cd3a9ec79)]
- [2026] **High-Resolution Optical Coherence Tomography Visualizes Posterior Vitreous Lamellar Architecture in Eyes With Chronic Central Serous Chorioretinopathy** *Translational Vision Science & Technology* [[paper](https://doi.org/10.1167/tvst.15.9.14)]
- [2026] **Bridging the gap: Using deep learning to reconstruct noise-reduced super-resolved OCT images from gapped spectra** [[paper](https://arxiv.org/abs/2608.11989)]
- [2026] **Dynamic of the Three-dimensional Microarchitecture of Lamina Cribrosa Pores using Optical Coherence Tomography** *Journal of Glaucoma* [[paper](https://doi.org/10.1097/ijg.0000000000002780)]

##### 2025

- [2025] **Role of optical coherence tomography in evaluation of papilledema** *Himalayan Journal of Ophthalmology* [[paper](https://doi.org/10.4103/hjo.hjo_15_25)]

##### 2024

- [2024] **Optical Coherence Tomography in Juvenile Myopia** *Menoufia Medical Journal* [[paper](https://doi.org/10.59204/2314-6788.2930)]

##### 2003

- [2003] **Sensitivity advantage of swept source and Fourier domain optical coherence tomography** *Optics Express* [[paper](https://doi.org/10.1364/OE.11.002183)]

[⬆ Back to top](#paper-list)

#### Swept-Source-OCT (SS-OCT)

##### 2026

- [2026] **Advancements in Anterior Segment Optical Coherence Tomography** *IntechOpen eBooks* [[paper](https://doi.org/10.5772/intechopen.1016871)]
- [2026] **Impact of axial length correction on retinal and choroidal thickness by widefield optical coherence tomography** *Scientific Reports* [[paper](https://doi.org/10.1038/s41598-026-78110-3)]
- [2026] **Choriocapillaris Thinning in Myopic Macular Degeneration Revealed by Swept-Source Optical Coherence Tomography C-Scan Imaging** *Bioengineering* [[paper](https://doi.org/10.3390/bioengineering13111309)]
- [2026] **Imaging the Ocular Structures of Zebrafish in Aqueous Environments via Swept-Source Optical Coherence Tomography** *Journal of Visualized Experiments* [[paper](https://doi.org/10.3791/74352)]
- [2026] **Axial Length–Dependent Macular Choroidal Topography in POAG: A Wide-Field Swept-Source Optical Coherence Tomography Study** *Investigative Ophthalmology & Visual Science* [[paper](https://doi.org/10.1167/iovs.67.13.17)]
- [2026] **Assessment of lamina cribrosa curvature in thyroid orbitopathy: a cross-sectional optical coherence tomography study** *BMC Ophthalmology* [[paper](https://doi.org/10.1186/s12886-026-05473-6)]
- [2026] **Comparison of Biometric Measurements Between Anterior Segment Hyperparallel and Swept-Source Optical Coherence Tomography** *Translational Vision Science & Technology* [[paper](https://doi.org/10.1167/tvst.15.10.22)]
- [2026] **AXIAL LENGTH AGREEMENT AND ACQUISITION RATE COMPARISON OF TWO SWEPT-SOURCE OPTICAL COHERENCE TOMOGRAPHY OPTICAL BIOMETERS** *ESCRS Abstracts* [[paper](https://doi.org/10.82333/8cm9-jb22)]
- [2026] **Real-time robotically assisted optical coherence tomography with low-latency surface tracking for large-area skin imaging** *Current Directions in Biomedical Engineering* [[paper](https://doi.org/10.1515/cdbme-2026-0144)]
- [2026] **Diagnostic accuracy of quantitative anterior segment optical coherence tomography parameters for identifying occludable angles: a cross-sectional study** *Journal of the Egyptian Ophthalmological Society* [[paper](https://doi.org/10.4103/ejos.ejos_32_26)]
- [2026] **Fibre bundle optical coherence tomography using angled divergent illumination** *Journal of Optics* [[paper](https://doi.org/10.1088/2040-8986/aeabb3)]
- [2026] **Real-time en-face optical coherence tomography using a 9 GHz photodetected signal** *Optics Express* [[paper](https://doi.org/10.1364/oe.603788)]
- [2026] **Three-dimensional rendering of optical coherence tomography for a vitreous cyst: moving beyond cross-sectional interpretation** *Quantitative Imaging in Medicine and Surgery* [[paper](https://doi.org/10.21037/qims-2026-1-0019)]
- [2026] **Effects of high-intensity light on early lens-induced myopia in chicks: optical coherence tomography assessment** *International Journal of Ophthalmology* [[paper](https://doi.org/10.18240/ijo.2026.10.03)]
- [2026] **1.3 µm High‐Coherence Supercontinuum Time‐Stretched Swept Source for Shot‐Noise‐Limited Long‐Range Optical Coherence Tomography** *Laser & Photonics Review* [[paper](https://doi.org/10.1002/lpor.71953)]
- [2026] **Swept-source anterior segment optical coherence tomography features in a case of spontaneous reattachment of the Descemet membrane** *Oman Journal of Ophthalmology* [[paper](https://doi.org/10.4103/ojo.ojo_191_24)]
- [2026] **Comparison and Analysis of Same-Day Repeated Swept-Source Optical Coherence Tomography Biometry Scans** *Klinische Monatsblätter für Augenheilkunde* [[paper](https://doi.org/10.1055/a-2948-7753)]
- [2026] **Optical coherence tomography and polarimetry of blood** *Institute of Physics eBooks* [[paper](https://doi.org/10.1088/978-0-7503-4806-5ch10)]
- [2026] **Optical Coherence Tomography and Voice-Related Biomarkers** *Springer eBooks* [[paper](https://doi.org/10.1007/978-3-032-03134-1_13)]

##### 2025

- [2025] **Anterior Segment Optical Coherence Tomography in Endophthalmitis** *Ocular Immunology and Inflammation* [[paper](https://doi.org/10.1080/09273948.2025.2555615)]
- [2025] **Swept-source visible-light optical coherence tomography** *Optics Letters* [[paper](https://doi.org/10.1364/ol.544499)]

##### 2024

- [2024] **Widefield optical coherence tomography by electro-optical modulation** *Biomedical Optics Express* [[paper](https://doi.org/10.1364/boe.540278)]
- [2024] **Current capabilities of anterior segment optical coherence tomography** *Russian Annals of Ophthalmology* [[paper](https://doi.org/10.17116/oftalma2024140022190)]

##### 2022

- [2022] **Multi-scale reconstruction of undersampled spectral-spatial OCT data for coronary imaging using deep learning** [[paper](https://arxiv.org/abs/2204.11769)]

##### 2021

- [2021] **Neural network-based image reconstruction in swept - source optical coherence tomography using undersampled spectral data** *https://doi.org/10.1038/s41377-021-00594-7* [[paper](https://arxiv.org/abs/2103.03877)]

[⬆ Back to top](#paper-list)

#### OCT-Angiographie (OCTA)

##### 2026

- [2026] **Anterior Segment Optical Coherence Tomography Angiography for Differentiating Ocular Surface Squamous Neoplasia from Pterygium** *Research Square* [[paper](https://doi.org/10.21203/rs.3.rs-11165283/v1)]
- [2026] **Perturbation-Based Reconstruction of Depth-Resolved OCT Attenuation without Requiring a Fully Decayed Signal Tail** [[paper](https://arxiv.org/abs/2611.05983)]
- [2026] **Choroidal and Retinal Changes in Preeclampsia Assessed by Optical Coherence Tomography and OCT Angiography: A Systematic Review and Meta-Analysis** *Open Science Framework* [[paper](https://doi.org/10.17605/osf.io/h6s25)]
- [2026] **Optical Coherence Tomography Patterns in the Molecular Diagnosis and Treatment Response of Port Wine Capillary Malformations (Port Wine Birthmarks)** *Lasers in Surgery and Medicine* [[paper](https://doi.org/10.1002/lsm.70223)]
- [2026] **Correcting Ocular Magnification in Optical Coherence Tomography Angiography: Implications for Machine Learning** *Clinical and Experimental Ophthalmology* [[paper](https://doi.org/10.1111/ceo.70187)]
- [2026] **RBA: A Read-out Basis Adapter for Parameter-Efficient Interactive OCTA Vessel Segmentation with SEEM** [[paper](https://arxiv.org/abs/2611.11906)]
- [2026] **Intravascular Optical Coherence Tomography for Neuroendovascular Intervention: Applications, Devices, and Future Directions** *Diagnostics* [[paper](https://doi.org/10.3390/diagnostics16223710)]
- [2026] **Post-loading Polypoidal Lesion Height and Optical Coherence Tomography Angiography-Defined Regression in Polypoidal Choroidal Vasculopathy** *Korean Journal of Ophthalmology* [[paper](https://doi.org/10.3341/kjo.2026.0103)]
- [2026] **Internal Mammary Artery Bypass Graft Dissection Mimicking Atherosclerotic Stenosis: Optical Coherence Tomography to Guide Stent Deferral** *Catheterization and Cardiovascular Interventions* [[paper](https://doi.org/10.1002/ccd.71001)]
- [2026] **The effect of short‐term oblique gaze direction on macular chorioretinal perfusion using optical coherence tomography angiography** *Optometry and Vision Science* [[paper](https://doi.org/10.1002/ovs2.70114)]
- [2026] **Choriocapillaris flow voids by optical coherence tomography–angiography in a patient with probable secondary multiple evanescent white dot syndrome** *International Journal of Surgery Case Reports* [[paper](https://doi.org/10.1097/rc9.0000000000001270)]
- [2026] **Diagnostic Accuracy of Fundoscopy, Optical Coherence Tomography, and Ocular Ultrasound for Detecting Elevated Intracranial Pressure in Chronic Conditions: A Systematic Review** *Advances in health sciences research/Advances in Health Sciences Research* [[paper](https://doi.org/10.2991/978-94-6239-836-8_5)]
- [2026] **Analysis of Changes in Macular Microvasculature After Panretinal Photocoagulation in Proliferative Diabetic Retinopathy Using Optical Coherence Tomography Angiography** *Al-Azhar International Medical Journal /Al-Azhar International Medical Journal* [[paper](https://doi.org/10.21608/aimj.2026.482807.3431)]
- [2026] **Regional Scleral and Choroidal Thickness Analysis in Highly Myopic Eyes using Ultra-Widefield Swept-Source Optical Coherence Tomography Angiography** *Ophthalmology Science* [[paper](https://doi.org/10.1016/j.xops.2026.101469)]
- [2026] **Optical Coherence Tomography Angiography and Carotid Intima Media Thickness in Normotensive Patients with Autosomal Dominant Polycystic Kidney Disease and Preserved Kidney Function** *Life* [[paper](https://doi.org/10.3390/life16111919)]
- [2026] **Amblyopic Eyes Show Reduced Retinal Vessel Density Compared to Fellow Eyes Using Widefield Swept-Source Optical Coherence Tomography Angiography** *Translational Vision Science & Technology* [[paper](https://doi.org/10.1167/tvst.15.11.8)]
- [2026] **Retinal Optical Coherence Tomography Angiography as a Non-Invasive Marker of Coronary Microvascular Dysfunction in Patients with Ischemia with Non-Obstructive Coronary Arteries (INOCA)** *Journal of chemical health risks* [[paper](https://jchr.org/index.php/JCHR/article/view/17815)]
- [2026] **Abstract 11565: Morphological Phenotype of Non-Culprit Lesion in AMI Patient Identified by 3-Vessel Optical Coherence Tomography and Its Prognosis on Clinical Outcome** *Circulation* [[paper](https://doi.org/10.1161/circ.154.suppl_1.11565)]
- [2026] **Quantitative Anterior-Segment Optical Coherence Tomography Angiography Parameters for Predicting the Response to Subconjunctival Bevacizumab in Corneal Neovascularization: A Single-Centre Retrospective Cohort Study** *Photodiagnosis and Photodynamic Therapy* [[paper](https://doi.org/10.1016/j.pdpdt.2026.105705)]
- [2026] **Retinal and choroidal microvascular features associated with coronary slow flow after percutaneous coronary intervention for acute myocardial infarction: a prospective cross-sectional study using ultra-widefield swept-source optical coherence tomography angiography** *Research Square* [[paper](https://doi.org/10.21203/rs.3.rs-10947396/v1)]
- [2026] **Paracentral Acute Middle Maculopathy in a Young Woman: A Case Report** *Zenodo (CERN European Organization for Nuclear Research)* [[paper](https://doi.org/10.5281/zenodo.24077808)]
- [2026] **Oculomics and artificial intelligence in cardiovascular risk prediction: Ocular biomarker assessment and perspectives for precision medicine** *International Health Sciences Review* [[paper](https://doi.org/10.70164/ihsr.v2i6.274)]
- [2026] **Choroidal Neovascularization after Phacoemulsification in Dry Age-Related Macular Degeneration** *Zenodo (CERN European Organization for Nuclear Research)* [[paper](https://doi.org/10.5281/zenodo.23914372)]
- [2026] **From descriptive observation to multimodal integration: mapping the evolution of retinal biomarkers in schizophrenia** *International Journal of Ophthalmology* [[paper](https://doi.org/10.18240/ijo.2026.12.19)]
- [2026] **Windows on the Fundus: Retinal Changes in Ocular and Systemic Diseases- Glaucoma, Retinal Degeneration, Diabetes Mellitus, Hypertension, Syphilis, and HIV** *Zenodo (CERN European Organization for Nuclear Research)* [[paper](https://doi.org/10.5281/zenodo.24027871)]
- [2026] **Effect of soft contact lens correction on quantitative OCT and OCT angiography measurements in high myopia: A prospective paired study** *Contact Lens and Anterior Eye* [[paper](https://doi.org/10.1016/j.clae.2026.102867)]
- [2026] **MEWDS-like Acute Outer Retinopathy Followed by Choroidal Neovascularization After Minor Blunt Ocular Trauma in Presumed Pseudoxanthoma Elasticum: A Case Report** *Case Reports in Ophthalmology* [[paper](https://doi.org/10.1159/cop/acaag042)]
- [2026] **Vasculature and Microcirculation in Vascular-Type Periorbital Hyperpigmentation and the Clinical Efficacy of a Topical Caffeine Formulation** *Preprints.org* [[paper](https://doi.org/10.20944/preprints202611.0604.v1)]
- [2026] **ARCO: Regression-Anchored Controllable Diffusion for OCT-to-OCTA Translation** [[paper](https://arxiv.org/abs/2611.35261)]
- [2026] **Quantitative Analysis of the Activity in Choroidal Neovascularizations after a Single Anti-VEGF Injection: Using Optical Coherence Tomography and Optical Coherence Tomography Angiography** *The Egyptian Journal of Hospital Medicine* [[paper](https://doi.org/10.21608/ejhm.2026.533138)]
- [2026] **Optical coherence tomography angiography of the macular retina and choroid in glaucoma: a narrative review** *Graefe s Archive for Clinical and Experimental Ophthalmology* [[paper](https://doi.org/10.1007/s00417-026-07556-y)]
- [2026] **Binarization Parameters Affect Quantitative Choriocapillaris Biomarkers Derived from Optical Coherence Tomography Angiography** *Biomedicines* [[paper](https://doi.org/10.3390/biomedicines14102395)]
- [2026] **Prediction of visual acuity by macular distortion measured with optical coherence tomography angiography in epiretinal membranes** *Graefe s Archive for Clinical and Experimental Ophthalmology* [[paper](https://doi.org/10.1007/s00417-026-07539-z)]
- [2026] **Impact of Optical Coherence Tomography Angiography Scan Protocols on Quantitative Microvascular Biomarkers in Diabetic Retinopathy** *Translational Vision Science & Technology* [[paper](https://doi.org/10.1167/tvst.15.10.18)]
- [2026] **Impact of scan size on foveal avascular zone metrics measured by optical coherence tomography angiography** *BMC Ophthalmology* [[paper](https://doi.org/10.1186/s12886-026-05445-w)]
- [2026] **Evaluation of the effect of vitamin D deficiency on the retinal microvasculature using optical coherence tomography angiography** *Journal of the Egyptian Ophthalmological Society* [[paper](https://doi.org/10.4103/ejos.ejos_113_25)]
- [2026] **[Clinical applications and future perspectives of ultra-widefield swept-source optical coherence tomography angiography in ophthalmology].** *PubMed* [[paper](https://pubmed.ncbi.nlm.nih.gov/42855788)]
- [2026] **Parameters of Optical Coherence Tomography-angiography of the Macular Region and Optic Nerve Head in Patients with Pituitary Adenoma** *Ophthalmology in Russia* [[paper](https://doi.org/10.18008/1816-5095-2026-3-652-663)]
- [2026] **Optical Coherence Tomography Angiography in Patients with Diabetes Mellitus Type 1 without Diabetic Retinopathy** *Al-Azhar International Medical Journal /Al-Azhar International Medical Journal* [[paper](https://doi.org/10.21608/aimj.2026.477947.3406)]
- [2026] **DRAC: Diabetic Retinopathy Analysis Challenge with Ultra-Wide Optical Coherence Tomography Angiography Images** *HAL* [[paper](https://hal.science/hal-05796162)]
- [2026] **Analysis Of The Correlation Between Optical Coherence Tomography Angiography Indices And Blood Examination Results In Myopia** *ESCRS Abstracts* [[paper](https://doi.org/10.82333/84mq-5x62)]
- [2026] **Evaluation Of Microvascular Changes In The Macula After Uneventful Phacoemulsification Surgery Using Optical Coherence Tomography** *ESCRS Abstracts* [[paper](https://doi.org/10.82333/ke8h-aa43)]
- [2026] **Coronary artery distensibility after stent implantation – an in vitro mock artery study based on optical coherence tomography** *Current Directions in Biomedical Engineering* [[paper](https://doi.org/10.1515/cdbme-2026-0116)]
- [2026] **Assessment of Papillary and Macular Vascular Changes After Ranibizumab Injection by Optical Coherence Tomography Angiography in Diabetic Retinopathy** *Journal of the Egyptian Ophthalmological Society* [[paper](https://doi.org/10.4103/ejos.ejos_36_26)]
- [2026] **Layer-specific retinal microvascular redistribution in children with severe adenotonsillar hypertrophy assessed by optical coherence tomography angiography** *BMC Ophthalmology* [[paper](https://doi.org/10.1186/s12886-026-05472-7)]
- [2026] **Optical Coherence Tomography‐Guided Versus Angiography‐Guided Coronary Stent Implantation: An Updated Meta‐Analysis** *Journal of the American Heart Association* [[paper](https://doi.org/10.1161/jaha.124.040308)]
- [2026] **Reflectance Confocal Microscopy and Line-field Confocal Optical Coherence Tomography in Hair Loss: a Systematic Review and a Glossary of Nomenclature** *JAAD International* [[paper](https://doi.org/10.1016/j.jdin.2026.09.014)]
- [2026] **Machine Learning–Based Prediction of Albuminuria in Diabetic Patients Using Retinal Microvascular Metrics on Optical Coherence Tomography Angiography** *Translational Vision Science & Technology* [[paper](https://doi.org/10.1167/tvst.15.10.9)]
- [2026] **Quantitative Optical Coherence Tomography Angiography of Retinal and Choriocapillaris Microvasculature in Central Serous Chorioretinopathy** *Cureus* [[paper](https://doi.org/10.7759/cureus.118543)]
- [2026] **Plaque vulnerability assessed by optical coherence tomography and longitudinal physiological deterioration in intermediate coronary stenosis** *European Heart Journal* [[paper](https://doi.org/10.1093/eurheartj/ehag785.2723)]
- [2026] **Artificial intelligence-based analysis of stent malapposition and expansion from intracoronary optical coherence tomography** *European Heart Journal* [[paper](https://doi.org/10.1093/eurheartj/ehag785.2730)]
- [2026] **Fat attenuation index and plaque characteristics on coronary computed tomography angiography correlation with high-risk plaques identified by optical coherence tomography** *European Heart Journal* [[paper](https://doi.org/10.1093/eurheartj/ehag785.1746)]
- [2026] **Identification of near-infrared spectroscopy-defined lipid content within calcified coronary plaques using optical coherence tomography** *European Heart Journal* [[paper](https://doi.org/10.1093/eurheartj/ehag785.2727)]
- [2026] **Serial bedside retinal optical coherence tomography angiography in sepsis associated circulatory dysfunction** *Intensive Care Medicine Experimental* [[paper](https://doi.org/10.1186/s40635-026-00993-3)]
- [2026] **Systemic Hemodynamics and Optic Nerve Head Microvascular Density in Healthy Adults: An Optical Coherence Tomography Angiography Study** *Research Square* [[paper](https://doi.org/10.21203/rs.3.rs-11191343/v1)]
- [2026] **Correlation of optical coherence tomography and histology in a laser-induced mouse retinal injury model** *Scientific Reports* [[paper](https://doi.org/10.1038/s41598-026-76905-y)]
- [2026] **Longitudinal Optical Coherence Tomography Angiography Assessment of Retinal Microvascular Changes in Patients Receiving Oral Isotretinoin** *Archives of Basic and Clinical Research* [[paper](https://doi.org/10.4274/abcr.2026.26456)]
- [2026] **Deep learning for identifying Alzheimer’s disease and mild cognitive impairment with optical coherence tomography angiography** *British Journal of Ophthalmology* [[paper](https://doi.org/10.1136/bjo-2025-328423)]
- [2026] **Optical coherence tomography-angiography vascular changes in macula following cataract surgery** *International Journal of Research in Medical Sciences* [[paper](https://doi.org/10.18203/2320-6012.ijrms20264179)]
- [2026] **Evaluating the real-world accessibility of open-source deep learning models for retinal vessel segmentation in optical coherence tomography angiography** *Scientific Reports* [[paper](https://doi.org/10.1038/s41598-026-75895-1)]
- [2026] **Utility of Macular Optical Coherence Tomography Angiography in the Follow-Up of Glaucoma Associated with Sturge–Weber Syndrome: A Case Report** *Klinische Monatsblätter für Augenheilkunde* [[paper](https://doi.org/10.1055/a-2988-3151)]
- [2026] **Analysis of quantitative optical coherence tomography angiography parameters after one-stage combined treatment of primary open-angle glaucoma and complicated cataract** *Ophthalmology Reports* [[paper](https://doi.org/10.17816/ov704938)]
- [2026] **Imaging the vessel wall from within: intravascular ultrasound and optical coherence tomography in coronary, carotid, aortic, caval, and intracranial disease** [[paper](https://doi.org/10.13140/rg.2.2.14058.27847)]
- [2026] **Retinal microvascular changes in moyamoya disease and moyamoya syndrome assessed by optical coherence tomography angiography: a systematic review and meta-analysis protocol** [[paper](https://doi.org/10.37766/inplasy2026.10.0123)]
- [2026] **TCT-634 Artificial intelligence-based prediction of study vessel failure from optical coherence tomography in patients with chronic coronary syndrome** *Journal of the American College of Cardiology* [[paper](https://doi.org/10.1016/j.jacc.2026.09.783)]
- [2026] **TCT-1389 Full-vessel coronary plaque burden across vasomotor endotypes: An artificial intelligence-based volumetric optical coherence tomography study** *Journal of the American College of Cardiology* [[paper](https://doi.org/10.1016/j.jacc.2026.09.1644)]
- [2026] **Determinants and Clinical Impact of Direct Stenting in Optical Coherence Tomography-Guided Primary Percutaneous Coronary Intervention for ST-Elevation Myocardial Infarction ― An ATLAS-OCT Substudy ―** *Circulation Journal* [[paper](https://doi.org/10.1253/circj.cj-26-0431)]
- [2026] **TCT-188 Optical Coherence Tomography-Guided Versus Angiography-Guided PCI for Complex Coronary Lesions in Acute Coronary Syndrome: A Meta-Analysis** *Journal of the American College of Cardiology* [[paper](https://doi.org/10.1016/j.jacc.2026.09.263)]
- [2026] **Artificial Intelligence‐Assisted Automated Optical Coherence Tomography Analysis for Percutaneous Coronary Intervention Planning: From Plaque Analysis to Precision Lesion Preparation and Stent Optimization** *Journal of the American Heart Association* [[paper](https://doi.org/10.1161/jaha.126.049590)]
- [2026] **Switching to Faricimab in Patients with Chronic Diabetic Macular Edema Refractory to Previous Anti-VEGF Therapy: Morphological and Functional Outcomes Including Optical Coherence Tomography Angiography Parameters** *Journal of Clinical Medicine* [[paper](https://doi.org/10.3390/jcm15218266)]
- [2026] **TCT-618 The Grand Canal Protocol: Early Feasibility of Optical Coherence Tomography-Guided Dynamic Dissection Assessment for Drug-Coated Balloon Treatment of Large-Vessel De Novo Coronary Lesions** *Journal of the American College of Cardiology* [[paper](https://doi.org/10.1016/j.jacc.2026.09.764)]
- [2026] **Incidental Unilateral Choroidal Osteoma in Middle-aged Woman: A Case Report** *Journal of Nepal Medical Association* [[paper](https://doi.org/10.31729/jnma.v64i303.9691)]
- [2026] **Disentangling and Fusing Neurostructural and Vascular Ageing for Retinal Age Prediction** [[paper](https://arxiv.org/abs/2609.38264)]
- [2026] **An Ultra-Widefield Swept-Source OCTA Dataset and a Polar-Gated Mamba Network for Retinal Vessel Segmentation** [[paper](https://arxiv.org/abs/2609.12574)] [[code](https://github.com/syb1234567/PG-Mamba)]
- [2026] **Retinal OCTA Phenotyping with LLM Reporting for Alzheimer's Disease** [[paper](https://arxiv.org/abs/2609.04689)]
- [2026] **OCTN: Neural OCT Representations for Robot-Guided Precision Intervention** [[paper](https://arxiv.org/abs/2609.06810)]
- [2026] **Optical Coherence Tomography in Diagnosis of Ophthalmology Disease** *MDPI eBooks* [[paper](https://doi.org/10.3390/books978-3-7258-8516-9)]
- [2026] **Artificial intelligence in ophthalmic optical coherence tomography angiography: a bibliometric analysis** *International Journal of Ophthalmology* [[paper](https://doi.org/10.18240/ijo.2026.10.19)]
- [2026] **Retinal optical coherence tomography angiography as a bedside guide for perioperative resuscitation** *Scientific Reports* [[paper](https://doi.org/10.1038/s41598-026-53141-y)]
- [2026] **Widefield optical coherence tomography angiography of fellow eyes in patients with Coats Disease** *Graefe s Archive for Clinical and Experimental Ophthalmology* [[paper](https://doi.org/10.1007/s00417-026-07494-9)]
- [2026] **Interpretable Automated Detection and Measurement of Dome-Shaped Macula on Optical Coherence Tomography** *medRxiv* [[paper](https://doi.org/10.64898/2026.09.28.26356190)]
- [2026] **Optical coherence tomography angiography (OCTA) assessing microvascular and macrovascular health in healthy octogenarians** *GeroScience* [[paper](https://doi.org/10.1007/s11357-026-02502-6)]
- [2026] **A328 Neuro optical coherence tomography for image-guided endovascular treatment of cerebral aneurysms** *Journal of NeuroInterventional Surgery* [[paper](https://doi.org/10.1136/jnis-2026-esmint.186)]
- [2026] **Resistance of iris vascular structure to obesity: an anterior segment optical coherence tomography angiography study** *International Ophthalmology* [[paper](https://doi.org/10.1007/s10792-026-04268-4)]
- [2026] **Effect of oral contraceptive pills on retinal vascularity using optical coherence tomography angiography** *Fayoum University Medical Journal/Fayoum University Medical Journal * [[paper](https://doi.org/10.21608/fumj.2026.439840.1658)]
- [2026] **Retinal Optical Coherence Tomography-Angiography and Longitudinal Changes in Cognition and Cerebral Small Vessel Disease** *Neurology* [[paper](https://doi.org/10.1212/wnl.0000000000218502)]
- [2026] **Influence of Refraction on Widefield Retinal and Choroidal Vascular Metrics in Optical Coherence Tomography Angiography in a Caucasian Population** *Translational Vision Science & Technology* [[paper](https://doi.org/10.1167/tvst.15.9.20)]
- [2026] **Near real-time multi-class segmentation for intravascular optical coherence tomography using knowledge distillation** *European Heart Journal - Digital Health* [[paper](https://doi.org/10.1093/ehjdh/ztag138)]
- [2026] **Retinal optical coherence tomography angiography findings in the new- onset migraine patients: a prospective case-control study** *BMC Ophthalmology* [[paper](https://doi.org/10.1186/s12886-026-05195-9)]
- [2026] **Layer-specific retinal remodeling after epiretinal membrane surgery assessed with ultra-widefield optical coherence tomography** *AJO International* [[paper](https://doi.org/10.1016/j.ajoint.2026.100317)]
- [2026] **Peripheral inner retinal dimples observed on ultrawide field optical coherence tomography angiography in X-linked retinoschisis** *American Journal of Ophthalmology Case Reports* [[paper](https://doi.org/10.1016/j.ajoc.2026.102671)]
- [2026] **Radial artery characteristics before and after intra-arterial administration of nitroglycerin and verapamil: an optical coherence tomography study** *Frontiers in Medicine* [[paper](https://doi.org/10.3389/fmed.2026.1896387)]
- [2026] **Optical Coherence Tomography Angiography Findings in Patients with New-Onset Type 2 Diabetes and No Signs of Diabetic Retinopathy** *Czech and Slovak Ophthalmology* [[paper](https://doi.org/10.31348/2026/32)]
- [2026] **Macular microvasculature in unilateral amblyopia: A paired-eye optical coherence tomography angiography comparison of anisometropic and strabismic subtypes** *Photodiagnosis and Photodynamic Therapy* [[paper](https://doi.org/10.1016/j.pdpdt.2026.105650)]
- [2026] **Real‐World External Validation of Artificial Intelligence‐Based Full‐Vessel Segmentation for Intracoronary Optical Coherence Tomography** *Journal of the American Heart Association* [[paper](https://doi.org/10.1161/jaha.125.049353)]
- [2026] **Comparing coronary angiography, intravascular ultrasound, and optical coherence tomography for percutaneous coronary intervention: A network meta-analysis** *Radiography* [[paper](https://doi.org/10.1016/j.radi.2026.103565)]
- [2026] **Data-efficient transformer model for retinal artery-vein segmentation in landmark-deficient Optical Coherence Tomography Angiography** *Ophthalmology Science* [[paper](https://doi.org/10.1016/j.xops.2026.101416)]
- [2026] **Chronic Spontaneous Coronary Artery Dissection: A Case Report Utilizing Coronary Physiology and Optical Coherence Tomography for Diagnosis and Management** *Catheterization and Cardiovascular Interventions* [[paper](https://doi.org/10.1002/ccd.70888)]
- [2026] **Automation of the Analysis of Morphometric Characteristics of the Human Eye Fundus Based on Optical Coherence Tomography Angiography Data. Basic Problems and Results** *Lecture notes in computer science* [[paper](https://doi.org/10.1007/978-3-032-39382-1_38)]
- [2026] **Bimodal diagnosis of venous congestion in skin flaps after facelift: data of laser Doppler flowmetry and optical coherence tomography angiography** *Plastic Surgery and Aesthetic Medicine* [[paper](https://doi.org/10.17116/plast.hirurgia20260318)]
- [2026] **Sleep-inflammation-coronary plaque phenotype axis: clinical validation and inflammation-mediated mechanisms based on optical coherence tomography** *老年心脏病学杂志：英文版* [[paper](https://doi.org/10.26599/1671-5411.2026.09.002)]
- [2026] **Results of optical coherence tomography angiography of the central retinal zone in patients with chronic heart failure with preserved ejection fraction** *Russian Ophthalmological Journal* [[paper](https://doi.org/10.21516/2072-0076-2026-19-3-70-78)]
- [2026] **Subclinical Retinal Microvascular Alterations In Systemic Lupus Erythematosus Detected By Optical Coherence Tomography Angiography: A Prospective Observational Study** *The Annals of Internal Medicine* [[paper](https://doi.org/10.52338/taoim.2026.6095)]
- [2026] **In Defense of OCTA: The Reconstruction-Utility Gap in OCT-to-OCTA Synthesis** [[paper](https://arxiv.org/abs/2608.15626)]
- [2026] **Coronary stenosis in Fabry disease with optical coherence tomography imaging presentation: a case report** *European Heart Journal - Case Reports* [[paper](https://doi.org/10.1093/ehjcr/ytag652)]
- [2026] **Increased choriocapillaris non-perfusion in pediatric hypertension assessed by optical coherence tomography angiography(OCTA)** *BMC Ophthalmology* [[paper](https://doi.org/10.1186/s12886-026-05269-8)]
- [2026] **Subtype-Specific Macular Microvascular Changes in Accommodative Esotropia Assessed by Optical Coherence Tomography Angiography** *Investigative Ophthalmology & Visual Science* [[paper](https://doi.org/10.1167/iovs.67.10.68)]
- [2026] **Beyond Blood Flow: Optical Coherence Tomography Angiography in Uveitis: From Vascular Imaging to Quantitative Biomarkers** *Preprints.org* [[paper](https://doi.org/10.20944/preprints202608.2178.v1)]
- [2026] **Novel Quantitative Metrics for Foveal Hypoplasia Derived from Optical Coherence Tomography Angiography Using AngioTool** *Journal of Clinical Medicine* [[paper](https://doi.org/10.3390/jcm15176724)]
- [2026] **Optical Coherence Tomography Angiography in Pediatric Myopia and Amblyopia: A Review of Clinical Applications, Microvascular Biomarkers, and Treatment Monitoring** *Current Medical Imaging Formerly Current Medical Imaging Reviews* [[paper](https://doi.org/10.2174/0115734056490478260821115658)]
- [2026] **Clinical Spectrum of Exudative Age-Related Macular Degeneration on Optical Coherence Tomography and Optical Coherence Tomography Angiography** *IntechOpen eBooks* [[paper](https://doi.org/10.5772/intechopen.1017198)]
- [2026] **Role of Optical Coherence Tomography in Pachychoroid Spectrum Diseases** *IntechOpen eBooks* [[paper](https://doi.org/10.5772/intechopen.1017541)]
- [2026] **Optical coherence tomography angiography: A practical toolkit for understanding, interpreting, and applying optical coherence tomography angiography in clinical practice** *Odisha Journal of Ophthalmology* [[paper](https://doi.org/10.4103/odjo.odjo_24_26)]
- [2026] **ReMoE: Report-Guided Mixture-of-Experts for Multimodal OCT/OCTA Anomaly Detection** [[paper](https://arxiv.org/abs/2607.29039)]
- [2026] **Advances in Few-Mode Optical Coherence Tomography** *PolyPublie (École Polytechnique de Montréal)* [[paper](https://publications.polymtl.ca/76546/)]
- [2026] **Clinical Value of Optical Coherence Tomography in Craniopharyngioma** *Cancers* [[paper](https://doi.org/10.3390/cancers18061030)]
- [2026] **Predicting polyvascular disease with optical coherence tomography angiography and/or optical coherence tomography** *BMC Cardiovascular Disorders* [[paper](https://doi.org/10.1186/s12872-026-05650-x)]
- [2026] **Optical Coherence Tomography and Optical Coherence Tomography–Angiography Chronic Changes in End-Stage Renal Disease: A Systematic Review** *Diagnostics* [[paper](https://doi.org/10.3390/diagnostics16030459)]
- [2026] **Early detection of retinal changes in children with diabetes without retinopathy using optical coherence tomography and optical coherence tomography angiography** *Scientific Reports* [[paper](https://doi.org/10.1038/s41598-025-31609-7)]
- [2026] **Tracking neurodegeneration in multiple sclerosis: the role of optical coherence tomography, optical coherence tomography angiography, and artificial intelligence-based imaging** *Advanced Neurology* [[paper](https://doi.org/10.36922/an025440106)]
- [2026] **Optical Coherence Tomography, Line‐Field Confocal Optical Coherence Tomography, and Reflectance Confocal Microscopy in the Diagnosis of Actinic Cheilitis** *Dermatologic Therapy* [[paper](https://doi.org/10.1155/dth/3702945)]
- [2026] **Optical coherence tomography angiography: Principles and applications** *Handbook of clinical neurology* [[paper](https://doi.org/10.1016/b978-0-443-22212-2.00002-1)]
- [2026] **Early effects of latanoprostene bunod on optical coherence tomography and optical coherence tomography angiography in glaucoma and ocular hypertension** *Turkish journal of clinical and experimental ophthalmology.* [[paper](https://doi.org/10.37844/tj-ceo.2026.21.12)]
- [2026] **Comparison between Optical Coherence Tomography and Optical Coherence Tomography Angiography in Patients with Age Related Macular Degeneration** *The Egyptian Journal of Hospital Medicine* [[paper](https://doi.org/10.21608/ejhm.2026.481076)]

##### 2025

- [2025] **Therapeutic approaches to diabetic macular edema assessed using optical coherence tomography and optical coherence tomography angiography** *International Journal of Ophthalmology* [[paper](https://doi.org/10.18240/ijo.2026.01.20)]
- [2025] **Optical coherence tomography angiography findings in ADHD** *BMC Ophthalmology* [[paper](https://doi.org/10.1186/s12886-025-04552-4)]
- [2025] **Optical Coherence Tomography in Acute Coronary Syndromes** *Reviews in Cardiovascular Medicine* [[paper](https://doi.org/10.31083/rcm43321)]
- [2025] **Clinical Applications of Optical Coherence Tomography and Optical Coherence Tomography Angiography in Uveal Melanoma: A Narrative Review** *Diagnostics* [[paper](https://doi.org/10.3390/diagnostics15192421)]
- [2025] **Optical Coherence Tomography- and Optical Coherence Tomography Angiography-Based Evaluation in Treatment-Naïve Non-Exudative Macular Neovascularization** *Journal of Clinical Medicine* [[paper](https://doi.org/10.3390/jcm14186375)]
- [2025] **En Face Optical Coherence Tomography and Optical Coherence Tomography Angiography for the Diagnosis and Monitoring of Syphilitic Posterior Placoid Chorioretinopathy** *Journal of VitreoRetinal Diseases* [[paper](https://doi.org/10.1177/24741264251358634)]
- [2025] **Optical coherence tomography and optical coherence tomography angiography in systemic disease** *Taiwan Journal of Ophthalmology* [[paper](https://doi.org/10.4103/tjo.tjo-d-25-00053)]
- [2025] **Advancing optical coherence tomography angiography to the clinic** *Taiwan Journal of Ophthalmology* [[paper](https://doi.org/10.4103/tjo.tjo-d-25-00080)]
- [2025] **Optical coherence tomography (OCT) and optical coherence tomography angiography (OCTA) for assessing thyroid-associated ophthalmopathy activity** *Photodiagnosis and Photodynamic Therapy* [[paper](https://doi.org/10.1016/j.pdpdt.2025.104578)]
- [2025] **Optical coherence tomography angiography compared with optical coherence tomography for detection of glaucoma progression with high myopia** *Scientific Reports* [[paper](https://doi.org/10.1038/s41598-025-91880-6)]
- [2025] **Terminology of optical coherence tomography angiography metrics** *Fyodorov journal of ophthalmic surgery* [[paper](https://doi.org/10.25276/0235-4160-2025-1-82-86)]
- [2025] **Swept-Source Optical Coherence Tomography and Optical Coherence Tomography Angiography Findings in Patients with Solar Retinopathy** *Beyoglu Eye Journal* [[paper](https://doi.org/10.14744/bej.2025.93206)]
- [2025] **Optical coherence tomography and optical coherence tomography angiography findings in pseudoexfoliation syndrome and pseudoexfoliative glaucoma** [[paper](https://doi.org/10.71008/ebyu.thesis.2025.126)]
- [2025] **Use of vibrational optical coherence tomography in dermatology** *International Conference on Dermatology & Skincare* [[paper](https://doi.org/10.59462/jshc.c1.102)]

##### 2024

- [2024] **Evaluation of optical coherence tomography and optical coherence tomography angiography findings of fibromyalgia** *International Ophthalmology* [[paper](https://doi.org/10.1007/s10792-024-03363-8)]
- [2024] **Optical Coherence Tomography and Optical Coherence Tomography Angiography Biomarkers in Diabetic Retinopathy** *IntechOpen eBooks* [[paper](https://doi.org/10.5772/intechopen.1007953)]
- [2024] **Evaluation of the retina and optic discs of patients with chronic and episodic migraine using optical coherence tomography and optical coherence tomography angiography** *Neurology Asia* [[paper](https://doi.org/10.54029/2024kxm)]
- [2024] **Optical Coherence Tomography and Optical Coherence Tomography Angiography in Optic Nerve Disorders** *Güncel Retina Dergisi (Current Retina Journal)* [[paper](https://doi.org/10.37783/crj-0454)]
- [2024] **Optical coherence tomography angiography in cardiovascular disease** *Progress in Cardiovascular Diseases* [[paper](https://doi.org/10.1016/j.pcad.2024.10.011)]
- [2024] **Tomographie par cohérence optique angiographie papillaire au cours des neuropathies optiques** *La Tunisie Médicale* [[paper](https://doi.org/10.62438/tunismed.v102i10.4986)]
- [2024] **Alterations in optical coherence tomography and optical coherence tomography angiography findings in children with partial biotinidase deficiency** *Journal of Pediatric Endocrinology and Metabolism* [[paper](https://doi.org/10.1515/jpem-2024-0261)]
- [2024] **Optical coherence tomography to guide percutaneous coronary intervention** *EuroIntervention* [[paper](https://doi.org/10.4244/eij-d-23-00912)]
- [2024] **Optical coherence tomography angiography of the retina and choroid in systemic diseases** *Progress in Retinal and Eye Research* [[paper](https://doi.org/10.1016/j.preteyeres.2024.101292)]
- [2024] **Optical Coherence Tomography and Optical Coherence Tomography-Angiography** *Springer eBooks* [[paper](https://doi.org/10.1007/978-981-97-0138-4_28)]
- [2024] **Unveiling the Optical Coherence Tomography Angiography Artifacts** *Delhi Journal of Ophthalmology* [[paper](https://doi.org/10.4103/dljo.dljo_60_24)]
- [2024] **Optical Coherence Tomography of Ocular Diseases** *CRC Press eBooks* [[paper](https://doi.org/10.1201/9781003525455)]
- [2024] **Optical Coherence Tomography Angiography of the Eye** *CRC Press eBooks* [[paper](https://doi.org/10.1201/9781003525448)]
- [2024] **Optical Coherence Tomography Angiography Overview** *CRC Press eBooks* [[paper](https://dx.doi.org/10.1201/9781003525431-1)]
- [2024] **Artifacts in Optical Coherence Tomography Angiography** *CRC Press eBooks* [[paper](https://dx.doi.org/10.1201/9781003525448-6)]
- [2024] **Optical Coherence Tomography Angiography (OCT-A)** *Definitions* [[paper](https://dx.doi.org/10.32388/w2ytv7)]
- [2024] **Optical Coherence Tomography Angiography Technology** *CRC Press eBooks* [[paper](https://dx.doi.org/10.1201/9781003525431-2)]
- [2024] **Optical Coherence Tomography Systems for Angiography** *CRC Press eBooks* [[paper](https://dx.doi.org/10.1201/9781003525448-2)]
- [2024] **Optical Coherence Tomography Angiography Algorithms** *CRC Press eBooks* [[paper](https://dx.doi.org/10.1201/9781003525448-3)]
- [2024] **Analysis of retinal and choroidal microvascular changes using optical coherence tomography and optical coherence tomography angiography in patients with acute leukemia** *Graefe s Archive for Clinical and Experimental Ophthalmology* [[paper](https://doi.org/10.1007/s00417-024-06504-y)]
- [2024] **Optical Coherence Tomography Angiography Imaging With Topcon's One-Micrometer Wavelength Swept Source Optical Coherence Tomography** *CRC Press eBooks* [[paper](https://dx.doi.org/10.1201/9781003525448-11)]
- [2024] **Improved accuracy of spectral-domain optical coherence tomography and optical coherence tomography angiography for monitoring myopic macular neovascularisation activity** *British Journal of Ophthalmology* [[paper](https://doi.org/10.1136/bjo-2023-323374)]
- [2024] **Using optical coherence tomography and optical coherence tomography angiography to delineate neurovascular homeostasis in migraine: a review** *Frontiers in Neuroscience* [[paper](https://doi.org/10.3389/fnins.2024.1376282)]
- [2024] **The Role of Optical Coherence Tomography Angiography in Glaucoma** *Seminars in Ophthalmology* [[paper](https://doi.org/10.1080/08820538.2024.2343049)]
- [2024] **Terminology of quantitative optical coherence tomography angiography metrics** *Russian Annals of Ophthalmology* [[paper](https://doi.org/10.17116/oftalma2024140031117)]
- [2024] **Optical coherence tomography and optical coherence tomography angiography findings in optic nerve hypoplasia and their relationships with visual acuity** *Scientific Reports* [[paper](https://doi.org/10.1038/s41598-024-57118-7)]
- [2024] **Optical coherence tomography angiography in diabetic retinopathy: A major review** *Survey of Ophthalmology* [[paper](https://doi.org/10.1016/j.survophthal.2024.03.004)]
- [2024] **Aflibercept combined with triamcinolone acetonide in the treatment of diabetic macular edema: optical coherence tomography and optical coherence tomography angiography** *International Journal of Ophthalmology* [[paper](https://dx.doi.org/10.18240/ijo.2024.04.10)]
- [2024] **Optical Coherence Tomography Angiography as a Diagnostic Tool for Diabetic Retinopathy** *Diagnostics* [[paper](https://doi.org/10.3390/diagnostics14030326)]
- [2024] **OCTA-500: A retinal dataset for optical coherence tomography angiography study** *Medical Image Analysis* [[paper](https://arxiv.org/abs/2012.07261)]
- [2024] **Optical coherence tomography angiography in glaucoma** *Clinical and Experimental Optometry* [[paper](https://doi.org/10.1080/08164622.2024.2306963)]
- [2024] **Optical coherence tomography imaging of the peripheral retina** *Saudi Journal of Ophthalmology* [[paper](https://doi.org/10.4103/sjopt.sjopt_176_23)]
- [2024] **Pulsar Perimetry, Optical Coherence Tomography, And Optical Coherence Tomography Angiography In Diagnosing Pre-Perimetric And Perimetric Glaucoma** *ESCRS Abstracts* [[paper](https://doi.org/10.82333/06yq-x920)]

##### 2023

- [2023] **Imaging in uveitis: use of optical coherence tomography and optical coherence tomography angiography in posterior uveitis** *Research Publications (Maastricht University)* [[paper](https://dx.doi.org/10.26481/dis.20240116aa)]
- [2023] **Optical Coherence Tomography vs Optical Coherence Tomography Angiography in the Differential Diagnosis of Choroidal and Vitreoretinal Diseases** *BENTHAM SCIENCE PUBLISHERS eBooks* [[paper](https://dx.doi.org/10.2174/9789815124095123010006)]
- [2023] **Principles of Optical Coherence Tomography Angiography in Ophthalmology** *BENTHAM SCIENCE PUBLISHERS eBooks* [[paper](https://dx.doi.org/10.2174/9789815124095123010004)]
- [2023] **The Latest Updates in Swept-Source Optical Coherence Tomography Angiography** *Diagnostics* [[paper](https://doi.org/10.3390/diagnostics14010047)]
- [2023] **Optical coherence tomography with angiography in the diagnosis of Alzheimer’s disease** *Russian Military Medical Academy Reports* [[paper](https://doi.org/10.17816/rmmar492301)]
- [2023] **Retinal blood flow speed quantification at the capillary level using temporal autocorrelation fitting OCTA** [[paper](https://arxiv.org/abs/2302.11612)]

##### 2022

- [2022] **OMSN and FAROS: OCTA Microstructure Segmentation Network and Fully Annotated Retinal OCTA Segmentation Dataset** *https://doi.org/10.1016/j.imed.2025.05.008* [[paper](https://arxiv.org/abs/2212.13059)]

##### 2020

- [2020] **ROSE: A Retinal OCT - Angiography Vessel Segmentation Dataset and New Model** [[paper](https://arxiv.org/abs/2007.05201)]

[⬆ Back to top](#paper-list)

#### Polarisations-sensitive OCT (PS-OCT)

##### 2026

- [2026] **Constrained Geometric Approach for Robust Local Optic Axis Estimation with Single Input Polarization Sensitive Optical Coherence Tomography** *bioRxiv (Cold Spring Harbor Laboratory)* [[paper](https://doi.org/10.64898/2026.11.13.766340)]
- [2026] **Scleral Birefringence in Central Serous Chorioretinopathy by Polarization-Sensitive Optical Coherence Tomography** *Ophthalmology Science* [[paper](https://doi.org/10.1016/j.xops.2026.101444)]
- [2026] **A 10-μm isotropic whole-brain PS-OCT dataset with a paired 9.4-T MRI subset in mice** *Zenodo (CERN European Organization for Nuclear Research)* [[paper](https://doi.org/10.5281/zenodo.23530830)]
- [2026] **Retardance2Retardance: unsupervised denoising for polarization-sensitive optical coherence tomography** *Biomedical Optics Express* [[paper](https://doi.org/10.1364/boe.611507)]
- [2026] **Deep-learning-aided sarcoma biopsy guidance using forward-view endoscopic optical coherence tomography** *Biomedical Optics Express* [[paper](https://doi.org/10.1364/boe.613595)]
- [2026] **Exploration of structural optic nerve changes in mouse models of retinal and neuronal degeneration with optical coherence tomography** *Biomedical Optics Express* [[paper](https://doi.org/10.1364/boe.608133)]
- [2026] **Airway smooth muscle detection through endobronchial polarization sensitive optical coherence tomography** *European Respiratory Journal* [[paper](https://doi.org/10.1183/13993003.congress-2026.pa3164)]

##### 2025

- [2025] **Polarization-Sensitive Module for Optical Coherence Tomography Instruments** [[paper](https://arxiv.org/abs/2511.11274)]
- [2025] **Simplifying polarization-sensitive optical coherence tomography** *Polarized Light and Optical Angular Momentum for Biomedical Diagnostics* [[paper](https://doi.org/10.1117/12.3052813)]

[⬆ Back to top](#paper-list)

#### Full-Field & hochauflösendes OCT

##### 2026

- [2026] **Detection of Abnormalities in the RPE in Long-Chain 3-Hydroxyacyl-CoA Dehydrogenase Deficiency Chorioretinopathy Using Optical Coherence Tomography–Derived Optical Attenuation Coefficients** *Investigative Ophthalmology & Visual Science* [[paper](https://doi.org/10.1167/iovs.67.13.21)]
- [2026] **ASO Visual Abstract: Full-field Optical Coherence Tomography for Immediate Analysis of Prostate Biopsy Cores: A new Step Towards Real-time Cancer Diagnosis** *Annals of Surgical Oncology* [[paper](https://doi.org/10.1245/s10434-026-20857-0)]
- [2026] **High resolution multi-depth quantification of the retinal nerve fiber layer** *Scientific Reports* [[paper](https://doi.org/10.1038/s41598-026-78810-w)]
- [2026] **Laser-Induced Optical Breakdown for Melasma and Photoaging: Molecular Mechanisms, Optical Biopsy Assessment, and Emerging Nanozyme-Based Adjuncts; A Systematic Review** *Preprints.org* [[paper](https://doi.org/10.20944/preprints202611.0337.v1)]
- [2026] **Digital confocal imaging in holographic optical coherence tomography at high space-bandwidth product** [[paper](https://arxiv.org/abs/2610.06566)]
- [2026] **Spatial coherence governs the resolution–signal trade-off and aberration tolerance in full-field optical coherence tomography** *Optics Express* [[paper](https://doi.org/10.1364/oe.613800)]
- [2026] **Cross-Sectional and En Face Optical Coherence Tomography of Outer Retinal Morphological Changes Following Retinal Detachment Repair** *Vision* [[paper](https://doi.org/10.3390/vision10040074)]
- [2026] **Label-free volumetric dynamic atlas of fresh mouse organs using dynamic full-field optical coherence tomography** *bioRxiv (Cold Spring Harbor Laboratory)* [[paper](https://doi.org/10.64898/2026.10.28.762177)]
- [2026] **Visible-light optical coherence tomography** *OHSU Digital Commons* [[paper](https://doi.org/10.6083/bpxhc44893)]

##### 2025

- [2025] **Visible-light optical coherence tomography and its applications** *Neurophotonics* [[paper](https://doi.org/10.1117/1.nph.12.2.020601)]

##### 2024

- [2024] **Clinical Utility of Optical Coherence Tomography in Ophthalmology** *MDPI eBooks* [[paper](https://doi.org/10.3390/books978-3-7258-2540-0)]
- [2024] **Implementation of optical coherence tomography in retinopathy of prematurity screening** *Current Opinion in Ophthalmology* [[paper](https://doi.org/10.1097/icu.0000000000001030)]

[⬆ Back to top](#paper-list)

#### Deep Learning & KI-Bildanalyse

##### 2026

- [2026] **CLIFO: A clinically guided foundation model for multi-level analysis of retinal optical coherence tomography** [[paper](https://arxiv.org/abs/2612.05558)] [[code](https://github.com/j-morano/CLIFO)]
- [2026] **PREDICTIVE OPTICAL COHERENCE TOMOGRAPHY BIOMARKERS OF RETINAL CHANGES AND VISUAL OUTCOMES IN SILICONE OIL ENDOTAMPONADE IDENTIFIED BY ARTIFICIAL INTELLIGENCE.** *Open Access CRIS of the University of Bern* [[paper](https://doi.org/10.48620/100258)]
- [2026] **CNN-Based Retinal OCT Classification: Research Gap Analysis and a From-Scratch Baseline, ED126-A** [[paper](https://arxiv.org/abs/2611.02114)]
- [2026] **Multi-class classification of central and non-central geographic atrophy using optical coherence tomography** *Experimental Biology and Medicine* [[paper](https://doi.org/10.3389/ebm.2026.11213)]
- [2026] **Robust and Sustainable Vision Transformer in Retinal Optical Coherence Tomography Diseases Classification** *Lecture notes in networks and systems* [[paper](https://doi.org/10.1007/978-3-032-36005-2_17)]
- [2026] **Deep learning detection of retinal detachment: Optical coherence tomography staging and estimation of duration of macular detachment** *German Medical Science (German Research Foundation)* [[paper](https://doi.org/10.3205/26vnda16)]
- [2026] **Applying artificial intelligence to optical coherence tomography for detection and subtyping of basal cell carcinoma** *JDDG Journal der Deutschen Dermatologischen Gesellschaft* [[paper](https://doi.org/10.1111/ddg.70571)]
- [2026] **Optical coherence tomography for surgical margin assessment of soft-tissue sarcomas of the extremities and trunk** *Frontiers in Oncology* [[paper](https://doi.org/10.3389/fonc.2026.1911225)]
- [2026] **Differentiable Inverse Rendering Recovers Intrinsic Properties from Intravascular Optical Coherence Tomography** [[paper](https://arxiv.org/abs/2611.12686)]
- [2026] **Conditional Diffusion-Based Proxy Representation Recovery for BCVA Prediction with Missing SLO Modality** [[paper](https://arxiv.org/abs/2611.11326)]
- [2026] **Supplementary document for SRL-OCT: Spatial-Redundancy Learning for Self-Supervised and Rapid Denoising of Optical Coherence Tomography - 8097846.pdf** *Figshare* [[paper](https://doi.org/10.6084/m9.figshare.34789086)]
- [2026] **Anatomically Normalized Macular OCT Thickness Maps for Neurodegenerative Disease Classification: A Model Benchmark** [[paper](https://arxiv.org/abs/2611.40892)]
- [2026] **EyeDiT: Anatomy-Grounded Multi-Modal Eye Generation and Simulation** [[paper](https://arxiv.org/abs/2611.23670)] [[project](https://lyhan12.github.io/eyedit)]
- [2026] **AA-OCTSeg: An Anatomy-Aware Framework for Cross-Device Optical Coherence Tomography Segmentation** [[paper](https://arxiv.org/abs/2611.40119)]
- [2026] **International Multi-Centre Validation of Unsupervised Domain Adaptation for Precise Discrimination between Normal and Abnormal Retinal Development** [[paper](https://arxiv.org/abs/2610.21719)]
- [2026] **Expandable Modality Experts for Medical Vision-Language Learning** [[paper](https://arxiv.org/abs/2610.29881)]
- [2026] **Optical Coherence Tomography for Quantitative Point‐of‐Care Ear Imaging** *The Laryngoscope* [[paper](https://doi.org/10.1002/lary.70994)]
- [2026] **Automated segmentation and clinical characterization of layered plaque in intracoronary optical coherence tomography** *IJC Heart & Vasculature* [[paper](https://doi.org/10.1016/j.ijcha.2026.102025)]
- [2026] **Paired Fundus and Optical Coherence Tomography Dataset for Neovascular Age-related Macular Degeneration** *Scientific Data* [[paper](https://doi.org/10.1038/s41597-026-08577-2)]
- [2026] **Automated deep learning-based comprehensive assessment of stent in intravascular optical coherence tomography** *Biomedical Signal Processing and Control* [[paper](https://doi.org/10.1016/j.bspc.2026.111643)]
- [2026] **Diagnostic Contribution of Endobronchial Optical Coherence Tomography in the Multidisciplinary Diagnosis of Interstitial Lung Disease** *CHEST Journal* [[paper](https://doi.org/10.1016/j.chest.2026.10.018)]
- [2026] **Optical Coherence Tomography and Deep Learning for Automated Oocyte Detection in Opaque Follicular Fluid** *Optics Continuum* [[paper](https://doi.org/10.1364/optcon.615110)]
- [2026] **LRRNet: A lightweight region-refined network for retinal disease classification from optical coherence tomography** *Optics & Laser Technology* [[paper](https://doi.org/10.1016/j.optlastec.2026.116590)]
- [2026] **Automated retinal disease classification from optical coherence tomography images using deep learning** *International Journal of Retina and Vitreous* [[paper](https://doi.org/10.1186/s40942-026-00929-9)]
- [2026] **Optical Characterization of Gram‐Positive and Gram‐Negative Biofilms Using Swept‐Source Optical Coherence Tomography and Deep Learning** *Journal of Biophotonics* [[paper](https://doi.org/10.1002/jbio.70372)]
- [2026] **A robust lightweight deep learning network with deformable convolutions for efficient segmentation of optical coherence tomography images** *Frontiers in Digital Health* [[paper](https://doi.org/10.3389/fdgth.2026.1892323)]
- [2026] **Hyperreflective Focuses as a Biomarker of Optical Coherence Tomography in Retinal Diseases: Pathogenesis, Visualization, and Clinical Significance** *Ophthalmology in Russia* [[paper](https://doi.org/10.18008/1816-5095-2026-3-573-582)]
- [2026] **Enhanced Glaucoma Classification on Optical Coherence Tomography Images via Modified Neural Network Architecture** *Lecture notes in electrical engineering* [[paper](https://doi.org/10.1007/978-981-92-1243-9_28)]
- [2026] **Learning Pathology-Sensitive Representations for Unsupervised Retinal OCT Anomaly Detection** [[paper](https://arxiv.org/abs/2610.33143)]
- [2026] **Fully-Automated Multi-Modal Registration of Timelapse Zebrafish OCT+LS Images** [[paper](https://arxiv.org/abs/2610.33256)]
- [2026] **Compression of Vision Foundation Models for Retinal OCT via Growing-Neural-Gas Codebooks and Graph-Guided Masked Image Modeling** [[paper](https://arxiv.org/abs/2610.33340)]
- [2026] **Low-rank MERA Decomposition of 3D OCT Image Volume for Compression, Denoising, Feature Extraction and Diagnosis of Retinal Diseases** [[paper](https://arxiv.org/abs/2610.35271)]
- [2026] **SRL-OCT: Spatial-Redundancy Learning for Self-Supervised and Rapid Denoising of Optical Coherence Tomography** *Biomedical Optics Express* [[paper](https://doi.org/10.1364/boe.615469)]
- [2026] **Analysis code, models and verification data for "Explainability profiles of DenseNet201 and EfficientNet-B4 in retinal optical coherence tomography"** *Zenodo (CERN European Organization for Nuclear Research)* [[paper](https://doi.org/10.5281/zenodo.23668977)]
- [2026] **TCT-908 Deep Learning for Automated Classification of Stent Edge Dissection on Intracoronary Optical Coherence Tomography** *Journal of the American College of Cardiology* [[paper](https://doi.org/10.1016/j.jacc.2026.09.1110)]
- [2026] **Optical coherence tomography-based evaluation of age-related macular degeneration** *Bioinformation* [[paper](https://doi.org/10.6026/973206300226315)]
- [2026] **A Hybrid Vgg19–Xgboost Adaptive Transfer Learning Framework for High-Accuracy Multiclass Retinal Disease Classification Using Optical Coherence Tomography** *International Journal of Medical Toxicology and Forensic Medicine* [[paper](https://journals.sbmu.ac.ir/ijmtfm/article/view/53260)]
- [2026] **Posterior staphyloma - occurrence, classification, diagnostics and therapeutic options** *OphthaTherapy Therapies in Ophthalmology* [[paper](https://doi.org/10.24292/01.ot.250926)]
- [2026] **OCT-Based Artificial Intelligence in Epiretinal Membrane: A Scoping Review of Current Evidence and Validation Gaps** *Open Science Framework* [[paper](https://doi.org/10.17605/osf.io/5zacs)]
- [2026] **Weld seam position sensing of laser stake welded T-joints using plasma voltage signals** *Science and Technology of Welding & Joining* [[paper](https://doi.org/10.1177/13621718261480433)]
- [2026] **ARCOS: Zero-shot Boundary Localization for Corneal Layer Segmentation Across Optical Coherence Tomography Devices** [[paper](https://arxiv.org/abs/2609.03668)]
- [2026] **Comparative Study On Optical Coherence Tomography (OCT) Retinal Disease Segmentation** *Journal of Hillside College of Engineering* [[paper](https://doi.org/10.3126/jhce.v1i1.100223)]
- [2026] **Classification of Retinal Diseases Based on Optical Coherence Tomography Images Using Transfer Learning** *CRC Press eBooks* [[paper](https://doi.org/10.1201/9781042017546-60)]
- [2026] **Diagnostic Performance of a Novel Optical Coherence Tomography–Derived Fractional Flow Reserve: A Prospective Multicenter Study** *MedComm* [[paper](https://doi.org/10.1002/mco2.71015)]
- [2026] **Artificial Intelligence in Optical Coherence Tomography‐Based Ophthalmic Imaging: From Automated Diagnosis to Personalized Disease Monitoring** *Eye & ENT Research* [[paper](https://doi.org/10.1002/eer3.70060)]
- [2026] **CDBA-RetNet: an attention-enhanced deep learning framework for retinal disease classification based on optical coherence tomography images** *Biomedical Optics Express* [[paper](https://doi.org/10.1364/boe.608341)]
- [2026] **Automated 2D and 3D Segmentation of AMD and DME Lesions in OCT** [[paper](https://arxiv.org/abs/2608.27095)]
- [2026] **Co-Annotator: Expert-Distilled ViT and VLM for Visual and Documentation Guidance in Age-Related Macular Degeneration** *https://doi.org/10.1145/3830398.3830722* [[paper](https://arxiv.org/abs/2608.30352)]
- [2026] **Investigating visual field measurements on perimetry and ganglion cell complex on optical coherence tomography in patients with suprasellar tumours** *Journal of the Colleges of Medicine of South Africa* [[paper](https://doi.org/10.4102/jcmsa.v4i1.380)]
- [2026] **High-speed volumetric amplitude-spectrum dynamic optical coherence tomography by neural network with multi-burst scanning** [[paper](https://arxiv.org/abs/2608.09171)]
- [2026] **Algorithmic statistics of retinal images** [[paper](https://arxiv.org/abs/2608.09989)]
- [2026] **RetiWave-Mamba: A Dual-Stream Network for Retinal Disease Detection based on Multi-scale Context and Feature-Adaptive Mamba Projection** [[paper](https://arxiv.org/abs/2608.17623)]
- [2026] **TRIAGE: Risk-Controlled Pseudo-Label Admission for Annotation-Efficient Semi-Supervised Retinal OCT Classification** [[paper](https://arxiv.org/abs/2608.14321)] [[code](https://github.com/mdahakash/TRIAGE)]
- [2026] **Towards Investigating Residual Hearing Loss: Quantification of Fibrosis in a Novel Cochlear OCT Dataset** *https://doi.org/10.1109/TBME.2025.3537868* [[paper](https://arxiv.org/abs/2608.21189)] [[code](https://github.com/juliadietlmeier/CF-OCT-segmentation)]
- [2026] **Uncertainty-Aware Multi-Source Retinal Fluid Segmentation in OCT** [[paper](https://arxiv.org/abs/2607.12212)]
- [2026] **Calibrated Hybrid CNN-Transformer for Retinal OCT Classification** [[paper](https://arxiv.org/abs/2607.09809)]
- [2026] **PC-Seg: Progressive Cross-View Consistency for 3D OCT Segmentation from Sparse 2D Annotations** [[paper](https://arxiv.org/abs/2607.17718)] [[code](https://github.com/gsisaoki/pc-seg-official)]
- [2026] **Minimax Theory of Likelihood-Based Deep Learning for Speckle Regression** [[paper](https://arxiv.org/abs/2607.14064)]
- [2026] **Can Multimodal Large Language Models Understand OCT?** [[paper](https://arxiv.org/abs/2607.16609)]
- [2026] **Spatial Normalization for Cross-Domain Retinal Layer Segmentation in Optical Coherence Tomography** [[paper](https://arxiv.org/abs/2607.16065)]
- [2026] **DualDiT: A Conditional Dual-Output Diffusion Transformer for Joint OCT Image and Segmentation Mask Generation** [[paper](https://arxiv.org/abs/2607.29337)]
- [2026] **EyeMVP: OCT-Informed Fundus Representation Learning via Paired CFP--OCT Pretraining** [[paper](https://arxiv.org/abs/2606.15129)]
- [2026] **Full end-to-end diagnostic workflow automation of 3D OCT via foundation model-driven AI for retinal diseases** *https://doi.org/10.1038/s41746-026-03151-x* [[paper](https://arxiv.org/abs/2602.03302)]

##### 2025

- [2025] **MIRAGE: Multimodal foundation model and benchmark for comprehensive retinal OCT image analysis** *https://doi.org/10.1038/s41746-025-01852-3* [[paper](https://arxiv.org/abs/2506.08900)] [[code](https://github.com/j-morano/MIRAGE)]
- [2025] **Artificial Intelligence for Optical Coherence Tomography in Glaucoma** *Translational Vision Science & Technology* [[paper](https://doi.org/10.1167/tvst.14.1.27)]

##### 2024

- [2024] **Optical coherence tomography: implications for neurology** *Current Opinion in Neurology* [[paper](https://doi.org/10.1097/wco.0000000000001340)]
- [2024] **Home Based Optical Coherence Tomography** *IntechOpen eBooks* [[paper](https://doi.org/10.5772/intechopen.1008361)]
- [2024] **OCTolyzer: Fully automatic toolkit for segmentation and feature extracting in optical coherence tomography and scanning laser ophthalmoscopy data** [[paper](https://arxiv.org/abs/2407.14128)] [[code](https://github.com/jaburke166/OCTolyzer)]
- [2024] **Texture Modeling in Optical Coherence Tomography Images** *CRC Press eBooks* [[paper](https://doi.org/10.1201/9780367486099-6)]
- [2024] **Denoise method for Reflection Matrix Optical Coherence Tomography** *Optics Communications* [[paper](https://doi.org/10.1016/j.optcom.2024.130746)]
- [2024] **Memory-efficient High-resolution OCT Volume Synthesis with Cascaded Amortized Latent Diffusion Models** [[paper](https://arxiv.org/abs/2405.16516)] [[code](https://github.com/nicetomeetu21/CA-LDM)]
- [2024] **Less is more: Ensemble Learning for Retinal Disease Recognition Under Limited Resources** [[paper](https://arxiv.org/abs/2402.09747)]
- [2024] **Measurements and Methods for the Segmentation of Optical Coherence Tomography Images** *SSRN Electronic Journal* [[paper](https://doi.org/10.2139/ssrn.4978358)]

##### 2023

- [2023] **Retinal OCT Synthesis with Denoising Diffusion Probabilistic Models for Layer Segmentation** *https://doi.org/10.1109/ISBI56570.2024.10635836* [[paper](https://arxiv.org/abs/2311.05479)]
- [2023] **Deep learning network to correct axial and coronal eye motion in 3D OCT retinal imaging** [[paper](https://arxiv.org/abs/2305.18361)]
- [2023] **nnUNet RASPP for Retinal OCT Fluid Detection, Segmentation and Generalisation over Variations of Data Sources** [[paper](https://arxiv.org/abs/2302.13195)]

##### 2022

- [2022] **ADC-Net: An Open-Source Deep Learning Network for Automated Dispersion Compensation in Optical Coherence Tomography** [[paper](https://arxiv.org/abs/2201.12625)]

##### 2021

- [2021] **Demystifying Deep Learning Models for Retinal OCT Disease Classification using Explainable AI** *https://doi.org/10.1109/CSDE53843.2021.9718400* [[paper](https://arxiv.org/abs/2111.03890)]

[⬆ Back to top](#paper-list)

#### Ophthalmologie

##### 2026

- [2026] **Deformation as Evidence: Registration-Guided Change Detection in OCT** [[paper](https://arxiv.org/abs/2612.05801)]
- [2026] **Influence of Refractive Error and Axial Length on Retinal Nerve Fiber Layer Thickness Assessed by Optical Coherence Tomography** *Journal of Clinical Medical Research* [[paper](https://doi.org/10.46889/jcmr.2026.7309)]
- [2026] **A Novel Conditional Adversarial Diffusion Model for High-Fidelity OCT-to-OCT Image Translation and Precise Anti-VEGF Therapy Response Prediction in Diabetic Macular Edema** [[paper](https://arxiv.org/abs/2611.03958)]
- [2026] **Role of optical coherence tomography in early detection of glaucoma suspect.** *The Professional Medical Journal* [[paper](https://doi.org/10.29309/tpmj/2026.33.11.10813)]
- [2026] **Longitudinal Changes in Visual Field and Optical Coherence Tomography Parameters in Patients with Pituitary Microadenomas: A 12-Month Controlled Study** *Cancers* [[paper](https://doi.org/10.3390/cancers18213563)]
- [2026] **Improved prediction of nasal step defects in glaucoma through wide-field optical coherence tomography** *Canadian Journal of Ophthalmology* [[paper](https://doi.org/10.1016/j.jcjo.2026.08.026)]
- [2026] **Retinal and choroidal changes on optical coherence tomography in pre-eclampsia: a systematic review and meta-analysis** *International Ophthalmology* [[paper](https://doi.org/10.1007/s10792-026-04326-x)]
- [2026] **Is pachychoroid geographic atrophy an underestimated diagnosis? A retrospective optical coherence tomography analysis** *Journal Français d Ophtalmologie* [[paper](https://doi.org/10.1016/j.jfo.2026.105023)]
- [2026] **Macular Optical Coherence Tomography (OCT) Changes In Amblyopic Eye Before and After Part time occlusion Treatment** *Al-Azhar International Medical Journal /Al-Azhar International Medical Journal* [[paper](https://doi.org/10.21608/aimj.2026.497685.3481)]
- [2026] **Comparative evaluation of GPT 5.2 Pro and Gemini 3 Pro large multimodal models for retinal optical coherence tomography interpretation** *Graefe s Archive for Clinical and Experimental Ophthalmology* [[paper](https://doi.org/10.1007/s00417-026-07604-7)]
- [2026] **The Changes in Central Macular Thickness on Optical Coherence Tomography in Short Pulse Laser Versus Conventional Laser Photocoagulation for Treatment of Proliferative Diabetic Retinopathy** *Journal of Netrokona Medical College* [[paper](https://doi.org/10.70818/jnmc.v03i02.0132)]
- [2026] **Corrigendum to “Retinal ganglion cell complex thinning in bipolar disorder and first-degree relatives: Evidence from optical coherence tomography” [Psychiatry Research 350 (2025) 116561]** *Psychiatry Research* [[paper](https://doi.org/10.1016/j.psychres.2026.117558)]
- [2026] **Morphological and Physiological Parameters of Skin in Different Body Sites Studied by Optical Techniques** *Journal of Biophotonics* [[paper](https://doi.org/10.1002/jbio.70391)]
- [2026] **Preserved Choroidal Thickness and Vascularity Index in Obstructive Sleep Apnea: Report No. 2 from the ORNET Study** *Ophthalmology Retina* [[paper](https://doi.org/10.1016/j.oret.2026.11.002)]
- [2026] **Information about Optic Nerve Head Biomechanics is Already Coded in Your Clinical Charts and Can be Used to Predict Glaucoma Progression** [[paper](https://arxiv.org/abs/2611.18760)]
- [2026] **A Visual Grounding Benchmark for Retinal OCT with Multimodal Large Language Models** [[paper](https://arxiv.org/abs/2610.31205)]
- [2026] **Role of Anterior Segment Optical Coherence Tomography in Strabismus** *IntechOpen eBooks* [[paper](https://doi.org/10.5772/intechopen.1016646)]
- [2026] **Design and implementation of an optical coherence tomography and fluorescence microscopy platform for retinal imaging in mice** *Figshare* [[paper](https://doi.org/10.6084/m9.figshare.c.8737896)]
- [2026] **Optical coherence tomography guided targeted non-viral optical delivery of opsin-encoding genes into the retina** *Frontiers in Pharmacology* [[paper](https://doi.org/10.3389/fphar.2026.1831339)]
- [2026] **Long-Term Changes Of Optical Coherence Tomography-Derived Corneal Parameters In Advanced Keratoconus** *ESCRS Abstracts* [[paper](https://doi.org/10.82333/xp1p-4056)]
- [2026] **Dysphotopsia After Monofocal Cataract Surgery: Clinical And Macular Optical Coherence Tomography Predictors** *ESCRS Abstracts* [[paper](https://doi.org/10.82333/27rx-k481)]
- [2026] **Evaluation of retinal nerve fiber layer thickness by optical coherence tomography in patients with iron-deficiency anemia** *Journal of the Egyptian Ophthalmological Society* [[paper](https://doi.org/10.4103/ejos.ejos_19_26)]
- [2026] **Corneal Changes Assessed By Anterior Segment Optical Coherence Tomography During Hyperbaric Oxygen Therapy** *ESCRS Abstracts* [[paper](https://doi.org/10.82333/wzt7-9375)]
- [2026] **Correlation Of Epithelial Parameters Measured By Optical Coherence Tomography With Anterior Corneal Curvature In Eyes With Keratoconus** *ESCRS Abstracts* [[paper](https://doi.org/10.82333/zz0c-y140)]
- [2026] **Comparison Of Central Corneal Thickness Measurements Using Optical Coherence Tomography And Scheimpflug Tomography In Eyes With Corneal Scars** *ESCRS Abstracts* [[paper](https://doi.org/10.82333/y22n-vv95)]
- [2026] **Agreement And Interchangeability Of Corneal Topography And Anterior Segment Optical Coherence Tomography In Primary Open-Angle Glaucoma** *ESCRS Abstracts* [[paper](https://doi.org/10.82333/y82y-dk91)]
- [2026] **Quantitative measurement using panretinal optical coherence tomography with three-dimensional curve distortion correction: erratum** *Biomedical Optics Express* [[paper](https://doi.org/10.1364/boe.618603)]
- [2026] **Comparison of Optical Coherence Tomography Biomarkers in Nonproliferative and Proliferative Diabetic Retinopathy: Marmasia Study Group Report No. 2** *Turkish Journal of Ophthalmology* [[paper](https://doi.org/10.4274/tjo.galenos.2026.24196)]
- [2026] **Corneal Epithelial Thickness Mapping In Different Refractive Groups Using Anterior Segment Optical Coherence Tomography** *ESCRS Abstracts* [[paper](https://doi.org/10.82333/rckp-fm62)]
- [2026] **Assessment of Macular Retinal Layer Changes in Children with Transfusion-Dependent Thalassemia Using Optical Coherence Tomography** *The Egyptian Journal of Hospital Medicine* [[paper](https://doi.org/10.21608/ejhm.2026.531120)]
- [2026] **Retained lens fragments obscured by bullous keratopathy: Anterior segment optical coherence tomography before and after endothelial keratoplasty** *American Journal of Ophthalmology Case Reports* [[paper](https://doi.org/10.1016/j.ajoc.2026.102687)]
- [2026] **Visual field asymmetry indices and optical coherence tomography in the differential diagnosis of glaucomatous and pituitary adenoma–related optic neuropathies** *Graefe s Archive for Clinical and Experimental Ophthalmology* [[paper](https://doi.org/10.1007/s00417-026-07563-z)]
- [2026] **Diagnostic capability of perimetry and optical coherence tomography based retinal thickness measurements in diabetic patients with no or mild retinopathy** *Photodiagnosis and Photodynamic Therapy* [[paper](https://doi.org/10.1016/j.pdpdt.2026.105692)]
- [2026] **Development of an Interpretable Artificial Intelligence Model for Glaucoma Detection Based on Optical Coherence Tomography and Fundus Images** *Communications in computer and information science* [[paper](https://doi.org/10.1007/978-3-032-42785-4_13)]
- [2026] **Retinal layer structure on optical coherence tomography in post-traumatic stress disorder** *PLoS ONE* [[paper](https://doi.org/10.1371/journal.pone.0360471)]
- [2026] **Longitudinal Optical Coherence Tomography Indices in Pediatric Idiopathic Intracranial Hypertension** *Eye and Brain* [[paper](https://doi.org/10.2147/eb.s638987)]
- [2026] **A longitudinal dataset of retinal optical coherence tomography before and after cataract surgery** *Figshare* [[paper](https://doi.org/10.6084/m9.figshare.34865406.v1)]
- [2026] **Optical coherence tomography for long-term assessment of the optic neuritis in relapsing-remitting multiple sclerosis** [[paper](https://doi.org/10.65034/anpabstract_cbn260471)]
- [2026] **Supplementary document for Design and Implementation of an Optical Coherence Tomography and Fluorescence Microscopy Platform for Retinal Imaging in Mice - 8068497.pdf** *Figshare* [[paper](https://doi.org/10.6084/m9.figshare.33997452)]
- [2026] **Total Corneal Aberration Measurements by Anterior Segment Optical Coherence Tomography and Scheimpflug-Based Imaging: A Narrative Review of Optical Principles and Sources of Inter-Device Discordance** *Journal of Clinical Medicine* [[paper](https://doi.org/10.3390/jcm15208174)]
- [2026] **Supplementary document for Exploration of structural optic nerve changes in mouse models of retinal and neuronal degeneration with optical coherence tomography - 8004471.pdf** *Figshare* [[paper](https://doi.org/10.6084/m9.figshare.33437020)]
- [2026] **Anterior segment angle changes, vault, and intraocular pressure after phakic intraocular lens implantation: An anterior segment optical coherence tomography study** *Challenge Journal of Perioperative Medicine* [[paper](https://doi.org/10.20528/cjpm.2026.1362)]
- [2026] **Correlation of intraocular pressure with retinal nerve fiber layer thickness in glaucoma** *Bioinformation* [[paper](https://doi.org/10.6026/973206300226310)]
- [2026] **Tumores oculares pediátricos retinianos y no retinianos: avances en el diagnóstico clínico y la caracterización por imágenes** *Revista Científica Arbitrada en Investigaciones de la Salud GESTAR* [[paper](https://journalgestar.org/index.php/gestar/article/view/439)]
- [2026] **The use of artificial intelligence in the diagnosis and monitoring of retinal diseases: analysis of clinical effectiveness and prospects for implementation into domestic protocols (a review)** *Ophthalmology Reports* [[paper](https://doi.org/10.17816/ov706112)]
- [2026] **Scene Graph-Driven Haptic Feedback for Safety Enhancement in Robotic Ophthalmic Surgery via Physically Simulated iOCT** *https://doi.org/10.1109/BioRob66782.2026.11681904* [[paper](https://arxiv.org/abs/2609.07857)]
- [2026] **From Morphology to Biomarkers: Optical Coherence Tomography in Corneal Disease** *Diseases* [[paper](https://doi.org/10.3390/diseases14090336)]
- [2026] **Clinical and Optical Coherence Tomography Characteristics of Large Primary Macular Holes** *Journal of Current Science and Technology* [[paper](https://doi.org/10.59796/jcst.v16n4.2026.223)]
- [2026] **Characterization of the optical disc in the population of Cartagena, Colombia, by means of optical coherence tomography** *Revista Mexicana de Oftalmología (English Edition)* [[paper](https://doi.org/10.24875/rmoe.m24000299)]
- [2026] **Structural changes of the macula on optical coherence tomography in children with a history of retinopathy of prematurity** *European Journal of Ophthalmology* [[paper](https://doi.org/10.1177/11206721261485750)]
- [2026] **Clinician acceptance and workflow impact of introducing optical coherence tomography into optometrist-facilitated teleophthalmology** *Annals of Eye Science* [[paper](https://doi.org/10.21037/aes-2026-1-0009)]
- [2026] **Alignment algorithm for retinal optical coherence tomography images based on improved deep feature matching** *Computer Methods in Biomechanics and Biomedical Engineering Imaging & Visualization* [[paper](https://doi.org/10.1080/21681163.2026.2723014)]
- [2026] **Improved prediction of nasal step defects in glaucoma through wide-field optical coherence tomography.** *PubMed* [[paper](https://pubmed.ncbi.nlm.nih.gov/42722338)]
- [2026] **Optical coherence tomography and visual field discordance in optic chiasm compression in patients with pituitary adenomas.** *PubMed* [[paper](https://pubmed.ncbi.nlm.nih.gov/42763099)]
- [2026] **Prevalence and Optical Coherence Tomography Biomarker Profile in Diabetic Macular Edema Among Occidental Mexican Patients** *Medicina* [[paper](https://doi.org/10.3390/medicina62101867)]
- [2026] **Anterior segment optical coherence tomography evaluation of gunderson flap in corneal perforation: Current scenario** *Indian Journal of Clinical and Experimental Ophthalmology* [[paper](https://doi.org/10.18231/j.ijceo.10979.1783746164)]
- [2026] **Diagnostic Value of Clinical and Optical Coherence Tomography Findings in Primary Vitreoretinal Lymphoma: A Retrospective Cohort Study** *Journal of Clinical Medicine* [[paper](https://doi.org/10.3390/jcm15187193)]
- [2026] **Multimodal imaging biomarkers in idiopathic intracranial hypertension: associations of A-scan ultrasonography, optical coherence tomography and MRI** *The Journal of Headache and Pain* [[paper](https://doi.org/10.1186/s10194-026-02526-5)]
- [2026] **Effect of rigid gas-permeable contact lens correction on macular optical coherence tomography measurements in keratoconus eyes** *Contact Lens and Anterior Eye* [[paper](https://doi.org/10.1016/j.clae.2026.102844)]
- [2026] **Ultrawidefield Optical Coherence Tomography Mapping of Foveal and Optic Nerve Head Topography Within Posterior Staphyloma in Pathologic Myopia** *American Journal of Ophthalmology* [[paper](https://doi.org/10.1016/j.ajo.2026.09.015)]
- [2026] **Optically bandlimited coherent lateral resampling for optical coherence tomography** *Biomedical Optics Express* [[paper](https://doi.org/10.1364/boe.608953)]
- [2026] **Role of Anterior Segment Optical Coherence Tomography in Angle Closure Glaucoma** *Pakistan Armed Forces Medical Journal* [[paper](https://doi.org/10.51253/pafmj.v76i4.12820)]
- [2026] **When the Edit Changes the Patient: Measuring Identity Preservation in Counterfactual Retinal Images** [[paper](https://arxiv.org/abs/2608.23024)]
- [2026] **Primer on Optical Coherence Tomography for the Neurologist** *Current Treatment Options in Neurology* [[paper](https://doi.org/10.1007/s11940-026-00877-7)]
- [2026] **Introduction to Quantum Ophthalmology** [[paper](https://arxiv.org/abs/2606.19238)]

##### 2025

- [2025] **Optical Coherence Tomography in Cataract Surgery** *IntechOpen eBooks* [[paper](https://doi.org/10.5772/intechopen.1013172)]
- [2025] **Optical coherence tomography features of lattice degeneration** *Canadian Journal of Ophthalmology* [[paper](https://doi.org/10.1016/j.jcjo.2025.09.023)]
- [2025] **Utilities of optical coherence tomography in retinoblastoma** *Indian Journal of Medical Sciences* [[paper](https://doi.org/10.25259/ijms_36_2025)]
- [2025] **Intraoperative optical coherence tomography in ophthalmology: Technologies and applications** *Taiwan Journal of Ophthalmology* [[paper](https://doi.org/10.4103/tjo.tjo-d-25-00076)]
- [2025] **Optical Coherence Tomography Biomarkers in Epiretinal Membrane** *Ophthalmic surgery, lasers & imaging retina* [[paper](https://doi.org/10.3928/23258160-20250416-01)]
- [2025] **Optical coherence tomography (OCT) parameters in amblyopia** *Strabismus* [[paper](https://doi.org/10.1080/09273972.2025.2478078)]
- [2025] **Evaluation of optical coherence tomography changes in amblyopia** *Indian Journal of Ophthalmology* [[paper](https://doi.org/10.4103/ijo.ijo_3040_23)]
- [2025] **Optical coherence tomography in patients with major depressive disorder** *BMC Psychiatry* [[paper](https://doi.org/10.1186/s12888-025-06775-7)]
- [2025] **Optical coherence tomography: an introduction** *Community Eye Health Journal* [[paper](https://doi.org/10.56920/cehj.833)]

##### 2024

- [2024] **Use of Home Optical Coherence Tomography for Retinal Diseases** *International Ophthalmology Clinics* [[paper](https://doi.org/10.1097/iio.0000000000000546)]
- [2024] **Diagnosing glaucoma progression with optical coherence tomography** *Current Opinion in Ophthalmology* [[paper](https://doi.org/10.1097/icu.0000000000001106)]
- [2024] **Optical Coherence Tomography - Applications in Ophthalmology** *IntechOpen eBooks* [[paper](https://doi.org/10.5772/intechopen.1003463)]
- [2024] **Importance of optical coherence tomography before cataract surgery** *BMC Ophthalmology* [[paper](https://doi.org/10.1186/s12886-024-03622-3)]
- [2024] **Imaging the optic nerve with optical coherence tomography** *Eye* [[paper](https://doi.org/10.1038/s41433-024-03165-3)]
- [2024] **Syphilis detected with macular optical coherence tomography** *Canadian Journal of Ophthalmology* [[paper](https://doi.org/10.1016/j.jcjo.2024.05.026)]
- [2024] **Adaptive optics in combination with optical coherence tomography** *CRC Press eBooks* [[paper](https://dx.doi.org/10.1201/9781003163671-8)]
- [2024] **Optical Coherence Tomography in Retina** *CRC Press eBooks* [[paper](https://dx.doi.org/10.1201/9781003525929-17)]
- [2024] **Optical Coherence Tomography in Glaucoma** *CRC Press eBooks* [[paper](https://dx.doi.org/10.1201/9781003525929-25)]
- [2024] **Anterior optical coherence tomography in the diagnosis of corneal ectasia** *Modern technologies in ophtalmology* [[paper](https://dx.doi.org/10.25276/2312-4911-2024-3-51-55)]
- [2024] **DIRECTIONAL OPTICAL COHERENCE TOMOGRAPHY IMAGING OF MACULAR PATHOLOGY** *Retina* [[paper](https://doi.org/10.1097/iae.0000000000004105)]
- [2024] **Optical coherence tomography in the diagnosis of multiple sclerosis** *Russian Annals of Ophthalmology* [[paper](https://doi.org/10.17116/oftalma202414003159)]
- [2024] **Optical Coherence Tomography in Inherited Macular Dystrophies: A Review** *Diagnostics* [[paper](https://doi.org/10.3390/diagnostics14090878)]
- [2024] **Clinical Applications of Anterior Segment Optical Coherence Tomography: An Updated Review** *Diagnostics* [[paper](https://doi.org/10.3390/diagnostics14020122)]
- [2024] **Optical coherence tomography in children with inherited retinal disease** *Clinical and Experimental Optometry* [[paper](https://doi.org/10.1080/08164622.2023.2294807)]
- [2024] **Optical coherence tomography in early-onset parkinsonism** *Arquivos de Neuro-Psiquiatria* [[paper](https://doi.org/10.5327/cbn241242)]

[⬆ Back to top](#paper-list)

#### Kardiologie

##### 2026

- [2026] **Additional value of optical coherence tomography-fractional flow reserve for the optimization of percutaneous coronary intervention** *Cardiovascular revascularization medicine* [[paper](https://doi.org/10.1016/j.carrev.2026.10.022)]
- [2026] **Dissection healing process after drug-coated balloon treatment for de novo coronary lesions assessed with early optical coherence tomography follow-up** *IJC Heart & Vasculature* [[paper](https://doi.org/10.1016/j.ijcha.2026.102040)]
- [2026] **Renal Function, OCT-Defined Coronary Calcification and Stent Optimization in Optical Coherence Tomography-Guided Percutaneous Coronary Intervention: A Single-Center Cross-Sectional Study** *Vascular Health and Risk Management* [[paper](https://doi.org/10.2147/vhrm.s647284)]
- [2026] **Management of Coronary Calcified Nodules: A Position Statement** *JACC Asia* [[paper](https://doi.org/10.1016/j.jacasi.2026.08.029)]
- [2026] **Fundamentals and advances in intraluminal optical coherence tomography** *Advanced Interventional Materials* [[paper](https://doi.org/10.1016/j.advim.2026.100040)]
- [2026] **Reconstruction algorithm for optical coherence tomography without requiring k-domain resampling** *Biomedical Optics Express* [[paper](https://doi.org/10.1364/boe.612156)]
- [2026] **Optical Coherence Tomography of a Helical Intramural Hematoma Displaced by Carotid Stenting** *Canadian Journal of Neurological Sciences / Journal Canadien des Sciences Neurologiques* [[paper](https://doi.org/10.1017/cjn.2026.10718)]
- [2026] **Optical Coherence Tomography–Guided Calcium Modification for a Complex Calcified Nodule With Circumferential Calcium** *JACC Case Reports* [[paper](https://doi.org/10.1016/j.jaccas.2026.110648)]
- [2026] **Anterior segment optical coherence tomography image spatial features in the retro-iris space** *Journal of the European Optical Society Rapid Publications* [[paper](https://doi.org/10.1051/jeos/2026068)]
- [2026] **Experimentally Derived Design Rules for Engineering Scattering in Plasmonic Nanomaterials for Optical Coherence Tomography (OCT)** *ACS Applied Nano Materials* [[paper](https://doi.org/10.1021/acsanm.6c03556)]
- [2026] **P1 Can anterior segment optical coherence tomography (AS-OCT) detect inflammation within the anterior chamber?** *BMJ Open Ophthalmology* [[paper](https://doi.org/10.1136/bmjophth-2026-biposa.20)]
- [2026] **Clinical profile and optical coherence tomography-based morphological characteristics of coronary in-stent restenosis: A cross-sectional study** *Indian Heart Journal* [[paper](https://doi.org/10.1016/j.ihj.2026.10.001)]
- [2026] **Robotic Optical Coherence Tomography-Guided Geometric Modeling of Soft Tissue: 3D Representations for Data-Driven Closed-Loop Shape Control** [[paper](https://arxiv.org/abs/2610.32961)]
- [2026] **Myocardial infarction caused by plaque rupture in a previously nonsevere lipidic coronary lesion: optical coherence tomography insights** *Coronary Artery Disease* [[paper](https://doi.org/10.1097/mca.0000000000001684)]
- [2026] **Calcium Fracture Detection by Optical Coherence Tomography Versus Intravascular Ultrasound Following Intravascular Lithotripsy** *JACC: Cardiovascular Interventions* [[paper](https://doi.org/10.1016/j.jcin.2026.07.053)]
- [2026] **Optical coherence tomography–defined radial artery calcification: frequency, phenotypes, and correlates in a retrospective transradial PCI cohort** *Frontiers in Medicine* [[paper](https://doi.org/10.3389/fmed.2026.1945441)]
- [2026] **TCT-788 Patterns of neoatherosclerotic plaque complications in patients with acute coronary syndrome: An Optical Coherence Tomography Study** *Journal of the American College of Cardiology* [[paper](https://doi.org/10.1016/j.jacc.2026.09.969)]
- [2026] **TCT-412 Optical Coherence Tomography Guidance for Left Main Coronary Intervention: Results from the OCCUPI Randomized Trial** *Journal of the American College of Cardiology* [[paper](https://doi.org/10.1016/j.jacc.2026.09.523)]
- [2026] **TCT-1495 Clinical Outcomes of Optical Coherence Tomography-Guided Morphology-Based Device Selection in Acute Coronary Syndrome** *Journal of the American College of Cardiology* [[paper](https://doi.org/10.1016/j.jacc.2026.09.1769)]
- [2026] **TCT-787 Mechanisms of Plaque Regression and Progression in Patients with Acute Coronary Syndrome: A Serial Optical Coherence Tomography Study** *Journal of the American College of Cardiology* [[paper](https://doi.org/10.1016/j.jacc.2026.09.968)]
- [2026] **TCT-635 Race–Sex Disparities in Coronary Atherosclerotic Plaque Composition: An Artificial Intelligence Optical Coherence Tomography Study** *Journal of the American College of Cardiology* [[paper](https://doi.org/10.1016/j.jacc.2026.09.784)]
- [2026] **Capturing Coronary Artery Perforation on Optical Coherence Tomography: A Rare Imaging Record After Excimer Laser Atherectomy of a Calcified Nodule** *The Journal of invasive cardiology/The journal of invasive cardiology* [[paper](https://doi.org/10.25270/jic/26.00366)]
- [2026] **TCT-1490 Role of the Optical Coherence Tomography-Guided Percutaneous Coronary Intervention for Patients with Anatomically Complex Lesions: An OCCUPI Substudy** *Journal of the American College of Cardiology* [[paper](https://doi.org/10.1016/j.jacc.2026.09.1765)]
- [2026] **TCT-432 Association Between Body Mass Index and Prognosis in Patients with Acute Coronary Syndrome: An Optical Coherence Tomography Study** *Journal of the American College of Cardiology* [[paper](https://doi.org/10.1016/j.jacc.2026.09.547)]
- [2026] **TCT-893 Optical Coherence Tomography Evaluation of MicroNet-Covered Carotid Stent Healing: PARADIGM-OCT Prospective Academic Study** *Journal of the American College of Cardiology* [[paper](https://doi.org/10.1016/j.jacc.2026.09.1093)]
- [2026] **TCT-636 Incidence and Morphologic Features of Healed Coronary Plaques on Optical Coherence Tomography: A Comparison Between Diabetic and Non-Diabetic Patients** *Journal of the American College of Cardiology* [[paper](https://doi.org/10.1016/j.jacc.2026.09.785)]
- [2026] **Underlying Plaque Type and Neoatherosclerosis After ST-Segment Elevation Myocardial Infarction ― Serial Optical Coherence Tomography Substudy of the CONNECT Trial ―** *Circulation Journal* [[paper](https://doi.org/10.1253/circj.cj-26-0286)]
- [2026] **TCT-14 Optimization of Two-Stent Strategies Using Three-Dimensional Optical Coherence Tomography in Left Main True Bifurcation Lesion Models** *Journal of the American College of Cardiology* [[paper](https://doi.org/10.1016/j.jacc.2026.09.054)]
- [2026] **TCT-639 Interobserver variability in plaque assessment on optical coherence tomography: A multi-reader study benchmarking human experts against artificial intelligence** *Journal of the American College of Cardiology* [[paper](https://doi.org/10.1016/j.jacc.2026.09.788)]
- [2026] **TCT-1379 Optical Coherence Tomography-Derived Minimal Lumen Area to Identify Functionally Significant Left Main Coronary Disease: The OPTICO-LM study** *Journal of the American College of Cardiology* [[paper](https://doi.org/10.1016/j.jacc.2026.09.1633)]
- [2026] **Clinical Diagnosis and Treatment of Gingival Metal Tattoo Using Optical Coherence Tomography and Er:YAG Laser-Assisted Microsurgery: A Case Series with an Ex Vivo Proof-of-Concept Study** *Dentistry Journal* [[paper](https://doi.org/10.3390/dj14100680)]
- [2026] **TCT-689 Optical Coherence Tomography–Based Screening for Cardiac Allograft Vasculopathy and Coronary Atherosclerosis in Heart Transplant Recipients: Prevalence, Detection, and Impact on Management** *Journal of the American College of Cardiology* [[paper](https://doi.org/10.1016/j.jacc.2026.09.847)]
- [2026] **Residual SYNTAX score and optical coherence tomography–derived thin-cap fibroatheroma in patients with ST-elevation myocardial infarction undergoing percutaneous coronary intervention: an exploratory descriptive pilot study** *Journal of Cardiovascular Imaging* [[paper](https://doi.org/10.1186/s44348-026-00104-6)]
- [2026] **TCT-955 Ultrasound-Guided versus Optical Coherence Tomography-Guided Percutaneous Coronary Intervention: A Systematic Review and Reconstructed Individual Participant Data Meta-Analysis of Randomized Controlled Trials** *Journal of the American College of Cardiology* [[paper](https://doi.org/10.1016/j.jacc.2026.09.1165)]
- [2026] **TCT-909 Calcium Progression in Non-Culprit Lesions of Acute Coronary Syndrome Patients Under Lipid-Lowering Therapy: Serial Optical Coherence Tomography Observations From the TACTICS Registry** *Journal of the American College of Cardiology* [[paper](https://doi.org/10.1016/j.jacc.2026.09.1111)]
- [2026] **TCT-496 Comparison of Optical Coherence Tomography versus Intravascular Ultrasound Guidance for Primary Percutaneous Coronary Intervention in Patients with ST-Segment Elevation Myocardial Infarction: A Post-hoc Analysis from the ATLAS Trial** *Journal of the American College of Cardiology* [[paper](https://doi.org/10.1016/j.jacc.2026.09.622)]
- [2026] **Two Eruptive Calcified Nodules in the Same Artery** *Clinical Case Reports* [[paper](https://doi.org/10.1002/ccr3.73648)]
- [2026] **What are the indications for using intracoronary optical coherence tomography in patients with coronary artery disease?** *Zenodo (CERN European Organization for Nuclear Research)* [[paper](https://doi.org/10.5281/zenodo.23021781)]
- [2026] **Optical Coherence Tomography‐Guided Directional Coronary Atherectomy Using Tip‐Detection Method** *Catheterization and Cardiovascular Interventions* [[paper](https://doi.org/10.1002/ccd.70848)]
- [2026] **Synthetic training enables markerless 3D instrument tracking for intraoperative optical coherence tomography** *Optica* [[paper](https://doi.org/10.1364/optica.596439)]
- [2026] **Interobserver Variability in Intracoronary Optical Coherence Tomography Assessment: Benchmarking Artificial Intelligence Against Expert Agreement.** *Zenodo (CERN European Organization for Nuclear Research)* [[paper](https://doi.org/10.5281/zenodo.22670083)]
- [2026] **Miniaturized piezoelectric tube actuated catheter (μPTAC) enabling distal actuation for intravascular optical coherence tomography** *Ultrasonics* [[paper](https://doi.org/10.1016/j.ultras.2026.108313)]
- [2026] **Line‐Field Confocal Optical Coherence Tomography: A Diagnostic Tool Facilitating the Diagnosis of Sweet's Syndrome. A Case Report** *JEADV Clinical Practice* [[paper](https://doi.org/10.1002/jvc2.70445)]
- [2026] **The association of plaque characteristics with acute silent ischemic lesions after Carotid Stenting: an optical coherence tomography study** *Research Square* [[paper](https://doi.org/10.21203/rs.3.rs-10730036/v1)]
- [2026] **Multimodal vascular imaging of cutaneous neoplasms using dermoscopy, dynamic optical coherence tomography and line-field confocal optical coherence tomography** *EJC Skin Cancer* [[paper](https://doi.org/10.1016/j.ejcskn.2026.101029)]

##### 2025

- [2025] **High-Frequency Optical Coherence Tomography: Addressing Common Pitfalls of Traditional Optical Coherence Tomography Imaging** *Journal of the Society for Cardiovascular Angiography & Interventions* [[paper](https://doi.org/10.1016/j.jscai.2025.102621)]
- [2025] **Intravascular Ultrasound and Optical Coherence Tomography** *CRC Press eBooks* [[paper](https://doi.org/10.1201/9781003287216-9)]
- [2025] **Optical Coherence Tomography in Lower Extremity Arterioplasty** *Journal of Biosciences and Medicines* [[paper](https://doi.org/10.4236/jbm.2025.1310013)]

##### 2024

- [2024] **Crop Circles in Optical Coherence Tomography** *The Journal of invasive cardiology/The journal of invasive cardiology* [[paper](https://doi.org/10.25270/jic/21.00052)]
- [2024] **Ventricular Fibrillation during Optical Coherence Tomography** *Journal of Cardiovascular Development and Disease* [[paper](https://dx.doi.org/10.3390/jcdd11070200)]
- [2024] **Ultrasound-induced reorientation for multi-angle optical coherence tomography** *Nature Communications* [[paper](https://doi.org/10.1038/s41467-024-46506-2)]
- [2024] **Role of Optical Coherence Tomography in Coronary Interventions** *Indian Journal of Clinical Cardiology* [[paper](https://doi.org/10.1177/26324636231224598)]

[⬆ Back to top](#paper-list)

#### Dermatologie

##### 2026

- [2026] **Spatial mapping of defensive toxins in the cutaneous glands of toad (Rhinella icterica) using optical coherence tomography and Raman microspectroscopy** *Scientific Reports* [[paper](https://doi.org/10.1038/s41598-026-79569-w)]
- [2026] **Early Clinical Experience With a Recently Introduced Poly‐ l ‐Lactic Acid Formulation for Facial Aging Assessed by Line‐Field Confocal Optical Coherence Tomography** *Journal of Cosmetic Dermatology* [[paper](https://doi.org/10.1111/jocd.71300)]
- [2026] **Optimization and implementation of optical coherence tomography for diagnosing non-melanoma skin cancer** *Research Publications (Maastricht University)* [[paper](https://cris.maastrichtuniversity.nl/en/publications/9c0bd05e-73f1-475c-8617-8b5ed49d87f7)]
- [2026] **The Role of Line‐Field Confocal Optical Coherence Tomography in the Diagnosis of Melanoma and Melanocytic Lesions: A Systematic Review** *International Journal of Dermatology* [[paper](https://doi.org/10.1111/ijd.70736)]
- [2026] **Beyond the Surface: AI‐Assisted Basal Cell Carcinoma Detection via Optical Coherence Tomography** *Lasers in Surgery and Medicine* [[paper](https://doi.org/10.1002/lsm.70222)]
- [2026] **Practical Applicability of Noninvasive, Optical Outcome Measures for Postoperative Wound Assessment in Dermatologic Surgery** *Dermatologic Surgery* [[paper](https://doi.org/10.1097/dss.0000000000005419)]
- [2026] **The MEMS Based Optical Coherence Tomography** *IntechOpen eBooks* [[paper](https://doi.org/10.5772/intechopen.1017690)]
- [2026] **02 | LINE-FIELD CONFOCAL OPTICAL COHERENCE TOMOGRAPHY CORRELATES OF DERMOSCOPIC GLOBULES** *Dermatology Reports* [[paper](https://doi.org/10.4081/dr.2026.11061)]
- [2026] **Optimization of Low-Level Laser Therapy via Skin Stiffness Gradient Analysis Using Optical Coherence Tomography** *Research Square* [[paper](https://doi.org/10.21203/rs.3.rs-9959478/v1)]
- [2026] **Line‐field confocal optical coherence tomography for lichenoid dermatoses: A pilot study** *Journal of the European Academy of Dermatology and Venereology* [[paper](https://doi.org/10.1111/jdv.70702)]

##### 2025

- [2025] **Analytical Modeling of Optical Coherence Tomography** *University of Illinois Chicago* [[paper](https://doi.org/10.25417/uic.31451914)]

##### 2024

- [2024] **Optical Coherence Tomography in Dermatology** *Springer eBooks* [[paper](https://doi.org/10.1007/978-3-031-69091-4_18)]
- [2024] **Using optical coherence tomography to optimize Mohs micrographic surgery** *Scientific Reports* [[paper](https://doi.org/10.1038/s41598-024-53457-7)]

[⬆ Back to top](#paper-list)

#### Gastroenterologie

##### 2026

- [2026] **Three-dimensional Imaging of Colonial Cyanobacteria with Optical Coherence Tomography** *bioRxiv (Cold Spring Harbor Laboratory)* [[paper](https://doi.org/10.64898/2026.08.27.747059)]

##### 2024

- [2024] **Metalens development for endoscopic optical coherence tomography** [[paper](https://doi.org/10.1117/12.3011281)]

[⬆ Back to top](#paper-list)

#### Neuro & HNO

##### 2026

- [2026] **Optical coherence tomography parameters in multiple sclerosis and clinical correlations** [[paper](https://doi.org/10.12681/eadd/62621)]

##### 2025

- [2025] **Optical Coherence Tomography in Alzheimer’s Disease** *Springer eBooks* [[paper](https://doi.org/10.1007/978-3-031-72156-4_13)]

##### 2024

- [2024] **Optical coherence tomography in multiple sclerosis** *Elsevier eBooks* [[paper](https://doi.org/10.1016/b978-0-323-95739-7.00008-3)]

[⬆ Back to top](#paper-list)

#### Weitere Anwendungen

##### 2026

- [2026] **Numerical speckle reduction for optical coherence tomography based on an analytical image formation model** *Biomedical Optics Express* [[paper](https://arxiv.org/abs/2605.13443)]
- [2026] **Anterior Segment Optical Coherence Tomography in Ocular Surface Lesions from a Nigerian Tertiary Hospital** *CRC Press eBooks* [[paper](https://doi.org/10.1201/9781003774778-5)]
- [2026] **Beyond Conventional Radiography: Frequency-Domain, Optical, and AI-Driven Diagnostics Across Dental Diseases -A Scoping Review** *Sensors and Actuators A Physical* [[paper](https://doi.org/10.1016/j.sna.2026.118792)]
- [2026] **AS-OCT imaging of conjunctival lymphatics in a patient with lymphatic spread of a breast carcinoma to the conjunctiva** *GMS ophthalmology cases* [[paper](https://doi.org/10.3205/oc000274)]
- [2026] **HuluOPD: Unifying Heterogeneous Medical Specialists into One Lightweight Model with Unlabeled Prompts** [[paper](https://arxiv.org/abs/2611.32021)]
- [2026] **Sunflower artefact on post-PCI optical coherence tomography** *AsiaIntervention* [[paper](https://doi.org/10.4244/aij-d-26-00036)]
- [2026] **Optical Coherence Tomography in Endodontics: Applications, Imaging Approaches, and Evidence Gaps—A Scoping Review** *Open Science Framework* [[paper](https://doi.org/10.17605/osf.io/eb6qf)]
- [2026] **Comparison of volumetric dynamic optical coherence tomography with biological methods for evaluation of radiation effects in prostate tumor spheroids** *Journal of Biomedical Optics* [[paper](https://doi.org/10.1117/1.jbo.31.10.106004)]
- [2026] **Pulmonary Artery Dissection Identified by Optical Coherence Tomography in Takayasu Arteritis** *JACC: Cardiovascular Interventions* [[paper](https://doi.org/10.1016/j.jcin.2026.08.020)]
- [2026] **Evaluation of Anterior Segment Parameters in Pseudoexfoliation Using Anterior Segment Optical Coherence Tomography: An Observational Study** *TNOA Journal of Ophthalmic Science and Research* [[paper](https://doi.org/10.4103/tjosr.tjosr_159_26)]
- [2026] **Optical methods for the detection and identification of tooth-coloured restorative materials: protocol for a systematic review of diagnostic accuracy** *Open Science Framework* [[paper](https://doi.org/10.17605/osf.io/4xwcb)]
- [2026] **Predictive Multi-Landmark OCT Tracking for Increased Motion Robustness** [[paper](https://arxiv.org/abs/2609.11330)]
- [2026] **Comparison of Optic Disc Parameters By Slit-Lamp Biomicroscopy and Optical Coherence Tomography** *Pakistan Armed Forces Medical Journal* [[paper](https://doi.org/10.51253/pafmj.v76isuppl-9.12607)]
- [2026] **Optical coherence tomography for dynamic monitoring of resin infiltration kinetics: an exploratory ex vivo study** *Journal of Dentistry* [[paper](https://doi.org/10.1016/j.jdent.2026.107038)]
- [2026] **Optical Attenuation Analysis of Biofilm Formation on Dental Prostheses Using Time-Domain Optical Coherence Tomography and Atomic Force Microscopy** *Dentistry Journal* [[paper](https://doi.org/10.3390/dj14090563)]
- [2026] **PEGylated Superparamagnetic Iron Oxide Nanoparticles as Contrast‐Enhancing Agents for Swept‐Source Optical Coherence Tomography of Biological Tissue** *Journal of Biophotonics* [[paper](https://doi.org/10.1002/jbio.70367)]
- [2026] **Quantum metrology with undetected mid-infrared photons for applied non-destructive testing** *https://doi.org/10.1007/s00502-026-01428-3* [[paper](https://arxiv.org/abs/2607.12653)]
- [2026] **Quantitative Multi-Modal Optical Coherence Photoacoustic Elastography** [[paper](https://arxiv.org/abs/2606.18990)]
- [2026] **Novel Uses of Optical Coherence Tomography in Periodontology** *Journal of Dental Research* [[paper](https://doi.org/10.1177/00220345251410056)]

##### 2025

- [2025] **Methods and Techniques: Optical Coherence Tomography (OCT)** *Routledge eBooks* [[paper](https://doi.org/10.5117/9789463725323_ch08)]
- [2025] **Optical coherence tomography in soft matter** *Soft Matter* [[paper](https://arxiv.org/abs/2501.04522)]
- [2025] **Fusion of Middle Ear Optical Coherence Tomography and Computed Tomography** *JAMA Otolaryngology–Head & Neck Surgery* [[paper](https://doi.org/10.1001/jamaoto.2025.0043)]

##### 2024

- [2024] **Deconvolution-based image enhancement for optical coherence tomography** *Biomedical Spectroscopy, Microscopy, and Imaging* [[paper](https://doi.org/10.1117/12.3016987)]
- [2024] **The Progress of Optical Coherence Tomography in Industry Applications** *Advanced Devices & Instrumentation* [[paper](https://doi.org/10.34133/adi.0053)]
- [2024] **Circular-Ranging Optical Coherence Tomography** *Optics in the Life Sciences* [[paper](https://doi.org/10.1364/oct.2024.cm5e.1)]

##### 2018

- [2018] **Integrating an Intersectionality Lens in Theory and Research in Developmental Science.** *New Directions for Child and Adolescent Development* [[paper](https://doi.org/10.1002/cad.20245)]

[⬆ Back to top](#paper-list)

#### Übersichtsarbeiten

##### 2026

- [2026] **Late-onset filtering bleb complications: A review** *Survey of Ophthalmology* [[paper](https://doi.org/10.1016/j.survophthal.2026.11.004)]
- [2026] **Clinical Management of a Punctal Keratinizing Cyst: A Case Report and Literature Review** *Cureus* [[paper](https://doi.org/10.7759/cureus.118411)]
- [2026] **Review for "Fibre bundle optical coherence tomography using angled divergent illumination"** *Publons reviews and discussion* [[paper](https://doi.org/10.1088/2040-8986/aeabb3/v3/review1)]
- [2026] **The many visualizations of dynamic optical coherence tomography** *Biomedical Instrumentation* [[paper](https://doi.org/10.1016/j.bmi.2026.100053)]

##### 2025

- [2025] **A Survey on Optical Coherence Tomography—Technology and Application** *Bioengineering* [[paper](https://doi.org/10.3390/bioengineering12010065)]

##### 2024

- [2024] **Revolutionizing medical imaging: a comprehensive review of optical coherence tomography (OCT)** *Journal of Optics* [[paper](https://doi.org/10.1007/s12596-024-01765-6)]

##### 2021

- [2021] **Mental health and music engagement: review, framework, and guidelines for future studies** *Translational Psychiatry* [[paper](https://doi.org/10.1038/s41398-021-01483-8)]

##### 2018

- [2018] **Opening Up the Conversation: Topic Modeling for Automated Text Analysis in Travel Surveys** *International Conference on Intelligent Transportation Systems* [[paper](https://doi.org/10.1109/ITSC.2018.8569380)]
- [2018] **PRISMA Extension for Scoping Reviews (PRISMA-ScR): Checklist and Explanation** *Annals of Internal Medicine* [[paper](https://doi.org/10.7326/M18-0850)]

[⬆ Back to top](#paper-list)

### Klinische & technische Anwendungen

#### Grundlagen & Interferometrie

##### 2026

- [2026] **Dietary vitamin D supplementation attenuates chronic autoimmune uveitis and reduces pathogenic memory Th17 responses in mice** *Experimental Eye Research* [[paper](https://doi.org/10.1016/j.exer.2026.111312)]
- [2026] **Functional and hemodynamic responses to flickering light in the mouse retina** *PolyU Institutional Research Archive (Hong Kong Polytechnic University)* [[paper](https://hdl.handle.net/10397/122444)]
- [2026] **Early Retinal Vascular Dysfunction Precedes Detectable Structural Pathology in a Mouse Model of Type 1 Diabetes** *Investigative Ophthalmology & Visual Science* [[paper](https://doi.org/10.1167/iovs.67.13.26)]
- [2026] **Virtual simulation scenario for teaching standard precautions: a validation study Cenário para simulação virtual no ensino das precauções-padrão: estudo de validação** *PMC* [[paper](https://europepmc.org/article/pmc/PMC13679591)]
- [2026] **Incremental Predictive Value of Month-1 OCT and OCT Angiography for Residual Exudative Activity After Anti-VEGF Loading in Treatment-Naive Neovascular Age-Related Macular Degeneration** *Ophthalmic Research* [[paper](https://doi.org/10.1159/ore/aedag007)]
- [2026] **Supplemental Material For : Incremental Predictive Value of Month-1 OCT and OCT Angiography for Residual Exudative Activity After Anti-VEGF Loading in Treatment-Naive Neovascular Age-Related Macular Degeneration** *Figshare* [[paper](https://doi.org/10.6084/m9.figshare.34518879)]
- [2026] **Multimodal Characterization of Mid-phase Hyperfluorescent Plaques on Indocyanine Green Angiography in Central Serous Chorioretinopathy-MICRoN Report Number 27** *American Journal of Ophthalmology* [[paper](https://doi.org/10.1016/j.ajo.2026.09.030)]
- [2026] **Time-, Location-, and Layer-Specific Chorioretinal Biomarkers in a Translational Large-Animal Porcine Model of Chorioretinal Ischemia** *Investigative Ophthalmology & Visual Science* [[paper](https://doi.org/10.1167/iovs.67.12.8)]
- [2026] **Systemic Diseases and the Eye: A Translational Perspective on Diabetes** *Chronic Diseases and Translational Medicine* [[paper](https://doi.org/10.1002/cdt3.70071)]
- [2026] **Case Report: Longitudinal multimodal imaging and microperimetry findings in PAMM: apparent capillary rarefaction and persistent sensitivity loss across 28 months** *Frontiers in Medicine* [[paper](https://doi.org/10.3389/fmed.2026.1897737)]
- [2026] **Oral eplerenone in first-episode acute central serous chorioretinopathy: results of a double-masked randomized trial** *International Ophthalmology* [[paper](https://doi.org/10.1007/s10792-026-04287-1)]
- [2026] **Obesity as a Comorbid Condition and a Risk Factor for a Suboptimal Response to Anti-VEGF therapy** *Ophthalmology in Russia* [[paper](https://doi.org/10.18008/1816-5095-2026-3-639-651)]
- [2026] **Female sex accelerates retinal neurodegeneration in Herc3-deficient mice** *Biology of Sex Differences* [[paper](https://doi.org/10.1186/s13293-026-00999-2)]
- [2026] **Three decades of coronary intravascular ultrasound and optical coherence tomography: A structured narrative review of published bibliometric evidence and trial-driven research phases** *American Heart Journal Plus Cardiology Research and Practice* [[paper](https://doi.org/10.1016/j.ahjo.2026.100991)]
- [2026] **Interscan time influence on effective in-vivo choriocapillaris imaging using a scanning distortion-corrected high-speed OCT system** *Biomedical Optics Express* [[paper](https://doi.org/10.1364/boe.612143)]
- [2026] **Birdshot chorioretinopathy in an Afro-descendant patient from the French West Indies** *Journal Français d Ophtalmologie* [[paper](https://doi.org/10.1016/j.jfo.2026.105012)]
- [2026] **Hiding in plain sight: case report of congenital simplehamartoma of the retinal pigment epithelium** *Romanian Journal of Ophthalmology* [[paper](https://doi.org/10.22336/rjo.2026.58)]
- [2026] **Association between early dynamics of choriocapillaris flow deficit and changes in the number of hyperreflective foci during aflibercept therapy for neovascular age-related macular degeneration: a prospective cohort study** *Ophthalmology Reports* [[paper](https://doi.org/10.17816/ov717046)]
- [2026] **The risk factors, clinical features and treatment approach of sympathetic ophthalmia** *International Ophthalmology* [[paper](https://doi.org/10.1007/s10792-026-04325-y)]
- [2026] **OCT angiography and structural biomarker outcomes of faricimab versus aflibercept in treatment-naïve polypoidal choroidal vasculopathy** *Photodiagnosis and Photodynamic Therapy* [[paper](https://doi.org/10.1016/j.pdpdt.2026.105671)]
- [2026] **Volume-Fused Super-Resolution OCT Reveals Cellular-Level Structures in the Outer Segment Across Wider Fields Without Adaptive Optics** *Lecture notes in computer science* [[paper](https://doi.org/10.1007/978-3-032-38189-7_58)]
- [2026] **Torpedo Maculopathy Complicated by Macular Neovascularization and Secondary Multiple Evanescent White Dot Syndrome** *Figshare* [[paper](https://doi.org/10.6084/m9.figshare.34009065)]
- [2026] **Ocular Coherence Tomography in Ophthalmology: Clinical Applications for Selected Topics** *IntechOpen eBooks* [[paper](https://doi.org/10.5772/intechopen.1016621)]
- [2026] **Non-Invasive Cardiovascular Diagnosis by N-K Blood Flow Analysis: How High-Resolution Ultrasound, MRI, and the N-K Navier–Stokes Equation Eliminate the Need for Angiography, Angioplasty, and Invasive Diagnostic Procedures** *Zenodo (CERN European Organization for Nuclear Research)* [[paper](https://doi.org/10.5281/zenodo.22849035)]
- [2026] **Acute idiopathic maculopathy. Report of five cases** *Journal Français d Ophtalmologie* [[paper](https://doi.org/10.1016/j.jfo.2026.104970)]
- [2026] **Hierarchical Cross-Modal Fusion with Modality-Specific Training Paradigms for High-Precision Non-invasive Aging Assessment** *Lecture notes in computer science* [[paper](https://doi.org/10.1007/978-3-032-38260-3_26)]
- [2026] **Optical Coherence Tomography–Based Differentiation of Nonarteritic Anterior Ischemic Optic Neuropathy and Central Retinal Artery Occlusion: Longitudinal Analysis of Inner Retinal Layer Thinning** *Journal of Neuro-Ophthalmology* [[paper](https://doi.org/10.1097/wno.0000000000002538)]
- [2026] **Eigeneyes: A statistical model of whole-eye geometry and its applications** *Research Square* [[paper](https://doi.org/10.21203/rs.3.rs-10081326/v1)]
- [2026] **A multi-resolution hybrid deep feature extraction and ensemble learning framework for OCT-based methamphetamine addiction detection** *Psychiatry Research Neuroimaging* [[paper](https://doi.org/10.1016/j.pscychresns.2026.112329)]
- [2026] **Choroidal Vascular Remodeling After Loading Injections of Faricimab in Diabetic Macular Edema** *Translational Vision Science & Technology* [[paper](https://doi.org/10.1167/tvst.15.9.8)]
- [2026] **The eye as a canary in the coal mine: oculomics for psychiatry** *Molecular Psychiatry* [[paper](https://doi.org/10.1038/s41380-026-03905-9)]
- [2026] **Heart Attacks, Plaque Formation, and Stent Placement: A Complete N-K Analysis + Bypass Surgery Prevention by N-K Sciences** *Zenodo (CERN European Organization for Nuclear Research)* [[paper](https://doi.org/10.5281/zenodo.22710352)]
- [2026] **Plasma Glial Fibrillary Acidic Protein and Neurofilament Light Chain Concentrations Are Inversely Associated with Retinal Microvascular Perfusion and Vessel Density in Cognitively Normal Individuals with Familial or Genetic Risk Factors for Alzheimer’s Disease** *Diagnostics* [[paper](https://doi.org/10.3390/diagnostics16172764)]
- [2026] **Successful management of subacute stent mal-apposition confirmed using optical coherence tomography following cardiac arrest due to spontaneous coronary artery dissection in a middle-aged woman: a case report** *European Heart Journal - Case Reports* [[paper](https://doi.org/10.1093/ehjcr/ytag695)]
- [2026] **Optical Coherence Tomography as a Dynamic Biomarker in Retinal Disease Management: Evidence, Decision Strategies, and Clinical Guidance for Optical Coherence Tomography Decision-Point Use** *Journal of VitreoRetinal Diseases* [[paper](https://doi.org/10.1177/24741264261467124)]
- [2026] **Изучение состояния сенсорного слоя сетчатки и сосудистой оболочки глаза у больных увеитами по данным оптической когерентной томографии** *Ukrainian Journal of Ophthalmology* [[paper](https://doi.org/10.31288/oftalmolzh201433440)]
- [2026] **[Weigh your words: standardizing terminology in obesity management and metabolic bariatric surgery].** *MED* [[paper](https://pubmed.ncbi.nlm.nih.gov/42892715)]
- [2026] **Vaccination accelerates the race of influenza virus against collective immunity.** *MED* [[paper](https://doi.org/10.1371/journal.ppat.1014311)]
- [2026] **Swept-Source OCT and OCT Angiography B-Scan Analysis of Inflammatory Retinal Vascular Changes** *Ophthalmology Retina* [[paper](https://doi.org/10.1016/j.oret.2026.01.006)]

##### 2025

- [2025] **ОКТ-ангиография в диагностике и в послеоперационном мониторинге серозной макулопатии при ямке зрительного нерва** *Ukrainian Journal of Ophthalmology* [[paper](https://doi.org/10.31288/oftalmolzh201915660)]
- [2025] **Optical Low-Coherence Tomography (OCT)** *Springer series in optical sciences/SPringer series in optical sciences* [[paper](https://doi.org/10.1007/978-3-031-87711-7_18)]
- [2025] **Vascular Restoration With Bioresorbable Scaffolds: Epic Revolution or Pyrrhic Victory?** *JACC: Cardiovascular Interventions* [[paper](https://doi.org/10.1016/j.jcin.2025.07.010)]
- [2025] **Priority number one, patient well-being. Are we there yet?** *International Journal of Cardiology* [[paper](https://doi.org/10.1016/j.ijcard.2025.133772)]
- [2025] **Optical coherence tomography angiography integrating differential phase and intensity images for in vivo imaging of a mouse retina** *Optics Letters* [[paper](https://doi.org/10.1364/ol.557676)]
- [2025] **Retinal thermal deformations measured with phase-sensitive optical coherence tomography in vivo** *Light Science & Applications* [[paper](https://doi.org/10.1038/s41377-025-01798-x)]
- [2025] **Digital wavefront correction and spatiotemporal optical coherence tomography** *Optical Coherence Tomography and Coherence Domain Optical Methods in Biomedicine* [[paper](https://doi.org/10.1117/12.3041943)]
- [2025] **Retinal thermometry in-vivo using phase-sensitive optical coherence tomography** *Ophthalmic Technologies* [[paper](https://doi.org/10.1117/12.3040938)]
- [2025] **Comprehensive Visualization of Choroidal Alterations in Thyroid Eye Disease With Ultra-Widefield OCT Angiography** *Investigative Ophthalmology & Visual Science* [[paper](https://doi.org/10.1167/iovs.66.2.25)]

##### 2024

- [2024] **Neurovascular Coupling in healthy human retina evaluated with Optical Coherence Tomography** *UWSpace (University of Waterloo)* [[paper](https://hdl.handle.net/10012/21289)]
- [2024] **The discovery of optical coherence tomography and its revolutionary impact on ophthalmology** *Haryana Journal of Ophthalmology* [[paper](https://doi.org/10.4103/hjoo.hjoo_4_25)]
- [2024] **Microstructural changes in the retina in children with retinopathy of prematurity according to optical coherence tomography. Literature review** *Russian Pediatric Ophthalmology* [[paper](https://dx.doi.org/10.17816/rpoj625491)]
- [2024] **Monitoring hemodynamics in the mouse retina via ultrafast volumetric spatio-temporal optical coherence tomography (STOC-T)** *Ophthalmic Technologies* [[paper](https://dx.doi.org/10.1117/12.3005418)]
- [2024] **Hardware approach for comprehensive imaging of in vivo retina and in vitro retinal organoid using polarization-sensitive optical coherence tomography** *Label-free Biomedical Imaging and Sensing (LBIS)* [[paper](https://dx.doi.org/10.1117/12.3001180)]
- [2024] **In-vivo real-time imaging of the human cornea and retina with high-speed line-field optical coherence tomography** *Ophthalmic Technologies* [[paper](https://doi.org/10.1117/12.3001773)]
- [2024] **Multiwavelength laser doppler holography (MLDH) in spatiotemporal optical coherence tomography (STOC-T)** *Journal of Applied Biomedicine* [[paper](https://doi.org/10.1016/j.bbe.2024.03.002)]

[⬆ Back to top](#paper-list)

#### Spektraldomänen-OCT (SD-OCT)

##### 2026

- [2026] **Retinal drusen as an extra-renal manifestation of C3 glomerulopathy** *European Journal of Case Reports in Internal Medicine* [[paper](https://doi.org/10.12890/2026_007603)]
- [2026] **Macular Retinal Layer Thickness in Mild-to-Moderate Parkinson’s Disease** *Diagnostics* [[paper](https://doi.org/10.3390/diagnostics16203412)]
- [2026] **Spatially Grounded Neurosymbolic AI for Explainable Retinal Disease Classification From OCT Images** *Translational Vision Science & Technology* [[paper](https://doi.org/10.1167/tvst.15.10.36)]
- [2026] **Evaluation of ocular findings in pediatric patients with liver disease associated with metabolic dysfunction** *Irish Journal of Medical Science (1971 -)* [[paper](https://doi.org/10.1007/s11845-026-04667-7)]
- [2026] **Inverted epiretinal proliferation flap with internal limiting membrane preservation for myopic macular hole retinal detachment: a case report** *Frontiers in Ophthalmology* [[paper](https://doi.org/10.3389/fopht.2026.1960225)]
- [2026] **Functional characterization of retinal degeneration in a mouse model of Mucopolysaccharidosis IIIC** *Research Explorer (The University of Manchester)* [[paper](https://research.manchester.ac.uk/en/publications/e238e3b2-bb83-44f4-b2ed-f956537a5ae1)]
- [2026] **Long-Term Structural and Functional Restoration of the Retina After Inverted Internal Limiting Membrane Flap Surgery for Idiopathic Full-Thickness Macular Holes** *Diagnostics* [[paper](https://doi.org/10.3390/diagnostics16183017)]
- [2026] **Changes in retinal layer thickness during and after pregnancy in a healthy Caucasian cohort** *Pregnancy Hypertension* [[paper](https://doi.org/10.1016/j.preghy.2026.101529)]
- [2026] **Supportive AI in Image-Based Ophthalmology Evidence, Limitations, and Governance for Latin America** *Zenodo (CERN European Organization for Nuclear Research)* [[paper](https://doi.org/10.5281/zenodo.23027055)]
- [2026] **Association of depressive symptoms with retinal layer thickness: insights from the population-based Beijing eye study 2011** *BMC Ophthalmology* [[paper](https://doi.org/10.1186/s12886-026-05363-x)]
- [2026] **Comparison Of Macular Thickness Among Myopes and Emmetropes in Port Harcourt, Rivers State, Using Spectral Domain Optical Coherence Tomography** *Iconic Research and Engineering Journals* [[paper](https://doi.org/10.64388/irev10i2-1722614)]
- [2026] **Intrafamilial phenotypic variability in CRX -associated retinopathy due to a frameshift variant (c.661del)** *Ophthalmic Genetics* [[paper](https://doi.org/10.1080/13816810.2026.2725824)]
- [2026] **Effect of yttrium aluminium garnet laser capsulotomy on the central retina by using optical coherence tomography** *Tanta Medical Journal* [[paper](https://doi.org/10.4103/tmj.tmj_59_25)]

##### 2025

- [2025] **Morphological Assessment of the Retina and Optic Nerve Head in Healthy Individuals in Erzurum via Optical Coherence Tomography** *Research Square* [[paper](https://doi.org/10.21203/rs.3.rs-7038058/v1)]
- [2025] **In Vivo Imaging of the Mouse Retina Using Optical Coherence Tomography** *Journal of Visualized Experiments* [[paper](https://doi.org/10.3791/31552)]
- [2025] **OPTICAL COHERENCE TOMOGRAPHY INTERFACE REFLECTION IMAGE ASSOCIATED WITH INTRAVITREAL GAS** *Retinal Cases & Brief Reports* [[paper](https://doi.org/10.1097/icb.0000000000001770)]
- [2025] **Obesity‐related early structural alterations in the retina detected by optical coherence tomography** *Diabetes Obesity and Metabolism* [[paper](https://doi.org/10.1111/dom.16344)]

##### 2024

- [2024] **Retina Hasarinin Tahmini için Optik Koherens Tomografi Görüntüleri Üzerinde Derin Öğrenme Tabanlı Sınıflandırma, Deep Learning-Based Classification on Optical Coherence Tomography Images for Prediction of Retinal Damage** *Innovations in Intelligent Systems and Applications Conference (ASYU)* [[paper](https://doi.org/10.1109/asyu62119.2024.10757063)]

##### 2023

- [2023] **A novel convolutional neural network for identification of retinal layers using sliced optical coherence tomography images** *Healthcare Analytics* [[paper](https://doi.org/10.1016/j.health.2023.100289)]

[⬆ Back to top](#paper-list)

#### Swept-Source-OCT (SS-OCT)

##### 2026

- [2026] **Retinal Flattening Associated With Photoreceptor Degeneration Leads to the Formation of Staphyloma-Like Morphology in Retinitis Pigmentosa** *Investigative Ophthalmology & Visual Science* [[paper](https://doi.org/10.1167/iovs.67.12.29)]
- [2026] **Multimodal Imaging Features of Degenerative Retinoschisis** *Ophthalmic surgery, lasers & imaging retina* [[paper](https://doi.org/10.3928/23258160-20260813-02)]

##### 2025

- [2025] **Assessment of the retina and choroid in recovered COVID-19 patients using optical coherence tomography** *International Journal of Medical Arts* [[paper](https://doi.org/10.21608/ijma.2025.398803.2208)]
- [2025] **SWEPT SOURCE OPTICAL COHERENCE TOMOGRAPHY IMAGING OF THE OPTIC PIT COMPLEX** *Retina* [[paper](https://doi.org/10.1097/iae.0000000000004662)]
- [2025] **Optical coherence tomography biomarkers in rhegmatogenous retinal detachment** *Haryana Journal of Ophthalmology* [[paper](https://doi.org/10.4103/hjoo.hjoo_14_26)]

##### 2024

- [2024] **Advancing Optical Coherence Tomography through Opto-Electronic Frequency Shifting** *EPJ Web of Conferences* [[paper](https://doi.org/10.1051/epjconf/202430904003)]
- [2024] **On-axis full-field swept-source optical coherence tomography for murine retinal imaging** *Optics Letters* [[paper](https://doi.org/10.1364/ol.531116)]

[⬆ Back to top](#paper-list)

#### OCT-Angiographie (OCTA)

##### 2026

- [2026] **Retinal and choroidal microvasculature in chronic myeloproliferative neoplasms: a systematic review and meta-analysis of OCT angiography and OCT studies** *Open Science Framework* [[paper](https://doi.org/10.17605/osf.io/dr5sk)]
- [2026] **Intrasession repeatability of 6×6 mm swept-source OCT angiography macular vessel density measurements in high myopia: a prospective methodological study** *Research Square* [[paper](https://doi.org/10.21203/rs.3.rs-11065839/v1)]
- [2026] **Retinal Vessel Density Loss Without Structural Thinning in Early Multiple Sclerosis: An Optical Coherence Tomography Angiography Study** *Neuroretina* [[paper](https://doi.org/10.1007/s44448-026-00006-w)]
- [2026] **Selective Laser Trabeculoplasty versus Latanoprost: A Randomized OCT Angiography Study of Retinal Microvascular Changes in Glaucoma and Ocular Hypertension** *Journal of Glaucoma* [[paper](https://doi.org/10.1097/ijg.0000000000002805)]
- [2026] **Subclinical Retinal Perfusion Changes in Patients with Takayasu Arteritis** *Figshare* [[paper](https://doi.org/10.6084/m9.figshare.34909903)]
- [2026] **Longitudinal OCT/OCTA Imaging Reveals Early Neurovascular Dysfunction Associated with Ferroptosis-Related Metabolic Stress in Experimental Diabetic Retinopathy** *Research Square* [[paper](https://doi.org/10.21203/rs.3.rs-11335854/v1)]
- [2026] **Multimodal OCT–OCTA Classification of Dry AMD, Active MNV, and Inactive MNV Using Frozen Vision Transformer Features: A Patient-Level Nested Cross-Validation Study** *Journal of Clinical Medicine* [[paper](https://doi.org/10.3390/jcm15218647)]
- [2026] **Abstract 16605: Beyond Angiographic Success: OCT-Guided Detection of Occult Stent-Edge Dissection Following Complex Left Main Double-Bifurcation PCI** *Circulation* [[paper](https://doi.org/10.1161/circ.154.suppl_1.16605)]
- [2026] **Multimodal Retinal Imaging for Systemic Microvascular Phenotyping: Chronic Kidney Disease as a Translational Reference Model** *Journal of Clinical Medicine* [[paper](https://doi.org/10.3390/jcm15218657)]
- [2026] **Parazentrale akute mittlere Makulopathie nach transientem Arterienastverschluss infolge einer Koronarangiographie** *Die Ophthalmologie* [[paper](https://doi.org/10.1007/s00347-026-02538-1)]
- [2026] **Abstract 5857: Retinal OCT/OCTA Abnormalities in INOCA: A Systematic Review and Meta-Analysis** *Circulation* [[paper](https://doi.org/10.1161/circ.154.suppl_1.5857)]
- [2026] **Abstract 5190: Intravascular Imaging-Guided versus Angiography-Guided Percutaneous Coronary Intervention in Complex Coronary Lesions: Updated Systematic Review and Meta-Analysis of Randomised Controlled Trials** *Circulation* [[paper](https://doi.org/10.1161/circ.154.suppl_1.5190)]
- [2026] **Abstract 6357: Age and Multimodality Imaging Findings Among Patients Presenting with MINOCA in the HARP Study** *Circulation* [[paper](https://doi.org/10.1161/circ.154.suppl_1.6357)]
- [2026] **Older age and coronary calcification on optical coherence tomography in patients undergoing percutaneous coronary intervention: a single-centre cross-sectional study in southern Vietnam** *International Journal of Cardiology Cardiovascular Risk and Prevention* [[paper](https://doi.org/10.1016/j.ijcrp.2026.200726)]
- [2026] **Abstract 18724: Heritable PAH and HHT Are Associated with Alterations in Retinal Vascular Structure** *Circulation* [[paper](https://doi.org/10.1161/circ.154.suppl_1.18724)]
- [2026] **Abstract 8917: Relationship Between Cardiac Troponin and Multimodality Imaging Findings in MINOCA** *Circulation* [[paper](https://doi.org/10.1161/circ.154.suppl_1.8917)]
- [2026] **Retinal Vasculature as a Non-Invasive Window for Preeclampsia Prediction and Assessment: From Fundoscopy to Artificial Intelligence-Assisted Retinal Imaging** *Diagnostics* [[paper](https://doi.org/10.3390/diagnostics16213676)]
- [2026] **OCT angiography characterizes time- and diameter-dependent intestinal microvascular alterations in acute mesenteric ischemia** *Journal of Biomedical Optics* [[paper](https://doi.org/10.1117/1.jbo.31.11.116001)]
- [2026] **How do choroidal metrics evolve with age? A Wide-Field Swept- Source OCT Angiography study** *Research Square* [[paper](https://doi.org/10.21203/rs.3.rs-10999994/v1)]
- [2026] **Oral citicoline as add-on therapy in open-angle glaucoma: a 12-month prospective, non-randomized comparative cohort study with multimodal microperimetric, structural and OCT angiography assessment** *Frontiers in Neuroscience* [[paper](https://doi.org/10.3389/fnins.2026.2004530)]
- [2026] **Artificial intelligence in glaucoma diagnosis and management: a systematic review of the past decade (2015-2026)** *Figshare* [[paper](https://doi.org/10.6084/m9.figshare.34949622)]
- [2026] **Volumetric Quantification of Retinal Ischemic Perivascular Lesions (RIPLs) in Coronary Artery Disease** *Investigative Ophthalmology & Visual Science* [[paper](https://doi.org/10.1167/iovs.67.13.16)]
- [2026] **Coronary Plaque Phenotypes According to Physiological Disease Severity and Pullback Pressure Gradient** *Catheterization and Cardiovascular Interventions* [[paper](https://doi.org/10.1002/ccd.70999)]
- [2026] **Retinal Imaging and Artificial Intelligence for the Screening and Risk Stratification of Preeclampsia: A Narrative Review** *Maternal-Fetal Medicine* [[paper](https://doi.org/10.1097/fm9.0000000000000384)]
- [2026] **Visual and Anatomical Outcomes of Intravitreal Ranibizumab Combined with Focal/Grid Macular Laser for Center-Involved Diabetic Macular Edema: A Real-World Retrospective Cohort Study** *Ophthalmic Epidemiology* [[paper](https://doi.org/10.1080/09286586.2026.2754999)]
- [2026] **Ocular Magnification Correction Influences Glaucoma-Related Microvascular Measurements in OCT Angiography** *Investigative Ophthalmology & Visual Science* [[paper](https://doi.org/10.1167/iovs.67.13.18)]
- [2026] **Beyond Angiography: Integrating Intravascular Imaging and Physiology to Step up to Modern PCI** *Journal of Clinical Medicine* [[paper](https://doi.org/10.3390/jcm15228841)]
- [2026] **Macular Microcirculation by OCT-A in Relation to Diabetic Peripheral Neuropathy and Ocular Surface Biomarkers: A Cross-Sectional Study** *Ophthalmologica* [[paper](https://doi.org/10.1159/oph/aeeag020)]
- [2026] **Artificial intelligence in glaucoma diagnosis and management: a systematic review of the past decade (2015–2026)** *Expert Review of Medical Devices* [[paper](https://doi.org/10.1080/17434440.2026.2758935)]
- [2026] **Diagnostic Accuracy of Shallow Irregular Retinal Pigment Epithelium Elevation Phenotypes for Detecting Macular Neovascularization in Central Serous Chorioretinopathy: A Systematic Review and Meta-Analysis** *Ophthalmology and Therapy* [[paper](https://doi.org/10.1007/s40123-026-01532-9)]
- [2026] **Imaging the Vascular Component of Primary Open-Angle Glaucoma: From Pathophysiology to Novel Hemodynamic Biomarkers** *Diagnostics* [[paper](https://doi.org/10.3390/diagnostics16223769)]
- [2026] **GLP-1 Receptor Agonist-Associated NAION: A Hypothesis of Nocturnal Hemodynamic Vulnerability, Impaired Autoregulation, and Medication-Related Risk** *Zenodo (CERN European Organization for Nuclear Research)* [[paper](https://doi.org/10.5281/zenodo.24170801)]
- [2026] **Retinal biomarkers associated with heart failure with reduced ejection fraction: A multimodal fundus imaging study in mice** *Intelligent Medicine* [[paper](https://doi.org/10.1016/j.imed.2026.11.001)]
- [2026] **Unavoidable Stent Extension Into the Bridged Segment During Percutaneous Coronary Intervention for Myocardial Bridging: A Focused Review of Mechanisms, Pitfalls, and Treatment Strategies** *Catheterization and Cardiovascular Interventions* [[paper](https://doi.org/10.1002/ccd.70983)]
- [2026] **Abstract 18254: Imaging-Defined High-Risk Plaque Features Are Associated with Adverse Cardiovascular Outcomes in Physiology-Negative Coronary Lesions: A Systematic Review and Meta-Analysis** *Circulation* [[paper](https://doi.org/10.1161/circ.154.suppl_1.18254)]
- [2026] **Lupus Retinopathy in Systemic Lupus Erythematosus: Prevalence, Phenotypic Spectrum, and Associations with Severe Disease Activity and Antiphospholipid Antibody Status** *Journal of Clinical Medicine* [[paper](https://doi.org/10.3390/jcm15218697)]
- [2026] **Delayed Presentation of Nonarteritic Anterior Ischemic Optic Neuropathy After Cataract Surgery in a Patient With Bilateral Congenital Cataracts** *Cureus* [[paper](https://doi.org/10.7759/cureus.119489)]
- [2026] **Presumed non-ischemic central retinal vein occlusion in a young woman using combined oral contraceptives with sustained recovery after a single aflibercept injection: a case report** *BMC Ophthalmology* [[paper](https://doi.org/10.1186/s12886-026-05508-y)]
- [2026] **From Molecular Mechanisms to Management: Advances in Diabetic Retinopathy and Diabetic Macular Edema** *International Journal of Molecular Sciences* [[paper](https://doi.org/10.3390/ijms272210290)]
- [2026] **A review of ocular blood flow: Medieval to modern concepts** *International Journal of Unani and Integrative Medicine* [[paper](https://doi.org/10.33545/2616454x.2026.v10.i11a.90735)]
- [2026] **Within-Session Repeatability of Spectral-Domain OCT Angiography and Inter-Device Agreement with Swept-Source OCT Angiography in Diabetic Eyes** *Vision* [[paper](https://doi.org/10.3390/vision10050100)]
- [2026] **Acquisition-related variability in widefield circumferential limbal OCT angiography** *Scientific Reports* [[paper](https://doi.org/10.1038/s41598-026-80768-8)]
- [2026] **Non-invasive differential diagnosis of conjunctival melanoma and conjunctival nevus using OCT angiography** *Bulletin of Pirogov National Medical & Surgical Center* [[paper](https://doi.org/10.25881/20728255_2026_21_4_s1_4)]
- [2026] **Unmasking in-stent restenosis instability: optical coherence tomography features suggestive of intra-neointimal haemorrhage in very late in-stent neoatherosclerosis: a case report** *European Heart Journal - Case Reports* [[paper](https://doi.org/10.1093/ehjcr/ytag766)]
- [2026] **OCT Angiography-Based Evaluation of Epiretinal Membrane Foveoschisis and Lamellar Macular Hole** *Retina* [[paper](https://doi.org/10.1097/iae.0000000000005070)]
- [2026] **Anterior Segment Microvascular Metrics On Oct Angiography In Fuchs Endothelial Dystrophy: Impact Of Phaco-Dmek** *ESCRS Abstracts* [[paper](https://doi.org/10.82333/re4g-rs85)]
- [2026] **Long-Term Foveal Microvascular Alterations in Children With Hypoxic-Ischemic Encephalopathy: An OCT Angiography Study** *Retina* [[paper](https://doi.org/10.1097/iae.0000000000004974)]
- [2026] **Diffusion-Based Model for Multi-Artifact Removal on OCT-Angiography Superficial Capillary Plexus Images** *Ophthalmology Science* [[paper](https://doi.org/10.1016/j.xops.2026.101433)]
- [2026] **Acute Effects of Caffeine on Choroidal Structure and Vascularity in Healthy Young Adults: A Time-Resolved OCT and OCT-Angiography Study** *Nutrients* [[paper](https://doi.org/10.3390/nu18203426)]
- [2026] **Early selective deep capillary plexus impairment at diagnosis in children with type 1 diabetes: an OCT angiography study** *Irish Journal of Medical Science (1971 -)* [[paper](https://doi.org/10.1007/s11845-026-04661-z)]
- [2026] **Anterior Corneal Higher-Order Aberrations and Quantitative Macular OCT Angiography Metrics in Healthy Eyes: A Cross-Sectional Study** *Seminars in Ophthalmology* [[paper](https://doi.org/10.1080/08820538.2026.2747762)]
- [2026] **OCT-guided versus angiography-guided stent optimisation for post-interventional FFR in patients with complex coronary artery lesions: protocol for a multicentre, open-label, randomised controlled trial (PRECISION-COMPLEX)** *BMJ Open* [[paper](https://doi.org/10.1136/bmjopen-2026-125834)]
- [2026] **Postprocessing of Structural En Face OCT Images of the Choroidal Haller Layer for Quantitative Assessment: An Exploratory Pilot Study** *Biomedicines* [[paper](https://doi.org/10.3390/biomedicines14102351)]
- [2026] **Compatibility of 24-2C central extra test points with OCT and OCTA parameters in early-stage glaucoma** *International Journal of Ophthalmology* [[paper](https://doi.org/10.18240/ijo.2026.11.08)]
- [2026] **OCT-Derived FFR-Guided Management of Iatrogenic RCA Deformation During Transcatheter Tricuspid Annuloplasty** *JACC Case Reports* [[paper](https://doi.org/10.1016/j.jaccas.2026.110620)]
- [2026] **Popcorn type calcification: A feature of calcified nodules observed by coronary computed tomography angiography** *Journal of cardiovascular computed tomography* [[paper](https://doi.org/10.1016/j.jcct.2026.09.006)]
- [2026] **Assessing Calcified Coronary Lesions to Guide Percutaneous Coronary Intervention: From Angiography to Intracoronary Imaging** *Tomography* [[paper](https://doi.org/10.3390/tomography12100148)]
- [2026] **Retinal and choroidal microvascular changes in hemodialysis and peritoneal dialysis: a comparative OCT and OCTA study** *International Ophthalmology* [[paper](https://doi.org/10.1007/s10792-026-04293-3)]
- [2026] **A Feasibility Study of Multimodal Optical Coherence Tomography Angiography and Elastography for Assessing Foot Microvascular Changes and Elasticity Following Repeated Mechanical Loading** *Sensors* [[paper](https://doi.org/10.3390/s26206631)]
- [2026] **Choriocapillaris Flow Deficits and Outer Retinal Biomarkers in Early Macular Telangiectasia Type 2: A Multimodal Imaging Study** *Biomedicines* [[paper](https://doi.org/10.3390/biomedicines14102332)]
- [2026] **Retinal Structural and Microvascular Findings During Novel NPR-B-Targeted Vosoritide Therapy in Children with Achondroplasia** *Journal of Clinical Medicine* [[paper](https://doi.org/10.3390/jcm15197661)]
- [2026] **Modern diagnostic possibilities for peripapillary neovascular membranes. Report 2. Differential diagnostic features** *Russian Annals of Ophthalmology* [[paper](https://doi.org/10.17116/oftalma20261420515)]
- [2026] **Systematic Review of Clinical Utility of Multimodal Imaging in Infectious Posterior Uveitis. Multimodal imaging in Uveitis (MUV) Taskforce Report 12** *Ophthalmology Retina* [[paper](https://doi.org/10.1016/j.oret.2026.10.004)]
- [2026] **Systematic Review of Clinical Utility of Multimodal Imaging in Infectious Posterior Uveitis. Multimodal imaging in Uveitis (MUV) Taskforce Report 12.** *Open Access CRIS of the University of Bern* [[paper](https://doi.org/10.48620/101958)]
- [2026] **Type 4 macular neovascularization in a consecutive age-related macular degeneration cohort: detected prevalence and multimodal imaging findings** *BMC Ophthalmology* [[paper](https://doi.org/10.1186/s12886-026-05443-y)]
- [2026] **Different patterns of progression in nonproliferative diabetic retinopathy. Findings from a 10-year cohort study** [[paper](https://doi.org/10.2337/figshare.33370690)]
- [2026] **Deep-learning prediction models for retinal vascular leakage** *Zenodo (CERN European Organization for Nuclear Research)* [[paper](https://doi.org/10.5281/zenodo.23503795)]
- [2026] **Structural and Microvascular Alterations in Macular Telangiectasia Type 2: The Diagnostic Value of Vessel Tortuosity** *Retina* [[paper](https://doi.org/10.1097/iae.0000000000005032)]
- [2026] **Visual Cortex Activity and Retinal Changes in Primary Open-Angle Glaucoma: An fMRI and OCTA Study** *Medicina* [[paper](https://doi.org/10.3390/medicina62102018)]
- [2026] **Multimodal Retinal Structural and Functional Tests Identify Local and Layer-Related Alterations in Early Type 2 Diabetes** *Investigative Ophthalmology & Visual Science* [[paper](https://doi.org/10.1167/iovs.67.12.3)]
- [2026] **Ocular Involvement in Disseminated Cryptococcosis in Advanced HIV Disease: A Case Report and Focused Literature Review** *Journal of Fungi* [[paper](https://doi.org/10.3390/jof12100755)]
- [2026] **Exploratory Analysis of APOE ε4-Stratified Associations Between Plasma Alzheimer's Biomarkers and Retinal Imaging Metrics in Cognitively Normal Adults** *Translational Vision Science & Technology* [[paper](https://doi.org/10.1167/tvst.15.10.6)]
- [2026] **When Erectile Dysfunction Therapy Clouds the Vision: Central Serous Chorioretinopathy after Sildenafil in a Healthy Male** *Annals of African Medicine* [[paper](https://doi.org/10.4103/aam.aam_960_26)]
- [2026] **Different Patterns of Progression in Nonproliferative Diabetic Retinopathy: Findings From a 10-Year Cohort Study** *Diabetes* [[paper](https://doi.org/10.2337/db26-0251)]
- [2026] **Multimodal Retinal Imaging Correlates With Brain Atrophy and Plasma Biomarkers in Alzheimer's Disease** *Translational Vision Science & Technology* [[paper](https://doi.org/10.1167/tvst.15.10.24)]
- [2026] **Stent-less percutaneous coronary intervention for a severely calcified coronary lesion using combined orbital atherectomy and intravascular lithotripsy followed by drug-coated balloon: case report** *Frontiers in Cardiovascular Medicine* [[paper](https://doi.org/10.3389/fcvm.2026.1925427)]
- [2026] **Accuracy of retinal-image artificial intelligence for atherosclerosis on coronary CT and vascular ultrasound: a systematic review and meta-analysis** *Open Science Framework* [[paper](https://doi.org/10.17605/osf.io/tukn4)]
- [2026] **Acute macular neuroretinopathy: is the name still appropriate?** *Medical Hypothesis Discovery & Innovation in Ophthalmology* [[paper](https://doi.org/10.51329/mehdiophthal1552)]
- [2026] **Multimodal imaging in children with retinopathy of prematurity history: a prospective study from the Shenzhen Prematurity Eye Study** *European journal of medical research* [[paper](https://doi.org/10.1186/s40001-026-05275-y)]
- [2026] **Early changes in the central vision and the macula in diabetic retinal disease: associations with serum biomarkers** *Frontiers in Endocrinology* [[paper](https://doi.org/10.3389/fendo.2026.1972307)]
- [2026] **Retinal microcirculatory and choroidal structural characteristics of retinal vein occlusion-related macular edema with serous retinal detachment** *Frontiers in Medicine* [[paper](https://doi.org/10.3389/fmed.2026.1941751)]
- [2026] **Presumed non-inflammatory bilateral peripapillary subretinal fibrosis in adolescent patients** *BMC Ophthalmology* [[paper](https://doi.org/10.1186/s12886-026-05466-5)]
- [2026] **Occult Optic Disc Pit Maculopathy Masquerading as Exudative Age-Related Macular Degeneration in an Elderly Patient: A Case Report** *Case Reports in Ophthalmology* [[paper](https://doi.org/10.1159/cop/acaag013)]
- [2026] **Hypertension as a Comorbid Disease and a Risk Factor for an Adverse Response to Anti-VEGF Therapy** *Ophthalmology in Russia* [[paper](https://doi.org/10.18008/1816-5095-2026-3-672-682)]
- [2026] **Hypertension, Deep Retinal Perfusion, and Concurrent Visual Acuity in Retinal Vein Occlusion: A Cross-Sectional OCTA Study** *Clinical ophthalmology* [[paper](https://doi.org/10.2147/opth.s652471)]
- [2026] **Structural and Vascular Findings in Autologous Retinal Transplantation for Macular Hole** *Journal of VitreoRetinal Diseases* [[paper](https://doi.org/10.1177/24741264261495475)]
- [2026] **Acquired conjunctival capillary hemangioma in an older adult with concomitant ipsilateral superficial venous dilatation: a case report** *BMC Ophthalmology* [[paper](https://doi.org/10.1186/s12886-026-05459-4)]
- [2026] **Deferred Optical Coherence Tomography-guided Stenting of a Left Main-left Anterior Descending Artery Bifurcation Lesion in a 25-Year-old Woman With ST-segment Elevation Myocardial Infarction Initially Mimicking Myocarditis: A Case Report** [[paper](https://doi.org/10.9734/ajcr/2026/v9i1404)]
- [2026] **Stepwise intracoronary imaging assessment of lumen and vessel changes during drug-coated balloon angioplasty for in-stent restenosis** *Cardiovascular revascularization medicine* [[paper](https://doi.org/10.1016/j.carrev.2026.10.007)]
- [2026] **Intravitre`al Ranibizumab for Exudative Retinal Astrocytic Hamartoma in Neurofibromatosis** *Medical Reports* [[paper](https://doi.org/10.1016/j.hmedic.2026.100514)]
- [2026] **Clinical and Longitudinal Heterogeneity Within the Acute Outer Retinopathy Spectrum: A Three-Case Series** *Figshare* [[paper](https://doi.org/10.6084/m9.figshare.34708400)]
- [2026] **Focal laser photocoagulation for circumscribed choroidal hemangioma: a case report.** *PubMed* [[paper](https://pubmed.ncbi.nlm.nih.gov/42857330)]
- [2026] **Spontaneous Achromatopsia-Like Phenotype in Albino Swiss CD-1 Mice: Retinocortical Dysfunction, Neurovascular Remodeling, and Glial Activation** *Investigative Ophthalmology & Visual Science* [[paper](https://doi.org/10.1167/iovs.67.12.20)]
- [2026] **Spontaneous Resolution of a Unilateral Epiretinal Membrane in Bilateral Peripheral Retinal Vasculopathy: A Case Report** *Reports — Medical Cases Images and Videos* [[paper](https://doi.org/10.3390/reports9040358)]
- [2026] **Spontaneous Head Turn in Central Retinal Artery Occlusion With Nasal Cilioretinal Artery Sparing: A Case Report** *American Journal of Case Reports* [[paper](https://doi.org/10.12659/ajcr.954070)]
- [2026] **In vivo cone photoreceptor structural–functional imaging in ischaemic diabetic maculopathy** *British Journal of Ophthalmology* [[paper](https://doi.org/10.1136/bjo-2025-328224)]
- [2026] **Posterior scleritis with secondary uveal effusion unmasking peripapillary pachychoroid syndrome** *Journal of Ophthalmic Inflammation and Infection* [[paper](https://doi.org/10.1186/s12348-026-00656-0)]
- [2026] **Atypical presentation and four-year follow-up after unilateral anti-VEGF exposure in NR2E3-associated enhanced S-cone syndrome–spectrum disease: a case report** *BMC Ophthalmology* [[paper](https://doi.org/10.1186/s12886-026-05358-8)]
- [2026] **Artificial intelligence for ophthalmic vessel segmentation: from multimodal imaging to clinical translation** *Frontiers in Medicine* [[paper](https://doi.org/10.3389/fmed.2026.1912838)]
- [2026] **Combined use of orbital soft tissue volume and retinal microvessel density for diagnosing dysthyroid optic neuropathy** *Graefe s Archive for Clinical and Experimental Ophthalmology* [[paper](https://doi.org/10.1007/s00417-026-07561-1)]
- [2026] **Retinal and Choroidal Microvascular Profiles in Professional Handball Players: A Cross-Sectional OCTA Study** *Vision* [[paper](https://doi.org/10.3390/vision10040077)]
- [2026] **AI-Driven Biomarker Discovery & Progression Modeling for Precision Diagnosis of Glaucoma** *SMU Scholar (Southern Methodist University)* [[paper](https://scholar.smu.edu/engineering_compsci_etds/53)]
- [2026] **Glaucoma-Like Compressive Optic Neuropathy Associated With a Supraclinoid Internal Carotid Artery Aneurysm: A Case Report** *Cureus* [[paper](https://doi.org/10.7759/cureus.118337)]
- [2026] **Pressure‐Assisted Drug Delivery Using High‐Pressure Balloon Platform Improves Vascular Drug Penetration and Anti‐Restenotic Effects** *Advanced Healthcare Materials* [[paper](https://doi.org/10.1002/adhm.71886)]
- [2026] **Correlation Between Serum Vascular Endothelial Growth Factor-A (VEGF-A) Levels and Optical Coherence Tomography Angiography Parameters in Exudative Age-Related Macular Degeneration** *Cureus* [[paper](https://doi.org/10.7759/cureus.118099)]
- [2026] **The retina as a window to systemic health: non-invasive imaging biomarkers for cardiovascular–kidney–brain risk in metabolic disease** *Journal of Translational Medicine* [[paper](https://doi.org/10.1186/s12967-026-09058-1)]
- [2026] **Translational Applications of Retinal Biomarkers in Chronic Cardiovascular, Neurological, Metabolic, and Renal Diseases** *Vision* [[paper](https://doi.org/10.3390/vision10040078)]
- [2026] **Artificial intelligence-driven imaging in sickle cell retinopathy: Advancing early detection, risk stratification, and precision ophthalmology** *Artificial Intelligence in Medical Imaging* [[paper](https://doi.org/10.35711/aimi.124716)]
- [2026] **OCTA Vessel Segmentation via UNet Transformers and Deformable Receptive Fields: A Motion-Artefact-Resilient Deep Learning Framework** *Journal of Imaging Informatics in Medicine* [[paper](https://doi.org/10.1007/s10278-026-02379-z)]
- [2026] **Neurovascular Dysfunction in Retinal Diseases: Biological Mechanisms and Emerging AI-based diagnostic approaches** *Oxford Journal of Student Scholarship* [[paper](https://doi.org/10.65161/rec9znstx6bcggoya)]
- [2026] **P-10 The therapeutic effects of stem cells on visual acuity in patients with dry age-related macular degeneration and Stargardt disease: a critical review with a systematic approach** *BMJ Open Ophthalmology* [[paper](https://doi.org/10.1136/bmjophth-2026-wvuk.15)]
- [2026] **Evaluation of the Safety and Therapeutic Range of Nanosecond Laser Treatment in Rabbits** *Clinical and Experimental Ophthalmology* [[paper](https://doi.org/10.1111/ceo.70179)]
- [2026] **Sustained intrascleral drug delivery using hollow microneedles to target posterior segment eye diseases** *Research Portal (Queen's University Belfast)* [[paper](https://pure.qub.ac.uk/en/studentTheses/b2989a3a-3796-4f83-b0d0-7a689aa68d99)]
- [2026] **Retinal hyperspectral imaging biomarkers of Alzheimer’s disease** *Research Online (Edith Cowan University)* [[paper](https://ro.ecu.edu.au/theses/3125)]
- [2026] **Circadian clocks in diabetes – implications for diabetic retinopathy** *Research Portal (Queen's University Belfast)* [[paper](https://pure.qub.ac.uk/en/studentTheses/68d816ba-8ada-4af1-89f7-6657d19ba127)]
- [2026] **Refined Four-Layer Peripapillary OCTA Enables Layer-Specific Localization of Microvascular Alterations in Retinal Vein Occlusion** *Translational Vision Science & Technology* [[paper](https://doi.org/10.1167/tvst.15.10.23)]
- [2026] **From Imaging Gatekeeper to Catheterisation Laboratory Co-Pilot: The Emerging Role of AI in Interventional Cardiology** *European Medical Journal* [[paper](https://doi.org/10.33590/emj/s66908rr)]
- [2026] **Intravascular imaging-guided percutaneous coronary intervention versus angiography guidance: updated meta-analysis of randomised trials** *European Heart Journal* [[paper](https://doi.org/10.1093/eurheartj/ehag785.2717)]
- [2026] **CCTA Roadmapping and OCT-Guided Multilesion PCI in Situs Inversus Dextrocardia** *JACC Case Reports* [[paper](https://doi.org/10.1016/j.jaccas.2026.110854)]
- [2026] **Comparison of high-risk plaques on CCTA with fibrous cap thickness measured by OCT and plaque burden assessed by IVUS: a multimodality imaging study** *European Heart Journal* [[paper](https://doi.org/10.1093/eurheartj/ehag785.353)]
- [2026] **Optical coherence tomography–guided PCI in left anterior descending versus non–left anterior descending lesions: a prespecified substudy of the OCCUPI trial** *European Heart Journal* [[paper](https://doi.org/10.1093/eurheartj/ehag785.2724)]
- [2026] **Comparing the impact of intravascular imaging, fractional flow reserve, and angiographic guidance on one-year outcomes of PCI in patients with chronic coronary syndromes: an emulated trial** *European Heart Journal* [[paper](https://doi.org/10.1093/eurheartj/ehag785.1691)]
- [2026] **Low-contrast intravascular ultrasonography-guided percutaneous coronary intervention for contrast-associated acute kidney injury prevention in chronic kidney disease: a meta-analysis** *European Heart Journal* [[paper](https://doi.org/10.1093/eurheartj/ehag785.2791)]
- [2026] **The retina as a window to the coronary arteries: retinal ischemic perivascular lesions (RIPL) identify coronary angiographic complexity in acute coronary syndrome** *European Heart Journal* [[paper](https://doi.org/10.1093/eurheartj/ehag785.1826)]
- [2026] **Multimodal in vivo imaging of rabbit DVT-induced inflammation** *European Heart Journal* [[paper](https://doi.org/10.1093/eurheartj/ehag785.375)]
- [2026] **The relationship among cardiovascular risk factors, pericoronary inflammation, and coronary plaque vulnerability: a multimodality imaging study** *European Heart Journal* [[paper](https://doi.org/10.1093/eurheartj/ehag785.1747)]
- [2026] **Metric-Specific Ocular Magnification Artifacts in Quantitative OCT Angiography: A Controlled Image-Based Simulation Study** *Medicina* [[paper](https://doi.org/10.3390/medicina62112060)]
- [2026] **Coronary porcine studies of mechanical, morphometric, and physiological performance based on OCT /angiography of CD31-endothelial-mimetic coating stent, drug-eluting stent and bare metal stent** *European Heart Journal* [[paper](https://doi.org/10.1093/eurheartj/ehag785.4690)]
- [2026] **Multimodal In Vivo Imaging of Cutaneous Angiogenesis: A Structured Narrative Review of Dermoscopy, Dynamic OCT, and Line-Field Confocal OCT** *Diagnostics* [[paper](https://doi.org/10.3390/diagnostics16213498)]
- [2026] **The impact of OCT-guided coronary stent implantation on clinical outcomes in patients with acute coronary syndrome** *European Heart Journal* [[paper](https://doi.org/10.1093/eurheartj/ehag785.2771)]
- [2026] **OCT-A as cardiovascular imaging surrogate to demonstrate retinal capillary autoregulation during aerobic exercise** *European Heart Journal* [[paper](https://doi.org/10.1093/eurheartj/ehag785.3591)]
- [2026] **Retinal Microvascular and Neuronal Alterations in Type 2 Diabetes: Insights From a Population-Based Screening Program (START2)** *Investigative Ophthalmology & Visual Science* [[paper](https://doi.org/10.1167/iovs.67.12.61)]
- [2026] **Optical coherence tomography guidance during bioresorbable scaffold implantation: intraprocedural decision-making and post-procedural imaging outcomes** *European Heart Journal* [[paper](https://doi.org/10.1093/eurheartj/ehag785.2767)]
- [2026] **Foveal Avascular Zone and Its Associations – An Analysis Using OCTA: Results From the Gutenberg Health Study** *Translational Vision Science & Technology* [[paper](https://doi.org/10.1167/tvst.15.10.39)]
- [2026] **Clinical assessment and relationship of retinal fluorophores and microvascular modifications in early diabetic retinal disease in type 1 diabetes** *Retina* [[paper](https://doi.org/10.1097/iae.0000000000005039)]
- [2026] **Longitudinal Multimodal Retinal Imaging in Cognitively Normal Apolipoprotein E4 Carriers and Noncarriers** *Translational Vision Science & Technology* [[paper](https://doi.org/10.1167/tvst.15.10.45)]
- [2026] **Reduced photoreceptor layer thickness in early type 2 diabetes mellitus is associated with decreased contrast sensitivity: a prospective cross-sectional study** *Frontiers in Medicine* [[paper](https://doi.org/10.3389/fmed.2026.1984894)]
- [2026] **Immunopathogenesis of MEWDS and the white dot syndromes: anatomical specificity and mechanistic heterogeneity** *Frontiers in Medicine* [[paper](https://doi.org/10.3389/fmed.2026.1979898)]
- [2026] **Retinal microvascular alterations assessed by OCTA in metabolic liver disease: insights into systemic microvascular dysfunction—a systematic review and semi-quantitative synthesis** *Frontiers in Medicine* [[paper](https://doi.org/10.3389/fmed.2026.1897327)]
- [2026] **Longitudinal OCT Angiography Versus Structural OCT for Predicting Visual Field Progression in Glaucoma** *Journal of Glaucoma* [[paper](https://doi.org/10.1097/ijg.0000000000002798)]
- [2026] **Decreased superficial retinal microvascular density in alopecia areata: an OCT angiography study** *International Ophthalmology* [[paper](https://doi.org/10.1007/s10792-026-04327-w)]
- [2026] **CSCR insights in the Era of OCT-Angiography, sub-retinal fluid characteristics, choroidal flow abnormalities, and CSCR-related Choroidal Neovascular Membrane** *Research Square* [[paper](https://doi.org/10.21203/rs.3.rs-10781315/v1)]
- [2026] **Retinal and choroidal changes in patients with acute leukemia: a systematic review of OCT/OCT-A findings** *International Journal of Retina and Vitreous* [[paper](https://doi.org/10.1186/s40942-026-00961-9)]
- [2026] **Retinal imaging biomarkers and artificial intelligence in preeclampsia: a scoping review protocol** *Open Science Framework* [[paper](https://doi.org/10.17605/osf.io/v793a)]
- [2026] **Advances in Multimodal Imaging and Artificial Intelligence for the Diagnosis and Management of Diabetic Retinopathy: From Biomarkers to Personalized Care** *Medicina* [[paper](https://doi.org/10.3390/medicina62112099)]
- [2026] **Early detection and management of radiation maculopathy after plaque brachytherapy for uveal melanoma: a multimodal imaging narrative review** *Frontiers in Oncology* [[paper](https://doi.org/10.3389/fonc.2026.1926816)]
- [2026] **Occlusive retinal vasculitis with retinal neovascularization in Birdshot chorioretinopathy** *Indian Journal of Ophthalmology - Case Reports* [[paper](https://doi.org/10.4103/ijo.ijo_345_26)]
- [2026] **Multimodal Imaging of Optic Disc Melanocytoma–Associated Peripapillary Choroidal Neovascularization Treated with Ziv-Aflibercept** *TNOA Journal of Ophthalmic Science and Research* [[paper](https://doi.org/10.4103/tjosr.tjosr_243_25)]
- [2026] **Choriocapillaris Alterations in Type 1 and Type 2 Torpedo Maculopathy: A Multimodal Imaging Case Series** *Journal of Clinical Medicine* [[paper](https://doi.org/10.3390/jcm15218467)]
- [2026] **Update on non-radiologic ocular and orbital imaging in thyroid eye disease: a review** *Journal of Biomedical Optics* [[paper](https://doi.org/10.1117/1.jbo.31.10.100902)]
- [2026] **Current Approach to Coronary Calcium Management with Tips and Tricks** *Maharashtra Heart Journal* [[paper](https://doi.org/10.5005/mhj-11054-0013)]
- [2026] **TCT-628 Lesion-Specific Outcomes of IVUS-, OCT-, and Angiography-Guided PCI for Complex Coronary Lesions: A Bayesian Network Meta-Analysis** *Journal of the American College of Cardiology* [[paper](https://doi.org/10.1016/j.jacc.2026.09.775)]
- [2026] **Retinal structural and microvascular changes in patients with Chagas disease: a cross-sectional analysis** [[paper](https://doi.org/10.65034/anpabstract_cbn260136)]
- [2026] **Morphological and Perfusion Changes of the Macula Following Different Endotamponade Methods after Retinal Detachment Surgery** *Romanian Journal of Ophthalmology* [[paper](https://doi.org/10.22336/rjo.2026.57)]
- [2026] **Multimodal assessment of retinal status in Alzheimer disease and frontotemporal dementia using advanced ophthalmic imaging techniques: a review** *Ophthalmology Reports* [[paper](https://doi.org/10.17816/ov707331)]
- [2026] **Coronary revascularization strategies: From PCI versus CABG to an individualized approach** *Tạp chí Phẫu thuật và Tim mạch và Lồng ngực Việt Nam* [[paper](https://doi.org/10.47972/vjcts.v57i.1893)]
- [2026] **Perspective Chapter: Endothelial Dysfunction in MINOCA and INOCA – From Mechanisms to Clinical Approach** *IntechOpen eBooks* [[paper](https://doi.org/10.5772/intechopen.1013743)]
- [2026] **Endothelial Dysfunction in Myocardial Infarction With Non-Obstructive Coronary Arteries and Ischemia With Non-Obstructive Coronary Arteries: Mechanisms and Clinical Approach** *Zenodo (CERN European Organization for Nuclear Research)* [[paper](https://doi.org/10.5281/zenodo.23464471)]
- [2026] **Neurovascular mechanisms of high-altitude retinopathy and the potential therapeutic relevance of natural compounds** *Frontiers in Cell and Developmental Biology* [[paper](https://doi.org/10.3389/fcell.2026.2001737)]
- [2026] **Case Report: Blurring the immunological border in the diagnostic evaluation of optic neuritis** *Frontiers in Immunology* [[paper](https://doi.org/10.3389/fimmu.2026.1824655)]
- [2026] **Ultrawidefield OCT angiography in laser-treated retinopathy of prematurity** *Eye* [[paper](https://doi.org/10.1038/s41433-026-04940-0)]
- [2026] **Cross-modal fusion of OCT and OCT angiography enface for improved diagnostics of diabetic retinopathy** *Frontiers in Medicine* [[paper](https://arxiv.org/abs/2607.03959)]
- [2026] **Event-Based Progression Detection Among OCT, OCT Angiography, and Visual Field in Glaucoma** *JAMA Ophthalmology* [[paper](https://doi.org/10.1001/jamaophthalmol.2026.3545)]
- [2026] **CLINICAL-MORPHOMETRIC AND MICROCIRCULATORY CHANGES IN THE RETINA IN ARTERIAL HYPERTENSION BASED ON OCT AND OCT ANGIOGRAPHY FINDINGS** *Zenodo (CERN European Organization for Nuclear Research)* [[paper](https://doi.org/10.5281/zenodo.22648440)]
- [2026] **Retinal and choroidal structural and microvascular alterations in chronic venous disease: a multimodal EDI-OCT and OCT angiography study** *BMC Ophthalmology* [[paper](https://doi.org/10.1186/s12886-026-05337-z)]
- [2026] **An integrated temporal-spatial co-design framework for accelerated swept-source OCT angiography** *Optics & Laser Technology* [[paper](https://doi.org/10.1016/j.optlastec.2026.116517)]
- [2026] **Macular superficial capillary plexus perfusion density after panretinal photocoagulation in diabetic retinopathy: an OCT angiography study** *International Journal of Retina and Vitreous* [[paper](https://doi.org/10.1186/s40942-026-00937-9)]
- [2026] **Exploring the Maximum Detectable Percentage of Choriocapillaris Flow Deficits Within Geographic Atrophy Using SS-OCT Angiography** *Investigative Ophthalmology & Visual Science* [[paper](https://doi.org/10.1167/iovs.67.11.20)]
- [2026] **Cross-Device Field-of-View Scale Differences in Clinical OCT Angiography: Phantom Calibration and Large-Scale Clinical Validation** *medRxiv* [[paper](https://doi.org/10.64898/2026.09.04.26361850)]
- [2026] **Multimodal Imaging of Fundus Abnormalities in Stickler Syndrome: Characterization of 15 Distinct Features Using Ultra-Widefield Swept-Source OCT Angiography** *Ophthalmology Science* [[paper](https://doi.org/10.1016/j.xops.2026.101397)]
- [2026] **Retinal Microvascular Changes Associated with Concurrent Morphologic/Hematologic Response to Induction Therapy in Acute Leukemia: An Exploratory Prospective Wide-Field Swept-Source OCT Angiography Study** *Diagnostics* [[paper](https://doi.org/10.3390/diagnostics16182940)]
- [2026] **Impact of Diabetes on Outcomes of Contemporary PCI Guided by OCT vs Angiography** *JACC: Cardiovascular Interventions* [[paper](https://doi.org/10.1016/j.jcin.2026.06.028)]
- [2026] **Propagating Structural Guidance: Synthesizing Fluorescein Angiography from Fundus Images and Sparse OCT Scans** *Lecture notes in computer science* [[paper](https://arxiv.org/abs/2606.16234)] [[code](https://github.com/while-plus/OCT-guide-FFA-Syn)]
- [2026] **Intravascular Imaging–Guided Versus Angiography-Guided Percutaneous Coronary Intervention: A Reconstructed Individual Participant Data Meta-Analysis of Randomized Controlled Trials of IVUS- and OCT-Guided Strategies** *European Heart Journal Open* [[paper](https://doi.org/10.1093/ehjopen/oeag136)]
- [2026] **Evaluation of Neointimal Coverage After Guiding De-escalation of Antiplatelet Treatment in Patients with ST-elevation Myocardial Infarction Undergoing Percutaneous Coronary Intervention by Optical Coherence Tomography or Angiography: Rationale and Design of the DAPT-OCT Study** *Clinical Medicine Insights Cardiology* [[paper](https://doi.org/10.1177/11795468251394483)]
- [2026] **FlowOCT: Wavelet Flow Matching for OCT-to-OCTA Translation** *International Joint Conference on Artificial Intelligence* [[paper](https://doi.org/10.24963/ijcai.2026/213)]
- [2026] **Axial Length-Associated Structural and Microvascular Retinal Changes in Myopia: A Combined OCT and OCTA Analysis** *Translational Vision Science & Technology* [[paper](https://doi.org/10.1167/tvst.15.9.1)]
- [2026] **Optimization process after angiography-guided stent implantation: pre-specified analysis of the OCCUPI randomized trial** *European Heart Journal - Cardiovascular Imaging* [[paper](https://doi.org/10.1093/ehjci/jeag276)]
- [2026] **Explainable Multimodal OCT and OCTA Analysis Reveals Structural and Vascular Features of Mild Glaucoma Across Ethnicities** *Investigative Ophthalmology & Visual Science* [[paper](https://doi.org/10.1167/iovs.67.11.32)]
- [2026] **Age-Related Hypofluorescent Indocyanine Green Angiography Spots** *Ophthalmology Science* [[paper](https://doi.org/10.1016/j.xops.2026.101400)]
- [2026] **Outer Retinal Volume on Macular OCT Predicts Two-Year Diabetic Retinopathy Progression** *Investigative Ophthalmology & Visual Science* [[paper](https://doi.org/10.1167/iovs.67.11.35)]
- [2026] **Baseline and 3-Year Follow-Up Changes in Retinal Neurovascular Structures Assessed by OCT and OCTA in Pediatric Type 1 Diabetes Without Retinopathy** *Journal of VitreoRetinal Diseases* [[paper](https://doi.org/10.1177/24741264261484021)]
- [2026] **Mapping the Intelligence: A Bibliometric Analysis of Artificial Intelligence and Machine Learning Applications in Retinal OCT for Neurodegenerative Diseases** *Photodiagnosis and Photodynamic Therapy* [[paper](https://doi.org/10.1016/j.pdpdt.2026.105662)]
- [2026] **Search strategy for a Prognostic Review on the use of OCT-A parameters as a biomarker in multiple sclerosis** *OSF Preprints (OSF Preprints)* [[paper](https://osf.io/pyhw2)]
- [2026] **Longitudinal retinal and choroidal microvascular changes in carotid artery stenosis: Comparative outcomes of surgical and medical management using optical coherence tomography angiography** *Neurology Asia* [[paper](https://doi.org/10.54029/2026fea)]
- [2026] **Сітківка як мішень ранніх змін при цукровому діабеті, метаболічному синдромі та інсулінорезистентності (огляд літератури)** *The Scientific Issues of Ternopil Volodymyr Hnatiuk National Pedagogical University Series pedagogy* [[paper](https://medtech.mphu.edu.ua/article/view/352120)]
- [2026] **The retina as a target of early changes in diabetes, metabolic syndrome, and insulin resistance (literature review)** *Modern medical technology* [[paper](https://doi.org/10.14739/mmt.2026.3.352120)]
- [2026] **Swept-source OCT/OCTA quantitative biomarkers and early visual response after faricimab switch in type 1 macular neovascularization** *BMC Ophthalmology* [[paper](https://doi.org/10.1186/s12886-026-05349-9)]
- [2026] **Evidence and Consensus-Based Imaging Guidelines in Ocular Toxoplasmosis Multimodal Imaging in Uveitis Task Force Report 14** *Ophthalmology Retina* [[paper](https://doi.org/10.1016/j.oret.2026.08.026)]
- [2026] **A Review of the Use of Artificial Intelligence in Ophthalmology Imaging: Approximation to Ocular Histopathology** *Apmis* [[paper](https://doi.org/10.1111/apm.70253)]
- [2026] **Retinal Features and Preserved Vision in ENPP1 Deficiency: Long-Term Insights from Multimodal Imaging and Electrophysiology** *International Journal of Molecular Sciences* [[paper](https://doi.org/10.3390/ijms27188401)]
- [2026] **Predicting the progression of glaucomatous optic neuropathy. Part 1. Biomarkers** *National Journal glaucoma* [[paper](https://doi.org/10.53432/2078-4104-2026-25-3-74-84)]
- [2026] **EFFECT OF CONTINUOUS POSITIVE AIRWAY PRESSURE ON THE RETINAL NERVE FIBER LAYER AND CHOROIDAL PERFUSION IN PATIENTS WITH OBSTRUCTIVE SLEEP APNEA: A SYSTEMATIC REVIEW** *LUMEN ET VIRTUS* [[paper](https://doi.org/10.56238/levv17n64-004)]
- [2026] **Clinical and Multimodal Imaging Features of Familial Exudative Vitreoretinopathy: The Genetic and Phenotypic Spectrum** *Clinical ophthalmology* [[paper](https://doi.org/10.2147/opth.s632710)]
- [2026] **In Vivo Imaging of Cone Photoreceptors in Mucopolysaccharidosis Type II and Retinal Degeneration: A case report** *Case Reports in Ophthalmology* [[paper](https://doi.org/10.1159/cop/acaag022)]
- [2026] **Supplemental Material for: In Vivo Imaging of Cone Photoreceptors in Mucopolysaccharidosis Type II and Retinal Degeneration: A case report** *Figshare* [[paper](https://doi.org/10.6084/m9.figshare.33523333)]
- [2026] **Retinal and Choroidal Structure and Microvasculature in Dementia With Lewy Bodies and Alzheimer Disease** *Journal of VitreoRetinal Diseases* [[paper](https://doi.org/10.1177/24741264261479309)]
- [2026] **Multifocal Posterior Pigment Epitheliopathy in a Pachychoroid Eye Following Ahmed Glaucoma Valve Implantation: A Case Report** *Cureus* [[paper](https://doi.org/10.7759/cureus.116080)]
- [2026] **PROSPECTS FOR THE USE OF OPTICAL COHERENCE TOMOGRAPHY IN ANGIOGRAPHIC MODE IN THE FOLLOW-UP OF PATIENTS WITH PTERYGIUM TREATMENT USING TWOCOMPONENT AUTOLOGOUS FIBRIN GLUE** *Bulletin of Pirogov National Medical & Surgical Center* [[paper](https://doi.org/10.25881/20728255_2026_21_3_58)]
- [2026] **AI-Enabled Retina-to-Brain Biomarkers for Silent Stroke Screening and Personalized Stroke Management** *IntechOpen eBooks* [[paper](https://doi.org/10.5772/intechopen.1017580)]
- [2026] **Multimodal imaging of retinal astrocytic hamartoma in two patients with tuberous sclerosis complex** *Revista de Medicina da UFC* [[paper](https://doi.org/10.36517/rmufc.v66e94132.2026)]
- [2026] **Prominent clinical, structural, and vascular features of adult-onset foveomacular vitelliform dystrophy: a comparative study with subgroup analysis** *Clinical and Experimental Optometry* [[paper](https://doi.org/10.1080/08164622.2026.2727578)]
- [2026] **Multimodal Imaging of Choroidal Tumors: What Ultrasonography Still Uniquely Provides** *Journal of Clinical & Translational Ophthalmology* [[paper](https://doi.org/10.3390/jcto4030023)]
- [2026] **Dynamics of structural and microcirculatory changes in the retina and optic nerve in patients with multiple sclerosis** *Russian Ophthalmological Journal* [[paper](https://doi.org/10.21516/2072-0076-2026-19-3-79-87)]
- [2026] **Accuracy of Angiographic Identification of Culprit Lesions in Women With MINOCA** *Circulation Cardiovascular Interventions* [[paper](https://doi.org/10.1161/circinterventions.126.016979)]
- [2026] **Retinal and Choroidal Vascular Changes Associated with Vitamin D Deficiency** *Nutrients* [[paper](https://doi.org/10.3390/nu18183006)]
- [2026] **Rethinking choriocapillaris OCTA interpretation—The case of optics misleading biology** *Eye* [[paper](https://doi.org/10.1038/s41433-026-04920-4)]
- [2026] **Intravascular Imaging-Guided Percutaneous Coronary Intervention for Calcified Coronary Lesions** *JACC Advances* [[paper](https://doi.org/10.1016/j.jacadv.2026.103237)]
- [2026] **Retina as a window to systemic hypertension: From hypertensive retinopathy to artificial intelligence-driven microvascular biomarkers** *World Journal of Hypertension* [[paper](https://doi.org/10.5494/wjh.124669)]
- [2026] **Spatial Mismatch Between Angiographic Obstruction and Plaque Destabilization in Acute Coronary Syndromes: A Conceptual Narrative Review** *Catheterization and Cardiovascular Interventions* [[paper](https://doi.org/10.1002/ccd.70913)]
- [2026] **Beyond Anti-VEGF: Toward Integrated Precision Care in Diabetic Retinal Disease** *Pharmaceutics* [[paper](https://doi.org/10.3390/pharmaceutics18091178)]
- [2026] **Microvessel Rupture and Intraplaque Hemorrhage** *JACC Case Reports* [[paper](https://doi.org/10.1016/j.jaccas.2026.110405)]
- [2026] **Looking Beyond the Surface: Multimodal Assessment of Subclinical Microvascular Changes in Juvenile SLE Using OCTA and Nailfold Capillaroscopy** *Ocular Immunology and Inflammation* [[paper](https://doi.org/10.1080/09273948.2026.2734575)]
- [2026] **Bridging Mechanism and Therapy in Ocular Disease: Mitochondrial, Vascular, and Immune Pathways in the Eye** *Life* [[paper](https://doi.org/10.3390/life16101624)]
- [2026] **Diabetic retinal neurovascular unit injury: mechanisms, imaging evaluation, and integrated therapeutic strategies** *Frontiers in Medicine* [[paper](https://doi.org/10.3389/fmed.2026.1966747)]
- [2026] **Multimodal Imaging Patterns in Chronic, Clinically Inactive Vogt–Koyanagi–Harada Disease** *Figshare* [[paper](https://doi.org/10.6084/m9.figshare.33496159)]
- [2026] **Ocular multi-modal imaging features in an Asian type II Waardenburg syndrome patient: a case report** *BMC Ophthalmology* [[paper](https://doi.org/10.1186/s12886-026-05309-3)]
- [2026] **Towards Quantitative OCTA: A Comparison of Numerical Simulations and Experimental Microchannel Flow** [[paper](https://doi.org/10.1364/opticaopen.33739516)]
- [2026] **Subretinal integration of a vascular endothelial growth factor slow-release gelatin functionalized cell carrier for retinal pigment epithelium cell therapy** *International Journal of Biological Macromolecules* [[paper](https://doi.org/10.1016/j.ijbiomac.2026.154685)]
- [2026] **Digital stent enhancement for coronary stent optimization during PCI: evidence, applications, and future directions** *Cardiovascular Intervention and Therapeutics* [[paper](https://doi.org/10.1007/s12928-026-01340-9)]
- [2026] **Intravascular imaging in myocardial infarction and ischemia with nonobstructive coronary arteries** *Cardiovascular Intervention and Therapeutics* [[paper](https://doi.org/10.1007/s12928-026-01343-6)]
- [2026] **Practical Use of Intravascular Imaging for Clinical Decision-Making During Drug-Eluting Stent Implantation** *Journal of the Medical Association of Thailand* [[paper](https://doi.org/10.35755/jmedassocthai.2026.9.04546)]
- [2026] **Deep nasal capillary plexus density is associated with preclinical diabetic retinopathy** *Scientific Reports* [[paper](https://doi.org/10.1038/s41598-026-72224-4)]
- [2026] **Multimodal retinal imaging–based assessment of large language models for the differential diagnosis of retinal vascular occlusion** *Archives of Ophthalmological Research* [[paper](https://doi.org/10.51271/aor-0056)]
- [2026] **Dexamethasone Sustained-Release Implant Enhances Early Visual Recovery Following Minimally Invasive Vitrectomy for Idiopathic Epiretinal Membrane: A Retrospective Cohort Study** *Current Medicinal Chemistry* [[paper](https://doi.org/10.2174/0109298673474636260830071623)]
- [2026] **Surface micro-patterned drug-coated balloon enhances early biological efficacy in a porcine coronary in-stent restenosis model** *PLoS ONE* [[paper](https://doi.org/10.1371/journal.pone.0359232)]
- [2026] **Quantitative assessment of foveal vascular bed** *Russian Ophthalmological Journal* [[paper](https://doi.org/10.21516/2072-0076-2026-19-3-88-92)]
- [2026] **Fundus features of acute macular neuroretinopathy after SARSCoV2 infection** *Medicine* [[paper](https://doi.org/10.1097/md.0000000000049217)]
- [2026] **INTRAVASCULAR ULTRASOUND (IVUS): PRINCIPLE, TECHNOLOGY & CLINICAL APPLICATIONS IN CARDIOVASCULAR IMAGING** *Iterative International Publishers eBooks* [[paper](https://doi.org/10.58532/nbennur3368c4)]
- [2026] **Artificial Intelligence for Distinguishing Glaucoma From Its Mimickers: A Narrative Review of Diagnostic Pitfalls, Validation Gaps, and Clinical Translation** *Eye & ENT Research* [[paper](https://doi.org/10.1002/eer3.70062)]
- [2026] **Bilateral Chronic Central Serous Chorioretinopathy Leads to Macular Atrophy: A Case Report** *Cureus* [[paper](https://doi.org/10.7759/cureus.115772)]
- [2026] **Case Report: Neuroretinitis following combination checkpoint inhibition therapy with nivolumab and ipilimumab for stage IIIC melanoma** *Frontiers in Oncology* [[paper](https://doi.org/10.3389/fonc.2026.1872343)]
- [2026] **Case Report: Bilateral optic disc edema with papillophlebitis-like features following combined cisplatin and capecitabine chemotherapy** *Frontiers in Ophthalmology* [[paper](https://doi.org/10.3389/fopht.2026.1961914)]
- [2026] **Mechanisms and therapeutic insights from zebrafish models of wound healing** *Frontiers in Cell and Developmental Biology* [[paper](https://doi.org/10.3389/fcell.2026.1943284)]
- [2026] **Retinal neurovascular alterations are associated with optic radiation microstructure in adrenomyeloneuropathy: A susceptibility separation MRI study** *Open Research (University of Surrey)* [[paper](https://doi.org/10.1002/viw2.70210)]
- [2026] **Traduction et republication de : « Recommandations françaises pour l’utilisation de l’imagerie au cours de l’artérite à cellules géantes »** *La Revue de Médecine Interne* [[paper](https://doi.org/10.1016/j.revmed.2026.08.017)]
- [2026] **Comment on: ‘Optical coherence tomography angiography imaging characteristics and clinical significance of the foveal vertical hyperreflective line in patients with macular neovascularisation’** *Eye* [[paper](https://doi.org/10.1038/s41433-026-04861-y)]
- [2026] **Wide-field optical coherence tomography angiography detects alterations in the early retinal and choroidal microvasculature and related fundus indicators in patients with SLE** *Photodiagnosis and Photodynamic Therapy* [[paper](https://doi.org/10.1016/j.pdpdt.2026.105641)]
- [2026] **Advances in the management of retinopathy of prematurity: novel therapeutic approaches and evolving protocols for diagnosis and monitoring** *Pediatria Polska* [[paper](https://doi.org/10.5114/polp/219899)]
- [2026] **Variable Temporal Interval OCTA Velocimetry Enables Wide-Range Hemodynamic Mapping in Hyperoxia Models** *Investigative Ophthalmology & Visual Science* [[paper](https://doi.org/10.1167/iovs.67.11.26)]
- [2026] **Intravitreal exposure to the SARS-CoV-2 spike protein is associated with aggravated retinal lesions in a murine model of central retinal vein occlusion** *Frontiers in Medicine* [[paper](https://doi.org/10.3389/fmed.2026.1794421)]
- [2026] **The effect of removal and preservation of the internal limiting membrane on parameters of the microvascular bed and retinal thickness in the macular area after surgery for idiopathic epiretinal fibrosis in patients of the older age group** *Russian Ophthalmological Journal* [[paper](https://doi.org/10.21516/2072-0076-2026-19-3-34-41)]
- [2026] **TREATMENT OF THE CONSEQUENCES OF THE EYEBALL CONTUSION WITH POSTTRAUMATIC RETINOPATHY, CHOROIDAL SCAR: A CLINICAL CASE** *Journal of clinical practice* [[paper](https://doi.org/10.17816/clinpract701060)]
- [2026] **Chorioretinal microvascular changes in patients with type 1 diabetes mellitus in the absence of diabetic retinopathy - an OCTA study** *Биомедицинска истраживања* [[paper](https://doi.org/10.59137/bii202601699t)]
- [2026] **Susac syndrome: an imaging-led approach to differential diagnosis and management, with an illustrative postpartum case** *The Egyptian Journal of Neurology Psychiatry and Neurosurgery* [[paper](https://doi.org/10.1186/s41983-026-01233-x)]
- [2026] **Choriocapillaris Dysfunction in Retinal Diseases: Multimodal Imaging Biomarkers, Pathophysiological Insights, and Emerging Clinical Applications** *Biomedicines* [[paper](https://doi.org/10.3390/biomedicines14102173)]
- [2026] **Ultra-Widefield OCTA Mapping of Epiretinal Macrophage-Like Cells in Patients With Retinal Vein Occlusion** *Translational Vision Science & Technology* [[paper](https://doi.org/10.1167/tvst.15.9.9)]
- [2026] **Temporal trends and clinical characteristics of drug-coated balloon angioplasty for de novo coronary lesions: A 6-year analysis from the ORPKI registry** *American Heart Journal* [[paper](https://doi.org/10.1016/j.ahj.2026.107609)]
- [2026] **Increased Local Expression of Interleukin-1β in Patients with Acute Myocardial Infarction with Local Layered Plaque** *Dove Medical Press (Taylor and Francis Group)* [[paper](https://www.dovepress.com/increased-local-expression-of-interleukin-1-in-patients-with-acute-myo-peer-reviewed-fulltext-article-JIR)]
- [2026] **Nailfold Capillaroscopy, Ocular Microvascular Imaging and Clinical Phenotypes in Systemic Sclerosis: Protocol for a Scoping Review** *Open Science Framework* [[paper](https://doi.org/10.17605/osf.io/b5y7x)]
- [2026] **Effect of leech therapy (hirudotherapy) combined with Ayurveda intervention in macular branch retinal vein occlusion in a case of sarcoidosis: A case report** *Journal of Research in Ayurvedic Sciences* [[paper](https://doi.org/10.4103/jras.jras_253_24)]
- [2026] **Association of Elevated Lipoprotein(a) levels with vulnerable plaque features assessed by multimodality coronary imaging in patients with coronary artery disease: A systematic review and Meta-analysis** *IJC Heart & Vasculature* [[paper](https://doi.org/10.1016/j.ijcha.2026.102013)]
- [2026] **Atypical presumed ocular histoplasmosis syndrome: A Case Report** *The Annals of Clinical and Analytical Medicine* [[paper](https://doi.org/10.4328/acam.23023)]
- [2026] **RETINAL NEUROVASCULAR ALTERATIONS DETECTED BY OCT AND OCTA IN PRE-DIALYSIS CHRONIC KIDNEY DISEASE STAGES 1–3: A SYSTEMATIC REVIEW AND META-ANALYSIS** *Congresso Brasileiro de Nefrologia (CBN)* [[paper](https://doi.org/10.65034/bjnabstract-cbn260176)]
- [2026] **Crown tip elongation before detachment during orbital atherectomy in a severely calcified coronary lesion** *European Heart Journal - Case Reports* [[paper](https://doi.org/10.1093/ehjcr/ytag748)]
- [2026] **Clinical and ophthalmological patterns of myopia onset and progression in ukrainian patients of different age groups** *Wiadomości Lekarskie* [[paper](https://doi.org/10.36740/wlek/237514)]
- [2026] **Optic Disc Melanocytoma: A Rare Case of Hamartoma** *Pakistan Journal of Clinical Research* [[paper](https://doi.org/10.65761/pjcr.2026.330)]
- [2026] **Regional macular structure and microvasculature in children with low-to-moderate myopia: a cross-sectional OCT and OCTA study** *Photodiagnosis and Photodynamic Therapy* [[paper](https://doi.org/10.1016/j.pdpdt.2026.105633)]
- [2026] **Macular Telangiectasia Type 2: Current and Emerging Diagnostic Imaging Modalities** *Klinische Monatsblätter für Augenheilkunde* [[paper](https://doi.org/10.1055/a-2937-4106)]
- [2026] **Topographical Evaluation of Neovessels in Proliferative Diabetic Retinopathy by Using a Multimodal Imaging Approach** *Journal of Clinical Medicine* [[paper](https://doi.org/10.3390/jcm15176762)]
- [2026] **Transient superficial retinal infiltrates in Behçet uveitis mimicking infectious retinitis: diagnostic pitfalls and multimodal imaging clues** *Journal of Ophthalmic Inflammation and Infection* [[paper](https://doi.org/10.1186/s12348-026-00637-3)]
- [2026] **Predicting risk of progression of early to late AMD in the aging eye through imaging and multimodal evaluation: PRIME study protocol** *PLoS ONE* [[paper](https://doi.org/10.1371/journal.pone.0355953)]
- [2026] **Short-term retinal microvascular and structural changes after epi-on and epi-off corneal cross-linking assessed by SD-OCTA** *International Ophthalmology* [[paper](https://doi.org/10.1007/s10792-026-04212-6)]
- [2026] **Retinal Microvascular Effects of Internal Limiting Membrane Peeling: A Meta-Analysis** *Figshare* [[paper](https://doi.org/10.6084/m9.figshare.33386236)]
- [2026] **Hormonal metabolic burden in diabetic retinopathy: the diabetic retina as an endocrine-responsive target organ** *Frontiers in Endocrinology* [[paper](https://doi.org/10.3389/fendo.2026.1899237)]
- [2026] **Quantitative analysis of choroidal and retinal thickness and blood flow in a rat model of lens-induced myopia using OCTA** *PLoS ONE* [[paper](https://doi.org/10.1371/journal.pone.0357037)]
- [2026] **Single-cell RNA sequencing of subretinal fluid reveals an immunosuppressive macrophage phenotype in exudative retinal detachment: a case report** *BMC Ophthalmology* [[paper](https://doi.org/10.1186/s12886-026-05278-7)]
- [2026] **VAMAE: Vessel-Aware Masked Autoencoders for OCT Angiography** *Lecture notes in computer science* [[paper](https://arxiv.org/abs/2604.06583)]
- [2026] **Image Quality as an Important Confounder in Quantitative OCT Angiography: A Review with Quantitative Synthesis** *Medical Sciences* [[paper](https://doi.org/10.3390/medsci14040498)]
- [2026] **VISUALIZING VASCULAR EFFECTS OF SELECTIVE SEROTONIN REUPTAKE INHIBITORS: An OCT Angiography Perspective** *Retina* [[paper](https://doi.org/10.1097/iae.0000000000004978)]
- [2026] **Evaluation of the retinal and choroidal microvasculature in retinitis pigmentosa using OCT-angiography: a meta-analysis** *Therapeutic Advances in Ophthalmology* [[paper](https://doi.org/10.1177/25158414261471361)]
- [2026] **Current perspectives on the use of intracoronary imaging in interventional practice in the Asia-Pacific** *Cardiovascular Intervention and Therapeutics* [[paper](https://doi.org/10.1007/s12928-026-01337-4)]
- [2026] **Fifth Universal Definition of Myocardial Infarction (2026)** *Journal of the American College of Cardiology* [[paper](https://doi.org/10.1016/j.jacc.2026.07.025)]
- [2026] **Deep Learning Assessment of Intraretinal Microvascular Abnormalities in Diabetic Retinopathy on Swept-Source OCT Angiography** *Ophthalmology Science* [[paper](https://doi.org/10.1016/j.xops.2026.101356)]
- [2026] **Deep Learning Applications in OCT and OCT Angiography for Retinal Disease Diagnosis: A Review** *Edinburgh Napier Research Repository (Edinburgh Napier University)* [[paper](https://napier-repository.worktribe.com/file/5195723/1/Deep%20Learning%20Applications%20In%20OCT%20And%20OCT%20Angiography%20For%20Retinal%20Disease%20Diagnosis%3A%20A%20Review)]
- [2026] **OCT-Angiography Findings in Acute Diffuse Unilateral Subacute Neurorretinitis: A Case Report** *Figshare* [[paper](https://figshare.com/articles/journal_contribution/OCT-Angiography_Findings_in_Acute_Diffuse_Unilateral_Subacute_Neurorretinitis_A_Case_Report/32928922)]
- [2026] **Intraocular pressure spikes after intravitreal injection and their impact on OCT angiography** *Frontiers in Neuroscience* [[paper](https://doi.org/10.3389/fnins.2026.1819373)]
- [2026] **Differentiating Features of OCT Angiography Parameters in Different Stages of Diabetic Macular Edema** *The Egyptian Journal of Hospital Medicine* [[paper](https://doi.org/10.21608/ejhm.2026.522609)]
- [2026] **Retinal ischemic perivascular lesions in patients with pulmonary embolism: an OCT angiography study** *Graefe s Archive for Clinical and Experimental Ophthalmology* [[paper](https://doi.org/10.1007/s00417-026-07409-8)]
- [2026] **Inter‐eye microvascular asymmetry across stages of diabetic retinopathy: An OCT angiography study** *Acta Ophthalmologica* [[paper](https://doi.org/10.1111/aos.70202)]
- [2026] **Structural and microvascular retinal changes in tamoxifen users assessed by optical coherence tomography and OCT angiography** *Graefe s Archive for Clinical and Experimental Ophthalmology* [[paper](https://doi.org/10.1007/s00417-026-07416-9)]
- [2026] **Reference Percentiles for Macular Vessel Density by OCT Angiography and Their Association with Systemic Diseases in Chinese Adults** *Ophthalmology Science* [[paper](https://doi.org/10.1016/j.xops.2026.101332)]
- [2026] **Adaptive scan intervals in ultrawide-field OCT angiography achieved by a bidirectional interleaved approach** *Biomedical Optics Express* [[paper](https://doi.org/10.1364/boe.606139)]
- [2026] **Coronary Vulnerable and High-Risk Plaque: Current Concepts, Selective Preventive PCI, and an ISIC Position Statement** *Indonesian Journal of Cardiology* [[paper](https://doi.org/10.30701/ijc.2316)]
- [2026] **Necessity of Percutaneous Coronary Intervention Evaluated by Low-Pressure Balloon Occlusion and Improvement of Postoperative Clinical Symptoms in Patients with Intermediate Lesions** *International Journal of General Medicine* [[paper](https://doi.org/10.2147/ijgm.s602037)]
- [2026] **Editorial: Glimpse to the past – the evolution of the role of Imaging in cardio therapeutics** *Frontiers in Cardiovascular Medicine* [[paper](https://doi.org/10.3389/fcvm.2026.1900003)]
- [2026] **Deep Learning-assisted AMD Staging based on OCT and OCT Angiography** *arXiv (Cornell University)* [[paper](https://arxiv.org/abs/2606.05379)]
- [2026] **Three-Dimensional Retinal Microvasculature Restoration in OCT Angiography** *arXiv (Cornell University)* [[paper](https://arxiv.org/abs/2606.05375)]
- [2026] **Age-Dependent Retinal Parameter Correlation Patterns on OCT and OCT Angiography in Children and Adults** *Journal of Clinical Medicine* [[paper](https://doi.org/10.3390/jcm15124778)]
- [2026] **Qualitative and Quantitative Assessment of Restored Capillary Perfusion on OCT Angiography in Diabetic Macular Ischemia** *Translational Vision Science & Technology* [[paper](https://doi.org/10.1167/tvst.15.6.20)]
- [2026] **Retinal Microvascular Changes on OCT-Angiography in Preclinical Alzheimer’s Disease: A Prospective Indonesian Cohort Study** *Sriwijaya Journal of Ophthalmology* [[paper](https://doi.org/10.37275/sjo.v8i1.134)]
- [2026] **Retinal Microvascular Signatures as Early Predictors of Cardiovascular Risk: Integrating Pathophysiology, Molecular Insights, and Artificial Intelligence** *The American Journal of Cardiology* [[paper](https://doi.org/10.1016/j.amjcard.2026.05.035)]
- [2026] **OCT angiography in demyelinating optic neuritis** *Modern technologies in ophtalmology* [[paper](https://doi.org/10.25276/2312-4911-2026-3-60-61)]
- [2026] **Evaluation of macular microcirculation in prediabetic patients using OCT angiography** *Photodiagnosis and Photodynamic Therapy* [[paper](https://doi.org/10.1016/j.pdpdt.2026.105533)]
- [2026] **Multimodal OCT and OCT-Angiography Findings in Behçet Disease: Evidence of Persistent Microvascular Alterations and Association with Fluorescein Angiography** *Research Square* [[paper](https://doi.org/10.21203/rs.3.rs-9581546/v1)]
- [2026] **Neovascular tuft with vitreous extension on OCT angiography in central retinal vein occlusion** *Eye* [[paper](https://doi.org/10.1038/s41433-026-04547-5)]
- [2026] **The expanding role of OCT angiography in clinical practice: focus on age-related macular degeneration** *Expert Review of Ophthalmology* [[paper](https://doi.org/10.1080/17469899.2026.2666932)]
- [2026] **Morphology-aware distillation for lightweight retinal vessel segmentation across fundus photography and OCT angiography** *Frontiers in Cell and Developmental Biology* [[paper](https://doi.org/10.3389/fcell.2026.1825518)]
- [2026] **OCT-Angiography Based Blood Flow Evidence as a Surrogate of Disease Activity in Polypoidal Choroidal Vasculopathy** *Research Square* [[paper](https://doi.org/10.21203/rs.3.rs-9187022/v1)]
- [2026] **The role of optical coherence tomography in the comprehensive examination of patients with stroke** *Archive of Ukrainian Ophthalmology* [[paper](https://doi.org/10.22141/2309-8147.14.1.2026.433)]
- [2026] **Optical coherence tomography in neurovascular intervention: Technical aspects and emerging directions** *Diagnostic and Interventional Imaging* [[paper](https://doi.org/10.1016/j.diii.2026.04.003)]
- [2026] **STENT THROMBOSIS: AN UPDATED CLINICAL OVERVIEW FROM CLASSIFICATION TO MANAGEMENT** *European Heart Journal Supplements* [[paper](https://doi.org/10.1093/eurheartjsupp/suag058.515)]
- [2026] **When OCT and OCT Angiography Disagree** *JAMA Ophthalmology* [[paper](https://doi.org/10.1001/jamaophthalmol.2026.0709)]
- [2026] **Three-dimensional OCT Angiography Visualization of Vortex Vein Varix** *Ophthalmology* [[paper](https://doi.org/10.1016/j.ophtha.2026.03.008)]
- [2026] **Differentiating Alzheimer’s disease and vascular dementia via combined OCT and OCT‑angiography analysis** *Scientific Reports* [[paper](https://doi.org/10.1038/s41598-026-47556-w)]
- [2026] **DDNet: dual-domain network for OCT angiography retinal vessel segmentation** *The Journal of Supercomputing* [[paper](https://doi.org/10.1007/s11227-026-08536-z)]
- [2026] **Potential of OCT angiography in evaluating the effectiveness of treatment for choroidal melanoma (preliminary results)** *Russian Annals of Ophthalmology* [[paper](https://doi.org/10.17116/oftalma202614202171)]
- [2026] **Longitudinal evaluation of optic nerve head perfusion after phacoemulsification using OCT angiography** *International Ophthalmology* [[paper](https://doi.org/10.1007/s10792-026-04070-2)]
- [2026] **Comparison of Foveal Avascular Zone Parameters in Diabetic Retinopathy and Normal Retina on Optical Coherence Tomography Angiography Using Automated Software** *Journal of Bahria University Medical and Dental College* [[paper](https://doi.org/10.51985/jbumdc2025647)]
- [2026] **What we don’t see, we don’t treat: sex, risk, and recognition in myocardial infarction with non-obstructive coronary arteries** *European Journal of Preventive Cardiology* [[paper](https://doi.org/10.1093/eurjpc/zwag199)]
- [2026] **Prevalence of Glaucoma in Patients with Cardiovascular Disease** *Journal of MedVerse Research & Practice* [[paper](https://doi.org/10.65188/nurexus.1076)]
- [2026] **In vivo OCT angiography of mouse ovary** *Harnessing Light-Based Technologies for Reproductive, Maternal, and Neonatal Health: From Fundamental Discovery to Translation* [[paper](https://doi.org/10.1117/12.3080975)]
- [2026] **Novel approach for embryonic 4D quantitative OCT angiography** *Dynamics and Fluctuations in Biomedical Photonics* [[paper](https://doi.org/10.1117/12.3084312)]
- [2026] **A Clinical Approach to Establishing Normative Data in Pediatric OCT Angiography** *Journal of Pediatric Ophthalmology & Strabismus* [[paper](https://doi.org/10.3928/01913913-20251204-03)]
- [2026] **Biomarkers of Preclinical Diabetic Retinopathy Detected by OCT Angiography—A Descriptive Review** *Life* [[paper](https://doi.org/10.3390/life16030496)]
- [2026] **Long-Term Reproducibility of OCT Angiography Parameters in Patients with High Myopia** *Ophthalmology Science* [[paper](https://doi.org/10.1016/j.xops.2026.101154)]
- [2026] **Accuracy and reliability of artery–vein differentiation in small-field macular OCT angiography** *Journal of medical imaging* [[paper](https://doi.org/10.1117/1.jmi.13.2.025501)]
- [2026] **Dynamic, volumetric, quantitative OCT angiography of the cardiovascular system in early mouse embryonic development** *Diagnostic and Therapeutic Applications of Light in Cardiology* [[paper](https://doi.org/10.1117/12.3079849)]
- [2026] **Optical Coherence Tomography Angiography in Patients with Mixed Connective Tissue Disease** *Biomedicines* [[paper](https://doi.org/10.3390/biomedicines14030612)]
- [2026] **Left Main Percutaneous Coronary Intervention** *Wiley eBooks* [[paper](https://doi.org/10.1002/9781394374977.ch10)]
- [2026] **Mechanisms and management of acute coronary syndromes** *European Heart Journal* [[paper](https://doi.org/10.1093/eurheartj/ehag202)]
- [2026] **Editorial: Application of deep learning in biomedical image processing** *Frontiers in Molecular Biosciences* [[paper](https://doi.org/10.3389/fmolb.2026.1816401)]
- [2026] **Editorial: Cardiovascular calcification: disease mechanisms, clinical phenotypes and therapeutic strategies** *Frontiers in Cardiovascular Medicine* [[paper](https://doi.org/10.3389/fcvm.2026.1820272)]
- [2026] **Swept-Source OCT and OCT Angiography Biomarkers in Dry AMD Treated with Photobiomodulation: A Prospective Study** *Photobiomodulation Photomedicine and Laser Surgery* [[paper](https://doi.org/10.1177/25785478251385768)]
- [2026] **Repeatability, reproducibility, and agreement regarding measurement of choroidal vascularity index between OCT and OCT angiography** *International Journal of Ophthalmology* [[paper](https://doi.org/10.18240/ijo.2026.03.10)]
- [2026] **Characterization of Retinal Microvascular Changes in Obstructive Sleep Apnea Using OCT Angiography** *Ophthalmology* [[paper](https://doi.org/10.1016/j.ophtha.2026.01.030)]
- [2026] **Microvascular markers in systemic sclerosis: a comparative OCT-angiography and nailfold videocapillaroscopy study** *Graefe s Archive for Clinical and Experimental Ophthalmology* [[paper](https://doi.org/10.1007/s00417-026-07123-5)]
- [2026] **Using OCT Angiography to Predict Diabetic Retinopathy Progression and Vision Decline in a Multiethnic Cohort** *Ophthalmology Science* [[paper](https://doi.org/10.1016/j.xops.2026.101111)]
- [2026] **3D Modeling and Analysis in OCT-Angiography: Enhancing Diabetic Retinopathy Diagnosis and Vascular Assessment** *Communications in computer and information science* [[paper](https://doi.org/10.1007/978-3-032-14908-4_2)]
- [2026] **Combined Hamartoma of the Retina and Retinal Pigment Epithelium: The Contribution of Optical Coherence Tomography in Redefining Its Development and Natural History – A Case Series** *Case Reports in Ophthalmology* [[paper](https://doi.org/10.1159/000551030)]
- [2026] **Optical coherence tomography biomarkers in central serous chorioretinopathy: a review** *Russian Medicine* [[paper](https://doi.org/10.17816/medjrf690247)]
- [2026] **Development, image interpretation, clinical experience, and applications of optical coherence tomography in neurointerventional surgery** *Journal of NeuroInterventional Surgery* [[paper](https://doi.org/10.1136/jnis-2025-024359)]
- [2026] **ARTIFICIAL INTELLIGENCE IN CARDIOLOGY: APPLICATIONS ACROSS ELECTROCARDIOGRAPHY AND CARDIOVASCULAR IMAGING** *International Journal of Innovative Technologies in Social Science* [[paper](https://doi.org/10.31435/ijitss.1(49).2026.4856)]
- [2026] **Cardiovascular Risk and Hepatic Steatosis in Patients Treated at A Level 2 Hospital** *International Journal of Medical Science and Clinical Research Studies* [[paper](https://doi.org/10.47191/ijmscrs/v6-i2-20)]
- [2026] **Combining OCT and OCT angiography improves differentiation of mild cognitive impairment and Alzheimer’s disease** *Alzheimer s Research & Therapy* [[paper](https://doi.org/10.1186/s13195-026-01955-3)]
- [2026] **Segmentation of macula’s center in OCT angiography images of diabetic patients** *Repository of the University of Ljubljana (University of Ljubljana)* [[paper](https://repozitorij.uni-lj.si/IzpisGradiva.php?id=178198)]
- [2026] **En Face Optical Coherence Tomography and OCT Angiography in the Pathoanatomy of Inflammatory Macular Disease** *American Journal of Ophthalmology* [[paper](https://doi.org/10.1016/j.ajo.2025.12.031)]
- [2026] **Automated Nonperfusion Quantification in Diabetic Retinopathy on Ultra-Widefield Swept-Source OCT Angiography** *Ophthalmology Science* [[paper](https://doi.org/10.1016/j.xops.2025.101059)]
- [2026] **IRNet: implicit representation-assisted OCT angiography super-resolution and denoising from raw OCT B-scans** *DR-NTU (Nanyang Technological University)* [[paper](https://hdl.handle.net/10356/214686)]
- [2026] **Imaging the Retina Using Optical Coherence Tomography Angiography and Electroretinography: A Study Using Emmetropic, Myopic and Glaucomatous Eyes** [[paper](https://doi.org/10.59019/kunb5088)]
- [2026] **The silent neurodegeneration in diabetic retina: Cross-sectional analysis and comparison of spectral-domain optical coherence tomography-based ganglion cell–inner plexiform layer thickness and inner retinal layers thickness** *Kerala Journal of Ophthalmology* [[paper](https://doi.org/10.4103/kjo.kjo_43_25)]
- [2026] **The role of optical coherence tomography angiography in diseases of the posterior segment of the eye** *Medicinska istrazivanja* [[paper](https://doi.org/10.5937/medi0-67120)]
- [2026] **Reconsider the future of interventional cardiology: restoration, reappraisal, and revolution** *Cardiology Plus* [[paper](https://doi.org/10.1097/cp9.0000000000000155)]
- [2026] **OCTAGON: Retinal OCT angiography images and foveal avascular zone annotations** *Zenodo (CERN European Organization for Nuclear Research)* [[paper](https://doi.org/10.5281/zenodo.24341400)]

##### 2025

- [2025] **Evaluation of OCT Angiography Parameters as Biomarkers for Glaucoma Progression** *Diagnostics* [[paper](https://doi.org/10.3390/diagnostics16010035)]
- [2025] **Photic maculopathy: OCT-angiography features of eight eyes** *Archivos de la Sociedad Española de Oftalmología (English Edition)* [[paper](https://doi.org/10.1016/j.oftale.2025.502432)]
- [2025] **Federated Learning for Multi-Disease Ophthalmic Diagnostics Using OCT Angiography** *Ophthalmology Science* [[paper](https://doi.org/10.1016/j.xops.2025.101030)]
- [2025] **Diagnosis and Monitoring of Retinal Vasculitis by Widefield Swept Source OCT Angiography** *Diagnostics* [[paper](https://doi.org/10.3390/diagnostics15243129)]
- [2025] **Integrative severity scale for diabetic macular atrophy and ischemia using structural OCT and OCT angiography** *Scientific Reports* [[paper](https://doi.org/10.1038/s41598-025-31862-w)]
- [2025] **Optical coherence tomography (OCT) and OCT angiography (OCTA) findings in migraine with and without aura** *Arquivos Brasileiros de Oftalmologia* [[paper](https://doi.org/10.5935/0004-2749.2024-0344)]
- [2025] **Morphofunctional state of the retina in pilots according to the results of optical coherence tomography** *Russian Journal of Occupational Health and Industrial Ecology* [[paper](https://doi.org/10.31089/1026-9428-2025-65-12-791-799)]
- [2025] **Influence of Binarization Process on Vascular Density Metrics: A Quantitative Optical Coherence Tomography Angiography Assessment in Human and Porcine Retinas** *medRxiv* [[paper](https://doi.org/10.64898/2025.12.11.25342086)]
- [2025] **Beyond the Angio: When Seeing Isn’t Enough - Imaging and Artificial Intelligence in the Pursuit of the Perfect Percutaneous Coronary Intervention** *Canadian Journal of Cardiology* [[paper](https://doi.org/10.1016/j.cjca.2025.11.045)]
- [2025] **A Review of Recent and Developing Studies regarding Percutaneous Coronary Intervention (PCI): A Narrative Review** *ScholarWorks @ UTRGV (The University of Texas Rio Grande Valley)* [[paper](https://scholarworks.utrgv.edu/bio_fac/452)]
- [2025] **Intravascular Imaging-Guided Percutaneous Coronary Intervention: Transforming Precision and Outcomes in Contemporary Practice** *Journal of Clinical Medicine* [[paper](https://doi.org/10.3390/jcm14248883)]
- [2025] **Temporal Trends in Coronary Physiology Testing and Intravascular Imaging Adoption in Poland (2014–2025)** *Catheterization and Cardiovascular Interventions* [[paper](https://doi.org/10.1002/ccd.70439)]
- [2025] **THE ROLE OF SHOCKWAVE INTRAVASCULAR LITHOTRIPSY IN THE TREATMENT OF HEAVILY CALCIFIED CORONARY ARTERY LESIONS: OUR FIRST EXPERIENCE** *Macedonian Journal of Anaesthesia* [[paper](https://doi.org/10.55302/mja2594144b)]
- [2025] **OCT Angiography in X-Linked Retinoschisis** *JAMA Ophthalmology* [[paper](https://doi.org/10.1001/jamaophthalmol.2025.3605)]
- [2025] **Structural and microvascular retinal changes in keratoconus: an OCT and OCT angiography study** *Medical Hypothesis Discovery & Innovation in Optometry* [[paper](https://doi.org/10.51329/mehdioptometry229)]
- [2025] **OCT Angiography Parameters in Nasal Polyposis Associated with Chronic Rhinosinusitis** *Research Square* [[paper](https://doi.org/10.21203/rs.3.rs-7032382/v1)]
- [2025] **Foveal Avascular Zone Morphology in Glaucoma: A Systematic Review of Oct Angiography Findings** *Vascular and Endovascular Review* [[paper](https://doi.org/10.5281/zenodo.17673752)]
- [2025] **Retinal microvascular alterations in motoric cognitive risk syndrome: an OCT angiography study** *International Ophthalmology* [[paper](https://doi.org/10.1007/s10792-025-03834-6)]
- [2025] **Structural and vascular features of the retina and choroid with retinitis pigmentosa imaged using ultra-widefield swept-source optical coherence tomography angiography** *International Ophthalmology* [[paper](https://doi.org/10.1007/s10792-025-03873-z)]
- [2025] **Matrix metalloproteinase-1 and interleukin-17A are associated with previous plaque disruption: a combined proteomics and optical coherence tomography study** *Coronary Artery Disease* [[paper](https://doi.org/10.1097/mca.0000000000001593)]
- [2025] **Main causes of MINOCA and an analysis of diagnostic challenges: based on a regional registry of 198 patients from a tertiary cardiology hospital** *European Heart Journal* [[paper](https://doi.org/10.1093/eurheartj/ehaf784.2166)]
- [2025] **Pseudo-Anterior ST-Elevation Myocardial Infarction Due to Hypertrophic Cardiomyopathy** *Cureus* [[paper](https://doi.org/10.7759/cureus.97693)]
- [2025] **The Drug-Coated Balloon Club (DCB Club): meeting and mission statement** *European Heart Journal* [[paper](https://doi.org/10.1093/eurheartj/ehaf1006)]
- [2025] **Ultra-widefield OCT Angiography of Beta-Thalassemia** *Ophthalmology* [[paper](https://doi.org/10.1016/j.ophtha.2025.09.014)]
- [2025] **OCT Angiography–Based Quantitative Choroidal Vasculature Analysis in Choroidal Melanomas and Nevi** *Ophthalmology Science* [[paper](https://doi.org/10.1016/j.xops.2025.100979)]
- [2025] **Analysis of Angiographic Features in Hypertensive Patients Using OCT Angiography** *TNOA Journal of Ophthalmic Science and Research* [[paper](https://doi.org/10.4103/tjosr.tjosr_135_25)]
- [2025] **The Artifacts in Macular and Peripapillary OCT Angiography in Patients with Different Severities of Glaucoma** *Ophthalmology Science* [[paper](https://doi.org/10.1016/j.xops.2025.100964)]
- [2025] **Long-term retinal oximetry and OCT angiography in patients recovered from COVID-19** *Scientific Reports* [[paper](https://doi.org/10.1038/s41598-025-21794-w)]
- [2025] **Automated Spectral-Domain Versus Swept-Source OCT Angiography in Relation to Glaucoma Severity** *Journal of Glaucoma* [[paper](https://doi.org/10.1097/ijg.0000000000002649)]
- [2025] **Retinal Vascular Density and Vessel Diameter in Sturge–Weber Syndrome Assessed by OCT-Angiography** *Journal of Clinical Medicine* [[paper](https://doi.org/10.3390/jcm14197061)]
- [2025] **Corrigendum to “Widefield OCT angiography” [Progress in Retinal and Eye Research. 107 (2025) 101378]** *Progress in Retinal and Eye Research* [[paper](https://doi.org/10.1016/j.preteyeres.2025.101408)]
- [2025] **Percutaneous versus Surgical Coronary Revascularization: The Heart Wins Either Way** *Journal of Clinical and Preventive Cardiology* [[paper](https://doi.org/10.4103/jcpc.jcpc_69_25)]
- [2025] **Ultra-Widefield OCT Angiography in Coats Plus Syndrome** *JAMA Ophthalmology* [[paper](https://doi.org/10.1001/jamaophthalmol.2025.2658)]
- [2025] **Ultra-Widefield OCT Angiography Imaging in Pediatric Microphthalmos Using Swept-Source OCT** *Ophthalmology Retina* [[paper](https://doi.org/10.1016/j.oret.2025.08.007)]
- [2025] **Hybrid diffusion model for OCT-angiography vessel segmentation with denoising enhancement** *Digital Signal Processing* [[paper](https://doi.org/10.1016/j.dsp.2025.105620)]
- [2025] **Widefield OCT Angiography and Euclidian Distance Analysis of Microvascular Deficits in Glaucomatous Eyes** *Ophthalmology Glaucoma* [[paper](https://doi.org/10.1016/j.ogla.2025.08.010)]
- [2025] **Scoping Review on OCT Angiography Nomenclature of Neovascular Age-Related Macular Degeneration** *OSF Preprints (OSF Preprints)* [[paper](https://osf.io/bes82)]
- [2025] **Quantifying Choriocapillaris Flow Deficits in Diabetic Retinopathy Using Projection-Resolved OCT Angiography** *Investigative Ophthalmology & Visual Science* [[paper](https://doi.org/10.1167/iovs.66.12.13)]
- [2025] **Differential Capillary-Large Vessel Analysis in OCT Angiography for Predicting DME Treatment Outcomes** [[paper](https://doi.org/10.1364/opticaopen.30066949.v1)]
- [2025] **Early detection of choroidal neovascularization by OCT angiography in intermediate-stage age-related macular degeneration** *POINT OF VIEW EAST – WEST* [[paper](https://doi.org/10.25276/2410-1257-2025-3-24-28)]
- [2025] **What is the interclass correlation of retinal OCT angiography?** *Zenodo (CERN European Organization for Nuclear Research)* [[paper](https://doi.org/10.5281/zenodo.17930441)]
- [2025] **Association of OCT Angiography-Detected Intraretinal Microvascular Abnormalities with Diabetic Retinopathy Severity** *Ophthalmology Retina* [[paper](https://doi.org/10.1016/j.oret.2025.08.011)]
- [2025] **Comparative analysis of OCT-angiography and fluorescein angiography in imaging diabetic retinopathy: Unveiling new diagnostic insights** *European Journal of Ophthalmology* [[paper](https://doi.org/10.1177/11206721251367571)]
- [2025] **Clinical characterization of 3-year progression of diabetic macular ischemia on OCT angiography** *Japanese Journal of Ophthalmology* [[paper](https://doi.org/10.1007/s10384-025-01257-5)]
- [2025] **Swept-Source OCT Angiography Features of Melanotic Choroidal Tumors: An Analysis of 102 Consecutive Cases** *Ophthalmology Science* [[paper](https://doi.org/10.1016/j.xops.2025.100932)]
- [2025] **Combined optical coherence tomography and electroretinography system for imaging neurovascular coupling in the human retina** *Neurophotonics* [[paper](https://doi.org/10.1117/1.nph.12.3.035004)]
- [2025] **Vascular Morphology of the Retina and Choroid in Young Adults with Myopia Based on Optical Coherence Tomography Angiography** *Research Square* [[paper](https://doi.org/10.21203/rs.3.rs-7004115/v1)]
- [2025] **Non-mydriatic handheld optical coherence tomography for panretinal imaging** *Biomedical Optics Express* [[paper](https://doi.org/10.1364/boe.569243)]
- [2025] **LGG-12. Optical coherence tomography angiography in optic nerve glioma** *Neuro-Oncology Pediatrics* [[paper](https://doi.org/10.1093/neuped/wuaf001.195)]
- [2025] **From Vision to Illumination: The Promethean Journey of Optical Coherence Tomography in Cardiology** *Journal of Clinical Medicine* [[paper](https://doi.org/10.3390/jcm14155451)]
- [2025] **Chronic Coronary Artery Lesions: Advanced Diagnostic Modalities and Therapeutic Strategies with Emphasis on Intravascular Ultrasound and Optical Coherence Tomography** *International Journal of Medical Science and Clinical Research Studies* [[paper](https://doi.org/10.47191/ijmscrs/v5-i08-02)]
- [2025] **Novel light on the many facets of myocardial revascularization: optical coherence tomography for calcified lesions, physiological stenosis assessment, residual risk assessment, preventive percutaneous coronary intervention, and preventive pericardiotomy** *European Heart Journal* [[paper](https://doi.org/10.1093/eurheartj/ehaf527)]
- [2025] **Inferior ST-Segment Elevation Myocardial Infarction Due to Extrinsic Compression Caused by an Aortic False Aneurysm** *JACC Case Reports* [[paper](https://doi.org/10.1016/j.jaccas.2025.104800)]
- [2025] **A Case of Effort Angina Pectoris in a Patient With Nickel Allergy Treated With CobaltCrom‐Sirolimus‐Eluting Stent and PROBIO Coating** *Catheterization and Cardiovascular Interventions* [[paper](https://doi.org/10.1002/ccd.70099)]
- [2025] **Focus on mechanisms and management of acute and non-acute ischaemic syndromes** *European Heart Journal* [[paper](https://doi.org/10.1093/eurheartj/ehaf495)]
- [2025] **Preventive treatment of thin-cap fibroatheroma in patients with diabetes mellitus: please, mind the gap!** *European Heart Journal - Cardiovascular Imaging* [[paper](https://doi.org/10.1093/ehjci/jeaf240)]
- [2025] **OCT Angiography of Chorioretinal Microvasculature in Children with Type 1 and Type 2 Diabetes without Retinopathy** *Ophthalmology Science* [[paper](https://doi.org/10.1016/j.xops.2025.100917)]
- [2025] **The Rise of Optical Coherent Tomography in Intracoronary Imaging: An Overview of Current Technology, Limitations, and Future Perspectives** *Reviews in Cardiovascular Medicine* [[paper](https://doi.org/10.31083/rcm38123)]
- [2025] **Choroidal Characteristics in 3- to 16-Year-Old Chinese Patients, Measured by Swept-Source OCT/OCT Angiography** *Ophthalmology Science* [[paper](https://doi.org/10.1016/j.xops.2025.100869)]
- [2025] **Intracoronary Optical Coherence Tomography: Technological Innovations and Clinical Implications in Cardiology** *Current Treatment Options in Cardiovascular Medicine* [[paper](https://doi.org/10.1007/s11936-025-01103-4)]
- [2025] **Advantages of hybrid intravascular ultrasound-optical coherence tomography system in clinical practice** *Frontiers in Cardiovascular Medicine* [[paper](https://doi.org/10.3389/fcvm.2025.1595889)]
- [2025] **The Role of Intravascular Imaging in Coronary Chronic Total Occlusion PCI: Enhancing Procedural Success Through Real-Time Visualization** *Journal of Personalized Medicine* [[paper](https://doi.org/10.3390/jpm15070318)]
- [2025] **The clinical application of fractional flow reserve and Doppler flow velocity derived from optical coherence tomography in coronary artery disease** *PubMed* [[paper](https://pubmed.ncbi.nlm.nih.gov/40707385)]
- [2025] **Widefield OCT angiography** *Progress in Retinal and Eye Research* [[paper](https://doi.org/10.1016/j.preteyeres.2025.101378)]
- [2025] **Efficacy of Faricimab in the Treatment of Diabetic Macular Edema and Faricimab-Related Changes in OCT and OCT Angiography** *Pharmaceutics* [[paper](https://doi.org/10.3390/pharmaceutics17070858)]
- [2025] **Evaluating the Chorioretinal Microcirculation in Preeclampsia with OCT-Angiography: A Narrative Literature Review** *Journal of Clinical Medicine* [[paper](https://doi.org/10.3390/jcm14113913)]
- [2025] **Retinal vessel metric analysis of type 1 diabetes mellitus in OCT angiography** *Frontiers in Medicine* [[paper](https://doi.org/10.3389/fmed.2025.1562809)]
- [2025] **Correlations between OCT, OCT angiography and fundus autofluorescence in adults with superficial optic disc drusen: The importance of multimodal imaging** *Advances in Clinical and Experimental Medicine* [[paper](https://doi.org/10.17219/acem/202319)]
- [2025] **Towards clinical integration of real-time 3D coronary stent reconstruction using contrast-free rotational angiography in percutaneous coronary intervention** *European Heart Journal - Imaging Methods and Practice* [[paper](https://doi.org/10.1093/ehjimp/qyaf085)]
- [2025] **Optimal management of complications of ST-elevation myocardial infarction patients with complex multi-vessel disease** *European Heart Journal - Case Reports* [[paper](https://doi.org/10.1093/ehjcr/ytaf286)]
- [2025] **OCT angiography in polycythemia vera** *Indian Journal of Ophthalmology* [[paper](https://doi.org/10.4103/ijo.ijo_2562_24)]
- [2025] **OCT angiography in assessing choroidal melanoma treatment effectiveness** *Modern technologies in ophtalmology* [[paper](https://doi.org/10.25276/2312-4911-2025-2-150-151)]
- [2025] **HD-OCT Angiography and SD-OCT in Patients with Mild or No Clinically Apparent Diabetic Retinopathy** *Biomedicines* [[paper](https://doi.org/10.3390/biomedicines13051251)]
- [2025] **OCT angiography of the posterior pole of the eye in conditions of hypotony after glaucoma surgery** *Modern technologies in ophtalmology* [[paper](https://doi.org/10.25276/2312-4911-2025-2-84-85)]
- [2025] **Development of Deep-learning-based Technologies for Optical Coherence Tomography (OCT) and OCT-Angiography in Clinical Applications** *White Rose eTheses Online (University of Leeds, The University of Sheffield, University of York)* [[paper](https://etheses.whiterose.ac.uk/id/eprint/37684/)]
- [2025] **Evolution of chorioretinal lesions in acute posterior multifocal placoid pigment epitheliopathy with OCT and OCT-angiography** *Journal Français d Ophtalmologie* [[paper](https://doi.org/10.1016/j.jfo.2025.104558)]
- [2025] **OCT-Angiography Insights into Amblyopia: Comparative Analysis of Healthy, Treatment-Responsive, and Treatment-Resistant Cases** *International Journal For Multidisciplinary Research* [[paper](https://doi.org/10.36948/ijfmr.2025.v07i03.43930)]
- [2025] **Retinal optical coherence tomography angiography (OCTA) biomarkers of cardiovascular disease: a review article** *Eye* [[paper](https://doi.org/10.1038/s41433-025-03780-8)]
- [2025] **Artificial intelligence in interventional cardiology: current applications and future clinical integration** *Vessel Plus* [[paper](https://doi.org/10.20517/2574-1209.2025.30)]
- [2025] **Editorial: Insights in coronary artery disease: 2023** *Frontiers in Cardiovascular Medicine* [[paper](https://doi.org/10.3389/fcvm.2025.1619625)]
- [2025] **OCT Angiography: Guidelines for Analysis and Interpretation** *Springer eBooks* [[paper](https://doi.org/10.1007/978-3-031-72156-4_4)]
- [2025] **Repeatability of Fractal Analysis in OCT Angiography of the Macula and Optic Nerve Head** *Ophthalmology Science* [[paper](https://doi.org/10.1016/j.xops.2025.100784)]
- [2025] **OCT angiography findings in type 2 macular telangiectasia: A meta-analysis** *Indian Journal of Ophthalmology* [[paper](https://doi.org/10.4103/ijo.ijo_962_24)]
- [2025] **Prospective and dichotomous study of biomarkers with swept-source OCT and OCT-angiography in naive patients with diabetic macular edema** *International Journal of Retina and Vitreous* [[paper](https://doi.org/10.1186/s40942-025-00672-7)]
- [2025] **Optical coherence tomography retinal imaging: narrative review of technological advancements and clinical applications** *Annals of Translational Medicine* [[paper](https://doi.org/10.21037/atm-24-211)]
- [2025] **Can sodium-glucose cotransporter-2 inhibitors stabilize coronary atherosclerotic plaques? Evidence from imaging studies** *European Heart Journal - Cardiovascular Pharmacotherapy* [[paper](https://doi.org/10.1093/ehjcvp/pvaf025)]
- [2025] **Editor’s Page April, 2025** *Journal of Clinical and Preventive Cardiology* [[paper](https://doi.org/10.4103/jcpc.jcpc_39_25)]
- [2025] **Advances in OCT Angiography** *Translational Vision Science & Technology* [[paper](https://doi.org/10.1167/tvst.14.3.6)]
- [2025] **“Setting the standard”: an analysis of different acquisition patterns for macular OCT-angiography** *International Journal of Retina and Vitreous* [[paper](https://doi.org/10.1186/s40942-025-00653-w)]
- [2025] **140° ultrawide-field handheld swept-source OCT angiography** *Ophthalmic Technologies* [[paper](https://doi.org/10.1117/12.3047809)]
- [2025] **Effective interscan time for enhanced in vivo choriocapillaris imaging with OCT angiography** *Optics Letters* [[paper](https://doi.org/10.1364/ol.557992)]
- [2025] **Vessel skeleton-based vasodynamic optical flow for video deshaking in functional OCT angiography** *Optics Letters* [[paper](https://doi.org/10.1364/ol.554161)]
- [2025] **Vision-Threatening Diabetic Macular Ischemia Based on Inferred Progression Pathways in OCT Angiography** *Ophthalmology Science* [[paper](https://doi.org/10.1016/j.xops.2025.100761)]
- [2025] **3D microvascular reconstruction in retinal OCT angiography images via domain-adaptive learning** *Pattern Recognition* [[paper](https://doi.org/10.1016/j.patcog.2025.111494)]
- [2025] **Wide-field space division multiplexing optical coherence tomography for angiographic imaging of the human retina** *Optical Coherence Tomography and Coherence Domain Optical Methods in Biomedicine* [[paper](https://doi.org/10.1117/12.3046407)]
- [2025] **Artificial Intelligence Versus Rules-Based Approach for Segmenting NonPerfusion Area in a DRCR Retina Network Optical Coherence Tomography Angiography Dataset** *Investigative Ophthalmology & Visual Science* [[paper](https://doi.org/10.1167/iovs.66.3.22)]
- [2025] **Comment on optical coherence tomography and contrast sensitivity in early diabetic retinopathy** *Taiwan Journal of Ophthalmology* [[paper](https://doi.org/10.4103/tjo.tjo-d-24-00127)]
- [2025] **OCT Angiography of Type 1 Macular Neovascularization in AMD: A Morphometric Evaluation** *Translational Vision Science & Technology* [[paper](https://doi.org/10.1167/tvst.14.2.23)]
- [2025] **Evaluation of the effect of subclinical hypothyroidism on retinal blood flow. OCT angiography study** *Photodiagnosis and Photodynamic Therapy* [[paper](https://doi.org/10.1016/j.pdpdt.2025.104530)]
- [2025] **SMFDNet: spatial and multi-frequency domain network for OCT angiography retinal vessel segmentation** *The Journal of Supercomputing* [[paper](https://doi.org/10.1007/s11227-025-06985-6)]
- [2025] **A Quantitative Normative Database for Expanded Field Swept-source OCT Angiography in the Pediatric Population** *Ophthalmic surgery, lasers & imaging retina* [[paper](https://doi.org/10.3928/23258160-20250108-03)]
- [2025] **Сommenting on Problematic Issues of Acute Coronary Syndrome in Highlight Recommendations 2023** *Family medicine European practices* [[paper](https://doi.org/10.30841/2786-720x.1.2025.324226)]
- [2025] **Prognostic Value of Measuring Body Surface Area in Patients with Acute Coronary Syndrome** *Cardiology* [[paper](https://doi.org/10.1159/000543736)]
- [2025] **Debate: Intravascular imaging in percutaneous revascularization procedures. For an optimized and still selective approach** *REC interventional cardiology (English Edition)* [[paper](https://doi.org/10.24875/recice.m24000492)]
- [2025] **Correlation Between Changes in Peripapillary Capillaries in Primary Open Angle Glaucoma by OCT Angiography and RNFL Thickness Measured by OCT** *International Journal of Clinical Studies and Medical Case Reports* [[paper](https://doi.org/10.46998/ijcmcr.2025.49.001216)]
- [2025] **Standardization of OCT Angiography Nomenclature in Retinal Vascular Diseases** *Ophthalmology Retina* [[paper](https://doi.org/10.1016/j.oret.2025.01.015)]
- [2025] **Ultrawidefield En Face Swept-source OCT Angiography of Uveal Lymphoma** *Ophthalmology* [[paper](https://doi.org/10.1016/j.ophtha.2024.12.016)]
- [2025] **OCT angiography model eye by use of the Brownian motion without flowing liquids** *Optical Coherence Tomography and Coherence Domain Optical Methods in Biomedicine* [[paper](https://doi.org/10.1117/12.3045689)]
- [2025] **Retinal Microvascular changes as early predictors of cardiovascular risk: An OCT-Angiography study** *International journal of ophthalmology sciences.* [[paper](https://doi.org/10.33545/26648520.2025.v7.i1a.25)]
- [2025] **Differential diagnosis of central serous chorioretinopathy and age-related macular degeneration with OCT angiography** *Russian Journal of Clinical Ophthalmology* [[paper](https://doi.org/10.32364/2311-7729-2025-25-2-12)]
- [2025] **Forest of darkness: imaging with OCT-angiography as a useful tool to study corneal vascularization** *Eye* [[paper](https://doi.org/10.1038/s41433-025-03593-9)]
- [2025] **THE ROLE OF OPTICAL COHERENCE TOMOGRAPHY ANGIOGRAPHY IN ASSESSING THE EFFECT OF SILICONE OIL TAMPONADE ON THE MICROCIRCULATION OF THE RETINA AND OPTIC NERVE HEAD AFTER VITRECTOMY (LITERATURE REVIEW)** *Azerbaijan Journal of Ophthalmology* [[paper](https://doi.org/10.71110/ajo79102024160451107120)]
- [2025] **Spectrally extended line field optical coherence tomography angiography** *Opto-Electronic Advances* [[paper](https://doi.org/10.29026/oea.2025.240293)]
- [2025] **Development of Functional Optical Coherence Tomography for Structural and Microangiography Assessment of Heart and Skin** *ResearchWorks at the University of Washington (University of Washington)* [[paper](https://hdl.handle.net/1773/52935)]

##### 2024

- [2024] **Optical coherence tomography (OCT) and OCT angiography: Technological development and applications in brain science** *Theranostics* [[paper](https://doi.org/10.7150/thno.97192)]
- [2024] **OCT Angiography-Derived Retinal Capillary Perfusion Measures in the Framingham Heart Study** *Ophthalmology Science* [[paper](https://doi.org/10.1016/j.xops.2024.100696)]
- [2024] **ANALYSIS OF OCT-ANGIOGRAPHY DATA IN PATIENTS WHO HAVE UNDERGONE COVID-19 ASSOCIATED PNEUMONIA** *Scientific Research of the SCO Countries: Synergy and Integration* [[paper](https://doi.org/10.34660/inf.2021.26.55.027)]
- [2024] **OCT Angiography Analysis of Retinal and Choroidal Flow after Proton Beam Therapy for Choroidal Melanoma** *Ophthalmology Science* [[paper](https://doi.org/10.1016/j.xops.2024.100674)]
- [2024] **OCT ANGIOGRAPHY IN PATIENTS WITH DYSLIPIDEMIA WHO HAVE HAD COVID-19 ASSOCIATED PNEUMONIA** *International Conference Process Management and Scientific Developments* [[paper](https://doi.org/10.34660/inf.2021.11.37.013)]
- [2024] **Assessment of anatomical variations in retina, retinal vessels, retinal nerve fiber layer and macula in emmetropes and myopes using fundus camera and optical coherence tomography** *Journal of Anatomical Sciences* [[paper](https://doi.org/10.46351/jas.v32i2pp112-125)]
- [2024] **Transient Monocular Visual Loss Captured by OCT Angiography** *Ophthalmology Retina* [[paper](https://doi.org/10.1016/j.oret.2024.10.019)]
- [2024] **Widefield Swept-Source OCT Angiography of Takayasu Retinopathy** *Ophthalmology Retina* [[paper](https://doi.org/10.1016/j.oret.2024.10.008)]
- [2024] **SFNet : Spatial and Frequency Domain Networks for Wide‐Field OCT Angiography Retinal Vessel Segmentation** *Journal of Biophotonics* [[paper](https://doi.org/10.1002/jbio.202400420)]
- [2024] **Development of a label-free, functional, molecular and structural imaging system combining optical coherence tomography and Raman spectroscopy for in vivo measurement of rat retina** *Biomedical Optics Express* [[paper](https://doi.org/10.1364/boe.541315)]
- [2024] **Design of eye phantom for optical coherence tomography angiography study** *The International Journal of Artificial Organs* [[paper](https://doi.org/10.1177/03913988241289847)]
- [2024] **112° field of view high-resolution swept-source OCT angiography for rat retinas** *Optics Letters* [[paper](https://doi.org/10.1364/ol.538165)]
- [2024] **Optical coherence tomography (OCT) and OCT Angiography in Stages 3 and 4 proliferative sickle cell retinopathy** *JFO Open Ophthalmology* [[paper](https://doi.org/10.1016/j.jfop.2024.100144)]
- [2024] **Detection of Macular Neovascularization in Eyes Presenting with Macular Edema using OCT Angiography and a Deep Learning Model** *Ophthalmology Retina* [[paper](https://doi.org/10.1016/j.oret.2024.10.017)]
- [2024] **Indocyanine Green Angiography and OCT Angiography Highlighted Macroaneurysms in Idiopathic Retinitis, Vasculitis, Aneurysms, and Neuroretinitis Syndrome** *Ophthalmology Retina* [[paper](https://doi.org/10.1016/j.oret.2024.08.001)]
- [2024] **OCT Angiography Biomarkers in Diabetic Macular Edema Patients Treated with Intravitreal Injection of Anti-VEGF** *QJM* [[paper](https://doi.org/10.1093/qjmed/hcae175.620)]
- [2024] **Expanded Field OCT Angiography Biomarkers for Predicting Clinically Significant Outcomes in Non-Proliferative Diabetic Retinopathy** *American Journal of Ophthalmology* [[paper](https://doi.org/10.1016/j.ajo.2024.10.016)]
- [2024] **Optical Coherence Tomography (OCT) and OCT Angiography (OCTA) Biomarkers for Diabetic Retinopathy in Type 2 Diabetes Mellitus: A Scoping Review** *DOAJ (DOAJ: Directory of Open Access Journals)* [[paper](https://doaj.org/article/132f21cd7ddf45aaa274cedf3a562948)]
- [2024] **Evaluation of the early effects of the first-dose administration of the Sinovac vaccine on the retina, choroid, and optic disc using optical coherence tomography (OCT) and OCT-angiography** *Cutaneous and Ocular Toxicology* [[paper](https://doi.org/10.1080/15569527.2024.2408683)]
- [2024] **Physics-Based Optical Coherence Tomography Angiography (OCTA) Image Correction for Shadow Compensation** *IEEE Transactions on Biomedical Engineering* [[paper](https://doi.org/10.1109/tbme.2024.3478384)]
- [2024] **Three-dimensional optical coherence tomography for guidance of percutaneous coronary intervention for coronary bifurcation disease: a review of current clinical applications** *Cardiovascular Diagnosis and Therapy* [[paper](https://doi.org/10.21037/cdt-24-163)]
- [2024] **Bioresorbable stent unloading during percutaneous coronary intervention: Early detection and management** *World Journal of Cardiology* [[paper](https://doi.org/10.4330/wjc.v16.i10.616)]
- [2024] **Equity in Modifying Plaque of Women With Undertreated Calcified Coronary Artery Disease: Design and Rationale of EMPOWER CAD study** *Journal of the Society for Cardiovascular Angiography & Interventions* [[paper](https://doi.org/10.1016/j.jscai.2024.102289)]
- [2024] **Severity Stratification of Coronary Artery Disease Using Novel Inner Ellipse-Based Foveal Avascular Zone Biomarkers** *Investigative Ophthalmology & Visual Science* [[paper](https://doi.org/10.1167/iovs.65.12.15)]
- [2024] **ESC/EACTS guideline for chronic coronary syndrome—invasive treatment perspectives important for daily practice** *European Journal of Cardio-Thoracic Surgery* [[paper](https://doi.org/10.1093/ejcts/ezae360)]
- [2024] **Microvascular changes in eyes with non-proliferative diabetic retinopathy with or without macular microaneurysms: an OCT-angiography study** *Acta Diabetologica* [[paper](https://doi.org/10.1007/s00592-024-02394-y)]
- [2024] **OCT angiography changes Following COVID 19 Vaccination** *Egyptian Journal of Ophthalmology* [[paper](https://dx.doi.org/10.21608/ejomos.2024.283871.1118)]
- [2024] **Video Color OCT Angiography for Myopic Choroidal Neovascularization** *Ophthalmology Retina* [[paper](https://doi.org/10.1016/j.oret.2024.09.009)]
- [2024] **OCT Angiography of peripapillary retina in Primary Open Angle Glaucoma Patients** *Al-Azhar International Medical Journal /Al-Azhar International Medical Journal* [[paper](https://doi.org/10.21608/aimj.2024.471829)]
- [2024] **Bibliometric analysis of ophthalmic OCT and OCT angiography research trends over the past 20 years** *International Ophthalmology* [[paper](https://doi.org/10.1007/s10792-024-03292-6)]
- [2024] **The morphology of epiretinal membranes in SS-OCT and SS-OCT angiography and its impact on surgical outcomes** *OphthaTherapy Therapies in Ophthalmology* [[paper](https://doi.org/10.24292/01.ot.311024)]
- [2024] **AI-based 3D analysis of retinal vasculature associated with retinal diseases using OCT angiography** *Biomedical Optics Express* [[paper](https://doi.org/10.1364/boe.534703)]
- [2024] **"Application of OCT-angiography in patients with age-related macular degeneration and choroidal neovascularization."** *Bulgarian Portal for Open Science* [[paper](https://hdl.handle.net/20.500.12641/74676)]
- [2024] **Ultra-widefield Swept-Source OCT Angiography vs. Ultra-widefield Fluorescein Angiography in Diabetic Retinopathy** *American Journal of Ophthalmology* [[paper](https://doi.org/10.1016/j.ajo.2024.09.002)]
- [2024] **Swept-Source OCT Angiography of Presumed Optic Nerve Metastasis from Breast Carcinoma** *Ophthalmology* [[paper](https://doi.org/10.1016/j.ophtha.2024.06.025)]
- [2024] **The central retina vessel density and foveal avascular zone values of 792 healthy adults using optical coherence tomography angiography** *Eye* [[paper](https://doi.org/10.1038/s41433-024-03320-w)]
- [2024] **Investigation of optical coherence tomography angiography findings in patients with bipolar disorder** *Journal of Affective Disorders* [[paper](https://doi.org/10.1016/j.jad.2024.09.078)]
- [2024] **Non-invasive functional evaluation in non-ST-segment elevation acute coronary syndrome: a valuable but non-exhaustive tool** *European Heart Journal - Cardiovascular Imaging* [[paper](https://doi.org/10.1093/ehjci/jeae243)]
- [2024] **A focus on two rapidly expanding fields: cardio-oncology and genetics** *European Heart Journal* [[paper](https://doi.org/10.1093/eurheartj/ehae556)]
- [2024] **Ultrawidefield Swept-Source OCT Angiography of Retinopathy of Prematurity** *Ophthalmology* [[paper](https://doi.org/10.1016/j.ophtha.2024.07.023)]
- [2024] **Retinal Vessel Plexus Differentiation Based on OCT Angiography Using Deep Learning** *Ophthalmology Science* [[paper](https://doi.org/10.1016/j.xops.2024.100605)]
- [2024] **VMseg: Using spatial variance to automatically segment retinal non-perfusion on OCT-angiography** *PLoS ONE* [[paper](https://doi.org/10.1371/journal.pone.0306794)]
- [2024] **Postoperative Proliferation Detection in Eyes Treated for Rhegmatogenous Retinal Detachment by WideField OCT Angiography** *Translational Vision Science & Technology* [[paper](https://doi.org/10.1167/tvst.13.8.13)]
- [2024] **A gender-based analysis of retinal microvascular alterations in patients with diabetes mellitus using OCT angiography** *Journal of Diabetes and its Complications* [[paper](https://doi.org/10.1016/j.jdiacomp.2024.108852)]
- [2024] **Overview of the Use of Optical Coherence Tomography Angiography in Neovascular Age-Related Macular Degeneration** *Journal of Clinical Medicine* [[paper](https://doi.org/10.3390/jcm13175042)]
- [2024] **Acute myocardial infarction with non-obstructive coronary artery disease due to plaque erosion treated with balloon-occluded thrombolysis** *European Heart Journal - Case Reports* [[paper](https://dx.doi.org/10.1093/ehjcr/ytae461)]
- [2024] **2024 ESC Guidelines for the management of chronic coronary syndromes** *European Heart Journal* [[paper](https://doi.org/10.1093/eurheartj/ehae177)]
- [2024] **Myopic Staphyloma Assessment by OCT Angiography** *Ophthalmology* [[paper](https://doi.org/10.1016/j.ophtha.2024.06.017)]
- [2024] **Features of OCT-angiography in paracentral acute middle maculopathy** *Journal Français d Ophtalmologie* [[paper](https://doi.org/10.1016/j.jfo.2024.104246)]
- [2024] **Wide-field OCT angiography for non-human primate retinal imaging** *Biomedical Optics Express* [[paper](https://doi.org/10.1364/boe.525839)]
- [2024] **Quantitative Volumetric Analysis of Retinal Ischemia with an Oxygen Diffusion Model and OCT Angiography** *Ophthalmology Science* [[paper](https://doi.org/10.1016/j.xops.2024.100579)]
- [2024] **OCT Angiography of the Retina and the Choroid in the Macula in Patients with Normal Tension Glaucoma and Primary Open Angle Glaucoma** *Diagnostics* [[paper](https://doi.org/10.3390/diagnostics14141485)]
- [2024] **Optical coherence tomography angiography findings in high myopia** *Journal of the Egyptian Ophthalmological Society* [[paper](https://doi.org/10.4103/ejos.ejos_11_24)]
- [2024] **Role of optical coherence tomography angiography in retinal tumors: A narrative review** *Indian Journal of Ophthalmology* [[paper](https://doi.org/10.4103/ijo.ijo_29_24)]
- [2024] **Application of optical coherence tomography in cardiovascular diseases: bibliometric and meta-analysis** *Frontiers in Cardiovascular Medicine* [[paper](https://doi.org/10.3389/fcvm.2024.1414205)]
- [2024] **Concurrent coronary and extra-coronary spontaneous artery dissection in Ehlers–Danlos syndrome: multimodal imaging insights** *European Heart Journal - Imaging Methods and Practice* [[paper](https://doi.org/10.1093/ehjimp/qyae101)]
- [2024] **Innovations in Intracoronary Imaging: Present Clinical Practices and Future Outlooks** *Journal of Clinical Medicine* [[paper](https://doi.org/10.3390/jcm13144086)]
- [2024] **Characterization of Retinal Microvascular Abnormalities in Birdshot Chorioretinopathy Using OCT Angiography** *Ophthalmology Science* [[paper](https://doi.org/10.1016/j.xops.2024.100559)]
- [2024] **Differential diagnosis of iris suspicious nevus and melanoma by OCT-angiography** *Modern technologies in ophtalmology* [[paper](https://dx.doi.org/10.25276/2312-4911-2024-4-118-119)]
- [2024] **Assessment of retinal and choroidal microvasculature in night shift medical workers by OCT angiography** *Scientific Reports* [[paper](https://dx.doi.org/10.1038/s41598-024-62863-w)]
- [2024] **ЗНАЧЕНИЕ ОКТ-АНГИОГРАФИИ В ИССЛЕДОВАНИИ МИКРОЦИРКУЛЯЦИИ СЕТЧАТКИ И ДЗН ПРИ ГЛАУКОМЕ (ОБЗОР)** *Advanced Ophthalmology* [[paper](https://dx.doi.org/10.57231/j.ao.2024.7.1.008)]
- [2024] **The role of OCT angiography in the differential diagnosis of transient retinopathy and diabetic retinopathy in pregnant women** *Modern technologies in ophtalmology* [[paper](https://dx.doi.org/10.25276/2312-4911-2024-4-79-80)]
- [2024] **Innovations in coronary physiology-guided revascularization: bridging guidelines and practice** *International Journal of Surgery Open* [[paper](https://doi.org/10.1097/io9.0000000000000145)]
- [2024] **Clinical Implications of Alternating Hypointense Bands on OCT Angiography in Retinal Vascular Occlusive Disease** *Ophthalmology Retina* [[paper](https://doi.org/10.1016/j.oret.2024.04.022)]
- [2024] **Microvascular changes using OCT Angiography in diabetic eyes without clinical evidence of retinopathy** *Endocrine Abstracts* [[paper](https://dx.doi.org/10.1530/endoabs.99.ep37)]
- [2024] **Optical Coherence Tomography Angiography in Primary Open-Angle Glaucoma** *CRC Press eBooks* [[paper](https://dx.doi.org/10.1201/9781003525448-35)]
- [2024] **Unveiling the Effects of Diabetes on Coronary Artery Disease Through Angiography** *Journal of Health and Rehabilitation Research* [[paper](https://dx.doi.org/10.61919/jhrr.v4i2.906)]
- [2024] **Panretinal handheld OCT angiography for pediatric retinal imaging** *Biomedical Optics Express* [[paper](https://doi.org/10.1364/boe.520739)]
- [2024] **Structural OCT and OCT angiography biomarkers associated with the development and progression of geographic atrophy in AMD** *Graefe s Archive for Clinical and Experimental Ophthalmology* [[paper](https://doi.org/10.1007/s00417-024-06497-8)]
- [2024] **Choriocapillaris Recovery on OCT Angiography in Acute Posterior Multifocal Placoid Pigment Epitheliopathy** *Ophthalmology* [[paper](https://doi.org/10.1016/j.ophtha.2024.03.027)]
- [2024] **Peripapillary Microvascular Changes (Vascular Density) in Patients of Hypertension Using OCT Angiography** *The Egyptian Journal of Hospital Medicine* [[paper](https://dx.doi.org/10.21608/ejhm.2024.356014)]
- [2024] **Optical coherence tomography (OCT) and OCT-angiography in syndromic versus non-syndromic USH2A -associated retinopathy** *European Journal of Ophthalmology* [[paper](https://doi.org/10.1177/11206721241247421)]
- [2024] **Quantitative assessment of retinochoroidal microvasculature in patients with carotid artery stenosis using OCT angiography** *Photodiagnosis and Photodynamic Therapy* [[paper](https://doi.org/10.1016/j.pdpdt.2024.104082)]
- [2024] **Study of the retina macular region microvascular bed parameters in healthy people of the older age group according to optical coherence tomography with angiography function** *Kazan medical journal* [[paper](https://dx.doi.org/10.17816/kmj112545)]
- [2024] **Auswirkungen des Susac-Syndroms auf die zentrale Gefäßstruktur der Netzhaut – eine optische Kohärenztomographie-Angiographie-Studie** *Die Ophthalmologie* [[paper](https://doi.org/10.1007/s00347-024-02029-1)]
- [2024] **A systematic review of clinical applications and diagnostic efficacy of intravascular optical coherence tomography in cardiology** *International Journal of Research in Medical Sciences* [[paper](https://doi.org/10.18203/2320-6012.ijrms20241256)]
- [2024] **Is cutting-edge imaging technology superior to conventional angiography in improving outcomes of coronary artery stenting?** *Cardiovascular Research* [[paper](https://doi.org/10.1093/cvr/cvae056)]
- [2024] **Handheld swept-source OCT angiography for panretinal imaging** *Ophthalmic Technologies* [[paper](https://dx.doi.org/10.1117/12.3003601)]
- [2024] **Clinical Features Related to OCT Angiography Artifacts in Patients with Diabetic Macular Edema** *Ophthalmology Retina* [[paper](https://doi.org/10.1016/j.oret.2024.02.017)]
- [2024] **Towards standardising retinal OCT angiography image analysis with open-source toolbox OCTAVA** *Scientific Reports* [[paper](https://doi.org/10.1038/s41598-024-53501-6)]
- [2024] **Quantitative OCT angiography for dynamic volumetric analysis in embryonic cardiovascular system** [[paper](https://doi.org/10.1117/12.3005714)]
- [2024] **OCT-Angiography in AQP4-positive NMOSD: finding subclinical disease using a new tool** *Multiple Sclerosis and Related Disorders* [[paper](https://doi.org/10.1016/j.msard.2024.105542)]
- [2024] **The use of optical coherence tomography ( OCT ) and OCT angiography in borderline personality disorder compared to health control subjects** *CNS Neuroscience & Therapeutics* [[paper](https://doi.org/10.1111/cns.14699)]
- [2024] **A high-speed near-infrared optical coherence tomography angiography system for mouse retina** *Journal of Luminescence* [[paper](https://doi.org/10.1016/j.jlumin.2024.120550)]
- [2024] **Real-Time Cavitation Monitoring During Optical Coherence Tomography Guided Photo-Mediated Ultrasound Therapy of the Retina** *IEEE Transactions on Biomedical Engineering* [[paper](https://doi.org/10.1109/tbme.2024.3377115)]
- [2024] **Dark Adaptometry and Optical Coherence Tomography Angiography in Huntington Disease** *Journal of Ophthalmic and Vision Research* [[paper](https://doi.org/10.18502/jovr.v19i1.15422)]
- [2024] **Visible-Light Optical Coherence Tomography Fibergraphy of the Tree Shrew Retinal Ganglion Cell Axon Bundles** *IEEE Transactions on Medical Imaging* [[paper](https://doi.org/10.1109/tmi.2024.3380530)]
- [2024] **The Evolving Field of Acute Coronary Syndrome Management: A Critical Appraisal of the 2023 European Society of Cardiology Guidelines for the Management of Acute Coronary Syndrome** *Journal of Clinical Medicine* [[paper](https://doi.org/10.3390/jcm13071885)]
- [2024] **OCT Angiography of Retinal Capillary Hamartoma** *Ophthalmology* [[paper](https://doi.org/10.1016/j.ophtha.2024.01.031)]
- [2024] **Visualizing features with wide-field volumetric OCT angiography** *Optics Express* [[paper](https://doi.org/10.1364/oe.510640)]
- [2024] **OCT angiography 2023 update: focus on diabetic retinopathy** *Acta Diabetologica* [[paper](https://doi.org/10.1007/s00592-024-02238-9)]
- [2024] **Advantages of the Utilization of Wide-Field OCT and Wide-Field OCT Angiography in Clinical Practice** *Diagnostics* [[paper](https://doi.org/10.3390/diagnostics14030321)]
- [2024] **Ultrawidefield OCT Angiography of Incontinentia Pigmenti with Macular Hole** *Ophthalmology Retina* [[paper](https://doi.org/10.1016/j.oret.2024.01.003)]
- [2024] **The neurovascular retinal involvement in a large population of patients recovered from COVID-19: an OCT and OCT angiography study** *Eye* [[paper](https://doi.org/10.1038/s41433-024-02991-9)]
- [2024] **Macula vs periphery in diabetic retinopathy: OCT-angiography and ultrawide field fluorescein angiography imaging of retinal non perfusion** *Eye* [[paper](https://doi.org/10.1038/s41433-024-02989-3)]
- [2024] **Perfusion Deficits in Diabetes Without Retinopathy Localize to the Perivenular Deep Capillaries Near the Fovea on OCT Angiography** *Ophthalmology Science* [[paper](https://doi.org/10.1016/j.xops.2024.100482)]
- [2024] **Clinical Utilisation of Wide-Field Optical Coherence Tomography and Angiography: A Narrative Review** *Ophthalmology and Therapy* [[paper](https://doi.org/10.1007/s40123-024-00905-2)]
- [2024] **Optical coherence tomography angiography assessment of retinochoroidal microcirculation differences in preeclampsia** *Photodiagnosis and Photodynamic Therapy* [[paper](https://doi.org/10.1016/j.pdpdt.2024.104004)]
- [2024] **A 2024 scientific update on the clinical performance of drug-coated balloons** *AsiaIntervention* [[paper](https://doi.org/10.4244/aij-d-23-00010)]
- [2024] **Comparison among different flushing media for intracoronary imaging with optical coherence tomography** *PubMed* [[paper](https://pubmed.ncbi.nlm.nih.gov/38326065)]
- [2024] **OCT angiography findings in posterior persistent fetal vasculature** *Acta Ophthalmologica* [[paper](https://doi.org/10.1111/aos.15957)]
- [2024] **Evaluation of machine learning algorithms using OCT and OCT angiography for the diagnosis of multiple sclerosis** *Acta Ophthalmologica* [[paper](https://dx.doi.org/10.1111/aos.16095)]
- [2024] **The relevance of OCT-angiography in the early diagnosis of primary open-angle glaucoma** *Portuguese National Funding Agency for Science, Research and Technology (RCAAP Project by FCT)* [[paper](https://hdl.handle.net/10400.22/31418)]
- [2024] **OCT angiography indices and the choroidal vascularity index in wild-type transthyretin (TTR) amyloidosis (ATTRwt)** *Frontiers in Medicine* [[paper](https://doi.org/10.3389/fmed.2023.1174643)]
- [2024] **Relationship between visual acuity and OCT angiography parameters in diabetic retinopathy eyes after treatment** *European Journal of Ophthalmology* [[paper](https://doi.org/10.1177/11206721241228010)]
- [2024] **Comparison of Widefield OCT Angiography Features Between Severe Non-Proliferative and Proliferative Diabetic Retinopathy** *Ophthalmology and Therapy* [[paper](https://doi.org/10.1007/s40123-024-00886-2)]
- [2024] **Space Division Multiplexing Optical Coherence Tomography for Wide-field Angiographic Imaging of the Human Retina** *Frontiers in Optics* [[paper](https://doi.org/10.1364/fio.2024.fm1d.2)]
- [2024] **Spectral Domain and Angiography Optical Coherence Tomography in Parkinson’s Disease: Structural And Vascular Changes in the Retina Correlate with Disease Severity and Progression** *Acta Neurologica Scandinavica* [[paper](https://doi.org/10.1155/2024/8555083)]
- [2024] **Recent advances in the use of optical coherence tomography in neuro‐ophthalmology: A review** *Clinical and Experimental Ophthalmology* [[paper](https://doi.org/10.1111/ceo.14341)]
- [2024] **The Eye as the Window to the Heart: Optical Coherence Tomography Angiography Biomarkers as Indicators of Cardiovascular Disease** *Journal of Clinical Medicine* [[paper](https://doi.org/10.3390/jcm13030829)]
- [2024] **Focusing on anterior retinal layers with adaptive optics optical coherence tomography** *Optics in the Life Sciences* [[paper](https://doi.org/10.1364/oct.2024.thd1.1)]
- [2024] **CHARACTERISTICS OF VESSEL WALL REMODELING AFTER ENDOVASCULAR CORRECTION OF LONG CORONARY LESIONS: OPTICAL COHERENCE TOMOGRAPHY FINDINGS** *Emergency Cardiology and Cardiovascular Risks* [[paper](https://doi.org/10.51922/2616-633x.2024.8.1.2137)]
- [2024] **Current role of intravascular imaging in percutaneous treatment of calcified coronary lesions** *Advances in Clinical and Experimental Medicine* [[paper](https://doi.org/10.17219/acem/175273)]
- [2024] **Between a Rock and a Hard Place: A Consensus Statement on the Management of Calcified Coronary Lesions** *Journal of the Society for Cardiovascular Angiography & Interventions* [[paper](https://doi.org/10.1016/j.jscai.2023.101265)]
- [2024] **ASSESSMENT OF BIFURCATION LESIONS USING IMAGING TECHNIQUES (ANGIOGRAPHY, IVUS, OCT)** *Turkiye Klinikleri eBooks* [[paper](https://doi.org/10.5336/978-625-395-454-3_p57)]

##### 2023

- [2023] **Assessment of Maternal Retinal Microvasculature in Preterm Pregnancy Using OCT-Angiography: a Cross-Sectional Study** *MAEDICA – a Journal of Clinical Medicine* [[paper](https://doi.org/10.26574/maedica.2023.18.4.623)]
- [2023] **Nomenclature and Current Indications of Optical Coherence Tomography Angiography in Diseases of the Choroid and Retina** *BENTHAM SCIENCE PUBLISHERS eBooks* [[paper](https://dx.doi.org/10.2174/9789815124095123010007)]
- [2023] **Retina as a potential biomarker in schizophrenia spectrum disorders: a systematic review and meta-analysis of optical coherence tomography and electroretinography** *Molecular Psychiatry* [[paper](https://doi.org/10.1038/s41380-023-02340-4)]
- [2023] **Pupil vignetting artifact on optical coherence tomography angiography** *Indian Journal of Ophthalmology* [[paper](https://doi.org/10.4103/ijo.ijo_812_23)]
- [2023] **North American perspective on the 2023 European Society of Cardiology guidelines for the management of acute coronary syndromes** *European Heart Journal Acute Cardiovascular Care* [[paper](https://doi.org/10.1093/ehjacc/zuad153)]
- [2023] **Intravascular Imaging in Ultra-Low or Zero-Contrast Percutaneous Coronary Interventions: The Time Is Now?** *Journal of Clinical Medicine* [[paper](https://doi.org/10.3390/jcm12237499)]
- [2023] **Characterization of retinal microvasculature and structure in atrial fibrillation** *Frontiers in Cardiovascular Medicine* [[paper](https://doi.org/10.3389/fcvm.2023.1229881)]

[⬆ Back to top](#paper-list)

#### Polarisations-sensitive OCT (PS-OCT)

##### 2026

- [2026] **Histology correlated adaptive optics polarisation sensitive optical coherence tomography** *Biomedical Optics Express* [[paper](https://doi.org/10.1364/boe.590238)]

##### 2025

- [2025] **Characterization of the depolarization contrast line in the outer retina using polarization-sensitive optical coherence tomography** *Scientific Reports* [[paper](https://doi.org/10.1038/s41598-025-11111-w)]

[⬆ Back to top](#paper-list)

#### Full-Field & hochauflösendes OCT

##### 2026

- [2026] **Eine neuartige ZNF408-Variante bei autosomal-rezessiver Retinitis pigmentosa** *Optometry & contact lenses* [[paper](https://doi.org/10.54352/dozv.hbnw6329)]
- [2026] **Three-dimensional architecture of outer retinal tubulation in Bietti crystalline dystrophy** *American Journal of Ophthalmology* [[paper](https://doi.org/10.1016/j.ajo.2026.10.001)]
- [2026] **Novel INPP5E compound heterozygous mutations cause severe early-onset isolated retinal degeneration: a case report** *BMC Ophthalmology* [[paper](https://doi.org/10.1186/s12886-026-05430-3)]
- [2026] **Leaning Tower of the Retina: A Decade-Old Encapsulated Intraocular Foreign Body** *American Journal of Ophthalmology Case Reports* [[paper](https://doi.org/10.1016/j.ajoc.2026.102704)]
- [2026] **Isolated Hypotaurinemia and Early-Onset Retinal Degeneration Associated with a Novel In-Frame SLC6A6 Variant of Uncertain Significance in a Consanguineous Family** *Genes* [[paper](https://doi.org/10.3390/genes17111338)]
- [2026] **Transverse chromatic aberration (TCA) in visible light optical coherence tomography (OCT) of the human retina** *Ophthalmic Technologies* [[paper](https://doi.org/10.1117/12.3085228)]

##### 2025

- [2025] **Label-free cellular imaging of mouse retina with dual-mode full-field optical coherence tomography** *Chinese Optics Letters* [[paper](https://doi.org/10.3788/col202523.031701)]

##### 2024

- [2024] **Sub2Full: split spectrum to boost optical coherence tomography despeckling without clean data** *Optics Letters* [[paper](https://arxiv.org/abs/2401.10128)]

[⬆ Back to top](#paper-list)

#### Deep Learning & KI-Bildanalyse

##### 2026

- [2026] **AI-derived layer-specific OCT biomarkers for classification of geographic atrophy** *Ophthalmology Science* [[paper](https://arxiv.org/abs/2511.00057)]
- [2026] **Robustness of U-Net Retinal Layer Segmentation to Controlled OCT Image Degradation** *Diagnostics* [[paper](https://doi.org/10.3390/diagnostics16223754)]
- [2026] **Artificial intelligence in diabetic retinopathy: From deep learning to foundation models, clinical translation, and real-world deployment** *Survey of Ophthalmology* [[paper](https://doi.org/10.1016/j.survophthal.2026.10.008)]
- [2026] **Textural features of retina and choroid obtained via machine learning based on OCT image identify early macular degeneration in high myopia** *BMC Ophthalmology* [[paper](https://doi.org/10.1186/s12886-026-05396-2)]
- [2026] **Generative Forecasting of Longitudinal 3D-OCT Under Anti-VEGF Therapy for Diabetic Macular Edema** *Diagnostics* [[paper](https://doi.org/10.3390/diagnostics16203382)]
- [2026] **Deep learning–based prediction of one-year functional and structural outcomes in treatment-naïve DMO after anti-VEGF therapy** *Eye* [[paper](https://doi.org/10.1038/s41433-026-04898-z)]
- [2026] **Imaging-based biomarkers in neurodegenerative eye diseases** [[paper](https://doi.org/10.69622/33426277)]
- [2026] **Structure-function relationships in Age-related macular degeneration in an era of multi-modal retinal imaging** *Research Portal (Queen's University Belfast)* [[paper](https://pure.qub.ac.uk/en/studentTheses/7fcaed73-5079-4184-90c3-7eb472c14ccf)]
- [2026] **An Enhanced Multi-View Deep-Broad Learning Framework for Reliable Retinal Disease Classification** *International Journal of Advanced Research in Science Communication and Technology* [[paper](https://doi.org/10.48175/ijarsct-40334)]
- [2026] **MCG-Net: Multiscale Residual Context Learning for Retinal OCT Classification with External Model Comparison** *Medicina* [[paper](https://doi.org/10.3390/medicina62112122)]
- [2026] **Application of Explainable Artificial Intelligence in the Development of a Neural Network Model for Differential Diagnosis of Choroidal Nevus and Melanoma Using OCT Images** *Голова и шея.* [[paper](https://doi.org/10.25792/hn.2026.14.5.155-162)]
- [2026] **AI-DRIVEN OCULOMICS: RETINAL IMAGING BIOMARKERS FOR SYSTEMIC DISEASE - FROM CARDIOVASCULAR RISK TO NEURODEGENERATION AND FOUNDATION MODELS** *International Journal of Innovative Technologies in Social Science* [[paper](https://doi.org/10.31435/ijitss.3(51).2026.5896)]
- [2026] **Multimodal Retinal Imaging for the Detection of Early Alzheimer’s Disease: Combining Biochemical, Structural, and Vascular Biomarkers** *Bioengineering* [[paper](https://doi.org/10.3390/bioengineering13091041)]
- [2026] **Modular multi-task deep learning framework for prediction of treatment initiation in neovascular age-related macular degeneration modular AI for NVAMD treatment initiation study-MANTIS** *British Journal of Ophthalmology* [[paper](https://doi.org/10.1136/bjo-2025-328327)]
- [2026] **Age-invariant functional retinal biomarkers for Alzheimer’s disease using adversarial deep learning** *Artificial Intelligence in Health* [[paper](https://doi.org/10.36922/aih026320107)]
- [2026] **Клинические, демографические и структурные параметры у пациентов с возрастной макулярной дегенерацией** *Офтальмология Восточная Европа* [[paper](https://doi.org/10.34883/pi.2026.16.3.017)]
- [2026] **A spatial adaptive multi-scale ConvNeXt framework for robust, calibrated, and statistically validated multi-class retinal OCT classification** *Frontiers in Artificial Intelligence* [[paper](https://doi.org/10.3389/frai.2026.1898978)]
- [2026] **The integration of artificial intelligence into intravascular optical coherence tomography** *Undergraduate Research in Health Journal* [[paper](https://doi.org/10.7196/urhj.2026.v4i1.4150)]
- [2026] **Retinal Cyst Detection from Optical Coherence Tomography Images** *arXiv (Cornell University)* [[paper](https://arxiv.org/abs/2604.10843)]
- [2026] **Artificial intelligence in cardiovascular imaging 2025: insights from the National Societies Cardiology journals** *European Heart Journal* [[paper](https://doi.org/10.1093/eurheartj/ehag302)]
- [2026] **Advanced optical coherence tomography image analysis with a tri-path deep neural framework for enhanced retina disease detection and clinical interpretability** *Biomedical Signal Processing and Control* [[paper](https://doi.org/10.1016/j.bspc.2026.109720)]
- [2026] **A comparative analysis of machine learning, deep learning, and ensemble learning models for suicidal ideation detection on social media. ** *MED* [[paper](https://doi.org/10.1371/journal.pmen.0000721)]

##### 2025

- [2025] **Perbandingan Kinerja Arsitektur MobileneTV2 dan MobileneTV3 Dalam Klasifikasi Penyakit Retina pada Citra Optical Coherence Tomography (OCT) Menggunakan Optimizer AdamW dan SGD** *Bulletin of Computer Science Research* [[paper](https://hostjournals.com/bulletincsr/article/view/915)]
- [2025] **MLGF-GAN: a multi-level local-global feature fusion GAN for OCT image super-resolution** *Biomedical Physics & Engineering Express* [[paper](https://doi.org/10.1088/2057-1976/ae2623)]
- [2025] **Uncovering unstable plaques: deep learning segmentation in optical coherence tomography** *Computer Optics* [[paper](https://doi.org/10.18287/2412-6179-co-1571)]
- [2025] **Deep Learning Classification on Optical Coherence Tomography Retina Images** *CRC Press eBooks* [[paper](https://doi.org/10.1201/9781003474395-16)]
- [2025] **Optoretinography with actively stabilized adaptive optics optical coherence tomography** *Biomedical Optics Express* [[paper](https://doi.org/10.1364/boe.566376)]
- [2025] **Application of Semantic Segmentation Cascade Approach for Visualization of Optical Coherence Tomography Data** *Scientific Visualization* [[paper](https://doi.org/10.26583/sv.18.2.02)]
- [2025] **Identification of Alzheimer’s disease-related optical signatures in the human retina using optical coherence tomography and weakly supervised deep learning** *Three-Dimensional and Multidimensional Microscopy: Image Acquisition and Processing* [[paper](https://doi.org/10.1117/12.3042542)]

##### 2024

- [2024] **Speckle Feature Classification for Optical Coherence Tomography Flow Rate Assessment** *International Conference on Digital Image Computing: Techniques and Applications (DICTA)* [[paper](https://doi.org/10.1109/dicta63115.2024.00071)]
- [2024] **Advanced shape detection in Optical Coherence Tomography (OCT) imaging** *Ain Shams Engineering Journal* [[paper](https://doi.org/10.1016/j.asej.2024.102981)]
- [2024] **Classification of Optical Coherence Tomography Images Using Generative Adversarial Networks** *International Journal of Engineering* [[paper](https://dx.doi.org/10.5829/ije.2025.38.02b.13)]
- [2024] **Optical coherence retinal tomography as a prognostic biomarker of multiple sclerosis progression** *Russian neurological Journal* [[paper](https://dx.doi.org/10.30629/2658-7947-2024-29-3-16-23)]
- [2024] **Survey on Diagnosing Retina Diseases in Optical Coherence Tomography Images Based on Deep Learning** *Journal of Al-Qadisiyah for Computer Science and Mathematics* [[paper](https://dx.doi.org/10.29304/jqcsm.2024.16.21568)]
- [2024] **HTC-retina: A hybrid retinal diseases classification model using transformer-Convolutional Neural Network from optical coherence tomography images** *Computers in Biology and Medicine* [[paper](https://doi.org/10.1016/j.compbiomed.2024.108726)]
- [2024] **Analisis Retinal Optical Coherence Tomography (OCT) Untuk Deteksi Kerusakan Retina Menggunakan Metode Machine Learning** *JSAI (Journal Scientific and Applied Informatics)* [[paper](https://dx.doi.org/10.36085/jsai.v7i2.6420)]
- [2024] **Study of Cardiovascular Diseases in the Retina, Obtained by Optical Coherence Tomography** *IEEE International Conference on Smart Information Systems and Technologies (SIST)* [[paper](https://doi.org/10.1109/sist61555.2024.10629520)]
- [2024] **Efficient Semantic Segmentation of Optical Coherence Tomography Images for Retina Layer Analysis on Edge Devices** *International Conference on Applied System Innovation* [[paper](https://doi.org/10.1109/icasi60819.2024.10547762)]
- [2024] **Deep learning based characterization of human organoids using optical coherence tomography** *Biomedical Optics Express* [[paper](https://doi.org/10.1364/boe.515781)]
- [2024] **Classification of optical coherence tomography images using deep machine-learning methods** *Digital Diagnostics* [[paper](https://doi.org/10.17816/dd623801)]

[⬆ Back to top](#paper-list)

#### Ophthalmologie

##### 2026

- [2026] **Assessment of the association between superficial macular microvasculature and central 12° visual field in severe primary open angle glaucoma** *Eye* [[paper](https://doi.org/10.1038/s41433-026-04978-0)]
- [2026] **Structural retinal changes and visual field loss across timing of damage in children with cerebral visual impairment** *Acta Ophthalmologica* [[paper](https://doi.org/10.1111/aos.70262)]
- [2026] **An OCT-based Structural Evaluation Framework for Laser-Induced Retinal Lesions in Mice and Exploratory Application Under ALDH2 Modulation** *Experimental Eye Research* [[paper](https://doi.org/10.1016/j.exer.2026.111307)]
- [2026] **The retinal microvasculature as a predictive window for systemic vascular health in CKM syndrome: A narrative review** *Microvascular Research* [[paper](https://doi.org/10.1016/j.mvr.2026.105031)]
- [2026] **Memory-guided mutual information optimization in retinal imaging for early stroke detection and subtyping** *Medical Image Analysis* [[paper](https://doi.org/10.1016/j.media.2026.104382)]
- [2026] **Extrafoveal type 1 macular neovascularisations presenting as pigmentary abnormalities** *Graefe s Archive for Clinical and Experimental Ophthalmology* [[paper](https://doi.org/10.1007/s00417-026-07611-8)]
- [2026] **Retinal detachment after ICL surgery treated with foldable capsule buckle: a case report** *BMC Ophthalmology* [[paper](https://doi.org/10.1186/s12886-026-05531-z)]
- [2026] **Intravitreal antiglaucoma treatment: refractive changes and retinal effects in rats** *Scientific Reports* [[paper](https://doi.org/10.1038/s41598-026-74370-1)]
- [2026] **Artificial intelligence for glaucoma detection in highly myopic eyes: A review** *Neurocomputing* [[paper](https://doi.org/10.1016/j.neucom.2026.135286)]
- [2026] **Das Auge als Spiegel des Herzens – Retinale Befunde bei Herzinsuffizienz und kardiovaskulären Erkrankungen** *Zeitschrift für Gerontologie und Geriatrie* [[paper](https://doi.org/10.1007/s00391-026-02667-x)]
- [2026] **Acute macular neuroretinopathy in a second-trimester pregnant patient: A case report and literature review** [[paper](https://doi.org/10.5348/100059z17na2026cr)]
- [2026] **Type 4 macular neovascularisation arising from a congenital toxoplasmosis scar** *Eye* [[paper](https://doi.org/10.1038/s41433-026-04963-7)]
- [2026] **Unsupervised Learning Techniques for Discovery of Novel Retinal Biomarkers** *Wiley eBooks* [[paper](https://doi.org/10.1002/9781394486090.ch11)]
- [2026] **Structural changes in the retinal layers of patients with Steinert disease** *Frontiers in Ophthalmology* [[paper](https://doi.org/10.3389/fopht.2026.1959492)]
- [2026] **Genetic insights into foveal morphology and its associations with pigmentation and age-related macular degeneration** *Research Explorer (The University of Manchester)* [[paper](https://research.manchester.ac.uk/en/publications/7d74f27f-3fd8-4bc0-927f-a4b2eb141913)]
- [2026] **Exploring retinal changes in Dementia and Multiple Sclerosis** *Research Portal (Queen's University Belfast)* [[paper](https://pure.qub.ac.uk/en/studentTheses/260d10d4-cc02-4a18-8f28-48e5918f6113)]
- [2026] **Metabolic threat to vision: Hyperuricemia-associated retinal ganglion cell damage through inflammatory and apoptotic pathways** *Experimental Eye Research* [[paper](https://doi.org/10.1016/j.exer.2026.111250)]
- [2026] **Brain care score and retinal health: structural and metabolic insights from the UK Biobank** *GeroScience* [[paper](https://doi.org/10.1007/s11357-026-02579-z)]
- [2026] **The A53T Parkinson’s Disease Mouse Model Shows Abnormal Outer Retinal OCT Metabolic Biomarker Patterns** *Investigative Ophthalmology & Visual Science* [[paper](https://doi.org/10.1167/iovs.67.12.28)]
- [2026] **Layer-Specific Associations of Axial Length With Retinal and Choroidal Thickness: A Nationally Representative Population-Based Study** *Investigative Ophthalmology & Visual Science* [[paper](https://doi.org/10.1167/iovs.67.12.26)]
- [2026] **Peripapillary retinal nerve fiber layer and choroidal vascularity correlate with disease activity in systemic lupus erythematosus** *Graefe s Archive for Clinical and Experimental Ophthalmology* [[paper](https://doi.org/10.1007/s00417-026-07558-w)]
- [2026] **The Effect of Different Auditory Conditions on Pattern-Reversal Visual Evoked Potentials (PVEPs) in Healthy Adults** *Brain Sciences* [[paper](https://doi.org/10.3390/brainsci16101115)]
- [2026] **Temporal inverted internal limiting membrane flap technique for a 500 μm full-thickness macular hole** *Medicine* [[paper](https://doi.org/10.1097/md.0000000000051227)]
- [2026] **Role of single Ig IL-1-related receptor (SIGIRR/IL-1R8) in the immunopathogenesis of age-related macular degeneration (AMD)** *Research Portal (Queen's University Belfast)* [[paper](https://pure.qub.ac.uk/en/studentTheses/05ffd413-1bdf-4609-aeca-05b8843ef4b9)]
- [2026] **Digital insights into neurodegenerative disease: a scoping review protocol of central visual dysfunction in isolated rapid eye movement sleep behaviour disorder** *Open Science Framework* [[paper](https://doi.org/10.17605/osf.io/kr26s)]
- [2026] **Evidence of an aging-like foveal profile in healthy fellow eyes of patients with idiopathic macular hole** *Graefe s Archive for Clinical and Experimental Ophthalmology* [[paper](https://doi.org/10.1007/s00417-026-07537-1)]
- [2026] **Impact of Anti-VEGF treatment on retinal anatomy and electrophysiological function in diabetic macular edema** *Documenta Ophthalmologica* [[paper](https://doi.org/10.1007/s10633-026-10163-1)]
- [2026] **Sushrutha’s Reflex: A Novel Clinical Sign for Detecting Focal Macular Surface Elevation** *Journal of VitreoRetinal Diseases* [[paper](https://doi.org/10.1177/24741264261495467)]
- [2026] **Retinal phenotypes and longitudinal clinical courses in patients with NPHP1-associated Senior-Løken syndrome** *American Journal of Ophthalmology* [[paper](https://doi.org/10.1016/j.ajo.2026.10.020)]
- [2026] **A low-level visual common factor explained by drusen thickness in patients with early to intermediate age-related macular degeneration** *Ophthalmology Science* [[paper](https://doi.org/10.1016/j.xops.2026.101453)]
- [2026] **Integration of biomarkers in common retinal neurodegenerative diseases: a comprehensive review** *Mammalian Genome* [[paper](https://doi.org/10.1007/s00335-026-10282-9)]
- [2026] **Acute idiopathic blind spot enlargement syndrome in a patient with high myopia** *PubMed Central* [[paper](https://pmc.ncbi.nlm.nih.gov/articles/PMC13727213/)]
- [2026] **Optic nerve damage due to previous meningitis** *Russian ophthalmology of children* [[paper](https://doi.org/10.25276/2307-6658-2026-3-44-49)]
- [2026] **Combined retinal pathology in patients with coloboma of the iris and choroid** *Russian ophthalmology of children* [[paper](https://doi.org/10.25276/2307-6658-2026-3-35-43)]
- [2026] **Retinal Arteriolar Tortuosity with Nailfold Capillary Abnormalities** *Ophthalmology* [[paper](https://doi.org/10.1016/j.ophtha.2026.08.019)]
- [2026] **Is extensive macular atrophy with pseudodrusen a variant of age-related macular degeneration? Insights from the first multiethnic, multicentre US cohort** *Canadian Journal of Ophthalmology* [[paper](https://doi.org/10.1016/j.jcjo.2026.07.008)]
- [2026] **Neovascular and Non-Neovascular Subretinal Fluid Associated with Angioid Streaks: Comparative Imaging Analysis with Long-Term Follow-up** *Ophthalmology Retina* [[paper](https://doi.org/10.1016/j.oret.2026.09.018)]
- [2026] **Rare pediatric coexistence of combined hamartoma of the retina and retinal pigment epithelium and Coats’ disease: Clinical course, imaging, and management** *Journal Français d Ophtalmologie* [[paper](https://doi.org/10.1016/j.jfo.2026.104963)]
- [2026] **Baseline Optical Coherence Tomography Biomarkers Predict Failure to Dry the Macula on Anti-VEGF Therapy in Diabetic Macular Oedema — but Only When Response Is Defined Anatomically: A Systematic Review and Meta-Analysis** *Open Access Indonesian Journal of Medical Reviews* [[paper](https://doi.org/10.37275/oaijmr.v6i5.932)]
- [2026] **Disrupted development of the retina in the Ccdc85c knockout rat** *Veterinary Pathology* [[paper](https://doi.org/10.1177/03009858261477041)]
- [2026] **The Retina Remembers: Integrating Stroke, Ophthalmological, and Epileptological Perspectives in Posterior Circulation Imaging** *SVOA Neurology* [[paper](https://doi.org/10.58624/svoane.2026.07.039)]
- [2026] **Updated Guidelines for the Management of Neovascular Age-Related Macular Degeneration by the European Society of Retina Specialists** *Ophthalmologica* [[paper](https://doi.org/10.1159/oph/aeeag010)]
- [2026] **The subretinal space: from surgical target to therapeutic compartment — A narrative review** *Survey of Ophthalmology* [[paper](https://doi.org/10.1016/j.survophthal.2026.08.013)]
- [2026] **3D fast ray-traced distortion correction of indirectly viewed intraoperative retinal OCT for surgical tool path reconstruction** *Biomedical Optics Express* [[paper](https://doi.org/10.1364/boe.606448)]
- [2026] **An NR2F1-dependent retinoic acid network controls retinal specialization in mice and reveals foveal hypoplasia in patients with BBSOAS** *bioRxiv (Cold Spring Harbor Laboratory)* [[paper](https://doi.org/10.64898/2026.09.22.753406)]
- [2026] **Diagnostic challenges of glaucoma in patients with diabetes mellitus** *National Journal glaucoma* [[paper](https://doi.org/10.53432/2078-4104-2026-25-3-85-92)]
- [2026] **OPHTHALMIC ASPECTS OF FIBROMYALGIA** *Eastern Ukrainian Medical Journal* [[paper](https://doi.org/10.21272/eumj.2026;14(3);685-695)]
- [2026] **Coloboma de iris bilateral asociado a catarata madura: reporte de caso y manejo quirúrgico Bilateral iris coloboma associated with mature cataract: case report and surgical management** *Revista GICOS* [[paper](https://erevistas.saber.ula.ve/index.php/gicos/article/view/23346)]
- [2026] **Experimental study on the influence of pupil diameter on laser‐induced retinal damage effects** *Photochemistry and Photobiology* [[paper](https://doi.org/10.1111/php.70147)]
- [2026] **Ketogenic diet attenuates Müller cell activation and retinal neuroinflammation in autoimmune glaucoma through acetylation‑mediated FOXO signalling** *International Journal of Molecular Medicine* [[paper](https://doi.org/10.3892/ijmm.2026.5992)]
- [2026] **Towards Automated Pars Plana Vitrectomy and Epiretinal Membrane Peeling** *eScholarship (California Digital Library)* [[paper](https://escholarship.org/uc/item/9931f0tm)]
- [2026] **Proliferative tissue filling a full-thickness macular hole secondary to proliferative diabetic retinopathy: a case report with clinicopathological analysis** *BMC Ophthalmology* [[paper](https://doi.org/10.1186/s12886-026-05303-9)]
- [2026] **Anterior Defocusing of the Nd:YAG Laser Aiming Beam for Treatment ofPremacular Sub-Internal Limiting Membrane (Sub-ILM) Hemorrhage: A CaseReport** *Case Reports in Ophthalmology* [[paper](https://doi.org/10.1159/cop/acaag027)]
- [2026] **Multimodal imaging characterization of structural phenotypes and biomarkers in choroidal hemangioma associated with Sturge–Weber syndrome** *Research Square* [[paper](https://doi.org/10.21203/rs.3.rs-10870553/v1)]
- [2026] **Vitreous metagenomic detection of Rickettsia felis in culture-negative endogenous endophthalmitis: a case report** *BMC Ophthalmology* [[paper](https://doi.org/10.1186/s12886-026-05291-w)]
- [2026] **Leber hereditary optic neuropathy: a clinical case of an autosomal recessive form associated with a DNAJC30 mutation** *Russian Pediatric Ophthalmology* [[paper](https://doi.org/10.17816/rpoj702745)]
- [2026] **A new omics view of retinal aging: Cell-type vulnerability, spatial niches, and disease susceptibility** *Experimental Eye Research* [[paper](https://doi.org/10.1016/j.exer.2026.111243)]
- [2026] **A Bayesian conceptual framework for evaluating the potential pathogenicity of retinal micro- and nanoplastics: Methodological demonstration and illustrative application** *Next research.* [[paper](https://doi.org/10.1016/j.nexres.2026.102497)]
- [2026] **Early Molecular Testing for Presumptive Genetic Eye Diseases** *Genes* [[paper](https://doi.org/10.3390/genes17091092)]
- [2026] **Widening the Spectrum of Disease Expression due to Heterozygous Variants in EFEMP1** *JAMA Ophthalmology* [[paper](https://doi.org/10.1001/jamaophthalmol.2026.3828)]
- [2026] **NEURORETINA: AI-Integrated Retina Scanner for Early Detection of Alzheimer Disease** *Lecture notes in networks and systems* [[paper](https://doi.org/10.1007/978-3-032-29322-0_11)]
- [2026] **Occlusive Retinal Vasculitis after Intravitreal Faricimab** *Ophthalmology* [[paper](https://doi.org/10.1016/j.ophtha.2026.08.020)]
- [2026] **A no-code artificial intelligence platform for classifying fluid subtypes in diabetic macular edema: A proof-of-concept workflow using Google Teachable Machine** *Oman Journal of Ophthalmology* [[paper](https://doi.org/10.4103/ojo.ojo_367_25)]
- [2026] **Retinal biomarker assessments in psychiatric disorders: perspective and roadmap from a data and methods sharing initiative** *Nature Mental Health* [[paper](https://doi.org/10.1038/s44220-026-00719-0)]
- [2026] **Mid-term changes detected by corneal topography and optical coherence tomography after prophylactic laser iridotomy in primary angle closure suspect** *International Ophthalmology* [[paper](https://doi.org/10.1007/s10792-026-04236-y)]
- [2026] **The Retina as a Window to Metal-Induced Neurotoxicity** *IGI Global eBooks* [[paper](https://doi.org/10.4018/979-8-2600-1403-5.ch004)]
- [2026] **Dual Targeting of Galanin Receptor 3 Signaling and Redox Homeostasis Enhances Photoreceptor Survival in Retinas of rd10 Mice** *Antioxidants* [[paper](https://doi.org/10.3390/antiox15091073)]
- [2026] **Retinal optical coherence tomography imaging in rodent models of diabetic retinopathy: overview of the impact of diabetes on the retina of different strains and models** *Heliyon* [[paper](https://doi.org/10.1016/j.heliyon.2026.e45290)]
- [2026] **Effects of Antituberculosis Treatment on Visual Acuity and on Retina, as Assessed by Optical Coherence Tomography Findings** *Journal of Applied Sciences and Clinical Practice* [[paper](https://doi.org/10.4103/jascp.jascp_2_26)]
- [2026] **Optical coherence tomography characteristics of the optic nerve in Ecuadorian glaucoma patients** *Revista Brasileira de Oftalmologia* [[paper](https://doi.org/10.37039/1982.8551.20260042)]
- [2026] **SIGNS OF OCULAR DAMAGE IN PATIENTS WITH DM BY OPTICAL COHERENCE TOMOGRAPHY** *Eureka Journal of Health Sciences & Medical Innovation* [[paper](https://eurekaoa.com/index.php/index/article/view/1400)]
- [2026] **Optical coherence tomography of the retina and optic nerve in the diagnosis of secondary progressive multiple sclerosis** *Сибирский научный медицинский журнал* [[paper](https://doi.org/10.18699/ssmj20260111)]
- [2026] **Volumetric montaging of optical coherence tomography in human retinas** *bioRxiv (Cold Spring Harbor Laboratory)* [[paper](https://doi.org/10.64898/2026.02.21.706699)]
- [2026] **Impact of multifocal contact lens wear on optical coherence tomography measurements of the cornea and retina** *Photodiagnosis and Photodynamic Therapy* [[paper](https://doi.org/10.1016/j.pdpdt.2026.105395)]
- [2026] **Polarization maintaining fiber with simple optical configuration for polarization-insensitive optical coherence tomography** *SPIE Advanced Biophotonics Conference (SPIE ABC)* [[paper](https://doi.org/10.1117/12.3098980)]
- [2026] **Expanding Access to Retinal Imaging Through Patient-Operated Optical Coherence Tomography in a Veterans Affairs Retina Clinic** *Bioengineering* [[paper](https://doi.org/10.3390/bioengineering13010061)]
- [2026] **Serial Optical Coherence Tomography of Epiretinal Membrane Formation** *American Journal of Ophthalmology* [[paper](https://doi.org/10.1016/j.ajo.2026.01.016)]
- [2026] **Retinal Hyperreflective Foci as Candidate Biomarkers of Systemic Micro-and Nanoplastics Exposure: A Translational Hypothesis** *SSRN Electronic Journal* [[paper](https://doi.org/10.2139/ssrn.7133300)]

##### 2025

- [2025] **Quantitative evaluation of retina with optical coherence tomography in experimental rabbits** *Journal of Anatomy* [[paper](https://doi.org/10.1111/joa.70094)]
- [2025] **Description standard for optical coherence tomography image of macular area of the retina** *Fyodorov journal of ophthalmic surgery* [[paper](https://doi.org/10.25276/0235-4160-2025-4-104-110)]
- [2025] **Optical Coherence Tomography Measurements of Retina and Choroid in Autism Spectrum Disorder: A Systematic Review and Meta-Analysis** *Ophthalmic Research* [[paper](https://doi.org/10.1159/000549417)]
- [2025] **Structural alterations in the retina and choroid of keratoconus patients detected by optical coherence tomography: A systematic review and meta-analysis** *Survey of Ophthalmology* [[paper](https://doi.org/10.1016/j.survophthal.2025.11.004)]
- [2025] **Morphological Changes of the Retina in Alcohol Use Disorder: A Systematic Review and Meta-analysis of Studies Using Optical Coherence Tomography** *Indian Journal of Psychological Medicine* [[paper](https://doi.org/10.1177/02537176251377494)]
- [2025] **Macular Optical Coherence Tomography Findings in High Myopia** *Al-Azhar International Medical Journal /Al-Azhar International Medical Journal* [[paper](https://doi.org/10.21608/aimj.2025.402705.2641)]
- [2025] **Resin-embedded murine ex vivo retina as durable models for optical coherence tomography** *Optical Methods for Inspection, Characterization, and Imaging of Biomaterials* [[paper](https://doi.org/10.1117/12.3062588)]
- [2025] **Study of neurodegeneration in multiple sclerosis using optical coherence tomography of the retina and magnetic resonance morphometry of the brain** *S S Korsakov Journal of Neurology and Psychiatry* [[paper](https://doi.org/10.17116/jnevro202512507266)]
- [2025] **High-throughput spatio-temporal optical coherence tomography (STOC-T)** *Optics Continuum* [[paper](https://doi.org/10.1364/optcon.564109)]
- [2025] **AI-Based Detection and Correction of Motion Artifacts in Optical Coherence Tomography Scans of the Retina** *International Conference in Electronic Engineering & Information Technology (EEITE)* [[paper](https://doi.org/10.1109/eeite65381.2025.11166457)]
- [2025] **Quantifying the influence of optical coherence tomography beam tilt in each retinal layer** *PLoS ONE* [[paper](https://doi.org/10.1371/journal.pone.0325217)]
- [2025] **Role of microscope-integrated optical coherence tomography (MiOCT) in surgical retina** *Haryana Journal of Ophthalmology* [[paper](https://doi.org/10.4103/hjoo.hjoo_8_26)]
- [2025] **Diagnostic Accuracy of Optical Coherence Tomography in Patients with Optic Neuritis** *Journal of Advanced Trends in Medical Research* [[paper](https://doi.org/10.4103/atmr.atmr_38_25)]
- [2025] **Resin-embedded ex vivo mouse retina as durable phantoms for optical coherence tomography** *Label-free Biomedical Imaging and Sensing (LBIS)* [[paper](https://doi.org/10.1117/12.3043775)]
- [2025] **Author response for "Obesity‐related early structural alterations in the retina detected by optical coherence tomography"** *Publons reviews and discussion* [[paper](https://doi.org/10.1111/dom.16344/v2/response1)]
- [2025] **Pupil wobble in point-scanning retinal optical coherence tomography systems** *Optics Letters* [[paper](https://doi.org/10.1364/ol.547035)]
- [2025] **Review for "Obesity‐related early structural alterations in the retina detected by optical coherence tomography"** *Publons reviews and discussion* [[paper](https://doi.org/10.1111/dom.16344/v1/review6)]
- [2025] **Heart-retina time analysis using electrocardiogram-coupled time-resolved dynamic optical coherence tomography** *Scientific Reports* [[paper](https://doi.org/10.1038/s41598-024-84417-w)]
- [2025] **Decision letter for "Obesity‐related early structural alterations in the retina detected by optical coherence tomography"** *Publons reviews and discussion* [[paper](https://doi.org/10.1111/dom.16344/v1/decision1)]
- [2025] **Supplementary Material for: Optical coherence tomography measurements of retina and choroid in autism spectrum disorder: a systematic review and meta-analysis** *Figshare* [[paper](https://figshare.com/articles/dataset/Supplementary_Material_for_Optical_coherence_tomography_measurements_of_retina_and_choroid_in_autism_spectrum_disorder_a_systematic_review_and_meta-analysis/30530045)]
- [2025] **Longitudinal changes in the inner retina in long‐term evolution type 1 diabetic patients without diabetic retinopathy evaluated by optical coherence tomography** *Acta Ophthalmologica* [[paper](https://doi.org/10.1111/aos.17379)]
- [2025] **OPTICAL COHERENCE TOMOGRAPHY IN AGE-RELATED MACULAR DEGENERATION** *Turkiye Klinikleri eBooks* [[paper](https://doi.org/10.5336/978-625-395-540-3_p47)]

##### 2024

- [2024] **OPTICAL COHERENCE TOMOGRAPHY IN DIAGNOSTICS OF OPTIC NERVE DISEASES** *Journal of Medical Genetics and Clinical Biology* [[paper](https://doi.org/10.61796/jmgcb.v2i2.1132)]
- [2024] **Retinal Optical Coherence Tomography in Bipolar Disorder: A Scoping Review** *Neuropsychobiology* [[paper](https://doi.org/10.1159/000543290)]
- [2024] **Ultra-Widefield Optical Coherence Tomography Beyond the Ora Serrata in Retinopathy of Prematurity** *JAMA Ophthalmology* [[paper](https://doi.org/10.1001/jamaophthalmol.2024.5533)]
- [2024] **Nonperfused Retinal Capillaries -- A New Method Developed on OCT and OCTA** [[paper](https://arxiv.org/abs/2411.05244)]
- [2024] **Multiscale Color Guided Attention Ensemble Classifier for Age-Related Macular Degeneration using Concurrent Fundus and Optical Coherence Tomography Images** [[paper](https://arxiv.org/abs/2409.00718)]
- [2024] **Use of Tear Substitutes to enhance the Image Quality of the Optic Nerve and Retina by Optical Coherence Tomography** *International Journal of Ophthalmology & Visual Science* [[paper](https://doi.org/10.11648/j.ijovs.20240903.13)]
- [2024] **Polarization-insensitive optical coherence tomography using polarization maintaining fiber with a simple optical configuration** *Photonics Research* [[paper](https://doi.org/10.1364/prj.524969)]
- [2024] **Deep Learning to Predict Glaucoma Progression using Structural Changes in the Eye** [[paper](https://arxiv.org/abs/2406.05605)]
- [2024] **Optical coherence tomography in the management of diabetic macular oedema in sub-Saharan Africa** *African vision and eye health* [[paper](https://doi.org/10.4102/aveh.v83i1.918)]
- [2024] **Preretinal deposits as a clinical sign of an inflammatory reaction on optical coherence tomography** *Modern technologies in ophtalmology* [[paper](https://dx.doi.org/10.25276/2312-4911-2024-3-33-38)]
- [2024] **Development of a linear optical coherence tomography low-cost system for ophthalmic applications** *Biomedical Spectroscopy, Microscopy, and Imaging* [[paper](https://doi.org/10.1117/12.3016988)]
- [2024] **Cohort Profile Update: The Glostrup Population Studies 1964–2024** *International Journal of Epidemiology* [[paper](https://doi.org/10.1093/ije/dyae051)]
- [2024] **Durable ex vivo mouse retina 3D tissue models for optical coherence tomography** *Label-free Biomedical Imaging and Sensing (LBIS)* [[paper](https://dx.doi.org/10.1117/12.3002538)]
- [2024] **Structural changes in the retina as a potential biomarker in Parkinson's disease: an approach from optical coherence tomography** *Frontiers in Neuroimaging* [[paper](https://doi.org/10.3389/fnimg.2024.1340754)]
- [2024] **An automated process for bulk downloading optical coherence tomography scans** *Graefe s Archive for Clinical and Experimental Ophthalmology* [[paper](https://doi.org/10.1007/s00417-024-06420-1)]
- [2024] **Evaluation of Bothrops jararaca retina using optical coherence tomography** *Journal of Exotic Pet Medicine* [[paper](https://doi.org/10.1053/j.jepm.2024.01.001)]

##### 2023

- [2023] **CONDITION OF THE CENTRAL ZONE OF THE RETINA AFTER Nd:YAG-LASER VITREOLYSIS OF THE MIDDLE VITREOUS ACCORDING TO OPTICAL COHERENCE TOMOGRAPHY IN PATIENTS WITH ARTIFHAKIA** *Медицина: теория и практика* [[paper](https://dx.doi.org/10.56871/mtp.2023.13.99.009)]
- [2023] **Diabetic Macular Edema Optical Coherence Tomography Biomarkers Detected with EfficientNetV2B1 and ConvNeXt** *Diagnostics* [[paper](https://doi.org/10.3390/diagnostics14010076)]

##### 2018

- [2018] **Clinically applicable deep learning for diagnosis and referral in retinal disease** *Nature Medicine* [[paper](https://doi.org/10.1038/s41591-018-0107-6)]
- [2018] **Pivotal trial of an autonomous AI-based diagnostic system for detection of diabetic retinopathy in primary care offices** *npj Digital Medicine* [[paper](https://doi.org/10.1038/s41746-018-0040-6)]
- [2018] **Identifying Medical Diagnoses and Treatable Diseases by Image-Based Deep Learning** *Cell* [[paper](https://doi.org/10.1016/j.cell.2018.02.010)]

[⬆ Back to top](#paper-list)

#### Kardiologie

##### 2026

- [2026] **Intravascular Imaging in Non-Complex PCI** *The American Journal of Cardiology* [[paper](https://doi.org/10.1016/j.amjcard.2026.10.015)]
- [2026] **Stenting Technique and Clinical Outcome in True Bifurcation PCI** *JACC: Cardiovascular Interventions* [[paper](https://doi.org/10.1016/j.jcin.2026.06.027)]
- [2026] **Perspective Chapter: The Digital Cath Lab – Robotic-Assisted PCI and AI in Lesion Assessment** *IntechOpen eBooks* [[paper](https://doi.org/10.5772/intechopen.1017965)]
- [2026] **Neuro Optical Coherence Tomography Imaging for Intracranial Aneurysm Treatment: A Technical Video Case** *American Journal of Neuroradiology* [[paper](https://doi.org/10.3174/ajnr.a9561)]
- [2026] **Eruptive Calcified Nodules in Patients with Acute Coronary Syndromes: Lessons From the TACTICS Registry and Other Studies** *Canadian Journal of Cardiology* [[paper](https://doi.org/10.1016/j.cjca.2026.07.363)]
- [2026] **Correlation between angiopoietin-2 levels and layered plaques in acute coronary syndrome: insights from an optical coherence tomography** *European journal of medical research* [[paper](https://doi.org/10.1186/s40001-026-04608-1)]
- [2026] **INTERVENTIONAL CARDIOLOGY - THE LATEST DEVELOPMENTS AND THE FUTURE** *International Journal of Innovative Technologies in Social Science* [[paper](https://doi.org/10.31435/ijitss.1(49).2026.4991)]
- [2026] **Intracoronary Optical Coherence Tomography Image Processing and Vessel Classification Using Machine Learning** [[paper](https://arxiv.org/abs/2602.15579)]
- [2026] **Risk Stratification and Peri-procedural Optimization in Complex Percutaneous Coronary Interventions: Evidence-based Insights for Improved Patient Outcomes** [[paper](https://doi.org/10.9734/ajcr/2026/v9i1355)]
- [2026] **Laser-Assisted OPN Technique for Recalcitrant Multilayer In-Stent Restenosis** *JACC Case Reports* [[paper](https://doi.org/10.1016/j.jaccas.2026.107058)]

##### 2025

- [2025] **Progression and Patterns of Radial Artery Calcification: Insights From Optical Coherence Tomography** *The Journal of invasive cardiology/The journal of invasive cardiology* [[paper](https://doi.org/10.25270/jic/25.00193)]
- [2025] **INTERVENTIONAL CARDIOLOGY: AN OVERVIEW OF CURRENT APPLICATIONS, CHALLENGES, AND FUTURE PATHWAYS – THE ERA OF AI-ASSISTED PCI?** *International Journal of Innovative Technologies in Social Science* [[paper](https://doi.org/10.31435/ijitss.4(48).2025.4740)]
- [2025] **Enhancing interventional cardiology training: a porcine heart-based coronary intervention simulator** *Bulletin of the National Research Centre/Bulletin of the National Research Center* [[paper](https://doi.org/10.1186/s42269-025-01341-3)]
- [2025] **Regional Disparities and Predictors of Intracoronary Imaging Use During Percutaneous Coronary Intervention in the United States** *The American Journal of Cardiology* [[paper](https://doi.org/10.1016/j.amjcard.2025.06.017)]
- [2025] **Introduction to Intracoronary Imaging Techniques** *CRC Press eBooks* [[paper](https://doi.org/10.1201/9781003460961-6)]
- [2025] **Evaluation of the UK Intervention Subspecialty Programme: The Trainees’ Experience** *Interventional Cardiology Reviews Research Resources* [[paper](https://doi.org/10.15420/icr.2024.54)]
- [2025] **Attenuation artifact detection and severity classification in intracoronary OCT using mixed image representations** [[paper](https://arxiv.org/abs/2503.05322)]
- [2025] **Enhancing Diagnostic Accuracy and Procedural Outcomes in Interventional Cardiology Through Machine Learning Algorithms** *Journal of the Society for Cardiovascular Angiography & Interventions* [[paper](https://doi.org/10.1016/j.jscai.2024.102511)]
- [2025] **Seeking and treating inflammation in ischaemic heart disease: are we ready?** *European Heart Journal Supplements* [[paper](https://doi.org/10.1093/eurheartjsupp/suaf029)]
- [2025] **Cardiologie. Cardiologie interventionnelle coronarienne et structurelle** *JMIG* [[paper](https://doi.org/10.53738/revmed.2025.21.900-1.13)]
- [2025] **Design of Bioresorbable Stent to Reduce the Risk of Strut Protrusion** *SSRN Electronic Journal* [[paper](https://doi.org/10.2139/ssrn.5216844)]

##### 2024

- [2024] **Research frontiers and hotspots in optical coherence tomography applications among patients with acute coronary syndromes: Bibliometric and visual analysis** *Medicine* [[paper](https://doi.org/10.1097/md.0000000000040216)]
- [2024] **Safety, efficacy, and optical coherence tomography insights into intravascular lithotripsy for the modification of noneruptive calcified nodules** *Catheterization and Cardiovascular Interventions* [[paper](https://doi.org/10.1002/ccd.31260)]
- [2024] **Coronary Stent and Balloon Entrapment Following Delivery Device Perforation** *The Journal of invasive cardiology/The journal of invasive cardiology* [[paper](https://dx.doi.org/10.25270/jic/24.00252)]
- [2024] **Intracoronary Imaging: Blind to Color and Sex but Not Income or Insurance** *Journal of the Society for Cardiovascular Angiography & Interventions* [[paper](https://doi.org/10.1016/j.jscai.2024.102018)]
- [2024] **Coronary Calcification Optical Coherence Tomography—Another Brick in the Wall** *The American Journal of Cardiology* [[paper](https://doi.org/10.1016/j.amjcard.2024.03.015)]
- [2024] **The year in cardiovascular medicine 2023: the top 10 papers in interventional cardiology** *European Heart Journal* [[paper](https://doi.org/10.1093/eurheartj/ehae110)]
- [2024] **Non-culprit plaque progression: What do we know?** *International Journal of Cardiology* [[paper](https://doi.org/10.1016/j.ijcard.2024.131881)]
- [2024] **Sodium-Glucose Cotransporter-2 Inhibitors Stabilize Coronary Plaques in Acute Coronary Syndrome With Diabetes Mellitus** *The American Journal of Cardiology* [[paper](https://doi.org/10.1016/j.amjcard.2023.12.056)]
- [2024] **Air pollution and acute coronary syndrome: The air we breathe** *Atherosclerosis* [[paper](https://dx.doi.org/10.1016/j.atherosclerosis.2024.117453)]

##### 2023

- [2023] **Deep learning segmentation of fibrous cap in intravascular optical coherence tomography images** [[paper](https://arxiv.org/abs/2311.06202)]

##### 2022

- [2022] **Structural constrained virtual histology staining for human coronary imaging using deep learning** [[paper](https://arxiv.org/abs/2211.06737)]

[⬆ Back to top](#paper-list)

#### Dermatologie

##### 2025

- [2025] **3D Deep-learning-based Segmentation of Human Skin Sweat Glands and Their 3D Morphological Response to Temperature Variations** *https://doi.org/10.1109/TMI.2025.3593284* [[paper](https://arxiv.org/abs/2504.17255)]

##### 2023

- [2023] **Deep Learning based Skin-layer Segmentation for Characterizing Cutaneous Wounds from Optical Coherence Tomography Images** [[paper](https://arxiv.org/abs/2306.01252)]

[⬆ Back to top](#paper-list)

#### Neuro & HNO

##### 2026

- [2026] **VEP latency delays predicts MRI neurodegenerative outcomes in multiple sclerosis** *Journal of Neurology* [[paper](https://doi.org/10.1007/s00415-026-14151-y)]

##### 2025

- [2025] **Optical coherence tomography in endovascular neurosurgery: current applications and future directions** *Journal of Clinical Neuroscience* [[paper](https://doi.org/10.1016/j.jocn.2025.111563)]
- [2025] **Bayesian Deep Learning Approaches for Uncertainty-Aware Retinal OCT Image Segmentation for Multiple Sclerosis** [[paper](https://arxiv.org/abs/2505.12061)]

##### 2024

- [2024] **Looking Beyond the Brain: Insights into Vascular Parkinsonism with Optical Coherence Tomography** *Parkinsonism & Related Disorders* [[paper](https://dx.doi.org/10.1016/j.parkreldis.2024.106696)]

[⬆ Back to top](#paper-list)

#### Weitere Anwendungen

##### 2026

- [2026] **Penetration depth monitoring in laser welding via end-to-end deep learning with a spatial–intensity representation of optical coherence tomography** *Optics & Laser Technology* [[paper](https://doi.org/10.1016/j.optlastec.2026.116583)]
- [2026] **Robust OCT-based weld-depth estimation in laser welding using spatial-temporal context and axial evidence** *Optics Express* [[paper](https://doi.org/10.1364/oe.618704)]
- [2026] **Low-latency seam localization for narrow-gap laser welding on industrial edge hardware** *Optics & Laser Technology* [[paper](https://doi.org/10.1016/j.optlastec.2026.116735)]
- [2026] **Universal physics-informed machine learning framework for the prediction of porosity defects in high-power laser beam welding with different metallic materials** *Journal of Laser Applications* [[paper](https://doi.org/10.2351/7.0002164)]
- [2026] **Numerical investigation of keyhole dynamics, molten pool flow, and bubble evolution in oscillating laser welding of Ti–6Al–2Zr–1Mo–3Nb alloy** *Journal of Materials Processing Technology* [[paper](https://doi.org/10.1016/j.jmatprotec.2026.119558)]
- [2026] **Time-resolved sedimentation of dense potato-starch suspensions measured by optical coherence tomography** [[paper](https://arxiv.org/abs/2608.15067)]
- [2026] **Autonomous calibration of OCT lag distance for the monitoring of the laser weld depth** *Procedia CIRP* [[paper](https://doi.org/10.1016/j.procir.2026.07.100)]
- [2026] **Online monitoring and process knowledge database-based feedback control of penetration depth during laser welding using coherent optical sensing** *Optics & Laser Technology* [[paper](https://doi.org/10.1016/j.optlastec.2026.116093)]
- [2026] **Laser Welding Online Monitoring Method Based on Dual-Channel OCT** *Chinese Journal of Lasers* [[paper](https://doi.org/10.3788/cjl251418)]
- [2026] **Effect of sheet-thickness ratio on fluid flow and keyhole dynamics in laser wobble lap welding of AA1050 aluminum** *Journal of Advanced Joining Processes* [[paper](https://doi.org/10.1016/j.jajp.2026.100426)]
- [2026] **Unified model integrating level set and modified ray-tracing methods for laser welding simulation** *Journal of Laser Applications* [[paper](https://doi.org/10.2351/7.0002060)]
- [2026] **Numerical simulation of audible sound generation from keyhole dynamics in oscillation laser welding of Ti-6Al-4V alloy** *Welding in the World* [[paper](https://doi.org/10.1007/s40194-026-02443-w)]
- [2026] **Depth monitoring protocol for OCT in laser welding with single-mode core and ring beam configurations** *Journal of Advanced Joining Processes* [[paper](https://doi.org/10.1016/j.jajp.2026.100396)]
- [2026] **Signal enhancement for OCT weld-depth monitoring via adaptive maximum intensity projection** *High-Power Laser Materials Processing: Applications, Diagnostics, and Systems XV* [[paper](https://doi.org/10.1117/12.3079846)]
- [2026] **Real-time laser weld depth sensing with deep learning trained on paired OCT and metallography cross sections** *High-Power Laser Materials Processing: Applications, Diagnostics, and Systems XV* [[paper](https://doi.org/10.1117/12.3079832)]
- [2026] **Needle-beam OCT with diffractive phase design for real-time keyhole depth measurement in laser welding** *High-Power Laser Materials Processing: Applications, Diagnostics, and Systems XV* [[paper](https://doi.org/10.1117/12.3079617)]
- [2026] **Online perception for penetration depth of laser welding based on OCT-longitudinal metallographic registration (invited)** *Infrared and Laser Engineering* [[paper](https://doi.org/10.3788/IRLA20250589)]
- [2026] **Experimental and computational study of temperature- and angle-dependent laser absorption in keyhole welding of copper along non-linear paths** *Journal of Materials Processing Technology* [[paper](https://doi.org/10.1016/j.jmatprotec.2026.119292)]
- [2026] **Advancing Defect Detection in Laser Welding: A Machine Learning Approach Based on Spatter Feature Analysis** *Sensors* [[paper](https://doi.org/10.3390/s26061825)]
- [2026] **Enhancement of OCT signal interpretability in deep penetration laser welding of aluminum** *Journal of Advanced Joining Processes* [[paper](https://doi.org/10.1016/j.jajp.2026.100385)]

##### 2025

- [2025] **Data-driven porosity monitoring in aluminum laser welding: integration of high-speed imaging and machine learning** *Optics & Laser Technology* [[paper](https://doi.org/10.1016/j.optlastec.2025.114545)]
- [2025] **Defect Segmentation in OCT scans of ceramic parts for non-destructive inspection using deep learning** [[paper](https://arxiv.org/abs/2510.00745)]
- [2025] **Reimagining chronic total occlusion management interventions: the role of artificial intelligence in imaging, planning, and procedural guidance** *The International Journal of Cardiovascular Imaging* [[paper](https://doi.org/10.1007/s10554-025-03527-2)]
- [2025] **Multimodal sensor fusion with SWIR imaging and audio for inline gas-tightness monitoring in laser-welded bipolar plates** *Optics & Laser Technology* [[paper](https://doi.org/10.1016/j.optlastec.2025.113441)]
- [2025] **Keyhole morphology monitoring in laser welding using optical coherence tomography** *Chinese Optics Letters* [[paper](https://doi.org/10.3788/col202523.031201)]

##### 2023

- [2023] **Understanding the coaxial optical coherence tomography signal during the laser welding of hidden T-joints** *Journal of Laser Applications* [[paper](https://doi.org/10.2351/7.0001157)]
- [2023] **Synchrotron validation of inline coherent imaging for tracking laser keyhole depth** *Additive manufacturing* [[paper](https://doi.org/10.1016/j.addma.2023.103798)]
- [2023] **An Efficient Method for Laser Welding Depth Determination Using Optical Coherence Tomography** *Sensors* [[paper](https://doi.org/10.3390/s23115223)]
- [2023] **Fusing optical coherence tomography and photodiodes for diagnosis of weld features during remote laser welding of copper-to-aluminum** *Journal of Laser Applications* [[paper](https://doi.org/10.2351/7.0000803)]

##### 2022

- [2022] **Algorithms for Weld Depth Measurement in Laser Welding of Copper with Scanning Optical Coherence Tomography** *Micromachines* [[paper](https://doi.org/10.3390/mi13122243)]
- [2022] **In-Process Analysis of Melt Pool Fluctuations with Scanning Optical Coherence Tomography for Laser Welding of Copper for Quality Monitoring** *Micromachines* [[paper](https://doi.org/10.3390/mi13111937)]

##### 2021

- [2021] **Cervical Optical Coherence Tomography Image Classification Based on Contrastive Self-Supervised Texture Learning** *https://doi.org/10.1002/mp.15630* [[paper](https://arxiv.org/abs/2108.05081)]
- [2021] **OCT Capillary Depth Measurement in Copper Micro Welding Using Green Lasers** *Applied Sciences* [[paper](https://doi.org/10.3390/app11062655)]

##### 2020

- [2020] **Applying optical coherence tomography for weld depth monitoring in remote laser welding of automotive battery tab connectors** *Journal of Laser Applications* [[paper](https://doi.org/10.2351/7.0000336)]
- [2020] **Keyhole mapping to enable closed-loop weld penetration depth control for remote laser welding of aluminum components using optical coherence tomography** *Journal of Laser Applications* [[paper](https://doi.org/10.2351/7.0000086)]
- [2020] **Real-time prediction of quality characteristics in laser beam welding using optical coherence tomography and machine learning** *Journal of Laser Applications* [[paper](https://doi.org/10.2351/7.0000077)]

##### 2019

- [2019] **Novel approach for weld depth determination using optical coherence tomography measurement in laser deep penetration welding of aluminum and steel** *Journal of Laser Applications* [[paper](https://doi.org/10.2351/1.5082263)]
- [2019] **Process control and quality assurance in remote laser beam welding by optical coherence tomography** *Journal of Laser Applications* [[paper](https://doi.org/10.2351/1.5096103)]
- [2019] **Inline weld depth measurement for high brilliance laser beam sources using optical coherence tomography** *Journal of Laser Applications* [[paper](https://doi.org/10.2351/1.5096104)]
- [2019] **Statistical evaluation method to determine the laser welding depth by optical coherence tomography** *Optics and Lasers in Engineering* [[paper](https://doi.org/10.1016/j.optlaseng.2019.03.014)]

##### 2018

- [2018] **Non-Destructive Identification of Weld-Boundary and Porosity Formation During Laser Transmission Welding by Using Optical Coherence Tomography** *IEEE Access* [[paper](https://doi.org/10.1109/access.2018.2882527)]

##### 2014

- [2014] **Automatic laser welding and milling with in situ inline coherent imaging** *Optics Letters* [[paper](https://doi.org/10.1364/ol.39.006217)]
- [2014] **3D Polymer Weld Seam Characterization Based on Optical Coherence Tomography for Laser Transmission Welding Applications** *Physics Procedia* [[paper](https://doi.org/10.1016/j.phpro.2014.08.055)]

[⬆ Back to top](#paper-list)

### Evaluation, Datensätze & Benchmarks

#### Grundlagen & Interferometrie

##### 2026

- [2026] **Your Benchmark Is Not Saturated: Reviving Multiple-Choice Evaluation with Answer Pooling** *arXiv (Cornell University)* [[paper](https://arxiv.org/abs/2609.37494)]

##### 2025

- [2025] **Is your benchmark truly adversarial? AdvScore: Evaluating Human-Grounded Adversarialness** *Conference of the Nations of the Americas Chapter of the Association for Computational Linguistics: Human Language Technologies (NAACL)* [[paper](https://doi.org/10.18653/v1/2025.naacl-long.27)]
- [2025] **LLMs Are Not Intelligent Thinkers: Introducing Mathematical Topic Tree Benchmark for Comprehensive Evaluation of LLMs** *Conference of the Nations of the Americas Chapter of the Association for Computational Linguistics: Human Language Technologies (NAACL)* [[paper](https://doi.org/10.18653/v1/2025.naacl-long.161)]
- [2025] **How NOT to benchmark your SITE metric: Beyond Static Leaderboards and Towards Realistic Evaluation** *TU/e Research Portal* [[paper](https://arxiv.org/abs/2510.06448)]

##### 2024

- [2024] **On the Benchmarking of LLMs for Open-Domain Dialogue Evaluation** [[paper](https://doi.org/10.18653/v1/2024.nlp4convai-1.1)]
- [2024] **Topic-Conversation Relevance (TCR) Dataset and Benchmarks** *neural information processing systems* [[paper](https://doi.org/10.52202/079017-4448)]
- [2024] **Benchmarking Cognitive Biases in Large Language Models as Evaluators** *Findings of the Association for Computational Linguistics: ACL (Findings of ACL)* [[paper](https://doi.org/10.18653/v1/2024.findings-acl.29)]
- [2024] **FrontierMath: A Benchmark for Evaluating Advanced Mathematical Reasoning in AI** *arXiv (Cornell University)* [[paper](https://arxiv.org/abs/2411.04872)]

##### 2023

- [2023] **Don't Make Your LLM an Evaluation Benchmark Cheater** *arXiv (Cornell University)* [[paper](https://arxiv.org/abs/2311.01964)]
- [2023] **HaluEval: A Large-Scale Hallucination Evaluation Benchmark for Large Language Models** *Conference on Empirical Methods in Natural Language Processing (EMNLP)* [[paper](https://doi.org/10.18653/v1/2023.emnlp-main.397)]
- [2023] **A Systematic Study and Comprehensive Evaluation of ChatGPT on Benchmark Datasets** *Findings of the Association for Computational Linguistics: ACL (Findings of ACL)* [[paper](https://doi.org/10.18653/v1/2023.findings-acl.29)]
- [2023] **Evaluating the Performance of Large Language Models on GAOKAO Benchmark** *arXiv (Cornell University)* [[paper](https://arxiv.org/abs/2305.12474)]

##### 2022

- [2022] **A Unified Evaluation of Textual Backdoor Learning: Frameworks and Benchmarks** *neural information processing systems* [[paper](https://doi.org/10.52202/068431-0362)]

##### 2021

- [2021] **Stance Detection Benchmark: How Robust is Your Stance Detection?** *K&uuml;nstliche Intell.* [[paper](https://doi.org/10.1007/s13218-021-00714-w)]
- [2021] **BEIR: A Heterogenous Benchmark for Zero-shot Evaluation of Information Retrieval Models** *arXiv (Cornell University)* [[paper](https://arxiv.org/abs/2104.08663)] [[code](https://github.com/UKPLab/beir)]

##### 2017

- [2017] **PMLB: a large benchmark suite for machine learning evaluation and comparison** *BioData Mining* [[paper](https://doi.org/10.1186/s13040-017-0154-4)]
- [2017] **HPatches: A Benchmark and Evaluation of Handcrafted and Learned Local Descriptors** *IEEE Computer Society Conference on Computer Vision and Pattern Recognition/Proceedings - IEEE Computer Society Conference on Computer Vision and Pattern Recognition/Proceedings* [[paper](https://doi.org/10.1109/cvpr.2017.410)]

##### 2014

- [2014] **A Benchmark Dataset for Automatic Detection of Claims and Evidence in the Context of Controversial Topics** [[paper](https://doi.org/10.3115/v1/w14-2109)]

[⬆ Back to top](#paper-list)

#### Datensätze & Benchmarks

##### 2023

- [2023] **OCTDL: Optical Coherence Tomography Dataset for Image-Based Deep Learning Methods** *https://doi.org/10.1038/s41597-024-03182-7* [[paper](https://arxiv.org/abs/2312.08255)]

##### 2022

- [2022] **Inflation of test accuracy due to data leakage in deep learning -based classification of OCT images** *https://doi.org/10.1038/s41597-022-01618-6* [[paper](https://arxiv.org/abs/2202.12267)]

[⬆ Back to top](#paper-list)

#### Übersichtsarbeiten

##### 2025

- [2025] **Toward Generalizable Evaluation in the LLM Era: A Survey Beyond Benchmarks** *arXiv (Cornell University)* [[paper](https://arxiv.org/abs/2504.18838)]

[⬆ Back to top](#paper-list)

### Surveys & Übersichtsarbeiten

#### Grundlagen & Interferometrie

##### 2023

- [2023] **Hot Topic “My Fandom &gt; Your Fandom” t-shirt** [[paper](https://doi.org/10.3998/mpub.12315327.cmp.7)]

[⬆ Back to top](#paper-list)

#### Übersichtsarbeiten

##### 2023

- [2023] **Deep Learning and Computer Vision for Glaucoma Detection: A Review** [[paper](https://arxiv.org/abs/2307.16528)]

##### 2021

- [2021] **Automatic Segmentation of the Optic Nerve Head Region in Optical Coherence Tomography : A Methodological Review** [[paper](https://arxiv.org/abs/2109.02322)]

##### 2017

- [2017] **Optical coherence tomography angiography** *Progress in Retinal and Eye Research* [[paper](https://doi.org/10.1016/j.preteyeres.2017.11.003)]

##### 2003

- [2003] **Optical coherence tomography - principles and applications** *Reports on Progress in Physics* [[paper](https://doi.org/10.1088/0034-4885/66/2/204)]

[⬆ Back to top](#paper-list)

<!-- END PAPER LIST -->

<!-- BEGIN CORPUS STATISTICS -->

## 📊 Corpus Statistics

**1593 papers** across **4 categories**.  
Sources: **arXiv** 118 (7%).  

### Top categories

| Category | Papers | Recent | |
|----------|--------|--------|-|
| application | **913** | 556 | ████████████ |
| method | **654** | 477 | █████████░░░ |
| evaluation | **21** | 1 | █░░░░░░░░░░░ |
| survey | **5** | 0 | █░░░░░░░░░░░ |

### By year

| Year | Papers | |
|------|--------|-|
| 1968 | 1 | █░░░░░░░░░░░ |
| 1988 | 1 | █░░░░░░░░░░░ |
| 1991 | 1 | █░░░░░░░░░░░ |
| 2001 | 1 | █░░░░░░░░░░░ |
| 2003 | 2 | █░░░░░░░░░░░ |
| 2011 | 1 | █░░░░░░░░░░░ |
| 2014 | 3 | █░░░░░░░░░░░ |
| 2017 | 3 | █░░░░░░░░░░░ |
| 2018 | 7 | █░░░░░░░░░░░ |
| 2019 | 5 | █░░░░░░░░░░░ |
| 2020 | 4 | █░░░░░░░░░░░ |
| 2021 | 8 | █░░░░░░░░░░░ |
| 2022 | 8 | █░░░░░░░░░░░ |
| 2023 | 35 | █░░░░░░░░░░░ |
| 2024 | 264 | ███░░░░░░░░░ |
| 2025 | 239 | ███░░░░░░░░░ |
| 2026 | 1010 | ████████████ |

### Momentum (hottest categories)

| Category | Total | Rate | Recent | Score |
|----------|-------|------|--------|-------|
| Method | 654 | 39.8/mo | 73% | 795 |
| Application | 913 | 46.3/mo | 61% | 288 |
| Survey | 5 | 0.0/mo | 0% | 0 |
| Evaluation | 21 | 0.1/mo | 5% | -70 |

### Trending keywords

| Keyword | Papers | Burst |
|---------|--------|-------|
| foundation model | 11 | 1.41 |
| spectral-domain | 59 | 1.18 |
| classification | 94 | 1.17 |
| dataset | 89 | 1.05 |
| plaque | 71 | 1.03 |
| macular degeneration | 59 | 1.03 |
| segmentation | 78 | 1.02 |
| retina | 547 | 1.01 |

### Top venues

| Venue | Papers |
|-------|--------|
| Biomedical Optics Express | 27 |
| Ophthalmology Science | 27 |
| Journal of the American College of Cardiology | 27 |
| European Heart Journal | 25 |
| CRC Press eBooks | 24 |
| Scientific Reports | 23 |
| BMC Ophthalmology | 23 |
| Investigative Ophthalmology & Visual Science | 23 |
| Journal of Clinical Medicine | 23 |
| Diagnostics | 22 |

### Research gaps (thinnest cells)

| Cell | Papers |
|------|--------|
| `survey/fundamentals` | 1 |
| `evaluation/review` | 1 |
| `application/derm` | 2 |
| `evaluation/dataset` | 2 |
| `method/gi` | 2 |

*Generated 2026-12 by `scripts/standard_stats.py`.*

<!-- END CORPUS STATISTICS -->

## 📖 Citation

If you use this skeleton for a project, please cite:

```bibtex
@misc{oct-research,
  author = {Weiß, Tobias},
  title = {OCT Research Corpus: Data-Driven Agentic Literature Review on Optical Coherence Tomography},
  year = {2026},
  publisher = {GitHub},
  url = {https://github.com/tobias-weiss-ai-xr/oct-research}
}
```

## 📄 License

MIT — see [LICENSE](LICENSE).
