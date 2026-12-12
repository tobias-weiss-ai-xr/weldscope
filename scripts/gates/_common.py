"""Shared helpers for the WeldScope acceptance gates (agentflow `accept` commands).

Rules, learned the hard way on Windows:
- a gate is one `python scripts/gates/<name>.py` invocation, no shell syntax;
- it runs with cwd = the task's worktree, so everything resolves from
  ``Path.cwd()``;
- it must be idempotent, because af may replay it.
"""
import functools
import http.server
import json
import os
import re
import subprocess
import sys
import threading
from pathlib import Path

REPO = Path.cwd()
# Gate output may contain file text (DOIs, units); never die on a console code page.
sys.stdout.reconfigure(encoding="utf-8", errors="replace")
sys.stderr.reconfigure(encoding="utf-8", errors="replace")
WEB = REPO / "web"
E2E = WEB / "e2e"
KNOWN_DEFECTS = {"spatter", "pore", "incomplete", "humping"}
DEMO_ASCANS = 256
CARGO_BIN = Path.home() / ".cargo" / "bin"


def fail(msg):
    print("GATE FAIL: " + msg, flush=True)
    sys.exit(1)


def need(cond, msg):
    if not cond:
        fail(msg)


def path(p):
    return REPO / p


def exists(p):
    return path(p).is_file()


def read(p):
    need(exists(p), f"{p} missing")
    return path(p).read_text(encoding="utf-8")


def load(p):
    try:
        return json.loads(read(p))
    except ValueError as ex:
        fail(f"{p} is not valid JSON: {ex}")


def cargo_target_dir():
    """Keep Windows and Linux build artifacts apart.

    A shared `target/` mixes rlibs built by different rustc versions (Chocolatey
    vs rustup, Windows vs WSL); cargo then refuses the doctest/library run with
    E0514. Per-platform target dirs make every gate and report build reproducible
    on the toolchain that actually runs it.
    """
    return REPO / "target" / ("win" if os.name == "nt" else "linux")


def run(cmd, cwd=None, env=None, timeout=2400):
    print("+ " + " ".join(cmd), flush=True)
    e = dict(os.environ)
    # rustup's toolchain carries the wasm32 target; Chocolatey's older rustc does not.
    if CARGO_BIN.is_dir():
        e["PATH"] = str(CARGO_BIN) + os.pathsep + e.get("PATH", "")
    e.setdefault("CARGO_TARGET_DIR", str(cargo_target_dir()))
    if env:
        e.update(env)
    try:
        proc = subprocess.run(cmd, cwd=str(cwd or REPO), env=e, timeout=timeout,
                              capture_output=True, text=True)
    except subprocess.TimeoutExpired:
        fail(f"timeout after {timeout}s: {' '.join(cmd)[:160]}")
    except FileNotFoundError as ex:
        fail(f"tool missing: {ex}")
    if proc.stdout:
        print(proc.stdout, end="", flush=True)
    if proc.stderr:
        print(proc.stderr, end="", file=sys.stderr, flush=True)
    need(proc.returncode == 0, f"exit {proc.returncode} from: {' '.join(cmd)[:200]}")
    return proc


def cargo(*args, timeout=2400):
    run(["cargo", *args], timeout=timeout)


def rs_files(sub):
    root = path(sub)
    files = sorted(root.rglob("*.rs")) if root.is_dir() else []
    return [str(f.relative_to(REPO)).replace("\\", "/") for f in files]


def count(pattern, *files, flags=0):
    return sum(len(re.findall(pattern, read(f), flags)) for f in files)


def doi_in_literature(doi):
    lit = read("docs/literature.md").lower()
    return doi.lower().rstrip(".,;") in lit


# Vendor/brand terms the demo must stay free of (the site is deliberately
# vendor-neutral). Assembled from fragments so a source scan for the brand
# never matches the gate's own guard list.
LEAK_TERMS = tuple("".join(p) for p in [("trump", "f"), ("vision", "line")])


def grep_leaks(*files):
    """Return the first vendor/brand leak found as `(path, line)`, or None."""
    for rel in files:
        for ln, line in enumerate(read(rel).splitlines(), 1):
            low = line.lower()
            if any(t in low for t in LEAK_TERMS):
                return (rel, ln)
    return None


def check_recipe(doc, label, physics=True):
    """A recipe is a complete SimConfig plus (optionally) a physics block."""
    need(isinstance(doc, dict), f"{label}: not a JSON object")
    for key in ("seed", "noise_amp", "dc_level", "peak_amp", "peak_width_bins",
                "depth0_bins", "osc_amp_bins", "osc_hz"):
        need(key in doc, f"{label}: SimConfig field '{key}' missing")
    defects = doc.get("defects")
    need(isinstance(defects, list) and defects, f"{label}: 'defects' must be a non-empty list")
    for d in defects:
        need(isinstance(d, list) and len(d) == 3 and d[2] in KNOWN_DEFECTS and 0 <= d[0] < d[1],
             f"{label}: bad defect window {d!r} (want [start_s, end_s, kind])")
    if not physics:
        return None
    ph = doc.get("physics")
    need(isinstance(ph, dict), f"{label}: 'physics' object missing")
    for key in ("name", "source", "ascan_rate_hz", "axial_resolution_um",
                "depth_range_mm", "wavelength_nm", "depth_bin_um"):
        need(key in ph, f"{label}: physics.{key} missing")
    need(isinstance(ph["name"], str) and ph["name"] and isinstance(ph["source"], str) and ph["source"],
         f"{label}: physics.name and physics.source must be non-empty strings")
    rate = float(ph["ascan_rate_hz"])
    need(rate > 0, f"{label}: physics.ascan_rate_hz must be positive")
    lo, hi = (float(x) for x in ph["depth_range_mm"])
    nominal_mm = float(doc["depth0_bins"]) * float(ph["depth_bin_um"]) / 1000.0
    need(lo <= nominal_mm <= hi,
         f"{label}: nominal depth {nominal_mm:.2f} mm (depth0_bins * depth_bin_um) is outside "
         f"the declared range {lo}-{hi} mm")
    span = DEMO_ASCANS / rate
    for start, end, _kind in defects:
        need(end <= span * 1.001,
             f"{label}: defect window ending at {end} s lies outside the {DEMO_ASCANS}-A-scan "
             f"demo span ({span:.6f} s at {rate:g} Hz) and would never be shown")
    return ph


class _QuietHandler(http.server.SimpleHTTPRequestHandler):
    def log_message(self, *args):
        pass


class static_server:
    """Serves web/ on a free localhost port while the block is active."""

    def __init__(self, root):
        self.root = root
        self.srv = None
        self.thread = None

    def __enter__(self):
        handler = functools.partial(_QuietHandler, directory=str(self.root))
        self.srv = http.server.ThreadingHTTPServer(("127.0.0.1", 0), handler)
        self.thread = threading.Thread(target=self.srv.serve_forever, daemon=True)
        self.thread.start()
        return f"http://127.0.0.1:{self.srv.server_address[1]}/"

    def __exit__(self, *exc):
        self.srv.shutdown()
        self.srv.server_close()
        return False


def build_wasm():
    run(["wasm-pack", "build", "crates/webcore", "--target", "web",
         "--out-dir", "../../web/wasm/pkg"], timeout=2400)
    need((WEB / "wasm" / "pkg" / "webcore.js").is_file(), "wasm build produced no web/wasm/pkg/webcore.js")


def e2e(specs, wasm=True):
    for spec in specs:
        need((E2E / spec).is_file(), f"web/e2e/{spec} missing")
    if wasm:
        build_wasm()
    if not (E2E / "node_modules").is_dir():
        run(["bun", "install", "--no-audit", "--no-fund"], cwd=E2E, timeout=900)
    with static_server(WEB) as base:
        run(["bun", "run", "test", "--", *specs], cwd=E2E, env={"PLAYWRIGHT_BASE_URL": base},
            timeout=1800)
