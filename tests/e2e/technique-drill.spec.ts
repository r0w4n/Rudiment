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

test('exercise guidance fits the fixed workspace at desktop and narrow sizes', async ({ page }) => {
  await loadPas04(page);
  for (const size of [
    { width: 1440, height: 900 },
    { width: 768, height: 1024 },
    { width: 390, height: 844 },
    { width: 844, height: 390 },
  ]) {
    await page.setViewportSize(size);
    const layout = await page.locator('.app').evaluate((app) => {
      const guidance = document.querySelector<HTMLElement>('.exercise-guidance');
      const button = document.querySelector<HTMLElement>('#technique-drill-start');
      const score = document.querySelector<HTMLElement>('#score-card');
      const appRect = app.getBoundingClientRect();
      const guidanceRect = guidance?.getBoundingClientRect();
      const buttonRect = button?.getBoundingClientRect();
      const scoreRect = score?.getBoundingClientRect();
      return {
        guidanceVisible: Boolean(guidanceRect && guidanceRect.width > 0 && guidanceRect.height > 0),
        guidanceInside:
          Boolean(guidanceRect) &&
          guidanceRect!.left >= appRect.left - 1 &&
          guidanceRect!.right <= appRect.right + 1 &&
          guidanceRect!.top >= appRect.top - 1 &&
          guidanceRect!.bottom <= appRect.bottom + 1,
        guidanceClipped: Boolean(
          guidance &&
          (guidance.scrollWidth > guidance.clientWidth + 1 || guidance.scrollHeight > guidance.clientHeight + 1),
        ),
        buttonInside:
          Boolean(buttonRect) &&
          buttonRect!.left >= 0 &&
          buttonRect!.right <= window.innerWidth + 1 &&
          buttonRect!.top >= 0 &&
          buttonRect!.bottom <= window.innerHeight + 1,
        scoreVisible: Boolean(scoreRect && scoreRect.height > 0),
        pageOverflowX: document.documentElement.scrollWidth > window.innerWidth + 1,
        pageOverflowY: document.documentElement.scrollHeight > window.innerHeight + 1,
      };
    });
    const where = `${size.width}x${size.height}`;
    expect(layout.guidanceVisible, `${where}: guidance visible`).toBe(true);
    expect(layout.guidanceInside, `${where}: guidance stays inside the app`).toBe(true);
    expect(layout.guidanceClipped, `${where}: guidance text is not clipped`).toBe(false);
    expect(layout.buttonInside, `${where}: drill button stays in the viewport`).toBe(true);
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

  const drill = page.locator('#technique-drill-start');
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

  // Start a drill: it runs unscored, is unavailable while running, and ends
  // cleanly without a result or saved history.
  await drill.click();
  await expect(drillIndicator).toBeVisible();
  await expect(startButton).toContainText('Pause');
  await expect(drill).toBeDisabled();
  await expect(startButton).toContainText(/Start (practice|performance)/, { timeout: 20_000 });
  await expect(drillIndicator).toBeHidden();
  await expect(resultDialog).toHaveCount(0);
  await expect.poll(async () => (await page.evaluate(() => (window as any).rudiment.loadSessions())).length).toBe(0);
  await expect(drill).toBeEnabled();

  // Space from the completed drill starts normal scored practice.
  await page.evaluate(() => (document.activeElement as HTMLElement | null)?.blur());
  await page.keyboard.press('Space');
  await expect(startButton).toContainText('Pause');
  await expect(drillIndicator).toBeHidden();
  await expect(resultDialog).toBeVisible({ timeout: 20_000 });
  await resultDialog.getByRole('button', { name: 'Back to score' }).click();
  await expect(resultDialog).toBeHidden();
  await expect(startButton).toContainText(/Start (practice|performance)/);

  // Changing the bar selection while a drill is paused turns the Start button
  // into a fresh manual start, which must also return to scored practice.
  await drill.click();
  await expect(drillIndicator).toBeVisible();
  await expect(startButton).toContainText('Pause');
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

  // A drum hit after a completed drill also starts scored practice.
  await drill.click();
  await expect(drillIndicator).toBeVisible();
  await expect(startButton).toContainText(/Start (practice|performance)/, { timeout: 20_000 });
  await expect(drillIndicator).toBeHidden();
  await page.keyboard.press('j');
  await expect(startButton).toContainText('Pause');
  await expect(drillIndicator).toBeHidden();
  await expect(resultDialog).toBeVisible({ timeout: 20_000 });
  await expect.poll(async () => (await page.evaluate(() => (window as any).rudiment.loadSessions())).length).toBe(3);
});

test('PAS04 leads with the unscored technique lesson and records practice without timing mastery', async ({ page }) => {
  test.setTimeout(120_000);
  await loadPas04(page);
  const guidance = page.locator('.exercise-guidance');
  await expect(guidance).toContainText('TECHNIQUE LESSON (UNSCORED)');
  await expect(guidance).toContainText('relaxed individual buzzes');
  await expect(guidance).toContainText('overlapping transitions between hands by sound');
  const text = await guidance.innerText();
  expect(text.indexOf('TECHNIQUE LESSON (UNSCORED)')).toBeLessThan(text.indexOf('HAND-PULSE TIMING STUDY'));
  await expect(guidance).toContainText('not evidence of buzz technique');

  await setCountIn(page, '0');
  await setTempo(page, '240');
  const drill = page.locator('#technique-drill-start');
  await drill.click();
  await expect(page.locator('.technique-drill-active')).toBeVisible();
  await expect(drill).toBeEnabled({ timeout: 25_000 });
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
