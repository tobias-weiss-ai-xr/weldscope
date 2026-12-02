"""Gate POST: adapter that turns simulated spectra into depth profiles for downstream steps."""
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
need((crate / "src/post.rs").is_file(), "crates/fpgasim/src/post.rs is missing")
post = read("crates/fpgasim/src/post.rs")
lib = read("crates/fpgasim/src/lib.rs")

for item in ("pub struct DepthProfile", "pub fn depth_profile", "peak_bin", "peak_amp", "bins"):
    need(item in post or item in lib, f"post-processing adapter must expose {item}")

need("intensity" in post.lower() or "percentile" in post.lower(),
     "post-processing must use an intensity/percentile extraction rule")

try:
    subprocess.run(["cargo", "test", "-q", "-p", "fpgasim"], check=True,
                   stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
except subprocess.CalledProcessError as e:
    fail("cargo test failed:\n" + (e.stdout or "")[-1200:])

doc = read("docs/design-fpga-ai.md")
need("post-processing" in doc.lower(), "doc must describe the post-processing adapter")
need("not silicon" in doc.lower(), "doc must keep the simulation-not-silicon disclaimer")

print("GATE PASS: POST")
