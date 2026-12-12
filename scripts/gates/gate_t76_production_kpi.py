"""Gate PRODUCTION-KPI: model-level production station KPIs."""
from _common import *

DOC = "docs/production-station.md"
EX = "crates/pipeline/examples/production_station.rs"

need(exists(DOC), f"{DOC} missing")
need(exists(EX), f"{EX} missing")

doc = " ".join(read(DOC).lower().split())
for term in ("throughput", "scrap", "cycle time", "not measured factory data",
             "not calibrated", "no predicted weld penetration"):
    need(term in doc, f"{DOC} must state '{term}'")

out = run(["cargo", "run", "-q", "-p", "pipeline", "--example", "production_station"], timeout=2400).stdout
for term in ("throughput", "scrap", "cycle", "not calibrated", "no predicted weld penetration"):
    need(term.lower() in out.lower(), f"output must contain '{term}'")

print("GATE PASS: PRODUCTION-KPI")
