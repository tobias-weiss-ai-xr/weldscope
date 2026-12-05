"""Gate MEASUREMENT-QUALITY: expose the fraction of A-scans with no measured depth."""
import json
import subprocess
import sys
from _common import *

for f in ("crates/pipeline/src/closed_loop.rs", "docs/design-fpga-ai.md",
          "web/report/report.js", "web/report/data.json"):
    need(exists(f), f"{f} missing")

src = read("crates/pipeline/src/closed_loop.rs")
need("dark_frac" in src, "ClosedLoopReport must expose dark_frac")
need('"dark_frac"' in src, "kpis() must publish dark_frac")

cargo("test", "-q", "-p", "pipeline")

def e2e(name, controller="p"):
    cmd = ["cargo", "run", "-q", "-p", "pipeline", "--bin", "e2e", "--",
           "--scenario", name, "--controller", controller, "--report"]
    print("+ " + " ".join(cmd), flush=True)
    proc = subprocess.run(cmd, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                          text=True, encoding="utf-8", errors="replace")
    need(proc.returncode == 0, f"e2e {name} failed:\n" + proc.stdout[-1500:])
    lines = [l for l in proc.stdout.splitlines() if l.strip().startswith("{")]
    need(lines, f"e2e {name} printed no JSON")
    return json.loads(lines[-1])

blind = e2e("beam-offset")
need("dark_frac" in blind["kpis"], "beam-offset report missing dark_frac")
need(blind["kpis"]["dark_frac"] >= 0.9,
     f"a fully offset seam must be almost all dark: {blind['kpis']['dark_frac']}")
bright = e2e("thickness-step")
need(bright["kpis"]["dark_frac"] == 0.0,
     f"an undisturbed seam must measure every A-scan: {bright['kpis']['dark_frac']}")

js = read("web/report/report.js")
need("dark_frac" in js, "report.js must render dark_frac")
page = read("web/report/index.html").lower()
need("dark" in page or "no measured depth" in page,
     "report page must explain the dark fraction / no-measured-depth KPI")

doc = read("docs/design-fpga-ai.md").lower()
for term in ("dark_frac", "no measured depth", "measurement"):
    need(term in doc, f"docs/design-fpga-ai.md must discuss '{term}'")

run([sys.executable, "scripts/report/build_report.py", "--check"], timeout=3600)
data = load("web/report/data.json")
for s in data["scenarios"]:
    need("dark_frac" in s["kpis"], f"scenario {s['name']} data missing dark_frac")
print("GATE PASS: MEASUREMENT-QUALITY")
