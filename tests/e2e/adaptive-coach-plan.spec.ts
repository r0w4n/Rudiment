import type { Page } from '@playwright/test';
import { test, expect, selectDisplayMode, setCountIn } from './fixtures';
import { setTempo } from './rudiment-helpers';

// Coach C03: while Coach is on and no session owns the run, a compact inline
// plan names the exact selection, the current tempo and the first objective.
// It is Practice (no stars), never a modal or an extra start step, and it
// disappears with Coach or when a session starts.

const plan = (page: import('@playwright/test').Page) => page.locator('.coach-plan');

async function selectBars(page: import('@playwright/test').Page, bars: number[]) {
  await page.locator('#bar-selection-trigger').click();
  for (const bar of bars) {
    await page.getByRole('checkbox', { name: `Bar ${bar}` }).click();
  }
  await page.getByRole('button', { name: 'Close bar selection' }).click();
}

async function setNotationTheme(page: Page, theme: 'dark' | 'light') {
  await page.getByRole('button', { name: 'Open settings' }).click();
  const dark = page.locator('#settings-dialog').getByLabel('Dark notation');
  if (theme === 'dark') {
    await dark.check();
  } else {
    await dark.uncheck();
  }
  await expect(dark).toBeChecked({ checked: theme === 'dark' });
  await page.getByRole('button', { name: 'Close settings' }).first().click();
}

test('the Coach plan follows the idle tempo and selection and never collapses disjoint bars', async ({
  page,
}) => {
  await page.goto('/');
  await setTempo(page, '70');
  await page.getByRole('button', { name: 'Coach' }).click();

  await expect(plan(page)).toBeVisible();
  await expect(plan(page)).toContainText('Bars 1–4 · 70 BPM');
  await expect(plan(page)).toContainText('Practice, no stars.');
  // No star imagery belongs to a plan that is not a performance result.
  await expect(plan(page).locator('svg')).toHaveCount(0);

  await selectBars(page, [2, 4]);
  await expect(plan(page)).toContainText('Bars 2, 4 · 70 BPM');
  await expect(plan(page)).not.toContainText('2–4');

  await setTempo(page, '90');
  await expect(plan(page)).toContainText('Bars 2, 4 · 90 BPM');

  // Coach off restores the ordinary transport presentation; turning it back on
  // rebuilds the same plan from the current selection and tempo.
  await page.getByRole('button', { name: 'Coach' }).click();
  await expect(plan(page)).toHaveCount(0);
  await expect(page.getByLabel('Timing feedback key')).toBeVisible();
  await page.getByRole('button', { name: 'Coach' }).click();
  await expect(plan(page)).toContainText('Bars 2, 4 · 90 BPM');
});

test('Start launches the announced Coach selection once with count-in off', async ({ page }) => {
  await page.goto('/');
  await setTempo(page, '70');
  await page.locator('#visual-metronome').click();
  await setCountIn(page, '0');
  await page.getByRole('button', { name: 'Close metronome settings' }).click();
  await selectBars(page, [2, 4]);
  await page.getByRole('button', { name: 'Coach' }).click();
  await expect(plan(page)).toContainText('Bars 2, 4 · 70 BPM');

  await page.locator('.start-button').click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await expect(plan(page)).toHaveCount(0);
  // With no count-in the status line is the only announcement, so it must
  // stay visible from the first moment of the run.
  await expect(page.locator('.adaptive-status')).toContainText('Coach ready at 70 BPM');
  // One pass is forced for a Coach attempt.
  await expect(page.locator('#loop-control-trigger')).toBeDisabled();
  await expect(page.locator('#loop-control-trigger')).toContainText('1/1 LOOPS');
});

test('the keyboard and an eligible drum hit launch Coach without scoring the launching hit', async ({
  page,
}) => {
  await page.goto('/');
  await setTempo(page, '70');
  await page.locator('#visual-metronome').click();
  await setCountIn(page, '0');
  await page.getByRole('button', { name: 'Close metronome settings' }).click();
  await page.getByRole('button', { name: 'Coach' }).click();

  // Space is the practice shortcut and starts the same announced run.
  await page.keyboard.press(' ');
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await expect(page.locator('.adaptive-status')).toContainText('Coach ready at 70 BPM');

  // Reset, then let an eligible snare hit start the next run. The hit that
  // starts the transport is consumed by the launch and never becomes an
  // unmatched scoring event.
  await page.getByRole('button', { name: 'Coach' }).click();
  await page.getByRole('button', { name: 'Coach' }).click();
  await expect(plan(page)).toBeVisible();
  await page.keyboard.press('j');
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await expect(page.locator('.adaptive-status')).toContainText('Coach ready at 70 BPM');
  await expect(page.locator('.unmatched-hit-marker')).toHaveCount(0);
});

// The plan is instructional text in the transport, so it must stay legible and
// inside the viewport in every supported presentation: compact phone portrait
// (where it takes its own row), phone landscape and desktop, in both notation
// themes, under reduced motion and in both score views.
test('the Coach plan stays visible and unclipped across sizes, themes, motion and views', async ({
  page,
}) => {
  await page.goto('/');
  await setTempo(page, '70');
  await page.getByRole('button', { name: 'Coach' }).click();

  const viewports = [
    { name: 'desktop', width: 1440, height: 900 },
    { name: 'phone-portrait', width: 390, height: 844 },
    { name: 'phone-landscape', width: 844, height: 390 },
  ];

  for (const theme of ['dark', 'light'] as const) {
    // Change theme and view at a comfortable size; only the presentation loop
    // below resizes.
    await page.setViewportSize({ width: 1440, height: 900 });
    await setNotationTheme(page, theme);
    for (const mode of ['Notation', 'Highway'] as const) {
      await selectDisplayMode(page, mode);
      await expect(page.locator('#score-card')).toHaveClass(
        mode === 'Highway' ? /highway-active/ : theme === 'dark' ? /notation-dark/ : /^score-card$/,
      );
      for (const motion of ['no-preference', 'reduce'] as const) {
        await page.emulateMedia({ reducedMotion: motion });
        for (const size of viewports) {
          await page.setViewportSize({ width: size.width, height: size.height });
          const context = `${theme} ${mode} ${motion} ${size.name}`;
          await expect(plan(page), `${context}: plan visible`).toBeVisible();
          await expect(plan(page), `${context}: announced selection and tempo`).toContainText(
            'Bars 1–4 · 70 BPM',
          );
          const layout = await plan(page).evaluate((element) => {
            const bounds = element.getBoundingClientRect();
            return {
              left: bounds.left,
              right: bounds.right,
              top: bounds.top,
              bottom: bounds.bottom,
              clippedX: element.scrollWidth > element.clientWidth + 1,
              clippedY: element.scrollHeight > element.clientHeight + 1,
              horizontalOverflow: document.documentElement.scrollWidth > window.innerWidth,
            };
          });
          expect(layout.left, `${context}: plan starts on screen`).toBeGreaterThanOrEqual(-1);
          expect(layout.right, `${context}: plan ends on screen`).toBeLessThanOrEqual(size.width + 1);
          expect(layout.top, `${context}: plan starts in the viewport`).toBeGreaterThanOrEqual(-1);
          expect(layout.bottom, `${context}: plan fits the viewport height`).toBeLessThanOrEqual(
            size.height + 1,
          );
          expect(layout.clippedX, `${context}: plan is not horizontally clipped`).toBe(false);
          expect(layout.clippedY, `${context}: plan is not vertically clipped`).toBe(false);
          expect(layout.horizontalOverflow, `${context}: no horizontal overflow`).toBe(false);
        }
      }
    }
  }
  await page.emulateMedia({ reducedMotion: null });
});
