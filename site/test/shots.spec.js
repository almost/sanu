// Screenshots of the site for a person to look at, in target/site-shots/.
// Runs only with SHOTS=1 (npm run shots).
import { test, expect } from '@playwright/test';
import { fileURLToPath } from 'node:url';

const OUT = fileURLToPath(new URL('../../target/site-shots/', import.meta.url));
const SIZES = { desktop: { width: 1366, height: 900 }, phone: { width: 390, height: 844 } };

test.skip(!process.env.SHOTS, 'set SHOTS=1 to take screenshots');

for (const [device, viewport] of Object.entries(SIZES)) {
  for (const scheme of ['light', 'dark']) {
    test(`${device} ${scheme}`, async ({ page }) => {
      await page.setViewportSize(viewport);
      await page.emulateMedia({ colorScheme: scheme });
      const shot = (name) => page.screenshot({ path: `${OUT}${name}-${device}-${scheme}.png`, fullPage: true });

      await page.goto('./');
      await expect(page.locator('#front-example .line').first()).toBeVisible();
      await shot('front');

      await page.goto('examples.html');
      await expect(page.locator('#example .line').first()).toBeVisible();
      await shot('examples');

      await page.goto('examples.html#tsx-component');
      await expect(page.locator('#example .line').first()).toBeVisible();
      await page.waitForTimeout(500);
      await shot('examples-tsx');

      await page.goto('compare.html');
      await expect(page.locator('#language option[value="python"]')).toHaveCount(1);
      await page.locator('#old-text').fill('def f(a,b):\n    return a+b\n');
      await page.locator('#new-file').setInputFiles({ name: 'after.py', mimeType: 'text/x-python', buffer: Buffer.from([0x66, 0xff, 0xfe, 0x0a]) });
      await expect(page.locator('#error')).toBeVisible();
      await shot('compare-error');
      await page.locator('#new-file').setInputFiles({ name: 'after.py', mimeType: 'text/x-python', buffer: Buffer.from('def f(a, b):\n    total = a + b\n    return total\n') });
      await page.locator('#compare').click();
      await expect(page.locator('#result .line').first()).toBeVisible();
      await shot('compare');
    });
  }
}
