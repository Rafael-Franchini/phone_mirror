import { chromium } from 'playwright';
import { existsSync } from 'node:fs';
import { fileURLToPath, pathToFileURL } from 'node:url';
import path from 'node:path';

const here = path.dirname(fileURLToPath(import.meta.url));
const repoRoot = path.resolve(here, '..', '..');
const pages = ['index.html', 'politica-privacidade.html'];

const legacyTerms = [
  'winget',
  'MediaProjection',
  'InputAccessibilityService',
  'BIND_ACCESSIBILITY_SERVICE',
  'FOREGROUND_SERVICE_MEDIA_PROJECTION'
];

function isLocalLink(href) {
  if (!href) return false;
  const value = href.trim();
  if (
    value.startsWith('#') ||
    value.startsWith('http://') ||
    value.startsWith('https://') ||
    value.startsWith('mailto:') ||
    value.startsWith('tel:') ||
    value.startsWith('data:') ||
    value.startsWith('javascript:')
  ) {
    return false;
  }
  return true;
}

const browser = await chromium.launch();
const failures = [];

try {
  for (const pageName of pages) {
    const pagePath = path.join(repoRoot, pageName);
    if (!existsSync(pagePath)) {
      failures.push(`${pageName}: arquivo não encontrado`);
      continue;
    }

    const context = await browser.newContext();
    const page = await context.newPage();
    const consoleErrors = [];
    const pageErrors = [];

    page.on('console', (message) => {
      if (message.type() === 'error') {
        consoleErrors.push(message.text());
      }
    });
    page.on('pageerror', (error) => pageErrors.push(error.message));

    const pageUrl = pathToFileURL(pagePath).href;
    await page.goto(pageUrl, { waitUntil: 'load', timeout: 30_000 });
    await page.waitForTimeout(600);

    const title = await page.title();
    const bodyText = await page.locator('body').innerText();
    const links = await page.$$eval('a[href]', (anchors) =>
      anchors.map((anchor) => anchor.getAttribute('href')).filter(Boolean)
    );

    const missingLinks = links
      .filter(isLocalLink)
      .map((href) => {
        const clean = href.split('#')[0].split('?')[0];
        const resolved = new URL(clean, pageUrl);
        return resolved.protocol === 'file:' ? resolved : null;
      })
      .filter(Boolean)
      .filter((resolved) => !existsSync(fileURLToPath(resolved)));

    if (!title.trim()) {
      failures.push(`${pageName}: <title> vazio`);
    }

    for (const term of legacyTerms) {
      if (bodyText.toLowerCase().includes(term.toLowerCase())) {
        failures.push(`${pageName}: texto legado encontrado ("${term}")`);
      }
    }

    for (const missing of missingLinks) {
      failures.push(`${pageName}: link local quebrado -> ${fileURLToPath(missing)}`);
    }

    for (const error of consoleErrors) {
      failures.push(`${pageName}: console.error -> ${error}`);
    }
    for (const error of pageErrors) {
      failures.push(`${pageName}: pageerror -> ${error}`);
    }

    console.log(
      `[web] ${pageName}: título="${title}" links=${links.length} consoleErrors=${consoleErrors.length} pageErrors=${pageErrors.length}`
    );
    await context.close();
  }
} finally {
  await browser.close();
}

if (failures.length > 0) {
  console.error('\n[web] Falhas encontradas:');
  for (const failure of failures) {
    console.error(` - ${failure}`);
  }
  process.exit(1);
}

console.log('\n[web] index.html e politica-privacidade.html carregaram sem erros.');
