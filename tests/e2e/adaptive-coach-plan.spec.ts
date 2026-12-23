import { test, expect, setCountIn } from './fixtures';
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
