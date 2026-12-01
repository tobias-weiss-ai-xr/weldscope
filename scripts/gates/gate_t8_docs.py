"""Gate DOCS-INTEGRATE: README/literature mapping, complete navigation, full test suite."""
import sys

from _common import *

readme = read("README.md")
for marker in ("config/presets", "seam-report.md", "docs-defects.html", "docs-detect.html", "VisionLine"):
    need(marker in readme, f"README.md must mention {marker}")

literature = read("docs/literature.md")
for marker in ("VisionLine", "250 kHz", "trumpf.com"):
    need(marker in literature, f"docs/literature.md must contain '{marker}' (product reference section)")

for page in ("web/index.html", "web/docs-fft.html", "web/docs-pipeline.html",
             "web/docs-defects.html", "web/docs-detect.html"):
    nav = read(page)
    for target in ("docs-defects.html", "docs-detect.html"):
        need(target in nav, f"{page}: nav link to {target} missing")

cargo("test", "--workspace")
cargo("build", "--workspace")
run([sys.executable, "-m", "pytest", "harness/test_integration.py", "-q"], timeout=1800)
e2e(["demo.spec.js", "docs.spec.js", "defects.spec.js", "detect.spec.js"])
print("GATE PASS: DOCS-INTEGRATE")
