"""Gate WELD-SURROGATE: reduced-order surrogate, not full CFD."""
from _common import *

DOC = "docs/weld-surrogate.md"
EX = "crates/pipeline/examples/weld_surrogate.rs"

need(exists(DOC), f"{DOC} missing")
need(exists(EX), f"{EX} missing")

doc = " ".join(read(DOC).lower().split())
for term in ("surrogate", "reduced-order", "not full cfd", "not calibrated",
             "no predicted weld penetration", "synthetic"):
    need(term in doc, f"{DOC} must state '{term}'")

out = run(["cargo", "run", "-q", "-p", "pipeline", "--example", "weld_surrogate"], timeout=2400).stdout
for term in ("surrogate", "reduced-order", "not full cfd", "not calibrated", "no predicted weld penetration"):
    need(term.lower() in out.lower(), f"output must contain '{term}'")

print("GATE PASS: WELD-SURROGATE")
