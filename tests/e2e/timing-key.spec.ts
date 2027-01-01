import type { Page } from '@playwright/test';
import { expect, openApp, test } from './fixtures';

// Issue #848/#847: the timing feedback key stays app feedback, not Coach UI.
const legend = (page: Page) => page.getByLabel('Timing feedback key');

test('the timing key keeps its meaning and fits beside the start button', async ({ page }) => {
  await openApp(page);
  for (const size of [
    { name: 'desktop', width: 1440, height: 900 },
    { name: 'tablet-portrait', width: 768, height: 1024 },
    { name: 'tablet-landscape', width: 1024, height: 768 },
  ]) {
    await page.setViewportSize({ width: size.width, height: size.height });
    await expect(legend(page)).toBeVisible();
    await expect(legend(page).locator('span')).toHaveText(['Perfect', 'Good', 'Early', 'Late', 'Unmatched']);
    const swatches = await legend(page)
      .locator('i')
      .evaluateAll((elements) => elements.map((element) => getComputedStyle(element).backgroundColor));
    expect(swatches, `${size.name}: original feedback colours`).toEqual([
      'rgb(47, 207, 136)',
      'rgb(115, 217, 147)',
      'rgb(239, 138, 62)',
      'rgb(168, 121, 221)',
      'rgb(216, 61, 53)',
    ]);
    const layout = await page.evaluate(() => {
      const bounds = (selector: string) => document.querySelector(selector)!.getBoundingClientRect();
      const key = document.querySelector('.timing-key')!;
      return {
        keyTop: bounds('.timing-key').top,
        keyRight: bounds('.timing-key').right,
        keyLeft: bounds('.timing-key').left,
        keyBottom: bounds('.timing-key').bottom,
        keyClipped: key.scrollWidth > key.clientWidth + 1,
        transportTop: bounds('.transport').top,
        transportBottom: bounds('.transport').bottom,
        transportWidth: bounds('.transport').width,
        startRight: bounds('.start-button').right,
        startWidth: bounds('.start-button').width,
        horizontalOverflow: document.documentElement.scrollWidth > window.innerWidth,
      };
    });
    expect(layout.keyLeft, `${size.name}: key sits beside the start button`).toBeGreaterThanOrEqual(
      layout.startRight - 1,
    );
    expect(layout.keyTop, `${size.name}: key stays inside the transport row`).toBeGreaterThanOrEqual(
      layout.transportTop - 1,
    );
    expect(layout.keyBottom, `${size.name}: key fits the transport height`).toBeLessThanOrEqual(
      layout.transportBottom + 1,
    );
    expect(layout.keyRight, `${size.name}: key fits the viewport width`).toBeLessThanOrEqual(size.width);
    expect(layout.keyClipped, `${size.name}: key content is not clipped`).toBe(false);
    expect(layout.startWidth, `${size.name}: start button no longer crowds the key out of the row`).toBeLessThan(
      layout.transportWidth * 0.6,
    );
    expect(layout.horizontalOverflow, `${size.name}: no horizontal overflow`).toBe(false);
  }
});

test('every timing key marker stays the same plain dot without status glyphs', async ({ page }) => {
  await openApp(page);
  for (const size of [
    { name: 'desktop', width: 1440, height: 900 },
    { name: 'tablet-landscape', width: 1024, height: 768 },
  ]) {
    await page.setViewportSize({ width: size.width, height: size.height });
    const markers = legend(page).locator('i');
    await expect(markers, `${size.name}: one marker per status`).toHaveCount(5);
    const shapes = await markers.evaluateAll((elements) =>
      elements.map((element) => {
        const style = getComputedStyle(element);
        const bounds = element.getBoundingClientRect();
        return {
          borderRadius: style.borderRadius,
          clipPath: style.clipPath,
          width: bounds.width,
          height: bounds.height,
          text: element.textContent,
          before: getComputedStyle(element, '::before').content,
          after: getComputedStyle(element, '::after').content,
        };
      }),
    );
    for (const [index, shape] of shapes.entries()) {
      expect(shape.borderRadius, `${size.name}: marker ${index} is a circular dot`).toBe('50%');
      expect(shape.clipPath, `${size.name}: marker ${index} has no glyph silhouette`).toBe('none');
      expect(shape.width, `${size.name}: marker ${index} is square`).toBe(shape.height);
      expect(shape.text, `${size.name}: marker ${index} carries no glyph text`).toBe('');
      expect(shape.before, `${size.name}: marker ${index} has no ::before glyph`).toBe('none');
      expect(shape.after, `${size.name}: marker ${index} has no ::after glyph`).toBe('none');
    }
    expect(
      new Set(shapes.map((shape) => `${shape.width}x${shape.height}`)).size,
      `${size.name}: every marker has the same dot size`,
    ).toBe(1);
  }
});

test('narrow mobile portrait keeps the timing key hidden', async ({ page }) => {
  await openApp(page);
  await page.setViewportSize({ width: 390, height: 844 });
  await expect(legend(page)).toBeHidden();
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
});
