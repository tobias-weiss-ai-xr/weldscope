"""Gate NET/POWER: tile-network routing and activity-based power model."""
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
for f in ("src/network.rs", "src/power.rs"):
    need((crate / f).is_file(), f"crates/fpgasim/{f} is missing")

net = read("crates/fpgasim/src/network.rs")
powr = read("crates/fpgasim/src/power.rs")
lib = read("crates/fpgasim/src/lib.rs")

for item in ("pub struct NetworkStats", "pub fn analyze", "hops", "conflicts", "max_hops"):
    need(item in net or item in lib, f"network model must expose {item}")
for item in ("pub struct PowerEstimate", "pub fn estimate", "dsp_multiplies", "bram_reads",
             "network_hops", "total_units"):
    need(item in powr or item in lib, f"power model must expose {item}")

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
need("network" in r, "report must include network stats")
need("power" in r, "report must include power stats")
need(r["network"]["hops"] > 0, "network hops must be counted")
need(r["power"]["total_units"] > 0, "power units must be counted")

doc = read("docs/design-fpga-ai.md")
for word in ("routing", "power", "tile network"):
    need(word in doc.lower(), f"doc must mention {word}")
need("model, not silicon" in doc.lower() or "not silicon" in doc.lower(),
     "doc must keep the model-not-silicon disclaimer")

print("GATE PASS: NET/POWER")
