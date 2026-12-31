import AxeBuilder from '@axe-core/playwright';
import { test, expect, setCountIn } from './fixtures';
import type { Page } from '@playwright/test';

// Issue 284: a qualifying three-star result in an active Learning Path gives
// prominent, adaptive-style transition feedback that names the actual next
// exercise, survives the results modal closing while the advancement loads,
// and never claims an advancement that was cancelled, paused, or never
// qualified. The pathway advancement, timing and scoring semantics themselves
// are issue 181's and stay untouched.
//
// Results are made deterministic with the same simulated Web MIDI harness the
// adaptive continuity specs use: hits are dispatched with the exact scheduled
// performance time of every written reference note (exposed through the
// `referenceSchedule` diagnostics while "On written notes" reference timing is
// selected), so the fresh performance scores a clean 3-star mastery.

const wcagTags = ['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa', 'wcag22aa'];

// Seeds scored sessions (3 gold stars each) for the given Foundations steps
// before the app opens the database, so the recommendation starts at the
// first step after the seeded prefix.
async function seedCompletedSteps(page: Page, exerciseIds: string[]) {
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

async function openLearningPaths(page: Page) {
  const trigger = page.locator('#learning-paths-trigger');
  await trigger.click();
  const modal = page.getByRole('dialog', { name: 'Learning paths' });
  await expect(modal).toBeVisible();
  return modal;
}

// Loads the recommended Foundations step through the roadmap so the run is
// path-initiated (issue 167's learning_path_origin), without starting it.
async function loadRecommendedStep(page: Page, stepTitle: string) {
  const modal = await openLearningPaths(page);
  await modal.getByRole('button', { name: 'Continue Foundations → Advanced' }).click();
  await page.getByRole('button', { name: new RegExp(`^Practise ${stepTitle}$`) }).click();
  await expect(page.getByRole('dialog', { name: 'Learning paths' })).toBeHidden();
  await expect(page.locator('.exercise-heading')).toContainText(stepTitle);
}

// Fast, silent-free configuration: 240 BPM and no count-in, so a full piece
// plays in seconds and the first scheduled note is immediately scoreable.
async function configureFastRun(page: Page) {
  await page.locator('#visual-metronome').click();
  await page.locator('#metronome-popover').getByLabel('Tempo in BPM').fill('240');
  await page.getByLabel('Close metronome settings').click();
  await page.getByRole('button', { name: 'Open settings' }).click();
  const settings = page.locator('#settings-dialog');
  await setCountIn(page, '0');
  // The written reference notes feed the hit harness below.
  await settings.getByLabel('Reference drum timing').selectOption('notes');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
}

const sessionCount = (page: Page) => page.evaluate(async () => (await (window as any).rudiment.loadSessions()).length);

// Simulated Web MIDI input that plays every written note of the loaded
// exercise: the frame loop dispatches each reference note exactly when its
// scheduled performance time comes due, using that scheduled time as the
// MIDI event timestamp, so the scoring error is ~0 and the fresh result is a
// deterministic 3-star mastery (the same mechanism the adaptive continuity
// specs rely on). Set `window.__hitsEnabled = false` to run the same flow
// with no input at all (a clean 0-star attempt).
async function installScoredHitHarness(page: Page, hitsEnabled: boolean) {
  await page.addInitScript((enabled: boolean) => {
    const input = {
      id: 'announcement-harness-kit',
      name: 'Announcement Harness Kit',
      manufacturer: 'Rudiment',
      type: 'input',
      state: 'connected',
      connection: 'open',
      onmidimessage: null as ((event: { data: Uint8Array; timeStamp: number }) => void) | null,
      onstatechange: null,
      open: async () => input,
      close: async () => input,
      addEventListener: () => {},
      removeEventListener: () => {},
      // The driver below passes each scheduled onset; the wall clock is not a
      // strike time.
      dispatch: (data: number[], timestamp: number) =>
        input.onmidimessage?.({ data: new Uint8Array(data), timeStamp: timestamp }),
    };
    const access = {
      inputs: new Map([[input.id, input]]),
      outputs: new Map(),
      sysexEnabled: false,
      onstatechange: null,
      addEventListener: () => {},
      removeEventListener: () => {},
    };
    Object.defineProperty(navigator, 'requestMIDIAccess', {
      configurable: true,
      value: async () => access,
    });
    Object.defineProperty(navigator, 'permissions', {
      configurable: true,
      value: { query: async () => ({ state: 'granted', onchange: null }) },
    });
    // Instrument identities are classified from the GM note, so the dispatch
    // map only needs one representative note per classified instrument.
    const NOTES: Record<string, number> = {
      snare: 38,
      kick: 36,
      closed_hat: 42,
      open_hat: 46,
      ride: 51,
      crash: 49,
      tom1: 50,
      tom2: 47,
      tom3: 43,
    };
    Object.assign(window, { __continuityInput: input, __hitsEnabled: enabled });
    const dispatched = new Set<string>();
    const step = () => {
      const runtime = window as unknown as {
        __hitsEnabled: boolean;
        rudiment?: {
          audioDiagnostics(): {
            referenceSchedule: Array<{
              performanceTime: number;
              beat: number;
              instrument: string;
            }>;
          };
        };
        __continuityInput?: { dispatch: (data: number[], timestamp?: number) => void };
      };
      if (runtime.__hitsEnabled && runtime.rudiment?.audioDiagnostics && runtime.__continuityInput) {
        // The reference log contains already scheduled audio events. A
        // bounded lead gives busy frames room to dispatch the final hits,
        // while avoiding a burst of the whole long exercise into scoring.
        const dispatchHorizon = performance.now() + 150;
        const due = runtime.rudiment
          .audioDiagnostics()
          .referenceSchedule.filter(
            (entry) => Number.isFinite(entry.performanceTime) && entry.performanceTime <= dispatchHorizon,
          )
          .sort((a, b) => a.performanceTime - b.performanceTime);
        for (const entry of due) {
          const key = `${entry.performanceTime.toFixed(1)}|${entry.instrument}|${entry.beat}`;
          if (dispatched.has(key)) continue;
          dispatched.add(key);
          const note = NOTES[entry.instrument];
          if (note === undefined) continue;
          runtime.__continuityInput.dispatch([0x99, note, 100], entry.performanceTime);
        }
      }
      requestAnimationFrame(step);
    };
    requestAnimationFrame(step);
  }, hitsEnabled);
}

// Shared happy path: reach the results dialog of a deterministic 3-star
// path-initiated performance of the recommended step, with the harness
// already having played it. Returns the useful handles.
async function reachThreeStarResult(page: Page, completionTimeoutMs = 30_000, saved = true) {
  const savedBefore = await sessionCount(page);
  await page.getByRole('button', { name: /Start performance/ }).click();
  const resultDialog = page.getByRole('dialog', { name: 'Session Complete' });
  await expect(resultDialog).toBeVisible({ timeout: completionTimeoutMs });
  // The harness input is exact, so the fresh run is a clean mastery. The
  // stars widget labels a mastery differently from an ordinary three-star,
  // and issue 279 prefixed the label with the best-achievement context.
  await expect(resultDialog.locator(saved ? '.summary-stars' : '.summary-run-stars')).toHaveAttribute(
    'aria-label',
    saved
      ? /^Best achievement: (mastery, three white stars|3 of 3 gold stars)$/
      : /^This run: (mastery, three white stars|3 of 3 gold stars)$/,
    { timeout: 10000 },
  );
  const context = resultDialog.locator('.learning-path-result');
  const announcement = resultDialog.locator('.learning-path-announcement');
  return { savedBefore, resultDialog, context, announcement };
}

test('a qualifying three-star result announces success and the actual next exercise, then auto-advances exactly once', async ({
  page,
}) => {
  test.setTimeout(90_000);
  await seedCompletedSteps(page, [
    'f01_singles_quarters',
    'f02_singles_eighths',
    'f04_singles_sixteenths',
    'f05_doubles_eighths',
    'f06_doubles_sixteenths',
    'w09_singles_to_doubles',
    'single-paradiddle',
    'w01_eight_on_a_hand',
    'f07_singles_kick_quarters',
    'f08_singles_kick_eighths',
    'f11_accent_displacement_eighths',
  ]);
  await installScoredHitHarness(page, true);
  await page.goto('/');
  await expect(page.locator('.score-note').first()).toBeVisible();
  await loadRecommendedStep(page, 'Basic groove - quarters');
  await configureFastRun(page);

  const { savedBefore, resultDialog, context, announcement } = await reachThreeStarResult(page);
  // Prominent success feedback, consistent with the adaptive transitions and
  // naming the actually selected target.
  await expect(announcement).toBeVisible();
  await expect(announcement.locator('.learning-path-announcement-heading')).toHaveText(
    'Congratulations — three stars!',
  );
  await expect(announcement.locator('.learning-path-announcement-detail')).toHaveText(
    'Moving on to Basic groove - eighths.',
  );
  // The announcement stays accessible in place and does not break the modal.
  await expect
    .poll(async () => {
      const results = await new AxeBuilder({ page }).include('.learning-path-result').withTags(wcagTags).analyze();
      return results.violations.map((violation) => violation.id);
    })
    .toEqual([]);
  await expect(resultDialog.locator('.score-summary-card')).toBeVisible();

  // The existing automatic advancement still runs, exactly once, and the
  // announcement outlives the modal through the transition.
  await expect(resultDialog.locator('.learning-path-advance-countdown')).toBeVisible();
  await expect(resultDialog).toBeHidden({ timeout: 15000 });
  await expect(page.locator('.exercise-heading')).toContainText('Basic groove - eighths');
  const splash = page.locator('.learning-path-splash');
  await expect(splash).toContainText('Moving on to Basic groove - eighths.');
  await expect(splash).toHaveCount(0, { timeout: 12000 });

  // Exactly one advancement: the workspace is idle (no autoplay), exactly
  // one fresh session was saved by the performance, and the message is gone.
  await expect(page.getByRole('button', { name: /Start practice/ })).toBeVisible();
  await expect.poll(() => sessionCount(page)).toBe(savedBefore + 1);
  await expect(page.locator('.learning-path-splash')).toHaveCount(0);
});

test('a rejected pathway performance never announces or auto-advances', async ({ page }) => {
  test.setTimeout(90_000);
  await seedCompletedSteps(page, [
    'f01_singles_quarters',
    'f02_singles_eighths',
    'f04_singles_sixteenths',
    'f05_doubles_eighths',
    'f06_doubles_sixteenths',
    'w09_singles_to_doubles',
    'single-paradiddle',
    'w01_eight_on_a_hand',
    'f07_singles_kick_quarters',
    'f08_singles_kick_eighths',
    'f11_accent_displacement_eighths',
  ]);
  await page.addInitScript(() => {
    const put = IDBObjectStore.prototype.put;
    IDBObjectStore.prototype.put = function (value: { id?: string }, key?: IDBValidKey) {
      if (this.name === 'sessions' && !value.id?.startsWith('seed-')) {
        throw new DOMException('simulated quota', 'QuotaExceededError');
      }
      return put.call(this, value, key);
    };
  });
  await installScoredHitHarness(page, true);
  await page.goto('/');
  await expect(page.locator('.score-note').first()).toBeVisible();
  await loadRecommendedStep(page, 'Basic groove - quarters');
  await configureFastRun(page);
  const { resultDialog, announcement } = await reachThreeStarResult(page, 30_000, false);
  await expect(resultDialog.getByRole('alert')).toContainText(/not saved/);
  await expect(announcement).toHaveCount(0);
  await expect(resultDialog.locator('.learning-path-advance-countdown')).toHaveCount(0);
  await page.waitForTimeout(6_000);
  await expect(resultDialog).toBeVisible();
  await expect(page.locator('.exercise-heading')).toContainText('Basic groove - quarters');
});

test('pausing and cancelling clear the advancement announcement and nothing advances on its own', async ({ page }) => {
  test.setTimeout(90_000);
  await seedCompletedSteps(page, [
    'f01_singles_quarters',
    'f02_singles_eighths',
    'f04_singles_sixteenths',
    'f05_doubles_eighths',
    'f06_doubles_sixteenths',
    'w09_singles_to_doubles',
    'single-paradiddle',
    'w01_eight_on_a_hand',
    'f07_singles_kick_quarters',
    'f08_singles_kick_eighths',
    'f11_accent_displacement_eighths',
  ]);
  await installScoredHitHarness(page, true);
  await page.goto('/');
  await expect(page.locator('.score-note').first()).toBeVisible();
  await loadRecommendedStep(page, 'Basic groove - quarters');
  await configureFastRun(page);

  const { resultDialog, context, announcement } = await reachThreeStarResult(page);

  // Paused: the countdown freezes but the announcement must not claim the
  // learner is advancing.
  await context.getByLabel('Pause automatic advancement').click();
  await expect(announcement).toHaveCount(0);
  await expect(context.locator('.learning-path-advance-countdown')).toBeVisible();

  // Resumed: the advancing claim is stated again.
  await context.getByLabel('Resume automatic advancement').click();
  await expect(announcement).toBeVisible();
  await expect(announcement).toContainText('Moving on to Basic groove - eighths.');

  // Cancelled: no announcement, no countdown, no advancement.
  await context.getByLabel('Cancel automatic advancement').click();
  await expect(announcement).toHaveCount(0);
  await expect(context.locator('.learning-path-advance-countdown')).toHaveCount(0);
  await expect(context.getByRole('button', { name: /^Next exercise · / })).toBeVisible();
  await page.waitForTimeout(7000);
  await expect(page.locator('.learning-path-splash')).toHaveCount(0);
  await expect(page.locator('.exercise-heading')).toContainText('Basic groove - quarters');
});

test('manual Next exercise gives immediate transition feedback without delaying the action', async ({ page }) => {
  test.setTimeout(90_000);
  await seedCompletedSteps(page, [
    'f01_singles_quarters',
    'f02_singles_eighths',
    'f04_singles_sixteenths',
    'f05_doubles_eighths',
    'f06_doubles_sixteenths',
    'w09_singles_to_doubles',
    'single-paradiddle',
    'w01_eight_on_a_hand',
    'f07_singles_kick_quarters',
    'f08_singles_kick_eighths',
    'f11_accent_displacement_eighths',
  ]);
  await installScoredHitHarness(page, true);
  await page.goto('/');
  await expect(page.locator('.score-note').first()).toBeVisible();
  await loadRecommendedStep(page, 'Basic groove - quarters');
  await configureFastRun(page);

  const { savedBefore, resultDialog, context } = await reachThreeStarResult(page);

  // The manual action fires immediately, while the countdown is still armed:
  // the modal closes at once and the announcement keeps the transition
  // visible while the next exercise loads.
  await context.getByRole('button', { name: 'Next exercise · Basic groove - eighths' }).click();
  await expect(resultDialog).toBeHidden({ timeout: 5000 });
  await expect(page.locator('.exercise-heading')).toContainText('Basic groove - eighths');
  await expect(page.locator('.learning-path-splash')).toContainText('Moving on to Basic groove - eighths.');
  // Exactly one advancement even though the countdown was armed at the same
  // moment: waiting past its whole deadline changes nothing further.
  await page.waitForTimeout(8000);
  await expect(page.locator('.exercise-heading')).toContainText('Basic groove - eighths');
  await expect(page.locator('.learning-path-splash')).toHaveCount(0);
  await expect(page.getByRole('button', { name: /Start practice/ })).toBeVisible();
  await expect.poll(() => sessionCount(page)).toBe(savedBefore + 1);
});

test('a manual Next just before the countdown expires advances exactly once without skipping or repeating a step', async ({
  page,
}) => {
  test.setTimeout(120_000);
  await seedCompletedSteps(page, [
    'f01_singles_quarters',
    'f02_singles_eighths',
    'f04_singles_sixteenths',
    'f05_doubles_eighths',
    'f06_doubles_sixteenths',
    'w09_singles_to_doubles',
    'single-paradiddle',
    'w01_eight_on_a_hand',
    'f07_singles_kick_quarters',
    'f08_singles_kick_eighths',
    'f11_accent_displacement_eighths',
  ]);
  await installScoredHitHarness(page, true);
  // Record every pathway step the app asks the bundle loader for, so the race
  // is judged by the actual loads rather than by the final heading alone.
  await page.addInitScript(() => {
    const original = window.fetch.bind(window);
    (window as any).__pathStepLoads = [] as string[];
    window.fetch = ((input: any, init?: any) => {
      const url = typeof input === 'string' ? input : (input?.url ?? String(input));
      const match = url.match(/exercises\/rudiments\/([^/]+)\.mid/);
      if (match) (window as any).__pathStepLoads.push(match[1]);
      return original(input, init);
    }) as typeof window.fetch;
  });
  await page.goto('/');
  await expect(page.locator('.score-note').first()).toBeVisible();
  await loadRecommendedStep(page, 'Basic groove - quarters');
  await configureFastRun(page);

  const { savedBefore, resultDialog, context } = await reachThreeStarResult(page);
  await expect(context.locator('.learning-path-advance-countdown')).toBeVisible();
  const nextButton = context.getByRole('button', { name: 'Next exercise · Basic groove - eighths' });
  await expect(nextButton).toBeVisible();
  const loadedBefore = await page.evaluate(() => (window as any).__pathStepLoads.slice() as string[]);

  // Freeze the countdown first, so the browser clock is controlled before the
  // countdown is armed again. Resuming re-arms the tick chain from the frozen
  // remaining time on the fake clock; a real timer is never mixed with a
  // newly installed one, and no host wait is needed for a scheduled tick to
  // re-enter the chain.
  await context.getByLabel('Pause automatic advancement').click();
  const countdownSeconds = async () =>
    Number(
      ((await context.locator('.learning-path-advance-countdown').textContent()) ?? '').match(/(\d+) s/)?.[1] ?? NaN,
    );
  expect(Number.isFinite(await countdownSeconds())).toBe(true);

  await page.clock.install();
  // Margin for the read-then-pause command boundary. The countdown is paused,
  // so nothing can expire in this window and no assertion depends on it.
  await page.clock.pauseAt((await page.evaluate(() => Date.now())) + 1_000);

  // Re-arm on the controlled clock and read the remaining seconds it publishes
  // synchronously. Fast-forwarding to one second before that value can never
  // cross the deadline: the displayed seconds are the ceiling of the exact
  // remaining milliseconds held in application state.
  await context.getByLabel('Resume automatic advancement').click();
  const armedSeconds = await countdownSeconds();
  expect(Number.isFinite(armedSeconds)).toBe(true);
  // A slow run could let the five-second countdown expire before the pause
  // click landed; fail clearly here instead of fast-forwarding a negative span.
  expect(armedSeconds, 'the countdown must still be pending after pause').toBeGreaterThanOrEqual(1);
  await page.clock.fastForward((armedSeconds - 1) * 1000);

  // The countdown is still pending immediately before expiry, and the manual
  // action is still available. Asserting the rendered second proves the fake
  // clock actually moved to the final second instead of leaving the countdown
  // at its original value.
  await expect(context.locator('.learning-path-advance-countdown')).toHaveText('Advancing automatically in 1 s');
  await expect(nextButton).toBeVisible();

  // Manual Next wins the race: it fires the shared advancement while the old
  // countdown is still pending, just before its deadline. A DOM click keeps the
  // action deterministic while the clock is paused.
  await page.evaluate(() => (document.querySelector('.learning-path-next') as HTMLElement).click());
  // Move past the old deadline: the superseded tick must not advance again.
  await page.clock.runFor(2000);
  await page.clock.resume();

  await expect(resultDialog).toBeHidden({ timeout: 5000 });
  await expect(page.locator('.exercise-heading')).toContainText('Basic groove - eighths');
  const loadedAfter = await page.evaluate(() => (window as any).__pathStepLoads.slice() as string[]);
  // Exactly the expected next step, loaded exactly once: no skipped step and no
  // duplicate load of the same step.
  expect(loadedAfter.slice(loadedBefore.length)).toEqual(['f15_basic_groove_eighths']);
  // The performance saved one history row; the advancement saved none.
  await expect.poll(() => sessionCount(page)).toBe(savedBefore + 1);
  const sessionIds = await page.evaluate(async () =>
    (await (window as any).rudiment.loadSessions()).map((session: { id: string }) => session.id),
  );
  expect(new Set(sessionIds).size).toBe(sessionIds.length);
});

test('a sub-three-star attempt and a dismissed modal never announce an advancement', async ({ page }) => {
  test.setTimeout(90_000);
  await seedCompletedSteps(page, [
    'f01_singles_quarters',
    'f02_singles_eighths',
    'f04_singles_sixteenths',
    'f05_doubles_eighths',
    'f06_doubles_sixteenths',
    'w09_singles_to_doubles',
    'single-paradiddle',
    'w01_eight_on_a_hand',
    'f07_singles_kick_quarters',
    'f08_singles_kick_eighths',
    'f11_accent_displacement_eighths',
  ]);
  // No input at all: a clean 0-star performance.
  await installScoredHitHarness(page, false);
  await page.goto('/');
  await expect(page.locator('.score-note').first()).toBeVisible();
  await loadRecommendedStep(page, 'Basic groove - quarters');
  await configureFastRun(page);

  const savedBefore = await sessionCount(page);
  await page.getByRole('button', { name: /Start performance/ }).click();
  const resultDialog = page.getByRole('dialog', { name: 'Session Complete' });
  await expect(resultDialog).toBeVisible({ timeout: 30000 });
  const context = resultDialog.locator('.learning-path-result');
  await expect(context).toBeVisible();
  await expect(resultDialog.locator('.learning-path-announcement')).toHaveCount(0);
  await expect(resultDialog.locator('.learning-path-advance-countdown')).toHaveCount(0);
  await expect(context.getByRole('button', { name: /^Next exercise · / })).toHaveCount(0);
  await expect(resultDialog.locator('.summary-stars')).toHaveAttribute('aria-label', 'Best achievement: none yet');

  // Dismissing keeps the workspace untouched and leaves no stale message.
  await resultDialog.getByRole('button', { name: 'Back to score' }).click();
  await expect(resultDialog).toBeHidden();
  await expect(page.locator('.learning-path-splash')).toHaveCount(0);
  await expect(page.locator('.exercise-heading')).toContainText('Basic groove - quarters');
  await expect.poll(() => sessionCount(page)).toBe(savedBefore + 1);
});

test('the final step announces pathway completion instead of a nonexistent next exercise', async ({ page }) => {
  test.setTimeout(120_000);
  // Every Foundations step except the last one is already complete, so the
  // fresh three-star result completes the whole pathway.
  await seedCompletedSteps(page, [
    'f01_singles_quarters',
    'f02_singles_eighths',
    'f04_singles_sixteenths',
    'f05_doubles_eighths',
    'w09_singles_to_doubles',
    'single-paradiddle',
    'w01_eight_on_a_hand',
    'f07_singles_kick_quarters',
    'f08_singles_kick_eighths',
    'f11_accent_displacement_eighths',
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
  ]);
  await installScoredHitHarness(page, true);
  await page.goto('/');
  await expect(page.locator('.score-note').first()).toBeVisible();
  await loadRecommendedStep(page, 'Advanced warm-up');
  await configureFastRun(page);

  // Advanced warm-up has 24 full bars. Allow its real transport to finish
  // under concurrent browser load before checking the scored result.
  const { resultDialog, context, announcement } = await reachThreeStarResult(page, 45_000);

  // Distinct completion message: no next exercise is implied and no
  // automatic advancement is armed.
  await expect(announcement).toBeVisible();
  await expect(announcement.locator('.learning-path-announcement-heading')).toHaveText(
    'Congratulations — three stars!',
  );
  await expect(announcement.locator('.learning-path-announcement-detail')).toHaveText(
    'Foundations → Advanced complete — every step earned.',
  );
  await expect(context).toContainText('path complete');
  await expect(context.getByRole('button', { name: /^Next exercise · / })).toHaveCount(0);
  await expect(resultDialog.locator('.learning-path-advance-countdown')).toHaveCount(0);

  // No stale message lingers after dismissal, and no path was auto-selected.
  await resultDialog.getByRole('button', { name: 'Back to score' }).click();
  await expect(resultDialog).toBeHidden();
  await expect(page.locator('.learning-path-splash')).toHaveCount(0);
  await expect(page.locator('.exercise-heading')).toContainText('Advanced warm-up');
});
