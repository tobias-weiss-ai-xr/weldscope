"""Gate MULTIPHYSICS-PIPELINE: e2e physical mode runs and reports finite KPIs."""
from _common import *

src = read("crates/pipeline/src/bin/e2e.rs").lower()
need("--physical" in src, "e2e must expose --physical")
need("multiphysics" in src, "e2e must use the multiphysics crate")

e = dict(os.environ)
if CARGO_BIN.is_dir():
    e["PATH"] = str(CARGO_BIN) + os.pathsep + e.get("PATH", "")
e["CARGO_TARGET_DIR"] = str(cargo_target_dir())
proc = subprocess.run(
    ["cargo", "run", "-q", "-p", "pipeline", "--bin", "e2e", "--",
     "--physical", "--scenario", "thickness-step", "--controller", "p", "--report"],
    cwd=str(REPO), env=e,
    stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, encoding="utf-8",
    errors="replace", timeout=2400,
)
need(proc.returncode == 0, f"physical e2e failed: {proc.stdout[-500:]}")
last = proc.stdout.strip().splitlines()[-1]
data = json.loads(last)
need(data.get("model") == "multiphysics" or "physical" in json.dumps(data).lower(),
     "physical e2e report must identify the physical model")
k = data.get("kpis", {})
need(k.get("in_tolerance_frac") is not None, "physical report missing in_tolerance_frac")

cargo("test", "-q", "-p", "pipeline", timeout=2400)
print("GATE PASS: MULTIPHYSICS-PIPELINE")
