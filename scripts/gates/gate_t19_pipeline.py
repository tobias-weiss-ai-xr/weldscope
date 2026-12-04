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
need(sweep["rows"][0]["api_latency_us"] == 0.0, "sweep must include the 0 us extreme")
need(sweep["rows"][-1]["api_latency_us"] >= 1_000_000.0, "sweep must include a 1 s extreme")
need(any(r["meets_rate"] for r in sweep["rows"]), "some API costs must meet the period")
need(any(not r["meets_rate"] for r in sweep["rows"]), "some API costs must miss the period")
need(any(r["drops"] > 0 for r in sweep["rows"]), "a late API must drop frames")

doc = read("docs/design-fpga-ai.md")
need("whole chain" in doc.lower() or "pipeline" in doc.lower(),
     "doc must describe the whole-chain pipeline")
need("api-cost ablation" in doc.lower(), "doc must describe the API-cost ablation")

print("GATE PASS: PIPELINE")
