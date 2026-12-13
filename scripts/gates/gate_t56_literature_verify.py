"""Gate LITERATURE-VERIFY: the named entries are checked against the snapshot, not invented.

Named papers: Sokolov, Franciosa et al. 2020 (two DOIs), Brezan et al. 2023 and
Dib & Demir 2026 (two DOIs). A snapshot record carries title, authors, date,
category, subcategory, venue, url and abstract - no volume, no issue, no page
range, no full text - so "verified" can only ever mean "the abstract prints it".
This gate refuses to let the ledger claim more than that:

1. the named DOIs resolve inside docs/oct-research/papers.json and are cited in
   docs/literature.md (the two Dib DOIs in docs/frontier-welding.md as well);
2. no-invented-number rule - a `sourced` entry may only carry a number its
   abstract prints, and its evidence must quote that abstract verbatim;
3. label rule - a figure no abstract prints stays `assumption` (or `derived` over
   labelled inputs) and its text must say that the snapshot does not confirm it;
4. the values themselves are pinned, so a label change can never smuggle a new
   model constant in (nothing moves without a source);
5. volume and page numbers are context: a record has no such field, the docs say
   so, and a citation of one must call it Crossref/OpenAlex metadata.
"""
import re
from _common import *

LEDGER = "config/sources.json"
LIT = "docs/literature.md"
FRONTIER = "docs/frontier-welding.md"
CORPUS = "docs/oct-research/papers.json"

NAMED = {
    "10.2351/7.0000336": "Sokolov, Franciosa et al. 2020, battery-tab OCT",
    "10.2351/7.0000086": "Sokolov, Franciosa, Al Botros & Ceglarek 2020, keyhole mapping",
    "10.2351/7.0000803": "Brezan, Franciosa, Jezersek & Ceglarek 2023, OCT + photodiodes",
    "10.1016/j.jajp.2026.100396": "Dib & Demir 2026, depth-monitoring protocol",
    "10.1016/j.procir.2026.07.100": "Dib, Maggioni, Colombo & Demir 2026, autonomous lag calibration",
}
# The two Dib DOIs are also rows of the frontier page.
FRONTIER_DOIS = {"10.1016/j.jajp.2026.100396", "10.1016/j.procir.2026.07.100"}

# A snapshot record has these fields and no others: nothing bibliographic beyond
# the venue name, and no full text.
RECORD_FIELDS = {"title", "authors", "date", "category", "subcategory", "venue", "url", "abstract"}

# Ledger entries whose figure the snapshot abstract of that DOI prints: `sourced`.
CONFIRMED = {
    "joint.alcu.top_um": ("10.2351/7.0000336", 450.0),
    "joint.alcu.bottom_um": ("10.2351/7.0000336", 300.0),
    "joint.alcu.wpd_error_core_mm": ("10.2351/7.0000336", 0.22),
    "joint.alcu.wpd_error_ring_mm": ("10.2351/7.0000336", 0.11),
    "joint.alcu.oct_window_um": ("10.2351/7.0000336", 20.0),
    "joint.cual.top_um": ("10.2351/7.0000803", 200.0),
    "joint.cual.bottom_um": ("10.2351/7.0000803", 2000.0),
    "sensor.acquisition_hz": ("10.2351/7.0000803", 40000.0),
    "sensor.oct_spot_um": ("10.1016/j.jajp.2026.100396", 34.0),
    "oct.fusion_accuracy_pct": ("10.2351/7.0000803", 87.0),
    "oct.weld_speed_max_mm_s": ("10.1016/j.jajp.2026.100396", 800.0),
}

# Figures the ledger carries from these papers that no abstract prints. They keep
# their DOI and their value, and they must never be promoted back to `sourced`
# without a source that actually prints them.
UNCONFIRMED = {
    "joint.alcu.speed_mm_s": ("10.2351/7.0000336", 175.0),
    "joint.alcu.core_min_w": ("10.2351/7.0000336", 650.0),
    "joint.alcu.ring_w": ("10.2351/7.0000336", 900.0),
    "joint.alcu.pwc_core_only_mm": ("10.2351/7.0000336", 0.68),
    "joint.alcu.pwc_core_ring_mm": ("10.2351/7.0000336", 0.78),
    "joint.alcu.distinct_error_mm": ("10.2351/7.0000336", 0.15),
    "joint.alcu.modality_index_min": ("10.2351/7.0000336", 0.3),
    "joint.alcu.oct_window_across_um": ("10.2351/7.0000336", 10.0),
    "joint.alcu.twintec_path_um": ("10.2351/7.0000336", 150.0),
    "defocus.offset_um": ("10.2351/7.0000803", 20.0),
    "oct.lag_calibration_tolerance_um": ("10.1016/j.procir.2026.07.100", 15.0),
}
# `laser.power_step_limit_w` is arithmetic over two of the unconfirmed Sokolov
# figures, so it may stay `derived` - but only while it says its inputs are
# labelled assumptions.
DERIVED_OVER_ASSUMPTIONS = {"laser.power_step_limit_w": ("10.2351/7.0000336", 150.0)}

# Unit-aware spellings a paper may use for the same quantity. A dimensionless or
# as-printed value (`1`, `%`) is never rescaled: rescaling 0.3 to 300 would let
# any "300 um" in an abstract "confirm" a modality index.
UNIT_FORMS = {
    "um": [(1.0, r"um"), (1e-3, r"mm")],
    "mm": [(1.0, r"mm"), (1e3, r"um")],
    "mm/s": [(1.0, r"mm/s")],
    "w": [(1.0, r"w\b")],
    "hz": [(1.0, r"hz\b"), (1e-3, r"khz"), (1e-6, r"mhz")],
    "s": [(1.0, r"s\b"), (1e3, r"ms\b"), (1e6, r"us\b")],
    "ms": [(1.0, r"ms\b"), (1e-3, r"s\b")],
    "%": [(1.0, r"%|percent")],
    "1": [(1.0, r"")],
}


def fold(text):
    """Case-fold, unify the two micro signs and collapse whitespace."""
    text = (text.replace("µ", "u").replace("μ", "u")
                .replace("’", "'").replace("‘", "'")
                .replace("–", "-").replace("—", "-"))
    return re.sub(r"\s+", " ", text).lower().strip()


def doi_of(url):
    return url.lower().replace("https://doi.org/", "").replace("http://doi.org/", "") \
        .replace("https://dx.doi.org/", "").replace("http://dx.doi.org/", "").rstrip(".,;)")


def spellings(x):
    """Every fair spelling of `x`: none may change its value."""
    out = set()
    for fmt in ("%.12g", "%.10g", "%.6g", "%.4g", "%.3f", "%.2f", "%.1f", "%.0f"):
        s = fmt % x
        try:
            y = float(s)
        except ValueError:
            continue
        if y != x and abs(y - x) > abs(x) * 1e-9 + 1e-15:
            continue
        if y == 0 and x != 0:
            continue
        out.add(s)
    return out


def printed(value, unit, abstract):
    """True when `abstract` prints `value` in `unit` or in a unit it names."""
    a = fold(abstract)
    forms = UNIT_FORMS.get(str(unit).strip().lower(), [(1.0, r"")])
    for scale, unit_re in forms:
        for text in spellings(float(value) * scale):
            pat = r"(?<![\d.,])" + re.escape(text) + r"(?![\d])"
            if unit_re:
                pat += r"\s*(?:" + unit_re + r")"
            if re.search(pat, a):
                return True
    return False


def quotes(text):
    """The verbatim fragments an evidence line puts in single quotes."""
    return [q for q in re.findall(r"'([^']{12,})'", text)]


def text_of(entry):
    return " ".join(str(entry.get(k, "")) for k in ("evidence", "derivation", "assumption", "note"))


# ---------------------------------------------------------------------------
# 1. the snapshot, its records, and the named DOIs
# ---------------------------------------------------------------------------
papers = load(CORPUS)
need(isinstance(papers, list) and papers, f"{CORPUS} must be the corpus list")
fields = set()
for p in papers:
    fields |= set(p)
need(fields <= RECORD_FIELDS,
     f"a snapshot record may only carry {sorted(RECORD_FIELDS)}, found extra {sorted(fields - RECORD_FIELDS)}")
need(not (fields & {"volume", "issue", "page", "pages"}), "the snapshot must carry no volume/issue/page field")

corpus = {doi_of(p.get("url", "")): p for p in papers}
lit = fold(read(LIT))
frontier = fold(read(FRONTIER))
for d, name in NAMED.items():
    need(d in corpus, f"snapshot corpus missing the named DOI {d} ({name})")
    rec = corpus[d]
    need(str(rec.get("abstract", "")).strip(),
         f"{d}: the snapshot abstract is empty, so nothing about {name} can be verified here")
    for f in ("title", "authors", "date", "venue"):
        need(rec.get(f), f"{d}: snapshot record lacks {f}")
    need(d in lit, f"{LIT} must cite {d}")
    if d in FRONTIER_DOIS:
        need(d in frontier, f"{FRONTIER} must cite {d}")

# The docs must say what the snapshot cannot confirm, in so many words.
for phrase in ("no volume, no issue, no page range and no full text",
               "verification of the named entries",
               "axial resolution",
               "gate_t56_literature_verify"):
    need(phrase in lit, f"{LIT} must state '{phrase}'")
for phrase in ("no volume", "no page range", "axial resolution", "verification of the two dib 2026 entries"):
    need(phrase in frontier, f"{FRONTIER} must state '{phrase}'")
need("no oct axial resolution" in lit,
     f"{LIT} must state that no named abstract states an OCT axial resolution")
need("states an oct axial resolution" in frontier,
     f"{FRONTIER} must state that no abstract on that page states an OCT axial resolution")

# ---------------------------------------------------------------------------
# 2-5. the ledger, entry by entry
# ---------------------------------------------------------------------------
ledger = load(LEDGER)
need(isinstance(ledger, dict) and "entries" in ledger, f"{LEDGER} needs an 'entries' object")
entries = ledger["entries"]
need("verification_2026" in ledger.get("_meta", {}),
     f"{LEDGER} must carry the _meta.verification_2026 note that states the recheck rules")

named_entries = {k: e for k, e in entries.items() if doi_of(str(e.get("doi", ""))) in NAMED}
need(named_entries, "the ledger carries no entry for the named papers")

for key, entry in named_entries.items():
    kind, value, unit = entry.get("kind"), float(entry["value"]), str(entry["unit"])
    doi = doi_of(str(entry.get("doi", "")))
    abstract = corpus[doi].get("abstract", "")
    text = text_of(entry)
    need(text.strip(), f"{key}: no provenance text")
    # Volume and pages are context, never a snapshot verification.
    if re.search(r"J\. Laser Appl\. (?:32|35)|CIRP 143", text):
        need("crossref" in text.lower(),
             f"{key}: quotes a volume/page the snapshot does not carry and must call it Crossref metadata")
    if kind == "sourced":
        need(doi in CONFIRMED.get(key, ("",))[0:1] or CONFIRMED.get(key, ("", None))[0] == doi,
             f"{key}: `sourced` but the snapshot abstract of {doi} does not print {value} {unit} - "
             f"keep it `assumption` (or `derived` over labelled inputs), never `sourced`")
        need(printed(value, unit, abstract),
             f"{key}: `sourced` but the abstract of {doi} prints no {value} {unit} - no invented numbers")
        verbatim = [q for q in quotes(text) if fold(q) in fold(abstract)]
        need(verbatim,
             f"{key}: a `sourced` entry must quote the snapshot abstract verbatim (in single quotes)")
    elif kind == "derived":
        need(key in DERIVED_OVER_ASSUMPTIONS,
             f"{key}: `derived` from a named paper is only allowed where the arithmetic is shown "
             f"over labelled inputs")
        need(entry.get("derivation"), f"{key}: derived entries need a derivation")
        need("`assumption`" in entry["derivation"],
             f"{key}: the derivation must say its inputs are labelled `assumption`")
    else:
        need(kind == "assumption", f"{key}: kind must be sourced|derived|assumption")
        need(re.search(r"not confirmed by the embedded snapshot|does not confirm|"
                       r"prints no |states no |carries no volume", text, re.I) is not None,
             f"{key}: `assumption` from a named paper must say that the snapshot does not confirm it")
    need(not printed(value, unit, abstract) or kind == "sourced",
         f"{key}: the abstract of {doi} does print {value} {unit}, so the entry is labelled too "
         f"pessimistically - recheck it")

# The label sets are pinned: nothing is promoted or demoted without a source.
for key, (doi, value) in CONFIRMED.items():
    need(key in entries, f"{LEDGER} is missing {key}")
    e = entries[key]
    need(e["kind"] == "sourced", f"{key}: printed by the abstract, so it must stay `sourced`")
    need(doi_of(str(e["doi"])) == doi, f"{key}: must cite {doi}")
    need(float(e["value"]) == value, f"{key}: value must stay {value} (no constant moves without a source)")
for key, (doi, value) in UNCONFIRMED.items():
    need(key in entries, f"{LEDGER} is missing {key}")
    e = entries[key]
    need(e["kind"] == "assumption",
         f"{key}: the snapshot abstract prints no {value}, so it must be `assumption`, not {e['kind']!r}")
    need(e.get("assumption"), f"{key}: assumption entries must state the assumption")
    need(doi_of(str(e["doi"])) == doi, f"{key}: must cite {doi}")
    need(float(e["value"]) == value, f"{key}: value must stay {value} (no constant moves without a source)")
    need(not printed(float(e["value"]), str(e["unit"]), corpus[doi].get("abstract", "")),
         f"{key}: the abstract of {doi} prints {e['value']} {e['unit']} after all - promote it to "
         f"`sourced` with a verbatim quote instead of leaving it `assumption`")
for key, (doi, value) in DERIVED_OVER_ASSUMPTIONS.items():
    need(key in entries, f"{LEDGER} is missing {key}")
    e = entries[key]
    need(e["kind"] == "derived", f"{key}: the arithmetic is shown, so it stays `derived`")
    need(float(e["value"]) == value, f"{key}: value must stay {value} (no constant moves without a source)")
    need(doi_of(str(e["doi"])) == doi, f"{key}: must cite {doi}")

sokolov_demoted = [k for k, (doi, _) in UNCONFIRMED.items() if doi == "10.2351/7.0000336"]
need(len(sokolov_demoted) == 9,
     f"nine Sokolov 2020 figures are unconfirmed (the docs say nine), found {len(sokolov_demoted)}")
need("nine" in lit and "nine" in fold(ledger["_meta"]["verification_2026"]),
     "the docs and the _meta note must state how many labels moved")

# No entry may claim a corpus verification it does not have, named paper or not:
# every `sourced` DOI resolves in the snapshot and prints its value.
for key, e in entries.items():
    if e.get("kind") != "sourced":
        continue
    doi = doi_of(str(e.get("doi", "")))
    need(doi in corpus, f"{key}: `sourced` but {doi} is not in the snapshot")
    need(e.get("evidence"), f"{key}: `sourced` entries need an evidence line")
    need(printed(float(e["value"]), str(e["unit"]), corpus[doi].get("abstract", "")),
         f"{key}: `sourced` but the abstract of {doi} prints no {e['value']} {e['unit']} - "
         f"no invented numbers")

print("GATE PASS: LITERATURE-VERIFY")
