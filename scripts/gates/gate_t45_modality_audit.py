"""Gate MODALITY-AUDIT: OCT is direct; ML augments/indirectly predicts."""
from _common import *

need(exists("docs/modality-audit.md"), "docs/modality-audit.md missing")
doc = read("docs/modality-audit.md").lower()
for term in ("not superseded", "direct depth", "indirect", "oct", "machine learning",
             "0.041", "0.1136", "1.79", "0.049", "not a measurement"):
    need(term in doc, f"modality audit must discuss '{term}'")
page = read("web/simulation.html").lower()
for term in ("not superseded", "direct depth", "ml augments", "modality"):
    need(term in page, f"simulation page must discuss '{term}'")
print("GATE PASS: MODALITY-AUDIT")
