"""Gate DOCS-INTEGRATE: README/literature mapping, complete navigation, full test suite."""
import sys

from _common import *

readme = read("README.md")
for marker in ("config/presets", "seam-report.md", "docs-defects.html", "docs-detect.html", "coaxial"):
    need(marker in readme, f"README.md must mention {marker}")

literature = read("docs/literature.md")
for marker in ("coaxial", "250 kHz", "docs/literature.md"):
    need(marker in literature, f"docs/literature.md must contain '{marker}' (product reference section)")

# Every page links to the OTHER docs pages in its nav (no self-links).
pages = {
    "web/index.html": ["docs-defects.html", "docs-detect.html"],
    "web/docs-fft.html": ["docs-defects.html", "docs-detect.html"],
    "web/docs-pipeline.html": ["docs-defects.html", "docs-detect.html"],
    "web/docs-defects.html": ["docs-detect.html"],
    "web/docs-detect.html": ["docs-defects.html"],
}
for page, targets in pages.items():
    nav = read(page)
    for target in targets:
        need(target in nav, f"{page}: nav link to {target} missing")

cargo("test", "--workspace")
cargo("build", "--workspace")
run([sys.executable, "-m", "pytest", "harness/test_integration.py", "-q"], timeout=1800)
e2e(["demo.spec.js", "docs.spec.js", "defects.spec.js", "detect.spec.js"])
print("GATE PASS: DOCS-INTEGRATE")
