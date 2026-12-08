"""Gate DATA-CENTER-CONNECTOR: the connector scenario exists, is embedded, and stays technology-only."""
from _common import *

SCEN = "config/presets/scenarios/dc-connector.json"
WEB = "crates/webcore/src/presets.rs"
DOC = "docs/oct-new-fields.md"

cfg = load(SCEN)
need(cfg.get("name") == "dc-connector", f"{SCEN}: name must be 'dc-connector'")
need(cfg.get("material") == "copper", f"{SCEN}: material must be copper")
need(cfg.get("expected") == ["pore", "spatter"], f"{SCEN}: expected must be pore and spatter")
need("data-centre" in cfg.get("application", "").lower(),
     f"{SCEN}: application must name the data-centre connector use case")

physics = cfg.get("physics", {})
need(physics.get("ascan_rate_hz") == 250000.0, f"{SCEN}: 250 kHz sensor time base")
span = 256.0 / physics["ascan_rate_hz"]
for t0, t1, _ in cfg["defects"]:
    need(t0 < t1 and t1 <= span, f"{SCEN}: defect window {t0}-{t1} s must fit the 256-A-scan demo span")

web = read(WEB)
need('include_str!("../../../config/presets/scenarios/dc-connector.json")' in web,
     f"{WEB}: the scenario must be embedded verbatim")
need('"dc-connector"' in web, f"{WEB}: the scenario name must be in the preset list")
need("dc-connector" in read(DOC), f"{DOC}: the scenario must be documented")

raw = read(SCEN).lower()
need("trumpf" not in raw, f"{SCEN}: scenario text must stay technology-only, no company name")
need("not a measured" in raw, f"{SCEN}: scenario must state it is synthetic/model data")

print("GATE PASS: DATA-CENTER-CONNECTOR")
