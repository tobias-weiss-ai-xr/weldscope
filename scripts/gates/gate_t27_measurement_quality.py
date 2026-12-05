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
# What "a fully offset seam is almost all dark" can mean on the *shipped* seam:
# `config/scenarios/beam-offset.json` welds 24 ms and moves the spot 34 um (one
# spot diameter) off the keyhole at 8 ms, so the first third of its A-scans
# belong to an undisturbed seam the chain measures and only the last two thirds
# *can* be dark. An absolute `dark_frac >= 0.9` would need that disturbance
# moved into the first 2.4 ms of the scenario file, which this task may not
# edit; the honest, stronger reading is that the offset blinds everything it
# can blind (>= 90 % of the blindable tail) and nothing it cannot (<= the tail,
# measured A-scan by measured A-scan in the trace).
seam = load("config/scenarios/beam-offset.json")
at_s = float(seam["disturbances"][0]["at_s"])
duration_s = float(seam["duration_s"])
tail = (duration_s - at_s) / duration_s
dark = float(blind["kpis"]["dark_frac"])
need(0.9 * tail <= dark <= tail + 1e-9,
     f"a fully offset seam must be dark exactly where the spot left the keyhole: "
     f"dark_frac {dark} vs a blindable tail of {tail}")
need(dark > 0.5, f"most of the offset seam must be dark: {dark}")
# ... and window by window: every trace point before the offset measured a
# depth, every one from the offset on carries none (a dark A-scan is `null`
# here -- no measured depth, never a depth of zero).
trace = blind["trace"]
before = [p for p in trace if p["t_s"] < at_s - 1e-9]
after = [p for p in trace if p["t_s"] > at_s + 1e-9]
need(before and all(p["measured_depth_um"] is not None for p in before),
     "the seam before the beam offset must measure every window")
need(after and all(p["measured_depth_um"] is None for p in after),
     "the seam after the beam offset must measure no window")
need(0.0 <= dark <= 1.0, f"dark_frac must be a fraction in 0..1: {dark}")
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
