"""Gate MULTIPHYSICS-CORE: physical thermal/melt/keyhole crate with tests."""
from _common import *

need(exists("crates/multiphysics/Cargo.toml"), "crates/multiphysics/Cargo.toml missing")
need("crates/multiphysics" in read("Cargo.toml"), "workspace Cargo.toml must list crates/multiphysics")
need("multiphysics" in read("Cargo.lock"), "Cargo.lock must include the multiphysics package")

src = "\n".join(read(f) for f in rs_files("crates/multiphysics")).lower()
for term in ("thermal", "melt", "phase", "keyhole", "latent"):
    need(term in src, f"multiphysics core must implement '{term}'")
need("advance_with_input" in src, "multiphysics core must expose advance_with_input")
need("depth_um" in src, "multiphysics core must expose depth_um")

cargo("test", "-q", "-p", "multiphysics", timeout=2400)
print("GATE PASS: MULTIPHYSICS-CORE")
