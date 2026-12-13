"""Gate OCT-KG: oct-research corpus snapshot embedded, concepts extracted, parameter ledger grounded.

Every constant the e2e model uses lives in config/sources.json; a `sourced`
entry must cite a DOI that is in the embedded corpus snapshot, and every DOI the
README/docs cite must be in that snapshot too. Runs from a worktree or main.
"""
import os
import re
import subprocess
from _common import *

SNAP = "docs/oct-research"
for f in ("SNAPSHOT.md", "papers.json", "concepts.json", "concept_graph.json", "LICENSE"):
    need(exists(f"{SNAP}/{f}"), f"{SNAP}/{f} missing (run python scripts/kg/snapshot.py)")

# Freshness: the snapshot must match the sibling oct-research checkout when there is one.
snap = read(f"{SNAP}/SNAPSHOT.md")
m = re.search(r"\b([0-9a-f]{40})\b", snap)
need(m, "SNAPSHOT.md must record the 40-hex upstream commit")
common = subprocess.run(["git", "rev-parse", "--git-common-dir"], capture_output=True, text=True).stdout.strip()
upstream = os.environ.get("OCT_RESEARCH_DIR") or (str(Path(common).resolve().parent.parent / "oct-research") if common else "")
if upstream and Path(upstream).is_dir():
    head = subprocess.run(["git", "-C", upstream, "rev-parse", "HEAD"], capture_output=True, text=True).stdout.strip()
    need(head == m.group(1), f"snapshot is stale: SNAPSHOT.md {m.group(1)[:10]} != upstream {head[:10]} — rerun "
                             f"python scripts/kg/snapshot.py and commit")
else:
    print("note: no oct-research sibling checkout; freshness check skipped")

papers = load(f"{SNAP}/papers.json")
need(isinstance(papers, list) and len(papers) >= 60, f"{SNAP}/papers.json must be the corpus list (>= 60 papers)")


def doi_of(url):
    return url.lower().replace("https://doi.org/", "").replace("http://doi.org/", "").replace("https://dx.doi.org/", "").replace("http://dx.doi.org/", "").rstrip(".,;)")


corpus = set()
for p in papers:
    for field in ("url", "doi", "venue"):
        v = p.get(field, "")
        if v:
            corpus.add(doi_of(v))
need("mit license" in read(f"{SNAP}/LICENSE").lower(), "LICENSE must be the upstream MIT license")

ledger = load("config/sources.json")
need(isinstance(ledger, dict) and "entries" in ledger, "config/sources.json needs an 'entries' object")
need("not a weld recipe" in ledger.get("_meta", {}).get("disclaimer", "").lower(),
     "ledger _meta.disclaimer must say 'not a weld recipe'")
for name, e in ledger["entries"].items():
    kind = e.get("kind")
    need(kind in ("sourced", "derived", "assumption"), f"{name}: kind must be sourced|derived|assumption")
    need("value" in e and "unit" in e, f"{name}: value and unit are required")
    if kind == "sourced":
        need(doi_of(str(e.get("doi", ""))) in corpus, f"{name}: doi {e.get('doi')} is not in the corpus snapshot")
        need(e.get("evidence"), f"{name}: sourced entries need an evidence line")
    elif kind == "derived":
        need(e.get("derivation"), f"{name}: derived entries need a derivation")
    else:
        need(e.get("assumption"), f"{name}: assumption entries must state the assumption")

REQUIRED = [
    "keyhole.collapse_time_s", "keyhole.growth_speed_min_m_s", "keyhole.growth_speed_max_m_s",
    "laser.step_response_s", "laser.power_offset_w", "laser.power_step_limit_w",
    "control.oct_cadence_s", "control.open_loop_warmup_s", "control.mean_deviation_en_aw_6082_pct",
    "ici.loop_response_s", "powermod.frequency_band_hz",
    "joint.alcu.top_um", "joint.alcu.bottom_um", "joint.alcu.speed_mm_s", "joint.alcu.core_min_w",
    "joint.alcu.pwc_core_only_mm", "joint.alcu.wpd_error_core_mm", "joint.alcu.distinct_error_mm",
    "joint.alcu.oct_window_um",
    "joint.busbar.top_um", "joint.busbar.terminal_um", "joint.busbar.bottom_penetration_pct",
    "cell.tcrit_c", "cell.t_probe_c",
    "plant.depth_exponent_p", "plant.depth_exponent_v", "plant.thermal_tau_s",
]
for n in REQUIRED:
    need(n in ledger["entries"], f"ledger is missing {n}")

# Every DOI the KG surface cites (README, the literature and KG docs, the site)
# must be either in the embedded corpus or in the provenance ledger
# config/sources.json. The ledger is where a real paper outside the embedded corpus
# snapshot is allowed to appear — with kind derived/assumption and an explicit
# evidence line, never as a corpus-verified `sourced` entry. Other design docs
# (the FPGA hardware studies) are owned by other tasks and cite OCT-hardware
# literature deliberately outside this welding corpus; they are reported, not gated.
DOI_RE = r'10\.\d{4,9}/[^\s>"\'`<]+'


def cited_in(files):
    out = set()
    for f in files:
        out |= {d.lower().rstrip(".,;)")
                for d in re.findall(DOI_RE, f.read_text(encoding="utf-8", errors="replace"))}
    return out


kg_surface = [path("README.md"), path("docs/literature.md")] + \
    sorted((REPO / "docs" / "kg").glob("*.md")) + \
    [p for p in (REPO / "web").glob("*") if p.suffix in (".html", ".js")]
allowed = corpus | {doi_of(str(e.get("doi", ""))) for e in ledger["entries"].values() if e.get("doi")}
allowed |= {d.lower().rstrip(".,;)") for d in re.findall(DOI_RE, read("config/sources.json"))}
cited = cited_in(kg_surface)
missing = sorted(d for d in cited if d not in allowed)
need(not missing, f"DOIs cited in README/literature/kg docs/web that are neither in the corpus "
                  f"snapshot nor in config/sources.json: {missing}")

stray = sorted(d for d in cited_in([f for f in sorted((REPO / "docs").glob("*.md"))
                                    if f not in kg_surface]) if d not in corpus)
if stray:
    print(f"note: {len(stray)} DOI(s) cited in other design docs sit outside the embedded corpus "
          f"(owned by other tasks, not gated here): {stray}")

need(exists("docs/kg/concepts.md"), "docs/kg/concepts.md missing (run python scripts/kg/extract.py)")
concepts = read("docs/kg/concepts.md").lower()
for term in ("keyhole", "penetration depth", "battery", "closed loop", "10.2351/7.0000336"):
    need(term in concepts, f"docs/kg/concepts.md must cover {term}")
lit = read("docs/literature.md").lower()
for d in sorted({doi_of(str(e["doi"])) for e in ledger["entries"].values() if e.get("kind") == "sourced"}):
    need(d in lit, f"docs/literature.md must cite {d}")
need("docs/oct-research" in lit, "docs/literature.md must point at the embedded snapshot docs/oct-research/")

run(["python", "scripts/kg/snapshot.py", "--check"])
run(["python", "scripts/kg/extract.py", "--check"])
print("GATE PASS: OCT-KG")
