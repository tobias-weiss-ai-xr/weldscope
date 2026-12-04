const { test, expect } = require('@playwright/test');

// One deterministic closed-loop run recorded by `scripts/report/build_report.py`
// (the same `e2e` binary the acceptance gate runs) and replayed here. The page
// loads the recording; it does not recompute the seam in the browser.
test.setTimeout(120000);

const run = async (page) => {
  await page.goto('./e2e-weld.html');
  await expect(page.locator('#status'))
    .toContainText('playback ready', { timeout: 60000 });
};

const setScrub = (page, i) => page.evaluate((v) => {
  const el = document.querySelector('#scrub');
  el.value = String(v);
  el.dispatchEvent(new Event('input', { bubbles: true }));
}, i);

test('e2e playback: one recorded run, its JSON embedded, the status wording', async ({ page }) => {
  const pageErrors = [];
  const consoleErrors = [];
  const requests = [];
  page.on('pageerror', (err) => pageErrors.push(String(err)));
  page.on('console', (msg) => {
    if (msg.type() === 'error') consoleErrors.push(msg.text());
  });
  page.on('request', (req) => requests.push(req.url()));

  await run(page);
  await expect(page).toHaveTitle(/WeldScope/);

  // the page says what it is, in the words the task fixed
  const note = (await page.locator('#status-note').textContent()).replace(/\s+/g, ' ');
  for (const term of ['playback of a deterministic model run', 'not real time',
                      'not a weld pool', 'not a weld recipe']) {
    expect(note.toLowerCase()).toContain(term);
  }
  await expect(page.locator('.synthetic')).toContainText('Synthetic data');
  await expect(page.locator('a[href*="docs/literature.md"]')).toHaveCount(2);
  await expect(page.locator('nav a[href="report/index.html"]')).toHaveCount(1);

  // the report of the run is embedded in the page; the page fetches exactly one
  // recording (`report/data.json`) and embeds it verbatim
  const embedded = await page.evaluate(() => {
    const el = document.querySelector('#e2e-report');
    return { type: el.type, bytes: el.textContent.length, doc: JSON.parse(el.textContent) };
  });
  expect(embedded.type).toBe('application/json');
  expect(embedded.bytes).toBeGreaterThan(1000);
  expect(requests.filter((u) => u.endsWith('report/data.json'))).toHaveLength(1);
  expect(requests.filter((u) => u.endsWith('.json') && !u.endsWith('report/data.json'))).toEqual([]);
  const doc = embedded.doc;
  expect(doc.scenario).toBe('thickness-step');
  expect(doc.controller).toBe('p');
  expect(doc.samples).toBeGreaterThan(1000);
  expect(doc.trace.length).toBe(doc.windows);
  expect(doc.disclaimer.toLowerCase()).toContain('not a weld recipe');
  expect(doc.model).toBe('model, not silicon');
  // the geometry the four boxes are drawn from travels with the report
  expect(doc.joint_geometry.top_um).toBeGreaterThan(0);
  expect(doc.joint_geometry.total_um)
    .toBe(doc.joint_geometry.top_um + doc.joint_geometry.bottom_um);
  expect(doc.sources.length).toBeGreaterThan(0);

  // the three.js scene is up and the seam is drawn from that JSON
  await expect(page.locator('#three canvas')).toHaveCount(1);
  await expect(page.locator('#kpis-body')).toContainText('thickness-step');
  await expect(page.locator('#kpis-body')).toContainText(doc.disclaimer);
  await expect(page.locator('#sources')).toContainText(doc.sources[0]);

  // scale adherence: the DOM note uses the recorded seam length, not a fixed guess
  const scaleNote = (await page.locator('#scale-note').textContent()).replace(/\s+/g, ' ');
  expect(scaleNote.toLowerCase()).toContain('not to scale');
  expect(scaleNote).toContain(`seam ${doc.scenario_geometry.seam_mm.toFixed(1)} mm`);
  expect(scaleNote).toContain('station span 2.6 m');

  // no uncaught error; the only tolerated console error is THREE r160's
  // computeBoundingSphere NaN warning (headless-chromium quirk), filtered the
  // same way demo.spec.js filters it
  expect(pageErrors, 'uncaught page errors').toEqual([]);
  const realErrors = consoleErrors.filter((m) => !m.includes('computeBoundingSphere'));
  expect(realErrors, 'unexpected console errors').toEqual([]);
});

test('e2e playback: the scrub changes the depth that is drawn and labelled', async ({ page }) => {
  await run(page);

  const readout = page.locator('#readout');
  const label = async () => (await readout.textContent()).replace(/\s+/g, ' ');
  const first = await label();
  expect(first).toMatch(/window 1 of \d+/);
  expect(first).toMatch(/true depth \d+ µm/);
  expect(first).toMatch(/measured depth (\d+ µm|no light returned)/);

  // scrubbing to a later window replays that window's record instead
  const last = await page.evaluate(() => Number(document.querySelector('#scrub').max));
  expect(last).toBeGreaterThan(10);
  await setScrub(page, last);
  const scrubbed = await label();
  expect(scrubbed).not.toBe(first);
  expect(scrubbed).toContain(`window ${last + 1} of ${last + 1}`);
  expect(scrubbed).toMatch(/seam [\d.]+ mm of [\d.]+ mm/);

  // the label and the drawn beam follow the scrubber back and forth
  await setScrub(page, 0);
  expect(await label()).toBe(first);
  await setScrub(page, Math.floor(last / 2));
  const middle = await label();
  expect(middle).not.toBe(first);
  expect(middle).not.toBe(scrubbed);

  // the readout states the figure the report holds for that window
  const doc = await page.evaluate(() => JSON.parse(document.querySelector('#e2e-report').textContent));
  const point = doc.trace[Math.floor(last / 2)];
  expect(middle).toContain(Math.round(point.true_depth_um).toString());
  const statusText = await page.evaluate(() => document.querySelector('#status-line').innerText);
expect(statusText).toContain('replay paused');
});

test('e2e playback: the run button replays the recording', async ({ page }) => {
  await run(page);
  await expect(page.locator('#run')).toBeEnabled();
  await page.click('#run');
  await expect(page.locator('#status')).toContainText('replaying');
  await expect(page.locator('#run')).toHaveText(/Pause/);
  // it advances on its own, without any input
  await expect.poll(async () => (await page.locator('#readout').textContent())
    .match(/window (\d+) of/)?.[1], { timeout: 30000 })
    .not.toBe('1');
  await page.click('#run');
  await expect(page.locator('#run')).toHaveText(/Play the recorded run/);
  await expect(page.locator('#status')).toContainText('replay paused');
});
