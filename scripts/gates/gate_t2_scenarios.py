"""Gate SCENARIOS: e-mobility weld scenarios (hairpin, busbar, battery tab) as recipes."""
from _common import *

NAMES = ("hairpin", "busbar", "battery-tab")
for name in NAMES:
    rel = f"config/presets/scenarios/{name}.json"
    doc = load(rel)
    ph = check_recipe(doc, rel)
    need(doc.get("name") == name, f"{rel}: top-level 'name' must be '{name}' (the file stem)")
    need(isinstance(doc.get("material"), str) and doc["material"], f"{rel}: 'material' missing")
    need(isinstance(doc.get("application"), str) and doc["application"], f"{rel}: 'application' missing")
    kinds = {d[2] for d in doc["defects"]}
    expected = doc.get("expected")
    need(isinstance(expected, list) and expected and set(expected) <= kinds,
         f"{rel}: 'expected' must be a non-empty subset of the injected defect kinds")
    need(float(ph["ascan_rate_hz"]) == 250000, f"{rel}: scenarios use the reference preset rate (250 kHz)")

need(exists("crates/sim/tests/scenarios.rs"), "crates/sim/tests/scenarios.rs missing")
need(count(r"\bfn scenario_", "crates/sim/tests/scenarios.rs") >= len(NAMES),
     "crates/sim/tests/scenarios.rs needs at least one `scenario_*` test per scenario")
stub = read("crates/webcore/src/presets.rs")
for name in NAMES:
    need(f"scenarios/{name}.json" in stub, f"crates/webcore/src/presets.rs does not embed scenarios/{name}.json")

cargo("test", "-p", "sim")
cargo("build", "-p", "webcore")
print("GATE PASS: SCENARIOS")
