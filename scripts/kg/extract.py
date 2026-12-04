"""Extract the embedded ``oct-research`` concept graph into ``docs/kg/concepts.md``.

Reads only the snapshot in ``docs/oct-research/`` (``papers.json``,
``concepts.json``, ``concept_graph.json``) — never the sibling checkout and never
the network — and writes one document with

1. the concept table: concept -> corpus papers -> WeldScope component,
2. what the corpus does *not* contain (the gaps WeldScope must not paper over).

The document is generated: edit this script, not the markdown.
``--check`` regenerates the text in memory and exits 1 when the committed file is
missing or stale.

Usage (from the repository root):
    python scripts/kg/extract.py           # refresh docs/kg/concepts.md
    python scripts/kg/extract.py --check   # exit 1 when stale
"""
from __future__ import annotations

import argparse
import json
import re
import sys
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
SNAP = REPO / "docs" / "oct-research"
OUT = REPO / "docs" / "kg" / "concepts.md"
SHA_RE = re.compile(r"\b([0-9a-f]{40})\b")

# Concept (lower-case term) -> (WeldScope component, how). Anything not listed is
# clinical OCT or a survey label: real corpus content, but not implemented here,
# and the table says so instead of inventing a mapping.
COMPONENTS = {
    "optical coherence tomography": ("`crates/core`", "SD-OCT chain: BG-sub -> k-resample -> Hann -> realfft -> log"),
    "spectral domain": ("`crates/core`", "spectral-domain (Fourier-domain) processing model"),
    "low-coherence interferometry": ("`crates/sim`", "spectrum = IFFT of a designed reflectivity"),
    "depth resolution": ("`config/presets/*.json`", "`physics.axial_resolution_um` / `depth_bin_um`"),
    "denoising": ("`crates/core`", "background subtraction + percentile filtering before the peak search"),
    "image reconstruction": ("`crates/core`", "A-scan reconstruction only (no B-scan/C-scan rendering)"),
    "process monitoring": ("`crates/weldscope`", "orchestrates the in-process chain: offline / run / kill"),
    "quality assurance": ("`crates/report`", "immutable per-seam quality record + verdict"),
    "closed loop": ("`crates/pipeline`", "depth controller (P) fed by the OCT depth trace; see `config/sources.json`"),
    "keyhole": ("`crates/sim`", "keyhole dynamics that generate the depth trace"),
    "keyhole depth": ("`crates/core` + `crates/features`", "depth extraction -> mean/std/min/max, `pene_ratio`"),
    "capillary": ("`crates/sim`", "synonym of keyhole in the corpus; same simulator state"),
    "capillary depth": ("`crates/core`", "same extractor as keyhole depth"),
    "weld depth": ("`crates/core`", "depth trace per A-scan"),
    "welding depth": ("`crates/core`", "depth trace per A-scan (corpus synonym)"),
    "penetration depth": ("`crates/features`", "`pene_ratio` against the joint depth; `incomplete penetration` defect class"),
    "deep penetration welding": ("`crates/sim`", "deep-penetration (keyhole) regime of the keyhole model"),
    "laser beam welding": ("`crates/sim`", "process regime the simulator reproduces"),
    "remote laser welding": ("`config/presets/scenarios/*.json`", "battery-tab and busbar scenarios"),
    "laser transmission welding": ("—", "polymer/glass variant; out of scope, roadmap"),
    "melt pool": ("`crates/features`", "melt-pool fluctuation features (spatter_rate, humping_index)"),
    "seam tracking": ("`crates/detect`", "pre-weld geometry check (step/gap/tilt/focus) is the implemented part"),
    "inline coherent imaging": ("`crates/io` + `crates/pipeline`", "high-rate acquisition variant behind the `acq` frame producer"),
    "adjustable ring mode": ("`config/sources.json`", "core/ring power entries of the Al-Cu joint (`joint.alcu.*`)"),
    "battery tab": ("`config/presets/scenarios/battery-tab.json`", "Al-foil / Ni-plated-Cu lap joint scenario"),
    "copper": ("`crates/sim` + `config/joints`", "material-dependent signal behaviour"),
    "aluminum": ("`crates/sim` + `config/joints`", "material-dependent signal behaviour"),
    "galvanized steel": ("—", "third material of the corpus; not implemented, roadmap"),
    "porosity": ("`crates/features`", "`pore_count`; sidewall-collapse mechanism"),
    "spatter": ("`crates/features`", "`spatter_rate` spike detector"),
    "classification": ("`crates/ai`", "softmax verdict from depth-trace features"),
    "machine learning": ("`crates/ai`", "trained linear model, JSON weights"),
    "neural network": ("`crates/ai`", "linear baseline only; deeper models are roadmap"),
    "deep learning": ("`crates/ai`", "roadmap: the corpus is DL-heavy, WeldScope ships a linear baseline"),
    "explainable ai": ("`crates/ai`", "feature weights stay readable in `config/` JSON"),
    "data leakage": ("`crates/ai` + `harness/`", "train/test discipline and golden regression tests"),
    "dataset": ("`harness/`", "synthetic data only — the corpus publishes no recordings"),
    "benchmark": ("`harness/`", "golden + latency + soak benchmarks on synthetic data"),
    "surveys & übersichtsarbeiten": ("`docs/literature.md`", "survey layer of the corpus; bibliography"),
    "klinische & technische anwendungen": ("`docs/literature.md`", "application layer; only the welding subset is used"),
    "methoden & technikvarianten": ("`crates/core` + `config/presets/`", "technique variants fix the processing model"),
    "evaluation, datensätze & benchmarks": ("`harness/` + `docs/kg/`", "evaluation layer; WeldScope evaluates on synthetic data"),
}

# Clinical / methodological concepts that are in the corpus but have no WeldScope
# implementation. Listed so the table never implies otherwise.
OUT_OF_SCOPE = {
    "retinal", "retina", "coronary", "angiography", "glaucoma", "skin", "oct angiography",
    "polarization-sensitive", "diabetic retinopathy", "age-related macular degeneration",
    "optic nerve", "intravascular", "fibrous cap", "segmentation", "swept source",
    "foundation model", "diffusion",
}

GAPS = [
    ("No weld recipes.",
     "The corpus reports what was welded (Al 1050 450 um on Ni-plated Cu 300 um, "
     "0.2 mm Cu foil on 2 mm Al 1050, battery tabs and busbars) but no parameter set "
     "that prescribes a weld. Nothing in it is a recipe, and WeldScope does not turn "
     "the reported windows into one."),
    ("No raw OCT recordings.",
     "No A-scan, B-scan, spectrum or depth trace is published with these papers; the "
     "groups keep their in-process data in-house. WeldScope therefore simulates: its "
     "spectra come from `crates/sim`, and the synthetic-data disclaimer in `README.md` "
     "stands."),
    ("No penetration-depth physics law.",
     "The corpus contains measurements and correlations, not a validated closed-form "
     "law d(P, v). Any d ~ P^a * v^b the model uses is a labelled assumption in "
     "`config/sources.json`, not a result of this corpus."),
    ("No published d_ss(P,v) map.",
     "There is no steady-state depth map over power and speed anywhere in the 60 "
     "papers — only points and windows (e.g. 800 W core -> 0.68 +- 0.03 mm at "
     "175 mm/s). The model interpolates between sourced points and says so."),
    ("No thermal time constant, no cell-death kinetics.",
     "The corpus is silent on the thermal tau of the melt pool and on the "
     "temperature history that kills a cell; those constants are labelled assumptions."),
    ("No keyhole-growth-speed measurement.",
     "The 1.5-15 m/s growth band is not independently corroborated inside the corpus; "
     "it is carried as a labelled assumption next to the quarter-power scaling."),
]


def load_snapshot():
    papers = json.loads((SNAP / "papers.json").read_text(encoding="utf-8"))
    concepts = json.loads((SNAP / "concepts.json").read_text(encoding="utf-8"))["concepts"]
    graph = json.loads((SNAP / "concept_graph.json").read_text(encoding="utf-8"))
    return papers, concepts, graph


def short_cites(papers):
    """title -> 'Surname YYYY' (and the DOI or arXiv id of the paper)."""
    out = {}
    for p in papers:
        authors = p.get("authors") or []
        surname = authors[0].split()[-1] if authors else "Anon"
        year = (p.get("date") or "")[:4] or "n.d."
        out[p["title"]] = f"{surname} {year}"
    return out


def concept_papers(graph):
    """concept term -> [paper titles], from the bipartite paper-concept edges."""
    nodes = {n["id"]: n for n in graph["nodes"]}
    out = {}
    for e in graph["edges"]:
        a, b = nodes[e["source"]], nodes[e["target"]]
        if a["kind"] == "paper" and b["kind"] != "paper":
            out.setdefault(b["term"], []).append(a["term"])
        elif b["kind"] == "paper" and a["kind"] != "paper":
            out.setdefault(a["term"], []).append(b["term"])
    for titles in out.values():
        titles.sort()
    return out


def doi_of(url):
    return url.lower().replace("https://doi.org/", "").rstrip(".,;)")


def render():
    papers, concepts, graph = load_snapshot()
    snap_md = (SNAP / "SNAPSHOT.md").read_text(encoding="utf-8")
    m = SHA_RE.search(snap_md)
    sha = m.group(1) if m else "unknown"
    cites = short_cites(papers)
    by_concept = concept_papers(graph)
    stats = graph.get("stats", {})
    welding = [p for p in papers
               if "weld" in (p.get("title", "") + p.get("abstract", "")).lower()]

    L = []
    L += [
        "# Concept graph: `oct-research` corpus -> WeldScope components",
        "",
        "Generated by `python scripts/kg/extract.py` from the embedded corpus snapshot",
        f"in `docs/oct-research/` (`oct-research` at `{sha}`, MIT License).",
        "Do not edit this file: edit the script and regenerate.",
        "",
        "> **Model-level only.** Not a weld recipe, not silicon, not real sensor data.",
        "> The corpus grounds *concepts and orders of magnitude*; every constant the",
        "> end-to-end model uses lives in `config/sources.json` with its source or its",
        "> labelled assumption, and nothing here implies a predicted weld penetration.",
        "",
        "## 1. What the snapshot holds",
        "",
        f"- {len(papers)} curated papers, {len(concepts)} concepts, "
        f"{stats.get('edges', len(graph['edges']))} co-occurrence edges "
        f"({stats.get('paper_concept_edges', '?')} paper-concept, "
        f"{stats.get('concept_edges', '?')} concept-concept).",
        f"- {len(welding)} of the {len(papers)} papers are welding papers ('weld' in "
        "title/abstract, all filed under `application/other`); the rest is clinical and "
        "methodological OCT, kept because it is where the depth-extraction and "
        "denoising methods come from.",
        "- The graph is a co-occurrence graph over paper text, not an ontology: an edge "
        "means two terms appear in the same paper, nothing more.",
        "",
        "## 2. Concept -> papers -> WeldScope component",
        "",
        "Sorted by document frequency. `Papers` counts the corpus documents that carry "
        "the concept; the cite list is truncated to five. `—` means: real corpus "
        "content, no WeldScope implementation (roadmap or out of scope).",
        "",
        "| Concept | Kind | Papers | Corpus papers | WeldScope component | How |",
        "|---|---|---:|---|---|---|",
    ]
    for c in concepts:
        term = c["term"]
        titles = by_concept.get(term, [])
        shown = [cites.get(t, t[:40]) for t in titles[:5]]
        if len(titles) > 5:
            shown.append(f"+{len(titles) - 5} more")
        comp, how = COMPONENTS.get(term.lower(), ("—", "out of scope: clinical OCT"))
        L.append("| {} | {} | {} | {} | {} | {} |".format(
            term.replace("|", "\\|"), c.get("kind", "curated"), c.get("df", len(titles)),
            ", ".join(shown) if shown else "—", comp, how))
    L += [
        "",
        "## 3. The concepts that carry the model",
        "",
        "- **Keyhole / capillary / keyhole depth / weld depth / penetration depth** — "
        "one physical object under five corpus terms. WeldScope simulates the keyhole "
        "(`crates/sim`), extracts its depth (`crates/core`) and turns the trace into "
        "features and a penetration ratio (`crates/features`). The corpus adds the "
        "measurement physics: the OCT beam must sit at the bottom of the keyhole, its "
        "feasible window is below 20 um, and keyhole mapping halves the depth error "
        "(0.22 mm -> 0.11 mm, Sokolov 2020, doi:10.2351/7.0000336).",
        "- **Closed loop** — the corpus documents closed-loop penetration-depth control "
        "as the goal (Sokolov 2020, doi:10.2351/7.0000086) and inline coherent imaging "
        "with microsecond captures as the fast path (Webster 2014, "
        "doi:10.1364/ol.39.006217). WeldScope's `crates/pipeline` closes the loop on the "
        "simulated depth trace; the loop constants are in `config/sources.json`.",
        "- **Battery tab / remote laser welding / adjustable ring mode** — the joint the "
        "scenarios model (`config/presets/scenarios/battery-tab.json`): Al 1050 foil "
        "450 um on Ni-plated Cu 300 um, ARM laser, TwinTec surface + keyhole beams.",
        "- **Melt pool / spatter / porosity** — defect mechanisms the feature crate "
        "implements (`spatter_rate`, `humping_index`, `pore_count`), grounded in the "
        "copper melt-pool-fluctuation work and in the synchrotron validation of ICI.",
        "- **Seam tracking / quality assurance / process monitoring** — the corpus uses "
        "OCT ahead of the process zone for seam tracking; WeldScope implements the "
        "pre-weld geometry check (`crates/detect`) and the per-seam record "
        "(`crates/report`).",
        "",
        "## 4. What the corpus does not contain",
        "",
        "These gaps are the reason `config/sources.json` distinguishes `sourced`, "
        "`derived` and `assumption`: the corpus cannot close them, and WeldScope does not "
        "pretend otherwise.",
        "",
    ]
    for head, body in GAPS:
        L.append(f"- **{head}** {body}")
    L += [
        "",
        "## 5. Corpus papers cited above",
        "",
        "Short cite -> title -> identifier, as recorded in the snapshot. Identifiers are "
        "reproduced verbatim from `docs/oct-research/papers.json` (DOIs and arXiv ids); "
        "every DOI WeldScope cites in its docs appears in this list, which is what the "
        "OCT-KG gate checks.",
        "",
        "| Cite | Title | Venue / year | Identifier |",
        "|---|---|---|---|",
    ]
    for p in sorted(papers, key=lambda x: (cites.get(x["title"], ""), x["title"])):
        ident = doi_of(p.get("url", "")) or "—"
        venue = (p.get("venue") or "").replace("|", "\\|") or "—"
        title = p["title"].replace("|", "\\|")
        L.append(f"| {cites.get(p['title'], 'Anon')} | {title} | {venue} {p.get('date', '')[:4]} | {ident} |")
    L += [
        "",
        "## 6. Regeneration",
        "",
        "```sh",
        "python scripts/kg/snapshot.py    # refresh the corpus snapshot (offline)",
        "python scripts/kg/extract.py      # rewrite this file from the snapshot",
        "python scripts/kg/extract.py --check   # exit 1 when this file is stale",
        "```",
        "",
    ]
    return "\n".join(L)


def main():
    parser = argparse.ArgumentParser(description="extract docs/kg/concepts.md from the corpus snapshot")
    parser.add_argument("--check", action="store_true",
                        help="exit 1 when docs/kg/concepts.md is missing or stale, write nothing")
    args = parser.parse_args()
    text = render()
    if args.check:
        if not OUT.is_file():
            print("STALE: docs/kg/concepts.md missing — run python scripts/kg/extract.py")
            return 1
        current = OUT.read_text(encoding="utf-8")
        if current != text:
            print("STALE: docs/kg/concepts.md differs from the snapshot — run python scripts/kg/extract.py")
            return 1
        print(f"KG OK: docs/kg/concepts.md matches docs/oct-research/ ({len(text.splitlines())} lines)")
        return 0
    OUT.parent.mkdir(parents=True, exist_ok=True)
    OUT.write_text(text, encoding="utf-8", newline="\n")
    print(f"kg: wrote {OUT.relative_to(REPO)} ({len(text.splitlines())} lines)")
    return 0


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    sys.exit(main())
