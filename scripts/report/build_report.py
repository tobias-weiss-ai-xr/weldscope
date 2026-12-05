#!/usr/bin/env python3
"""Build `web/report/data.json` — the numbers the published e2e report page shows.

The page is static (no server, no live data), so everything it renders is
frozen into one JSON document by this script:

```sh
python scripts/report/build_report.py           # (re)write web/report/data.json
python scripts/report/build_report.py --check   # exit 1 when the file is stale
```

What goes in, and where it comes from:

* **per scenario** (`config/scenarios/*.json`, sorted): three runs of the very
  binary the E2E acceptance gate runs —
  `cargo run -q -p pipeline --bin e2e -- --scenario <name> --controller p --report`
  at the published loop latency, the same seam **open loop** (the baseline every
  closed loop is compared against), and the **latency-0 variant**
  (`--loop-latency-us 0`, the FPGA-only comparison that must change no KPI);
* **the natural-variability band** of each scenario: one more run of the same
  binary, `--natural-trials 3 --natural-seed 17`, which welds the same seam
  three times with three different sensor realisations — a different seed, and
  the surface reflector fraction, the secondary reflector fraction and the
  detector floor each interpolated across its stated model band — and reports
  min/mean/max of the KPIs instead of one number. That band is a **model
  variability check, not a measurement**: the seed, the two reflector fractions
  and the detector floor are model choices, no measured sensor statistic is
  involved, and the deterministic `trace` is untouched — it stays the recording
  the browser plays back;
* **the FFT sweep**: `cargo run -q -p fpgasim --bin fpgasim -- --sweep`;
* **the timescale ladder**: assembled here from the run reports and from
  `config/sources.json`, so every rung carries the ledger's own `kind`
  (`sourced` / `derived` / `assumption`) and DOI.

Nothing is computed twice and nothing is invented: this script parses JSON and
copies figures. **Model-level only** — the disclaimer travels with the data.

`--check` rebuilds the document in memory and compares it with the committed
file, so a page that drifted from the code that produced it fails the gate
instead of publishing stale numbers.

Python standard library only.
"""
from __future__ import annotations

import argparse
import json
import os
import shutil
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SCENARIOS_DIR = ROOT / "config" / "scenarios"
LEDGER_PATH = ROOT / "config" / "sources.json"
OUT = ROOT / "web" / "report" / "data.json"

DISCLAIMER = (
    "Model-level only: a closed loop on simulated A-scans. Not a weld recipe, not "
    "silicon, not real sensor data. Synthetic data - every number below is a model "
    "output or a labelled assumption in config/sources.json, and nothing here implies "
    "a predicted weld penetration."
)
MODEL = "model, not silicon"
E2E_COMMAND = "cargo run -q -p pipeline --bin e2e -- --scenario <name> --controller p --report"
NATURAL_COMMAND = ("cargo run -q -p pipeline --bin e2e -- --scenario <name> "
                   "--controller p --natural-trials 3 --natural-seed 17 --report")
SWEEP_COMMAND = "cargo run -q -p fpgasim --bin fpgasim -- --sweep"

# Natural-variability trials per scenario, and the first sensor seed: the same
# operating point the NATURAL-VARIABILITY and NATURAL-DEEPER gates run, so the
# published band and the acceptance gates quote one set of trials. Each trial
# also carries the `surface_amp` / `secondary_amp` / `detector_noise_amp` the
# binary interpolated for it — copied out of `rows`, never recomputed here.
NATURAL_TRIALS = 3
NATURAL_SEED = 17

# What the page shows of the summary `e2e --natural-trials` prints: copied
# verbatim, never recomputed here. `pass`/`scrap`/`pass_frac` are the verdicts
# across the realisations; the min/mean/max pairs are the band itself.
NATURAL_KEYS = (
    "trials",
    "rows",
    "mean_confidence",
    "min_confidence",
    "max_confidence",
    "mean_in_tolerance_frac",
    "min_in_tolerance_frac",
    "max_in_tolerance_frac",
    "pass",
    "scrap",
    "pass_frac",
    "sources",
    "disclaimer",
    "model",
)

# Rungs of the timescale ladder: `ledger:<key>` reads config/sources.json,
# `report:<figure>` reads the run reports in this document. `factor` scales a
# rung's own unit (s, us) to seconds.
LADDER = (
    ("ICI loop response (literature)", "ledger:ici.loop_response_s", 1.0),
    ("keyhole collapse time", "ledger:keyhole.collapse_time_s", 1.0),
    ("one A-scan at the recipe's rate", "report:ascan_period_s", 1.0),
    ("chain end to end (mesh -> API -> chain)", "report:chain.end_to_end_us", 1e-6),
    ("loop latency of the run", "report:loop_latency_us", 1e-6),
    ("one control window", "report:window_s", 1.0),
    ("OCT control cadence (literature)", "ledger:control.oct_cadence_s", 1.0),
    ("laser step response (the actuator's lag)", "ledger:laser.step_response_s", 1.0),
    ("plant thermal time constant", "ledger:plant.thermal_tau_s", 1.0),
    ("the shortest seam of the report", "report:shortest_seam_s", 1.0),
    ("the longest seam of the report", "report:longest_seam_s", 1.0),
    ("open-loop warm-up of the baseline", "ledger:control.open_loop_warmup_s", 1.0),
    ("cell probe hold time (literature)", "ledger:cell.t_probe_hold_s", 1.0),
)


def cargo_bin() -> str:
    """Use rustup's `cargo` first, the same toolchain the gates use.

    Chocolatey's older `cargo` and rustup's newer one write incompatible rlibs
    into one `target/`; preferring rustup and a per-platform target dir fixes the
    E0514 doctest/library mismatch instead of masking it.
    """
    rustup = Path.home() / ".cargo" / "bin"
    for name in ("cargo.exe", "cargo"):
        exe = rustup / name
        if exe.is_file():
            return str(exe)
    if shutil.which("cargo") is None:
        if rustup.is_dir():
            os.environ["PATH"] = str(rustup) + os.pathsep + os.environ.get("PATH", "")
    return "cargo"

def cargo_target_dir() -> Path:
    """Windows and Linux builds must not share rlibs from different rustc versions."""
    return ROOT / "target" / ("win" if os.name == "nt" else "linux")


def run_json(args: list[str], timeout: int = 3600) -> dict:
    """Run a command and parse the one JSON object it prints on its last line."""
    cmd = [cargo_bin(), *args]
    env = dict(os.environ)
    env.setdefault("CARGO_TARGET_DIR", str(cargo_target_dir()))
    proc = subprocess.run(cmd, cwd=str(ROOT), stdout=subprocess.PIPE,
                          stderr=subprocess.STDOUT, text=True, encoding="utf-8",
                          errors="replace", timeout=timeout, env=env)
    lines = [ln for ln in proc.stdout.splitlines() if ln.strip().startswith("{")]
    if proc.returncode != 0 or not lines:
        sys.stderr.write(f"build_report: {' '.join(cmd)} gave no JSON "
                         f"(exit {proc.returncode}):\n{proc.stdout[-2000:]}\n")
        raise SystemExit(1)
    return json.loads(lines[-1])


def e2e(scenario: str, controller: str = "p", latency_us: float | None = None) -> dict:
    args = ["run", "-q", "-p", "pipeline", "--bin", "e2e", "--",
            "--scenario", scenario, "--controller", controller]
    if latency_us is not None:
        args += ["--loop-latency-us", str(latency_us)]
    args += ["--report"]
    return run_json(args)


def natural(scenario: str, controller: str = "p") -> dict:
    """The natural-variability band of one seam, copied from the `e2e` JSON.

    A second, separate invocation of the same binary: the seam, joint and
    controller stay those of the deterministic run; the sensor seed, the surface
    and secondary reflector fractions and the detector floor vary across the
    trials, each interpolated by the binary across its stated model band.
    Nothing is derived here — the keys below are read out of the summary the
    binary prints, and each row carries the three parameter values it ran with.
    """
    args = ["run", "-q", "-p", "pipeline", "--bin", "e2e", "--",
            "--scenario", scenario, "--controller", controller,
            "--natural-trials", str(NATURAL_TRIALS),
            "--natural-seed", str(NATURAL_SEED), "--report"]
    doc = run_json(args)
    missing = [key for key in NATURAL_KEYS if key not in doc]
    if missing:
        sys.stderr.write("build_report: natural-variability summary of "
                         f"{scenario} lacks {missing}\n")
        raise SystemExit(1)
    return {key: doc[key] for key in NATURAL_KEYS}


def scenario_names() -> list[str]:
    return sorted(p.stem for p in SCENARIOS_DIR.glob("*.json"))


def load_scenario(name: str) -> dict:
    return json.loads((SCENARIOS_DIR / f"{name}.json").read_text(encoding="utf-8"))


def reference_rate_hz() -> float:
    """A-scan rate the loop runs at: the reference recipe's `physics.ascan_rate_hz`.

    The `e2e` binary takes its time base from `config/presets/coaxial-oct-250khz.json`
    (`pipeline::reference_recipe`); the JSON report states the resulting figures
    but not the rate, so it is read from the same file here rather than guessed.
    """
    recipe = json.loads((ROOT / "config" / "presets" / "coaxial-oct-250khz.json")
                        .read_text(encoding="utf-8"))
    return float(recipe["physics"]["ascan_rate_hz"])


def joint_geometry(name: str) -> dict:
    """The joint the scenario ran on, as the browser's four boxes need it."""
    j = json.loads((ROOT / "config" / "joints" / f"{name}.json").read_text(encoding="utf-8"))
    top = float(j["top_um"])
    bottom = float(j["bottom_um"])
    pct = float(j.get("bottom_penetration_pct", 50.0))
    total = top + bottom
    return {
        "name": name,
        "architecture": j.get("architecture", "lap"),
        "top_um": top,
        "top_material": j.get("top_material", ""),
        "bottom_um": bottom,
        "bottom_material": j.get("bottom_material", ""),
        "total_um": total,
        "window_um": [top, total],
        "target_depth_um": top + bottom * pct / 100.0,
        "nominal_power_w": float(j.get("nominal_power_w", 650.0)),
        "sources": j.get("sources", []),
    }


def one_scenario(name: str, rate_hz: float | None = None) -> dict:
    rate_hz = rate_hz or reference_rate_hz()
    closed = e2e(name, "p")
    open_loop = e2e(name, "open")
    zero = e2e(name, "p", 0.0)
    band = natural(name)
    file = load_scenario(name)
    return {
        "name": name,
        "joint": closed["joint"],
        "controller": closed["controller"],
        "seam_mm": file["seam_mm"],
        "speed_mm_s": file["speed_mm_s"],
        "duration_s": file["duration_s"],
        "tcrit_c": file["tcrit_c"],
        "disturbances": [
            {"at_s": d["at_s"], "kind": d["kind"], "amount": d["amount"]}
            for d in file.get("disturbances", [])
        ],
        "loop_latency_us": closed["loop_latency_us"],
        "latency_windows": closed["latency_windows"],
        "window_frames": closed["window_frames"],
        "ascan_rate_hz": rate_hz,
        "samples": closed["samples"],
        "windows": closed["windows"],
        "kpis": closed["kpis"],
        # The same seam welded with three different sensor realisations: the
        # min/mean/max band the page publishes next to the deterministic KPIs.
        # A model variability check, not a measurement, and not the recording
        # the browser replays — that is `trace` below, unchanged.
        "natural": band,
        "open_loop": {"controller": open_loop["controller"], "kpis": open_loop["kpis"]},
        "latency_zero": {
            "loop_latency_us": zero["loop_latency_us"],
            "kpis": zero["kpis"],
            "identical_kpis": zero["kpis"] == closed["kpis"],
        },
        "chain": closed["chain"],
        "sources": closed["sources"],
        "notes": file.get("notes", ""),
        # The recorded run itself: one point per control window, the same trace
        # the `e2e` binary prints. It is what the browser replays; the page does
        # not recompute the seam, it plays this deterministic recording back.
        "trace": closed["trace"],
        # Geometry read from the joint file, so the page can draw the four boxes
        # and the "don't cross" plane without a second model.
        "joint_geometry": joint_geometry(closed["joint"]),
        "scenario_geometry": {
            "seam_mm": file["seam_mm"],
            "speed_mm_s": file["speed_mm_s"],
            "duration_s": file["duration_s"],
            "tcrit_c": file["tcrit_c"],
            "open_loop_warmup_s": file.get("open_loop_warmup_s", 0.0),
            "disturbances": [
                {"at_s": d["at_s"], "kind": d["kind"], "amount": d["amount"]}
                for d in file.get("disturbances", [])
            ],
        },
        "ascan_rate_hz": rate_hz,
        "depth_bin_um": 8.0,
        "disclaimer": closed["disclaimer"],
        "model": closed["model"],
        "units": closed["units"],
    }


def ladder(reports: list[dict]) -> list[dict]:
    """The timescale ladder: ledger entries and run figures, fastest to slowest."""
    ledger = json.loads(LEDGER_PATH.read_text(encoding="utf-8"))["entries"]
    fastest = min(reports, key=lambda r: r["duration_s"])
    slowest = max(reports, key=lambda r: r["duration_s"])
    report_values = {
        "ascan_period_s": 1.0 / fastest["ascan_rate_hz"],
        "chain.end_to_end_us": fastest["chain"]["end_to_end_us"],
        "loop_latency_us": fastest["loop_latency_us"],
        "window_s": fastest["window_frames"] / fastest["ascan_rate_hz"],
        "shortest_seam_s": fastest["duration_s"],
        "longest_seam_s": slowest["duration_s"],
    }
    rungs = []
    for label, source, factor in LADDER:
        if source.startswith("ledger:"):
            key = source.split(":", 1)[1]
            entry = ledger[key]
            kind = entry["kind"]
            doi = entry.get("doi", "")
            note = (entry.get("evidence") or entry.get("derivation")
                    or entry.get("assumption") or "")
            origin = f"config/sources.json#{key}"
            value_s = entry["value"] * factor
        else:
            pointer = source.split(":", 1)[1]
            value_s = report_values[pointer] * factor
            kind, doi = "derived", ""
            note = f"{pointer} of the run reports in this file, scaled to seconds"
            origin = "web/report/data.json"
        rungs.append({
            "label": label,
            "value_s": value_s,
            "kind": kind,
            "doi": doi,
            "note": note,
            "origin": origin,
        })
    rungs.sort(key=lambda r: r["value_s"])
    return rungs


def sweep() -> dict:
    doc = run_json(["run", "-q", "-p", "fpgasim", "--bin", "fpgasim", "--", "--sweep"])
    return {"model": doc["model"], "n": doc["n"], "rate_hz": doc["rate_hz"],
            "rows": doc["rows"]}


def build() -> dict:
    names = scenario_names()
    # One serial run first: it warms the build lock, the rest run concurrently.
    rate_hz = reference_rate_hz()
    first = one_scenario(names[0], rate_hz)
    with ThreadPoolExecutor(max_workers=min(6, os.cpu_count() or 2)) as pool:
        rest = list(pool.map(lambda n: one_scenario(n, rate_hz), names[1:]))
    reports = [first, *rest]
    return {
        "generated_by": "scripts/report/build_report.py",
        "disclaimer": DISCLAIMER,
        "model": MODEL,
        "units": "um (depth), W (power), mm/s (speed), s (time), degC (temperature), "
                 "us (latency)",
        "commands": {"scenarios": E2E_COMMAND, "natural": NATURAL_COMMAND,
                     "sweep": SWEEP_COMMAND},
        "scenarios": reports,
        "timescales": ladder(reports),
        "sweep": sweep(),
    }


def render(doc: dict) -> str:
    return json.dumps(doc, indent=2, sort_keys=False, ensure_ascii=False) + "\n"


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--check", action="store_true",
                    help="exit 1 when web/report/data.json is not what this build produces")
    args = ap.parse_args()
    doc = build()
    text = render(doc)
    if args.check:
        if not OUT.is_file():
            print(f"report data stale: {OUT.relative_to(ROOT)} is missing")
            return 1
        current = OUT.read_text(encoding="utf-8")
        if current != text:
            print(f"report data stale: {OUT.relative_to(ROOT)} differs from a fresh build "
                  f"({len(current)} bytes committed vs {len(text)} bytes now) - run "
                  f"python scripts/report/build_report.py")
            return 1
        print(f"report data up to date: {len(text)} bytes, {len(doc['scenarios'])} "
              f"scenarios, {len(doc['sweep']['rows'])} sweep rows")
        return 0
    OUT.parent.mkdir(parents=True, exist_ok=True)
    OUT.write_text(text, encoding="utf-8")
    print(f"wrote {OUT.relative_to(ROOT)}: {len(doc['scenarios'])} scenarios, "
          f"{len(doc['sweep']['rows'])} sweep rows, {len(text)} bytes")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
