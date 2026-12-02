"""Gate FPGASIM: Frostbite-style tile-mesh FFT simulation, contract-verified.

Checks that a `crates/fpgasim` simulation exists, that it reproduces the
realfft R2C golden within tolerance, that its schedule is deterministic across
tile/steal orders (confluence), and that its reported timing/resources stay
inside the stated physical limits (250 kHz, 4 us frame, 600 MHz clock, 900
DSP48, 512 MS/s ADC).
"""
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
need(crate.is_dir(), "crates/fpgasim is missing")
need((crate / "src/lib.rs").is_file(), "crates/fpgasim/src/lib.rs is missing")
need((crate / "Cargo.toml").is_file(), "crates/fpgasim/Cargo.toml is missing")

toml = read("crates/fpgasim/Cargo.toml")
need("fpgasim" in toml, "crate name must be fpgasim")
allowed = {"realfft", "num-complex", "serde", "serde_json", "rand", "rand_distr"}
deps = []
for line in toml.splitlines():
    line = line.strip()
    if line.startswith(("realfft", "num-complex", "serde", "serde_json", "rand", "rand_distr")):
        deps.append(line.split()[0].split(".")[0])
need(set(deps) <= allowed, f"new dependency outside the workspace set: {set(deps) - allowed}")

# crate must be a workspace member
need("fpgasim" in read("Cargo.toml"), "fpgasim is not a workspace member")

# tests
try:
    subprocess.run(["cargo", "test", "-q", "-p", "fpgasim"], check=True,
                   stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
except subprocess.CalledProcessError as e:
    fail("cargo test -p fpgasim failed:\n" + (e.stdout or "")[-1200:])

# simulation report
try:
    out = subprocess.check_output(
        ["cargo", "run", "-q", "-p", "fpgasim", "--bin", "fpgasim", "--", "--report"], text=True)
except subprocess.CalledProcessError as e:
    fail("cargo run -p fpgasim -- --report failed:\n" + str(e)[-1200:])

line = out.strip().splitlines()[-1]
try:
    r = json.loads(line)
except Exception:
    fail("report is not the last-line JSON object: " + line[:200])

for key in ("butterflies", "tiles", "clocks", "latency_clocks",
            "dsp", "deterministic", "max_abs_error", "schedule_variants", "rates"):
    need(key in r, f"report missing {key}")

need(r["butterflies"] == 11264, f"butterflies must be 11264, got {r['butterflies']}")
need(r["tiles"] == 16, f"tiles must be 16, got {r['tiles']}")
need(r["deterministic"] is True, "schedule must be deterministic across variants")
need(r["schedule_variants"] >= 2, "at least two schedule variants must be compared")
need(r["max_abs_error"] <= 1e-4, f"golden agreement too weak: {r['max_abs_error']}")
need(r["dsp"] <= 900, f"DSP estimate above 900: {r['dsp']}")
need(r["clocks"] > 0 and r["latency_clocks"] > 0, "clock counts must be positive")

rates = r["rates"]
need(isinstance(rates, list) and len(rates) >= 2, "report must cover at least two rates")
for row in rates:
    need(row.get("rate_hz") in (250000, 312000),
         f"unexpected rate: {row.get('rate_hz')}")
    need(row.get("throughput_ascans_per_s", 0) >= row["rate_hz"],
         f"throughput below {row['rate_hz']} Hz")
    need(row.get("latency_us", 99) <= 4.0,
         f"latency above 4 us at {row['rate_hz']} Hz: {row.get('latency_us')}")

# docs must describe the simulation honestly
doc = read("docs/design-fpga-ai.md")
need("Frostbite" in doc, "doc must reference Frostbite")
need("mesh simulation" in doc.lower(), "doc must describe the mesh simulation")
need("not silicon" in doc.lower() or "not a synthesis" in doc.lower(),
     "doc must state the simulation is not silicon/synthesis")

print("GATE PASS: FPGASIM")
