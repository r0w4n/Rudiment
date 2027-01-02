import AxeBuilder from '@axe-core/playwright';
import { test, expect, setCountIn, expectSingleScrollRegion } from './fixtures';

// Issue 166 (stage 2 of #164): the Learning Paths entry point sits beside the
// library button, opens a modal that lists every committed path with real
// progress from the stage-1 selectors, and opening a path selects, highlights
// and scrolls the first not-yet-3-gold-star step into view. Progress reads the
// saved performance history, so seeded sessions drive every assertion.

const wcagTags = ['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa', 'wcag22aa'];

// Seeds one scored session per entry with an explicit score, so 0/1/2/3-star
// boundary cases can be staged against the recommendation rule (issue 167).
async function seedScoredSteps(page: import('@playwright/test').Page, entries: Array<[string, number]>) {
  await page.addInitScript((pairs: Array<[string, number]>) => {
    if (localStorage.getItem('rudiment-learning-paths-stars-seeded')) return;
    localStorage.setItem('rudiment-learning-paths-stars-seeded', 'true');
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
      const store = transaction.objectStore('sessions');
      pairs.forEach(([exerciseId, score], index) => {
        store.put({
          id: `star-seed-${index}`,
          endedAt: `2026-01-01T00:00:${String(index + 1).padStart(2, '0')}Z`,
          exerciseId,
          exerciseTitle: exerciseId,
          exerciseHash: '',
          bpm: 60,
          inputMode: 'demo',
          scoringVersion: 'v5',
          toleranceMs: 35,
          latencyMs: 0,
          summary: {
            score,
            matched: 1,
            expected: 1,
            missed: 0,
            extras: 0,
            wrong_instrument: 0,
            mean_abs_error_ms: null,
            signed_mean_error_ms: null,
            timing_consistency_ms: null,
            scoring_version: 'v5',
            results: [],
          },
          observed: [],
          schemaVersion: 1,
          mode: 'performance',
        });
      });
      transaction.oncomplete = () => db.close();
    };
  }, entries);
}

// The first eleven Foundations steps in path order (issue 165 definitions,
// including the sixteenth-note doubles bridge before the singles→doubles
// transition and accent control before the accented paradiddle).
const COMPLETED_FOUNDATIONS_STEPS = [
  'f01_singles_quarters',
  'f02_singles_eighths',
  'f04_singles_sixteenths',
  'f05_doubles_eighths',
  'f06_doubles_sixteenths',
  'w09_singles_to_doubles',
  'f11_accent_displacement_eighths',
  'single-paradiddle',
  'w01_eight_on_a_hand',
  'f07_singles_kick_quarters',
  'f08_singles_kick_eighths',
];

// Seeds scored performances (3 gold stars each) before the app opens the
// database, so the recommendation starts at the step after the last seeded one
// and the roadmap must scroll to reach it.
async function seedCompletedSteps(page: import('@playwright/test').Page, exerciseIds: string[]) {
  await page.addInitScript((ids: string[]) => {
    if (localStorage.getItem('rudiment-learning-paths-seeded')) return;
    localStorage.setItem('rudiment-learning-paths-seeded', 'true');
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
      const store = transaction.objectStore('sessions');
      ids.forEach((exerciseId, index) => {
        store.put({
          id: `seed-${index}`,
          endedAt: `2026-01-01T00:00:${String(index + 1).padStart(2, '0')}Z`,
          exerciseId,
          exerciseTitle: exerciseId,
          exerciseHash: '',
          bpm: 60,
          inputMode: 'demo',
          scoringVersion: 'v5',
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
            scoring_version: 'v5',
            results: [],
          },
          observed: [],
          schemaVersion: 1,
          mode: 'performance',
        });
      });
      transaction.oncomplete = () => db.close();
    };
  }, exerciseIds);
}

async function openLearningPaths(page: import('@playwright/test').Page) {
  const trigger = page.locator('#learning-paths-trigger');
  await trigger.click();
  const modal = page.getByRole('dialog', { name: 'Learning paths' });
  await expect(modal).toBeVisible();
  return modal;
}

async function openFoundationsRoadmap(page: import('@playwright/test').Page) {
  const modal = await openLearningPaths(page);
  // Issue 180: with an active pathway the trigger reopens the roadmap
  // directly; only from the overview does the Continue action open it.
  const list = page.locator('#learning-path-step-list');
  if (!(await list.isVisible())) {
    await modal.getByRole('button', { name: 'Continue Foundations → Advanced' }).click();
  }
  await expect(list).toBeVisible();
  return { modal, list };
}

async function scrollState(page: import('@playwright/test').Page) {
  // Issue 811: the shared shell body is the single scroll region, so the
  // recommended step must be inside the body's visible viewport (below the
  // fixed header) and the page behind it must never move.
  return page.evaluate(() => {
    const modal = document.getElementById('learning-paths-body');
    const list = document.getElementById('learning-path-step-list');
    if (!modal || !list) return null;
    const step = list.querySelector<HTMLElement>('.learning-path-step.recommended');
    if (!step) return null;
    const modalRect = modal.getBoundingClientRect();
    const stepRect = step.getBoundingClientRect();
    return {
      scrollTop: modal.scrollTop,
      visible: stepRect.top >= modalRect.top && stepRect.bottom <= modalRect.bottom,
      pageScrollY: window.scrollY,
    };
  });
}

test('the learning paths button opens a responsive dialog with path overview and progress', async ({ page }) => {
  await page.goto('/');
  await expect(page.locator('.score-note').first()).toBeVisible();

  // The trigger sits beside the library button in the same workspace actions
  // group, ahead of the library control.
  const toolbar = await page.evaluate(() => {
    const trigger = document.getElementById('learning-paths-trigger');
    const library = document.getElementById('midi-library-trigger');
    if (!trigger || !library) return null;
    return {
      sameGroup: trigger.parentElement === library.parentElement,
      beforeLibrary: (trigger.compareDocumentPosition(library) & Node.DOCUMENT_POSITION_FOLLOWING) !== 0,
    };
  });
  expect(toolbar).toEqual({ sameGroup: true, beforeLibrary: true });

  const modal = await openLearningPaths(page);
  // Issue 761: Zero to Hero is the first learning path listed, ahead of the
  // five focused paths, and appears exactly once.
  const cardTitles = await modal.locator('.learning-path-card h3').allTextContents();
  expect(cardTitles[0]).toBe('Zero to Hero');
  expect(cardTitles).toHaveLength(6);
  expect(cardTitles.filter((title) => title === 'Zero to Hero')).toHaveLength(1);
  await expect(modal.getByText('Foundations → Advanced')).toBeVisible();
  await expect(modal.getByText('PAS 40')).toBeVisible();
  await expect(modal.getByText('0 of 30 completed · 0% complete')).toBeVisible();
  await expect(modal.getByText('0 of 39 completed · 0% complete')).toBeVisible();
  await expect(modal.getByRole('button', { name: 'Continue Foundations → Advanced' })).toBeVisible();
  await expect
    .poll(async () => {
      const results = await new AxeBuilder({ page }).withTags(wcagTags).analyze();
      return results.violations.map((violation) => violation.id);
    })
    .toEqual([]);
  await page.keyboard.press('Escape');
  await expect(modal).toBeHidden();
  await expect(page.locator('#learning-paths-trigger')).toBeFocused();

  // The same dialog stays usable on a phone-sized viewport.
  await page.setViewportSize({ width: 390, height: 844 });
  await openLearningPaths(page);
  await expect(modal.getByText('Foundations → Advanced')).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(modal).toBeHidden();
});

// Issue #872: assessment-only probes stay in the manifest and matched-probe
// bank, not in the Zero to Hero teaching route or its stage headings.
test('Zero to Hero is a 119-step teaching route with assessment probes excluded', async ({ page }) => {
  await page.goto('/');
  await expect(page.locator('.score-note').first()).toBeVisible();

  const modal = await openLearningPaths(page);
  await expect(modal.getByText('0 of 118 completed · 0% complete')).toBeVisible();
  await modal.getByRole('button', { name: 'Continue Zero to Hero' }).click();
  await expect(modal.getByRole('heading', { name: 'Zero to Hero' })).toBeVisible();

  const list = page.locator('#learning-path-step-list');
  await expect(list.locator('.learning-path-step')).toHaveCount(119);
  await expect(page.locator('#learning-path-step-118')).toBeVisible();
  await expect(page.locator('#learning-path-step-119')).toHaveCount(0);
  await expect(list.locator('h4', { hasText: 'Assessment probes' })).toHaveCount(0);
  for (const title of [
    'Pulse omission assessment',
    'Backbeat ghost-control assessment',
    'Displacement assessment',
    'Independent foot transfer assessment',
  ]) {
    await expect(list).not.toContainText(title);
  }
});

test('opening a path selects, highlights and scrolls the first sub-three-star step into view', async ({ page }) => {
  await seedCompletedSteps(page, COMPLETED_FOUNDATIONS_STEPS);
  await page.goto('/');
  await expect(page.locator('.score-note').first()).toBeVisible();

  // The overview reads real progress from the seeded history (11 of 30 done).
  const modal = await openLearningPaths(page);
  await expect(modal.getByText('11 of 30 completed · 37% complete')).toBeVisible();
  await modal.getByRole('button', { name: 'Continue Foundations → Advanced' }).click();

  const recommended = page.locator('.learning-path-step.recommended');
  await expect(recommended).toBeVisible();
  await expect(recommended).toHaveAttribute('aria-current', 'true');
  await expect(recommended).toContainText('Basic groove - quarters');
  await expect(recommended).toContainText('Up next');
  // Issue 761: the modal is the single scroll region — no inner step-list
  // scroller — and the recommended step is brought into the modal's own
  // viewport; the page behind the modal never scrolls.
  await expectSingleScrollRegion(page);
  await expect
    .poll(() => scrollState(page), { timeout: 5_000, message: 'recommended step must be inside the modal viewport' })
    .toEqual(expect.objectContaining({ visible: true, pageScrollY: 0 }));
  const scrolled = (await scrollState(page))?.scrollTop ?? 0;
  expect(scrolled).toBeGreaterThan(0);

  // Closing and reopening keeps the same recommendation without resetting to
  // the top of the list, including after a full reload.
  await page.keyboard.press('Escape');
  await expect(modal).toBeHidden();
  await page.reload();
  await expect(page.locator('.score-note').first()).toBeVisible();
  await openFoundationsRoadmap(page);
  await expect(page.locator('.learning-path-step.recommended')).toContainText('Basic groove - quarters');
  const state = await scrollState(page);
  expect(state?.scrollTop).toBeGreaterThan(0);
  expect(state).toEqual(expect.objectContaining({ visible: true }));
});

test('continue loads the recommended exercise without autoplay and replays never move the recommendation', async ({
  page,
}) => {
  await seedCompletedSteps(page, COMPLETED_FOUNDATIONS_STEPS);
  await page.goto('/');
  await expect(page.locator('.score-note').first()).toBeVisible();

  const modal = await openLearningPaths(page);
  await modal.getByRole('button', { name: 'Continue Foundations → Advanced' }).click();
  const recommended = page.locator('.learning-path-step.recommended');
  await expect(recommended).toContainText('Basic groove - quarters');

  // The footer CTA loads the recommended exercise into the existing workspace
  // through the shared bundle-loading mechanism, without starting playback:
  // the Start control remains in its idle state.
  await page.getByRole('button', { name: /^Practise Basic groove - quarters$/ }).click();
  await expect(page.getByRole('dialog', { name: 'Learning paths' })).toBeHidden();
  await expect(page.locator('.exercise-heading')).toContainText('Basic groove - quarters');
  await expect(page.getByRole('button', { name: /Start practice/ })).toBeVisible();

  // Loading an exercise out of order must not change the canonical
  // recommendation, which follows path order only.
  await openFoundationsRoadmap(page);
  await page.locator('.learning-path-step.recommended').click();
  await expect(page.getByRole('dialog', { name: 'Learning paths' })).toBeHidden();
  await openFoundationsRoadmap(page);
  await expect(page.locator('.learning-path-step.recommended')).toContainText('Basic groove - quarters');
});

test('a fully completed path shows an all-complete state with a replay option and no bogus next step', async ({
  page,
}) => {
  await seedCompletedSteps(page, [
    ...COMPLETED_FOUNDATIONS_STEPS,
    'f14_basic_groove_quarters',
    'f15_basic_groove_eighths',
    'w10_beginner_warmup',
    'f03_singles_triplets',
    'f06_doubles_sixteenths',
    'f09_singles_kick_triplets',
    'f10_singles_kick_sixteenths',
    'f12_accent_displacement_sixteenths',
    'f13_accent_ghost_control',
    'f16_basic_groove_moving_kick',
    'f17_groove_and_fill',
    'w03_beginner_subdivision_pyramid',
    'w02_hand_count_pyramid',
    'w06_beginner_coordination_pyramid',
    'w04_full_subdivision_pyramid',
    'w07_full_coordination_pyramid',
    'w11_intermediate_warmup',
    'w05_advanced_subdivision_pyramid',
    'w08_advanced_coordination_pyramid',
    'w12_advanced_warmup',
  ]);
  await page.goto('/');
  await expect(page.locator('.score-note').first()).toBeVisible();

  const modal = await openLearningPaths(page);
  await expect(modal.getByText('30 of 30 completed · 100% complete')).toBeVisible();
  await modal.getByRole('button', { name: 'Continue Foundations → Advanced' }).click();
  await expect(page.locator('.learning-path-complete')).toContainText(
    'Every step in this path has earned three gold stars',
  );
  await expect(page.locator('.learning-path-step.recommended')).toHaveCount(0);

  // The replay option still loads the first exercise into the workspace.
  await modal.getByRole('button', { name: 'Replay from the start' }).click();
  await expect(page.getByRole('dialog', { name: 'Learning paths' })).toBeHidden();
  await expect(page.locator('.exercise-heading')).toContainText('Singles - quarters');
});

// Issue 167 (stage 3 of #164) and issue 181: the complete journey — open path,
// load the recommended step, complete a scored performance, and return to the
// path with refreshed context — without changing the existing results view or
// scoring. Issue 181: the progression action belongs to a three-star result
// only, shown prominently with a visible, cancellable automatic-advancement
// countdown; results below three stars keep the context and the established
// retry controls without any next-exercise action or automatic advancement.
test('a path-initiated performance adds path context, and only a three-star result offers progression', async ({
  page,
}) => {
  test.setTimeout(90_000);
  await seedCompletedSteps(page, COMPLETED_FOUNDATIONS_STEPS);
  await page.goto('/');
  await expect(page.locator('.score-note').first()).toBeVisible();

  // Load the recommended step from the roadmap; the workspace stays idle
  // (no autoplay) and no path context exists before a performance.
  const modal = await openLearningPaths(page);
  await modal.getByRole('button', { name: 'Continue Foundations → Advanced' }).click();
  await page.getByRole('button', { name: /^Practise Basic groove - quarters$/ }).click();
  await expect(page.getByRole('dialog', { name: 'Learning paths' })).toBeHidden();
  await expect(page.locator('.exercise-heading')).toContainText('Basic groove - quarters');
  await expect(page.getByRole('button', { name: /Start practice/ })).toBeVisible();

  // Complete a scored Performance attempt with the existing controls.
  await page.locator('#visual-metronome').click();
  await page.locator('#metronome-popover').getByLabel('Tempo in BPM').fill('240');
  await page.getByLabel('Close metronome settings').click();
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '0');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await page.getByRole('button', { name: /Start performance/ }).click();
  await page.evaluate(async () => {
    await new Promise((resolve) => setTimeout(resolve, 165));
    for (let i = 0; i < 32; i++) {
      window.dispatchEvent(new KeyboardEvent('keydown', { key: 'j', bubbles: true }));
      await new Promise((resolve) => setTimeout(resolve, 125));
    }
  });
  const resultDialog = page.getByRole('dialog', { name: 'Session Complete' });
  // The eight-bar transport was still advancing at the old deadline when
  // the full browser suite ran with five workers.
  await expect(resultDialog).toBeVisible({ timeout: 30_000 });

  // Unobtrusive path context beside the untouched result cards: the path
  // name and the refreshed best stars and overall progress.
  const context = resultDialog.locator('.learning-path-result');
  await expect(context).toBeVisible();
  await expect(context).toContainText('Foundations → Advanced');
  await expect(context).toContainText(/Best result \d of 3 gold stars · \d+ of 30 steps complete/);
  // The added context stays accessible in place.
  await expect
    .poll(async () => {
      const results = await new AxeBuilder({ page }).include('.learning-path-result').withTags(wcagTags).analyze();
      return results.violations.map((violation) => violation.id);
    })
    .toEqual([]);
  await expect(resultDialog.locator('.score-summary-card')).toBeVisible();
  await expect(resultDialog.locator('.progress-chart')).toBeVisible();

  // Issue 181: the stars of this very performance decide progression. The
  // demo-scored run's exact tier depends on real input timing, so the test
  // asserts the correct behaviour for whichever tier it produced. The modal's
  // stars show the exercise's best-ever achievement (issue 279), so the
  // attempt's own tier is read from the session classification copy instead.
  const classification = ((await resultDialog.locator('.summary-classification').textContent()) ?? '').trim();
  const savedCount = () => page.evaluate(async () => (await (window as any).rudiment.loadSessions()).length);
  if (classification === 'Exercise complete!' || classification === 'Mastered!') {
    // Three stars: the prominent manual action and the visible countdown.
    const nextAction = context.getByRole('button', { name: /^Next exercise · / });
    await expect(nextAction).toBeVisible();
    const target = ((await nextAction.textContent()) ?? '').replace(/^Next exercise · /, '').trim();
    await expect(context.getByLabel('Pause automatic advancement')).toBeVisible();
    const cancel = context.getByLabel('Cancel automatic advancement');
    await expect(cancel).toBeVisible();
    // Cancelling the automatic advancement keeps the manual action: the
    // countdown disappears and the exercise never loads on its own.
    await cancel.click();
    await expect(context.locator('.learning-path-advance-countdown')).toHaveCount(0);
    // Manual selection dismisses the modal and loads the next exercise of
    // the same pathway without autoplay, with the completed run saved once.
    await nextAction.click();
    await expect(resultDialog).toBeHidden();
    await expect(page.locator('.exercise-heading')).toContainText(target);
    await expect(page.getByRole('button', { name: /Start practice/ })).toBeVisible();
    await expect.poll(savedCount).toBe(COMPLETED_FOUNDATIONS_STEPS.length + 1);
  } else {
    // Below three stars: no progression action and no automatic advancement;
    // the established retry controls remain and nothing advances on its own.
    await expect(context.getByRole('button')).toHaveCount(0);
    await expect(resultDialog.getByRole('button', { name: 'Perform again' })).toBeVisible();
    await expect(context.locator('.learning-path-advance-countdown')).toHaveCount(0);
    await expect.poll(savedCount, { timeout: 8_000 }).toBe(COMPLETED_FOUNDATIONS_STEPS.length + 1);
    await resultDialog.getByRole('button', { name: 'Back to score' }).click();
    await expect(resultDialog).toBeHidden();
    await expect(page.locator('.exercise-heading')).toContainText('Basic groove - quarters');
  }

  // Historical results opened from the statistics dialog keep the established
  // view: the path context belongs to a fresh, path-initiated run only.
  await page.getByRole('button', { name: 'Stats' }).click();
  const historyDialog = page.getByRole('dialog', { name: 'Performance history' });
  await historyDialog.locator('.stats-session').first().click();
  const historical = page.getByRole('dialog', { name: 'Session Complete' });
  await expect(historical).toBeVisible();
  await expect(historical.locator('.learning-path-result')).toHaveCount(0);
  await expect(historical.locator('.score-summary-card')).toBeVisible();
});

test('the recommendation advances only after a three-star best and lower scores keep the current step', async ({
  page,
}) => {
  // A 2-star best on the current step must not advance the recommendation...
  await seedCompletedSteps(page, COMPLETED_FOUNDATIONS_STEPS);
  await seedScoredSteps(page, [['f14_basic_groove_quarters', 80]]);
  await page.goto('/');
  await expect(page.locator('.score-note').first()).toBeVisible();
  await openFoundationsRoadmap(page);
  await expect(page.locator('.learning-path-step.recommended')).toContainText('Basic groove - quarters');

  // ...while recording a three-star historical best moves it to the next step.
  await page.evaluate(async () => {
    await (window as any).rudiment.saveSession({
      id: 'upgrade-best',
      endedAt: '2026-02-01T00:00:00Z',
      exerciseId: 'f14_basic_groove_quarters',
      exerciseTitle: 'Basic groove - quarters',
      exerciseHash: '',
      bpm: 60,
      inputMode: 'demo',
      scoringVersion: 'v5',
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
        scoring_version: 'v5',
        results: [],
      },
      observed: [],
      schemaVersion: 1,
      mode: 'performance',
    });
  });
  await page.reload();
  await expect(page.locator('.score-note').first()).toBeVisible();
  await openFoundationsRoadmap(page);
  await expect(page.locator('.learning-path-step.recommended')).toContainText('Basic groove - eighths');
});

// Issue 180: selecting a pathway enters a persistent active pathway context —
// the Pathway trigger stays highlighted while practising its exercises, the
// highlighted trigger reopens that pathway's roadmap directly, and the whole
// context survives ordinary navigation (a reload) through the settings store.
test('entering a pathway highlights the trigger, survives practice and reload, and reopens its roadmap', async ({
  page,
}) => {
  await seedCompletedSteps(page, COMPLETED_FOUNDATIONS_STEPS);
  await page.goto('/');
  await expect(page.locator('.score-note').first()).toBeVisible();

  // Before entering, the trigger is an ordinary, unhighlighted control.
  const trigger = page.locator('#learning-paths-trigger');
  await expect(trigger).not.toHaveClass(/pathway-active/);
  await expect(trigger).toHaveAttribute('aria-label', 'Learning Paths');

  // Selecting a pathway enters the active context and highlights the trigger.
  const modal = await openLearningPaths(page);
  await modal.getByRole('button', { name: 'Continue Foundations → Advanced' }).click();
  await expect(trigger).toHaveClass(/pathway-active/);
  await expect(trigger).toHaveAccessibleName('Learning paths · following Foundations → Advanced');
  await page.keyboard.press('Escape');
  await expect(modal).toBeHidden();
  await expect(trigger).toHaveClass(/pathway-active/);

  // Opening and practising an exercise from the pathway keeps the highlight,
  // and the exercise loads without autoplay as before.
  await trigger.click();
  const list = page.locator('#learning-path-step-list');
  await expect(list).toBeVisible();
  await page.getByRole('button', { name: /^Practise Basic groove - quarters$/ }).click();
  await expect(page.getByRole('dialog', { name: 'Learning paths' })).toBeHidden();
  await expect(page.locator('.exercise-heading')).toContainText('Basic groove - quarters');
  await expect(page.getByRole('button', { name: /Start practice/ })).toBeVisible();
  await expect(trigger).toHaveClass(/pathway-active/);

  // The active context survives ordinary navigation: a full reload restores
  // the highlighted trigger from the persisted settings.
  await expect
    .poll(async () => (await page.evaluate(() => (window as any).rudiment.loadSettings())).activePathway)
    .toBe('foundations');
  await page.reload();
  await expect(page.locator('.score-note').first()).toBeVisible();
  await expect(trigger).toHaveClass(/pathway-active/);

  // Selecting the highlighted trigger reopens the pathway roadmap directly —
  // current, completed and upcoming exercises with progress — not the overview.
  await trigger.click();
  await expect(page.getByRole('dialog', { name: 'Learning paths' })).toBeVisible();
  await expect(list).toBeVisible();
  await expect(page.locator('.learning-path-step.recommended')).toContainText('Basic groove - quarters');
  await expect(page.locator('.learning-path-progress').first()).toContainText('11 of 30 completed · 37% complete');
});

// Issue 180: the roadmap marks the exercise currently loaded in the workspace
// and offers an unambiguous Exit Pathway action; exiting clears the active
// context and returns to standalone practice while the saved pathway progress
// stays intact, and re-entering the pathway restores it. Issue 561: exiting
// keeps the Learning Paths modal open on the overview.
test('the roadmap shows the current exercise, and exiting clears the context but never the saved progress', async ({
  page,
}) => {
  await seedCompletedSteps(page, COMPLETED_FOUNDATIONS_STEPS);
  await page.goto('/');
  await expect(page.locator('.score-note').first()).toBeVisible();

  const { modal } = await openFoundationsRoadmap(page);
  await page.getByRole('button', { name: /^Practise Basic groove - quarters$/ }).click();
  await expect(page.getByRole('dialog', { name: 'Learning paths' })).toBeHidden();

  // Reopening the active pathway's roadmap marks the loaded exercise as the
  // current one alongside the recommendation and overall progress.
  await page.locator('#learning-paths-trigger').click();
  await expect(modal).toBeVisible();
  const current = page.locator('.learning-path-step.current');
  await expect(current).toContainText('Basic groove - quarters');
  await expect(current).toContainText('Current');
  await expect(page.locator('.learning-path-step.recommended')).toContainText('Basic groove - quarters');

  // The unambiguous exit action sits beside the back control.
  const exit = modal.getByRole('button', { name: 'Exit Pathway · Foundations → Advanced' });
  await expect(exit).toBeVisible();
  // The added exit action stays accessible in place. (The broader roadmap
  // carries pre-existing contrast/label findings on the dimmed completed
  // steps and the back control, out of scope for this issue.)
  await expect
    .poll(async () => {
      const results = await new AxeBuilder({ page }).include('.learning-path-exit').withTags(wcagTags).analyze();
      return results.violations.map((violation) => violation.id);
    })
    .toEqual([]);

  // Exiting returns to the overview inside the still-open modal, clears the
  // active context and leaves the loaded exercise as standalone practice with
  // no autoplay or new pathway started.
  await exit.click();
  await expect(modal).toBeVisible();
  await expect(page.locator('.learning-path-overview')).toBeVisible();
  await expect(page.locator('#learning-path-step-list')).toHaveCount(0);
  await expect(page.locator('#learning-paths-close')).toBeFocused();
  const trigger = page.locator('#learning-paths-trigger');
  await expect(trigger).toHaveClass(/stats-trigger/);
  await expect(trigger).not.toHaveClass(/pathway-active/);
  await expect(trigger).toHaveAttribute('aria-label', 'Learning Paths');
  await expect(page.locator('.exercise-heading')).toContainText('Basic groove - quarters');
  await expect(page.getByRole('button', { name: /Start practice/ })).toBeVisible();

  // Exiting deletes nothing: the saved history and pathway progress remain,
  // and re-entering the pathway from the open overview restores the same
  // state, exit action included.
  await expect
    .poll(async () => page.evaluate(async () => (await (window as any).rudiment.loadSessions()).length))
    .toBe(COMPLETED_FOUNDATIONS_STEPS.length);
  await expect(modal.getByText('11 of 30 completed · 37% complete')).toBeVisible();
  await modal.getByRole('button', { name: 'Continue Foundations → Advanced' }).click();
  await expect(page.locator('.learning-path-step.recommended')).toContainText('Basic groove - quarters');
  await expect(modal.getByRole('button', { name: 'Exit Pathway · Foundations → Advanced' })).toBeVisible();
  await expect(trigger).toHaveClass(/pathway-active/);
});

// Issue 561: Exit Pathway is a navigation action inside the Learning Paths
// modal. It ends the active pathway but keeps the modal open on the overview,
// so the learner can immediately browse or choose another pathway without
// reopening the dialog. Close still dismisses it.
test('exiting a pathway keeps the learning paths modal open on the overview', async ({ page }) => {
  await seedCompletedSteps(page, COMPLETED_FOUNDATIONS_STEPS);
  await page.goto('/');
  await expect(page.locator('.score-note').first()).toBeVisible();

  const trigger = page.locator('#learning-paths-trigger');
  const modal = await openLearningPaths(page);
  await modal.getByRole('button', { name: 'Continue Foundations → Advanced' }).click();
  await expect(trigger).toHaveClass(/pathway-active/);
  await expect(page.locator('#learning-path-step-list')).toBeVisible();

  const loadedHeading = await page.locator('.exercise-heading').innerText();

  await modal.getByRole('button', { name: 'Exit Pathway · Foundations → Advanced' }).click();

  // The modal stays open on the overview and the active context is cleared.
  await expect(modal).toBeVisible();
  await expect(page.locator('.learning-path-overview')).toBeVisible();
  await expect(page.locator('#learning-path-step-list')).toHaveCount(0);
  await expect(trigger).not.toHaveClass(/pathway-active/);
  await expect(trigger).toHaveAttribute('aria-pressed', 'false');
  await expect(page.locator('#learning-paths-close')).toBeFocused();
  // No new pathway or exercise starts automatically.
  await expect(page.locator('.exercise-heading')).toHaveText(loadedHeading);
  await expect(page.getByRole('button', { name: /Start practice/ })).toBeVisible();

  // Another pathway can be selected without reopening the modal.
  await modal.getByRole('button', { name: 'Continue Syncopation' }).click();
  await expect(page.locator('#learning-path-step-list')).toBeVisible();
  await expect(modal.getByRole('heading', { name: 'Syncopation' })).toBeVisible();
  await expect(trigger).toHaveClass(/pathway-active/);

  // The ordinary Close action still dismisses the modal.
  await page.locator('#learning-paths-close').click();
  await expect(modal).toBeHidden();
});

// Issue 192: each roadmap step must paint its actual persisted best star
// rating (0–3) with the same filled-star convention as the result view, and
// the completion label must stay consistent with the painted stars. The
// assertion reads the *computed* fill, not the attribute, so a stylesheet
// override of the per-icon `fill` (the regression that hid every earned star)
// fails the test. Progress comes from the same saved history as the library,
// including ratings earned outside pathway mode.
async function starFills(page: import('@playwright/test').Page, stepId: string) {
  return page.evaluate((id) => {
    const step = document.getElementById(id);
    if (!step) return null;
    return Array.from(step.querySelectorAll('.learning-path-stars svg'), (svg) => getComputedStyle(svg).fill);
  }, stepId);
}

async function expectStarRating(page: import('@playwright/test').Page, position: number, filled: number) {
  const fills = await starFills(page, `learning-path-step-${position}`);
  expect(fills).not.toBeNull();
  expect(fills).toHaveLength(3);
  // Filled stars resolve `currentColor` to the gold star colour; unfilled
  // stars stay transparent (`none`).
  for (const [index, fill] of (fills as string[]).entries()) {
    expect(fill === 'none', `star ${index + 1} of step ${position}`).toBe(index >= filled);
  }
}

test('issue 912: legacy history without a mode field still shows completion and stars on the roadmap', async ({
  page,
}) => {
  // History recorded before the mode field existed carries schemaVersion 1 and
  // no mode. Singles - quarters was completed at 99, but the learning path
  // dropped its completion and star rating. No replay should be needed.
  await page.addInitScript(() => {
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
        id: 'legacy-singles-quarters',
        endedAt: '2026-01-01T00:00:01Z',
        exerciseId: 'f01_singles_quarters',
        exerciseTitle: 'Singles - quarters',
        exerciseHash: '',
        bpm: 60,
        inputMode: 'demo',
        scoringVersion: 'v5',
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
          scoring_version: 'v5',
          results: [],
        },
        observed: [],
        schemaVersion: 1,
      });
      transaction.oncomplete = () => db.close();
    };
  });
  await page.goto('/');
  await expect(page.locator('.score-note').first()).toBeVisible();
  await openFoundationsRoadmap(page);

  const step = page.locator('#learning-path-step-0');
  await expect(step).toContainText('Singles - quarters');
  await expect(step).toContainText('Completed');
  await expect(step).toHaveAttribute('aria-label', /completed, best result 3 of 3 gold stars/);
  await expectStarRating(page, 0, 3);
  // The retained history record is untouched by rendering it.
  const stored = await page.evaluate(
    () =>
      new Promise<Record<string, unknown> | undefined>((resolve, reject) => {
        const request = indexedDB.open('rudiment');
        request.onerror = () => reject(request.error);
        request.onsuccess = () => {
          const db = request.result;
          const transaction = db
            .transaction('sessions', 'readonly')
            .objectStore('sessions')
            .get('legacy-singles-quarters');
          transaction.onerror = () => reject(transaction.error);
          transaction.onsuccess = () => {
            db.close();
            resolve(transaction.result);
          };
        };
      }),
  );
  expect(stored).toMatchObject({ id: 'legacy-singles-quarters', schemaVersion: 1, summary: { score: 99 } });
});

test('roadmap steps display their earned star rating consistently with the completion label', async ({ page }) => {
  // Explicit best scores stage every star tier on the first Foundations steps:
  // 99 → 3 gold stars (complete), 80 → 2, 55 → 1, 10 → 0 attempted, and the
  // fifth step is never attempted.
  await seedScoredSteps(page, [
    ['f01_singles_quarters', 99],
    ['f02_singles_eighths', 80],
    ['f04_singles_sixteenths', 55],
    ['f05_doubles_eighths', 10],
  ]);
  await page.goto('/');
  await expect(page.locator('.score-note').first()).toBeVisible();
  await openFoundationsRoadmap(page);

  // One, two and three earned stars paint the corresponding number of filled
  // stars; attempted-but-unearned and unattempted steps stay fully unfilled.
  await expectStarRating(page, 0, 3);
  await expectStarRating(page, 1, 2);
  await expectStarRating(page, 2, 1);
  await expectStarRating(page, 3, 0);
  await expectStarRating(page, 4, 0);

  // The painted ratings agree with the completion labels: the three-star best
  // is Completed while the 1- and 2-star bests are In progress, and every
  // label names the same best result as the stars.
  const step0 = page.locator('#learning-path-step-0');
  await expect(step0).toContainText('Completed');
  await expect(step0).toHaveAttribute('aria-label', /completed, best result 3 of 3 gold stars/);
  const step1 = page.locator('#learning-path-step-1');
  await expect(step1).toContainText('In progress');
  await expect(step1).toHaveAttribute('aria-label', /in progress, best result 2 of 3 gold stars/);
  const step2 = page.locator('#learning-path-step-2');
  await expect(step2).toContainText('In progress');
  await expect(step2).toHaveAttribute('aria-label', /in progress, best result 1 of 3 gold stars/);
  const step4 = page.locator('#learning-path-step-4');
  await expect(step4).toContainText('Not attempted');
  await expect(step4).toHaveAttribute('aria-label', /not attempted/);

  // An improved rating recorded outside pathway mode updates the roadmap
  // stars and label, and the improvement persists across a reload.
  await page.evaluate(async () => {
    await (window as any).rudiment.saveSession({
      id: 'improved-best',
      endedAt: '2026-02-01T00:00:00Z',
      exerciseId: 'f04_singles_sixteenths',
      exerciseTitle: 'Singles - sixteenths',
      exerciseHash: '',
      bpm: 60,
      inputMode: 'demo',
      scoringVersion: 'v5',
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
        scoring_version: 'v5',
        results: [],
      },
      observed: [],
      schemaVersion: 1,
      mode: 'performance',
    });
  });
  await page.reload();
  await expect(page.locator('.score-note').first()).toBeVisible();
  await openFoundationsRoadmap(page);
  await expectStarRating(page, 2, 3);
  await expect(page.locator('#learning-path-step-2')).toContainText('Completed');
  await expect(page.locator('#learning-path-step-2')).toHaveAttribute(
    'aria-label',
    /completed, best result 3 of 3 gold stars/,
  );
});

// Issue 180: the active pathway context must also work on mobile and iPad:
// the highlighted trigger, the roadmap header (back beside the unambiguous
// exit action) and the step badges all fit their narrow modal without
// horizontal overflow, and exiting returns to the standalone workspace.
test('the active pathway context fits and works on narrow mobile and iPad viewports', async ({ page }) => {
  for (const [width, height] of [
    [390, 844],
    [768, 1024],
  ] as const) {
    await page.setViewportSize({ width, height });
    await page.goto('/');
    await expect(page.locator('.score-note').first()).toBeVisible();

    // Entering a pathway highlights the trigger on the narrow viewport too.
    const trigger = page.locator('#learning-paths-trigger');
    await expect(trigger).not.toHaveClass(/pathway-active/);
    const modal = await openLearningPaths(page);
    await modal.getByRole('button', { name: 'Continue Foundations → Advanced' }).click();
    await expect(trigger).toHaveClass(/pathway-active/);

    // Loading the first step marks it as current; the roadmap header wraps the
    // back control beside the exit action and the badges stay inside the modal.
    await page.getByRole('button', { name: /^Practise Singles - quarters$/ }).click();
    await expect(page.locator('.exercise-heading')).toContainText('Singles - quarters');
    await expect(trigger).toHaveClass(/pathway-active/);
    await trigger.click();
    await expect(page.getByRole('dialog', { name: 'Learning paths' })).toBeVisible();
    await expect(page.locator('.learning-path-step.current')).toContainText('Singles - quarters');
    const exit = modal.getByRole('button', { name: 'Exit Pathway · Foundations → Advanced' });
    await expect(exit).toBeVisible();
    await expect
      .poll(async () =>
        page.evaluate(() => {
          const dialog = document.querySelector('#learning-paths-dialog');
          return {
            documentOverflow: document.documentElement.scrollWidth > window.innerWidth,
            modalOverflow: dialog ? dialog.scrollWidth > dialog.clientWidth : true,
          };
        }),
      )
      .toEqual({ documentOverflow: false, modalOverflow: false });

    // Exiting still clears the context on the narrow viewport, returning to
    // the overview in the open modal and leaving the loaded exercise as
    // standalone practice. Wait for the debounced settings save to commit
    // before the next viewport reloads the persisted state.
    await exit.click();
    await expect(page.getByRole('dialog', { name: 'Learning paths' })).toBeVisible();
    await expect(page.locator('.learning-path-overview')).toBeVisible();
    await expect(trigger).not.toHaveClass(/pathway-active/);
    await expect(page.locator('.exercise-heading')).toContainText('Singles - quarters');
    await expect
      .poll(async () => (await page.evaluate(() => (window as any).rudiment.loadSettings())).activePathway)
      .toBeFalsy();
  }
});

// Issue 196: entering a pathway (or advancing within one) must start from a
// standard, full-sheet, single-pass attempt with every bar selected and
// exactly one loop. Merely opening the picker — or entering a roadmap without
// loading an exercise — never resets the current practice settings or
// activates pathway mode.
test('entering a pathway resets partial bar selection and looping to a full-sheet single pass', async ({ page }) => {
  await seedCompletedSteps(page, COMPLETED_FOUNDATIONS_STEPS);
  await page.goto('/');
  await expect(page.locator('.score-note').first()).toBeVisible();

  // Stage stale practice state from an earlier session: a partial bar range
  // and continuous looping.
  await page.getByLabel('Select bars').click();
  await page.getByLabel('Bar 2', { exact: true }).check();
  await page.getByLabel('Close bar selection').click();
  await page.locator('#loop-control-trigger').click();
  await page.locator('#loop-selection-popover').getByRole('button', { name: '∞ LOOPS' }).click();
  await expect(page.locator('#loop-control-trigger')).toHaveText('1/∞ LOOPS');

  // Opening the picker and entering the roadmap keeps every setting: the
  // reset belongs to loading a pathway exercise, not to browsing.
  const modal = await openLearningPaths(page);
  await modal.getByRole('button', { name: 'Continue Foundations → Advanced' }).click();
  await expect(page.locator('#learning-path-step-list')).toBeVisible();
  await expect(page.locator('#loop-control-trigger')).toHaveText('1/∞ LOOPS');

  // Loading the pathway step initialises the standard attempt: all bars
  // selected and exactly one loop — in the controls and the underlying
  // practice state.
  await page.getByRole('button', { name: /^Practise Basic groove - quarters$/ }).click();
  await expect(page.getByRole('dialog', { name: 'Learning paths' })).toBeHidden();
  await expect(page.locator('.exercise-heading')).toContainText('Basic groove - quarters');
  await expect(page.locator('#loop-control-trigger')).toHaveText('1/1 LOOPS');
  // Full sheet plus a single pass is the "Start performance" configuration.
  await expect(page.getByRole('button', { name: /Start performance/ })).toBeVisible();
  await page.getByLabel('Select bars').click();
  await expect(page.locator('#bar-selection-popover')).toContainText('All bars · Performance when played once');
  await expect(page.getByLabel('Bar 2', { exact: true })).not.toBeChecked();
  await expect
    .poll(async () => {
      const settings = await page.evaluate(() => (window as any).rudiment.loadSettings());
      return { loops: settings.loops, bars: settings.selectedBars ?? [] };
    })
    .toEqual({ loops: 1, bars: [] });
});

// Issue 196: the same initialisation applies when the pathway advances to the
// next exercise — a stale bar range and loop count changed during the previous
// step's practice must not carry over. Roadmap step loads and the result
// dialog's next action both advance through the same pathway load mechanism.
test('pathway advancement initialises the next exercise as a full-sheet single pass', async ({ page }) => {
  await seedCompletedSteps(page, COMPLETED_FOUNDATIONS_STEPS);
  await page.goto('/');
  await expect(page.locator('.score-note').first()).toBeVisible();

  const modal = await openLearningPaths(page);
  await modal.getByRole('button', { name: 'Continue Foundations → Advanced' }).click();
  await page.getByRole('button', { name: /^Practise Basic groove - quarters$/ }).click();
  await expect(page.getByRole('dialog', { name: 'Learning paths' })).toBeHidden();
  await expect(page.locator('.exercise-heading')).toContainText('Basic groove - quarters');

  // During pathway practice the learner selects a partial range and repeats.
  await page.getByLabel('Select bars').click();
  await page.getByLabel('Bar 2', { exact: true }).check();
  await page.getByLabel('Close bar selection').click();
  await page.locator('#loop-control-trigger').click();
  await page.locator('#loop-selection-popover').getByRole('button', { name: '2 LOOPS' }).click();
  await expect(page.locator('#loop-control-trigger')).toHaveText('1/2 LOOPS');

  // Advancing to the next step of the followed pathway must start it from the
  // standard attempt again: every bar selected and exactly one loop.
  await page.locator('#learning-paths-trigger').click();
  await expect(page.getByRole('dialog', { name: 'Learning paths' })).toBeVisible();
  await page.locator('.learning-path-step', { hasText: 'Basic groove - eighths' }).click();
  await expect(page.getByRole('dialog', { name: 'Learning paths' })).toBeHidden();
  await expect(page.locator('.exercise-heading')).toContainText('Basic groove - eighths');
  await expect(page.locator('#loop-control-trigger')).toHaveText('1/1 LOOPS');
  await page.getByLabel('Select bars').click();
  await expect(page.locator('#bar-selection-popover')).toContainText('All bars · Performance when played once');
  await expect(page.getByLabel('Bar 2', { exact: true })).not.toBeChecked();
});

// Issue 196: the turquoise/green active treatment must survive the score-theme
// overrides that style the workspace action group, and the trigger must report
// its active state accessibly while a pathway is followed — including between
// exercises — returning to the inactive treatment on exit.
test('the pathway trigger keeps its turquoise active treatment and reports it via aria-pressed', async ({ page }) => {
  await seedCompletedSteps(page, COMPLETED_FOUNDATIONS_STEPS);
  await page.goto('/');
  await expect(page.locator('.score-note').first()).toBeVisible();

  const trigger = page.locator('#learning-paths-trigger');
  await expect(trigger).toHaveAttribute('aria-pressed', 'false');
  // The dark notation theme is the default; the inactive treatment comes from
  // the score-actions group tokens.
  const inactiveColors = await trigger.evaluate((element) => {
    const style = getComputedStyle(element);
    return { border: style.borderColor, background: style.backgroundColor };
  });
  expect(inactiveColors).toEqual({ border: 'rgb(43, 51, 47)', background: 'rgb(26, 33, 30)' });

  const modal = await openLearningPaths(page);
  await modal.getByRole('button', { name: 'Continue Foundations → Advanced' }).click();
  await expect(trigger).toHaveAttribute('aria-pressed', 'true');
  await expect(trigger).toHaveClass(/pathway-active/);
  // The shared turquoise pathway treatment survives the score-theme overrides.
  await expect
    .poll(async () =>
      trigger.evaluate((element) => {
        const style = getComputedStyle(element);
        return { border: style.borderColor, background: style.backgroundColor };
      }),
    )
    .toEqual({ border: 'rgb(114, 209, 189)', background: 'rgb(23, 48, 36)' });

  // The active treatment persists between exercises.
  await page.getByRole('button', { name: /^Practise Basic groove - quarters$/ }).click();
  await expect(page.getByRole('dialog', { name: 'Learning paths' })).toBeHidden();
  await expect(trigger).toHaveAttribute('aria-pressed', 'true');
  await expect(trigger).toHaveClass(/pathway-active/);

  // Exiting returns the trigger to its normal inactive appearance while the
  // modal stays open on the overview (issue 561).
  await trigger.click();
  await modal.getByRole('button', { name: 'Exit Pathway · Foundations → Advanced' }).click();
  await expect(page.getByRole('dialog', { name: 'Learning paths' })).toBeVisible();
  await expect(page.locator('.learning-path-overview')).toBeVisible();
  await expect(trigger).toHaveAttribute('aria-pressed', 'false');
  await expect(trigger).not.toHaveClass(/pathway-active/);
  await expect
    .poll(async () =>
      trigger.evaluate((element) => {
        const style = getComputedStyle(element);
        return { border: style.borderColor, background: style.backgroundColor };
      }),
    )
    .toEqual({ border: 'rgb(43, 51, 47)', background: 'rgb(26, 33, 30)' });
});
