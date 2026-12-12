"""Gate CLASSIFIER-RELIABILITY: synthetic confidence audit, not calibration."""
from _common import *

DOC = "docs/classifier-calibration.md"
EX = "crates/chain/examples/calibrate_confidence.rs"

need(exists(DOC), f"{DOC} missing")
need(exists(EX), f"{EX} missing")

doc = " ".join(read(DOC).lower().split())
for term in ("synthetic reliability audit", "not a measured calibration",
             "brier", "temperature scaling", "reliability table",
             "not calibrated", "no predicted weld penetration"):
    need(term in doc, f"{DOC} must state '{term}'")

ex = read(EX).lower()
for term in ("not a measured calibration", "synthetic", "brier", "temperature",
             "not calibrated", "no predicted weld penetration"):
    need(term in ex, f"{EX} must state '{term}'")

run(["cargo", "run", "-q", "-p", "chain", "--example", "calibrate_confidence"],
    timeout=2400)
print("GATE PASS: CLASSIFIER-RELIABILITY")
