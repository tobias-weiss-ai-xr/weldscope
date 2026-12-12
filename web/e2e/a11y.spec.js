const { test, expect } = require('@playwright/test');

// axe-core is a dev-only e2e dependency: it performs the WCAG audit that the
// hand-rolled contrast checks cannot. It does not enter the Rust model and adds
// no runtime dependency to the static site.
const AXE = require.resolve('axe-core/axe.min.js');

const pages = [
  '/',
  '/simulation.html',
  '/docs-fft.html',
  '/docs-pipeline.html',
  '/docs-detect.html',
  '/docs-defects.html',
  '/e2e-weld.html',
  '/report/index.html',
];

async function axeViolations(page) {
  await page.addScriptTag({ path: AXE });
  return page.evaluate(async () => {
    const result = await axe.run(document, {
      runOnly: { type: 'tag', values: ['wcag2a', 'wcag2aa'] },
    });
    return result.violations.map((v) => ({
      id: v.id,
      impact: v.impact,
      help: v.help,
      nodes: v.nodes.map((n) => n.target.join(' ')),
    }));
  });
}

test('a11y: WCAG 2 A/AA axe audit on every static page', async ({ page }) => {
  for (const path of pages) {
    await page.goto(path);
    const violations = await axeViolations(page);
    const summary = violations.map((v) => `${v.id} (${v.impact}): ${v.help} -> ${v.nodes.join(', ')}`);
    expect(summary, `axe violations on ${path}`).toEqual([]);
  }
});
