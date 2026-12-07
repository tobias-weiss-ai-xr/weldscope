"""Gate BEAM-ANGLE: the scalar incidence projection is a diagnostic, not Fresnel."""
from _common import *

need(exists("crates/multiphysics/examples/validate_angle.rs"), "validate_angle.rs missing")
doc = " ".join(read("docs/validation.md").lower().split())
for term in ("beam-incidence projection", "validate_angle", "0.088", "0.000",
             "0.680", "not a fresnel law", "not a calibration", "predicted weld penetration"):
    need(term in doc, f"validation doc must state '{term}'")
site = " ".join(read("web/simulation.html").lower().split())
for term in ("incidence projection", "0.088 .. 0.000", "not a fresnel law", "0.680"):
    need(term in site, f"site validation box must state '{term}'")
example = " ".join(read("crates/multiphysics/examples/validate_angle.rs").lower().split())
for term in ("not a fresnel law", "not a calibration", "predicted weld penetration"):
    need(term in example, f"example must state '{term}'")
print("GATE PASS: BEAM-ANGLE")
