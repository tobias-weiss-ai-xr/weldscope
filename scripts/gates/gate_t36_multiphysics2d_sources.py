"""Gate MULTIPHYSICS2D-SOURCES: labelled assumptions for the 2-D terms."""
from _common import *

ledger = load("config/sources.json")["entries"]
required = [
    "material.al.k_temp_coeff", "material.al.cp_temp_coeff",
    "material.cu.k_temp_coeff", "material.cu.cp_temp_coeff",
    "recoil.pressure_ratio", "marangoni.gradient", "plume.absorption_coeff_m_inv",
    "field2d.cells", "field2d.radius_cells", "field2d.step_s",
]
for key in required:
    need(key in ledger, f"config/sources.json missing {key}")
    e = ledger[key]
    need("value" in e and "unit" in e and "kind" in e, f"{key}: incomplete entry")
    need(e["kind"] in ("sourced", "derived", "assumption"), f"{key}: bad kind")
    if e["kind"] == "assumption":
        need(e.get("assumption"), f"{key}: assumption needs a why")
    if e["kind"] == "sourced":
        need(e.get("doi"), f"{key}: sourced needs a DOI")

lit = read("docs/literature.md").lower()
for term in ("2-d axisymmetric", "recoil", "marangoni", "plume"):
    need(term in lit, f"docs/literature.md must discuss '{term}'")
doc = read("docs/design-fpga-ai.md").lower()
need("2-d" in doc or "axisymmetric" in doc, "docs/design-fpga-ai.md must discuss the 2-D model")
need("not validated" in doc or "not a validated" in doc, "docs must keep the non-validation claim")

print("GATE PASS: MULTIPHYSICS2D-SOURCES")
