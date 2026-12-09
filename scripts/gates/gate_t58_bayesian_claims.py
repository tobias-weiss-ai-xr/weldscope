"""Gate BAYESIAN-CLAIMS: posterior credible intervals are uncertainty, not validation."""
from _common import *

DOC = "docs/bayesian-uncertainty.md"
EX = "crates/multiphysics/examples/validate_bayes.rs"

need(exists(DOC), f"{DOC} missing")
need(exists(EX), f"{EX} missing")

doc = " ".join(read(DOC).lower().split())
for term in ("bayesian", "credible interval", "prior sensitivity", "prior-dominated",
             "not calibrated", "not a measurement", "no predicted weld penetration",
             "one published depth anchor", "ring anchor"):
    need(term in doc, f"{DOC} must state '{term}'")

example = read(EX).lower()
for term in ("not calibrated", "no predicted weld penetration", "prior-dominated",
             "credible interval"):
    need(term in example, f"{EX} must state '{term}'")

run(["cargo", "run", "-q", "-p", "multiphysics", "--example", "validate_bayes"],
    timeout=2400)
print("GATE PASS: BAYESIAN-CLAIMS")
