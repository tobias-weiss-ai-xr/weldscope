"""Gate REPORT-VARIABILITY: natural-variability bands in the published report."""
import sys
from _common import *

for f in ("scripts/report/build_report.py", "web/report/data.json",
          "web/report/report.js", "web/report/index.html",
          "docs/design-fpga-ai.md"):
    need(exists(f), f"{f} missing")

builder = read("scripts/report/build_report.py")
need("natural" in builder.lower(), "build_report.py must include natural-variability trials")
need("--natural-trials" in builder, "build_report.py must call e2e --natural-trials")

data = load("web/report/data.json")
need(isinstance(data.get("scenarios"), list) and data["scenarios"],
     "web/report/data.json must carry scenarios")
for s in data["scenarios"]:
    n = s.get("natural")
    need(isinstance(n, dict), f"scenario {s.get('name')} has no 'natural' summary")
    for key in ("trials", "rows", "mean_confidence", "min_confidence",
                "max_confidence", "mean_in_tolerance_frac",
                "min_in_tolerance_frac", "max_in_tolerance_frac"):
        need(key in n, f"scenario {s.get('name')} natural summary missing '{key}'")
    need(n["trials"] >= 2, f"scenario {s.get('name')} needs at least 2 natural trials")
    need(len(n["rows"]) == n["trials"], f"scenario {s.get('name')} rows/trials mismatch")
    need(0.0 <= n["min_confidence"] <= n["mean_confidence"] <= n["max_confidence"] <= 1.0,
         f"scenario {s.get('name')} confidence range invalid")

js = read("web/report/report.js")
need("natural" in js.lower(), "report.js must render the natural summary")
need("variability" in js.lower(), "report.js must label the natural trial as model variability")

page = read("web/report/index.html").lower()
for term in ("natural variability", "not a weld recipe"):
    need(term in page, f"report page must say '{term}'")

doc = read("docs/design-fpga-ai.md").lower()
for term in ("natural-variability", "report", "model variability"):
    need(term in doc, f"docs/design-fpga-ai.md must discuss '{term}'")

run([sys.executable, "scripts/report/build_report.py", "--check"], timeout=3600)
print("GATE PASS: REPORT-VARIABILITY")
