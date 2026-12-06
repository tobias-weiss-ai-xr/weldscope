"""Gate RELAX-CONSTRAINTS: the policy allows justified dependencies and published validation."""
from _common import *

need(exists("docs/plan-relax-constraints.md"), "docs/plan-relax-constraints.md missing")
agents = read("AGENTS.md").lower()
need("dependencies are allowed" in agents or "third-party dependencies are allowed" in agents,
     "AGENTS.md must allow justified dependencies")
need("published validation" in agents or "validation against published" in agents,
     "AGENTS.md must allow published validation")
need("no new third-party dependencies" not in agents,
     "AGENTS.md must not retain the blanket zero-dependency ban")
need("synthetic" in agents, "AGENTS.md must keep the synthetic-data disclaimer")
need("no predicted weld penetration" in agents or "predicts no weld penetration" in agents,
     "AGENTS.md must keep the no-penetration claim")

doc = read("docs/design-fpga-ai.md").lower()
need("dependency" in doc and "validation" in doc,
     "docs/design-fpga-ai.md must discuss the relaxed dependency/validation policy")

print("GATE PASS: RELAX-CONSTRAINTS")
