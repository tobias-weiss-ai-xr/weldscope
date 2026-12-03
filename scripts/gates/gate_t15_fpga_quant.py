"""Gate QUANT: fixed-point FFT path with golden comparison."""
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
need((crate / "src/quant.rs").is_file(), "crates/fpgasim/src/quant.rs is missing")
q = read("crates/fpgasim/src/quant.rs")
lib = read("crates/fpgasim/src/lib.rs")
for item in ("pub fn fixed_fft", "quantization_error", "i16", "i32", "max_abs_error"):
    need(item in q or item in lib, f"quant module must expose {item}")

try:
    subprocess.run(["cargo", "test", "-q", "-p", "fpgasim"], check=True,
                   stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
except subprocess.CalledProcessError as e:
    fail("cargo test failed:\n" + (e.stdout or "")[-1200:])

print("GATE PASS: QUANT")
