"""Gate SIM-REALISM: surface/secondary reflections, detector noise, spatter scenario, confidence KPIs."""
import json
import subprocess
from _common import *

for f in ("crates/sim/src/lib.rs", "crates/pipeline/src/lib.rs",
          "config/scenarios/spatter.json", "docs/design-fpga-ai.md"):
    need(exists(f), f"{f} missing")

plant_src = "".join(rs_files("crates/sim"))
for term in ("surface", "secondary", "detector_noise", "measurement_gain"):
    need(term in plant_src, f"crates/sim must implement '{term}'")

sc = load("config/scenarios/spatter.json")
dists = sc.get("disturbances", [])
need(dists and any(d.get("kind") in ("spatter", "instability") for d in dists),
     "config/scenarios/spatter.json must carry a spatter/instability disturbance")

cargo("test", "-q", "-p", "sim", "-p", "pipeline", "-p", "chain")

def e2e(*args):
    cmd = ["cargo", "run", "-q", "-p", "pipeline", "--bin", "e2e", "--", *args, "--report"]
    print("+ " + " ".join(cmd), flush=True)
    proc = subprocess.run(cmd, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True,
                          encoding="utf-8", errors="replace")
    need(proc.returncode == 0, "e2e binary failed:\n" + proc.stdout[-1500:])
    lines = [l for l in proc.stdout.splitlines() if l.strip().startswith("{")]
    need(lines, "e2e --report must print a JSON object; got:\n" + proc.stdout[-800:])
    r = json.loads(lines[-1])
    need("not a weld recipe" in r.get("disclaimer", "").lower(),
         "report disclaimer must say 'not a weld recipe'")
    need(r.get("kpis") and r.get("sources"), "report needs kpis and sources")
    return r

r = e2e("--scenario", "spatter", "--controller", "p")
need("mean_confidence" in r["kpis"], "spatter report needs kpis.mean_confidence")
need(0.0 <= r["kpis"]["mean_confidence"] <= 1.0,
     f"mean_confidence must be in 0..1, got {r['kpis']['mean_confidence']}")
need(r["kpis"]["mean_confidence"] < 1.0,
     "spatter must not report perfect confidence on every classified window")
need(r["kpis"].get("verdict") in ("pass", "scrap"), "verdict must be pass or scrap")

doc = read("docs/design-fpga-ai.md").lower()
for term in ("surface reflection", "secondary reflection", "detector noise",
             "spatter", "confidence"):
    need(term in doc, f"docs/design-fpga-ai.md must discuss '{term}'")

print("GATE PASS: SIM-REALISM")
