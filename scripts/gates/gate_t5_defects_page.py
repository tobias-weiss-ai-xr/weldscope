"""Gate DOCS-DEFECTS: the defect page, grounded only in docs/literature.md."""
import re

from _common import *

html = read("web/docs-defects.html")
for anchor in sorted(KNOWN_DEFECTS):
    need(f'id="{anchor}"' in html, f"web/docs-defects.html needs a section with id=\"{anchor}\"")
dois = set(re.findall(r"10\.\d{4,9}/[^\s\"'<)]+", html))
need(len(dois) >= 6, f"web/docs-defects.html needs at least 6 distinct DOIs (found {len(dois)})")
unknown = sorted(d for d in dois if not doi_in_literature(d))
need(not unknown, f"DOIs on the page are not in docs/literature.md: {unknown}")
need("coaxial-OCT" in html, "the page must map the simulator to a coaxial-OCT sensor class")
need("250 kHz" in html, "the page must quote the published 250 kHz measuring rate")
need('href="index.html"' in html, "the page needs a nav link back to the demo")
need(grep_leaks("web/docs-defects.html") is None, "vendor leak on the defects page")
need(exists("web/e2e/defects.spec.js"), "web/e2e/defects.spec.js missing")

e2e(["defects.spec.js"], wasm=False)
print("GATE PASS: DOCS-DEFECTS")
