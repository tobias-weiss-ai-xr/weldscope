"""Gate NATURAL-VARIABILITY: stochastic sensor trials, not one deterministic KPI."""
import json
import subprocess
from _common import *

for f in ("crates/pipeline/src/closed_loop.rs", "crates/pipeline/src/bin/e2e.rs",
          "docs/design-fpga-ai.md"):
    need(exists(f), f"{f} missing")

pipe_src = read("crates/pipeline/src/closed_loop.rs")
need("run_natural_trials" in pipe_src, "pipeline must expose run_natural_trials")
need("NaturalTrialSummary" in pipe_src, "pipeline must expose NaturalTrialSummary")
e2e_src = read("crates/pipeline/src/bin/e2e.rs")
need("--natural-trials" in e2e_src, "e2e must expose --natural-trials")
need("--natural-seed" in e2e_src, "e2e must expose --natural-seed")

cargo("test", "-q", "-p", "pipeline")

cmd = [
    "cargo", "run", "-q", "-p", "pipeline", "--bin", "e2e", "--",
    "--scenario", "spatter", "--controller", "p",
    "--natural-trials", "3", "--natural-seed", "17", "--report",
]
print("+ " + " ".join(cmd), flush=True)
proc = subprocess.run(cmd, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True,
                      encoding="utf-8", errors="replace")
need(proc.returncode == 0, "natural-variability e2e failed:\n" + proc.stdout[-1500:])
lines = [l for l in proc.stdout.splitlines() if l.strip().startswith("{")]
need(lines, "e2e --report must print a JSON object; got:\n" + proc.stdout[-800:])
r = json.loads(lines[-1])
for key in ("trials", "pass", "scrap", "rows", "mean_confidence",
            "min_confidence", "max_confidence", "mean_in_tolerance_frac"):
    need(key in r, f"natural report missing '{key}'")
need(r["trials"] == 3, f"trials must be 3, got {r['trials']}")
need(len(r["rows"]) == 3, f"rows must be 3, got {len(r['rows'])}")
need(0.0 <= r["min_confidence"] <= r["mean_confidence"] <= r["max_confidence"] <= 1.0,
     "confidence range must be 0..1 and ordered")
need(r["max_confidence"] < 1.0, f"spatter must not become certain: {r['max_confidence']}")
need(r["pass"] + r["scrap"] == r["trials"], "every trial must have a verdict")
need("not a weld recipe" in r.get("disclaimer", "").lower(), "disclaimer must say 'not a weld recipe'")

doc = read("docs/design-fpga-ai.md").lower()
for term in ("natural-variability", "distribution", "seed", "detector floor"):
    need(term in doc, f"docs/design-fpga-ai.md must discuss '{term}'")

print("GATE PASS: NATURAL-VARIABILITY")
