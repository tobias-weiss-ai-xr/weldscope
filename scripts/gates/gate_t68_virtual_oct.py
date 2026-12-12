"""Gate OCT-VIRTUAL-BENCH: a software-only virtual OCT bench."""
from _common import *

DOC = "docs/oct-software.md"
EX = "crates/core/examples/virtual_oct_bench.rs"

need(exists(DOC), f"{DOC} missing")
need(exists(EX), f"{EX} missing")

doc = " ".join(read(DOC).lower().split())
for term in ("virtual oct", "k-grid", "noise", "refractive index", "synthetic",
             "not calibrated", "no hardware validation", "no predicted weld penetration"):
    need(term in doc, f"{DOC} must state '{term}'")

ex = read(EX).lower()
for term in ("grid", "noise", "refractive", "synthetic", "not calibrated"):
    need(term in ex, f"{EX} must state '{term}'")

out = run(["cargo", "run", "-q", "-p", "core", "--example", "virtual_oct_bench"], timeout=2400).stdout
for term in ("virtual oct", "k-grid", "noise", "refractive", "synthetic", "not calibrated"):
    need(term.lower() in out.lower(), f"output must contain '{term}'")

print("GATE PASS: OCT-VIRTUAL-BENCH")
