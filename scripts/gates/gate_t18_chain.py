"""Gate CHAIN: end-to-end FFT -> depth -> features -> AI -> control simulation."""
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


need((REPO / "crates/chain/Cargo.toml").is_file(), "crates/chain/Cargo.toml is missing")
need((REPO / "crates/chain/src/lib.rs").is_file(), "crates/chain/src/lib.rs is missing")
root = read("Cargo.toml")
need("crates/chain" in root, "workspace must include crates/chain")
lib = read("crates/chain/src/lib.rs")
for item in ("pub fn run_chain", "pub struct ChainStep", "features", "class", "confidence", "control"):
    need(item in lib, f"chain lib must expose {item}")

try:
    subprocess.run(["cargo", "test", "-q", "-p", "chain"], check=True,
                   stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
except subprocess.CalledProcessError as e:
    fail("cargo test failed:\n" + (e.stdout or "")[-1200:])

try:
    out = subprocess.run(["cargo", "run", "-q", "-p", "chain", "--bin", "chain", "--", "--report"],
                         check=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True).stdout
except subprocess.CalledProcessError as e:
    fail("chain report failed:\n" + (e.stdout or "")[-1200:])
line = [l for l in out.splitlines() if l.strip().startswith("{")][-1]
r = json.loads(line)
need("steps" in r and len(r["steps"]) > 0, "report must contain chain steps")
need("class" in r["steps"][0], "step must contain class")
need("confidence" in r["steps"][0], "step must contain confidence")

doc = read("docs/design-fpga-ai.md")
need("downstream chain" in doc.lower() or "chain simulation" in doc.lower(),
     "doc must describe the downstream chain simulation")

print("GATE PASS: CHAIN")
