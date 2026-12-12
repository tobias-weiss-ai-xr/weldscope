"""Gate MACHINE-SITE: publish the simulated machine error box with caveats."""
from _common import *

HTML = "web/simulation.html"
SPEC = "web/e2e/simulation.spec.js"
DOC = "docs/machine-error.md"

need(exists(HTML), f"{HTML} missing")
need(exists(SPEC), f"{SPEC} missing")
need(exists(DOC), f"{DOC} missing")

html = " ".join(read(HTML).lower().split())
for term in ("machine-error", "power drift", "tracking", "calibration",
             "not calibrated", "synthetic", "no predicted weld penetration"):
    need(term in html, f"{HTML} must state '{term}'")

spec = " ".join(read(SPEC).lower().split())
need("machine-error" in spec, f"{SPEC} must test the machine-error box")

print("GATE PASS: MACHINE-SITE")
