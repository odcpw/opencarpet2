// Run against a local authored bridge with an isolated XDG_DATA_HOME.
import { chromium } from '@playwright/test';

const url = process.argv[2];
if (!url) throw new Error('usage: node tests/authored-ui.mjs <bridge-url>');
const browser = await chromium.launch({ headless: true, executablePath: process.env.CHROMIUM_PATH || undefined });
try {
  const page = await browser.newPage();
  page.setDefaultTimeout(5000);
  const errors = [];
  page.on('pageerror', error => errors.push(error.message));
  await page.goto(url);
  await page.getByRole('button', { name: 'New game' }).click();
  await page.getByRole('button', { name: 'level.salt_meadow' }).click();
  await page.getByRole('button', { name: 'Save' }).click();
  await page.getByRole('button', { name: 'Load' }).waitFor();
  await page.getByRole('button', { name: 'Leave mission' }).click();
  await page.getByRole('button', { name: 'New game' }).waitFor();
  await page.getByRole('button', { name: 'Load' }).click();
  await page.getByRole('button', { name: 'Save' }).waitFor();
  if (errors.length) throw new Error(errors.join('; '));
  console.log(`Restored authored game: ${await page.locator('#status').innerText()}`);
} finally {
  await browser.close();
}
