// Split from rudiment.spec.ts by feature area (issue 461).
import { fixedExerciseTest as test, expect, setCountIn } from './fixtures';
import { installRepeatBarRetryHits, selectLoops, setTempo } from './rudiment-helpers';

test('loop and restart restart practice with the same loop settings', async ({ page }) => {
  await page.goto('/');
  await setTempo(page, '240');
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '0');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await page.getByLabel('Select bars').click();
  await page.getByLabel('Bar 1', { exact: true }).check();
  await expect(page.getByText('1 selected · Practice', { exact: true })).toBeVisible();
  await page.getByLabel('Close bar selection').click();
  await selectLoops(page, '2');
  await page.getByRole('button', { name: /Start practice/ }).click();
  await expect(page.locator('#loop-control-trigger')).toHaveText('1/2 LOOPS');
  await expect(page.locator('.playhead-overlay')).toHaveClass(/visible/);
  await expect.poll(() => page.evaluate(() => (window as any).rudiment.currentAudioBeat())).toBeGreaterThan(0.04);
  await page.keyboard.press('j');
  await expect(page.locator('.score-note[data-judgement]').first()).toBeAttached();
  await page.evaluate(() => {
    (window as any).__sawLoopFeedbackClear = false;
    const score = document.querySelector('#notation svg')!;
    const observer = new MutationObserver(() => {
      if (!score.querySelector('.score-note[data-judgement]')) {
        (window as any).__sawLoopFeedbackClear = true;
      }
    });
    observer.observe(score, { attributes: true, subtree: true });
    (window as any).__loopFeedbackObserver = observer;
  });
  await expect
    .poll(() => page.evaluate(() => (window as any).rudiment.audioDiagnostics().currentBeat))
    .toBeGreaterThan(4.1);
  await expect.poll(() => page.evaluate(() => (window as any).__sawLoopFeedbackClear)).toBe(true);
  await page.evaluate(() => (window as any).__loopFeedbackObserver.disconnect());
  await expect(page.locator('.unmatched-hit-marker')).toHaveCount(0);
  await page.getByRole('button', { name: /Restart/ }).click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await expect(page.locator('#loop-control-trigger')).toHaveText('1/2 LOOPS');
  await expect(page.locator('.feedback-strip')).toHaveCount(0);
  await page.getByRole('button', { name: /Pause/ }).click();
});

test('repeat-until-good setting persists and retries a failed bar', async ({ page }) => {
  await page.goto('/');
  await setTempo(page, '240');
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '0');
  const repeatBar = page.getByLabel('Repeat bar until Good');
  await repeatBar.check();
  await page.getByLabel('Repeat tolerance').selectOption('strict');
  await expect(page.getByLabel('Repeat tolerance')).toHaveValue('strict');
  await page.getByLabel('Repeat tolerance').selectOption('standard');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await expect
    .poll(() =>
      page.evaluate(
        () =>
          new Promise<boolean | undefined>((resolve, reject) => {
            const request = indexedDB.open('rudiment');
            request.onerror = () => reject(request.error);
            request.onsuccess = () => {
              const get = request.result.transaction('settings').objectStore('settings').get('app');
              get.onerror = () => reject(get.error);
              get.onsuccess = () => resolve(get.result?.value?.repeatBarUntilGood);
            };
          }),
      ),
    )
    .toBe(true);
  await installRepeatBarRetryHits(page);
  await page.getByRole('button', { name: /Start practice/ }).click();

  await expect(page.getByText(/BAR 1 \/ 4 · TRY 2/)).toBeVisible({ timeout: 4_000 });
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await expect(page.getByRole('dialog', { name: 'Practice complete' })).toHaveCount(0);
  await expect(page.getByText(/BAR 2 \/ 4 · TRY 1/)).toBeVisible({ timeout: 3_000 });
  await page.getByRole('button', { name: /Restart/ }).click();

  await page.reload();
  await page.getByRole('button', { name: 'Open settings' }).click();
  await expect(page.getByLabel('Repeat bar until Good')).toBeChecked();
  await expect(page.getByLabel('Repeat tolerance')).toHaveValue('standard');
});

test('repeat-until-good retry scores strikes by intended time when dispatch stalls', async ({ page }) => {
  await page.goto('/');
  await setTempo(page, '240');
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '0');
  await page.getByLabel('Repeat bar until Good').check();
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await page.evaluate(() => {
    const label = document.querySelector('#bar-selection-current')!;
    let armed = false;
    new MutationObserver(() => {
      if (armed || !label.textContent?.includes('TRY 2')) return;
      armed = true;
      // Block the main thread across a scheduled retry strike. Its timer is
      // delivered >60 ms late (outside the Good window) unless the synthetic
      // event carries its intended strike time, as a real input event does.
      setTimeout(() => {
        const end = performance.now() + 150;
        while (performance.now() < end) {}
      }, 200);
    }).observe(label, { childList: true, subtree: true, characterData: true });
  });
  await installRepeatBarRetryHits(page);
  await page.getByRole('button', { name: /Start practice/ }).click();

  await expect(page.getByText(/BAR 1 \/ 4 · TRY 2/)).toBeVisible({ timeout: 4_000 });
  await expect(page.getByText(/BAR 2 \/ 4 · TRY 1/)).toBeVisible({ timeout: 4_000 });
});

test('single-bar repetition preserves the visible score and reuses its SVG', async ({ page }) => {
  // The viewport must leave the notation panel shorter than the four engraved
  // systems so the camera actually scrolls to the selected bar: since issue
  // #214 removed the welcome banner the panel is taller, and at 720px height
  // the whole score fits without any scroll, which would make the viewport
  // preservation below trivially true.
  await page.setViewportSize({ width: 1280, height: 640 });
  await page.goto('/');
  await setTempo(page, '240');
  await page.getByLabel('Select bars').click();
  await page.getByLabel('Bar 3', { exact: true }).check();
  await page.getByLabel('Close bar selection').click();
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '0');
  await page.getByLabel('Repeat bar until Good').check();
  await page.getByRole('button', { name: 'Close settings' }).first().click();

  await page.evaluate(() => {
    const notation = document.querySelector<HTMLElement>('#notation')!;
    const originalSvg = notation.querySelector('svg')!;
    (window as any).__repeatViewport = { before: -1, after: -1, sameSvg: false, playheadBeat: -1 };
    const label = document.querySelector('#bar-selection-current')!;
    new MutationObserver(() => {
      if (!label.textContent?.includes('TRY 2') || (window as any).__repeatViewport.before >= 0) return;
      (window as any).__repeatViewport.before = notation.scrollTop;
      requestAnimationFrame(() =>
        requestAnimationFrame(() => {
          (window as any).__repeatViewport.after = notation.scrollTop;
          (window as any).__repeatViewport.sameSvg = notation.querySelector('svg') === originalSvg;
          (window as any).__repeatViewport.playheadBeat = (window as any).rudiment.audioDiagnostics().currentBeat;
        }),
      );
    }).observe(label, { childList: true, subtree: true, characterData: true });
  });

  await page.getByRole('button', { name: /Start practice/ }).click();
  await expect(page.getByText(/BAR 3 \/ 4 · TRY 2/)).toBeVisible({ timeout: 4_000 });
  await expect.poll(() => page.evaluate(() => (window as any).__repeatViewport.after)).toBeGreaterThanOrEqual(0);
  const viewport = await page.evaluate(
    () => (window as any).__repeatViewport as { before: number; after: number; sameSvg: boolean; playheadBeat: number },
  );
  expect(viewport.before).toBeGreaterThan(0);
  expect(Math.abs(viewport.after - viewport.before)).toBeLessThan(2);
  expect(viewport.sameSvg).toBe(true);
  expect(viewport.playheadBeat).toBeGreaterThanOrEqual(8);
  expect(viewport.playheadBeat).toBeLessThan(9);
  await page.getByRole('button', { name: /Restart/ }).click();
});

test('bar retries stay on tempo and pause/resume preserves position without scoring paused hits', async ({ page }) => {
  test.setTimeout(45_000);
  await page.goto('/');
  await setTempo(page, '72');
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '0');
  await page.getByLabel('Repeat bar until Good').check();
  await page.getByRole('button', { name: 'Close settings' }).first().click();

  await page.evaluate(() => {
    (window as any).__attemptTimes = [];
    const label = document.querySelector('#bar-selection-current')!;
    new MutationObserver(() => {
      const match = label.textContent?.match(/TRY (\d+)/);
      if (match) (window as any).__attemptTimes.push({ attempt: Number(match[1]), at: performance.now() });
    }).observe(label, { childList: true, subtree: true, characterData: true });
  });
  await page.getByRole('button', { name: /Start practice/ }).click();
  await expect(page.getByText(/BAR 1 \/ 4 · TRY 5/)).toBeVisible({ timeout: 20_000 });
  const attempts = await page.evaluate(() => (window as any).__attemptTimes as { attempt: number; at: number }[]);
  for (let attempt = 3; attempt <= 5; attempt += 1) {
    const previous = attempts.find((item) => item.attempt === attempt - 1)!;
    const current = attempts.find((item) => item.attempt === attempt)!;
    expect(current.at - previous.at).toBeGreaterThan(3_450);
    expect(current.at - previous.at).toBeLessThan(3_700);
  }

  const diagnostics = () => page.evaluate(() => (window as any).rudiment.audioDiagnostics());
  await expect.poll(() => diagnostics().then((value) => value.currentBeat)).toBeGreaterThan(1);
  await page.getByRole('button', { name: /Pause/ }).click();
  await expect(page.getByRole('button', { name: /Resume/ })).toBeVisible();
  const feedbackCount = await page.locator('.score-note[data-judgement]').count();
  const pausedBeat = await diagnostics().then((value) => value.currentBeat);
  await page.waitForTimeout(200);
  expect((await diagnostics()).currentBeat).toBeCloseTo(pausedBeat, 2);
  await page.keyboard.press('j');
  await page.waitForTimeout(100);
  await expect(page.locator('.score-note[data-judgement]')).toHaveCount(feedbackCount);

  await page.getByRole('button', { name: /Resume/ }).click();
  await expect.poll(() => diagnostics().then((value) => value.currentBeat)).toBeGreaterThanOrEqual(pausedBeat - 0.03);
  await expect.poll(() => diagnostics().then((value) => value.currentBeat)).toBeGreaterThan(pausedBeat + 0.15);
  await page.getByRole('button', { name: /Restart/ }).click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await expect(page.locator('.score-note[data-judgement]')).toHaveCount(0);
  await page.getByRole('button', { name: /Pause/ }).click();
});

test('the loop indicator counts passes through a repeated two-bar selection', async ({ page }) => {
  test.setTimeout(90_000);
  await page.goto('/');
  await setTempo(page, '240');
  await page.locator('.score-note[data-score-bar="0"]').first().click();
  await page.locator('.score-note[data-score-bar="1"]').first().click();
  await expect(page.locator('.score-bar-highlight.selected')).toHaveCount(2);
  const loopProgress = page.locator('#loop-control-trigger');
  const barLabel = page.locator('#bar-selection-current');
  await selectLoops(page, '4');
  // A fresh session with four configured repetitions starts at 1 / 4 while
  // the bar readout keeps its own bars convention.
  await expect(loopProgress).toHaveText('1/4 LOOPS');
  await expect(barLabel).toHaveText('BAR 1 / 4');
  await page.getByRole('button', { name: /Start practice/ }).click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await expect(loopProgress).toHaveText('1/4 LOOPS');
  // The readout advances at the loop boundary, not on bar transitions: wait
  // for the second pass, then pause early inside it (beats 8-16 are pass 2).
  await expect(loopProgress).toHaveText('2/4 LOOPS', { timeout: 15_000 });
  await page.waitForFunction(
    () => {
      const beat = (window as any).rudiment.audioDiagnostics().currentBeat;
      return typeof beat === 'number' && beat >= 8.5 && beat < 14;
    },
    null,
    { timeout: 15_000 },
  );
  await page.getByRole('button', { name: /Pause/ }).click();
  await expect.poll(() => page.evaluate(() => !(window as any).rudiment.audioDiagnostics().activeRun)).toBe(true);
  // The iteration is preserved while paused and across resume, while the bar
  // readout independently counts bars inside the pass.
  await expect(loopProgress).toHaveText('2/4 LOOPS');
  await expect(barLabel).toHaveText(/BAR [12] \/ 4/);
  await page.waitForTimeout(1_200);
  await expect(loopProgress).toHaveText('2/4 LOOPS');
  await page.getByRole('button', { name: /Resume/ }).click();
  await expect(loopProgress).toHaveText('2/4 LOOPS', { timeout: 7_000 });
  // The final configured pass reads 4 / 4.
  await expect(loopProgress).toHaveText('4/4 LOOPS', { timeout: 15_000 });
  await expect.poll(() => page.evaluate(() => !(window as any).rudiment.audioDiagnostics().activeRun)).toBe(true);
  // Start begins a fresh run at 1 / 4 with the same loop count.
  await page.getByRole('button', { name: /Start practice/ }).click();
  await expect(loopProgress).toHaveText('1/4 LOOPS');
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await page.getByRole('button', { name: /Pause/ }).click();
});

test('the combined loop control counts endless passes with an infinite total', async ({ page }) => {
  test.setTimeout(90_000);
  await page.goto('/');
  await setTempo(page, '240');
  await selectLoops(page, '0');
  const loopProgress = page.locator('#loop-control-trigger');
  await expect(loopProgress).toHaveText('1/∞ LOOPS');
  await expect(page.locator('#loop-selection-popover')).toBeHidden();
  await page.getByRole('button', { name: /Start practice/ }).click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await expect(loopProgress).toHaveText('1/∞ LOOPS');
  // The total stays ∞ while the one-based index keeps incrementing.
  await expect(loopProgress).toHaveText('2/∞ LOOPS', { timeout: 15_000 });
  await page.getByRole('button', { name: /Pause/ }).click();
  await expect.poll(() => page.evaluate(() => !(window as any).rudiment.audioDiagnostics().activeRun)).toBe(true);
  // The paused endless session keeps its iteration and the popover still
  // marks Infinite as the configured count.
  await expect(loopProgress).toHaveText('2/∞ LOOPS');
  await loopProgress.click();
  await expect(page.getByRole('dialog', { name: 'Loop count' })).toBeVisible();
  await expect(page.getByRole('button', { name: '∞ LOOPS', exact: true })).toHaveAttribute('aria-pressed', 'true');
  await page.keyboard.press('Escape');
  await expect(page.locator('#loop-selection-popover')).toBeHidden();
});

// The score header holds the workspace action group (library, stats, settings)
// plus the musical view toggle (#100), and the metronome must never overlap any
// of them from the smallest phone width up to desktop.
