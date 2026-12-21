// Shared drivers for the feature-area specs split out of rudiment.spec.ts
// (issue 461). They used to be private helpers at the top of that one file.
import { expect, type Page } from '@playwright/test';

export async function setTempo(page: Page, value: string) {
  await page.locator('#visual-metronome').click();
  await page.locator('#metronome-popover').getByLabel('Tempo in BPM').fill(value);
  await page.getByLabel('Close metronome settings').click();
}

// The combined loop progress/count control opens its own popover; pick a
// configured loop count from it (`'0'` selects the infinite option).
export async function selectLoops(page: Page, count: '1' | '2' | '3' | '4' | '5' | '6' | '0') {
  await page.locator('#loop-control-trigger').click();
  const name = count === '0' ? '∞ LOOPS' : count === '1' ? '1 LOOP' : `${count} LOOPS`;
  await page.getByRole('button', { name, exact: true }).click();
}

const topNavSelectors = ['#midi-library-trigger', '#stats-trigger', '#settings-trigger'];

// Guards the iPad top-navigation touch fix: every control must keep a
// 44x44 CSS-pixel target, use `touch-action: manipulation` so WebKit's
// double-tap-to-zoom recognizer cannot swallow rapid taps, and win
// elementFromPoint at its own centre so no invisible layer intercepts it.
export async function expectTopNavTouchReady(page: Page) {
  for (const selector of topNavSelectors) {
    const control = page.locator(selector).first();
    await control.scrollIntoViewIfNeeded();
    const box = await control.boundingBox();
    expect(box?.width, `${selector} touch width`).toBeGreaterThanOrEqual(44);
    expect(box?.height, `${selector} touch height`).toBeGreaterThanOrEqual(44);
    const selfHit = await control.evaluate(element => {
      const bounds = element.getBoundingClientRect();
      const hit = document.elementFromPoint(bounds.left + bounds.width / 2, bounds.top + bounds.height / 2);
      return hit === element || (hit instanceof Node && element.contains(hit));
    });
    expect(selfHit, `${selector} is hit-tested at its own centre`).toBe(true);
    expect(await control.evaluate(element => getComputedStyle(element).touchAction), `${selector} touch-action`).toBe('manipulation');
  }
}
