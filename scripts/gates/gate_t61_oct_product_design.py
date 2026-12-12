"""Gate OCT-PRODUCT-DESIGN: a software-only design sweep, not hardware validation."""
from _common import *

DOC = "docs/oct-product-design.md"
EX = "crates/pipeline/examples/oct_product_sweep.rs"

need(exists(DOC), f"{DOC} missing")
need(exists(EX), f"{EX} missing")

doc = " ".join(read(DOC).lower().split())
for term in ("design-space", "not calibrated", "synthetic", "no predicted weld penetration",
             "sensor-class", "pareto", "hardware-ready"):
    need(term in doc, f"{DOC} must state '{term}'")

ex = read(EX).lower()
for term in ("not calibrated", "synthetic", "no predicted weld penetration", "meets_rate",
             "drops", "dsp", "bram", "sensor-class"):
    need(term in ex, f"{EX} must state '{term}'")

out = run(["cargo", "run", "-q", "-p", "pipeline", "--example", "oct_product_sweep"], timeout=2400).stdout
for term in ("not calibrated", "no predicted weld penetration", "meets", "drops", "DSP", "BRAM"):
    need(term.lower() in out.lower(), f"example output must contain '{term}'")

print("GATE PASS: OCT-PRODUCT-DESIGN")
