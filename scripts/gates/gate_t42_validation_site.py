"""Gate VALIDATION-SITE: the Pages simulation page reports the anchor gap honestly."""
from _common import *

page = read("web/simulation.html").lower()
for term in ("published anchor", "residual", "not calibrated", "validation", "0.68"):
    need(term in page, f"simulation page must discuss '{term}'")
need("synthetic" in page and "no predicted weld penetration" in page,
     "simulation page must keep synthetic/no-penetration text")

print("GATE PASS: VALIDATION-SITE")
