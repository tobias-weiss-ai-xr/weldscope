"""Gate OCT-SENSOR-SENSITIVITY: a software-only sensitivity band."""
from _common import *

DOC = "docs/oct-software.md"
EX = "crates/core/examples/oct_sensor_sensitivity.rs"

need(exists(DOC), f"{DOC} missing")
need(exists(EX), f"{EX} missing")

doc = " ".join(read(DOC).lower().split())
for term in ("sensitivity", "band", "calibration bias", "not calibrated",
             "not measurement uncertainty", "no predicted weld penetration"):
    need(term in doc, f"{DOC} must state '{term}'")

out = run(["cargo", "run", "-q", "-p", "core", "--example", "oct_sensor_sensitivity"], timeout=2400).stdout
for term in ("sensitivity", "band", "calibration", "noise", "not calibrated"):
    need(term.lower() in out.lower(), f"output must contain '{term}'")

print("GATE PASS: OCT-SENSOR-SENSITIVITY")
