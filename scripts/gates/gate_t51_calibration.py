"""Gate CALIBRATION-SYNTHETIC: a synthetic two-target calibration self-check exists,
runs, and stays clearly labelled as NOT hardware calibration."""
from _common import *

EX = "crates/core/examples/calibrate_synthetic.rs"
need(exists(EX), f"{EX} missing")

# docs: the synthetic self-check section must be explicit about its nature.
doc = " ".join(read("docs/calibration.md").lower().split())
for term in ("synthetic self-check", "not hardware calibration", "two known depths",
             "depth_bin_um", "held out", "peak_depth", "residual", "uncertainty",
             "default linear grid", "no measured grid", "no hardware calibration was performed"):
    need(term in doc, f"docs/calibration.md must state '{term}'")

# example: it must actually use process + peak_depth, derive depth_bin_um and
# hold out a third target, while staying a non-hardware, model-level self-check.
example = read(EX).lower()
for term in ("sdoct::process", "peak_depth", "depth_bin_um", "held out",
             "residual", "uncertainty", "not hardware calibration",
             "no measured grid", "predicted weld penetration"):
    need(term in example, f"example must use/state '{term}'")

# no hardware calibration claim anywhere in the example or its docs
for rel in (EX, "docs/calibration.md"):
    low = " ".join(read(rel).lower().split())
    for bad in ("hardware calibrated", "calibrated hardware", "we calibrated the sensor",
                "measured calibration curve was used"):
        need(bad not in low, f"{rel} must not claim '{bad}'")

# the self-check must compile and run green (exit 0 enforced by run()).
run(["cargo", "run", "-q", "-p", "core", "--example", "calibrate_synthetic"])
print("GATE PASS: CALIBRATION-SYNTHETIC")
