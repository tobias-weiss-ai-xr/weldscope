"""Gate E2E-WEB: deterministic closed-loop playback in the browser + the published e2e report page."""
from _common import *

for f in ("web/e2e-weld.html", "web/e2e-weld.js", "web/e2e/weld.spec.js",
          "web/report/index.html", "web/report/report.js", "web/report/data.json",
          "scripts/report/build_report.py"):
    need(exists(f), f"{f} missing")
need("pub fn run_e2e" in read("crates/webcore/src/lib.rs"), "crates/webcore must export run_e2e")
need("pipeline" in read("crates/webcore/Cargo.toml"), "webcore must depend on the pipeline crate (path dep)")

html = read("web/e2e-weld.html").lower()
for term in ("synthetic", "not real time", "not a weld pool", "not a weld recipe", "playback", "literature.md"):
    need(term in html, f"web/e2e-weld.html must say '{term}'")
js = read("web/e2e-weld.js")
for token in ("run_e2e", "OrbitControls", "requestAnimationFrame", "scrub"):
    need(token in js, f"web/e2e-weld.js must use {token}")
need("demo.spec" not in js and "fft computed" not in js, "the demo's status line belongs to index.html/app.js only")
leak = grep_leaks("web/e2e-weld.html", "web/e2e-weld.js", "web/report/index.html", "web/report/report.js")
need(leak is None, f"vendor/brand leak at {leak}")

data = load("web/report/data.json")
need("not a weld recipe" in data.get("disclaimer", "").lower(), "report data disclaimer must say 'not a weld recipe'")
need(isinstance(data.get("scenarios"), list) and len(data["scenarios"]) >= 5, "report data needs >= 5 scenarios")
ledger = load("config/sources.json")
known = {str(e.get("doi", "")).lower().replace("https://doi.org/", "") for e in ledger["entries"].values()}
for sc in data["scenarios"]:
    need(sc.get("sources"), f"scenario {sc.get('name')} must list sources")
    for d in sc["sources"]:
        need(d.lower().replace("https://doi.org/", "") in known, f"report cites {d} outside config/sources.json")
    need(sc.get("kpis") and sc.get("controller"), f"scenario {sc.get('name')} needs kpis and controller")
page = read("web/report/index.html")
for sc in data["scenarios"]:
    need(sc["name"] in page or sc["name"] in read("web/report/report.js"), f"report page must render scenario {sc['name']}")
need("literature.md" in page, "report page must link docs/literature.md")

pages = read(".github/workflows/pages.yml")
need("build_report.py" in pages, "pages.yml must build the e2e report before deploying")
run(["python", "scripts/report/build_report.py", "--check"])
e2e(["weld.spec.js"])
print("GATE PASS: E2E-WEB")
