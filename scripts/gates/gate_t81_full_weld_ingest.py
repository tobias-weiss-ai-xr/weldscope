"""Gate FULL-WELD-INGEST: reference ingest is schema-only, no invented data."""
from _common import *

DOC = "docs/full-weld-ingest.md"
EX = "crates/pipeline/examples/full_weld_ingest.rs"
SCHEMA = "config/reference/full-weld-cases.schema.json"

need(exists(DOC), f"{DOC} missing")
need(exists(EX), f"{EX} missing")
need(exists(SCHEMA), f"{SCHEMA} missing")

doc = " ".join(read(DOC).lower().split())
for term in ("reference ingest", "schema", "no reference data", "not calibrated",
             "no full cfd run", "no predicted weld penetration"):
    need(term in doc, f"{DOC} must state '{term}'")

out = run(["cargo", "run", "-q", "-p", "pipeline", "--example", "full_weld_ingest"], timeout=2400).stdout
for term in ("reference", "schema", "no reference data", "not calibrated", "no predicted weld penetration"):
    need(term.lower() in out.lower(), f"output must contain '{term}'")

print("GATE PASS: FULL-WELD-INGEST")
