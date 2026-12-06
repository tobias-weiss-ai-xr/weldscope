"""Gate FRONTIER-SITE: the simulation page publishes the 2025-2026 frontier box."""
from _common import *

page = read("web/simulation.html").lower()
for term in ("2025", "2026", "frontier", "adaptive maximum intensity projection",
             "autonomous calibration", "seam localization", "trumpf", "not a measurement"):
    need(term in page, f"simulation page must mention '{term}'")
need("docs/frontier-welding.md" in read("web/simulation.html"), "site must link frontier doc")
print("GATE PASS: FRONTIER-SITE")
