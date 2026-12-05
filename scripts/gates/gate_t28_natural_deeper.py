"""Gate NATURAL-DEEPER: natural trials vary reflector and detector bands, not only seed."""
import json
import subprocess
import sys
from _common import *

for f in ("crates/pipeline/src/closed_loop.rs", "crates/pipeline/src/bin/e2e.rs",
          "docs/design-fpga-ai.md", "web/report/data.json"):
    need(exists(f), f"{f} missing")

src = read("crates/pipeline/src/closed_loop.rs")
need("run_natural_trials" in src, "pipeline must expose run_natural_trials")
need("surface_amp" in src and "secondary_amp" in src,
     "natural trials must vary surface_amp and secondary_amp, not only detector noise")

cargo("test", "-q", "-p", "pipeline")

cmd = ["cargo", "run", "-q", "-p", "pipeline", "--bin", "e2e", "--",
       "--scenario", "spatter", "--controller", "p",
       "--natural-trials", "3", "--natural-seed", "17", "--report"]
print("+ " + " ".join(cmd), flush=True)
proc = subprocess.run(cmd, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                      text=True, encoding="utf-8", errors="replace")
need(proc.returncode == 0, "natural e2e failed:\n" + proc.stdout[-1500:])
lines = [l for l in proc.stdout.splitlines() if l.strip().startswith("{")]
need(lines, "natural e2e printed no JSON")
r = json.loads(lines[-1])
for row in r["rows"]:
    for key in ("surface_amp", "secondary_amp", "detector_noise_amp"):
        need(key in row, f"natural row missing '{key}'")
    need(0.0 <= row["surface_amp"] <= 0.5, f"surface band: {row['surface_amp']}")
    need(0.0 <= row["secondary_amp"] <= 0.3, f"secondary band: {row['secondary_amp']}")
    need(row["detector_noise_amp"] > 0.0, "detector floor must stay on")
need(r["trials"] == 3 and len(r["rows"]) == 3, "three natural trials")
need(0.0 <= r["min_confidence"] <= r["mean_confidence"] <= r["max_confidence"] <= 1.0,
     "confidence range invalid")

doc = read("docs/design-fpga-ai.md").lower()
for term in ("surface", "secondary", "detector", "natural-variability"):
    need(term in doc, f"docs/design-fpga-ai.md must discuss '{term}'")

run([sys.executable, "scripts/report/build_report.py", "--check"], timeout=3600)
data = load("web/report/data.json")
for s in data["scenarios"]:
    n = s.get("natural")
    need(isinstance(n, dict), f"{s['name']} missing natural")
    for row in n["rows"]:
        for key in ("surface_amp", "secondary_amp", "detector_noise_amp"):
            need(key in row, f"{s['name']} natural row missing '{key}'")
print("GATE PASS: NATURAL-DEEPER")
