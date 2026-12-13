"""Gate OCT-ERROR-PROPAGATION: sensor errors through the station loop."""
from _common import *

DOC = "docs/oct-error-propagation.md"
EX = "crates/pipeline/examples/oct_error_propagation.rs"

need(exists(DOC), f"{DOC} missing")
need(exists(EX), f"{EX} missing")

doc = " ".join(read(DOC).lower().split())
for term in ("k-grid", "noise", "calibration bias", "depth", "control",
             "not calibrated", "not measurement uncertainty", "no predicted weld penetration"):
    need(term in doc, f"{DOC} must state '{term}'")

out = run(["cargo", "run", "-q", "-p", "pipeline", "--example", "oct_error_propagation"], timeout=2400).stdout
for term in ("k-grid", "noise", "calibration", "depth", "control", "not calibrated"):
    need(term.lower() in out.lower(), f"output must contain '{term}'")

print("GATE PASS: OCT-ERROR-PROPAGATION")
