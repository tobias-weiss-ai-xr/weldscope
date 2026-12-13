"""Gate STATION-DES: discrete-event production station model."""
from _common import *

DOC = "docs/station-des.md"
EX = "crates/pipeline/examples/station_des.rs"

need(exists(DOC), f"{DOC} missing")
need(exists(EX), f"{EX} missing")

doc = " ".join(read(DOC).lower().split())
for term in ("discrete-event", "arrival", "queue", "buffer", "scrap", "rework",
             "throughput", "inspection sensitivity", "pass/rework", "published classifier",
             "not measured factory data", "not calibrated",
             "no predicted weld penetration"):
    need(term in doc, f"{DOC} must state '{term}'")

out = run(["cargo", "run", "-q", "-p", "pipeline", "--example", "station_des"], timeout=2400).stdout
for term in ("discrete-event", "arrival", "queue", "scrap", "rework", "throughput", "inspection sensitivity", "published classifier", "not calibrated"):
    need(term.lower() in out.lower(), f"output must contain '{term}'")

print("GATE PASS: STATION-DES")
