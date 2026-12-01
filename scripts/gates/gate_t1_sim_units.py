"""Gate SIM-UNITS: physical units in the simulator + literature-grounded presets."""
import re

from _common import *

trumpf = load("config/presets/trumpf-visionline-oct-check.json")
ph = check_recipe(trumpf, "trumpf-visionline-oct-check.json")
need(float(ph["ascan_rate_hz"]) == 250000, "TRUMPF preset: ascan_rate_hz must be 250000 (published measuring rate)")
need(float(ph["axial_resolution_um"]) == 12, "TRUMPF preset: axial_resolution_um must be 12")
need([float(x) for x in ph["depth_range_mm"]] == [0.5, 5.0], "TRUMPF preset: depth_range_mm must be [0.5, 5.0]")
need([float(x) for x in ph["wavelength_nm"]] == [820, 860], "TRUMPF preset: wavelength_nm must be [820, 860]")
need("trumpf.com" in ph["source"], "TRUMPF preset: physics.source must be the TRUMPF product URL")

generic = load("config/presets/literature-generic.json")
gph = check_recipe(generic, "literature-generic.json")
dois = re.findall(r"10\.\d{4,9}/[^\s\"'<)]+", gph["source"])
need(dois, "literature-generic.json: physics.source must cite a DOI")
not_found = [d for d in dois if not doi_in_literature(d)]
need(not not_found, f"literature-generic.json: DOI(s) not present in docs/literature.md: {not_found}")

check_recipe(load("config/sim.json"), "config/sim.json", physics=False)

need(count(r"\bfn preset_", *rs_files("crates/sim")) >= 3,
     "crates/sim needs at least 3 unit tests named `preset_*`")
stub = read("crates/webcore/src/presets.rs")
need("include_str!" in stub, "crates/webcore/src/presets.rs must embed the presets with include_str!")
for name in ("trumpf-visionline-oct-check.json", "literature-generic.json"):
    need(name in stub, f"crates/webcore/src/presets.rs does not embed {name}")

cargo("test", "-p", "sim")
cargo("build", "-p", "webcore")
print("GATE PASS: SIM-UNITS")
