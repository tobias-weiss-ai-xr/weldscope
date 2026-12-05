"""Gate MULTIPHYSICS2D-SITE: the Pages simulation map explains the 2-D chain."""
from _common import *

page = read("web/simulation.html").lower()
for term in ("2-d", "axisymmetric", "recoil", "marangoni", "plume", "keyhole radius",
             "melt pool width", "temperature-dependent", "not validated"):
    need(term in page, f"simulation page must discuss '{term}'")

for rel in ("web/index.html", "web/e2e-weld.html", "web/report/index.html"):
    need("simulation.html" in read(rel).lower(), f"{rel} must link to simulation.html")

print("GATE PASS: MULTIPHYSICS2D-SITE")
