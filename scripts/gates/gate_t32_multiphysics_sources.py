"""Gate MULTIPHYSICS-SOURCES: assumption/source entries for material and optical constants."""
from _common import *

ledger = load("config/sources.json")["entries"]
required = [
    "material.al.rho_kg_m3", "material.al.k_w_mk", "material.al.cp_j_kgk",
    "material.al.melting_c", "material.al.latent_j_kg",
    "material.cu.rho_kg_m3", "material.cu.k_w_mk", "material.cu.cp_j_kgk",
    "material.cu.melting_c", "material.cu.latent_j_kg",
    "laser.absorptivity_al", "laser.absorptivity_cu",
    "laser.absorptivity_temp_coeff_1_k",
]
for key in required:
    need(key in ledger, f"config/sources.json missing {key}")
    e = ledger[key]
    need("kind" in e and "value" in e and "unit" in e, f"{key}: incomplete entry")
    need(e["kind"] in ("sourced", "derived", "assumption"), f"{key}: bad kind {e['kind']}")
    if e["kind"] == "assumption":
        need(e.get("assumption"), f"{key}: assumption needs a why")
    if e["kind"] == "sourced":
        need(e.get("doi"), f"{key}: sourced needs a DOI")

lit = read("docs/literature.md").lower()
need("material and thermal constants" in lit or "thermal constants" in lit,
     "docs/literature.md must document the material/thermal constants")
for term in ("laserbeamfoam", "beamweldfoam", "optipuls", "schmoeller"):
    need(term in lit, f"docs/literature.md must discuss similar project/paper '{term}'")
doc = read("docs/design-fpga-ai.md").lower()
need("multiphysics" in doc, "docs/design-fpga-ai.md must discuss multiphysics")
need("not a validated" in doc or "not validated" in doc,
     "docs must state the physical model is not validated")

print("GATE PASS: MULTIPHYSICS-SOURCES")
