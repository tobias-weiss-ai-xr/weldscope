"""Gate UNCERTAINTY-SPLIT: three depth terms, not one uncertainty.

12 um is the OCT instrument's axial resolution (a scale, `sourced` to a
vendor-neutral sensor-class datasheet); 0.11 mm is Sokolov et al. 2020's
keyhole-mapping average process/placement error (doi:10.2351/7.0000336); the
shape-dependent bias is a separate, unmeasured term. The docs must keep them in
three separate rows, must keep the DOI, must give the unmeasured term no value,
and must not turn any of them into a WeldScope measurement or calibration.
"""
import re

from _common import *

DOC = "docs/measurement-uncertainty.md"
VALIDATION = "docs/validation.md"
CALIBRATION = "docs/calibration.md"
FPGA = "docs/design-fpga-ai.md"
DOCS = (DOC, VALIDATION, CALIBRATION, FPGA)
DOI = "10.2351/7.0000336"
AXIAL_ROW = "axial resolution"
KEYHOLE_ROW = "keyhole-mapping error"
BIAS_ROW = "shape-dependent bias"
TERMS = (AXIAL_ROW, KEYHOLE_ROW, BIAS_ROW)
UNIT_VALUE = re.compile(r"\d+(?:\.\d+)?\s*(?:mm|\u00b5m|um|nm)")
# a value handed to the unmeasured term in prose ("the shape-dependent bias is
# about 0.04 mm"), not only in a table row
BIAS_VALUE = re.compile(r"shape[- ]dependent bias[^.]{0,60}?\d+(?:\.\d+)?\s*(?:mm|um|nm)")


def fold(text):
    """Lowercase, fold micro signs and dashes, collapse whitespace."""
    t = text.lower()
    t = t.replace("\u00b5", "u").replace("\u03bc", "u")   # µ and Greek mu
    t = t.replace("\u2212", "-").replace("\u2013", "-").replace("\u2014", " - ")
    t = t.replace(" / ", "/")
    return " ".join(t.split())


def flat(rel):
    return fold(read(rel))


def table_rows(rel):
    return [ln for ln in read(rel).splitlines() if ln.strip().startswith("|")]


def rows_mentioning(rel, needle):
    n = fold(needle)
    return [r for r in table_rows(rel) if n in fold(r)]


def section(rel, start, end):
    """The text of one `## <start>` … `## <end>` slice of a doc."""
    t = read(rel)
    i = t.find(start)
    need(i >= 0, f"{rel}: section '{start}' missing")
    j = t.find(end, i)
    need(j > i, f"{rel}: section '{end}' after '{start}' missing")
    return fold(t[i:j])


need(exists(DOC), f"{DOC} missing")
mu = flat(DOC)

# --- 1. the three terms, in three separate rows, each with its own value ------
# a merged row (one row naming all three terms) is exactly the conflation this
# task removes, so it is checked away first.
for rel in DOCS:
    for row in table_rows(rel):
        hits = sum(1 for t in TERMS if fold(t) in fold(row))
        need(hits < 3, f"{rel}: one table row names all three terms — they must "
                       f"stay three separate rows: {row[:120]}")

# axial resolution: 12 um, sourced, an instrument scale
axial = rows_mentioning(DOC, AXIAL_ROW)
need(axial, f"{DOC}: a table row for '{AXIAL_ROW}' missing")
need(any("12 um" in fold(r) and "instrument scale" in fold(r) and "sourced" in fold(r)
         for r in axial),
     f"{DOC}: the axial-resolution row must carry 12 um, `sourced` and "
     f"'instrument scale'")

# keyhole-mapping error: 0.11 mm, sourced, Sokolov 2020, a process/placement error
keyhole = rows_mentioning(DOC, KEYHOLE_ROW)
need(keyhole, f"{DOC}: a table row for '{KEYHOLE_ROW}' missing")
need(any("0.11 mm" in fold(r) and DOI in fold(r) and "sokolov" in fold(r)
         and "process/placement error" in fold(r) and "sourced" in fold(r)
         for r in keyhole),
     f"{DOC}: the keyhole-mapping row must carry 0.11 mm, `sourced`, Sokolov 2020, "
     f"{DOI} and 'process / placement error'")

# shape-dependent bias: unmeasured, labelled, and NO value in any doc
for rel in DOCS:
    for row in rows_mentioning(rel, BIAS_ROW):
        need("unmeasured" in fold(row),
             f"{rel}: a '{BIAS_ROW}' row must say it is unmeasured: {row[:120]}")
        need(not UNIT_VALUE.search(fold(row)),
             f"{rel}: the '{BIAS_ROW}' row carries a value — the term is unmeasured "
             f"and must stay without a number: {row[:120]}")
bias = rows_mentioning(DOC, BIAS_ROW)
need(bias and any("labelled" in fold(r) for r in bias),
     f"{DOC}: the shape-dependent-bias row must be labelled 'labelled'")
# the term must not acquire a value in prose either
for rel in DOCS:
    need(not BIAS_VALUE.search(flat(rel)),
         f"{rel}: the shape-dependent bias is unmeasured and must not be given a "
         f"value in prose")
# ... and its own section in the new doc carries no length figure at all
term3 = section(DOC, "## Term 3", "## Why the three rows")
need(not UNIT_VALUE.search(term3),
     f"{DOC}: the shape-dependent-bias section carries a length figure; the term "
     f"is unmeasured and has no value")

# --- 2. the DOI, and the repo numbers the rows quote -------------------------
need(DOI in mu, f"{DOC} must carry {DOI}")
need("sokolov" in mu, f"{DOC} must name Sokolov 2020")
need(doi_in_literature(DOI), f"docs/literature.md must carry {DOI}")

for term in ("12 um is not process accuracy", "0.11 mm is not model uncertainty",
             "not sensor uncertainty", "instrument scale",
             "process/placement error", "unmeasured", "quadrature sum",
             "docs/calibration.md", "docs/validation.md", FPGA):
    need(fold(term) in mu, f"{DOC} must state '{term}'")

# the two published figures must be the repository's own figures
ledger = load("config/sources.json")["entries"]
ring = ledger["joint.alcu.wpd_error_ring_mm"]
need(float(ring["value"]) == 0.11 and ring["unit"] == "mm" and ring["kind"] == "sourced"
     and ring["doi"] == DOI,
     f"config/sources.json: joint.alcu.wpd_error_ring_mm must stay 0.11 mm, "
     f"sourced, {DOI} (got {ring!r})")
core = ledger["joint.alcu.wpd_error_core_mm"]
need(float(core["value"]) == 0.22 and core["doi"] == DOI,
     "config/sources.json: joint.alcu.wpd_error_core_mm must stay 0.22 mm with "
     f"{DOI}")
need("0.22 mm" in mu and "joint.alcu.wpd_error_ring_mm" in mu,
     f"{DOC} must quote the ledger keys and Sokolov's 0.22 mm context")
preset = load("config/presets/coaxial-oct-250khz.json")["physics"]
need(float(preset["axial_resolution_um"]) == 12,
     "config/presets/coaxial-oct-250khz.json: physics.axial_resolution_um must "
     "stay 12 (the quoted instrument scale)")

# --- 3. the boundary sentence, in all three depth-side docs ------------------
for rel in (DOC, VALIDATION, CALIBRATION):
    t = flat(rel)
    need("12 um is not process accuracy" in t,
         f"{rel} must state '12 um is not process accuracy'")
    need("0.11 mm is not model uncertainty" in t,
         f"{rel} must state '0.11 mm is not model uncertainty'")
    # the affirmative form must not survive anywhere
    need("12 um is process accuracy" not in t,
         f"{rel} must not claim 12 um is process accuracy")
    need("0.11 mm is model uncertainty" not in t,
         f"{rel} must not claim 0.11 mm is model uncertainty")
for rel in (VALIDATION, CALIBRATION):
    need(DOC in flat(rel), f"{rel} must point at {DOC}")

# --- 4. §16 of the FPGA design doc: the bands are not sensor uncertainty ------
s16 = section(FPGA, "## 16. Uncertainty bands", "## 17.")
need("not sensor uncertainty" in s16,
     f"{FPGA} §16 must say the bands are not sensor uncertainty")
need(DOC in s16, f"{FPGA} §16 must point at {DOC}")
for term in ("12 um", "0.11 mm", DOI, BIAS_ROW):
    need(fold(term) in s16, f"{FPGA} §16 must keep '{term}' next to the boundary")

# --- 5. no measurement, no calibration --------------------------------------
need("not calibrated" in mu and "not a measurement" in mu,
     f"{DOC} must say it is not calibrated and not a measurement")
need("no measured a-scan" in mu and "no predicted weld penetration" in mu,
     f"{DOC} must state that no measured A-scan and no predicted weld penetration exists")
need("not calibrated" in flat(VALIDATION) and "not a sensor measurement" in flat(VALIDATION),
     f"{VALIDATION} must keep its not-calibrated / not-a-sensor-measurement wording")
need("protocol only" in flat(CALIBRATION) and "not performed" in flat(CALIBRATION),
     f"{CALIBRATION} must keep its protocol-only / not-performed wording")

# affirmative claims that would undo the whole boundary
BAD = ("we measured", "we calibrated", "measured on hardware", "measured on our sensor",
       "calibrated the sensor", "we calibrated the sensor", "the sensor is calibrated",
       "hardware calibrated", "calibrated hardware", "successfully calibrated",
       "sensor trace was taken", "measured calibration curve was used",
       "shape-dependent bias of", "shape-dependent bias was measured",
       "bias was measured", "bias is mm", "bias is um")
# the FPGA design doc is a 4000-line page whose other sections say "nothing was
# ... measured on hardware"; only its §16 slice is checked here, the three
# depth-side pages are checked whole.
for rel, text in ((DOC, mu), (VALIDATION, flat(VALIDATION)),
                  (CALIBRATION, flat(CALIBRATION)), (FPGA, s16)):
    for bad in BAD:
        need(bad not in text, f"{rel} must not claim '{bad}'")
    # an un-negated "hardware calibration was performed" is a false done claim
    if "hardware calibration was performed" in text:
        need("no hardware calibration was performed" in text,
             f"{rel} must not claim hardware calibration was performed")

print("GATE PASS: UNCERTAINTY-SPLIT")
