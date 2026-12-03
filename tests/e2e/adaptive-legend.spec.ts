import type { Page } from '@playwright/test';
import { test, expect } from './fixtures';

// Issue 150: the beat/note feedback key (legend) that issue 144 mistook for a
// phantom button beneath Reset is restored with its original meaning, and the
// contextual adaptive training status is restored in the same area, replacing
// the key while an adaptive session owns the run. Both render as their own
// rows below the transport so they fit the available space instead of
// auto-placing into a clipped second row of the fixed-height transport grid.

const legend = (page: Page) => page.getByLabel('Timing feedback key');
const status = (page: Page) => page.locator('.adaptive-status');

const adaptivePressed = (page: Page) =>
  page.locator('.adaptive-button').getAttribute('aria-pressed') as Promise<string>;

const sessionActive = (page: Page) =>
  page.locator('#loop-control-trigger').evaluate((element) => (element as HTMLButtonElement).disabled);

async function disableCountIn(page: Page) {
  await page.getByRole('button', { name: 'Open settings' }).click();
  await page.locator('#settings-dialog').getByLabel('Count-in').selectOption('0');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
}

test('the restored timing key keeps its meaning and fits below the transport', async ({ page }) => {
  await page.goto('/');
  for (const size of [
    { name: 'desktop', width: 1440, height: 900 },
    { name: 'tablet-portrait', width: 768, height: 1024 },
    { name: 'tablet-landscape', width: 1024, height: 768 },
  ]) {
    await page.setViewportSize({ width: size.width, height: size.height });
    await expect(legend(page)).toBeVisible();
    await expect(legend(page).locator('span')).toHaveText([
      'Perfect',
      'Good',
      'Early',
      'Late',
      'Unmatched',
    ]);
    const swatches = await legend(page).locator('i').evaluateAll((elements) =>
      elements.map((element) => getComputedStyle(element).backgroundColor),
    );
    expect(swatches, `${size.name}: original feedback colours`).toEqual([
      'rgb(47, 207, 136)',
      'rgb(115, 217, 147)',
      'rgb(239, 138, 62)',
      'rgb(168, 121, 221)',
      'rgb(216, 61, 53)',
    ]);
    const layout = await page.evaluate(() => {
      const key = document.querySelector('.timing-key')!.getBoundingClientRect();
      const transport = document.querySelector('.transport')!.getBoundingClientRect();
      return {
        keyTop: key.top,
        keyRight: key.right,
        keyBottom: key.bottom,
        transportBottom: transport.bottom,
        horizontalOverflow: document.documentElement.scrollWidth > window.innerWidth,
      };
    });
    expect(layout.keyTop, `${size.name}: key sits below the transport`).toBeGreaterThanOrEqual(
      layout.transportBottom - 1,
    );
    expect(layout.keyRight, `${size.name}: key fits the viewport width`).toBeLessThanOrEqual(size.width);
    expect(layout.keyBottom, `${size.name}: key fits the viewport height`).toBeLessThanOrEqual(size.height);
    expect(layout.horizontalOverflow, `${size.name}: no horizontal overflow`).toBe(false);
  }
});

test('an active adaptive session swaps the key for live status and leaving restores the key', async ({
  page,
}) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto('/');
  await disableCountIn(page);
  await expect(legend(page)).toBeVisible();

  await page.getByRole('button', { name: 'Adaptive training' }).click();
  await page.locator('.start-button').click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await expect.poll(() => sessionActive(page), { timeout: 7_000 }).toBe(true);

  // The status replaces the key while the adaptive session owns the run, and
  // no duplicate feedback line is left behind.
  await expect(status(page)).toBeVisible();
  await expect(status(page)).toContainText('Full-piece assessment');
  await expect(legend(page)).toHaveCount(0);

  // Pausing keeps the active session's status in place.
  await page.getByRole('button', { name: /Pause/ }).click();
  await expect(page.getByRole('button', { name: /Resume|Start/ })).toBeVisible();
  await expect(status(page)).toBeVisible();
  await expect(legend(page)).toHaveCount(0);

  // Leaving adaptive training tears the session down: the key returns and no
  // stale status message survives.
  await page.getByRole('button', { name: 'Adaptive training' }).click();
  await expect(adaptivePressed(page)).toBe('false');
  await expect(legend(page)).toBeVisible();
  await expect(status(page)).toHaveCount(0);
});

test('narrow mobile portrait keeps the key hidden and the adaptive status fits', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto('/');
  // Established narrow-width behaviour: the key hides rather than shrinking
  // into an unreadable strip (presentation.spec.ts covers both display modes).
  await expect(legend(page)).toBeHidden();
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);

  await disableCountIn(page);
  await page.getByRole('button', { name: 'Adaptive training' }).click();
  await page.locator('.start-button').click();
  await expect.poll(() => sessionActive(page), { timeout: 7_000 }).toBe(true);
  await expect(status(page)).toBeVisible();
  await expect(status(page)).toContainText('Full-piece assessment');
  const fits = await status(page).evaluate((element) => {
    const bounds = element.getBoundingClientRect();
    return {
      right: bounds.right,
      bottom: bounds.bottom,
      clipped: element.scrollWidth > element.clientWidth + 1,
      horizontalOverflow: document.documentElement.scrollWidth > window.innerWidth,
    };
  });
  expect(fits.right).toBeLessThanOrEqual(390);
  expect(fits.bottom).toBeLessThanOrEqual(844);
  expect(fits.clipped).toBe(false);
  expect(fits.horizontalOverflow).toBe(false);
});
