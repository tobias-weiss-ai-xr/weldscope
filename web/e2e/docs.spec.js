const { test, expect } = require('@playwright/test');

// hash + non-blank count for a 2d canvas (clearRect leaves all-zero RGBA).
// Hash packs all four channels: OR-ing would collapse every opaque pixel
// to 255 and hide colour changes on filled canvases (docs-fft paints an
// opaque background).
const pixels = (page) => (sel) =>
  page.evaluate((s) => {
    const c = document.querySelector(s);
    const d = c.getContext('2d').getImageData(0, 0, c.width, c.height).data;
    let hash = 0, nonzero = 0;
    for (let i = 0; i < d.length; i += 4) {
      const p = (d[i] | (d[i + 1] << 8) | (d[i + 2] << 16) | (d[i + 3] << 24)) >>> 0;
      if (d[i + 3]) nonzero++;
      hash = (Math.imul(hash, 31) + p) | 0;
    }
    return { hash: hash >>> 0, nonzero };
  }, sel);

test('docs-fft: FFT explainer with live wasm demo', async ({ page }) => {
  const pageErrors = [];
  page.on('pageerror', (err) => pageErrors.push(String(err)));

  await page.goto('docs-fft.html');
  await expect(page.locator('h1')).toHaveText('How the OCT FFT pipeline works');
  await expect(page.locator('#demo')).toHaveCount(1);
  await expect(page.locator('#d_play')).toHaveCount(1);
  await expect(page.locator('#d_window')).toHaveCount(1);
  await expect(page.locator('#d_pad')).toHaveCount(0); // no-op toggle removed

  // wasm pipeline booted (initial text is "load wasm…" / "loading…")
  await expect(page.locator('#d_status'))
    .toContainText(/WASM core runs|ready/, { timeout: 15000 });

  const px = pixels(page);

  // step advances the phase: the demo canvas actually redraws
  const before = await px('#demo');
  await page.click('#d_play');
  expect((await px('#demo')).hash, 'step redraws the demo canvas')
    .not.toBe(before.hash);

  // toggling the Hann window changes the rendered spectrum
  const windowed = await px('#demo');
  await page.click('#d_window');
  expect((await px('#demo')).hash, 'Hann toggle changes the render')
    .not.toBe(windowed.hash);

  // the amplitude slider is wired (was a dead control before): it rescales
  // the spectrum and the A-scan, so the render changes
  const beforeAmp = await px('#demo');
  await page.evaluate(() => {
    const el = document.querySelector('#d_amp');
    el.value = '20';
    el.dispatchEvent(new Event('input', { bubbles: true }));
  });
  expect((await px('#demo')).hash, 'amp slider changes the render')
    .not.toBe(beforeAmp.hash);
  expect((await px('#demo')).nonzero, 'demo non-blank after toggles').toBeGreaterThan(0);

  expect(pageErrors, 'uncaught page errors').toEqual([]);
});

test('docs-pipeline: architecture page documents the WS01 wire format', async ({ page }) => {
  await page.goto('docs-pipeline.html');
  await expect(page.locator('h1')).toHaveText(/Pipeline/);
  await expect(page.locator('body')).toContainText('WS01');
});

test('docs pages reachable from the main-page nav', async ({ page }) => {
  await page.goto('./');
  await page.click('nav a[href="docs-fft.html"]');
  await expect(page.locator('h1')).toHaveText('How the OCT FFT pipeline works');

  await page.goBack();
  await page.click('nav a[href="docs-pipeline.html"]');
  await expect(page.locator('h1')).toHaveText(/Pipeline/);
});
