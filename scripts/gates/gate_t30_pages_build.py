"""Gate PAGES-BUILD: the Pages workflow serves the static site without bunx serve and deploys the fresh report."""
import sys
from _common import *

wf = read(".github/workflows/pages.yml")
need("bunx serve" not in wf, "pages.yml must not use `bunx serve` (it resolves to Ray Serve, not a static server)")
need("python3 -m http.server 8899 --bind 127.0.0.1 --directory web" in wf,
     "pages.yml must serve web/ with Python's standard-library http.server")
need("PLAYWRIGHT_BASE_URL=http://localhost:8899" in wf,
     "Playwright must run against the locally built Pages artifact")
need("scripts/report/build_report.py" in wf,
     "pages.yml must build the e2e report before upload")
need("upload-pages-artifact" in wf and "deploy-pages" in wf,
     "pages.yml must upload and deploy the web artifact")

run([sys.executable, "scripts/report/build_report.py", "--check"], timeout=3600)
print("GATE PASS: PAGES-BUILD")
