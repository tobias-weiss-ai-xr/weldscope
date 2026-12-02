"""Gate CONFIG: parameterised, production-ready simulation API."""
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


crate = REPO / "crates/fpgasim"
need((crate / "src/lib.rs").is_file(), "crates/fpgasim/src/lib.rs is missing")
lib = read("crates/fpgasim/src/lib.rs")
for item in ("pub struct SimConfig", "pub fn simulate", "pub struct SimReport",
             "rate_hz", "dsp_per_tile", "clock_hz"):
    need(item in lib, f"lib.rs must expose {item}")

# Existing dependencies only.
deps = []
in_deps = False
for line in read("crates/fpgasim/Cargo.toml").splitlines():
    if line.startswith("[dependencies]"):
        in_deps = True
    elif line.startswith("["):
        in_deps = False
    elif in_deps and line.strip():
        deps.append(line.split("=")[0].strip())
allowed = {"realfft", "num-complex", "serde_json"}
need(set(deps) <= allowed, f"new dependency: {set(deps) - allowed}")

try:
    subprocess.run(["cargo", "test", "-q", "-p", "fpgasim"], check=True,
                   stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
except subprocess.CalledProcessError as e:
    fail("cargo test failed:\n" + (e.stdout or "")[-1200:])

try:
    out = subprocess.run(["cargo", "run", "-q", "-p", "fpgasim", "--bin", "fpgasim", "--", "--report"],
                         check=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True).stdout
except subprocess.CalledProcessError as e:
    fail("report failed:\n" + (e.stdout or "")[-1200:])

line = [l for l in out.splitlines() if l.strip().startswith("{")][-1]
r = json.loads(line)
for key in ("butterflies", "tiles", "clocks", "latency_clocks", "dsp",
            "deterministic", "max_abs_error", "schedule_variants", "rates"):
    need(key in r, f"report missing {key}")
need(r["butterflies"] == 11264, f"butterflies must be 11264, got {r['butterflies']}")
need(r["tiles"] == 16, f"tiles must be 16, got {r['tiles']}")
need(r["deterministic"] is True, "schedule must be deterministic")
need(r["max_abs_error"] <= 1e-4, f"golden error too large: {r['max_abs_error']}")
rates = {row["rate_hz"] for row in r["rates"]}
need({250000, 312000} <= rates, f"rates missing anchors: {rates}")

print("GATE PASS: CONFIG")
