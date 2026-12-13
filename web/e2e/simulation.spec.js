const { test, expect } = require('@playwright/test');

// The whole-simulation map is a static page: no WASM, no fetch, no Three.js.
// It must load cleanly, say what it is (the words the task and the gate fix),
// show the whole chain stage by stage with a "models" / "does not" pair each,
// and link the pages it maps. Its nav link must exist on the three pages the
// task names, with their current-page markers untouched.
const TERMS = [
  'recipe', 'plant', 'a-scan', 'fft', 'depth', 'chain', 'control', 'actuator',
  'report', 'playback', 'mesh', 'classifier', 'features',
  'model-level', 'synthetic', 'not real time', 'no real sensor',
  'not a weld recipe', 'not to scale', 'predicted weld penetration',
  'multiphysics', 'molten metal',
];

test('simulation map: the whole chain, stage by stage, and what it is not', async ({ page }) => {
  const pageErrors = [];
  const consoleErrors = [];
  page.on('pageerror', (err) => pageErrors.push(String(err)));
  page.on('console', (msg) => {
    if (msg.type() === 'error') consoleErrors.push(msg.text());
  });

  await page.goto('simulation.html');
  await expect(page).toHaveTitle(/WeldScope/);
  await expect(page.locator('h1')).toHaveText('Whole-simulation map');

  // the page says what it is, in the words the gate fixes (read as rendered
  // text, so the wording has to be visible, not hidden in a comment)
  const body = (await page.locator('main').innerText()).replace(/\s+/g, ' ').toLowerCase();
  for (const term of TERMS) {
    expect(body, `the page must say '${term}'`).toContain(term);
  }
  await expect(page.locator('.synthetic')).toContainText('Synthetic data');
  await expect(page.locator('.synthetic')).toContainText('no real sensor');

  // the chain diagram and an ordered list of seven stages, each saying what
  // it models and what it does not
  await expect(page.locator('pre.chain')).toHaveCount(1);
  const stages = page.locator('ol.chain > li');
  await expect(stages).toHaveCount(7);
  const titles = [];
  for (let i = 0; i < 7; i++) {
    const stage = stages.nth(i);
    titles.push((await stage.locator('h3').innerText()).toLowerCase());
    await expect(stage.locator('dl.stage dt.models')).toHaveCount(1);
    await expect(stage.locator('dl.stage dt.not')).toHaveText('does not');
    await expect(stage.locator('dl.stage dd').nth(0)).not.toHaveText('');
    await expect(stage.locator('dl.stage dd').nth(1)).not.toHaveText('');
  }
  // the order of the chain is the task's order
  expect(titles[0]).toContain('recipe');
  expect(titles[1]).toContain('plant');
  expect(titles[2]).toContain('a-scans');
  expect(titles[3]).toContain('fft');
  expect(titles[4]).toMatch(/mesh.*control/);
  expect(titles[5]).toContain('actuator');
  expect(titles[6]).toContain('report');

  // every link on the page resolves to a file of this site or to the literature
  const local = await page.$$eval('a[href]', (as) =>
    as.map((a) => a.getAttribute('href')).filter((h) => h && !h.startsWith('http') && !h.startsWith('#')));
  expect([...new Set(local)].sort()).toEqual([
    'docs-defects.html', 'docs-detect.html', 'docs-fft.html', 'docs-pipeline.html',
    'e2e-weld.html', 'index.html', 'report/index.html', 'simulation.html',
  ]);
  for (const href of ['index.html', 'e2e-weld.html', 'report/index.html',
                      'docs-pipeline.html', 'docs-fft.html']) {
    expect(local.includes(href), `the page must link ${href}`).toBe(true);
  }
  // the literature link, and no other external resource (no CDN on this page)
  const external = await page.$$eval('a[href^="http"]', (as) => as.map((a) => a.href));
  expect(external.filter((u) => u.includes('docs/literature.md')).length).toBeGreaterThan(0);
  expect(external.filter((u) => !u.includes('github.com/tobias-weiss-ai-xr/weldscope/'))).toEqual([]);
  await expect(page.locator('script, link[rel="stylesheet"]:not([href="style.css"])')).toHaveCount(0);

  // this page is the current page in its own nav
  await expect(page.locator('nav a[href="simulation.html"][aria-current="page"]')).toHaveCount(1);

  expect(pageErrors, 'uncaught page errors').toEqual([]);
  expect(consoleErrors, 'console errors').toEqual([]);
});

test('simulation map: linked from the demo, the playback and the report, markers intact', async ({ page }) => {
  const pages = [
    ['./', 'simulation.html', 'index.html'],
    ['e2e-weld.html', 'simulation.html', 'e2e-weld.html'],
    ['report/index.html', '../simulation.html', null],
  ];
  for (const [url, href, marker] of pages) {
    await page.goto(url);
    // exactly one nav link to the map page
    await expect(page.locator(`nav a[href="${href}"]`)).toHaveCount(1);
    // the existing nav links survived
    expect(await page.locator('nav a[href*="docs/literature.md"], nav a[href$="docs-fft.html"]').count(),
           `${url}: existing nav links must survive`).toBeGreaterThan(0);
    if (marker) {
      await expect(page.locator(`nav a[href="${marker}"][aria-current="page"]`)).toHaveCount(1);
    }
  }
  // clicking the link from the demo reaches the page
  await page.goto('./');
  await page.click('nav a[href="simulation.html"]');
  await expect(page.locator('h1')).toHaveText('Whole-simulation map');
});

// The 2-D axisymmetric chain (MP-2D-SITE): a third diagram beside the model
// chain and the 1-D column, with its own ordered list of stage cards. Every
// phenomenological term the plan lists is named as rendered text, each stage
// keeps its "models" / "does not" pair, and the section keeps the page's
// disclaimers: model-level, phenomenological, not validated, no predicted
// penetration — and every "does not" still says what the term is not.
const TERMS_2D = [
  '2-d', 'axisymmetric', 'temperature-dependent', 'plume attenuation',
  'marangoni', 'melt pool width', 'keyhole radius', 'recoil pressure',
  'spatter', 'pore', 'optical a-scan', 'control / actuator', 'report',
  'multiphysics2d', 'phenomenological', 'not a validated cfd/fea simulation',
  'no predicted weld penetration', 'pool_at_rim',
];
// one "does not" per stage, in the chain's order: the vocabulary that keeps
// each term a labelled model choice rather than a solved or measured thing.
const NOT_TERMS_2D = [
  'not a cfd mesh', 'not property tables', 'not a second absorptivity',
  'phenomenological, not solved', 'not a weld-bead width', 'not a drilled hole',
  'not a load', 'not rates', 'it measures nothing', 'not evaluated',
  'not comparable',
];

test('simulation map: the 2-D axisymmetric chain, term by term, and what each term is not', async ({ page }) => {
  const pageErrors = [];
  page.on('pageerror', (err) => pageErrors.push(String(err)));

  await page.goto('simulation.html');
  const section = page.locator('section#axisymmetric');
  await expect(section.locator('h2')).toContainText('2-D axisymmetric chain');
  await expect(section.locator('h2')).toContainText('not validated');
  await expect(section.locator('pre.axisymmetric')).toHaveCount(1);

  // the terms, read as rendered text of the section itself
  const text = (await section.innerText()).replace(/\s+/g, ' ').toLowerCase();
  for (const term of TERMS_2D) {
    expect(text, `the 2-D section must say '${term}'`).toContain(term);
  }
  const cards = section.locator('ol.axisymmetric > li');
  for (let i = 0; i < NOT_TERMS_2D.length; i++) {
    const not = (await cards.nth(i).locator('dl.stage dd').nth(1).innerText())
      .replace(/\s+/g, ' ').toLowerCase();
    expect(not, `stage ${i + 1} must keep its "${NOT_TERMS_2D[i]}" disclaimer`)
      .toContain(NOT_TERMS_2D[i]);
  }

  // the diagram lists eleven numbered stages, and the cards repeat them in order
  const diagram = await section.locator('pre.axisymmetric').innerText();
  const numbers = [...diagram.matchAll(/^ ?(\d{1,2}) /gm)].map((m) => Number(m[1]));
  expect(numbers, 'the 2-D diagram numbers its stages 1..11').toEqual(
    [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11]);
  await expect(cards).toHaveCount(11);
  const titles = [];
  for (let i = 0; i < 11; i++) {
    const card = cards.nth(i);
    titles.push((await card.locator('h3').innerText()).toLowerCase());
    await expect(card.locator('dl.stage dt.models')).toHaveCount(1);
    await expect(card.locator('dl.stage dt.not')).toHaveText('does not');
    await expect(card.locator('dl.stage dd').nth(0)).not.toHaveText('');
    await expect(card.locator('dl.stage dd').nth(1)).not.toHaveText('');
    // every stage says where it lives in the code
    await expect(card.locator('p.where')).toContainText(/crates\/|field2d|stationmodel2d/i);
  }
  expect(titles[0]).toContain('axisymmetric field');
  expect(titles[1]).toContain('temperature-dependent');
  expect(titles[2]).toContain('plume');
  expect(titles[3]).toContain('marangoni');
  expect(titles[4]).toContain('melt pool width');
  expect(titles[5]).toContain('keyhole radius');
  expect(titles[6]).toContain('recoil pressure');
  expect(titles[7]).toMatch(/spatter.*pore/);
  expect(titles[8]).toContain('optical a-scan');
  expect(titles[9]).toMatch(/control.*actuator/);
  expect(titles[10]).toContain('report');

  // the page's banner names the 2-D chain and keeps its non-validation claim
  await expect(page.locator('.banner')).toContainText('2-D axisymmetric chain');
  await expect(page.locator('.banner')).toContainText('four labelled');
  await expect(page.locator('.banner')).toContainText('not a validated CFD/FEA simulation either');
  await expect(page.locator('.banner')).toContainText('not to scale');

  // the chains cross-reference each other, and the anchors resolve
  await expect(page.locator('a[href="#axisymmetric"]')).toHaveCount(2);
  await expect(page.locator('a[href="#p-thermal"]')).toHaveCount(1);
  await expect(page.locator('#axisymmetric')).toHaveCount(1);
  await expect(page.locator('#p-thermal')).toHaveCount(1);

  // the 1-D chain and the model chain are untouched: still 8 and 7 stages
  await expect(page.locator('ol.physical > li')).toHaveCount(8);
  await expect(page.locator('ol.chain > li')).toHaveCount(7);

  expect(pageErrors, 'uncaught page errors').toEqual([]);
});

// The published-anchor validation box (VALIDATION-SITE): the simulation page
// publishes the gap between the 2-D model and one published number, and keeps
// the honesty rules in the same box — not calibrated, model-vs-published and
// not a sensor measurement, no predicted weld penetration — so the anchor can
// never be read as an agreement, a pass or an accuracy figure.
const TERMS_VALIDATION = [
  'published anchor', 'sokolov', '0.68', '800 w', '175 mm/s', '20 ms',
  '0.088', 'residual', '0.592', 'not calibrated', 'model-vs-published',
  'no predicted weld penetration', 'doi:10.2351/7.0000336',
  'validate_anchors', 'validate_band', 'sensitivity band', '0.264', 'incidence projection', '0.000', '0.680', 'not an uncertainty', 'not a calibration', 'not a sensor measurement',
];
// wording that would turn the audit into a claim it must not make
const FORBIDDEN_VALIDATION = [
  /agrees? with the published/, /matches the published/, /within the published uncertainty/,
  /validated (the |this )?model/, /validation (passed|succeeded|success)/,
];

test('simulation map: the validation box publishes the gap and closes none of it', async ({ page }) => {
  const pageErrors = [];
  page.on('pageerror', (err) => pageErrors.push(String(err)));

  await page.goto('simulation.html');
  const box = page.locator('section#validation');
  await expect(box).toHaveCount(1);
  await expect(box).toBeVisible();
  await expect(box.locator('h2')).toContainText(/validation/i);
  await expect(box.locator('h2')).toContainText(/not closed/);

  // the numbers and the rules, read as rendered text of the box itself
  const text = (await box.innerText()).replace(/\s+/g, ' ').toLowerCase();
  for (const term of TERMS_VALIDATION) {
    expect(text, `the validation box must say '${term}'`).toContain(term);
  }
  for (const re of FORBIDDEN_VALIDATION) {
    expect(re.test(text), `the validation box must not claim ${re}`).toBe(false);
  }

  // the three numbers of the audit sit in a table: anchor, prediction, residual
  const rows = box.locator('table.audit tbody tr');
  await expect(rows).toHaveCount(6);
  const numbers = [];
  for (let i = 0; i < 6; i++) {
    numbers.push((await rows.nth(i).locator('td.num').innerText()).replace(/\s+/g, ' '));
  }
  expect(numbers[0]).toContain('0.68');
  expect(numbers[1]).toContain('0.088');
  expect(numbers[2]).toContain('0.592');
  expect(numbers[3].toLowerCase()).toContain('not calibrated');
  expect(numbers[4]).toContain('0.264');
  expect(numbers[5]).toContain('0.000');
  // the residual row is the one that carries the gap, and it says the sign
  await expect(rows.nth(2)).toContainText('model − published');
  await expect(rows.nth(2).locator('td.num')).toContainText('−');

  // the box is linked from the page's own list of what it is not, and points
  // at the audit document and the two gates that keep it honest
  await expect(page.locator('section#not a[href="#validation"]')).toHaveCount(1);
  await expect(box.locator('a[href*="docs/validation.md"]')).toHaveCount(1);
  await expect(box).toContainText('gate_t41_validation.py');
  await expect(box).toContainText('gate_t42_validation_site.py');
  // the banner names it, so the box is findable from the top of the page
  await expect(page.locator('.banner')).toContainText('published-anchor audit');
  await expect(page.locator('.banner')).toContainText('not calibrated');

  // the rest of the page kept its own disclaimers
  const body = (await page.locator('main').innerText()).replace(/\s+/g, ' ').toLowerCase();
  expect(body).toContain('synthetic');
  expect(body).toContain('no predicted weld penetration');
  expect(body).toContain('not to scale');

  expect(pageErrors, 'uncaught page errors').toEqual([]);
});

// The 2025-2026 frontier box (FRONTIER-SITE): the simulation page publishes
// the frontier reading - adaptive maximum intensity projection, autonomous
// calibration, seam localization and TRUMPF as provenance - and never lets a
// published method become a feature or a measurement.
const TERMS_FRONTIER = [
  '2025', '2026', 'frontier', 'adaptive maximum intensity projection',
  'autonomous calibration', 'seam localization', 'trumpf', 'not a measurement',
];

test('simulation map: the frontier box talks about 2025-2026 methods, none implemented, none measured', async ({ page }) => {
  const pageErrors = [];
  page.on('pageerror', (err) => pageErrors.push(String(err)));

  await page.goto('simulation.html');
  const box = page.locator('section#frontier');
  await expect(box).toHaveCount(1);
  await expect(box).toBeVisible();
  await expect(box.locator('h2')).toContainText(/2025\u20132026|2025-2026/);
  await expect(box.locator('h2')).toContainText(/frontier/i);

  const text = (await box.innerText()).replace(/\s+/g, ' ').toLowerCase();
  for (const term of TERMS_FRONTIER) {
    expect(text, `the frontier box must say '${term}'`).toContain(term);
  }
  // reading is not implementing, and quoting is not measuring
  expect(text).toContain('not implemented');
  await expect(page.locator('.banner')).toContainText('2025');
  await expect(page.locator('.banner a[href="#frontier"]')).toHaveCount(1);

  // the full reading is one click away, as a document of this repository
  const frontierLinks = await page.$$eval('a[href*="docs/frontier-welding.md"]',
    (as) => as.map((a) => a.href));
  expect(frontierLinks.length).toBeGreaterThan(0);

  expect(pageErrors, 'uncaught page errors').toEqual([]);
});

// The modality box (MODALITY-SITE): OCT stays the direct-depth signal, ML
// augments it, and every published number next to the model keeps its source
// and its level - none of them a measurement of WeldScope, none of them a
// predicted weld penetration.
const TERMS_MODALITY = [
  'not superseded', 'direct depth', 'ml augments', 'modality',
  '0.041', '0.1136', '1.79', '0.049', '106.548',
  'not a measurement', 'no predicted weld penetration',
];
const FORBIDDEN_MODALITY = [
  'agrees with the published', 'matches the published',
  'validated the model', 'accuracy of weldscope', 'measurement by weldscope',
];

test('simulation map: the modality box keeps OCT as the direct depth and ML as its augmenter', async ({ page }) => {
  const pageErrors = [];
  page.on('pageerror', (err) => pageErrors.push(String(err)));

  await page.goto('simulation.html');
  const box = page.locator('section#modality');
  await expect(box).toHaveCount(1);
  await expect(box).toBeVisible();
  await expect(box.locator('h2')).toContainText(/not superseded/i);

  // quoted numbers sit in a table with a level-and-meaning column
  const rows = box.locator('table.audit tbody tr');
  await expect(rows).toHaveCount(5);

  const text = (await box.innerText()).replace(/\s+/g, ' ').toLowerCase();
  for (const term of TERMS_MODALITY) {
    expect(text, `the modality box must say '${term}'`).toContain(term);
  }

  // the whole page must not claim an agreement, a validation or an accuracy
  const body = (await page.locator('main').innerText()).replace(/\s+/g, ' ').toLowerCase();
  for (const claim of FORBIDDEN_MODALITY) {
    expect(body, `the page must not claim '${claim}'`).not.toContain(claim);
  }

  // the audit document is linked, and the box cross-references the frontier box
  const auditLinks = await page.$$eval('a[href*="docs/modality-audit.md"]',
    (as) => as.map((a) => a.href));
  expect(auditLinks.length).toBeGreaterThan(0);
  await expect(page.locator('.banner a[href="#modality"]')).toHaveCount(1);
  await expect(box.locator('a[href="#frontier"]')).toHaveCount(1);

  expect(pageErrors, 'uncaught page errors').toEqual([]);
});

// The transport box (TRANSPORT): the 250 kHz loop is FPGA-local; fibre/EtherCAT
// carries batched depth values; HTTP is supervisory and is not in the loop.
const TERMS_TRANSPORT = [
  'fpga-local', '250 khz', 'ethercat', 'http', 'supervisory',
  'not in the real-time loop', '20–50 ms', 'not a measured trace',
];
const FORBIDDEN_TRANSPORT = [
  'http closes the loop', 'http meets 250 khz', 'measured http latency',
  'validated transport',
];

test('simulation map: the transport box keeps the fast loop FPGA-local and HTTP supervisory', async ({ page }) => {
  const pageErrors = [];
  page.on('pageerror', (err) => pageErrors.push(String(err)));

  await page.goto('simulation.html');
  const box = page.locator('section#transport');
  await expect(box).toHaveCount(1);
  await expect(box).toBeVisible();
  await expect(box.locator('h2')).toContainText(/transport/i);

  const text = (await box.innerText()).replace(/\s+/g, ' ').toLowerCase();
  for (const term of TERMS_TRANSPORT) {
    expect(text, `the transport box must say '${term}'`).toContain(term);
  }
  for (const claim of FORBIDDEN_TRANSPORT) {
    expect(text, `the transport box must not claim '${claim}'`).not.toContain(claim);
  }

  const links = await page.$$eval('a[href*="docs/design-station.md"]',
    (as) => as.map((a) => a.href));
  expect(links.length).toBeGreaterThan(0);
  expect(pageErrors, 'uncaught page errors').toEqual([]);
});

// The OCT product design-sweep box (OCT-PRODUCT-SITE): the simulation page
// publishes the software-only sweep as two compact tables of trade-offs —
// rate, latency, area, drops — and keeps every caveat inside the same box, so
// a model count can never be read as a measured product figure: synthetic,
// not calibrated, a sensor-class reference, no hardware validation and no
// predicted weld penetration. The numbers are the ones the example prints
// (`cargo run -q -p pipeline --example oct_product_sweep`), pinned here so the
// page cannot drift from the model, and the box names no vendor.
const TERMS_OCT_PRODUCT = [
  'design sweep', 'synthetic', 'not calibrated', 'sensor-class',
  'no hardware validation', 'no predicted weld penetration', 'no vendor is named',
  // the four trade-off axes the task names
  'rate', 'latency', 'area', 'drops',
  // the sensor-class reference the example reprints from the preset
  '250 khz', '12 µm', '0.5–5 mm', '820–860 nm',
  // the sensor-class design across the swept rates: period, demand, area
  '25.000 µs', '10.000 µs', '4.000 µs', '3.205 µs', '2.000 µs', '2.852 µs',
  '64 dsp48', '6 bram36', '6576', '11644',
  // the trade-off rows: headroom bought with tiles, at both clocks
  '13152', '23289', '26303', '46577', '128', '256',
  '351 khz', '674 khz', '1351 khz', '842 khz', '1429 khz', '600 mhz',
  // the caveats that keep those rows model-level
  'stress anchor', '6 of 32', 'no timing closure', 'design point',
  'estimate, not a synthesis result', '±20 %', 'assumption',
  'docs/oct-product-design.md', 'oct_product_sweep', 'gate_t61_oct_product_design.py',
];
// wording that would turn the sweep into a claim it must not make
const FORBIDDEN_OCT_PRODUCT = [
  /measured product/, /silicon (proves|meets|shows)/,
  /validated (the |this )?(design|sweep|mesh)/, /timing closure (met|achieved|proven|closed)/,
  /accuracy of weldscope/, /calibrated (depth error|accuracy)/, /predicts? weld penetration/,
];

test('simulation map: the OCT product box publishes the design sweep with its caveats', async ({ page }) => {
  const pageErrors = [];
  page.on('pageerror', (err) => pageErrors.push(String(err)));

  await page.goto('simulation.html');
  const box = page.locator('section#oct-product');
  await expect(box).toHaveCount(1);
  await expect(box).toBeVisible();
  await expect(box.locator('h2')).toContainText(/design sweep/i);
  await expect(box.locator('h2')).toContainText(/synthetic/i);
  await expect(box.locator('h2')).toContainText(/not calibrated/i);
  await expect(box.locator('h2')).toContainText(/no hardware validation/i);

  // the caveats, read as rendered text of the box itself
  const text = (await box.innerText()).replace(/\s+/g, ' ').toLowerCase();
  for (const term of TERMS_OCT_PRODUCT) {
    expect(text, `the OCT product box must say '${term}'`).toContain(term);
  }
  for (const re of FORBIDDEN_OCT_PRODUCT) {
    expect(re.test(text), `the OCT product box must not claim ${re}`).toBe(false);
  }

  // table 1: rate, latency, area and drops for the sensor-class design —
  // five swept rates, the stress anchor last, and it is the row that drops
  const tables = box.locator('table.audit');
  await expect(tables).toHaveCount(2);
  for (const table of [tables.nth(0), tables.nth(1)]) {
    await expect(table.locator('caption')).toHaveCount(1);
    const heads = await table.locator('thead th[scope="col"]').count();
    expect(heads, 'every column has a scoped header').toBeGreaterThan(0);
    for (let i = 0; i < heads; i++) {
      await expect(table.locator('tbody tr').first().locator('td').nth(i)).toHaveCount(1);
    }
  }
  const rates = tables.nth(0).locator('tbody tr');
  await expect(rates).toHaveCount(5);
  const rateRows = [];
  for (let i = 0; i < 5; i++) {
    rateRows.push((await rates.nth(i).innerText()).replace(/\s+/g, ' ').toLowerCase());
  }
  expect(rateRows[0]).toContain('40 khz');
  expect(rateRows[1]).toContain('100 khz');
  expect(rateRows[2]).toContain('250 khz');
  expect(rateRows[3]).toContain('312 khz');
  expect(rateRows[4]).toContain('500 khz');
  // 250 kHz is 4 µs per A-scan, served by a 2.852 µs modelled demand
  expect(rateRows[2]).toContain('4.000 µs');
  expect(rateRows[2]).toContain('2.852 µs');
  expect(rateRows[2]).toContain('64 dsp48');
  expect(rateRows[2]).toContain('6 bram36');
  // four rates keep the queue, the stress anchor does not: the last cell of
  // each row is its drop count, read as its own cell so a period cannot pose
  // as one
  for (let i = 0; i < 4; i++) {
    await expect(rates.nth(i).locator('td').last()).toHaveText('0');
    await expect(rates.nth(i).locator('td.meets')).toHaveText('yes');
    await expect(rates.nth(i).locator('td').nth(2)).toHaveText('2.852 µs');
  }
  await expect(rates.nth(4).locator('td').last()).toHaveText('6 of 32');
  await expect(rates.nth(4).locator('td.meets')).toHaveText('no');
  await expect(rates.nth(4)).toHaveClass(/gap/);

  // table 2: the Pareto front — least DSP48 first, ceilings rising with tiles
  const front = tables.nth(1).locator('tbody tr');
  await expect(front).toHaveCount(5);
  const designs = [];
  for (let i = 0; i < 5; i++) {
    designs.push((await front.nth(i).innerText()).replace(/\s+/g, ' ').toLowerCase());
  }
  expect(designs[0]).toContain('16 tiles × 4 dsp @ 250 mhz');
  expect(designs[0]).toContain('351 khz');
  expect(designs[1]).toContain('32 tiles × 4 dsp @ 250 mhz');
  expect(designs[1]).toContain('674 khz');
  expect(designs[2]).toContain('64 tiles × 4 dsp @ 250 mhz');
  expect(designs[2]).toContain('1351 khz');
  expect(designs[3]).toContain('600 mhz');
  expect(designs[3]).toContain('842 khz');
  expect(designs[4]).toContain('1429 khz');

  // the box is linked from the banner and from the page's document list, and
  // the full sweep is one click away as a document of this repository
  await expect(page.locator('.banner a[href="#oct-product"]')).toHaveCount(1);
  await expect(page.locator('.banner')).toContainText('sensor-class');
  const docLinks = await page.$$eval('a[href*="docs/oct-product-design.md"]',
    (as) => as.map((a) => a.href));
  expect(docLinks.length).toBeGreaterThan(0);
  await expect(box.locator('a[href*="docs/oct-product-design.md"]')).toHaveCount(1);

  // the rest of the page kept its own disclaimers, and its link set is intact
  const body = (await page.locator('main').innerText()).replace(/\s+/g, ' ').toLowerCase();
  expect(body).toContain('no real sensor');
  expect(body).toContain('not to scale');
  await expect(page.locator('ol.chain > li')).toHaveCount(7);
  await expect(page.locator('ol.physical > li')).toHaveCount(8);
  await expect(page.locator('ol.axisymmetric > li')).toHaveCount(11);

  expect(pageErrors, 'uncaught page errors').toEqual([]);
});

// The simulated machine box (MACHINE-ERROR-SITE): the simulation page publishes
// the machine between the actuator and the plant as seven separated error
// sources — power drift, speed error, tracking offset, defocus, calibration
// bias, spatter and the actuator's own lag and saturation — plus the error
// budget the example prints (`cargo run -q -p sim --example machine_error`).
// Every number is model-level and comes from docs/machine-error.md §7; none is
// a measured error, no vendor is named, and every caveat stays inside the same
// box: synthetic, not calibrated, no hardware validation, no predicted weld
// penetration.
const TERMS_MACHINE = [
  'machine error', 'error sources', 'error budget', 'power drift',
  'speed error', 'tracking', 'defocus', 'calibration bias', 'spatter',
  'actuator lag and saturation', 'synthetic', 'not calibrated',
  'no hardware validation', 'no predicted weld penetration', 'no vendor is named',
  'assumption', 'model choice', 'none measured',
  // the operating point, the recipe and the read window the budget runs on
  '650 w', 'battery-tab.json', '250 khz', '2500', '10.0 ms',
  // the inputs, one labelled model choice each
  '+60.0 w', '+1500.0 w/s', '+0.050 frac', '20.0 µm off the keyhole',
  '20.0 µm focal offset', '+25.0 µm', '30.0 µm at 500 hz',
  // the actuator's own clamp and lag
  '520–780 w', '130 w', '24 ms', '900 w', '702.2 w', '750.0 w',
  // the provenance of every line
  'docs/machine-error.md', 'machine_error', 'crates/sim/src/machine.rs',
  'config/scenarios/machine-error.json', 'gate_t67_machine_site.py',
];
// wording that would turn the budget into a claim it must not make
const FORBIDDEN_MACHINE = [
  /measured (machine )?error/, /machine accuracy of weldscope/,
  /validated (the |this )?machine/, /calibrated against a (real )?machine/,
  /predicts? weld penetration/, /all sources add up/,
];

test('simulation map: the machine error box publishes the sources, the budget and its caveats', async ({ page }) => {
  const pageErrors = [];
  page.on('pageerror', (err) => pageErrors.push(String(err)));

  await page.goto('simulation.html');
  const box = page.locator('section#machine-error');
  await expect(box).toHaveCount(1);
  await expect(box).toBeVisible();
  await expect(box.locator('h2')).toContainText(/machine/i);
  await expect(box.locator('h2')).toContainText(/synthetic/i);
  await expect(box.locator('h2')).toContainText(/not calibrated/i);
  await expect(box.locator('h2')).toContainText(/no hardware validation/i);

  // the caveats, read as rendered text of the box itself
  const text = (await box.innerText()).replace(/\s+/g, ' ').toLowerCase();
  for (const term of TERMS_MACHINE) {
    expect(text, `the machine error box must say '${term}'`).toContain(term);
  }
  for (const re of FORBIDDEN_MACHINE) {
    expect(re.test(text), `the machine error box must not claim ${re}`).toBe(false);
  }

  // three tables: the sources, the budget against the ideal machine, and what
  // each term moved — every column with a scoped header and no ragged row
  const tables = box.locator('table.audit');
  await expect(tables).toHaveCount(3);
  for (const table of [tables.nth(0), tables.nth(1), tables.nth(2)]) {
    await expect(table.locator('caption')).toHaveCount(1);
    const heads = await table.locator('thead th[scope="col"]').count();
    expect(heads, 'every column has a scoped header').toBeGreaterThan(0);
    const rows = table.locator('tbody tr');
    for (let i = 0; i < await rows.count(); i++) {
      await expect(rows.nth(i).locator('td')).toHaveCount(heads);
    }
  }

  // table 1: the seven sources, in the order the model separates them, and
  // the last one is the actuator — the laser's clamp, not a machine error
  const sources = tables.nth(0).locator('tbody tr');
  await expect(sources).toHaveCount(7);
  const names = [];
  for (let i = 0; i < 7; i++) {
    names.push((await sources.nth(i).locator('td').first().innerText()).toLowerCase());
  }
  expect(names[0]).toContain('power drift');
  expect(names[1]).toContain('speed error');
  expect(names[2]).toContain('tracking');
  expect(names[3]).toContain('defocus');
  expect(names[4]).toContain('calibration bias');
  expect(names[5]).toContain('spatter');
  expect(names[6]).toContain('actuator lag and saturation');
  await expect(sources.nth(6)).toContainText("laser's clamp");
  // only the physics-moving sources say they move the true depth
  for (const i of [0, 1, 5]) {
    await expect(sources.nth(i).locator('td').last()).toContainText(/^yes/);
  }
  for (const i of [2, 3, 4]) {
    await expect(sources.nth(i).locator('td').last()).toHaveText('no');
  }

  // the numeric cells of a row, read in the table's column order
  const cells = async (row) => {
    const out = [];
    const tds = row.locator('td.num');
    for (let i = 0; i < await tds.count(); i++) {
      out.push((await tds.nth(i).innerText()).replace(/\s+/g, ' '));
    }
    return out;
  };

  // table 2: the budget, each source alone against the same ideal machine
  const budget = tables.nth(1).locator('tbody tr');
  await expect(budget).toHaveCount(8);
  expect(await cells(budget.nth(0)), 'the ideal machine').toEqual(
    ['620.0', '175.0', '638.0', '638.0', '1.000', '0.0']);
  expect(await cells(budget.nth(1)), 'power drift digs deeper').toEqual(
    ['689.0', '175.0', '654.9', '654.9', '1.000', '2.9']);
  expect(await cells(budget.nth(2)), 'a speed error goes faster and shallower').toEqual(
    ['620.0', '183.8', '607.6', '607.6', '1.000', '0.0']);
  expect(await cells(budget.nth(3)), 'tracking costs the gain and no depth').toEqual(
    ['620.0', '175.0', '638.0', '638.0', '0.654', '0.0']);
  expect(await cells(budget.nth(5)), 'calibration moves the report only').toEqual(
    ['620.0', '175.0', '638.0', '663.0', '1.000', '0.0']);
  expect(await cells(budget.nth(6)), 'spatter widens the depth, not its mean').toEqual(
    ['620.0', '175.0', '638.0', '638.0', '1.000', '59.4']);
  expect(await cells(budget.nth(7)), 'all sources at once').toEqual(
    ['689.0', '183.8', '623.7', '648.7', '0.654', '60.6']);

  // table 3: what each term moved against that ideal machine — the report
  // error is the calibration bias alone, and the terms do not simply add
  const deltas = tables.nth(2).locator('tbody tr');
  await expect(deltas).toHaveCount(8);
  expect(await cells(deltas.nth(0)), 'power drift').toEqual(
    ['+69.0', '+16.9', '+16.9', '+0.0', '1.000']);
  expect(await cells(deltas.nth(1)), 'speed error').toEqual(
    ['+0.0', '−30.4', '−30.4', '+0.0', '1.000']);
  expect(await cells(deltas.nth(2)), 'tracking').toEqual(
    ['+0.0', '+0.0', '+0.0', '+0.0', '0.654']);
  expect(await cells(deltas.nth(4)), 'calibration').toEqual(
    ['+0.0', '+0.0', '+25.0', '+25.0', '1.000']);
  // the last two rows carry two non-numeric cells, so read every cell of
  // them: term, dW, d true, d measured, report error, gain
  const everyCell = async (row) => {
    const out = [];
    const tds = row.locator('td');
    for (let i = 0; i < await tds.count(); i++) {
      out.push((await tds.nth(i).innerText()).replace(/\s+/g, ' '));
    }
    return out;
  };
  const summed = await everyCell(deltas.nth(6));
  const together = await everyCell(deltas.nth(7));
  expect(summed).toEqual(['sum of terms', '—', '−13.5', '+11.5', '+25.0', '—']);
  expect(together).toEqual(['all on', '+69.0', '−14.3', '+10.7', '+25.0', '0.654']);
  expect(summed[2], 'the budget is not additive: the sum is not the whole')
    .not.toBe(together[2]);
  // with every source on, the report error is still exactly the bias
  expect(together[4]).toBe('+25.0');

  // the box is linked from the banner and from the page's list of what it is
  // not, and the full model is one click away as a document of this repository
  await expect(page.locator('.banner a[href="#machine-error"]')).toHaveCount(1);
  await expect(page.locator('section#not a[href="#machine-error"]')).toHaveCount(1);
  await expect(box.locator('a[href*="docs/machine-error.md"]')).toHaveCount(1);
  const docLinks = await page.$$eval('a[href*="docs/machine-error.md"]',
    (as) => as.map((a) => a.href));
  expect(docLinks.length).toBeGreaterThan(0);

  // the rest of the page kept its own disclaimers and its three chains
  const body = (await page.locator('main').innerText()).replace(/\s+/g, ' ').toLowerCase();
  expect(body).toContain('no real sensor');
  expect(body).toContain('not to scale');
  await expect(page.locator('ol.chain > li')).toHaveCount(7);
  await expect(page.locator('ol.physical > li')).toHaveCount(8);
  await expect(page.locator('ol.axisymmetric > li')).toHaveCount(11);

  expect(pageErrors, 'uncaught page errors').toEqual([]);
});

// The OCT software value box (OCT-VALUE-SITE): the simulation page publishes
// the four software-only layers of docs/oct-software.md — the virtual OCT
// bench, the sensitivity band, the software-in-the-loop replay and the decision
// matrix with its Pareto front — as compact tables of what the examples print
// (`cargo run -q -p core --example virtual_oct_bench`, `--example
// oct_sensor_sensitivity`, `cargo run -q -p pipeline --example oct_software_hil`
// and `--example oct_decision_matrix`), and keeps every caveat inside the same
// box: synthetic, not calibrated, no hardware validation, no predicted weld
// penetration and no vendor named. Nothing in it is a measured OCT accuracy:
// every residual is a processing-chain residual on synthetic A-scans, and every
// band an envelope of stated label errors.
const TERMS_OCT_VALUE = [
  // the four layers the task names
  'virtual oct', 'sensitivity band', 'software-in-the-loop', 'decision matrix',
  'pareto',
  // the caveats, each one visible in the box itself
  'synthetic', 'not calibrated', 'no hardware validation',
  'no predicted weld penetration', 'no vendor is named',
  'processing-chain residual', 'measurement uncertainty',
  // the virtual bench: the depth that was written, and the depth that came back
  '5.8738 µm', '250.0 µm', '2000.0 µm', '0.201 µm', '0.034 depth bins',
  '0.151 µm', '2.938 µm', '24.37 pixels', '9.744 µm', '5 depth bins',
  // the sensitivity band: one labelled sensor assumption moved at a time
  'refractive index', 'k-grid misalignment', 'calibration bias',
  'detector noise', 'source noise', '80.03 µm', '42.75 µm', '20.17 µm',
  '13.62', '7.28', '3.43', '160.06 µm', '±4 % of depth', '16 %', '27×',
  // the software-in-the-loop replay: one synthetic seam, two controllers
  'in-tolerance fraction', '1.000', '0.679', '50.3 µm', '62.0 µm', '0.929',
  'pass', 'scrap', '5.7 µm', '0.71 depth bins', '520.0–650.0 w', '6.86 µs',
  '8960 a-scans',
  // the decision matrix, its ranking and its Pareto front
  'stage speed error', 'spatter / instability', 'sample-arm refractive index',
  'laser power drift', 'k-grid span label', 'depth-scale calibration factor',
  'chain read resolution', 'fixed-point fft', 'defocus', 'tracking / beam offset',
  '638 µm', '30.4 µm', '29.7 µm', '25.5 µm', '16.9 µm', '12.8 µm', '6.4 µm',
  '2.5 µm', '80.0 µm', '40.0 µm', '20.0 µm', '7 of 12 designs are dominated',
  '351 / 674 / 1351 khz', '842 / 1429 khz', '351 khz', 'a1', '64 dsp48',
  // the provenance of every row
  'docs/oct-software.md', 'virtual_oct_bench', 'oct_sensor_sensitivity',
  'oct_software_hil', 'oct_decision_matrix', 'gate_t68_virtual_oct.py',
  'gate_t69_oct_sensitivity.py', 'gate_t70_oct_software_hil.py',
  'gate_t71_oct_decision.py', 'gate_t72_oct_value_site.py',
];
// wording that would turn the box into a claim it must not make
const FORBIDDEN_OCT_VALUE = [
  /measured (oct |sensor |depth )?accuracy/, /accuracy of weldscope/,
  /validated (the |this )?(bench|chain|loop|model)/, /calibrated against/,
  /measurement uncertainty of (the |this |our )?(sensor|chain|bench)/,
  /predicts? weld penetration/, /hardware validated/, /in silicon/,
];

// the cells of one row, whitespace-collapsed, in the table's column order
const rowCells = async (row) => {
  const out = [];
  const tds = row.locator('td');
  for (let i = 0; i < await tds.count(); i++) {
    out.push((await tds.nth(i).innerText()).replace(/\s+/g, ' '));
  }
  return out;
};

test('simulation map: the OCT value box publishes the four software layers and their caveats', async ({ page }) => {
  const pageErrors = [];
  page.on('pageerror', (err) => pageErrors.push(String(err)));

  await page.goto('simulation.html');
  const box = page.locator('section#oct-value');
  await expect(box).toHaveCount(1);
  await expect(box).toBeVisible();
  await expect(box.locator('h2')).toContainText(/virtual oct/i);
  await expect(box.locator('h2')).toContainText(/sensitivity band/i);
  await expect(box.locator('h2')).toContainText(/decision/i);
  await expect(box.locator('h2')).toContainText(/synthetic/i);
  await expect(box.locator('h2')).toContainText(/not calibrated/i);
  await expect(box.locator('h2')).toContainText(/no hardware validation/i);

  // the four layers and every caveat, read as rendered text of the box itself
  const text = (await box.innerText()).replace(/\s+/g, ' ').toLowerCase();
  for (const term of TERMS_OCT_VALUE) {
    expect(text, `the OCT value box must say '${term}'`).toContain(term);
  }
  for (const re of FORBIDDEN_OCT_VALUE) {
    expect(re.test(text), `the OCT value box must not claim ${re}`).toBe(false);
  }

  // five tables, one per layer: the bench, the band by axis, the band per
  // target, the loop and the ranking — every column with a scoped header and
  // no ragged row
  const tables = box.locator('table.audit');
  await expect(tables).toHaveCount(5);
  for (let t = 0; t < 5; t++) {
    const table = tables.nth(t);
    await expect(table.locator('caption')).toHaveCount(1);
    const heads = await table.locator('thead th[scope="col"]').count();
    expect(heads, `table ${t + 1}: every column has a scoped header`).toBeGreaterThan(0);
    const rows = table.locator('tbody tr');
    for (let i = 0; i < await rows.count(); i++) {
      await expect(rows.nth(i).locator('td'), `table ${t + 1} row ${i + 1}`)
        .toHaveCount(heads);
    }
  }

  // table 1 — the virtual bench: six synthetic depths, and the worst residual
  // of the run is the 1500 µm target's 0.201 µm
  const bench = tables.nth(0).locator('tbody tr');
  await expect(bench).toHaveCount(6);
  expect(await rowCells(bench.nth(0)), 'the 250 µm target').toEqual(
    ['250.0 µm', '249.86 µm', '−0.136 µm', '0.068 µm', '2.938 µm', '0.05', '100 %']);
  expect(await rowCells(bench.nth(4)), 'the worst residual of the bench').toEqual(
    ['1500.0 µm', '1500.20 µm', '+0.201 µm', '0.151 µm', '2.941 µm', '0.07', '100 %']);
  expect(await rowCells(bench.nth(5)), 'the deepest synthetic target').toEqual(
    ['2000.0 µm', '2000.01 µm', '+0.011 µm', '0.016 µm', '2.937 µm', '0.00', '100 %']);

  // table 2 — the band by axis: the depth-proportional labels first, the two
  // noise axes at 0.03 depth bins and last
  const axes = tables.nth(1).locator('tbody tr');
  await expect(axes).toHaveCount(5);
  expect(await rowCells(axes.nth(0)), 'a wrong index is the widest axis').toEqual(
    ['sample-arm refractive index', 'group index written 1.44 / 1.56, 1.50 assumed (±4 %)',
      '80.03 µm', '13.62', 'z · ε — proportional to depth']);
  expect(await rowCells(axes.nth(4)), 'noise widens, it does not bias').toEqual(
    ['detector noise', 'read + shot noise at 0.2×, 1×, 3×, 5× the nominal level',
      '0.18 µm', '0.03', 'scatter — widens, does not bias']);

  // table 3 — the band per target: the envelope is 16 % of the depth at 250 µm
  // and ±4 % of it from 750 µm out
  const bands = tables.nth(2).locator('tbody tr');
  await expect(bands).toHaveCount(6);
  expect(await rowCells(bands.nth(0)), 'the shallow target').toEqual(
    ['250.0 µm', '249.83 µm', '−20.17 µm', '+19.83 µm', '40.00 µm', '16.00 %']);
  expect(await rowCells(bands.nth(5)), 'the deep anchor').toEqual(
    ['2000.0 µm', '2000.03 µm', '−80.03 µm', '+80.03 µm', '160.06 µm', '8.00 %']);

  // table 4 — the loop: the only comparison it supports, controller p against
  // the open loop on one synthetic seam
  const loop = tables.nth(3).locator('tbody tr');
  await expect(loop).toHaveCount(4);
  expect(await rowCells(loop.nth(0))).toEqual(
    ['in-tolerance fraction', '1.000', '0.679']);
  expect(await rowCells(loop.nth(1))).toEqual(
    ['mean |depth − target|', '50.3 µm', '62.0 µm']);
  expect(await rowCells(loop.nth(3)), 'the verdicts differ').toEqual(
    ['verdict', 'pass', 'scrap']);

  // table 5 — the ranking: twelve sources, largest amplitude first at the
  // reference depth, and the proportional label first at the deep anchor
  const ranking = tables.nth(4).locator('tbody tr');
  await expect(ranking).toHaveCount(12);
  for (let i = 0; i < 12; i++) {
    expect((await rowCells(ranking.nth(i)))[0], `row ${i + 1} carries its rank`)
      .toBe(String(i + 1));
  }
  expect(await rowCells(ranking.nth(0)), 'the top row at 638 µm').toEqual(
    ['1', 'stage speed error', 'machine / physics', '30.4 µm', '30.4 µm',
      'additive (constant)']);
  expect(await rowCells(ranking.nth(2)), 'the label that takes over at 2000 µm').toEqual(
    ['3', 'sample-arm refractive index', 'sensor label / scale', '25.5 µm',
      '80.0 µm', 'z · ε (proportional)']);
  expect(await rowCells(ranking.nth(11)), 'the last row is still ranked').toEqual(
    ['12', 'tracking / beam offset', 'machine / optics', '0.0 µm', '0.0 µm',
      'additive (constant)']);

  // the caveats are five named bullets of the box, not a footnote elsewhere:
  // synthetic, not calibrated, no hardware validation, no predicted weld
  // penetration, and no vendor named
  const caveatLeads = await box.locator('ul.plain').last().locator('li > b')
    .allInnerTexts();
  expect(caveatLeads.map((s) => s.replace(/\s+/g, ' ').toLowerCase())).toEqual([
    'synthetic.', 'not calibrated.', 'no hardware validation.',
    'no predicted weld penetration.', 'no vendor is named',
  ]);

  // the box is linked from the banner and from the page's list of what it is
  // not, points at the two boxes whose axes it ranks, and the full model is one
  // click away as a document of this repository
  await expect(page.locator('.banner a[href="#oct-value"]')).toHaveCount(1);
  await expect(page.locator('.banner')).toContainText('OCT software value box');
  await expect(page.locator('section#not a[href="#oct-value"]')).toHaveCount(1);
  await expect(box.locator('a[href="#oct-product"]')).toHaveCount(1);
  await expect(box.locator('a[href="#machine-error"]')).toHaveCount(1);
  await expect(box.locator('a[href*="docs/oct-software.md"]')).toHaveCount(1);
  const docLinks = await page.$$eval('a[href*="docs/oct-software.md"]',
    (as) => as.map((a) => a.href));
  expect(docLinks.length).toBeGreaterThan(0);

  // the rest of the page kept its own disclaimers and its three chains
  const body = (await page.locator('main').innerText()).replace(/\s+/g, ' ').toLowerCase();
  expect(body).toContain('no real sensor');
  expect(body).toContain('not to scale');
  await expect(page.locator('ol.chain > li')).toHaveCount(7);
  await expect(page.locator('ol.physical > li')).toHaveCount(8);
  await expect(page.locator('ol.axisymmetric > li')).toHaveCount(11);

  expect(pageErrors, 'uncaught page errors').toEqual([]);
});

// The full-weld OCT production station box (STATION-SITE) publishes the four
// model-level artefacts in reading order: the empty offline reference, the
// reduced-order surrogate, the surrogate-driven virtual-OCT loop and the
// separate empirical-map production-KPI batch. Its numbers come only from the
// cited docs/examples; none is measured production data.
const TERMS_FULL_WELD_STATION = [
  'offline reference → surrogate → virtual oct e2e → production kpis',
  'not four implemented data handoffs', '0 case records', '160 cold runs',
  '40 ms simulated time', '256 k-samples', '18 relations', '26,880 chain-answered a-scans',
  '15 synthetic joints', '0.600 / 0.400', '1.5304 s / joint',
  '2352 attempted joints/h; 1411 good joints/h', '118421 / 2352 / 1188 joints/h',
  '0.140 dark; 0.860 with reported depth', '5.03 µs / 320 µs = 1.57 %; 0 drops',
  '1.50 s handling (labelled assumption)', 'synthetic', 'not calibrated',
  'no hardware validation', 'no full cfd run', 'no predicted weld penetration',
  'no vendor is named', 'model numbers only',
  'docs/full-weld-reference.md', 'docs/full-weld-validation.md',
  'docs/weld-surrogate.md', 'docs/oct-station-e2e.md', 'docs/production-station.md',
  'gate_t78_station_site.py',
];
// wording that would turn the reading chain into an executed CFD reference, a
// measured production result or a validation/calibration claim
const FORBIDDEN_FULL_WELD_STATION = [
  /measured (throughput|yield|scrap rate|first-pass yield)/,
  /validation (passed|succeeded)/, /full cfd run (performed|completed)/,
  /predicts? weld penetration/, /hardware validated/, /calibrated against/,
  /trained on (the )?(full[- ]weld|cfd|reference) data/,
  /openfoam|laserbeamfoam|beamweldfoam|trumpf/i,
];

test('simulation map: the full-weld OCT station publishes the chain, model KPIs and every caveat', async ({ page }) => {
  const pageErrors = [];
  const consoleErrors = [];
  page.on('pageerror', (err) => pageErrors.push(String(err)));
  page.on('console', (msg) => {
    if (msg.type() === 'error') consoleErrors.push(msg.text());
  });

  await page.goto('simulation.html');
  const box = page.locator('section#full-weld-oct-station');
  await expect(box).toHaveCount(1);
  await expect(box).toBeVisible();
  await expect(box.locator('h2')).toContainText(/full-weld.*surrogate.*virtual oct.*production kpis/i);
  for (const caveat of ['synthetic', 'not calibrated', 'no hardware validation', 'no full CFD run']) {
    await expect(box.locator('h2')).toContainText(caveat);
  }

  const text = (await box.innerText()).replace(/\s+/g, ' ').toLowerCase();
  for (const term of TERMS_FULL_WELD_STATION) {
    expect(text, `the full-weld station box must say '${term}'`).toContain(term);
  }
  for (const re of FORBIDDEN_FULL_WELD_STATION) {
    expect(re.test(text), `the full-weld station box must not claim ${re}`).toBe(false);
  }

  // two accessible tables: the four-stage reading chain and seven production
  // KPI rows, with a scoped header for every cell in every row
  const tables = box.locator('table.audit');
  await expect(tables).toHaveCount(2);
  for (let t = 0; t < 2; t++) {
    const table = tables.nth(t);
    await expect(table.locator('caption')).toHaveCount(1);
    const heads = await table.locator('thead th[scope="col"]').count();
    expect(heads, `station table ${t + 1}: every column has a scoped header`).toBeGreaterThan(0);
    const rows = table.locator('tbody tr');
    for (let i = 0; i < await rows.count(); i++) {
      await expect(rows.nth(i).locator('td'), `station table ${t + 1} row ${i + 1}`)
        .toHaveCount(heads);
    }
  }

  // the reference stays empty, the surrogate stays reduced-order, the OCT loop
  // uses that table, and production remains a separate empirical-map batch
  const chain = tables.nth(0).locator('tbody tr');
  await expect(chain).toHaveCount(4);
  const stages = [
    'offline full-weld reference', 'reduced-order weld surrogate',
    'virtual oct e2e', 'production-station kpis',
  ];
  for (let i = 0; i < stages.length; i++) {
    const cells = await rowCells(chain.nth(i));
    expect(cells[0], `chain row ${i + 1} keeps its order`).toBe(String(i + 1));
    expect(cells[1].toLowerCase()).toContain(stages[i]);
  }
  await expect(chain.nth(0)).toContainText('0 case records');
  await expect(chain.nth(1)).toContainText('Not full CFD, not trained');
  await expect(chain.nth(2)).toContainText('Surrogate query');
  await expect(chain.nth(3)).toContainText('empirical map');

  // the production figures are the example's model arithmetic, including the
  // assumption-owned sensitivity row, not a factory capability claim
  const kpis = tables.nth(1).locator('tbody tr');
  await expect(kpis).toHaveCount(7);
  for (const modelOutput of [
    '15 joints: 9 pass, 6 scrap', '0.600 / 0.400', '1.5304 s / joint',
    '2352 attempted joints/h; 1411 good joints/h',
    '118421 / 2352 / 1188 joints/h', '0.140 dark; 0.860 with reported depth',
    '5.03 µs / 320 µs = 1.57 %; 0 drops',
  ]) {
    await expect(tables.nth(1)).toContainText(modelOutput);
  }
  await expect(kpis.nth(2)).toContainText('labelled assumption');
  await expect(kpis.nth(4)).toContainText('the weld-only bound is not a factory');

  // all seven caveats are named inside this box, not inherited from the banner
  const caveatLeads = await box.locator('ul.plain > li > b').allInnerTexts();
  expect(caveatLeads.map((s) => s.replace(/\s+/g, ' ').toLowerCase())).toEqual([
    'synthetic.', 'not calibrated.', 'no hardware validation.',
    'no full cfd run.', 'no predicted weld penetration.', 'no vendor is named',
    'model numbers only.',
  ]);

  // the box is discoverable from the banner and every source remains one click
  // away as a repository document
  await expect(page.locator('.banner a[href="#full-weld-oct-station"]')).toHaveCount(1);
  await expect(page.locator('.banner')).toContainText('no full CFD run');
  for (const doc of [
    'full-weld-reference.md', 'full-weld-validation.md', 'weld-surrogate.md',
    'oct-station-e2e.md', 'production-station.md',
  ]) {
    await expect(box.locator(`a[href*="docs/${doc}"]`)).toHaveCount(1);
  }

  // the existing model chains and page-level caveats survived the new box
  const body = (await page.locator('main').innerText()).replace(/\s+/g, ' ').toLowerCase();
  expect(body).toContain('no real sensor');
  expect(body).toContain('not to scale');
  await expect(page.locator('ol.chain > li')).toHaveCount(7);
  await expect(page.locator('ol.physical > li')).toHaveCount(8);
  await expect(page.locator('ol.axisymmetric > li')).toHaveCount(11);

  expect(pageErrors, 'uncaught page errors').toEqual([]);
  expect(consoleErrors, 'console errors').toEqual([]);
});

// The next-level station box (STATION-NEXT-SITE) publishes the three layers
// over the station box above it: the discrete-event queue with its scrap and
// rework (docs/station-des.md), the OCT error propagation of four sensor
// errors through the station loop (docs/oct-error-propagation.md) and the
// reference ingest that finds no case to read (docs/full-weld-ingest.md).
// Every number is model-level and printed by those docs' own examples; none is
// measured factory data, a sensor accuracy, a calibration or a case comparison.
const TERMS_STATION_NEXT = [
  // the discrete-event station: its queue, its scrap and its rework
  'discrete-event', '3 single-server queues (weld, inspect, rework)',
  'infeed buffer of 8 jobs', 'takt 1.80 s (8001 jobs)',
  '2000 / 2011 / 2353 / 1999 joints/h',
  'takt weld queue high-water mark 0; seeded 8 at the same 1.80 s mean',
  '10 191 arrivals held upstream', 'mean blocked 656.333 s',
  '0.045–0.046 of completed joints',
  '326 non-reworkable + 42 rework exhausted',
  '0.060 of completed joints, 8.2 visits per 100 good joints',
  'weld station, utilisation 0.850–1.000', 'nameplate 2353 joints/h',
  "little's law worst relative gap 2.15e-13", '16 relations asserted',
  // the OCT error propagation through the station loop
  'oct error propagation', '30 runs of 24 control windows',
  '57 600 a-scans in all', '±2 % of k-step: ±12.9 µm shift at a 638 µm keyhole',
  '24 of 24 windows', 'the peak falls 0.99 → 0.72',
  '57 % wrong-depth a-scans, 0.94 confidence, 0 % dark',
  'one a-scan in six reports a wrong depth', '29 % of the windows clip',
  'the report moves by exactly −320.0 / +320.0 µm',
  'in-tolerance fraction 0.218 → 0.000',
  'every a-scan clamps and the report is 178 µm wrong',
  'the errors do not add, they hide', '11 relations asserted',
  'not measurement uncertainty',
  // the reference ingest, which today ingests nothing
  'reference ingest', 'no reference data', '0 case records', 'contains_data=false',
  '0 cases compared, nothing ingested', '14 required fields',
  'definition + datum + steady_window_s + steady_mean_um',
  'residual −116.2 µm = 23 % of the case value', 'melt pool +130.0 µm kept apart',
  'modality gap 0.220 mm', 'a refused record exits 2', '21 tests',
  // every caveat, named inside this box and not inherited from the banner
  'synthetic', 'not calibrated', 'no hardware validation', 'no full cfd run',
  'no predicted weld penetration', 'no vendor is named', 'model numbers only',
  // the sources and the gates stay one click away
  'docs/station-des.md', 'docs/oct-error-propagation.md',
  'docs/full-weld-ingest.md', 'docs/oct-station-e2e.md',
  'gate_t79_station_des.py', 'gate_t80_oct_error_propagation.py',
  'gate_t81_full_weld_ingest.py', 'gate_t82_station_next_site.py',
];
// wording that would turn the queue into an observed line, the sweep into a
// calibration or an uncertainty statement, or the empty ingest into a case
// comparison — and the vendor names the site stays free of
const FORBIDDEN_STATION_NEXT = [
  /queues? (was|were) observed/, /measured (takt|cycle time|throughput)/,
  /validation (passed|succeeded)/, /predicts? weld penetration/,
  /hardware validated/, /calibrated against/, /measurement uncertainty of/,
  /sensor accuracy of/, /reference data (was|were) (ingested|compared)/,
  /(?<!no )case records? (exist|exists|were ingested)/, /full cfd run (performed|completed)/,
  /openfoam|laserbeamfoam|beamweldfoam|trumpf/i,
];

test('simulation map: the next station layer publishes the DES queue, the OCT error propagation and the empty reference ingest', async ({ page }) => {
  const pageErrors = [];
  const consoleErrors = [];
  page.on('pageerror', (err) => pageErrors.push(String(err)));
  page.on('console', (msg) => {
    if (msg.type() === 'error') consoleErrors.push(msg.text());
  });

  await page.goto('simulation.html');
  const box = page.locator('section#station-next');
  await expect(box).toHaveCount(1);
  await expect(box).toBeVisible();
  await expect(box.locator('h2')).toContainText(/discrete-event.*oct error propagation.*reference ingest/i);
  for (const caveat of ['synthetic', 'not calibrated', 'no hardware validation',
                        'no predicted weld penetration']) {
    await expect(box.locator('h2')).toContainText(caveat);
  }

  const text = (await box.innerText()).replace(/\s+/g, ' ').toLowerCase();
  for (const term of TERMS_STATION_NEXT) {
    expect(text, `the station-next box must say '${term}'`).toContain(term);
  }
  for (const re of FORBIDDEN_STATION_NEXT) {
    expect(re.test(text), `the station-next box must not claim ${re}`).toBe(false);
  }

  // three accessible tables — the DES, the error sweep and the ingest — with a
  // caption and a scoped header for every cell in every row
  const tables = box.locator('table.audit');
  await expect(tables).toHaveCount(3);
  for (let t = 0; t < 3; t++) {
    const table = tables.nth(t);
    await expect(table.locator('caption')).toHaveCount(1);
    const heads = await table.locator('thead th[scope="col"]').count();
    expect(heads, `station-next table ${t + 1}: every column has a scoped header`).toBe(3);
    const rows = table.locator('tbody tr');
    for (let i = 0; i < await rows.count(); i++) {
      await expect(rows.nth(i).locator('td'), `station-next table ${t + 1} row ${i + 1}`)
        .toHaveCount(heads);
    }
  }

  // table 1 — the discrete-event station: queue, buffer, scrap, rework and the
  // bottleneck, in the order the model prints them
  const des = tables.nth(0).locator('tbody tr');
  await expect(des).toHaveCount(9);
  const desRows = ['the model', 'arrivals', 'throughput', 'queue', 'buffer',
                   'scrap', 'rework', 'bottleneck', 'checks'];
  for (let i = 0; i < desRows.length; i++) {
    const cells = await rowCells(des.nth(i));
    expect(cells[0].toLowerCase(), `DES row ${i + 1} keeps its order`).toBe(desRows[i]);
  }
  await expect(des.nth(2)).toContainText('never measured');
  await expect(des.nth(3)).toContainText('no queue here was ever observed');
  await expect(des.nth(5)).toContainText('not a quality record, not a yield, and not a depth');
  await expect(des.nth(6)).toContainText('no re-weld-over-a-weld physics');
  await expect(des.nth(7)).toContainText('not a diagnosis');

  // table 2 — four sensor errors, one at a time, and the one that reaches the weld
  const oct = tables.nth(1).locator('tbody tr');
  await expect(oct).toHaveCount(8);
  const octRows = ['the loop', 'k-grid misalignment', 'k-grid nonlinearity',
                   'sample noise', 'calibration bias', 'depth bin', 'stacked', 'checks'];
  for (let i = 0; i < octRows.length; i++) {
    const cells = await rowCells(oct.nth(i));
    expect(cells[0].toLowerCase(), `OCT row ${i + 1} keeps its order`).toBe(octRows[i]);
  }
  await expect(oct.nth(4)).toContainText('the only one that moves the weld');
  await expect(oct.nth(5)).toContainText(/a resolution, not an error/i);
  await expect(tables.nth(1).locator('caption'))
    .toContainText('not a calibration and not measurement uncertainty');

  // table 3 — the ingest: the container is absent, so nothing is compared
  const ingest = tables.nth(2).locator('tbody tr');
  await expect(ingest).toHaveCount(8);
  const ingestRows = ['the container', 'what it prints', 'what a record needs',
                      'refusals', 'shape of a residual', 'quoted, not subtracted',
                      'not compared', 'tests'];
  for (let i = 0; i < ingestRows.length; i++) {
    const cells = await rowCells(ingest.nth(i));
    expect(cells[0].toLowerCase(), `ingest row ${i + 1} keeps its order`).toBe(ingestRows[i]);
  }
  await expect(ingest.nth(0)).toContainText('ABSENT');
  await expect(ingest.nth(1)).toContainText('nothing ingested');
  await expect(ingest.nth(4)).toContainText('the shape of a row, not a case');
  await expect(ingest.nth(5)).toContainText('nothing here is calibrated');

  // the reading order is stated as a reading order, not as three data feeds
  await expect(box.locator('p.station-path'))
    .toContainText('not three implemented data handoffs');
  await expect(box.locator('p.station-path')).toContainText('no case record exists');

  // every caveat is named inside this box, each with its own lead
  const caveatLeads = await box.locator('ul.plain > li > b').allInnerTexts();
  expect(caveatLeads.map((s) => s.replace(/\s+/g, ' ').toLowerCase())).toEqual([
    'synthetic.', 'not calibrated.', 'no hardware validation.', 'no full cfd run.',
    'no reference data.', 'no predicted weld penetration.', 'no vendor is named',
    'model numbers only.',
  ]);

  // the box is discoverable from the banner and from the page's "what this is
  // not" list, and every source stays one click away as a repository document
  await expect(page.locator('.banner a[href="#station-next"]')).toHaveCount(1);
  await expect(page.locator('.banner')).toContainText('no reference data');
  await expect(page.locator('section#not a[href="#station-next"]')).toHaveCount(1);
  for (const doc of ['station-des.md', 'oct-error-propagation.md',
                     'full-weld-ingest.md', 'oct-station-e2e.md']) {
    await expect(box.locator(`a[href*="docs/${doc}"]`)).toHaveCount(1);
  }
  const external = await box.locator('a[href^="http"]').evaluateAll((as) => as.map((a) => a.href));
  expect(external.filter((u) => !u.includes('github.com/tobias-weiss-ai-xr/weldscope/'))).toEqual([]);

  // the existing boxes and page-level caveats survived the new one
  const body = (await page.locator('main').innerText()).replace(/\s+/g, ' ').toLowerCase();
  expect(body).toContain('no real sensor');
  expect(body).toContain('not to scale');
  await expect(page.locator('section#full-weld-oct-station')).toHaveCount(1);
  await expect(page.locator('ol.chain > li')).toHaveCount(7);
  await expect(page.locator('ol.physical > li')).toHaveCount(8);
  await expect(page.locator('ol.axisymmetric > li')).toHaveCount(11);

  expect(pageErrors, 'uncaught page errors').toEqual([]);
  expect(consoleErrors, 'console errors').toEqual([]);
});
