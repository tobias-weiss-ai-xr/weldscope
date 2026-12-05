"""Gate MULTIPHYSICS2D-CORE: axisymmetric 2-D field, physics terms and tests."""
from _common import *

need(exists("crates/multiphysics/src/field2d.rs"), "crates/multiphysics/src/field2d.rs missing")
need(exists("crates/multiphysics/src/station2d.rs"), "crates/multiphysics/src/station2d.rs missing")
src = "\n".join(read(f) for f in rs_files("crates/multiphysics")).lower()
for term in ("axisymmetric", "radial", "recoil", "marangoni", "plume", "temperature"):
    need(term in src, f"2-D core must implement/name '{term}'")
for api in ("stationmodel2d", "advance_with_input", "depth_um", "melt_pool_width_um",
            "keyhole_radius_um", "recoil_pressure_pa", "spatter_rate"):
    need(api in src, f"2-D core must expose '{api}'")

cargo("test", "-q", "-p", "multiphysics", timeout=2400)
print("GATE PASS: MULTIPHYSICS2D-CORE")
