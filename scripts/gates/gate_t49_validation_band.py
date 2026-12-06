"""Gate VALIDATION-BAND: the sensitivity band is a diagnostic, not a calibration."""
from _common import *

need(exists("crates/multiphysics/examples/validate_band.rs"), "validate_band.rs missing")
doc = " ".join(read("docs/validation.md").lower().split())
for term in ("sensitivity band", "diagnostic, not a calibration", "0.264",
             "0.680", "0.041", "not calibrated", "not a predicted weld penetration"):
    need(term in doc, f"validation doc must state '{term}'")
example = read("crates/multiphysics/examples/validate_band.rs").lower()
for term in ("not a calibration", "not a predicted weld penetration", "not an uncertainty"):
    need(term in example, f"example must state '{term}'")
print("GATE PASS: VALIDATION-BAND")
