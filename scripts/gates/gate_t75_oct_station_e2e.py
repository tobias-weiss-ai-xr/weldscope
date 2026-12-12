"""Gate OCT-STATION-E2E: surrogate weld + OCT + chain + controller."""
from _common import *

DOC = "docs/oct-station-e2e.md"
EX = "crates/pipeline/examples/oct_station_e2e.rs"

need(exists(DOC), f"{DOC} missing")
need(exists(EX), f"{EX} missing")

doc = " ".join(read(DOC).lower().split())
for term in ("surrogate", "virtual oct", "software-in-the-loop", "chain", "controller",
             "not calibrated", "no hardware validation", "no predicted weld penetration"):
    need(term in doc, f"{DOC} must state '{term}'")

out = run(["cargo", "run", "-q", "-p", "pipeline", "--example", "oct_station_e2e"], timeout=2400).stdout
for term in ("surrogate", "virtual oct", "software-in-the-loop", "not calibrated", "no predicted weld penetration"):
    need(term.lower() in out.lower(), f"output must contain '{term}'")

print("GATE PASS: OCT-STATION-E2E")
