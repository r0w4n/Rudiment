import AxeBuilder from '@axe-core/playwright';
import { test, expect } from './fixtures';

// Published stage map navigation for the Zero to Hero stages. Seeded
// history drives state; the UI reads saved history only and never runs inside
// the playback clock.

const wcagTags = ['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa', 'wcag22aa'];

async function seedSettings(page: import('@playwright/test').Page, settings: Record<string, unknown>) {
  await page.addInitScript((value: Record<string, unknown>) => {
    if (localStorage.getItem('stage-map-settings-seeded')) return;
    localStorage.setItem('stage-map-settings-seeded', 'true');
    const request = indexedDB.open('rudiment', 2);
    request.onupgradeneeded = () => {
      const db = request.result;
      if (!db.objectStoreNames.contains('sessions')) db.createObjectStore('sessions', { keyPath: 'id' });
      if (!db.objectStoreNames.contains('settings')) db.createObjectStore('settings', { keyPath: 'key' });
      if (!db.objectStoreNames.contains('imports')) db.createObjectStore('imports', { keyPath: 'hash' });
      if (!db.objectStoreNames.contains('profiles')) db.createObjectStore('profiles', { keyPath: 'id' });
    };
    request.onsuccess = () => {
      const db = request.result;
      const tx = db.transaction('settings', 'readwrite');
      tx.objectStore('settings').put({ key: 'app', value });
      tx.oncomplete = () => db.close();
    };
  }, settings);
}

async function openStageMap(page: import('@playwright/test').Page) {
  const trigger = page.locator('#learning-paths-trigger');
  await trigger.click();
  const modal = page.getByRole('dialog', { name: 'Learning paths' });
  await expect(modal).toBeVisible();
  const scroll = page.locator('#stage-map-scroll');
  if (!(await scroll.isVisible())) {
    await modal.getByRole('button', { name: 'Continue Zero to Hero' }).click();
  }
  await expect(scroll).toBeVisible();
  return modal;
}

async function expectNoStageMapClipping(page: import('@playwright/test').Page) {
  const metrics = await page.evaluate(() => {
    const modal = document.getElementById('learning-paths-dialog');
    const scroll = document.getElementById('stage-map-scroll');
    if (!modal || !scroll) return null;
    const modalRect = modal.getBoundingClientRect();
    const clipped = Array.from(
      document.querySelectorAll(
        '#learning-paths-dialog .stage-map-step strong, #learning-paths-dialog .stage-map-step p, #learning-paths-dialog .stage-map-outcome strong, #learning-paths-dialog .stage-map-next strong',
      ),
    ).filter((element) => {
      const rect = element.getBoundingClientRect();
      const html = element as HTMLElement;
      return rect.right > modalRect.right + 1 || html.scrollWidth > html.clientWidth + 1;
    }).length;
    return {
      pageOverflow: document.documentElement.scrollWidth > window.innerWidth + 1,
      scrollOverflow: scroll.scrollWidth > scroll.clientWidth + 1,
      clipped,
      modalRight: modalRect.right,
      viewport: window.innerWidth,
    };
  });
  expect(metrics).not.toBeNull();
  expect(metrics?.pageOverflow).toBe(false);
  expect(metrics?.scrollOverflow).toBe(false);
  expect(metrics?.clipped).toBe(0);
  expect((metrics?.modalRight ?? 0) <= (metrics?.viewport ?? 0) + 1).toBe(true);
}

test('the stage map shows available stages, recommendation, evidence, per-skill progress and direct starts', async ({
  page,
}) => {
  await page.goto('/');
  await expect(page.locator('.score-note').first()).toBeVisible();
  const trigger = page.locator('#learning-paths-trigger');
  await trigger.focus();
  await page.keyboard.press('Enter');
  const modal = page.getByRole('dialog', { name: 'Learning paths' });
  await expect(modal).toBeVisible();
  // Opening from the overview card enters the journey and shows the stage map.
  const card = modal.getByRole('button', { name: 'Continue Zero to Hero' });
  await card.focus();
  await page.keyboard.press('Enter');
  await expect(page.locator('#stage-map-scroll')).toBeVisible();

  // Available stages only: stages 0-9 are published; future stages and the
  // held-out assessment/warm-ups are not exposed.
  for (const title of [
    'Stage 0 · Pulse',
    'Stage 1 · Subdivisions',
    'Stage 2 · Rests and feet',
    'Stage 3 · Backbeat',
    'Stage 4 · Displacement and dynamics',
    'Stage 5 · Phrases and fills',
    'Stage 6 · Independent systems',
    'Stage 7 · Contrasting feels and orchestration',
    'Stage 8 · Compound time and swing',
    'Stage 9 · Comping and coordination',
  ]) {
    await expect(modal.getByRole('heading', { name: title })).toBeVisible();
  }
  await expect(modal).not.toContainText('Stage 10 ·');
  await expect(modal).not.toContainText('Displacement assessment');
  await expect(modal).not.toContainText('Beginner warm-up');

  // Recommendation, why, missing evidence and a direct start action.
  await expect(modal.getByRole('heading', { name: 'Current recommendation' })).toBeVisible();
  await expect(modal.locator('.stage-map-recommendation')).toContainText('Start at the beginning');
  await expect(modal.locator('.stage-map-why')).toContainText('No saved performance history yet.');
  await expect(modal.locator('.stage-map-missing-block')).toContainText('Missing evidence');
  await expect(modal.locator('.stage-map-missing-block')).toContainText('Singles - quarters (not attempted)');
  await expect(modal.getByRole('button', { name: 'Start Singles - quarters', exact: true })).toBeVisible();
  await expect(modal.getByRole('button', { name: 'Start anyway · Singles - quarters', exact: true })).toBeVisible();
  await expect(
    modal.getByRole('button', { name: 'Start anyway · Basic groove - quarters · advisory override', exact: true }),
  ).toBeVisible();

  // Named stage outcomes stay separate from pool-wide weighted percentages;
  // non-colour status text accompanies every state.
  await expect(modal.locator('.stage-map-outcomes').first()).toContainText('Stage outcomes');
  await expect(modal.locator('.stage-map-outcome').first()).toContainText('Not started');
  await expect(modal.locator('.stage-map-outcome').first()).toContainText('0 of 1 eligible exercises complete');
  await expect(
    modal.getByRole('heading', { name: /Pool-wide skill mastery \(weighted — not stage completion\)/ }),
  ).toBeVisible();
  await expect(modal.locator('.stage-map-pool-skills')).toContainText('Rudiments');
  await expect(modal.locator('.stage-map-pool-skills')).toContainText('0% · 0 of');
  await expect(modal.locator('.stage-map-recommendation')).not.toContainText('Pool-wide skill mastery');

  // Optional alternatives are shown without awarding kit evidence.
  await expect(modal.locator('.stage-map-alternative').first()).toContainText('do not award kit evidence');
  await expect(modal.locator('.stage-map-step-equipment').first()).toContainText('Required equipment:');

  // Non-colour + keyboard focus: every rendered status has text, focus stays
  // trapped in the modal while tabbing, and axe finds no violations.
  await page.locator('#learning-paths-close').focus();
  for (let index = 0; index < 12; index += 1) await page.keyboard.press('Tab');
  const focusInside = await page.evaluate(() => {
    const dialog = document.getElementById('learning-paths-dialog');
    return Boolean(dialog && dialog.contains(document.activeElement));
  });
  expect(focusInside).toBe(true);
  await expect
    .poll(async () => {
      const results = await new AxeBuilder({ page }).include('#learning-paths-dialog').withTags(wcagTags).analyze();
      return results.violations.map((violation) => violation.id);
    })
    .toEqual([]);

  // Keyboard direct start loads the canonical exercise without autoplay and
  // returns focus to the trigger button when the modal closes.
  const direct = modal.getByRole('button', { name: 'Start anyway · Singles - quarters', exact: true });
  await direct.focus();
  await page.keyboard.press('Enter');
  await expect(modal).toBeHidden();
  await expect(page.locator('.exercise-heading')).toContainText('Singles - quarters');
  await expect(page.getByRole('button', { name: /Start practice/ })).toBeVisible();
  await expect(trigger).toHaveClass(/pathway-active/);
  await expect(trigger).toBeFocused();

  // Narrow phone and tablet layouts: no horizontal overflow, no clipped long
  // names, and the stage map remains operable.
  for (const viewport of [
    { width: 390, height: 844 },
    { width: 768, height: 1024 },
  ]) {
    await page.setViewportSize(viewport);
    await openStageMap(page);
    await expectNoStageMapClipping(page);
    await expect(modal.getByRole('button', { name: 'Start Singles - quarters', exact: true })).toBeVisible();
    await page.keyboard.press('Escape');
    await expect(modal).toBeHidden();
  }
});

test('direct start-anyway loads a step without awarding completion, and stale saved positions recover safely', async ({
  page,
}) => {
  await seedSettings(page, { activePathway: 'retired-stage-map-path', learningPath: 'retired-stage-map-path' });
  await page.goto('/');
  await expect(page.locator('.score-note').first()).toBeVisible();
  const trigger = page.locator('#learning-paths-trigger');
  // A retired saved pathway ID recovers to an ordinary unhighlighted trigger.
  await expect(trigger).not.toHaveClass(/pathway-active/);
  await expect(trigger).toHaveAccessibleName('Learning Paths');

  const modal = await openStageMap(page);
  await expect(modal).toContainText('0 of 125 completed · 0% complete');
  await modal
    .getByRole('button', { name: 'Start anyway · Basic groove - quarters · advisory override', exact: true })
    .click();
  await expect(modal).toBeHidden();
  await expect(page.locator('.exercise-heading')).toContainText('Basic groove - quarters');
  await expect(page.getByRole('button', { name: /Start practice/ })).toBeVisible();
  // Direct launch creates no attempt, stars or stage completion before play.
  await expect.poll(async () => (await page.evaluate(() => (window as any).rudiment.loadSessions())).length).toBe(0);
  await trigger.click();
  await expect(page.locator('#stage-map-scroll')).toBeVisible();
  await expect(modal).toContainText('0 of 125 completed · 0% complete');
  await expect(page.locator('#stage-map-stage-3')).toContainText('Not started');

  // Closing and reloading resumes the active journey from the persisted
  // existing setting; the trigger reopens the stage map directly.
  await page.keyboard.press('Escape');
  await expect(modal).toBeHidden();
  await expect
    .poll(async () => (await page.evaluate(() => (window as any).rudiment.loadSettings())).activePathway)
    .toBe('zero-to-hero-stages');
  await page.reload();
  await expect(page.locator('.score-note').first()).toBeVisible();
  await expect(trigger).toHaveClass(/pathway-active/);
  await expect(trigger).toHaveAccessibleName('Learning paths · following Zero to Hero');
  await trigger.click();
  await expect(modal).toBeVisible();
  await expect(page.locator('#stage-map-scroll')).toBeVisible();
});

test('a journey result returns to the intended stage map stage', async ({ page }) => {
  test.setTimeout(90_000);
  await page.goto('/');
  await expect(page.locator('.score-note').first()).toBeVisible();
  const modal = await openStageMap(page);
  await modal.getByRole('button', { name: 'Start Singles - quarters', exact: true }).click();
  await expect(modal).toBeHidden();
  await expect(page.locator('.exercise-heading')).toContainText('Singles - quarters');

  await page.locator('#visual-metronome').click();
  await page.locator('#metronome-popover').getByLabel('Tempo in BPM').fill('240');
  await page.getByLabel('Close metronome settings').click();
  await page.getByRole('button', { name: 'Open settings' }).click();
  await page.locator('#metronome-popover .metronome-count-in select').evaluate((select) => {
    const element = select as HTMLSelectElement;
    element.value = '0';
    element.dispatchEvent(new Event('change', { bubbles: true }));
  });
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await page.getByRole('button', { name: /Start performance/ }).click();
  await page.evaluate(async () => {
    await new Promise((resolve) => setTimeout(resolve, 165));
    for (let i = 0; i < 32; i += 1) {
      window.dispatchEvent(new KeyboardEvent('keydown', { key: 'j', bubbles: true }));
      await new Promise((resolve) => setTimeout(resolve, 125));
    }
  });
  const resultDialog = page.getByRole('dialog', { name: 'Session Complete' });
  await expect(resultDialog).toBeVisible({ timeout: 30_000 });
  const context = resultDialog.locator('.learning-path-result');
  await expect(context).toContainText('Zero to Hero');
  const back = context.getByRole('button', { name: 'Back to stage map · Stage 0' });
  await expect(back).toBeVisible();
  await back.click();
  await expect(resultDialog).toBeHidden();
  await expect(page.getByRole('dialog', { name: 'Learning paths' })).toBeVisible();
  await expect(page.locator('#stage-map-scroll')).toBeVisible();
  const stageZero = page.locator('#stage-map-stage-0');
  await expect(stageZero).toHaveClass(/focused/);
  await expect(stageZero).toHaveAttribute('aria-current', 'true');

  // Closing drops the one-open return focus: reopening via the highlighted
  // trigger follows the current recommendation, not the old focused stage.
  await page.keyboard.press('Escape');
  await expect(page.getByRole('dialog', { name: 'Learning paths' })).toBeHidden();
  await page.locator('#learning-paths-trigger').click();
  await expect(page.locator('#stage-map-scroll')).toBeVisible();
  await expect(page.locator('#learning-paths-dialog .stage-map-stage.focused')).toHaveCount(0);
});
