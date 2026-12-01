# AGENTS.md: WeldScope

In-process OCT weld-depth monitoring, simulated end to end: a Rust workspace,
a pytest harness and a static browser demo (WASM + Three.js) on GitHub Pages.
Read `README.md` for the system, `docs/literature.md` for the scientific
grounding.

## Commands

- Rust tests: `cargo test --workspace`
- Build: `cargo build --workspace`
- WASM demo build: `wasm-pack build crates/webcore --target web --out-dir ../../web/wasm/pkg`
- Browser e2e (needs the WASM build): `cd web/e2e && bun install && bun run test`
  (point it at another server with `PLAYWRIGHT_BASE_URL`)
- Python harness: `python -m pytest harness/test_integration.py -v`
  (after `cargo build --workspace`)
- Acceptance gates for agent campaigns: `python scripts/gates/<name>.py`
  (run from the repository root; they run the commands above themselves)

## Invariants

- `config/sim.json` is the reference recipe. Its serde schema stays backward
  compatible: new fields get `#[serde(default)]`, unknown keys are ignored on
  purpose (presets and scenarios add metadata keys).
- The model works in bins and frames. Micrometres, milliseconds and A-scan
  rates exist only through the optional `physics` block of a recipe; without
  it the legacy behaviour (80 kHz, bins) holds.
- The demo shows 256 A-scans. Defect windows of a recipe must lie inside
  `256 / ascan_rate_hz` seconds, otherwise the demo cannot show them.
- No new third-party dependencies unless they are already listed in
  `[workspace.dependencies]`. Nothing is added "for later".
- The demo's status line `WASM fft computed <n> ascans` is asserted by
  `web/e2e/demo.spec.js`: keep that wording.
- Every number attributed to a paper or a product datasheet carries its
  source (`docs/literature.md` DOI or vendor URL). Nothing is invented; where
  the sources are silent, the text says so.
- The demo data is synthetic. UI text says so; nothing implies real sensor
  measurements.
- UI and docs are in English, like the rest of the site.
- Commits follow conventional commits (`feat:`, `fix:`, `test:`, `docs:`,
  `chore:`), one topic per commit.
