"""Gate SIMULATION-MAP: a page that shows the whole model chain, linked from the site."""
from _common import *

need(exists("web/simulation.html"), "web/simulation.html missing")
page = read("web/simulation.html").lower()
for term in ("plant", "a-scan", "fft", "depth", "chain", "control", "actuator",
             "report", "not a weld recipe", "not to scale", "model-level",
             "synthetic"):
    need(term in page, f"simulation page must discuss '{term}'")
need("real time" in page, "simulation page must state it is not real time")
need("weld penetration" in page or "predicted penetration" in page,
     "simulation page must state no predicted penetration")

for rel in ("web/index.html", "web/e2e-weld.html", "web/report/index.html"):
    src = read(rel).lower()
    need("simulation.html" in src, f"{rel} must link to simulation.html")

print("GATE PASS: SIMULATION-MAP")
