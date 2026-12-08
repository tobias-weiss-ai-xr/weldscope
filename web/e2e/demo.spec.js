const { test, expect } = require('@playwright/test');
const fs = require('fs');

// In-page canvas pixel summary: hash over all pixels + count of non-blank
// pixels (clearRect leaves all-zero RGBA, so nonzero > 0 proves drawing).
// NOTE: the hash packs all four channels - OR-ing them (r|g|b|a) would
// collapse every opaque pixel to 255 and miss colour changes on filled
// canvases (the docs-fft page paints an opaque background).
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

test('demo: wasm boot, canvases, controls, clean console', async ({ page }) => {
  const pageErrors = [];
  const consoleErrors = [];
  page.on('pageerror', (err) => pageErrors.push(String(err)));
  page.on('console', (msg) => {
    if (msg.type() === 'error') consoleErrors.push(msg.text());
  });

  await page.goto('./');
  await expect(page).toHaveTitle(/WeldScope/);

  // nav links to both docs pages
  await expect(page.locator('nav a[href="docs-fft.html"]')).toHaveCount(1);
  await expect(page.locator('nav a[href="docs-pipeline.html"]')).toHaveCount(1);

  // 2D canvases + 3D container exist
  await expect(page.locator('#ascan')).toHaveCount(1);
  await expect(page.locator('#trace')).toHaveCount(1);
  await expect(page.locator('#three')).toHaveCount(1);

  // WASM module loaded: spectra generated + 256 FFTs computed in-browser.
  await expect(page.locator('#status'))
    .toContainText('WASM fft computed 256 ascans', { timeout: 15000 });

  // #three receives the THREE.js renderer canvas
  await expect(page.locator('#three canvas')).toHaveCount(1, { timeout: 15000 });

  const px = pixels(page);

  // both 2D canvases actually drew something (non-blank pixels)
  expect((await px('#ascan')).nonzero, 'ascan non-blank').toBeGreaterThan(0);
  expect((await px('#trace')).nonzero, 'trace non-blank').toBeGreaterThan(0);

  // PLAY: recomputes a NEW weld run in-browser (fresh seed per click).
  // Regression coverage: the previous demo reused seed 7 on every click, so
  // Play showed zero visual change (identical pixels) — fixed by reseeding.
  const traceBefore = await px('#trace');
  const ascanBefore = await px('#ascan');
  await page.click('#play');
  await expect(page.locator('#status'))
    .toContainText(/recomputed 256 FFTs \(run 1\) in [\d.]+ ms/);
  const traceAfter = await px('#trace');
  const ascanAfter = await px('#ascan');
  expect(traceAfter.nonzero, 'trace non-blank after play').toBeGreaterThan(0);
  expect(ascanAfter.nonzero, 'ascan non-blank after play').toBeGreaterThan(0);
  expect(traceAfter.hash, 'play reseeded -> trace changed').not.toBe(traceBefore.hash);
  expect(ascanAfter.hash, 'play reseeded -> ascan changed').not.toBe(ascanBefore.hash);

  // frame slider within run 1: frame 200 redraws a different A-scan
  const ascanF0 = await px('#ascan');
  await page.evaluate(() => {
    const el = document.querySelector('#frame');
    el.value = '200';
    el.dispatchEvent(new Event('input', { bubbles: true }));
  });
  const ascanF200 = await px('#ascan');
  expect(ascanF200.nonzero, 'ascan non-blank on frame 200').toBeGreaterThan(0);
  expect(ascanF200.hash, 'frame 200 differs from frame 0 of same run')
    .not.toBe(ascanF0.hash);

  // second play -> run 2 with yet another seed: trace differs from run 1
  await page.click('#play');
  await expect(page.locator('#status')).toContainText(/\(run 2\)/);
  const traceRun2 = await px('#trace');
  expect(traceRun2.hash, 'run 2 differs from run 1').not.toBe(traceAfter.hash);
  // THREE canvas survives recomputes (cloud swapped, not page reload)
  await expect(page.locator('#three canvas')).toHaveCount(1);

  // no page errors; console errors allowed only for the known benign
  // THREE r160 computeBoundingSphere warning (headless-chromium quirk).
  // WASM panics surface as pageerror/console error — the filter must not
  // hide them.
  expect(pageErrors, 'uncaught page errors').toEqual([]);
  const realErrors = consoleErrors.filter((m) => !m.includes('computeBoundingSphere'));
  expect(realErrors, 'unexpected console errors').toEqual([]);
});

test('demo: defect windows on the trace, frame marker, readout', async ({ page }) => {
  const pageErrors = [];
  page.on('pageerror', (err) => pageErrors.push(String(err)));

  await page.goto('./');
  await expect(page.locator('#status'))
    .toContainText('WASM fft computed 256 ascans', { timeout: 15000 });

  // legend is visible and names all four defect kinds
  await expect(page.locator('#legend')).toBeVisible();
  for (const kind of ['spatter', 'incomplete', 'humping', 'pore']) {
    await expect(page.locator('#legend')).toContainText(kind);
  }

  // readout starts at frame 0, outside any defect window (custom recipe:
  // spatter 0.0004-0.0009 s, incomplete 0.0014-0.0022 s, humping 0.0024-
  // 0.0031 s on the 80 kHz base -> frames ~32-72, 112-176, 192-248)
  await expect(page.locator('#readout')).toContainText('frame 0');
  await expect(page.locator('#readout')).toContainText(/· ok$/);

  const setFrame = (f) => page.evaluate((v) => {
    const el = document.querySelector('#frame');
    el.value = String(v);
    el.dispatchEvent(new Event('input', { bubbles: true }));
  }, f);

  // count pixels within `tol` of an RGB triple
  const near = (rgb, tol) => (sel) =>
    page.evaluate(({ sel, rgb, tol }) => {
      const c = document.querySelector(sel);
      const d = c.getContext('2d').getImageData(0, 0, c.width, c.height).data;
      let n = 0;
      for (let i = 0; i < d.length; i += 4) {
        if (Math.abs(d[i] - rgb[0]) <= tol && Math.abs(d[i + 1] - rgb[1]) <= tol &&
            Math.abs(d[i + 2] - rgb[2]) <= tol) n++;
      }
      return n;
    }, { sel, rgb, tol });

  // Bands fill at globalAlpha 0.22 over a TRANSPARENT canvas (clearRect),
  // so getImageData reports the solid source colours with alpha < 1 — match
  // the pure hex values. tol 8 keeps red/orange/yellow mutually distinct on
  // the green channel.
  const band = (r, g, b) => [r, g, b];

  await setFrame(60); // inside spatter
  await expect(page.locator('#readout')).toContainText(/· \d+ bins · spatter$/);
  expect(await near([239, 68, 68], 8)('#trace'), 'spatter band drawn').toBeGreaterThan(0);
  expect(await near([255, 255, 255], 8)('#trace'), 'frame marker visible at 60').toBeGreaterThan(20);
  // the extracted keyhole peak is marked on the A-scan in the verdict colour
  expect(await near([239, 68, 68], 8)('#ascan'), 'ascan peak marker, spatter').toBeGreaterThan(0);

  await setFrame(150); // inside incomplete
  await expect(page.locator('#readout')).toContainText(/incomplete$/);
  expect(await near([245, 158, 11], 8)('#trace'), 'incomplete band drawn').toBeGreaterThan(0);

  await setFrame(220); // inside humping
  await expect(page.locator('#readout')).toContainText(/humping$/);
  expect(await near([250, 204, 21], 8)('#trace'), 'humping band drawn').toBeGreaterThan(0);

  // the marker moves with the slider (trace redraws, not just the A-scan)
  await setFrame(10);
  await expect(page.locator('#readout')).toContainText(/· \d+ bins · ok$/);
  expect(await near([74, 222, 128], 8)('#ascan'), 'ascan peak marker turns green outside a window')
    .toBeGreaterThan(0);
  expect(await near([239, 68, 68], 8)('#ascan'), 'spatter marker gone at frame 10').toBe(0);

  expect(pageErrors, 'uncaught page errors').toEqual([]);
});

test('demo: presets/scenarios, physical units and the seam record', async ({ page }) => {
  const pageErrors = [];
  const consoleErrors = [];
  page.on('pageerror', (err) => pageErrors.push(String(err)));
  page.on('console', (msg) => {
    if (msg.type() === 'error') consoleErrors.push(msg.text());
  });

  await page.goto('./');
  await expect(page.locator('#status'))
    .toContainText('WASM fft computed 256 ascans', { timeout: 15000 });

  // the demo says its data is synthetic
  await expect(page.locator('.synthetic'))
    .toContainText('Synthetic data: simulated OCT, no real sensor');

  // nav gained the two new docs pages
  await expect(page.locator('nav a[href="docs-defects.html"]')).toHaveCount(1);
  await expect(page.locator('nav a[href="docs-detect.html"]')).toHaveCount(1);

  // both selects are filled from wasm.builtin_presets_json(): custom first,
  // then the sensor presets and the three e-mobility scenarios.
  expect(await page.$$eval('#preset option', (os) => os.map((o) => o.value))).toEqual([
    'custom', 'coaxial-oct-250khz', 'literature-generic',
  ]);
  expect(await page.$$eval('#scenario option', (os) => os.map((o) => o.value))).toEqual([
    'custom', 'hairpin', 'busbar', 'battery-tab', 'dc-connector',
  ]);

  // the custom recipe has no physics block: bins and frames, no sensor figures
  await expect(page.locator('#trace')).toHaveAttribute('data-y-axis', 'bins');
  await expect(page.locator('#trace')).toHaveAttribute('data-x-axis', 'frames');
  expect(await page.locator('#trace-caption').textContent()).not.toContain('kHz');

  // a seam record was rendered straight from the page-load run
  await expect(page.locator('#report')).toContainText('record hash');
  await expect(page.locator('#report .chip')).toHaveCount(1);
  expect(await page.locator('#record-hash').textContent()).toMatch(/^[0-9a-f]{16}$/);
  await expect(page.locator('#report')).toContainText('depth (bins)');
  await expect(page.locator('#report')).toContainText('80 kHz');

  // choosing a preset replaces the recipe and resets the scenario list
  await page.selectOption('#preset', 'coaxial-oct-250khz');
  await expect(page.locator('#scenario')).toHaveValue('custom');
  await expect(page.locator('#status')).toContainText('coaxial-oct-250khz');
  await expect(page.locator('#status')).toContainText('WASM fft computed 256 ascans');

  // physical units: the trace axes switch to um/ms, the caption names the
  // sensor figures, and the readout shows the measured depth in micrometres
  await expect(page.locator('#trace')).toHaveAttribute('data-y-axis', 'um');
  await expect(page.locator('#trace')).toHaveAttribute('data-x-axis', 'ms');
  await expect(page.locator('#trace-caption')).toContainText('250 kHz');
  await expect(page.locator('#trace-caption')).toContainText('axial');
  await expect(page.locator('#trace-caption')).toContainText('synthetic data');
  await expect(page.locator('#readout')).toContainText(/· \d+ µm · ok$/);

  // the record of the preset run: recipe, rate, depth in um, defect events in
  // ms, verdict chip with a reason, record hash
  await expect(page.locator('#report')).toContainText('coaxial-oct-250khz');
  await expect(page.locator('#report')).toContainText('250 kHz');
  await expect(page.locator('#report')).toContainText('depth (µm)');
  await expect(page.locator('#report')).toContainText('ms');
  expect(await page.locator('#report .chip.nok').textContent()).toBe('nok');
  const defectRows = await page.$$eval('#report table.defects tbody tr', (tr) => tr.length);
  expect(defectRows, 'four expected windows + detected events').toBeGreaterThanOrEqual(4);
  expect(await page.locator('#report table.defects tbody tr').first().textContent())
    .toContain('expected (recipe)');

  // the trace still draws with the preset's own pixel content
  expect((await pixels(page)('#trace')).nonzero).toBeGreaterThan(0);
  expect((await pixels(page)('#ascan')).nonzero).toBeGreaterThan(0);

  // download: seam-<record_hash>.json, and the file is the record itself
  const [download] = await Promise.all([
    page.waitForEvent('download'),
    page.click('#download-report'),
  ]);
  expect(download.suggestedFilename()).toMatch(/^seam-[0-9a-f]{16}\.json$/);
  const saved = await download.path();
  const doc = JSON.parse(fs.readFileSync(saved, 'utf-8'));
  expect(doc.record_hash).toBe(download.suggestedFilename().replace(/^seam-|\.json$/g, ''));
  expect(doc.verdict.value).toBe('nok');
  expect(doc.ascan_rate_hz).toBe(250000);
  expect(doc.n_ascans).toBe(256);
  expect(doc.recipe).toContain('ascan_rate_hz');
  expect(doc.defects[0]).toMatchObject({ kind: 'spatter', expected: true });
  expect(doc.depth_um.median).toBeGreaterThan(0);

  // a scenario resets the preset list the other way round
  await page.selectOption('#scenario', 'hairpin');
  await expect(page.locator('#preset')).toHaveValue('custom');
  await expect(page.locator('#report')).toContainText('hairpin');
  await expect(page.locator('#trace-caption')).toContainText('250 kHz');
  const hashBefore = await page.locator('#record-hash').textContent();

  // Play reseeds whichever recipe is active: a new run -> a new record
  await page.click('#play');
  await expect(page.locator('#status'))
    .toContainText(/recomputed 256 FFTs \(run 1\) in [\d.]+ ms/);
  const hashAfter = await page.locator('#record-hash').textContent();
  expect(hashAfter).toMatch(/^[0-9a-f]{16}$/);
  expect(hashAfter, 'a fresh seed changes the record hash').not.toBe(hashBefore);

  expect(pageErrors, 'uncaught page errors').toEqual([]);
  const realErrors = consoleErrors.filter((m) => !m.includes('computeBoundingSphere'));
  expect(realErrors, 'unexpected console errors').toEqual([]);
});
