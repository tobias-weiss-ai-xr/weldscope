"""Gate MODALITY-SITE: the simulation page publishes the modality audit.

The site half of `docs/modality-audit.md`, kept as its own gate so it cannot be
lost when the document half and the page half belong to different tasks: the
task that wrote the audit (`WELDSCOPE-FRONTIER-SOURCES`) has `docs/`,
`config/sources.json`, `docs/kg/**` and `scripts/gates/**` in its file scope and
**not** `web/`, so `gate_t45_modality_audit.py` checks the document and defers
these page terms here (it also re-checks them itself as soon as the page carries
a `#modality` box).

The page must say what the audit says: OCT is the **direct depth**, machine
learning **augments** it, OCT is **not superseded**, and the whole thing is a
modality audit — not a measurement, and no predicted weld penetration.
"""
from _common import *

need(exists("docs/modality-audit.md"), "docs/modality-audit.md missing (the page publishes that audit)")
need(exists("web/simulation.html"), "web/simulation.html missing")

page = read("web/simulation.html").lower()
# a phrase may wrap across source lines: check the flattened text as well
flat = " ".join(page.split())
need('id="modality"' in page, "simulation page needs a #modality box")
for term in ("not superseded", "direct depth", "ml augments", "modality"):
    need(term in page, f"simulation page must discuss '{term}'")
for term in ("0.041", "0.1136", "1.79", "0.049", "106.548"):
    need(term in flat, f"the modality box must quote the published figure '{term}'")
for term in ("not a measurement", "docs/modality-audit.md"):
    need(term in flat, f"the modality box must say '{term}'")
# the audit is a reading of the literature, never an accuracy claim
for claim in ("agrees with the published", "matches the published", "validated the model",
              "accuracy of weldscope", "measurement by weldscope"):
    need(claim not in flat, f"simulation page must not claim '{claim}'")
print("GATE PASS: MODALITY-SITE")
