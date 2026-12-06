"""Gate MODALITY-AUDIT: OCT is direct; ML augments/indirectly predicts.

Two halves, one audit:

* the **document** half — `docs/modality-audit.md` carries the verdict (OCT is
  not superseded, ML augments it), the direct-depth vs indirect distinction and
  the published numbers compared. Enforced here, unconditionally.
* the **site** half — the same audit is published on `web/simulation.html`.
  That file is outside the file scope of the task that writes the document
  (`WELDSCOPE-FRONTIER-SOURCES`: docs, ledger, kg, gates), so its assertions
  live twice: unconditionally in `gate_t46_modality_site.py`, which the site
  task runs, and here as a **self-activating** check that starts enforcing the
  moment the page carries a `#modality` box. Until then this gate says so
  instead of pretending the page was audited.

Splitting it this way rather than dropping the page terms keeps both halves
honest: neither a docs-only task nor a site-only task can make the modality
audit look finished on its own.
"""
from _common import *

need(exists("docs/modality-audit.md"), "docs/modality-audit.md missing")
doc = read("docs/modality-audit.md").lower()
for term in ("not superseded", "direct depth", "indirect", "oct", "machine learning",
             "0.041", "0.1136", "1.79", "0.049", "not a measurement"):
    need(term in doc, f"modality audit must discuss '{term}'")

page = read("web/simulation.html").lower()
if 'id="modality"' in page:
    # The site half has landed: the page must publish the same verdict.
    for term in ("not superseded", "direct depth", "ml augments", "modality"):
        need(term in page, f"simulation page must discuss '{term}'")
    print("note: the simulation page carries the modality box — its terms were checked")
else:
    print("note: web/simulation.html carries no #modality box yet; that half of the "
          "audit is gate_t46_modality_site.py (web/ is outside the scope of the task "
          "that wrote docs/modality-audit.md) — the page terms were NOT checked here")
print("GATE PASS: MODALITY-AUDIT")
