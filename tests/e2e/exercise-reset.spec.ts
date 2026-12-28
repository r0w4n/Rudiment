import type { Page } from '@playwright/test';
import { test, expect, setCountIn } from './fixtures';

// Issue 393: Reset keeps its active-session restart behaviour, while Shift+R
// and a rapid second activation restore the loaded exercise's defaults
// immediately without a confirmation. When idle, the same control toggles
// auto-reset.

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

async function expectRestoredDefaults(page: Page) {
  // The paradiddle's own metadata is 60 BPM; no hard-coded reset value.
  await expect(tempoLabel(page)).toHaveText('60 BPM');
  await expect(loopLabel(page)).toHaveText('1/1 LOOPS');
  await page.getByLabel('Select bars').click();
  await expect(page.getByLabel('Bar 2', { exact: true })).not.toBeChecked();
  await expect(page.locator('#bar-selection-popover')).toContainText(
    'All bars · Performance when played once',
  );
  await page.getByLabel('Close bar selection').click();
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

test('auto-reset armed glow and reset hint persist through performance', async ({ page }) => {
  await page.goto('/');
  await disableCountIn(page);
  const reset = restart(page);
  const autoResetHint = reset.locator('.restart-auto-reset-visible');
  const resetHint = reset.locator('.restart-defaults-visible');
  await expect(reset).not.toHaveClass(/auto-reset-armed/);

  await reset.click();
  await expect(reset).toHaveAttribute('aria-pressed', 'true');
  await expect(reset).toHaveClass(/auto-reset-armed/);
  await expect(autoResetHint).toBeVisible();
  await expect(autoResetHint).toHaveText('Reset toggles auto-reset');

  await page.getByRole('button', { name: /Start performance/ }).click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await expect(reset).toHaveClass(/auto-reset-armed/);
  await expect(resetHint).toBeVisible();
  await expect(resetHint).toHaveText('Double-tap to reset the exercise');
  await expect(autoResetHint).toBeHidden();

  // Returning to the stopped state keeps the glow while the toggle stays on.
  await page.keyboard.press('Shift+R');
  await expect(reset).toHaveClass(/auto-reset-armed/);
  await expect(autoResetHint).toBeVisible();

  // Toggling auto-reset off removes the glow.
  await reset.click();
  await expect(reset).toHaveAttribute('aria-pressed', 'false');
  await expect(reset).not.toHaveClass(/auto-reset-armed/);
});

test('auto-reset off shows no armed glow before or during performance', async ({ page }) => {
  await page.goto('/');
  await disableCountIn(page);
  const reset = restart(page);
  const resetHint = reset.locator('.restart-defaults-visible');
  await expect(reset).not.toHaveClass(/auto-reset-armed/);
  await expect(resetHint).toBeHidden();

  // #748: the reset action hint shows during performance even when the
  // exercise matches its defaults and auto-reset is off.
  await page.getByRole('button', { name: /Start performance/ }).click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await expect(reset).not.toHaveClass(/auto-reset-armed/);
  await expect(resetHint).toBeVisible();
  await expect(resetHint).toHaveText('Double-tap to reset the exercise');
});

test('the compact reset button contains the reset hint during performance', async ({ page }) => {
  for (const size of [
    { name: 'small portrait', width: 320, height: 568 },
    { name: 'short landscape', width: 568, height: 320 },
    { name: 'wide phone landscape', width: 844, height: 390 },
  ]) {
    await page.setViewportSize(size);
    await page.goto('/');
    await disableCountIn(page);
    const reset = restart(page);
    await reset.click();
    await page.getByRole('button', { name: /Start performance/ }).click();
    await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();

    const hint = reset.locator('.restart-defaults-visible');
    await expect(hint).toBeVisible();
    await expect(hint).toHaveText('Double-tap to reset the exercise');
    const fit = await reset.evaluate((button) => {
      const box = button.getBoundingClientRect();
      const inside = (selector: string) => {
        const child = button.querySelector(selector)!.getBoundingClientRect();
        return (
          child.top >= box.top - 0.5 &&
          child.bottom <= box.bottom + 0.5 &&
          child.left >= box.left - 0.5 &&
          child.right <= box.right + 0.5
        );
      };
      return { icon: inside('.transport-icon'), hint: inside('.restart-defaults-visible') };
    });
    expect(fit, size.name).toEqual({ icon: true, hint: true });
  }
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
  await page.keyboard.press('Shift+R');
  await expect(reset).toHaveAttribute('aria-pressed', 'true');
  await expect(page.getByRole('button', { name: /Pause/ })).toHaveCount(0);
});

test('idle Reset toggles auto-reset; Shift+R resets defaults immediately without a modal', async ({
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
  await expect(tempoLabel(page)).toHaveText('90 BPM');

  await page.keyboard.press('Shift+R');
  await expect(resetDialog(page)).toHaveCount(0);
  await expectRestoredDefaults(page);
  // Full sheet plus one pass is the performance configuration, ready at its
  // start without automatic playback.
  await expect(page.getByRole('button', { name: /Start performance/ })).toBeVisible();
  await expect(page.getByRole('button', { name: /Pause/ })).toHaveCount(0);
});

test('double-tap Reset resets the exercise immediately without a confirmation modal', async ({
  page,
}) => {
  await page.goto('/');
  await disableCountIn(page);
  await setTempo(page, '90');
  await selectBar(page, 'Bar 2');
  await setLoops(page, '2 LOOPS');
  await page.getByRole('button', { name: /Start performance/ }).click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();

  await restart(page).dblclick();

  // No confirmation appears at any point; the reset applies straight away.
  await expect(resetDialog(page)).toHaveCount(0);
  await expectRestoredDefaults(page);
  await expect(page.getByRole('button', { name: /Pause/ })).toHaveCount(0);
  await expect
    .poll(() => page.evaluate(() => (window as any).rudiment.audioDiagnostics().activeRun))
    .toBe(false);
});

test('Shift+R provides the keyboard route to the full reset immediately', async ({ page }) => {
  await page.goto('/');
  await disableCountIn(page);
  await setTempo(page, '90');
  await selectBar(page, 'Bar 2');
  await setLoops(page, '2 LOOPS');

  await page.keyboard.press('Shift+R');

  await expect(resetDialog(page)).toHaveCount(0);
  await expectRestoredDefaults(page);
});

test('double activation during active practice never starts a second transport', async ({
  page,
}) => {
  await page.goto('/');
  await disableCountIn(page);
  await page.getByRole('button', { name: /Start performance/ }).click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();

  await restart(page).dblclick();

  // The second activation performs the full reset instead of leaving the
  // first restart running; no confirmation or second transport appears.
  await expect(resetDialog(page)).toHaveCount(0);
  await expect(page.getByRole('button', { name: /Pause/ })).toHaveCount(0);
  await expect
    .poll(() => page.evaluate(() => (window as any).rudiment.audioDiagnostics().activeRun))
    .toBe(false);
  await expect(page.getByRole('button', { name: /Start performance/ })).toBeVisible();
});

test('the reset hint shows during performance and hides in idle', async ({ page }) => {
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
  await expect(defaultsHint).toHaveText('Double-tap to reset the exercise');

  await page.keyboard.press('Shift+R');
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
  await expect(resetDialog(page)).toHaveCount(0);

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
