"""Gate CALIBRATION: a hardware-calibration protocol and hook, not a calibration."""
from _common import *

need(exists("docs/calibration.md"), "docs/calibration.md missing")
doc = " ".join(read("docs/calibration.md").lower().split())
for term in ("protocol only", "not performed", "two known targets",
             "depth_bin_um", "held-out", "k-space", "with_grid",
             "no measured grid", "not a calibration", "calibration data",
             "no hardware calibration was performed"):
    need(term in doc, f"calibration doc must state '{term}'")

core = read("crates/core/src/lib.rs")
need("pub fn with_grid" in core, "core must expose SdOct::with_grid")
need("grid must have exactly spec_bins entries" in core, "with_grid must validate the grid")

# no claim that a calibration happened
page = " ".join(read("web/simulation.html").lower().split())
for bad in ("hardware calibrated", "calibrated hardware", "measured calibration"):
    need(bad not in page, f"site must not claim '{bad}'")
print("GATE PASS: CALIBRATION")
