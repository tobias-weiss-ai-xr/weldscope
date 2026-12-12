"""Gate MACHINE-ERROR-MODEL: a simulated machine with separated error sources."""
from _common import *

DOC = "docs/machine-error.md"
MOD = "crates/sim/src/machine.rs"
LIB = "crates/sim/src/lib.rs"

need(exists(DOC), f"{DOC} missing")
need(exists(MOD), f"{MOD} missing")
need("machine" in read(LIB).lower(), f"{LIB} must export the machine module")

doc = " ".join(read(DOC).lower().split())
for term in ("machine error", "power drift", "tracking", "calibration bias",
             "digital twin", "laserbeamfoam", "surrogate", "not calibrated",
             "no predicted weld penetration"):
    need(term in doc, f"{DOC} must state '{term}'")

mod = read(MOD).lower()
for term in ("power_drift", "speed_error", "tracking", "calibration_bias",
             "error", "fresnel", "not calibrated"):
    need(term in mod, f"{MOD} must state '{term}'")

run(["cargo", "test", "-q", "-p", "sim"], timeout=2400)
print("GATE PASS: MACHINE-ERROR-MODEL")
