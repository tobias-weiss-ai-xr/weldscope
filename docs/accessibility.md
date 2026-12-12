# Accessibility — WCAG 2 A/AA axe audit

> **Status: automated audit, not a full manual WCAG conformance certificate.**
> The audit covers the static pages with axe-core's WCAG 2 A/AA rules. It does
> not replace manual testing with assistive technology.

* Audit: `web/e2e/a11y.spec.js`
* Dependency: `axe-core` is a **dev-only e2e dependency**. It performs the WCAG
  audit; it does not enter the Rust model or the static site runtime.
* Pages audited: `/`, `/simulation.html`, `/docs-fft.html`,
  `/docs-pipeline.html`, `/docs-detect.html`, `/docs-defects.html`,
  `/e2e-weld.html`, `/report/index.html`
* Gate: `python scripts/gates/gate_t60_accessibility.py`

## What was fixed

The report's Pareto SVG contained links inside an SVG with `role="img"`, which
axe-core flagged as `nested-interactive`. The chart now uses plain text labels;
the scenario cards and table of contents carry the links outside the SVG.

## What remains unverified

- Manual keyboard/screen-reader testing.
- Dynamic states after Play, preset changes and report downloads.
- Every page-local colour pair is covered by axe's colour-contrast rule, but a
  full manual WCAG audit is not claimed.

## Gate

`gate_t60_accessibility.py` checks that the axe spec and this doc exist, that the
audit is run by Playwright, and that the dependency is dev-only.
