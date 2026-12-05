const { test, expect } = require('@playwright/test');

// The published e2e report: web/report/data.json, frozen by
// scripts/report/build_report.py out of the same `e2e` binary the acceptance
// gate runs. The page is static — no server, no live data — and it says what its
// natural-variability band is: model variability, not a measurement.
test.setTimeout(60000);

test('report: every scenario card renders its natural-variability band', async ({ page }) => {
  const pageErrors = [];
  page.on('pageerror', (err) => pageErrors.push(String(err)));

  await page.goto('report/index.html');
  await expect(page).toHaveTitle(/WeldScope/);

  // the page says what it is, in the published wording
  const body = (await page.locator('body').innerText()).replace(/\s+/g, ' ').toLowerCase();
  for (const term of ['model, not silicon', 'synthetic data', 'not a weld recipe',
                      'natural variability', 'model check, not a measurement']) {
    expect(body, `report page must say '${term}'`).toContain(term);
  }
  await expect(page.locator('a[href*="docs/literature.md"]').first()).toBeAttached();

  // every scenario of the recording gets a card, and every card carries the band
  const doc = await page.evaluate(async () => (await fetch('./data.json')).json());
  expect(doc.scenarios.length).toBeGreaterThanOrEqual(5);
  await expect(page.locator('#scenario-cards article.card')).toHaveCount(doc.scenarios.length);
  const blocks = page.locator('#scenario-cards article.card .natural');
  await expect(blocks).toHaveCount(doc.scenarios.length);

  for (const s of doc.scenarios) {
    const n = s.natural;
    expect(n.trials, `${s.name}: at least two trials`).toBeGreaterThanOrEqual(2);
    expect(n.rows.length, `${s.name}: one row per trial`).toBe(n.trials);
    expect(n.pass + n.scrap, `${s.name}: every trial has a verdict`).toBe(n.trials);

    const card = page.locator(`#s-${s.name}`);
    const text = (await card.locator('.natural').innerText()).replace(/\s+/g, ' ');
    // the label, the band and the verdicts, with the numbers the build froze
    expect(text).toContain('natural variability (model, not measurement)');
    expect(text).toContain(`${n.trials}`);
    expect(text).toContain(`${n.pass} pass / ${n.scrap} scrap`);
    expect(text).toContain(n.mean_in_tolerance_frac.toFixed(3));
    expect(text).toContain(n.min_in_tolerance_frac.toFixed(3));
    expect(text).toContain(n.max_in_tolerance_frac.toFixed(3));
    expect(text).toContain(n.mean_confidence.toFixed(4));
    expect(text).toContain(n.min_confidence.toFixed(4));
    expect(text).toContain(n.max_confidence.toFixed(4));
    // the band does not replace the deterministic KPI table of the same card
    await expect(card.locator('table').first()).toContainText('closed loop');
    expect(await card.locator('tbody > tr').count()).toBeGreaterThan(3);
  }

  // the rest of the page is still there
  await expect(page.locator('#pareto-chart circle')).toHaveCount(doc.scenarios.length * 2);
  await expect(page.locator('#ladder-chart .ladder-row')).toHaveCount(doc.timescales.length);
  await expect(page.locator('#sweep-table tbody tr')).toHaveCount(doc.sweep.rows.length);

  expect(pageErrors, 'no uncaught page error').toEqual([]);
});
