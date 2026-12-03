"""Gate CONTROL: closed-loop depth -> control action simulation."""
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
need((crate / "src/control.rs").is_file(), "crates/fpgasim/src/control.rs is missing")
c = read("crates/fpgasim/src/control.rs")
lib = read("crates/fpgasim/src/lib.rs")
for item in ("pub struct ControlAction", "pub fn step", "laser_power", "speed", "defect"):
    need(item in c or item in lib, f"control module must expose {item}")

try:
    subprocess.run(["cargo", "test", "-q", "-p", "fpgasim"], check=True,
                   stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
except subprocess.CalledProcessError as e:
    fail("cargo test failed:\n" + (e.stdout or "")[-1200:])

doc = read("docs/design-fpga-ai.md")
need("closed-loop" in doc.lower(), "doc must describe closed-loop control")

print("GATE PASS: CONTROL")
