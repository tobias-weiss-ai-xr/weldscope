"""Gate DEMO-UI: preset/scenario selectors, physical units and the seam record in the demo."""
from _common import *

html = read("web/index.html")
for marker in ('id="preset"', 'id="scenario"', 'id="report"', 'id="download-report"',
               "docs-defects.html", "docs-detect.html"):
    need(marker in html, f"web/index.html is missing {marker}")
need(re.search(r"synthetic", read("web/index.html"), re.I), "web/index.html must state that the data is synthetic")

app = read("web/app.js")
for symbol in ("builtin_presets_json", "seam_report_json"):
    need(symbol in app, f"web/app.js must use wasm.{symbol}")
need("WASM fft computed" in app, "web/app.js must keep the status line 'WASM fft computed <n> ascans'")

e2e(["demo.spec.js", "docs.spec.js", "defects.spec.js"])
print("GATE PASS: DEMO-UI")
