"""Gate FULL-WELD-REFERENCE: an offline reference interface, not fabricated CFD data."""
from _common import *

DOC = "docs/full-weld-reference.md"
SCHEMA = "config/reference/full-weld-cases.schema.json"

need(exists(DOC), f"{DOC} missing")
need(exists(SCHEMA), f"{SCHEMA} missing")

doc = " ".join(read(DOC).lower().split())
for term in ("full welding simulation", "laserbeamfoam", "beamweldfoam", "offline",
             "no openfoam run", "no measured data", "not calibrated",
             "no predicted weld penetration"):
    need(term in doc, f"{DOC} must state '{term}'")

schema = load(SCHEMA)
for key in ("case_id", "power_w", "speed_mm_s", "material", "thickness_um",
            "keyhole_depth_um", "melt_pool_depth_um", "temperature_c", "spatter", "source"):
    need(key in schema.get("properties", {}) or key in schema, f"{SCHEMA} must define '{key}'")

print("GATE PASS: FULL-WELD-REFERENCE")
