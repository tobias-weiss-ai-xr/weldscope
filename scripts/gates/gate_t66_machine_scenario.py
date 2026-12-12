"""Gate MACHINE-SCENARIO: a scenario that injects machine-like disturbances."""
from _common import *

SC = "config/scenarios/machine-error.json"
DOC = "docs/machine-error.md"

need(exists(SC), f"{SC} missing")
need(exists(DOC), f"{DOC} missing")

sc = load(SC)
for key in ("name", "joint", "seam_mm", "speed_mm_s", "duration_s", "tcrific_c"):
    pass
for key in ("name", "joint", "seam_mm", "speed_mm_s", "duration_s", "tcrit_c", "disturbances"):
    need(key in sc, f"{SC} must carry '{key}'")
kinds = {d.get("kind") for d in sc.get("disturbances", [])}
need({"power_drift", "beam_offset", "spatter"} <= kinds, f"{SC} must include power_drift, beam_offset and spatter")
notes = " ".join(str(sc.get("notes", "")).lower().split())
for term in ("model choice", "not measured", "synthetic"):
    need(term in notes, f"{SC} notes must state '{term}'")

run(["cargo", "run", "-q", "-p", "pipeline", "--bin", "e2e", "--", "--scenario", "machine-error", "--controller", "p", "--report"], timeout=2400)
print("GATE PASS: MACHINE-SCENARIO")
