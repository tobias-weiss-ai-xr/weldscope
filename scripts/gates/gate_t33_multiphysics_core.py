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

# The task's constraints, not just its vocabulary: the keyhole and the melt film
# are separate quantities (keyhole depth != melt-pool depth), the update is
# implicit, and the model says what it is not.
need("melt_film" in src, "the melt film below the keyhole must be its own quantity")
need("melt_pool" in src, "the melt-pool depth must be its own quantity")
for term in ("implicit", "backward euler", "latent"):
    need(term in src, f"the thermal update must state its scheme ('{term}')")
need(
    "no predicted weld penetration" in src,
    "the model must state that it predicts no weld penetration",
)

# No new third-party dependency: path dependencies and the two the task allows.
manifest = read("crates/multiphysics/Cargo.toml")
need("[dependencies]" in manifest, "crates/multiphysics/Cargo.toml must declare [dependencies]")
block = manifest.split("[dependencies]", 1)[1].split("[", 1)[0]
allowed = {"sim", "serde", "serde_json"}
for line in block.strip().splitlines():
    line = line.split("#", 1)[0].strip()
    if not line:
        continue
    name = re.split(r"[.=]", line, 1)[0].strip()
    need(
        name in allowed,
        f"multiphysics adds the third-party dependency '{name}' (only path deps and serde/serde_json)",
    )

# The design note must exist and must not claim the model is validated.
design = read("docs/design-fpga-ai.md").lower()
need("crates/multiphysics" in design, "docs/design-fpga-ai.md must document crates/multiphysics")
need("not validated" in design or "not a validated" in design,
     "the design note must say the physical model is not validated")

cargo("test", "-q", "-p", "multiphysics", timeout=2400)
print("GATE PASS: MULTIPHYSICS-CORE")
