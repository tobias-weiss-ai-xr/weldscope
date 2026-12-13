"""Gate STATION-NEXT-SITE: publish station DES, OCT error propagation and reference ingest."""
from _common import *

HTML = "web/simulation.html"
SPEC = "web/e2e/simulation.spec.js"

need(exists(HTML), f"{HTML} missing")
need(exists(SPEC), f"{SPEC} missing")

html = " ".join(read(HTML).lower().split())
for term in ("station-next", "discrete-event", "queue", "scrap", "rework",
             "oct error propagation", "reference ingest", "synthetic",
             "not calibrated", "no hardware validation", "no predicted weld penetration"):
    need(term in html, f"{HTML} must state '{term}'")

spec = " ".join(read(SPEC).lower().split())
need("station-next" in spec, f"{SPEC} must test the station-next box")

print("GATE PASS: STATION-NEXT-SITE")
