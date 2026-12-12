"""Gate OCT-SOFTWARE-HIL: synthetic A-scans through the chain."""
from _common import *

DOC = "docs/oct-software.md"
EX = "crates/pipeline/examples/oct_software_hil.rs"

need(exists(DOC), f"{DOC} missing")
need(exists(EX), f"{EX} missing")

doc = " ".join(read(DOC).lower().split())
for term in ("software-in-the-loop", "synthetic a-scans", "chain", "controller",
             "not calibrated", "no hardware validation", "no predicted weld penetration"):
    need(term in doc, f"{DOC} must state '{term}'")

out = run(["cargo", "run", "-q", "-p", "pipeline", "--example", "oct_software_hil"], timeout=2400).stdout
for term in ("software-in-the-loop", "synthetic", "chain", "controller", "not calibrated"):
    need(term.lower() in out.lower(), f"output must contain '{term}'")

print("GATE PASS: OCT-SOFTWARE-HIL")
