"""Gate MULTIPHYSICS-SITE: the Pages simulation map explains the physical chain."""
from _common import *

page = read("web/simulation.html").lower()
for term in ("thermal", "melt", "phase", "keyhole", "melt film", "physical", "multiphysics"):
    need(term in page, f"simulation page must discuss '{term}'")
need("not validated" in page or "not a validated" in page,
     "simulation page must say the physical model is not validated")
need("not to scale" in page, "simulation page must keep the not-to-scale note")

for rel in ("web/index.html", "web/e2e-weld.html", "web/report/index.html"):
    need("simulation.html" in read(rel).lower(), f"{rel} must link to simulation.html")

print("GATE PASS: MULTIPHYSICS-SITE")
