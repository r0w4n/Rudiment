import type { Page } from '@playwright/test';
import { openApp, setCountIn, test, expect } from './fixtures';
import { setTempo } from './rudiment-helpers';

// Z00a review follow-up: the PAS04 technique drill is an explicit unscored
// mode with one lifecycle. It is available only outside Coach while idle or
// complete, ends at completion, and every normal manual start returns to
// scored practice.

async function loadPas04(page: Page) {
  await openApp(page);
  await page.locator('#midi-library-trigger').click();
  const library = page.getByRole('dialog', { name: 'Exercise library' });
  await library.getByLabel('Search exercises').fill('Multiple Bounce');
  await library.locator('.bundled-entry .library-load').filter({ hasText: 'Multiple Bounce Roll' }).click();
  await expect(library).toBeHidden();
  await expect(page.locator('.exercise-heading strong')).toHaveText('Multiple Bounce Roll — Hand-pulse timing');
  await expect(page.locator('.exercise-guidance')).toBeVisible();
}

async function loadFlam(page: Page) {
  await openApp(page);
  await page.locator('#midi-library-trigger').click();
  const library = page.getByRole('dialog', { name: 'Exercise library' });
  await library.getByLabel('Search exercises').fill('Flam');
  const card = library.locator('.bundled-entry').filter({
    has: page.locator('strong').filter({ hasText: /^Flam$/ }),
  });
  await card.locator('.library-load').click();
  await expect(library).toBeHidden();
  await expect(page.locator('.exercise-heading strong')).toHaveText('Flam');
}

async function loadPas35(page: Page) {
  await openApp(page);
  await page.locator('#midi-library-trigger').click();
  const library = page.getByRole('dialog', { name: 'Exercise library' });
  await library.getByLabel('Search exercises').fill('Single Dragadiddle');
  await library.locator('.bundled-entry').filter({ hasText: 'Single Dragadiddle' }).locator('.library-load').click();
  await expect(library).toBeHidden();
}

test('technique notes stay out of the notation workspace at desktop and narrow sizes', async ({ page }) => {
  await loadPas04(page);
  for (const size of [
    { width: 1440, height: 900 },
    { width: 768, height: 1024 },
    { width: 390, height: 844 },
    { width: 844, height: 390 },
  ]) {
    await page.setViewportSize(size);
    const layout = await page.locator('.app').evaluate(() => {
      const guidance = document.querySelector<HTMLElement>('.exercise-guidance');
      const button = document.querySelector<HTMLElement>('#technique-notes-trigger');
      const score = document.querySelector<HTMLElement>('#score-card');
      const guidanceRect = guidance?.getBoundingClientRect();
      const buttonRect = button?.getBoundingClientRect();
      const scoreRect = score?.getBoundingClientRect();
      return {
        guidanceSmall: Boolean(guidanceRect && guidanceRect.height < 60),
        buttonInside:
          Boolean(buttonRect) &&
          buttonRect!.left >= 0 &&
          buttonRect!.right <= window.innerWidth + 1 &&
          buttonRect!.top >= 0 &&
          buttonRect!.bottom <= window.innerHeight + 1,
        noteWallAbsent: !document.querySelector('.technique-lesson-note, .timing-study-note, .technique-practice-note'),
        notationFirst: Boolean(scoreRect && guidanceRect && scoreRect.top < guidanceRect.top),
        scoreVisible: Boolean(scoreRect && scoreRect.height > 0),
        pageOverflowX: document.documentElement.scrollWidth > window.innerWidth + 1,
        pageOverflowY: document.documentElement.scrollHeight > window.innerHeight + 1,
      };
    });
    const where = `${size.width}x${size.height}`;
    expect(layout.guidanceSmall, `${where}: only a compact info affordance is inline`).toBe(true);
    expect(layout.noteWallAbsent, `${where}: explanatory copy is not inline`).toBe(true);
    expect(layout.notationFirst, `${where}: notation precedes the note affordance`).toBe(true);
    expect(layout.buttonInside, `${where}: note affordance stays in the viewport`).toBe(true);
    expect(layout.scoreVisible, `${where}: score remains visible`).toBe(true);
    expect(layout.pageOverflowX, `${where}: no horizontal page overflow`).toBe(false);
    expect(layout.pageOverflowY, `${where}: no vertical page overflow`).toBe(false);
  }
});

test('technique drill is gated by Coach, ends cleanly and manual starts return to scored practice', async ({
  page,
}) => {
  test.setTimeout(150_000);
  await loadPas04(page);
  await setCountIn(page, '0');
  await setTempo(page, '240');

  const drill = page.locator('#technique-practice-mode');
  const coach = page.getByRole('button', { name: 'Coach' });
  const startButton = page.locator('.start-button');
  const drillIndicator = page.locator('.technique-drill-active');
  const resultDialog = page.getByRole('dialog', { name: 'Session Complete' });

  // Coach mode owns the session: the drill cannot start an adaptive run.
  await coach.click();
  await expect(coach).toHaveAttribute('aria-pressed', 'true');
  await expect(drill).toBeDisabled();
  await coach.click();
  await expect(coach).toHaveAttribute('aria-pressed', 'false');
  await expect(drill).toBeEnabled();

  // Arm unscored technique mode from ordinary controls, then use the one main
  // transport action. The toggle is unavailable while the run is active.
  await drill.click();
  await expect(drill).toHaveAttribute('aria-pressed', 'true');
  await startButton.click();
  await expect(startButton).toContainText('Pause');
  await expect(drillIndicator).toBeVisible();
  await expect(drill).toBeDisabled();
  await expect(startButton).toContainText(/Start (practice|performance)/, { timeout: 20_000 });
  await expect(drillIndicator).toBeHidden();
  await expect(resultDialog).toHaveCount(0);
  await expect.poll(async () => (await page.evaluate(() => (window as any).rudiment.loadSessions())).length).toBe(0);

  // A normal manual start returns to scored practice.
  await page.evaluate(() => (document.activeElement as HTMLElement | null)?.blur());
  await expect(startButton).toContainText(/Start (practice|performance)/, { timeout: 20_000 });
  await expect(drill).toBeEnabled();
  await startButton.click();
  await expect(startButton).toContainText('Pause');
  await expect(drillIndicator).toBeHidden();
  await expect(resultDialog).toBeVisible({ timeout: 20_000 });
  await resultDialog.getByRole('button', { name: 'Back to score' }).click();
  await expect(resultDialog).toBeHidden();
  await expect(startButton).toContainText(/Start (practice|performance)/);
  await expect.poll(async () => (await page.evaluate(() => (window as any).rudiment.loadSessions())).length).toBe(1);

  // A selection change while an unscored run is paused also returns to
  // scored practice through the main transport action.
  await drill.click();
  await expect(drill).toHaveAttribute('aria-pressed', 'true');
  await startButton.click();
  await expect(drillIndicator).toBeVisible();
  await startButton.click();
  await expect(startButton).toContainText('Resume');
  const barOne = page.locator('.score-note[data-score-bar="1"]').first();
  await barOne.click();
  await expect(page.locator('.score-bar-highlight.selected')).toHaveCount(1);
  await barOne.click();
  await expect(page.locator('.score-bar-highlight.selected')).toHaveCount(0);
  await expect(startButton).toContainText('Start selected bars');
  await startButton.click();
  await expect(startButton).toContainText('Pause');
  await expect(drillIndicator).toBeHidden();
  await expect(resultDialog).toBeVisible({ timeout: 30_000 });
  await expect.poll(async () => (await page.evaluate(() => (window as any).rudiment.loadSessions())).length).toBe(2);
  await resultDialog.getByRole('button', { name: 'Back to score' }).click();
  await expect(resultDialog).toBeHidden();

  // A drum-key start after an unscored run completes must be scored too.
  await drill.click();
  await expect(drill).toHaveAttribute('aria-pressed', 'true');
  await startButton.click();
  await expect(drillIndicator).toBeVisible();
  await expect(startButton).toContainText(/Start (practice|performance)/, { timeout: 20_000 });
  await expect(drillIndicator).toBeHidden();
  await page.evaluate(() => (document.activeElement as HTMLElement | null)?.blur());
  await page.keyboard.press('j');
  await expect(startButton).toContainText('Pause');
  await expect(drillIndicator).toBeHidden();
  await expect(resultDialog).toBeVisible({ timeout: 20_000 });
  await expect.poll(async () => (await page.evaluate(() => (window as any).rudiment.loadSessions())).length).toBe(3);
});

test('PAS04 notes open accessibly and unscored practice uses the ordinary transport control', async ({ page }) => {
  test.setTimeout(120_000);
  await loadPas04(page);
  const trigger = page.getByRole('button', { name: 'Exercise notes for Multiple Bounce Roll — Hand-pulse timing' });
  await expect(page.locator('.technique-lesson-note')).toHaveCount(0);
  await trigger.click();
  const notes = page.getByRole('dialog', { name: 'Multiple Bounce Roll — Hand-pulse timing' });
  await expect(notes).toBeVisible();
  await expect(notes).toContainText('relaxed individual buzzes');
  await expect(notes).toContainText('overlapping transitions between hands by sound');
  await expect(notes).toContainText('not evidence of buzz technique');
  await expect(notes.locator('button')).toHaveCount(1);
  await expect(notes.getByRole('button', { name: /start/i })).toHaveCount(0);
  await expect(page.locator('#technique-notes-close')).toBeFocused();
  await page.keyboard.press('Tab');
  await expect(page.locator('#technique-notes-close')).toBeFocused();
  await page.keyboard.press('Escape');
  await expect(notes).toHaveCount(0);
  await expect(trigger).toBeFocused();
  await page.keyboard.press('Enter');
  await expect(notes).toBeVisible();
  await expect(page.locator('#technique-notes-close')).toBeFocused();
  await page.keyboard.press('Escape');
  await expect(notes).toHaveCount(0);

  await setCountIn(page, '0');
  await setTempo(page, '240');
  const drill = page.locator('#technique-practice-mode');
  await drill.click();
  const startButton = page.locator('.start-button');
  await expect(drill).toHaveAttribute('aria-pressed', 'true');
  await startButton.click();
  await expect(startButton).toContainText('Pause');
  await expect(drill).toBeDisabled();
  await expect(startButton).toContainText(/Start (practice|performance)/, { timeout: 25_000 });
  await expect(drill).toBeEnabled();
  await expect(page.getByRole('dialog', { name: 'Session Complete' })).toHaveCount(0);
  await expect.poll(async () => (await page.evaluate(() => (window as any).rudiment.loadSessions())).length).toBe(0);
  expect(await page.evaluate(() => localStorage.getItem('rudiment-technique-lessons'))).toContain(
    'pas04_multiple_bounce_roll',
  );

  await page.locator('#learning-paths-trigger').click();
  const modal = page.getByRole('dialog', { name: 'Learning paths' });
  await modal.getByRole('button', { name: /Continue PAS 40/ }).click();
  await expect(modal.locator('.learning-path-progress')).toContainText('of 39 completed');
  const step = modal.locator('.learning-path-step').filter({ hasText: 'Multiple Bounce Roll — Hand-pulse timing' });
  await expect(step).toBeVisible();
  await expect(step).toContainText('Practised · unscored');
  await expect(step).not.toContainText('Completed');
  await expect(step).toHaveAttribute('aria-label', /not verified/);
  await expect(step.locator('.learning-path-stars')).toHaveCount(0);
});

test('Flam exact-spacing practice note uses the same modal affordance in the other guidance path', async ({ page }) => {
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await loadFlam(page);
  const trigger = page.getByRole('button', { name: 'Exercise notes for Flam' });
  await expect(page.locator('.timing-study-note, .technique-practice-note')).toHaveCount(0);
  await trigger.click();
  const notes = page.getByRole('dialog', { name: 'Flam' });
  await expect(notes).toBeVisible();
  await expect(notes).toContainText('Exact-spacing grace reading is a timing study');
  await expect(notes).toContainText('thicker principal stroke');
  await expect(notes.getByRole('button', { name: /start/i })).toHaveCount(0);
  const transitionDuration = await notes.evaluate((dialog) => getComputedStyle(dialog).transitionDuration);
  expect(parseFloat(transitionDuration)).toBeLessThan(0.01);
  await page.getByRole('button', { name: 'Close exercise notes' }).click();
  await expect(notes).toHaveCount(0);
  await expect(trigger).toBeFocused();
});

test('general PAS35 practice guidance keeps its note label in the modal', async ({ page }) => {
  await loadPas35(page);
  const title = 'Single Dragadiddle';
  await expect(page.locator('.exercise-heading strong')).toHaveText(title);
  const trigger = page.getByRole('button', { name: `Exercise notes for ${title}` });
  await trigger.click();
  const notes = page.getByRole('dialog', { name: title });
  await expect(notes).toContainText('PRACTICE NOTE');
  await expect(notes).toContainText('measured opening double');
  await expect(notes).not.toContainText('EXACT-SPACING TIMING STUDY');
});
