"""Gate AREA: calibrated resource/area model grounded in published FFT synthesis."""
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
need((crate / "src/area.rs").is_file(), "crates/fpgasim/src/area.rs is missing")
area = read("crates/fpgasim/src/area.rs")
lib = read("crates/fpgasim/src/lib.rs")

for item in ("pub struct AreaEstimate", "pub fn estimate", "dsp", "bram36", "lut", "ff"):
    need(item in area or item in lib, f"area model must expose {item}")

# Grounded calibration rows from AMD Xilinx FFT v9.1 Out-of-Context table.
for value in ("3329", "5690", "32", "8192", "5009", "9510", "50"):
    need(value in area, f"calibration constant {value} missing")

need("band" in area.lower() or "uncertainty" in area.lower(),
     "area model must report an uncertainty band")

try:
    subprocess.run(["cargo", "test", "-q", "-p", "fpgasim"], check=True,
                   stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
except subprocess.CalledProcessError as e:
    fail("cargo test failed:\n" + (e.stdout or "")[-1200:])

print("GATE PASS: AREA")
