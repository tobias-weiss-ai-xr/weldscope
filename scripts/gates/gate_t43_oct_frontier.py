"""Gate OCT-FRONTIER: 2025-2026 OCT + general welding papers are in the snapshot and docs."""
from _common import *

need(exists("docs/frontier-welding.md"), "docs/frontier-welding.md missing")
doc = read("docs/frontier-welding.md").lower()
lit = read("docs/literature.md").lower()
papers = load("docs/oct-research/papers.json")
corpus = {p.get("url", "").lower().replace("https://doi.org/", "").rstrip(".,;)") for p in papers}

expected = [
    # OCT / in-process depth
    "10.1016/j.jajp.2026.100396",
    "10.1016/j.procir.2026.07.100",
    "10.1016/j.jajp.2026.100385",
    "10.1016/j.optlastec.2026.116093",
    "10.1016/j.optlastec.2026.116583",
    "10.1364/oe.618704",
    "10.1117/12.3079846",
    "10.1117/12.3079832",
    "10.1117/12.3079617",
    "10.3788/col202523.031201",
    "10.3788/IRLA20250589",
    "10.3788/cjl251418",
    # general cutting-edge welding
    "10.1016/j.optlastec.2026.116735",
    "10.1016/j.optlastec.2025.113441",
    "10.2351/7.0002164",
    "10.1016/j.jajp.2026.100426",
    "10.1016/j.jmatprotec.2026.119292",
    "10.2351/7.0002060",
    "10.1016/j.jmatprotec.2026.119558",
    "10.1007/s40194-026-02443-w",
    "10.3390/s26061825",
    "10.1016/j.optlastec.2025.114545",
]

# DOIs are case-insensitive (DOI Handbook), and the corpus set above is
# lowercased while the expected list keeps the registered spelling
# (`10.3788/IRLA20250589` vs `10.3788/irla20250589` in papers.json), so the
# membership test compares the lowercased form on both sides.
for d in expected:
    need(d.lower() in corpus, f"snapshot corpus missing DOI {d}")
    need(d.lower() in doc, f"frontier doc missing DOI {d}")
    need(d.lower() in lit, f"literature missing DOI {d}")

need("2025" in doc and "2026" in doc, "frontier doc must label 2025-2026")
need("trumpf" in doc, "frontier doc must mention TRUMPF")
need("adaptive maximum intensity projection" in doc, "frontier doc must mention adaptive MIP")
need("temperature-dependent absorptivity" in doc and "laser.absorptivity_temp_coeff_1_k" in doc, "frontier doc must name the adopted temperature-dependent absorptivity term")
need("autonomous calibration" in doc, "frontier doc must mention autonomous lag calibration")
need("general welding" in doc or "cutting-edge welding" in doc, "frontier doc must cover general welding")
need("not a measurement" in doc or "not measured" in doc, "frontier doc must keep the non-measurement disclaimer")
print("GATE PASS: OCT-FRONTIER")
