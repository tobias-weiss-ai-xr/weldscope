"""Gate REALISM-SENSITIVITY: focal-offset scenario + assumption-band robustness."""
import json
import subprocess
from _common import *

for f in ("config/scenarios/defocus.json", "crates/sim/src/lib.rs",
          "crates/pipeline/src/closed_loop.rs", "docs/design-fpga-ai.md"):
    need(exists(f), f"{f} missing")

plant_src = "".join(read(f) for f in rs_files("crates/sim"))
need("defocus" in plant_src.lower(), "crates/sim must implement a focal-offset/defocus path")
pipe_src = read("crates/pipeline/src/closed_loop.rs")
need("sensitivity" in pipe_src.lower() or "assumption_bands" in pipe_src.lower(),
     "crates/pipeline must carry an assumption-band sensitivity test")

sc = load("config/scenarios/defocus.json")
dists = sc.get("disturbances", [])
need(dists and any(d.get("kind") == "defocus" for d in dists),
     "config/scenarios/defocus.json must carry a 'defocus' disturbance")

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

r = e2e("--scenario", "defocus", "--controller", "p")
need("mean_confidence" in r["kpis"], "defocus report needs kpis.mean_confidence")
need(0.0 <= r["kpis"]["mean_confidence"] <= 1.0,
     f"mean_confidence must be in 0..1, got {r['kpis']['mean_confidence']}")
need(r["kpis"].get("verdict") in ("pass", "scrap"), "verdict must be pass or scrap")
need(r["kpis"].get("mean_abs_error_um") is not None, "defocus report needs mean_abs_error_um")

doc = read("docs/design-fpga-ai.md").lower()
for term in ("defocus", "sensitivity", "assumption", "focal offset"):
    need(term in doc, f"docs/design-fpga-ai.md must discuss '{term}'")

print("GATE PASS: REALISM-SENSITIVITY")
