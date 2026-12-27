import type { Page } from '@playwright/test';
import { test, expect, setCountIn } from './fixtures';

// Issue 393: Reset keeps its active-session restart behaviour, while Shift+R
// offers a confirmed full reset. When idle, the same control toggles auto-reset.

const restart = (page: Page) => page.locator('.restart-button');
const tempoLabel = (page: Page) => page.locator('.visual-metronome-label');
const loopLabel = (page: Page) => page.locator('#loop-control-trigger');
const resetDialog = (page: Page) => page.locator('#reset-exercise-dialog');

async function disableCountIn(page: Page) {
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '0');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
}

async function setTempo(page: Page, value: string) {
  await page.locator('#visual-metronome').click();
  await page.locator('#metronome-popover').getByLabel('Tempo in BPM').fill(value);
  await page.getByLabel('Close metronome settings').click();
}

async function selectBar(page: Page, bar: string) {
  await page.getByLabel('Select bars').click();
  await page.getByLabel(bar, { exact: true }).check();
  await page.getByLabel('Close bar selection').click();
}

async function setLoops(page: Page, option: string) {
  await loopLabel(page).click();
  await page.locator('#loop-selection-popover').getByRole('button', { name: option, exact: true }).click();
}

async function openFullReset(page: Page) {
  await page.keyboard.press('Shift+R');
  await expect(resetDialog(page)).toBeVisible();
}

test('single Reset keeps the practised tempo and restarts without a full-reset dialog', async ({
  page,
}) => {
  await page.goto('/');
  await disableCountIn(page);
  await setTempo(page, '90');
  await page.getByRole('button', { name: /Start performance/ }).click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();

  await restart(page).click();

  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await expect(tempoLabel(page)).toHaveText('90 BPM');
  await expect(resetDialog(page)).toHaveCount(0);
});

test('auto-reset restarts after the first missed note through the configured count-in', async ({
  page,
}) => {
  await page.goto('/');
  await setTempo(page, '120');
  await restart(page).click();
  await expect(restart(page)).toHaveAttribute('aria-pressed', 'true');

  await page.getByRole('button', { name: /Start performance/ }).click();
  const metronome = page.locator('#visual-metronome');
  await expect(metronome).toHaveClass(/count-in/);
  await expect(metronome).not.toHaveClass(/count-in/, { timeout: 15_000 });
  // The first expected note is left unplayed. Its settled miss re-enters the
  // same configured count-in instead of waiting for the bar to finish.
  await expect(metronome).toHaveClass(/count-in/, { timeout: 15_000 });
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
});

test('auto-reset off leaves a missed first note in the normal run', async ({ page }) => {
  await page.goto('/');
  await setTempo(page, '240');
  await disableCountIn(page);
  await expect(restart(page)).toHaveAttribute('aria-pressed', 'false');

  await page.getByRole('button', { name: /Start performance/ }).click();
  await expect
    .poll(() => page.evaluate(() => (window as any).rudiment.currentAudioBeat()), {
      timeout: 5_000,
    })
    .toBeGreaterThan(2.5);
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
});

test('Reset while paused restarts the active session without toggling auto-reset', async ({
  page,
}) => {
  await page.goto('/');
  await disableCountIn(page);
  const reset = restart(page);
  await reset.click();
  await expect(reset).toHaveAttribute('aria-pressed', 'true');

  await page.getByRole('button', { name: /Start performance/ }).click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await page.getByRole('button', { name: /Pause/ }).click();
  await expect(page.getByRole('button', { name: /Resume/ })).toBeVisible();

  await reset.click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await openFullReset(page);
  await resetDialog(page).getByRole('button', { name: 'Reset exercise' }).click();
  await expect(reset).toHaveAttribute('aria-pressed', 'true');
});

test('idle Reset toggles auto-reset; Shift+R opens the defaults confirmation', async ({
  page,
}) => {
  await page.goto('/');
  await disableCountIn(page);
  await setTempo(page, '90');
  await selectBar(page, 'Bar 2');
  await setLoops(page, '2 LOOPS');

  const reset = restart(page);
  await expect(reset).toHaveAttribute('aria-pressed', 'false');
  await expect(reset.locator('.restart-auto-reset-visible')).toHaveText('Reset toggles auto-reset');
  await reset.click();
  await expect(reset).toHaveAttribute('aria-pressed', 'true');
  await expect(reset).toHaveClass(/auto-reset-armed/);
  await reset.click();
  await expect(reset).toHaveAttribute('aria-pressed', 'false');

  // Idle Reset is a settings toggle, not a delayed restart or a second
  // gesture. Defaults remain available through the explicit keyboard route.
  await expect(page.getByRole('button', { name: /Pause/ })).toHaveCount(0);
  await expect
    .poll(() => page.evaluate(() => (window as any).rudiment.audioDiagnostics().activeRun))
    .toBe(false);

  await openFullReset(page);
  await expect(page.getByRole('heading', { name: 'Reset exercise to defaults?' })).toBeVisible();
  await resetDialog(page).getByRole('button', { name: 'Cancel' }).click();
  await expect(resetDialog(page)).toBeHidden();
  await expect(tempoLabel(page)).toHaveText('90 BPM');
  await expect(loopLabel(page)).toHaveText('1/2 LOOPS');
  await page.getByLabel('Select bars').click();
  await expect(page.getByLabel('Bar 2', { exact: true })).toBeChecked();
  await page.getByLabel('Close bar selection').click();
});

test('confirming full reset restores original tempo, all bars and single-pass looping together', async ({
  page,
}) => {
  await page.goto('/');
  await disableCountIn(page);
  await setTempo(page, '90');
  await selectBar(page, 'Bar 2');
  await setLoops(page, '2 LOOPS');

  await openFullReset(page);
  await resetDialog(page).getByRole('button', { name: 'Reset exercise' }).click();

  await expect(resetDialog(page)).toBeHidden();
  // The paradiddle's own metadata is 60 BPM; no hard-coded reset value.
  await expect(tempoLabel(page)).toHaveText('60 BPM');
  await expect(loopLabel(page)).toHaveText('1/1 LOOPS');
  await page.getByLabel('Select bars').click();
  await expect(page.getByLabel('Bar 2', { exact: true })).not.toBeChecked();
  await expect(page.locator('#bar-selection-popover')).toContainText(
    'All bars · Performance when played once',
  );
  await page.getByLabel('Close bar selection').click();
  // Full sheet plus one pass is the performance configuration, ready at its
  // start without automatic playback.
  await expect(page.getByRole('button', { name: /Start performance/ })).toBeVisible();
  await expect(page.getByRole('button', { name: /Pause/ })).toHaveCount(0);
});

test('Shift+R provides the keyboard route and Escape cancels it', async ({ page }) => {
  await page.goto('/');
  await setTempo(page, '90');

  await page.keyboard.press('Shift+R');
  await expect(resetDialog(page)).toBeVisible();
  await expect(resetDialog(page).getByRole('button', { name: 'Cancel' })).toBeFocused();

  await page.keyboard.press('Escape');
  await expect(resetDialog(page)).toBeHidden();
  await expect(tempoLabel(page)).toHaveText('90 BPM');
});

test('double activation during active practice never starts a second transport', async ({
  page,
}) => {
  await page.goto('/');
  await disableCountIn(page);
  await page.getByRole('button', { name: /Start performance/ }).click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();

  await restart(page).dblclick();
  await expect(resetDialog(page)).toBeVisible();
  // The already-running attempt continues behind the confirmation, exactly
  // once; the deferred first press never relaunched it.
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await expect
    .poll(() => page.evaluate(() => (window as any).rudiment.audioDiagnostics().activeRun))
    .toBe(true);

  await resetDialog(page).getByRole('button', { name: 'Reset exercise' }).click();
  await expect(page.getByRole('button', { name: /Pause/ })).toHaveCount(0);
  await expect
    .poll(() => page.evaluate(() => (window as any).rudiment.audioDiagnostics().activeRun))
    .toBe(false);
  await expect(page.getByRole('button', { name: /Start performance/ })).toBeVisible();
});

test('a visible hint appears only while the exercise differs from its defaults', async ({
  page,
}) => {
  await page.goto('/');
  const defaultsHint = page.locator('.restart-defaults-visible');
  const autoResetHint = page.locator('.restart-auto-reset-visible');
  await expect(autoResetHint).toBeVisible();
  await expect(defaultsHint).toBeHidden();

  await setTempo(page, '90');
  await expect(defaultsHint).toBeHidden();
  await page.getByRole('button', { name: /Start performance/ }).click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await expect(defaultsHint).toBeVisible();
  await expect(defaultsHint).toHaveText('Double-tap for defaults');

  await openFullReset(page);
  await resetDialog(page).getByRole('button', { name: 'Reset exercise' }).click();
  await expect(defaultsHint).toBeHidden();
  await expect(autoResetHint).toBeVisible();
});

test('full reset drops transient adaptive overrides but keeps Adaptive selected', async ({
  page,
}) => {
  await page.goto('/');
  await disableCountIn(page);
  const adaptive = page.getByRole('button', { name: 'Coach' });
  await adaptive.click();
  await expect(adaptive).toHaveAttribute('aria-pressed', 'true');
  await page.locator('.start-button').click();
  await expect(page.locator('.adaptive-status')).toContainText('Coach ready');

  await restart(page).dblclick();
  await expect(resetDialog(page)).toBeVisible();
  await resetDialog(page).getByRole('button', { name: 'Reset exercise' }).click();

  // The mode stays selected, but its session, scope and status are gone so the
  // cleared tempo/range cannot be reapplied by a stale remediation.
  await expect(adaptive).toHaveAttribute('aria-pressed', 'true');
  await expect(page.locator('.adaptive-status')).toHaveCount(0);
  await expect(tempoLabel(page)).toHaveText('60 BPM');
  await expect(loopLabel(page)).toHaveText('1/1 LOOPS');
  expect(
    await loopLabel(page).evaluate((element) => (element as HTMLButtonElement).disabled),
  ).toBe(false);
  // A fresh adaptive session can still be started.
  await page.locator('.start-button').click();
  await expect(page.locator('.adaptive-status')).toContainText('Coach ready');
});
