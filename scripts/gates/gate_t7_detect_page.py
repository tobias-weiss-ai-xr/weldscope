"""Gate DETECT-PAGE: the interactive pre-weld geometry page on top of the detect crate."""
from _common import *

need(exists("web/docs-detect.js"), "web/docs-detect.js missing")
need(exists("web/e2e/detect.spec.js"), "web/e2e/detect.spec.js missing")
js = read("web/docs-detect.js")
need("detect_result_json" in js, "web/docs-detect.js must call wasm.detect_result_json")
html = read("web/docs-detect.html")
for marker in ('id="profile"', 'id="result"', 'id="step"', 'href="index.html"'):
    need(marker in html, f"web/docs-detect.html is missing {marker}")

e2e(["detect.spec.js", "demo.spec.js"])
print("GATE PASS: DETECT-PAGE")
