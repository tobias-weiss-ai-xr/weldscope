"""Gate LEAN: structural verification of the FFT mesh model in Lean 4.

Scope is deliberately narrow: the cost arithmetic and the confluence lemma
(disjoint local updates commute). It does not verify floating-point FFT
correctness; the realfft golden in Rust does that.
"""
import re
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


proof = REPO / "proofs/fft_mesh.lean"
need(proof.is_file(), "proofs/fft_mesh.lean is missing")

text = read("proofs/fft_mesh.lean")
need("sorry" not in text and "admit" not in text, "proof must be complete (no sorry/admit)")
for fact in ("butterflies = 11264", "macs = 45056", "dsp = 64"):
    need(fact in text, f"proof must state {fact}")
need("upd_comm" in text, "proof must contain the confluence lemma upd_comm")
need("upd_local" in text, "proof must contain the locality lemma upd_local")

try:
    subprocess.run(["lean", str(proof)], check=True,
                   stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
except FileNotFoundError:
    fail("lean is not installed")
except subprocess.CalledProcessError as e:
    fail("lean proof failed:\n" + (e.stdout or "")[-1200:])

doc = read("docs/design-fpga-ai.md")
need("Lean" in doc, "doc must discuss Lean verification")
need("confluence" in doc.lower(), "doc must describe the confluence scope")
need("not verify" in doc.lower() or "does not verify" in doc.lower(),
     "doc must state the Lean scope honestly")

print("GATE PASS: LEAN")
