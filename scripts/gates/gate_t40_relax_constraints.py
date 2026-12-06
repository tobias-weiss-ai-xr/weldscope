"""Gate RELAX-CONSTRAINTS: the policy allows justified dependencies and published validation.

Reads only; it changes nothing. It asserts the relaxed policy is written down
in the three documents that carry it (AGENTS.md, README.md,
docs/design-fpga-ai.md) and in the plan page, and that the three rules the
relaxation must not touch (synthetic demo data, source ledger, no predicted
weld penetration) are still stated next to it.
"""
from _common import *


def flat(rel):
    """Lowercased text with line breaks and repeated spaces collapsed.

    Markdown wraps phrases across lines ("predicts no\n  weld penetration"), and
    every check below is a phrase check, so the gate reads the wrapped form.
    """
    return " ".join(read(rel).lower().split())


need(exists("docs/plan-relax-constraints.md"), "docs/plan-relax-constraints.md missing")
need(exists("Cargo.lock"), "Cargo.lock missing: a dependency policy without a lock file is not reproducible")

# --- AGENTS.md: the repository invariants ---------------------------------
agents = flat("AGENTS.md")
need("dependencies are allowed" in agents or "third-party dependencies are allowed" in agents,
     "AGENTS.md must allow justified dependencies")
need("published validation" in agents or "validation against published" in agents,
     "AGENTS.md must allow published validation")
need("no new third-party dependencies" not in agents,
     "AGENTS.md must not retain the blanket zero-dependency ban")
for term in ("[workspace.dependencies]", "cargo.lock", "for later"):
    need(term in agents, f"AGENTS.md must keep the '{term}' rule for dependencies")
need("model-vs-published" in agents or "model vs published" in agents,
     "AGENTS.md must say validation is a model-vs-published comparison")
need("real sensor measurement" in agents,
     "AGENTS.md must say validation is not a real sensor measurement")
need("synthetic" in agents, "AGENTS.md must keep the synthetic-data disclaimer")
need("no predicted weld penetration" in agents or "predicts no weld penetration" in agents,
     "AGENTS.md must keep the no-penetration claim")
need("sources.json" in agents, "AGENTS.md must keep the source-ledger rule")

# --- README.md: the same policy, for the reader ---------------------------
readme = flat("README.md")
need("justified dependencies" in readme,
     "README.md must note that justified dependencies are permitted")
need("published" in readme and "anchor" in readme,
     "README.md must note published-anchor validation")
need("cargo.lock" in readme, "README.md must tie dependencies to Cargo.lock")
need("synthetic" in readme, "README.md must keep the synthetic-data disclaimer")
need("no weld penetration" in readme, "README.md must keep the no-penetration claim")
need("plan-relax-constraints.md" in readme, "README.md must link the policy page")

# --- docs/design-fpga-ai.md: the design-study policy note -----------------
doc = flat("docs/design-fpga-ai.md")
need("dependency" in doc and "validation" in doc,
     "docs/design-fpga-ai.md must discuss the relaxed dependency/validation policy")
need("justified dependencies" in doc or "dependencies are allowed" in doc,
     "docs/design-fpga-ai.md must state the relaxed dependency rule")
need("published validation" in doc or "published anchors" in doc,
     "docs/design-fpga-ai.md must state the published-validation rule")
need("no-new-dependency invariant" not in doc,
     "docs/design-fpga-ai.md must not cite the retired blanket rule as an invariant")

# --- docs/plan-relax-constraints.md: policy + task list -------------------
plan = flat("docs/plan-relax-constraints.md")
for term in ("[workspace.dependencies]", "cargo.lock", "for later", "published anchors",
             "residual", "no fabricated sensor traces", "no predicted weld penetration",
             "relax-constraints", "validation-anchors", "validation-site"):
    need(term in plan, f"docs/plan-relax-constraints.md must still cover '{term}'")

print("GATE PASS: RELAX-CONSTRAINTS")
