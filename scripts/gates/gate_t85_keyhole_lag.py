"""Gate KEYHOLE-LAG: lag and fluctuation physics grounded in oct-research."""
from _common import *

DOC = "docs/keyhole-lag-fluctuation.md"
EX = "crates/pipeline/examples/keyhole_lag_fluctuation.rs"

need(exists(DOC), f"{DOC} missing")
need(exists(EX), f"{EX} missing")

doc = " ".join(read(DOC).lower().split())
for term in ("keyhole lag", "fluctuation", "published", "not calibrated",
             "no hardware validation", "no predicted weld penetration"):
    need(term in doc, f"{DOC} must state '{term}'")

out = run(["cargo", "run", "-q", "-p", "pipeline", "--example", "keyhole_lag_fluctuation"], timeout=2400).stdout
for term in ("keyhole lag", "fluctuation", "17.5", "80", "not calibrated",
             "no predicted weld penetration"):
    need(term.lower() in out.lower(), f"output must contain '{term}'")

print("GATE PASS: KEYHOLE-LAG")
