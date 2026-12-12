"""Gate FULL-WELD-VALIDATION: surrogate vs published anchors, not calibration."""
from _common import *

DOC = "docs/full-weld-validation.md"
EX = "crates/multiphysics/examples/validate_full_weld.rs"

need(exists(DOC), f"{DOC} missing")
need(exists(EX), f"{EX} missing")

doc = " ".join(read(DOC).lower().split())
for term in ("published anchor", "residual", "uncertainty", "not calibrated",
             "no full cfd data", "no predicted weld penetration"):
    need(term in doc, f"{DOC} must state '{term}'")

out = run(["cargo", "run", "-q", "-p", "multiphysics", "--example", "validate_full_weld"], timeout=2400).stdout
for term in ("published", "residual", "uncertainty", "not calibrated", "no predicted weld penetration"):
    need(term.lower() in out.lower(), f"output must contain '{term}'")

print("GATE PASS: FULL-WELD-VALIDATION")
