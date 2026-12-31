// Split from rudiment.spec.ts by feature area (issue 461).
import {
  builtinExerciseCount,
  expandLibraryFilters,
  FILTERS_TOGGLE_NAME,
  test,
  onboardingTest,
  expect,
  setCountIn,
  openLatencyCalibration,
} from './fixtures';

const BEGINNER_COUNT = builtinExerciseCount({ difficulty: 'Beginner' });
const ADVANCED_COUNT = builtinExerciseCount({ difficulty: 'Advanced' });
import { selectLoops, setTempo } from './rudiment-helpers';

test('built-in difficulty filter finds playable beginner, intermediate and advanced exercises', async ({ page }) => {
  await page.goto('/');
  await page.getByRole('button', { name: /Exercise library/ }).click();
  await expandLibraryFilters(page);
  const library = page.getByRole('dialog', { name: 'Exercise library' });
  const difficulty = library.getByLabel('Exercise difficulty');
  await difficulty.selectOption('Beginner');
  // No pagination: every filtered exercise renders in one scrolling list.
  await expect(library.locator('.bundled-entry')).toHaveCount(BEGINNER_COUNT);
  await expect(library.locator('.bundled-entry')).toContainText(['Singles - quarters', 'Single Paradiddle']);
  await difficulty.selectOption('Intermediate');
  await expect(library.locator('.bundled-entry').first()).toContainText('Intermediate');
  await difficulty.selectOption('Advanced');
  await expect(library.locator('.bundled-entry')).toHaveCount(ADVANCED_COUNT);
  await expect(library.locator('.bundled-entry').first()).toContainText('Advanced');
  await difficulty.selectOption('Beginner');
  await library.locator('.bundled-entry .library-load').filter({ hasText: 'Singles - quarters' }).click();
  await expect(page.locator('.exercise-heading strong')).toHaveText('Singles - quarters');
  await expect(page.locator('.score-note')).toHaveCount(16);
  await expect(page.locator('#notation svg')).toHaveAttribute('data-system-count', '4');
});

test('library difficulty filter persists across reload', async ({ page }) => {
  await page.goto('/');
  await page.getByRole('button', { name: /Exercise library/ }).click();
  await expandLibraryFilters(page);
  const library = page.getByRole('dialog', { name: 'Exercise library' });
  const difficulty = library.getByLabel('Exercise difficulty');
  await difficulty.selectOption('Beginner');
  await library.getByRole('button', { name: 'Close exercise library' }).click();
  await expect.poll(() => page.evaluate(() => localStorage.getItem('rudiment-library-filters'))).toContain('Beginner');
  await page.reload();
  await page.getByRole('button', { name: /Exercise library/ }).click();
  // The reopened library starts collapsed and already filtered.
  await expect(page.getByRole('button', { name: FILTERS_TOGGLE_NAME })).toHaveText('Filters (1)');
  await expect(page.locator('.bundled-entry')).toHaveCount(BEGINNER_COUNT);
  await expandLibraryFilters(page);
  await expect(page.getByRole('dialog', { name: 'Exercise library' }).getByLabel('Exercise difficulty')).toHaveValue(
    'Beginner',
  );
});

test('bar popover trigger has no persistent pointer outline and keeps keyboard focus', async ({ page }) => {
  await page.goto('/');
  const trigger = page.locator('#bar-selection-trigger');
  await trigger.click();
  await expect(page.getByRole('dialog', { name: 'Bar selection' })).toBeVisible();
  const pointerStyle = await trigger.evaluate((element) => ({
    outline: getComputedStyle(element).outlineStyle,
    focusVisible: element.matches(':focus-visible'),
  }));
  expect(pointerStyle).toEqual({ outline: 'none', focusVisible: false });
  await page.keyboard.press('Escape');
  await page.keyboard.press('Tab');
  await trigger.focus();
  await expect(trigger).toBeFocused();
  expect(
    await trigger.evaluate(
      (element) => element.matches(':focus-visible') && getComputedStyle(element).outlineStyle !== 'none',
    ),
  ).toBe(true);
});

test('loop popover trigger has no persistent pointer outline and keeps keyboard focus', async ({ page }) => {
  await page.goto('/');
  const trigger = page.locator('#loop-control-trigger');
  await trigger.click();
  await expect(page.getByRole('dialog', { name: 'Loop count' })).toBeVisible();
  const pointerStyle = await trigger.evaluate((element) => ({
    outline: getComputedStyle(element).outlineStyle,
    focusVisible: element.matches(':focus-visible'),
  }));
  expect(pointerStyle).toEqual({ outline: 'none', focusVisible: false });
  await page.keyboard.press('Escape');
  await expect(page.locator('#loop-selection-popover')).toBeHidden();
  await page.keyboard.press('Tab');
  await trigger.focus();
  await expect(trigger).toBeFocused();
  expect(
    await trigger.evaluate(
      (element) => element.matches(':focus-visible') && getComputedStyle(element).outlineStyle !== 'none',
    ),
  ).toBe(true);
});

// Regression for #79: the loop control sits at the right edge of the score, so
// its popover must anchor to the trigger's right edge and stay inside the
// viewport (with all options clickable) on desktop and narrow screens.
const loopPopoverViewports = [
  { width: 1280, height: 900 },
  { width: 390, height: 844 },
];

test('loop popover stays inside the viewport at desktop and narrow widths', async ({ page }) => {
  await page.goto('/');
  await expect(page.locator('#loop-control-trigger')).toBeVisible();
  const popover = page.locator('#loop-selection-popover');
  for (const viewport of loopPopoverViewports) {
    await page.setViewportSize(viewport);
    await page.locator('#loop-control-trigger').click();
    await expect(popover).toBeVisible();
    const inside = await popover.evaluate((element) => {
      const rect = element.getBoundingClientRect();
      return rect.left >= 0 && rect.right <= window.innerWidth && rect.top >= 0 && rect.bottom <= window.innerHeight;
    });
    expect(inside, `popover rect within viewport at ${viewport.width}x${viewport.height}`).toBe(true);
    for (const option of await popover.locator('.loop-option').all()) {
      const optionInside = await option.evaluate((element) => {
        const rect = element.getBoundingClientRect();
        return rect.left >= 0 && rect.right <= window.innerWidth && rect.top >= 0 && rect.bottom <= window.innerHeight;
      });
      expect(optionInside, `loop option within viewport at ${viewport.width}x${viewport.height}`).toBe(true);
    }
    await popover.getByRole('button', { name: '2 LOOPS', exact: true }).click();
    await expect(popover).toBeHidden();
    await expect(page.locator('#loop-control-trigger')).toHaveText('1/2 LOOPS');
  }
  // Resizing or rotating while open must not push the popover off-screen.
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.locator('#loop-control-trigger').click();
  await expect(popover).toBeVisible();
  await page.setViewportSize({ width: 412, height: 915 });
  const stillInside = await popover.evaluate((element) => {
    const rect = element.getBoundingClientRect();
    return rect.left >= 0 && rect.right <= window.innerWidth && rect.top >= 0 && rect.bottom <= window.innerHeight;
  });
  expect(stillInside, 'popover rect within viewport after resizing while open').toBe(true);
  await page.keyboard.press('Escape');
  await expect(popover).toBeHidden();
});

test('practice time persists active playback but excludes pauses and settings', async ({ page }) => {
  await page.goto('/');
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '0');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await page.getByRole('button', { name: /Start performance/ }).click();
  await expect
    .poll(() => page.evaluate(() => (window as any).rudiment.audioDiagnostics().currentBeat))
    .toBeGreaterThan(0.1);
  await page.keyboard.press('j');
  await page.waitForTimeout(400);
  await page.getByRole('button', { name: 'Open settings' }).click();
  const first = await page.evaluate(() => (window as any).rudiment.loadPracticeTime());
  expect(first).toBeGreaterThan(400);
  await page.waitForTimeout(600);
  expect(await page.evaluate(() => (window as any).rudiment.loadPracticeTime())).toBeCloseTo(first, 0);
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await page.getByRole('button', { name: 'Resume' }).click();
  await expect.poll(() => page.evaluate(() => (window as any).rudiment.audioDiagnostics().activeRun)).toBe(true);
  await page.waitForTimeout(450);
  await page.getByRole('button', { name: /Restart/ }).click();
  const total = await page.evaluate(() => (window as any).rudiment.loadPracticeTime());
  expect(total - first).toBeGreaterThan(350);
  expect(total - first).toBeLessThan(1100);
  await page.reload();
  expect(await page.evaluate(() => (window as any).rudiment.loadPracticeTime())).toBeCloseTo(total, 0);
  await page.getByRole('button', { name: 'Stats' }).click();
  await expect(page.locator('.practice-time-card strong')).toHaveText('0 minutes');
});

onboardingTest('guided keyboard calibration flow: practice exclusion, extras, misses and apply', async ({ page }) => {
  await page.goto('/');
  await openLatencyCalibration(page);
  // Two practice cues and eight measured cues share an instant; the final
  // two measured beats are far ahead and expire as misses. The strike
  // schedule is anchored to the stashed cue times so pairing is
  // deterministic: two premature strikes (during the count-in) and twelve
  // on-beat strikes.
  await page.evaluate(() => {
    const invoke = performance.now();
    const cues = [...Array(10).fill(invoke + 1000), invoke + 5200, invoke + 5200];
    (window as any).rudiment.__cues = cues;
    (window as any).rudiment.startCalibration = () => Promise.resolve(cues);
  });
  await page.getByRole('button', { name: 'Start guided calibration' }).click();
  await expect(page.locator('.cal-status .cal-label')).toContainText(/Preparing|Calibrating|Practice|Get ready/);
  await page.evaluate(() => {
    const cues = (window as any).rudiment.__cues;
    const strike = (at: number) =>
      setTimeout(
        () => window.dispatchEvent(new KeyboardEvent('keydown', { key: 'j', bubbles: true })),
        at - performance.now(),
      );
    strike(cues[0] - 350);
    strike(cues[0] - 350);
    for (let index = 0; index < 12; index++) strike(cues[0] + 100);
  });
  await expect(page.locator('.cal-suggested')).toHaveText(/\+[1-9]\d+ ms/, { timeout: 15000 });
  // Fourteen strikes: two premature (during the count-in), twelve on-beat —
  // the last two on-beat strikes find no open cue and become extras.
  await expect(page.locator('.cal-result')).toContainText(
    'From 8 of 10 measured beats · 2 missed · 0 rejected as outliers · 4 uncounted extra hits',
  );
  await page.getByRole('button', { name: 'Apply offset' }).click();
  await expect(page.locator('.cal-value')).toHaveText(/\+[1-9]\d+ ms/);
  await page.getByRole('button', { name: 'Enter practice workspace' }).click();
  await expect(page.getByRole('button', { name: /Start performance/ })).toBeVisible();
});

onboardingTest('inconsistent calibration runs cannot overwrite the previous offset', async ({ page }) => {
  await page.goto('/');
  await openLatencyCalibration(page);
  await page.getByLabel('Manual offset').fill('-150');
  await expect(page.locator('.cal-value')).toHaveText('-150 ms');
  await page.evaluate(() => {
    const invoke = performance.now();
    const cues = Array.from({ length: 12 }, () => invoke + 1000);
    (window as any).rudiment.__cues = cues;
    (window as any).rudiment.startCalibration = () => Promise.resolve(cues);
  });
  await page.getByRole('button', { name: 'Start guided calibration' }).click();
  // Two practice hits and only three measured hits: below the quality gate.
  await page.evaluate(() => {
    const cues = (window as any).rudiment.__cues;
    for (let index = 0; index < 5; index++)
      setTimeout(
        () => window.dispatchEvent(new KeyboardEvent('keydown', { key: 'j', bubbles: true })),
        cues[0] + 100 - performance.now(),
      );
  });
  await expect(page.locator('.cal-warning')).toContainText('Results inconsistent', { timeout: 15000 });
  await expect(page.locator('.cal-value')).toHaveText('-150 ms');
  // Retry restarts the same guided flow (fresh stubbed cues) without saving
  // the rejected value; the status reappears and the offset stays untouched.
  await page.evaluate(() => {
    const invoke = performance.now();
    const cues = Array.from({ length: 12 }, () => invoke + 3000);
    (window as any).rudiment.__cues = cues;
    (window as any).rudiment.startCalibration = () => Promise.resolve(cues);
  });
  await page.getByRole('button', { name: 'Retry calibration' }).click();
  await expect(page.locator('.cal-status .cal-label')).toContainText(/Preparing|Get ready|Practice|Calibrating/, {
    timeout: 15000,
  });
  await expect(page.locator('.cal-value')).toHaveText('-150 ms');
  await expect(page.locator('.cal-value')).toHaveText('-150 ms');
  await page.getByRole('button', { name: 'Cancel calibration' }).click();
  await expect(page.getByRole('button', { name: 'Start guided calibration' })).toBeVisible();
  await expect(page.locator('.cal-value')).toHaveText('-150 ms');
});

test('bar selection has no surrounding lines except for keyboard focus', async ({ page }) => {
  await page.goto('/');
  const first = page.getByRole('button', { name: 'Select bar 1', exact: true });
  await expect(first).toHaveCSS('stroke', 'none');
  await page.locator('.score-note[data-score-bar="0"]').first().click();
  await expect(first).toHaveAttribute('aria-pressed', 'true');
  await expect(first).toHaveCSS('stroke', 'none');
  await expect(first).toHaveCSS('fill-opacity', '0.13');
  await page.keyboard.press('Tab');
  await first.focus();
  await expect(first).toBeFocused();
  await expect(first).toHaveCSS('stroke', 'rgb(114, 209, 189)');
  await expect(first).toHaveCSS('stroke-width', '2px');
});

test('notation toggles individual bars and shares selection with the menu', async ({ page }) => {
  await page.goto('/');
  await setTempo(page, '240');
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '0');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await page.locator('.score-note[data-score-bar="1"]').first().click();
  await expect(page.locator('.score-bar-highlight.selected')).toHaveCount(1);
  await page.locator('.score-note[data-score-bar="2"]').first().click();
  await expect(page.locator('.score-bar-highlight.selected')).toHaveCount(2);
  await page.getByLabel('Select bars').click();
  await expect(page.getByLabel('Bar 2', { exact: true })).toBeChecked();
  await expect(page.getByLabel('Bar 3', { exact: true })).toBeChecked();
  await page.getByLabel('Bar 4', { exact: true }).check();
  await expect(page.locator('.score-bar-highlight.selected')).toHaveCount(3);
  await page.getByRole('button', { name: 'All bars' }).click();
  await page.getByLabel('Close bar selection').click();
  await page.setViewportSize({ width: 800, height: 700 });
  await expect
    .poll(() =>
      page
        .locator('#notation')
        .evaluate((element) =>
          Math.abs(Number(element.querySelector('svg')?.getAttribute('width')) - element.clientWidth),
        ),
    )
    .toBeLessThanOrEqual(1);
  await expect(page.locator('.score-bar-highlight.selected')).toHaveCount(0);
  const first = page.getByRole('button', { name: 'Select bar 1', exact: true });
  await first.focus();
  await page.keyboard.press('Enter');
  await page.keyboard.press('ArrowDown');
  await page.keyboard.press('Enter');
  await expect(page.locator('.score-bar-highlight.selected')).toHaveCount(2);
  await page.getByLabel('Select bars').click();
  await expect(page.getByLabel('Bar 1', { exact: true })).toBeChecked();
  await expect(page.getByLabel('Bar 2', { exact: true })).toBeChecked();
  await expect(page.getByLabel('Bar 3', { exact: true })).not.toBeChecked();
  await page.getByLabel('Close bar selection').click();
  await page.getByRole('button', { name: /Start practice/ }).click();
  await expect
    .poll(() => page.evaluate(() => (window as any).rudiment.audioDiagnostics().currentBeat))
    .toBeGreaterThan(0);
  await expect(page.getByRole('button', { name: /Start practice/ })).toBeVisible({ timeout: 5000 });
  const stopped = await page.evaluate(() => (window as any).rudiment.audioDiagnostics().currentBeat);
  expect(stopped).toBeGreaterThanOrEqual(7.9);
  expect(stopped).toBeLessThan(8.3);
});

test('non-contiguous selected bars play in score order and accept the first hit after every jump', async ({ page }) => {
  await page.addInitScript(() => {
    const input = {
      id: 'sequence-kit',
      name: 'Sequence Kit',
      manufacturer: 'Rudiment',
      type: 'input',
      state: 'connected',
      connection: 'open',
      onmidimessage: null as null | ((event: unknown) => void),
      onstatechange: null,
      open: async () => input,
      close: async () => input,
      addEventListener: () => {},
      removeEventListener: () => {},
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
    Object.defineProperty(navigator, 'requestMIDIAccess', { configurable: true, value: async () => access });
    Object.defineProperty(navigator, 'permissions', {
      configurable: true,
      value: { query: async () => ({ state: 'granted', onchange: null }) },
    });
    Object.assign(window, { __sequenceInput: input });
  });
  await page.goto('/');
  await expect(page.locator('#onboarding .midi-state')).toContainText('Sequence Kit · connected');
  // The in-page recorder samples the hidden #playhead line's data-bar, which
  // mirrors only while the opt-in perfCounters channel is enabled.
  await page.evaluate(() => (window as any).rudiment.setDiagnostic('perfCounters', true));
  await page.evaluate(() =>
    (window as any).rudiment.loadBundledFromLibrary('public/exercises/performance/medium.mid', 'Performance Medium'),
  );
  await expect(page.locator('.score-note')).toHaveCount(480);
  await setTempo(page, '240');
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '0');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await page.locator('.score-note[data-score-bar="1"]').first().click();
  await page.locator('.score-note[data-score-bar="2"]').first().click();
  await page.evaluate(() => (window as any).rudiment.scrollScoreToBeat(16));
  await page.locator('.score-note[data-score-bar="4"]').first().click();
  await expect(page.locator('.score-bar-highlight.selected')).toHaveCount(3);
  await page.getByLabel('Select bars').click();
  await expect(page.getByLabel('Bar 2', { exact: true })).toBeChecked();
  await expect(page.getByLabel('Bar 3', { exact: true })).toBeChecked();
  await expect(page.getByLabel('Bar 5', { exact: true })).toBeChecked();
  await page.getByLabel('Close bar selection').click();
  await selectLoops(page, '2');
  await page.evaluate(() => {
    const bridge = (window as any).rudiment,
      original = bridge.startAudio;
    bridge.startAudio = (
      options: unknown,
      frame: (beat: number, now: number, start: number) => void,
      done: () => void,
    ) =>
      original(
        options,
        (beat: number, now: number, start: number) => {
          (window as any).__sequenceStart = start;
          frame(beat, now, start);
        },
        done,
      );
  });
  const recordRun = async (bars: number[]) => {
    await page.evaluate((bars) => {
      (window as any).__sequenceCheck = new Promise((resolve) => {
        const transitions: Array<{ bar: number; time: number }> = [],
          hits: Array<{ bar: number; judgement: string | null }> = [];
        const targets = [...bars, ...bars].map((bar, index) => ({ beat: 4 + index * 4, bar, source: bar * 4 }));
        let started = false,
          index = 0,
          pending: ((typeof targets)[number] & { deadline: number }) | null = null;
        const deadline = performance.now() + 12000;
        const frame = () => {
          const diagnostics = (window as any).rudiment.audioDiagnostics();
          if (diagnostics.activeRun) {
            started = true;
            const bar = Number(document.querySelector('#playhead')?.getAttribute('data-bar'));
            if (diagnostics.currentBeat > targets[0].beat && Number.isFinite(bar) && transitions.at(-1)?.bar !== bar)
              transitions.push({ bar, time: performance.now() });
            if (pending) {
              const judgement =
                document.querySelector(`.score-note[data-beat="${pending.source}"]`)?.getAttribute('data-judgement') ??
                null;
              if (judgement || performance.now() >= pending.deadline) {
                hits.push({ bar: pending.bar, judgement });
                pending = null;
              }
            }
            const target = targets[index];
            if (target && !pending && diagnostics.currentBeat >= target.beat + 0.02) {
              const timestamp = (window as any).__sequenceStart + (target.beat - 4) * 250;
              (window as any).__sequenceInput.dispatch([0x99, 38, 108], timestamp);
              pending = { ...target, deadline: performance.now() + 200 };
              index++;
            }
          }
          if ((started && !diagnostics.activeRun) || performance.now() > deadline) {
            resolve({ transitions, hits });
            return;
          }
          requestAnimationFrame(frame);
        };
        requestAnimationFrame(frame);
      });
    }, bars);
    await page.getByRole('button', { name: /Start practice/ }).click();
    const result = await page.evaluate(
      () =>
        (window as any).__sequenceCheck as Promise<{
          transitions: Array<{ bar: number; time: number }>;
          hits: Array<{ bar: number; judgement: string | null }>;
        }>,
    );
    expect(result.transitions.map((item) => item.bar)).toEqual([...bars, ...bars]);
    for (let index = 1; index < result.transitions.length; index++) {
      expect(result.transitions[index].time - result.transitions[index - 1].time).toBeGreaterThan(850);
      expect(result.transitions[index].time - result.transitions[index - 1].time).toBeLessThan(1150);
    }
    expect(result.hits).toHaveLength(bars.length * 2);
    for (const hit of result.hits)
      expect(hit.judgement !== null && /perfect|good|early|late/.test(hit.judgement), JSON.stringify(result)).toBe(
        true,
      );
  };
  await recordRun([1, 2, 4]);
  await page.evaluate(() => (window as any).rudiment.scrollScoreToBeat(8));
  await page.locator('.score-note[data-score-bar="2"]').first().click();
  await expect(page.locator('.score-bar-highlight.selected')).toHaveCount(2);
  await page.getByLabel('Select bars').click();
  await expect(page.getByLabel('Bar 3', { exact: true })).not.toBeChecked();
  await page.getByLabel('Close bar selection').click();
  await recordRun([1, 4]);
  await selectLoops(page, '1');
  await page.getByLabel('Select bars').click();
  await page.getByRole('button', { name: 'All bars' }).click();
  await page.getByLabel('Close bar selection').click();
  await expect(page.locator('.score-bar-highlight.selected')).toHaveCount(0);
  await expect(page.getByRole('button', { name: /Start performance/ })).toBeVisible();
});

test('selecting notation during a run pauses and preserves feedback until the new selection is started', async ({
  page,
}) => {
  await page.goto('/');
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '0');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await page.getByRole('button', { name: /Start performance/ }).click();
  await expect
    .poll(() => page.evaluate(() => (window as any).rudiment.audioDiagnostics().currentBeat))
    .toBeGreaterThan(0.1);
  await page.keyboard.press('j');
  await expect(page.locator('.score-note[data-judgement], .unmatched-hit-marker').first()).toBeVisible();
  await page.locator('.score-note[data-score-bar="0"]').first().click();
  await expect(page.getByRole('button', { name: 'Start selected bars' })).toBeVisible();
  await expect(page.locator('.score-note[data-judgement], .unmatched-hit-marker').first()).toBeVisible();
  await expect(page.locator('.score-bar-highlight.selected')).toHaveCount(1);
  await page.getByRole('button', { name: 'Start selected bars' }).click();
  await expect(page.getByRole('button', { name: 'Pause' })).toBeVisible();
  await expect(page.locator('.score-note[data-judgement], .unmatched-hit-marker')).toHaveCount(0);
});

test.describe('touch notation selection', () => {
  test.use({ hasTouch: true, viewport: { width: 412, height: 915 } });
  test('tapping two bars toggles individual selections', async ({ page }) => {
    await page.goto('/');
    await page.locator('.score-note[data-score-bar="0"]').first().tap();
    await page.locator('.score-note[data-score-bar="1"]').first().tap();
    await expect(page.locator('.score-bar-highlight.selected')).toHaveCount(2);
    await page.getByLabel('Select bars').tap();
    await expect(page.getByLabel('Bar 1', { exact: true })).toBeChecked();
    await expect(page.getByLabel('Bar 2', { exact: true })).toBeChecked();
  });
  test('loop popover selection keeps no pointer outline after touch', async ({ page }) => {
    await page.goto('/');
    const trigger = page.locator('#loop-control-trigger');
    await trigger.tap();
    await expect(page.getByRole('dialog', { name: 'Loop count' })).toBeVisible();
    await page.getByRole('button', { name: '4 LOOPS', exact: true }).tap();
    await expect(trigger).toHaveCSS('outline-style', 'none');
    await page.locator('#notation').tap({ position: { x: 4, y: 4 } });
    await expect(trigger).toHaveCSS('outline-style', 'none');
  });
});
