"""Gate CALIBRATION-HARDWARE-GAP: hardware calibration is blocked without hardware.

The docs must state the hardware prerequisites for a real depth calibration and
must keep the blocker explicit: real hardware calibration is not done and cannot
be done in this repository. They must never claim that a hardware calibration
was performed.
"""
from _common import *

need(exists("docs/calibration.md"), "docs/calibration.md missing")
cal = " ".join(read("docs/calibration.md").lower().split())

# blocker terms: the hardware prerequisites must be stated.
for term in ("hardware prerequisites", "two reference targets",
             "spectrometer k-grid", "camera", "bitstream",
             "sample-arm refractive index", "three held-out targets",
             "measured uncertainty", "blocked", "cannot be done",
             "no measured a-scan"):
    need(term in cal, f"docs/calibration.md must state '{term}'")

# roadmap phase 7 must point at the blocker and say hardware calibration is not done.
roadmap = " ".join(read("docs/roadmap.md").lower().split())
for term in ("7. hardware", "blocked", "no hardware", "no camera/bitstream",
             "no measured spectrometer k-grid", "no reference target",
             "hardware calibration is not done", "t52_calibration_gap"):
    need(term in roadmap, f"docs/roadmap.md phase 7 must state '{term}'")

# no false "done" claim anywhere in the calibration docs or roadmap.
for rel in ("docs/calibration.md", "docs/roadmap.md"):
    low = " ".join(read(rel).lower().split())
    for bad in ("hardware calibration is complete", "hardware calibration completed",
                "hardware calibration was completed", "calibrated the sensor",
                "we calibrated the sensor", "the sensor is calibrated",
                "successfully calibrated"):
        need(bad not in low, f"{rel} must not claim '{bad}'")
    # an un-negated "was performed" would be a false done claim; only "no ... "
    # (an explicit denial) is acceptable.
    need("hardware calibration was performed" not in low or
         "no hardware calibration was performed" in low,
         f"{rel} must not claim hardware calibration was performed")

need(exists("scripts/gates/gate_t52_calibration_gap.py"), "gate file missing")
print("GATE PASS: CALIBRATION-HARDWARE-GAP")
