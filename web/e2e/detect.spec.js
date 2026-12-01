const { test, expect } = require('@playwright/test');

// In-page canvas pixel summary, same helper as demo.spec.js: clearRect leaves
// all-zero RGBA, so a nonzero count proves the canvas actually drew.
const pixels = (page) => (sel) =>
  page.evaluate((s) => {
    const c = document.querySelector(s);
    const d = c.getContext('2d').getImageData(0, 0, c.width, c.height).data;
    let hash = 0, nonzero = 0;
    for (let i = 0; i < d.length; i += 4) {
      const p = d[i] | d[i + 1] | d[i + 2] | d[i + 3];
      if (p) nonzero++;
      hash = (Math.imul(hash, 31) + p) | 0;
    }
    return { hash: hash >>> 0, nonzero };
  }, sel);

const setRange = (page, sel, value) =>
  page.evaluate(({ sel, value }) => {
    const el = document.querySelector(sel);
    el.value = String(value);
    el.dispatchEvent(new Event('input', { bubbles: true }));
  }, { sel, value });

test('docs-detect: pre-weld geometry check analysed in the browser', async ({ page }) => {
  const pageErrors = [];
  const consoleErrors = [];
  page.on('pageerror', (err) => pageErrors.push(String(err)));
  page.on('console', (msg) => {
    if (msg.type() === 'error') consoleErrors.push(msg.text());
  });

  await page.goto('docs-detect.html');
  await expect(page).toHaveTitle(/detect|geometry/i);

  // nav back to the demo and the other docs pages
  for (const href of ['index.html', 'docs-pipeline.html', 'docs-fft.html', 'docs-defects.html']) {
    await expect(page.locator(`nav a[href="${href}"]`)).toHaveCount(1);
  }

  // controls of the synthetic profile
  for (const id of ['step', 'gap', 'tilt', 'noise', 'rescan', 'profile', 'result', 'explanation']) {
    await expect(page.locator('#' + id)).toHaveCount(1);
  }
  await expect(page.locator('#step')).toHaveValue('800');
  await expect(page.locator('#gap')).toHaveValue('300');
  await expect(page.locator('#tilt')).toHaveValue('1.5');
  await expect(page.locator('#noise')).toHaveValue('10');

  // the profile canvas has non-blank pixels
  const px = pixels(page);
  expect((await px('#profile')).nonzero, 'profile non-blank').toBeGreaterThan(1000);

  // wasm booted: the verdict is one of the machine answers, not a placeholder
  await expect(page.locator('#verdict')).toHaveText(/OK|ADJUST/, { timeout: 15000 });
  await expect(page.locator('#result')).toContainText(/OK|ADJUST/);
  await expect(page.locator('#explanation')).toContainText(/weld/i);

  // measured numbers, with units, for every quantity of the JSON contract
  await expect(page.locator('#step-value')).toContainText(/\d/);
  await expect(page.locator('#step-value')).toContainText('µm');
  await expect(page.locator('#gap-value')).toContainText(/\d/);
  await expect(page.locator('#tilt-value')).toContainText(/°/);
  await expect(page.locator('#focus-value')).toContainText('µm');

  // a missing part (step 0) is NOK: nothing to weld
  await setRange(page, '#step', 0);
  await expect(page.locator('#verdict')).toHaveText('NOK');
  await expect(page.locator('#explanation')).toContainText(/do not weld/i);
  expect((await px('#profile')).nonzero, 'profile still drawn').toBeGreaterThan(1000);

  // rescan: a new noise realisation redraws a different profile
  const before = await px('#profile');
  await page.click('#rescan');
  const after = await px('#profile');
  expect(after.nonzero, 'profile non-blank after rescan').toBeGreaterThan(1000);
  expect(after.hash, 'rescan drew a new noise realisation').not.toBe(before.hash);

  expect(pageErrors, 'uncaught page errors').toEqual([]);
  expect(consoleErrors, 'unexpected console errors').toEqual([]);
});
