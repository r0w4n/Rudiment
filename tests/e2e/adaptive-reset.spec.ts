import type { Page } from '@playwright/test';
import { test, expect, setCountIn} from './fixtures';
import { startIncompleteHitter } from './adaptive-input';

// Issue 130: Reset during Adaptive Training must restart the current adaptive
// activity instead of initialising a new adaptive session. The active
// session's controller, tempo, scope and progression survive; only the
// transient attempt state is cleared, and the reset never consumes an attempt
// (no adaptive tempo decision is triggered by the reset itself).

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

// Drives a range setting to an exact value: range inputs do not support
// Playwright's fill(), so set the value and dispatch the same input event a
// user drag produces.
async function setRangeInSettings(page: Page, labelText: string, value: string) {
  await page.getByRole('button', { name: 'Open settings' }).click();
  await page
    .locator('#settings-dialog label', { hasText: labelText })
    .locator('input[type="range"]')
    .evaluate((element, next) => {
      const input = element as HTMLInputElement;
      input.value = next;
      input.dispatchEvent(new Event('input', { bubbles: true }));
    }, value);
  await page.getByRole('button', { name: 'Close settings' }).first().click();
}

// Observable proxy for "an adaptive session is active": the loop control and
// individual bar checkboxes are disabled only while an adaptive session owns
// the run.
const sessionActive = (page: Page) =>
  page.locator('#loop-control-trigger').evaluate((element) => (element as HTMLButtonElement).disabled);

const tempoLabel = (page: Page) => page.locator('.visual-metronome-label');

test('full-sheet reset keeps the assessment session, tempo and scope', async ({ page }) => {
  await page.goto('/');
  await disableCountIn(page);
  const initial = await tempoLabel(page).textContent();
  expect(initial).toMatch(/BPM$/);

  await page.getByRole('button', { name: 'Coach' }).click();
  await page.locator('.start-button').click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await expect.poll(() => sessionActive(page), { timeout: 7_000 }).toBe(true);
  await expect(page.locator('.adaptive-status')).toContainText('Coach ready');

  // Reset (keyboard shortcut "r") clears the transient attempt but must keep
  // the adaptive session, its tempo and the full-sheet scope. Before issue
  // 130 this teardown left the loop control enabled again.
  await page.keyboard.press('r');
  expect(await sessionActive(page)).toBe(true);
  await expect(tempoLabel(page)).toHaveText(initial!);
  await expect(page.locator('.adaptive-status')).toContainText('Coach ready');

  // The next start resumes the same activity instead of initialising a new
  // adaptive session at the original tempo.
  await page.getByRole('button', { name: /Restart/ }).click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await expect.poll(() => sessionActive(page), { timeout: 7_000 }).toBe(true);
  await expect(tempoLabel(page)).toHaveText(initial!);
  await expect(page.locator('.adaptive-status')).toContainText('Coach ready');
});

test('single-bar reset keeps the guided bar and the adjusted tempo', async ({ page }) => {
  test.setTimeout(180_000);
  await page.setViewportSize({ width: 1280, height: 720 });
  await page.goto('/');
  await disableCountIn(page);
  // A fast tempo keeps the failing assessment attempts short.
  await setTempo(page, '240');
  // Clamp the supported minimum just below the starting tempo: after the
  // policy's first reduction the tempo is at its floor, so the adapted tempo
  // stays stable while the reset assertions run instead of racing the next
  // transition.
  await setRangeInSettings(page, 'Minimum BPM', '230');

  await page.getByRole('button', { name: 'Coach' }).click();
  await page.locator('.start-button').click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await expect.poll(() => sessionActive(page), { timeout: 7_000 }).toBe(true);
  await expect(tempoLabel(page)).toHaveText('240 BPM');
  // Play a usable but difficult attempt stream (half the notes missed). A
  // silent run is missing input, which Coach C04 never turns into a tempo
  // reduction or a focused-bar decision.
  await startIncompleteHitter(page);

  // Play nothing: sustained difficulty eventually lowers the tempo to the
  // supported floor and enters guided bar practice.
  await expect
    .poll(async () => tempoLabel(page).textContent(), { timeout: 120_000, intervals: [100] })
    .toBe('230 BPM');
  await expect(page.locator('.adaptive-status')).toContainText('Focused bars', {
    timeout: 120_000,
  });

  // Reset preserves the established adaptive progression: the adjusted tempo
  // and the guided-bar scope survive, and the session stays active.
  await page.keyboard.press('r');
  expect(await sessionActive(page)).toBe(true);
  await expect(tempoLabel(page)).toHaveText('230 BPM');
  await expect(page.locator('.adaptive-status')).toContainText('Focused bars');

  await page.getByRole('button', { name: /Restart/ }).click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await expect.poll(() => sessionActive(page), { timeout: 7_000 }).toBe(true);
  await expect(tempoLabel(page)).toHaveText('230 BPM');
  await expect(page.locator('.adaptive-status')).toContainText('Focused bars');
});

test('non-adaptive reset stays standard and keeps the tempo', async ({ page }) => {
  await page.goto('/');
  await disableCountIn(page);
  const initial = await tempoLabel(page).textContent();

  await page.getByRole('button', { name: /Start performance/ }).click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await expect.poll(() => sessionActive(page), { timeout: 7_000 }).toBe(false);

  await page.keyboard.press('r');
  expect(await sessionActive(page)).toBe(false);

  await page.getByRole('button', { name: /Restart/ }).click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await expect.poll(() => sessionActive(page), { timeout: 7_000 }).toBe(false);
  await expect(tempoLabel(page)).toHaveText(initial!);
});
