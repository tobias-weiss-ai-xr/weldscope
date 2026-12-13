"""Gate OCT-ANCHOR-SENSITIVITY: published oct-research anchors beside model assumptions."""
from _common import *

DOC = "docs/oct-anchor-sensitivity.md"
EX = "crates/pipeline/examples/oct_anchor_sensitivity.rs"

need(exists(DOC), f"{DOC} missing")
need(exists(EX), f"{EX} missing")

doc = " ".join(read(DOC).lower().split())
for term in ("oct-research", "published anchor", "residual", "not calibrated",
             "not a station yield", "no hardware validation", "no predicted weld penetration"):
    need(term in doc, f"{DOC} must state '{term}'")

out = run(["cargo", "run", "-q", "-p", "pipeline", "--example", "oct_anchor_sensitivity"], timeout=2400).stdout
for term in ("published", "residual", "not calibrated", "not a station yield",
             "no predicted weld penetration", "312", "40", "87", "96"):
    need(term.lower() in out.lower(), f"output must contain '{term}'")

print("GATE PASS: OCT-ANCHOR-SENSITIVITY")
