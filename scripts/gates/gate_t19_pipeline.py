"""Gate PIPELINE: sensor -> FPGA -> API -> downstream chain, end to end."""
import json
import subprocess
import sys
from pathlib import Path

REPO = Path.cwd()
sys.stdout.reconfigure(encoding="utf-8", errors="replace")
sys.stderr.reconfigure(encoding="utf-8", errors="replace")


def fail(msg):
    print("GATE FAIL: " + msg, flush=True)
    sys.exit(1)


def need(cond, msg):
    if not cond:
        fail(msg)


def read(p):
    return (REPO / p).read_text(encoding="utf-8", errors="replace")


need((REPO / "crates/pipeline/Cargo.toml").is_file(), "crates/pipeline/Cargo.toml is missing")
need((REPO / "crates/pipeline/src/lib.rs").is_file(), "crates/pipeline/src/lib.rs is missing")
root = read("Cargo.toml")
need("crates/pipeline" in root, "workspace must include crates/pipeline")
lib = read("crates/pipeline/src/lib.rs")
for item in ("pub fn run_pipeline", "pub struct PipelineReport", "sensor", "fpga", "api",
             "queue", "drops", "meets_rate"):
    need(item in lib, f"pipeline lib must expose {item}")

try:
    subprocess.run(["cargo", "test", "-q", "-p", "pipeline"], check=True,
                   stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
except subprocess.CalledProcessError as e:
    fail("cargo test failed:\n" + (e.stdout or "")[-1200:])

try:
    out = subprocess.run(["cargo", "run", "-q", "-p", "pipeline", "--bin", "pipeline", "--", "--report"],
                         check=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True).stdout
except subprocess.CalledProcessError as e:
    fail("pipeline report failed:\n" + (e.stdout or "")[-1200:])
line = [l for l in out.splitlines() if l.strip().startswith("{")][-1]
r = json.loads(line)
need("frames" in r and r["frames"] > 0, "report must contain frames")
need("drops" in r, "report must contain drops")
need("meets_rate" in r, "report must contain meets_rate")

try:
    sweep_out = subprocess.run(
        ["cargo", "run", "-q", "-p", "pipeline", "--bin", "pipeline", "--", "--api-sweep"],
        check=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True).stdout
except subprocess.CalledProcessError as e:
    fail("api sweep failed: " + (e.stdout or "")[-1200:])
sweep = json.loads([l for l in sweep_out.splitlines() if l.strip().startswith("{")][-1])
need(len(sweep["rows"]) >= 10, "api sweep must have at least 10 rows")
need(sweep["rows"][0]["api_latency_us"] == 0.0, "sweep must include the 0 us lower bound")
need(sweep["rows"][-1]["api_latency_us"] == 50_000.0,
     "sweep must end at the 50 ms LAN HTTP assumption")
need(max(r["api_latency_us"] for r in sweep["rows"]) <= 50_000.0,
     "sweep must use sound values, not a 1 s stunt")
need(all("why" in r for r in sweep["rows"]), "every row must say why its value was chosen")
by = {r["api_latency_us"]: r for r in sweep["rows"]}
need(by[3.8]["meets_rate"], "3.8 us is the 250 kHz threshold and must meet")
need(not by[4.0]["meets_rate"], "4 us must just fail the 4 us period")
need(by[4.0]["drops"] > 0, "4 us must drop frames")
need(any(r["meets_rate"] for r in sweep["rows"]), "some API costs must meet the period")
need(any(not r["meets_rate"] for r in sweep["rows"]), "some API costs must miss the period")
need(by[10.0]["drops"] > by[4.0]["drops"], "a 10 us hop must drop more than 4 us")
need(not by[20_000.0]["meets_rate"], "20 ms LAN HTTP must fail the 250 kHz period")
need(not by[50_000.0]["meets_rate"], "50 ms LAN HTTP must fail the 250 kHz period")
need(by[20_000.0]["max_rate_hz"] < 100.0, "20 ms HTTP must cap below 100 Hz")
need(by[50_000.0]["max_rate_hz"] < 50.0, "50 ms HTTP must cap below 50 Hz")

doc = read("docs/design-fpga-ai.md")
need("whole chain" in doc.lower() or "pipeline" in doc.lower(),
     "doc must describe the whole-chain pipeline")
need("api-cost ablation" in doc.lower(), "doc must describe the API-cost ablation")

print("GATE PASS: PIPELINE")
