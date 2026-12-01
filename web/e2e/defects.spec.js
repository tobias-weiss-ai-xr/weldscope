const { test, expect } = require('@playwright/test');
const fs = require('fs');
const path = require('path');

// docs/literature.md is the single source of truth for DOIs on this page.
const LITERATURE = fs.readFileSync(
  path.resolve(__dirname, '../../docs/literature.md'),
  'utf-8'
);
const doiFromHref = (href) => (href.match(/10\.\d{4,9}\/[^\s"'<>]+/) || [])[0];

test('docs-defects: four defect sections, title, grounded DOIs, clean console', async ({ page }) => {
  const pageErrors = [];
  const consoleErrors = [];
  page.on('pageerror', (err) => pageErrors.push(String(err)));
  page.on('console', (msg) => {
    if (msg.type() === 'error') consoleErrors.push(msg.text());
  });

  await page.goto('docs-defects.html');
  await expect(page).toHaveTitle(/defect/i);

  // the four simulated defect classes each get a section
  for (const id of ['spatter', 'pore', 'incomplete', 'humping']) {
    await expect(page.locator(`section#${id}`)).toHaveCount(1);
  }

  // at least 6 doi.org links, and every DOI is printed verbatim in docs/literature.md
  const hrefs = await page.$$eval('a[href^="https://doi.org/"]', (as) => as.map((a) => a.href));
  expect(hrefs.length, 'at least 6 doi.org links').toBeGreaterThanOrEqual(6);
  const dois = hrefs.map(doiFromHref);
  for (const doi of dois) {
    expect(doi, 'href must carry a DOI').toBeTruthy();
    expect(
      LITERATURE.toLowerCase().includes(doi.toLowerCase()),
      `DOI ${doi} must appear in docs/literature.md`
    ).toBeTruthy();
  }

  // literature source + production sensor mapping are present
  await expect(page.locator('body')).toContainText('coaxial-OCT');
  await expect(page.locator('body')).toContainText('250 kHz');
  await expect(page.locator('nav a[href="index.html"]')).toHaveCount(1);

  expect(pageErrors, 'uncaught page errors').toEqual([]);
  expect(consoleErrors, 'unexpected console errors').toEqual([]);
});
