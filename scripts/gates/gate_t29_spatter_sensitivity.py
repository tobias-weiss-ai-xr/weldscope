"""Gate SPATTER-SENSITIVITY: spatter amplitude/frequency bands, not one fixed excursion."""
import json
import subprocess
from _common import *

for f in ("crates/pipeline/src/closed_loop.rs", "crates/pipeline/src/bin/e2e.rs",
          "docs/design-fpga-ai.md"):
    need(exists(f), f"{f} missing")

src = read("crates/pipeline/src/closed_loop.rs")
need("run_spatter_trials" in src, "pipeline must expose run_spatter_trials")
need("SpatterTrialSummary" in src, "pipeline must expose SpatterTrialSummary")
e2e_src = read("crates/pipeline/src/bin/e2e.rs")
need("--spatter-trials" in e2e_src, "e2e must expose --spatter-trials")
need("--spatter-seed" in e2e_src, "e2e must expose --spatter-seed")

cargo("test", "-q", "-p", "pipeline")

cmd = ["cargo", "run", "-q", "-p", "pipeline", "--bin", "e2e", "--",
       "--scenario", "spatter", "--controller", "p",
       "--spatter-trials", "3", "--spatter-seed", "17", "--report"]
print("+ " + " ".join(cmd), flush=True)
proc = subprocess.run(cmd, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                      text=True, encoding="utf-8", errors="replace")
need(proc.returncode == 0, "spatter trials failed:\n" + proc.stdout[-1500:])
lines = [l for l in proc.stdout.splitlines() if l.strip().startswith("{")]
need(lines, "spatter trials printed no JSON")
r = json.loads(lines[-1])
for key in ("trials", "rows", "mean_confidence", "min_confidence",
            "max_confidence", "mean_in_tolerance_frac"):
    need(key in r, f"spatter report missing '{key}'")
need(r["trials"] == 3 and len(r["rows"]) == 3, "three spatter trials")
for row in r["rows"]:
    for key in ("amp_um", "freq_hz", "mean_confidence", "in_tolerance_frac"):
        need(key in row, f"spatter row missing '{key}'")
need(row["amp_um"] > 0.0 and row["freq_hz"] > 0.0, "spatter amount must stay positive")
need(0.0 <= r["min_confidence"] <= r["mean_confidence"] <= r["max_confidence"] < 1.0,
     "spatter confidence range must stay below 1.0")
need(r["pass"] + r["scrap"] == r["trials"], "every spatter trial has a verdict")

doc = read("docs/design-fpga-ai.md").lower()
for term in ("spatter", "amplitude", "frequency", "sensitivity"):
    need(term in doc, f"docs/design-fpga-ai.md must discuss '{term}'")

print("GATE PASS: SPATTER-SENSITIVITY")
