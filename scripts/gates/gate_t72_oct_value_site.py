"""Gate OCT-VALUE-SITE: publish the software-only OCT value box."""
from _common import *

HTML = "web/simulation.html"
SPEC = "web/e2e/simulation.spec.js"
DOC = "docs/oct-software.md"

need(exists(HTML), f"{HTML} missing")
need(exists(SPEC), f"{SPEC} missing")
need(exists(DOC), f"{DOC} missing")

html = " ".join(read(HTML).lower().split())
for term in ("oct-value", "virtual oct", "decision", "synthetic", "not calibrated",
             "no hardware validation", "no predicted weld penetration"):
    need(term in html, f"{HTML} must state '{term}'")

spec = " ".join(read(SPEC).lower().split())
need("oct-value" in spec, f"{SPEC} must test the oct-value box")

print("GATE PASS: OCT-VALUE-SITE")
