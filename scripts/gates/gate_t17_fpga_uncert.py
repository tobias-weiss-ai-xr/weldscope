"""Gate UNCERT: uncertainty bands over clock, rate and latency."""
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
need((crate / "src/uncertainty.rs").is_file(), "crates/fpgasim/src/uncertainty.rs is missing")
u = read("crates/fpgasim/src/uncertainty.rs")
lib = read("crates/fpgasim/src/lib.rs")
for item in ("pub struct UncertaintyReport", "pub fn bands", "low", "high", "effective_rate"):
    need(item in u or item in lib, f"uncertainty module must expose {item}")

try:
    subprocess.run(["cargo", "test", "-q", "-p", "fpgasim"], check=True,
                   stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
except subprocess.CalledProcessError as e:
    fail("cargo test failed:\n" + (e.stdout or "")[-1200:])

print("GATE PASS: UNCERT")
