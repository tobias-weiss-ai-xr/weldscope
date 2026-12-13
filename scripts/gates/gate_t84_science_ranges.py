"""Gate SCIENCE-RANGES: published parameter ranges and speed sweep."""
from _common import *

DOC = "docs/science-ranges.md"
EX = "crates/pipeline/examples/science_ranges.rs"

need(exists(DOC), f"{DOC} missing")
need(exists(EX), f"{EX} missing")

doc = " ".join(read(DOC).lower().split())
for term in ("science-grounded", "published range", "oct-research", "speed sweep",
             "not calibrated", "not a station yield", "no predicted weld penetration"):
    need(term in doc, f"{DOC} must state '{term}'")

out = run(["cargo", "run", "-q", "-p", "pipeline", "--example", "science_ranges"], timeout=2400).stdout
for term in ("published", "range", "speed sweep", "not calibrated", "not a station yield",
             "no predicted weld penetration", "312", "800", "5.7", "645.6"):
    need(term.lower() in out.lower(), f"output must contain '{term}'")

print("GATE PASS: SCIENCE-RANGES")
