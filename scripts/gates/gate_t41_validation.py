"""Gate VALIDATION-ANCHORS: published-anchor comparison exists and runs."""
from _common import *

need(exists("docs/validation.md"), "docs/validation.md missing")
need(exists("crates/multiphysics/examples/validate_anchors.rs"),
     "crates/multiphysics/examples/validate_anchors.rs missing")
doc = read("docs/validation.md").lower()
for term in ("sokolov", "0.68", "residual", "not calibrated", "published"):
    need(term in doc, f"docs/validation.md must discuss '{term}'")

run(["cargo", "run", "-q", "-p", "multiphysics", "--example", "validate_anchors"],
    timeout=2400)
print("GATE PASS: VALIDATION-ANCHORS")
