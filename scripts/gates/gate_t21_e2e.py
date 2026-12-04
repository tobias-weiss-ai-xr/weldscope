"""Gate E2E: reactive plant + battery joint + closed loop on one seam (G1-G3, provenance).

G1  closed loop holds the depth window where the open loop does not (thickness step)
G2  Cu->Al drives the P controller into saturation at some point and the run completes
G3  the FPGA loop latency (6.86 us -> 0) changes no KPI; a 50 ms software loop does
"""
import json
import subprocess
from _common import *

cargo("test", "-q", "-p", "sim", "-p", "pipeline")
need(exists("crates/pipeline/src/bin/e2e.rs"), "crates/pipeline/src/bin/e2e.rs missing")
need(len(list(path("config/scenarios").glob("*.json"))) >= 5, "need >= 5 scenarios in config/scenarios/")
need(len(list(path("config/joints").glob("*.json"))) >= 2, "need >= 2 joints in config/joints/")
need("crates/pipeline" in read("Cargo.toml"), "workspace must include crates/pipeline")
plant_src = "".join(read(f) for f in rs_files("crates/sim"))
need("sources.json" in plant_src, "crates/sim must read its plant constants from config/sources.json (fail closed)")


def e2e(*args):
    cmd = ["cargo", "run", "-q", "-p", "pipeline", "--bin", "e2e", "--", *args, "--report"]
    print("+ " + " ".join(cmd), flush=True)
    proc = subprocess.run(cmd, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True,
                          encoding="utf-8", errors="replace")
    need(proc.returncode == 0, "e2e binary failed:\n" + proc.stdout[-1500:])
    lines = [l for l in proc.stdout.splitlines() if l.strip().startswith("{")]
    need(lines, "e2e --report must print a JSON object; got:\n" + proc.stdout[-800:])
    r = json.loads(lines[-1])
    need("not a weld recipe" in r.get("disclaimer", "").lower(), "report disclaimer must say 'not a weld recipe'")
    if "trials" in r:
        need(r.get("trials") > 0 and r.get("rows") and r.get("sources"),
             "HTTP report needs trials, rows and sources")
    else:
        need(r.get("samples") and r.get("kpis") and r.get("sources"),
             "report needs samples, kpis and sources")
    return r


closed = e2e("--scenario", "thickness-step", "--controller", "p")
open_loop = e2e("--scenario", "thickness-step", "--controller", "open")
need(closed["kpis"]["in_tolerance_frac"] > open_loop["kpis"]["in_tolerance_frac"],
     f"G1: closed loop ({closed['kpis']['in_tolerance_frac']:.3f}) must beat open loop "
     f"({open_loop['kpis']['in_tolerance_frac']:.3f}) on the thickness step")
need(open_loop["kpis"]["in_tolerance_frac"] < 1.0, "G1: the thickness step must actually hurt the open loop")

zero = e2e("--scenario", "thickness-step", "--controller", "p", "--loop-latency-us", "0")
need(zero["kpis"] == closed["kpis"], "G3: an FPGA loop latency of 0 us must change no KPI")
slow = e2e("--scenario", "thickness-step", "--controller", "p", "--loop-latency-us", "50000")
need(slow["kpis"] != closed["kpis"], "a 50 ms loop latency must change the KPIs (the latency knob must be live)")

http = e2e("--scenario", "thickness-step", "--controller", "p",
           "--http-min-ms", "20", "--http-max-ms", "50",
           "--http-drop", "0.05", "--http-noise-um", "20",
           "--http-power-offset-w", "10", "--trials", "5", "--seed", "7")
need(http["scrap_frac"] > 0.5, "LAN HTTP must scrap most trials")
need(http["blow_through_frac"] > 0.0, "LAN HTTP must produce blow-through trials")
need(http["drop_frac"] > 0.0, "LAN HTTP must drop some actions")
need(20.0 <= http["latency_ms_min"] and http["latency_ms_max"] <= 50.0,
     "HTTP latency draws must stay in 20..50 ms")

cual = e2e("--scenario", "cu-to-al", "--controller", "p")
need(cual["kpis"].get("saturation_frac", 0) > 0, "G2: Cu->Al must drive the controller into saturation somewhere")
need(cual["kpis"].get("verdict") in ("pass", "scrap"), "verdict must be pass or scrap")

ledger = load("config/sources.json")
known = {str(e.get("doi", "")).lower().replace("https://doi.org/", "") for e in ledger["entries"].values()}
for d in closed["sources"]:
    need(d.lower().replace("https://doi.org/", "") in known, f"report cites {d} which is not in config/sources.json")

doc = read("docs/design-fpga-ai.md").lower()
for term in ("plant", "battery", "not a weld recipe", "molten metal", "closed loop", "thickness step",
             "http", "monte carlo", "drop"):
    need(term in doc, f"docs/design-fpga-ai.md must discuss '{term}'")
need("sources.json" in doc, "docs/design-fpga-ai.md must point at config/sources.json")
print("GATE PASS: E2E")
