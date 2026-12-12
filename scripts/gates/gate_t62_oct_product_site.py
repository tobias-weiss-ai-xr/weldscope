"""Gate OCT-PRODUCT-SITE: publish the design sweep with its model caveats."""
from _common import *

DOC = "docs/oct-product-design.md"
HTML = "web/simulation.html"
SPEC = "web/e2e/simulation.spec.js"

need(exists(DOC), f"{DOC} missing")
need(exists(HTML), f"{HTML} missing")
need(exists(SPEC), f"{SPEC} missing")

html = " ".join(read(HTML).lower().split())
for term in ("oct-product", "design sweep", "not calibrated", "synthetic",
             "no predicted weld penetration", "sensor-class"):
    need(term in html, f"{HTML} must state '{term}'")

spec = " ".join(read(SPEC).lower().split())
need("oct-product" in spec, f"{SPEC} must test the oct-product box")
need("not calibrated" in spec or "not calibrated" in html, f"{SPEC}/{HTML} must keep the caveat")

print("GATE PASS: OCT-PRODUCT-SITE")
