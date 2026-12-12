"""Gate ACCESSIBILITY: axe-core WCAG audit is real and dev-only."""
from _common import *

DOC = "docs/accessibility.md"
SPEC = "web/e2e/a11y.spec.js"
PKG = "web/e2e/package.json"
LOCK = "web/e2e/bun.lock"

need(exists(DOC), f"{DOC} missing")
need(exists(SPEC), f"{SPEC} missing")
need(exists(PKG), f"{PKG} missing")
need(exists(LOCK), f"{LOCK} missing")

doc = " ".join(read(DOC).lower().split())
for term in ("axe-core", "dev-only", "nested-interactive", "wcag", "manual"):
    need(term in doc, f"{DOC} must state '{term}'")

spec = read(SPEC).lower()
need("axe.run" in spec, f"{SPEC} must call axe.run")
need("wcag2a" in spec and "wcag2aa" in spec, f"{SPEC} must use WCAG 2 A/AA tags")

pkg = read(PKG)
need("axe-core" in pkg, f"{PKG} must declare axe-core")
need("playwright" in pkg, f"{PKG} must keep Playwright")
need("axe-core" in read(LOCK), f"{LOCK} must lock axe-core")

print("GATE PASS: ACCESSIBILITY")
