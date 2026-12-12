"""Gate MACHINE-ERROR-BUDGET: the machine example reports error sources."""
from _common import *

DOC = "docs/machine-error.md"
EX = "crates/sim/examples/machine_error.rs"

need(exists(DOC), f"{DOC} missing")
need(exists(EX), f"{EX} missing")

ex = read(EX).lower()
for term in ("power drift", "tracking", "calibration", "error budget",
             "not calibrated", "no predicted weld penetration", "synthetic"):
    need(term in ex, f"{EX} must state '{term}'")

out = run(["cargo", "run", "-q", "-p", "sim", "--example", "machine_error"], timeout=2400).stdout
for term in ("power drift", "tracking", "calibration", "error", "not calibrated", "no predicted weld penetration"):
    need(term.lower() in out.lower(), f"example output must contain '{term}'")

print("GATE PASS: MACHINE-ERROR-BUDGET")
