import AxeBuilder from '@axe-core/playwright';
import { test, expect, expectSingleScrollRegion } from './fixtures';

// Published stage map navigation for the Zero to Hero stages. Seeded
// history drives state; the UI reads saved history only and never runs inside
// the playback clock. Issue 761: Zero to Hero leads the path list, the modal
// is the single scroll region, and outcome/evidence/skill detail renders on
// demand behind explicit disclosures.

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
  const stages = page.locator('#stage-map-stage-list');
  if (!(await stages.isVisible())) {
    await modal.getByRole('button', { name: 'Continue Zero to Hero' }).click();
  }
  await expect(stages).toBeVisible();
  return modal;
}

async function expectNoStageMapClipping(page: import('@playwright/test').Page) {
  const metrics = await page.evaluate(() => {
    const modal = document.getElementById('learning-paths-dialog');
    const stages = document.getElementById('stage-map-stage-list');
    if (!modal || !stages) return null;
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
      stagesOverflow: stages.scrollWidth > stages.clientWidth + 1,
      clipped,
      modalRight: modalRect.right,
      viewport: window.innerWidth,
    };
  });
  expect(metrics).not.toBeNull();
  expect(metrics?.pageOverflow).toBe(false);
  expect(metrics?.stagesOverflow).toBe(false);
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
  // Issue 761: Zero to Hero is the first learning path listed.
  const cardTitles = await modal.locator('.learning-path-card h3').allTextContents();
  expect(cardTitles[0]).toBe('Zero to Hero');
  expect(cardTitles.indexOf('Foundations → Advanced')).toBeGreaterThan(0);
  const card = modal.getByRole('button', { name: 'Continue Zero to Hero' });
  await card.focus();
  await page.keyboard.press('Enter');
  await expect(page.locator('#stage-map-stage-list')).toBeVisible();

  // Issue 761: one scroll region — the modal itself. Nothing inside the
  // dialog scrolls separately, and the recommended next step is on screen
  // without scrolling, so a first-time learner sees what to play next.
  await expectSingleScrollRegion(page);
  await expect(modal.locator('.stage-map-next')).toBeInViewport();
  expect(await page.evaluate(() => window.scrollY)).toBe(0);

  // Available stages only: stages 0-10 are published; future stages and the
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
    'Stage 10 · Integrated performances',
  ]) {
    await expect(modal.getByRole('heading', { name: title })).toBeVisible();
  }
  await expect(modal).not.toContainText('Displacement assessment');
  await expect(modal).not.toContainText('Beginner warm-up');

  // Recommendation, override and direct starts stay in plain sight (issue
  // 761); the why list, the missing-evidence register and the per-step
  // detail render on demand behind explicit disclosures.
  await expect(modal.getByRole('heading', { name: 'Current recommendation' })).toBeVisible();
  await expect(modal.locator('.stage-map-recommendation')).toContainText('Start at the beginning');
  await expect(modal.getByRole('button', { name: 'Start Singles - quarters', exact: true })).toBeVisible();
  await expect(modal.getByRole('button', { name: 'Start anyway · Singles - quarters', exact: true })).toBeVisible();
  await expect(
    modal.getByRole('button', { name: 'Start anyway · Basic groove - quarters · advisory override', exact: true }),
  ).toBeVisible();

  const why = modal.locator('.stage-map-why');
  await expect(why).not.toHaveAttribute('open');
  await expect(why.locator('ul')).toBeHidden();
  await why.locator('summary').click();
  await expect(why).toHaveAttribute('open');
  await expect(why.locator('ul')).toBeVisible();
  await expect(why).toContainText('No saved performance history yet.');

  const missing = modal.locator('.stage-map-missing-block');
  await expect(missing).not.toHaveAttribute('open');
  await expect(missing).toContainText('Missing evidence');
  await missing.locator('summary').click();
  await expect(missing).toHaveAttribute('open');
  await expect(missing).toContainText('Singles - quarters (not attempted)');

  const stepDetails = modal.locator('.stage-map-step-details').first();
  await expect(stepDetails).not.toHaveAttribute('open');
  await expect(stepDetails.locator('.stage-map-step-equipment')).toBeHidden();
  await stepDetails.locator('summary').click();
  await expect(stepDetails).toHaveAttribute('open');
  await expect(stepDetails.locator('.stage-map-step-equipment')).toBeVisible();
  await expect(stepDetails.locator('.stage-map-step-equipment')).toContainText('Required equipment:');

  // Named stage outcomes stay separate from pool-wide weighted percentages;
  // non-colour status text accompanies every state. Both open on demand.
  const outcomes = modal.locator('.stage-map-outcomes').first();
  await expect(outcomes).toContainText('Stage outcomes');
  await outcomes.locator('summary').click();
  await expect(modal.locator('.stage-map-outcome').first()).toBeVisible();
  await expect(modal.locator('.stage-map-outcome').first()).toContainText('Not started');
  await expect(modal.locator('.stage-map-outcome').first()).toContainText('0 of 1 eligible exercises complete');
  await expect(
    modal.getByRole('heading', { name: /Pool-wide skill mastery \(weighted — not stage completion\)/ }),
  ).toBeVisible();
  const stageSkills = modal.locator('.stage-map-skills').first();
  await expect(stageSkills).not.toHaveAttribute('open');
  await expect(stageSkills.locator('p')).toBeHidden();
  const poolSkills = modal.locator('.stage-map-pool-skills');
  await expect(poolSkills).not.toHaveAttribute('open');
  await expect(poolSkills.locator('ul')).toBeHidden();
  await poolSkills.locator('summary').click();
  await expect(poolSkills).toHaveAttribute('open');
  await expect(poolSkills).toContainText('Rudiments');
  await expect(poolSkills).toContainText('0% · 0 of');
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

  // The last focusable control is the final summary disclosure: Tab from it
  // wraps to the first header action (All paths), and Shift+Tab from there
  // wraps back to it. Without `summary` in the trap's selector this
  // wrap-around would fail.
  const lastSummary = modal.locator('.stage-map-pool-skills > summary');
  await lastSummary.focus();
  await page.keyboard.press('Tab');
  await expect(modal.locator('.learning-path-back')).toBeFocused();
  await page.keyboard.press('Shift+Tab');
  await expect(lastSummary).toBeFocused();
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
    await expectSingleScrollRegion(page);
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
  await expect(modal).toContainText('0 of 119 completed · 0% complete');
  await modal
    .getByRole('button', { name: 'Start anyway · Basic groove - quarters · advisory override', exact: true })
    .click();
  await expect(modal).toBeHidden();
  await expect(page.locator('.exercise-heading')).toContainText('Basic groove - quarters');
  await expect(page.getByRole('button', { name: /Start practice/ })).toBeVisible();
  // Direct launch creates no attempt, stars or stage completion before play.
  await expect.poll(async () => (await page.evaluate(() => (window as any).rudiment.loadSessions())).length).toBe(0);
  await trigger.click();
  await expect(page.locator('#stage-map-stage-list')).toBeVisible();
  await expect(modal).toContainText('0 of 119 completed · 0% complete');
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
  await expect(page.locator('#stage-map-stage-list')).toBeVisible();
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
  await expect(page.locator('#stage-map-stage-list')).toBeVisible();
  const stageZero = page.locator('#stage-map-stage-0');
  await expect(stageZero).toHaveClass(/focused/);
  await expect(stageZero).toHaveAttribute('aria-current', 'true');

  // Closing drops the one-open return focus: reopening via the highlighted
  // trigger follows the current recommendation, not the old focused stage.
  await page.keyboard.press('Escape');
  await expect(page.getByRole('dialog', { name: 'Learning paths' })).toBeHidden();
  await page.locator('#learning-paths-trigger').click();
  await expect(page.locator('#stage-map-stage-list')).toBeVisible();
  await expect(page.locator('#learning-paths-dialog .stage-map-stage.focused')).toHaveCount(0);
});

// Seeds a three-gold-star performance of stage 0's only step, so the journey
// recommendation (and the open-time scroll) targets stage 1 — a section far
// taller than the modal itself.
async function seedStageZeroComplete(page: import('@playwright/test').Page) {
  await page.addInitScript(() => {
    if (localStorage.getItem('stage-map-stage-zero-complete-seeded')) return;
    localStorage.setItem('stage-map-stage-zero-complete-seeded', 'true');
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
      const transaction = db.transaction(['sessions'], 'readwrite');
      transaction.objectStore('sessions').put({
        id: 'stage-zero-complete',
        endedAt: '2026-01-01T00:00:01Z',
        exerciseId: 'f01_singles_quarters',
        exerciseTitle: 'f01_singles_quarters',
        exerciseHash: '',
        bpm: 60,
        inputMode: 'demo',
        scoringVersion: 'v4',
        toleranceMs: 35,
        latencyMs: 0,
        summary: {
          score: 99,
          matched: 1,
          expected: 1,
          missed: 0,
          extras: 0,
          wrong_instrument: 0,
          mean_abs_error_ms: null,
          signed_mean_error_ms: null,
          timing_consistency_ms: null,
          scoring_version: 'v4',
          results: [],
        },
        observed: [],
        schemaVersion: 1,
        mode: 'performance',
      });
      transaction.oncomplete = () => db.close();
    };
  });
}

// Issue 761: the modal is the one scroll region, so "in view" means the
// element's box overlaps the modal's own visible client area — a window
// check alone could pass for content clipped by the modal.
async function modalViewportOverlap(page: import('@playwright/test').Page, selector: string) {
  return page.evaluate((target: string) => {
    const modal = document.getElementById('learning-paths-dialog');
    const body = document.getElementById('learning-paths-body');
    const element = document.querySelector<HTMLElement>(target);
    if (!modal || !body || !element) return null;
    const header = modal.querySelector('.modal-shell-header');
    const inHeader = header?.contains(element) ?? false;
    const clip = inHeader ? modal.getBoundingClientRect() : body.getBoundingClientRect();
    const rect = element.getBoundingClientRect();
    const overlapX = Math.max(0, Math.min(rect.right, clip.right) - Math.max(rect.left, clip.left));
    const overlapY = Math.max(0, Math.min(rect.bottom, clip.bottom) - Math.max(rect.top, clip.top));
    return (overlapX * overlapY) / Math.max(1, rect.width * rect.height);
  }, selector);
}

test('opening Zero to Hero past stage 0 lands on the tall Stage 1 header, not its tail', async ({ page }) => {
  test.setTimeout(90_000);
  await seedStageZeroComplete(page);
  await page.goto('/');
  await expect(page.locator('.score-note').first()).toBeVisible();
  const modal = await openStageMap(page);

  // Stage 0's single step is complete, so the recommendation and the
  // open-time scroll target stage 1 — a section taller than the modal.
  await expect(page.locator('#stage-map-stage-0')).toContainText('Complete');
  await expect(modal.locator('.stage-map-recommendation')).toContainText('Singles - eighths');
  await expect(modal).toContainText('1 of 119 completed');

  // Issue 761 regression: the modal must land where the learner sees both
  // which stage they are on and what to play next: the Stage 1 header,
  // status, progress and first steps in view together with the
  // recommendation block.
  await expect
    .poll(async () => (await modalViewportOverlap(page, '#stage-map-stage-title-1')) ?? -1)
    .toBeGreaterThan(0.9);
  await expect(await modalViewportOverlap(page, '#stage-map-stage-1 .stage-map-stage-progress')).toBeGreaterThan(0.9);
  await expect(await modalViewportOverlap(page, '#stage-map-stage-1 .stage-map-step')).toBeGreaterThan(0.9);
  await expect(await modalViewportOverlap(page, '#learning-paths-dialog .stage-map-next')).toBeGreaterThan(0.9);
  // The sticky modal header and detail head keep Close, Back and Exit
  // reachable while the modal is scrolled to the recommendation.
  await expect(await modalViewportOverlap(page, '#learning-paths-close')).toBeGreaterThan(0.9);
  await expect(await modalViewportOverlap(page, '#learning-paths-dialog .learning-path-back')).toBeGreaterThan(0.9);
  await expect(await modalViewportOverlap(page, '#learning-paths-dialog .learning-path-exit')).toBeGreaterThan(0.9);

  // Returning from a stage 1 result focuses the same tall stage and must
  // land on its header too.
  await modal.getByRole('button', { name: 'Start Singles - eighths', exact: true }).click();
  await expect(modal).toBeHidden();
  await expect(page.locator('.exercise-heading')).toContainText('Singles - eighths');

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
  const back = context.getByRole('button', { name: 'Back to stage map · Stage 1' });
  await expect(back).toBeVisible();
  await back.click();
  await expect(resultDialog).toBeHidden();
  await expect(page.getByRole('dialog', { name: 'Learning paths' })).toBeVisible();
  await expect(page.locator('#stage-map-stage-list')).toBeVisible();
  const stageOne = page.locator('#stage-map-stage-1');
  await expect(stageOne).toHaveClass(/focused/);
  await expect(stageOne).toHaveAttribute('aria-current', 'true');
  await expect
    .poll(async () => (await modalViewportOverlap(page, '#stage-map-stage-title-1')) ?? -1)
    .toBeGreaterThan(0.9);
  await expect(await modalViewportOverlap(page, '#learning-paths-dialog .stage-map-next')).toBeGreaterThan(0.9);
});

// Issue 761 review: when the recommendation, stage header and first step do
// not fit the modal viewport, the shared fallback top-aligns the tall stage
// instead of hiding its header behind its own tail.
test('opening Zero to Hero on a short viewport top-aligns the stage header', async ({ page }) => {
  test.setTimeout(90_000);
  await page.setViewportSize({ width: 768, height: 360 });
  await seedStageZeroComplete(page);
  await page.goto('/');
  await expect(page.locator('.score-note').first()).toBeVisible();
  const modal = await openStageMap(page);

  await expect(modal.locator('.stage-map-recommendation')).toContainText('Singles - eighths');
  await expect
    .poll(async () => (await modalViewportOverlap(page, '#stage-map-stage-title-1')) ?? -1)
    .toBeGreaterThan(0.9);
  await expect(await modalViewportOverlap(page, '#stage-map-stage-1 .stage-map-stage-progress')).toBeGreaterThan(0.9);
  await expect(await modalViewportOverlap(page, '#stage-map-stage-1 .stage-map-step')).toBeGreaterThan(0.9);
});
