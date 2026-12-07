"""Gate TRANSPORT-MODEL: batched fibre/EtherCAT depth transport, a model.

The claim under test is narrow and must stay a model: the FPGA/SoC-local loop
closes 250 kHz (4 us per A-scan), a fibre/EtherCAT link carries *batched* depth
values on a 50-100 us cycle, and it therefore cannot close the 4 us per-A-scan
loop. The gate checks that the model exists under its own name in `crates/io`,
that its constants are the documented ones (code, doc and runnable report must
agree), that batching leaves the per-A-scan latency alone while the effective
update rate stays below 250 kHz, that nothing claims a measurement, that no
dependency was added, and that `cargo test -p io` is green.
"""
import re
import subprocess

from _common import *

MODEL = "fibre-ethercat-batched-depth"
LIB = "crates/io/src/lib.rs"
SRC = "crates/io/src/transport.rs"
TESTS = "crates/io/tests/transport.rs"
EXAMPLE = "crates/io/examples/transport_report.rs"
DOC = "docs/transport.md"
MANIFEST = "crates/io/Cargo.toml"
LEDGER = "config/sources.json"


def fold(text):
    """Lowercase, fold micro signs and dashes, collapse whitespace."""
    t = text.lower()
    t = t.replace("\u00b5", "u").replace("\u03bc", "u")   # µ and Greek mu
    t = t.replace("\u2212", "-").replace("\u2013", "-").replace("\u2014", " - ")
    t = t.replace("\u00d7", "x")
    return " ".join(t.split())


def flat(rel):
    return fold(read(rel))


# --- 1. the model exists, under its own name, with no dependency ------------
for rel in (LIB, SRC, TESTS, EXAMPLE, DOC, MANIFEST):
    need(exists(rel), f"{rel} missing")
need(re.search(r"^pub mod transport;\s*$", read(LIB), re.M),
     f"{LIB} must declare `pub mod transport;`")
for rel in (SRC, DOC, EXAMPLE):
    need(MODEL in read(rel), f"{rel} must name the model '{MODEL}'")

manifest = read(MANIFEST)
for section in ("[dependencies]", "[dev-dependencies]", "[build-dependencies]"):
    need(section not in manifest, f"{MANIFEST} must stay dependency-free ({section} found)")
lock = read("Cargo.lock")
m = re.search(r'\[\[package\]\]\nname = "io"\nversion = "[^"]+"\n(.*?)(?=\n\[\[package\]\]|\Z)', lock, re.S)
need(m is not None, "Cargo.lock has no `io` package")
need("dependencies" not in m.group(1),
     "Cargo.lock: the `io` package must declare no dependencies (this task adds none)")
# the module may use std and this crate only
for ln, line in enumerate(read(SRC).splitlines(), 1):
    s = line.strip()
    if s.startswith("use "):
        need(s.startswith(("use crate::", "use super::", "use std::")),
             f"{SRC}:{ln}: transport.rs may only use std and this crate, got: {s}")

# --- 2. the constants: code, doc and this gate must agree -------------------
src = read(SRC)


def const(name, rel=SRC):
    """The literal value of `pub const <name>: <ty> = <expr>;`."""
    m = re.search(r"pub const " + name + r":\s*[\w&'\[\]]+\s*=\s*([^;]+);", read(rel))
    need(m is not None, f"{rel}: constant `{name}` missing")
    return m.group(1).strip()


def num(name, rel=SRC):
    expr = const(name, rel)
    need(re.fullmatch(r"[\d_.eE+-]+", expr), f"{rel}: `{name}` must be a literal (got {expr})")
    return float(expr.replace("_", ""))


ASCAN_RATE = num("ASCAN_RATE_HZ")
CYCLE = num("LINK_CYCLE_US")
CYCLE_MIN = num("LINK_CYCLE_MIN_US")
CYCLE_MAX = num("LINK_CYCLE_MAX_US")
FORWARDING = num("FORWARDING_US")
LINK_RATE = num("LINK_RATE_BPS")
LOCAL_LAT = num("LOCAL_ASCAN_LATENCY_US")
VALUES = num("DEPTH_VALUES_PER_ASCAN")
RAW_BINS = num("RAW_BINS_PER_ASCAN")

need(ASCAN_RATE == 250_000.0, "ASCAN_RATE_HZ must stay 250 000 (the 250 kHz preset)")
need(CYCLE == 100.0, "LINK_CYCLE_US must stay 100 us (the labelled cycle)")
need(CYCLE_MIN == 50.0 and CYCLE_MAX == 100.0,
     "the labelled cycle band must stay 50-100 us")
need(FORWARDING == 1.0, "FORWARDING_US must stay 1 us (labelled forwarding term)")
need(LINK_RATE == 100_000_000.0, "LINK_RATE_BPS must stay 100 Mbit/s (100BASE-TX)")
need(LOCAL_LAT == 3.56, "LOCAL_ASCAN_LATENCY_US must stay 3.56 us (design-fpga-ai SS18)")
need(VALUES == 1.0, "the link carries one depth value per A-scan")
need(RAW_BINS == 2048.0, "RAW_BINS_PER_ASCAN must stay 2048 (the preset's spectrum)")

# the derived constants must be derived from the labelled ones, never retyped
need("1_000_000.0 / ASCAN_RATE_HZ" in const("ASCAN_PERIOD_US"),
     "ASCAN_PERIOD_US must be derived as 1e6 / ASCAN_RATE_HZ")
need("LINK_CYCLE_US + FORWARDING_US" in const("LINK_LATENCY_US"),
     "LINK_LATENCY_US must be derived as LINK_CYCLE_US + FORWARDING_US")
need(const("MODEL_NAME").strip('"') == MODEL, f"MODEL_NAME must be '{MODEL}'")

# the gate's own arithmetic, from the parsed constants
period = 1e6 / ASCAN_RATE
ascans_per_cycle = CYCLE / period
batch = int(ascans_per_cycle // 1)
update = 1e6 / CYCLE
ratio = ASCAN_RATE / update
link_latency = CYCLE + FORWARDING
delivery = LOCAL_LAT + CYCLE + link_latency
per_ascan_bytes = 24 + 2 + 4 * int(VALUES)          # HDR_LEN + count + f32 values
batch_bytes = batch * per_ascan_bytes
wire_us = batch_bytes * 8 / LINK_RATE * 1e6
raw_bytes = batch * (24 + 2 + 2 * int(RAW_BINS))
raw_us = raw_bytes * 8 / LINK_RATE * 1e6
fast_batch = int((CYCLE_MIN / period) // 1)
fast_update = 1e6 / CYCLE_MIN

need(period == 4.0 and batch == 25 and update == 10_000.0 and ratio == 25.0,
     "the model's arithmetic moved: batch size / update rate / ratio")
need(update < ASCAN_RATE and fast_update < ASCAN_RATE,
     "the effective update rate must stay below 250 kHz across the band")
need(link_latency == 101.0 and abs(delivery - 204.56) < 1e-9,
     "the labelled link latency / delivery latency moved")
need(batch_bytes == 750 and abs(wire_us - 60.0) < 1e-9,
     "the depth byte budget moved (750 bytes, 60 us of wire)")
need(raw_bytes == 103_050 and raw_us > CYCLE,
     "raw spectra must not fit the cycle (103 050 bytes, ~8.24 ms of wire)")
need(fast_batch == 12 and fast_batch < CYCLE_MIN / period,
     "the 50 us cycle must hold 12 of 12.5 A-scans (batching falls behind)")

# --- 3. the docs state the model, the constants and the boundary ------------
doc = flat(DOC)
for term in (
    MODEL,                                        # the model's name
    "not a network trace", "not silicon", "not a measurement",
    "no measured a-scan", "not a weld recipe", "no weld penetration",
    "no measurement was taken",
    "batching does not change the per-a-scan latency",
    "below the 250 khz loop", "cannot close that 4 us per-a-scan loop",
    "fpga/soc-local", "ethercat", "fibre",
    "labelled assumption", "assumption", "derived", "sourced",
    "docs/design-station.md", "docs/design-fpga-ai.md", "docs/literature.md",
    "ethercat.cycle_us_typical", "ethercat.cycle_us_min", "api.http_lan_min_ms",
    "gate_t55_transport_model.py", "cargo test -p io",
    "transport_report",
    # the arithmetic, quoted
    "250 000", "4 us", "100 us", "50 us", "101 us", "3.56 us", "204.56 us",
    "25 a-scans", "10 khz", "750", "60 us", "103 050",
    # the band's fast end and its backlog
    "12.5", "20 000", "240 000",
):
    need(term in doc, f"{DOC} must state '{term}'")

# no sentence may present a measurement as taken (folded first, so a bullet that
# wraps over a line break is read as one sentence)
# (a decimal point is not a sentence end)
for sentence in re.split(r"(?<!\d)\.(?!\d)|;", doc):
    if "measured" in sentence and not any(
            n in sentence for n in ("no ", "not ", "never", "without")):
        fail(f"{DOC} presents a measurement as taken: {sentence.strip()[:120]}")
for bad in ("we measured", "we captured", "measured ethercat trace was",
            "measured network trace was", "closes the 4 us per-a-scan loop",
            "http closes the loop", "http meets 250 khz"):
    need(bad not in doc, f"{DOC} must not claim '{bad}'")

# the code and the report carry the same boundary, next to the numbers
for rel in (SRC, EXAMPLE):
    t = flat(rel)
    for term in ("not a network trace", "not silicon"):
        need(term in t, f"{rel} must state '{term}'")
    need("weld penetration" in t, f"{rel} must deny a predicted weld penetration")
    need("250_000" in read(rel) or "250 000" in read(rel),
         f"{rel} must carry the 250 kHz loop rate")

# the published anchors the doc leans on are really in the ledger / literature
ledger = load(LEDGER)["entries"]
for key, want in (("ethercat.cycle_us_min", 50.0), ("ethercat.cycle_us_typical", 100.0),
                  ("ethercat.jitter_us", 1.0), ("ethercat.slave_forward_ns", 450.0)):
    need(key in ledger, f"{LEDGER}: key {key} missing")
    need(float(ledger[key]["value"]) == want, f"{LEDGER}: {key} must stay {want}")
    need(ledger[key]["kind"] in ("sourced", "derived", "assumption"),
         f"{LEDGER}: {key} needs a kind")
need(doi_in_literature("10.1109/ETFA.2008.4638425"),
     "docs/literature.md must carry Prytz 2008 doi:10.1109/ETFA.2008.4638425")
preset = load("config/presets/coaxial-oct-250khz.json")["physics"]
need(float(preset["ascan_rate_hz"]) == 250_000,
     "config/presets/coaxial-oct-250khz.json: physics.ascan_rate_hz must stay 250 000")

# --- 4. the two claims the task asks for are tests, not prose ---------------
tests = read(TESTS)
src_tests = src
for name in ("batching_does_not_change_the_per_ascan_latency",
             "effective_update_rate_is_below_250khz"):
    need(name in src_tests, f"{SRC} must carry the test `{name}`")
need("batching_keeps_the_per_ascan_latency" in tests,
     f"{TESTS} must pin that batching keeps the per-A-scan latency")
need("update_rate_stays_below_the_250khz_loop" in tests,
     f"{TESTS} must pin that the update rate stays below 250 kHz")
# the batcher must go through the existing codec, never a private format
for api in ("Frame::decode", "f.encode()", "codec::depth_enc", "codec::spectrum_enc",
            "FrameType::DepthTrace", "HDR_LEN"):
    need(api in src, f"{SRC} must use the existing codec (`{api}`)")

# --- 5. the tests run, and the report prints the model ---------------------
cargo("test", "-p", "io")

env = dict(os.environ)
if CARGO_BIN.is_dir():
    env["PATH"] = str(CARGO_BIN) + os.pathsep + env.get("PATH", "")
env.setdefault("CARGO_TARGET_DIR", str(cargo_target_dir()))
proc = subprocess.run(["cargo", "run", "-q", "-p", "io", "--example", "transport_report"],
                      cwd=str(REPO), env=env, capture_output=True, text=True, timeout=2400)
need(proc.returncode == 0,
     f"exit {proc.returncode} from the transport report: {proc.stderr[-400:]}")
report = fold(proc.stdout)
print(proc.stdout.rstrip())
for term in (MODEL,
             f"{int(ASCAN_RATE):,}".replace(",", " "), f"{period:.2f} us per a-scan",
             "25 depth frames", "750 wire bytes", f"{LOCAL_LAT:.2f} us",
             f"{delivery:.2f} us", f"{link_latency:.0f} us",
             f"{int(update):,}".replace(",", " "),
             "cannot close the 4 us per-a-scan loop",
             "not a network trace", "not silicon", "not a measurement",
             "no predicted weld penetration", "does not fit the cycle"):
    need(term in report, f"the transport report must print '{term}'")
need("fpga/soc-locally" in report, "the report must say the loop closes FPGA/SoC-locally")
need(f"{raw_bytes:,}".replace(",", " ") in report or str(raw_bytes) in report,
     "the report must print the raw-spectrum byte budget")

print("GATE PASS: TRANSPORT-MODEL")
