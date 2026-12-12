"""Gate STATION-SITE: publish the full-weld OCT production station box."""
from _common import *

HTML = "web/simulation.html"
SPEC = "web/e2e/simulation.spec.js"

need(exists(HTML), f"{HTML} missing")
need(exists(SPEC), f"{SPEC} missing")

html = " ".join(read(HTML).lower().split())
for term in ("full-weld-oct-station", "surrogate", "virtual oct", "production",
             "synthetic", "not calibrated", "no hardware validation",
             "no full cfd run", "no predicted weld penetration"):
    need(term in html, f"{HTML} must state '{term}'")

spec = " ".join(read(SPEC).lower().split())
need("full-weld-oct-station" in spec, f"{SPEC} must test the station box")

print("GATE PASS: STATION-SITE")
