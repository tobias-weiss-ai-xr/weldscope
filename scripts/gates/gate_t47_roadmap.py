"""Gate ROADMAP: the roadmap names phases, gates and negative constraints."""
from _common import *

need(exists("docs/roadmap.md"), "docs/roadmap.md missing")
doc = " ".join(read("docs/roadmap.md").lower().split())
for term in ("north star", "priority order", "baseline", "evidence ledger",
             "validation gap", "transport/control", "fpga production path",
             "multiphysics", "ml modality", "hardware", "negative constraints",
             "not calibrated", "no predicted weld penetration", "no full 3-d cfd",
             "no http in the real-time weld loop", "no dependency"):
    need(term in doc, f"roadmap must contain '{term}'")

for g in ("t20_kg", "t40_relax_constraints", "t41_validation", "t42_validation_site",
          "t9_fpga_sim", "t10_lean", "t19_pipeline", "t32_multiphysics_sources",
          "t33_multiphysics_core", "t34_multiphysics_pipeline", "t35_multiphysics_site",
          "t36_multiphysics2d_sources", "t37_multiphysics2d_core",
          "t38_multiphysics2d_pipeline", "t39_multiphysics2d_site",
          "t45_modality_audit", "t46_modality_site", "t48_transport"):
    need(exists(f"scripts/gates/gate_{g}.py"), f"roadmap gate file missing: gate_{g}.py")

val = read("docs/validation.md").lower()
need("not calibrated" in val and "0.041" in val and "0.68" in val,
     "validation doc must keep the gap and the 'not calibrated' verdict")
print("GATE PASS: ROADMAP")
