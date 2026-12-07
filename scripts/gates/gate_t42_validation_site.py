"""Gate VALIDATION-SITE: the Pages simulation page reports the anchor gap honestly."""
from _common import *

page = read("web/simulation.html").lower()
# a phrase may wrap across source lines: check the flattened text as well
flat = " ".join(page.split())

for term in ("published anchor", "residual", "not calibrated", "validation", "0.68"):
    need(term in page, f"simulation page must discuss '{term}'")
need("synthetic" in page and "no predicted weld penetration" in page,
     "simulation page must keep synthetic/no-penetration text")

# the validation box itself: the three numbers of the audit, the anchor's
# source, and the rule that this is model-vs-published and not a sensor
# measurement. Read as page text, so a comment cannot satisfy it.
need('id="validation"' in page, "simulation page needs a #validation box")
for term in ("0.088", "0.592", "sokolov", "175 mm/s", "800 w", "20 ms",
             "doi:10.2351/7.0000336", "model-vs-published",
             "not a sensor measurement", "validate_anchors", "validate_band",
             "sensitivity band", "0.264", "incidence projection", "0.000", "0.680", "not a calibration",
             "no predicted weld penetration"):
    need(term in flat, f"the validation box must say '{term}'")
# a residual is a published gap, never a validation claim
for claim in ("agrees with the published", "matches the published",
              "validated the model", "validation passed", "validation success",
              "within the published uncertainty"):
    need(claim not in flat,
         f"simulation page must not claim '{claim}': the residual is reported, not closed")

# the design note records that the site publishes the gap
doc = read("docs/design-fpga-ai.md").lower()
for term in ("simulation.html", "validation box", "0.592", "not calibrated",
             "gate_t42_validation_site"):
    need(term in doc, f"docs/design-fpga-ai.md must note the site publishes the gap ('{term}')")

# the browser test exists, and the earlier simulation-map assertions survive it
spec = read("web/e2e/simulation.spec.js")
for term in ("section#validation", "ol.chain > li", "ol.axisymmetric > li",
             "not calibrated", "0.592", "sensitivity band", "0.264", "incidence projection", "0.000"):
    need(term in spec, f"web/e2e/simulation.spec.js must keep '{term}'")

print("GATE PASS: VALIDATION-SITE")
