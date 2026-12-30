// Split from rudiment.spec.ts by feature area (issue 461).
import { BUILTIN_EXERCISE_COUNT, fixedExerciseTest as test, expect, setCountIn } from './fixtures';
import { setTempo } from './rudiment-helpers';

// The library badge counts browsable built-ins plus personal imports. The
// shared fixture already excludes assessment-only probes (#729).

test('acoustic snare layers preload before the first audio interaction', async ({ page }) => {
  const requested: string[] = [];
  page.on('request', (request) => {
    if (
      /\/audio\/(?:snare-.*|(?:woodblock|click|cowbell)-(?:accent|regular))\.wav$/.test(new URL(request.url()).pathname)
    )
      requested.push(request.url());
  });
  await page.goto('/');
  await expect.poll(() => page.evaluate(() => (window as any).rudiment.audioDiagnostics().sampleLayers)).toBe(4);
  await expect
    .poll(() => page.evaluate(() => (window as any).rudiment.audioDiagnostics().metronomeSampleCount))
    .toBe(6);
  expect(new Set(requested).size).toBe(10);
  const diagnostics = await page.evaluate(() => (window as any).rudiment.audioDiagnostics());
  expect(diagnostics.snareStarts).toBe(0);
  expect(diagnostics.activeRun).toBe(false);
  expect(diagnostics.metronomeSampleNames.sort()).toEqual([
    'click-accent',
    'click-regular',
    'cowbell-accent',
    'cowbell-regular',
    'woodblock-accent',
    'woodblock-regular',
  ]);
});

test('first-use workspace renders real notation and lifecycle controls', async ({ page }) => {
  await page.goto('/');
  await expect(page.getByText('Single Paradiddle').first()).toBeVisible();
  await expect(page.locator('#metronome-popover').getByLabel('Tempo in BPM')).toHaveValue('60');
  await expect(page.locator('.topbar .tempo-control')).toHaveCount(0);
  await expect(page.getByText('Audio unlocks on first tap', { exact: true })).toHaveCount(0);
  await expect(page.getByText('Ready when you are', { exact: true })).toHaveCount(0);
  await expect(page.getByText('DEMO INPUT', { exact: true })).toHaveCount(0);
  await expect(page.locator('.feedback-strip')).toHaveCount(0);
  const scoreBottom = await page.locator('.score-card').evaluate((element) => element.getBoundingClientRect().bottom);
  const controlsTop = await page.locator('.transport').evaluate((element) => element.getBoundingClientRect().top);
  expect(controlsTop - scoreBottom).toBeLessThanOrEqual(20);
  await expect(page.locator('#notation svg')).toHaveCount(1);
  await expect(page.locator('.score-note')).toHaveCount(32);
  await expect(page.locator('#notation')).toContainText('R');
  await expect(page.locator('#notation')).toContainText('L');
  await expect(page.locator('.topbar .status-pill')).toHaveCount(0);
  await expect(page.getByRole('button', { name: 'Import MIDI' })).toHaveCount(0);
  const startButton = page.getByRole('button', { name: /Start practice/ });
  await expect(startButton.locator('.start-instruction')).toHaveText('Hit your drum to start');
  await expect(page.getByText('Hit your drum to start', { exact: true })).toHaveCount(1);
  const statsButton = page.getByRole('button', { name: 'Stats' });
  await expect(statsButton).toBeVisible();
  await expect(statsButton.locator('svg')).toHaveCount(1);
  await expect(statsButton).toHaveText('');
  const settingsButton = page.getByRole('button', { name: 'Open settings' });
  await expect(settingsButton.locator('svg.lucide')).toHaveCount(1);
  await expect(settingsButton).toHaveText('');
  const libraryButton = page.getByRole('button', { name: /Exercise library/ });
  await expect(libraryButton.locator('svg.lucide')).toHaveCount(1);
  await expect(libraryButton.locator('.library-count')).toHaveText(String(BUILTIN_EXERCISE_COUNT));
  await expect(page.locator('.score-meta #midi-library-trigger')).toHaveCount(1);
  await expect(page.locator('.topbar #midi-library-trigger')).toHaveCount(0);
  const topbarButtons = await page.locator('.stats-trigger').evaluateAll((elements) =>
    elements.map((element) => {
      const bounds = element.getBoundingClientRect(),
        style = getComputedStyle(element);
      return {
        width: bounds.width,
        height: bounds.height,
        background: style.backgroundColor,
        border: style.border,
        borderRadius: style.borderRadius,
      };
    }),
  );
  expect(topbarButtons).toHaveLength(5);
  expect(topbarButtons[1]).toEqual(topbarButtons[0]);
  expect(topbarButtons[2]).toEqual(topbarButtons[0]);
  // The Learning Paths trigger (#166) shares the workspace icon-button
  // tokens with its neighbours.
  expect(topbarButtons[3]).toEqual(topbarButtons[0]);
  expect(topbarButtons[4]).toEqual(topbarButtons[0]);
  await expect(page.getByRole('button', { name: 'Play snare hit' })).toHaveCount(0);
  await expect(page.getByRole('button', { name: /Preview Acoustic snare/ })).toHaveCount(0);
  await expect(page.getByRole('button', { name: 'Connect MIDI drums' })).toHaveCount(0);
  await expect(page.locator('.live-assessment')).toHaveCount(0);
  await expect(page.locator('#visual-metronome')).toBeVisible();
  await expect(page.locator('.visual-metronome-beats i')).toHaveCount(4);
  await expect(page.locator('.visual-metronome-label')).toHaveText('60 BPM');
  // Issue 138: the transport row carries exactly three controls - icon-only
  // Restart, the Adaptive toggle and the contextual primary action. The
  // separate Stop control is gone; transport-controls.spec.ts covers the
  // toggle behaviour and layout.
  await expect(page.getByRole('button', { name: /Stop/ })).toHaveCount(0);
  await expect(page.getByRole('button', { name: 'Coach' })).toHaveCount(1);
  const transportButtons = await page.locator('.transport').evaluate((element) => {
    const restart = element.querySelector('.restart-button')!.getBoundingClientRect();
    const start = element.querySelector('.start-button')!.getBoundingClientRect();
    return {
      restartWidth: restart.width,
      startWidth: start.width,
      restartBackground: getComputedStyle(element.querySelector('.restart-button')!).backgroundImage,
      startBackground: getComputedStyle(element.querySelector('.start-button')!).backgroundImage,
    };
  });
  expect(transportButtons.restartWidth).toBeLessThan(transportButtons.startWidth);
  expect(transportButtons.restartBackground).toContain('rgb(32, 42, 38)');
  expect(transportButtons.startBackground).toContain('rgb(76, 243, 217)');
  await expect(page.locator('.restart-button svg.lucide')).toHaveCount(1);
  await expect(startButton.locator('svg.lucide')).toHaveCount(1);
  const timingKey = page.getByLabel('Timing feedback key');
  await expect(timingKey).toBeVisible();
  await expect(timingKey.locator('span')).toHaveText(['Perfect', 'Good', 'Early', 'Late', 'Unmatched']);
  const timingKeyColours = await timingKey
    .locator('i')
    .evaluateAll((elements) => elements.map((element) => getComputedStyle(element).backgroundColor));
  expect(timingKeyColours).toEqual([
    'rgb(47, 207, 136)',
    'rgb(115, 217, 147)',
    'rgb(239, 138, 62)',
    'rgb(168, 121, 221)',
    'rgb(216, 61, 53)',
  ]);
  await page.waitForTimeout(450);
  await page.screenshot({ path: 'artifacts/first-run-practice.png', fullPage: true });

  await startButton.click();
  await expect(page.locator('.start-instruction')).toBeHidden();
  await expect
    .poll(() =>
      page.evaluate(
        () =>
          (window as unknown as { rudiment: { audioDiagnostics(): { clickGain: number } } }).rudiment.audioDiagnostics()
            .clickGain,
      ),
    )
    .toBeGreaterThan(1);
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await page.getByRole('button', { name: 'Stats' }).click();
  await expect(page.getByRole('dialog', { name: 'Performance history' })).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(page.getByRole('button', { name: 'Resume' })).toBeVisible();
  await page.getByRole('button', { name: 'Resume' }).click();
  await page.getByRole('button', { name: /Pause/ }).click();
  await expect(page.getByRole('button', { name: /Resume/ })).toBeVisible();
  await page.getByRole('button', { name: /Resume/ }).click();
  await page.getByRole('button', { name: /Restart/ }).click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await expect(page.getByRole('button', { name: /Start practice/ })).toHaveCount(0);
  await expect.poll(() => page.evaluate(() => (window as any).rudiment.audioDiagnostics().activeRun)).toBe(true);
  await page.getByRole('button', { name: /Pause/ }).click();
});

test('first-use timing defaults use the stricter practice profile', async ({ page }) => {
  await page.goto('/');
  await page.getByRole('button', { name: 'Open settings' }).click();
  await expect(page.getByText('Perfect window · ±20 ms')).toBeVisible();
  await expect(page.getByText('Good window · ±60 ms')).toBeVisible();
  await expect(page.getByText(/Matching closes outside ±100 ms/)).toBeVisible();
  const timingSliders = page.locator('section').filter({ hasText: 'Timing feedback' }).locator('input[type="range"]');
  await expect(timingSliders.nth(0)).toHaveValue('20');
  await expect(timingSliders.nth(1)).toHaveValue('60');
});

test('restarting while audio loads starts one new run without reviving the replaced one', async ({ page }) => {
  await page.route('**/audio/snare-*.wav', async (route) => {
    await new Promise((resolve) => setTimeout(resolve, 350));
    await route.continue();
  });
  await page.goto('/');
  await page.evaluate(() => {
    const app = (window as any).rudiment;
    const original = app.startAudio;
    (window as any).__audioStarts = 0;
    app.startAudio = (...args: unknown[]) => {
      (window as any).__audioStarts += 1;
      return original(...args);
    };
  });
  await page.getByRole('button', { name: /Start practice/ }).click();
  await page.getByRole('button', { name: /Restart/ }).click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await expect
    .poll(() => page.evaluate(() => (window as any).rudiment.audioDiagnostics().activeRun), { timeout: 10_000 })
    .toBe(true);
  await expect
    .poll(() => page.evaluate(() => (window as any).rudiment.audioDiagnostics().transportTicks), { timeout: 5_000 })
    .toBeGreaterThan(0);
  expect(await page.evaluate(() => (window as any).__audioStarts)).toBe(2);
  await expect(page.locator('.feedback-strip')).toHaveCount(0);
  await page.getByRole('button', { name: /Pause/ }).click();
  await expect(page.getByRole('button', { name: /Resume/ })).toBeVisible();
});

test('Restart clears painted note feedback', async ({ page }) => {
  await page.goto('/');
  // Keep the automation round trip comfortably inside the first note's match
  // window; this test is about clearing feedback, not 60 BPM boundary timing.
  await setTempo(page, '240');
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '2');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await page.getByRole('button', { name: /Start practice/ }).click();
  await expect(page.locator('.playhead-overlay')).toHaveClass(/visible/, { timeout: 6_000 });
  await expect.poll(() => page.evaluate(() => (window as any).rudiment.currentAudioBeat())).toBeGreaterThan(0.04);
  await page.keyboard.press('j');
  // The run keeps painting missed notes as the playhead passes them, so an
  // exact painted count here races the transport; assert feedback appeared.
  await expect(page.locator('.score-note[data-judgement]').first()).toBeVisible();
  await page.getByRole('button', { name: /Restart/ }).click();
  // Issue 248: Reset preserves the tempo set before it, so this test's
  // configured two-bar count-in keeps taking 2 s at 240 BPM. The playhead
  // appears as soon as that count-in finishes, so the wait below is the
  // count-in arithmetic, not slack masking slow playback.
  await expect(page.locator('#visual-metronome')).toContainText('240 BPM');
  // Restart immediately begins a fresh count-in: old feedback is cleared and
  // the replaced run does not keep painting.
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await expect(page.locator('.score-note[data-judgement]')).toHaveCount(0);
  await expect(page.locator('.unmatched-hit-marker')).toHaveCount(0);
  await expect(page.locator('.live-assessment')).toHaveCount(0);
  await expect(page.locator('.playhead-overlay')).toHaveClass(/visible/, { timeout: 10_000 });
  await page.getByRole('button', { name: /Pause/ }).click();
});

test('percussion engraving aligns the snare, places sticking below without accent displacement, and gives every bar its own system', async ({
  page,
}) => {
  await page.goto('/');
  const geometry = await page.locator('#notation').evaluate((notation) => {
    const svg = notation.querySelector('svg') as SVGSVGElement;
    const head = notation.querySelector('.score-note .vf-notehead > text') as SVGGraphicsElement;
    const bounds = head.getBBox();
    const matrix = head.getCTM()!;
    const headY = matrix.b * (bounds.x + bounds.width / 2) + matrix.d * (bounds.y + bounds.height / 2) + matrix.f;
    const stickingYPositions = [...notation.querySelectorAll('.score-note .vf-annotation > text')]
      .slice(0, 2)
      .map((sticking) => {
        const graphic = sticking as SVGGraphicsElement;
        const stickingBounds = graphic.getBBox();
        const stickingMatrix = graphic.getCTM()!;
        return (
          stickingMatrix.b * (stickingBounds.x + stickingBounds.width / 2) +
          stickingMatrix.d * (stickingBounds.y + stickingBounds.height / 2) +
          stickingMatrix.f
        );
      });
    const staves = JSON.parse(svg.dataset.staffBounds || '[]') as Array<{ top: number; bottom: number }>;
    return {
      headY,
      stickingYPositions,
      expectedSnareY: staves[0].top + ((staves[0].bottom - staves[0].top) / 4) * 1.5,
      systems: Number(svg.dataset.systemCount),
      barsPerLine: Number(svg.dataset.barsPerLine),
      systemMarkClearances: JSON.parse(svg.dataset.systemMarkClearances || '[]') as number[],
      rowHeight: Number(svg.dataset.systemRowHeight),
      svgHeight: svg.getBoundingClientRect().height,
      viewportHeight: notation.getBoundingClientRect().height,
    };
  });
  expect(Math.abs(geometry.headY - geometry.expectedSnareY)).toBeLessThan(2.5);
  expect(geometry.stickingYPositions).toHaveLength(2);
  expect(geometry.stickingYPositions[0]).toBeGreaterThan(geometry.headY + 10);
  expect(Math.abs(geometry.stickingYPositions[0] - geometry.stickingYPositions[1])).toBeLessThan(1);
  expect(geometry.systems).toBe(4);
  expect(geometry.barsPerLine).toBe(1);
  expect(geometry.systemMarkClearances).toHaveLength(geometry.systems - 1);
  expect(geometry.systemMarkClearances.every((clearance) => clearance >= 23.5)).toBe(true);
  expect(geometry.viewportHeight).toBeGreaterThanOrEqual(geometry.rowHeight * 2);

  await page.setViewportSize({ width: 820, height: 1180 });
  await page.reload();
  const tablet = await page.locator('#notation').evaluate((notation) => ({
    systems: Number((notation.querySelector('svg') as SVGSVGElement).dataset.systemCount),
    barsPerLine: Number((notation.querySelector('svg') as SVGSVGElement).dataset.barsPerLine),
    systemMarkClearances: JSON.parse(
      (notation.querySelector('svg') as SVGSVGElement).dataset.systemMarkClearances || '[]',
    ) as number[],
    rowHeight: Number((notation.querySelector('svg') as SVGSVGElement).dataset.systemRowHeight),
    svgHeight: (notation.querySelector('svg') as SVGSVGElement).getBoundingClientRect().height,
    viewportHeight: notation.getBoundingClientRect().height,
  }));
  expect(tablet.systems).toBe(4);
  expect(tablet.barsPerLine).toBe(1);
  expect(tablet.systemMarkClearances.every((clearance) => clearance >= 23.5)).toBe(true);
  expect(tablet.viewportHeight).toBeGreaterThanOrEqual(tablet.rowHeight * 2);
});

test('sticking labels use hand colours in dark notation and keep their default in light notation', async ({ page }) => {
  await page.goto('/');
  await expect(page.locator('.score-note .vf-annotation > text').first()).toBeVisible();
  const fills = await page.locator('#notation').evaluate((notation) => {
    const styleOf = (element: SVGGraphicsElement) => getComputedStyle(element).fill;
    const labelsFor = (hand: string) =>
      [...notation.querySelectorAll('.score-note .vf-annotation > text')].filter(
        (text) => text.textContent === hand,
      ) as SVGGraphicsElement[];
    const accentSymbol = notation.querySelector('.score-note[data-accent="true"] .vf-notehead > text.score-accent');
    return {
      accentSymbol: accentSymbol ? styleOf(accentSymbol as SVGGraphicsElement) : null,
      right: labelsFor('R').map(styleOf),
      left: labelsFor('L').map(styleOf),
    };
  });
  expect(fills.accentSymbol).toBeTruthy();
  expect(fills.right.length).toBeGreaterThan(0);
  expect(fills.left.length).toBeGreaterThan(0);
  // Every R label uses the turquoise accent symbol colour, every L label the
  // muted amber, independent of accents.
  for (const fill of fills.right) expect(fill).toBe(fills.accentSymbol);
  const leftFill = fills.left[0];
  for (const fill of fills.left) expect(fill).toBe(leftFill);
  expect(leftFill).not.toBe(fills.accentSymbol);
  expect(leftFill).toBe('rgb(217, 183, 122)');
  await page.getByRole('button', { name: 'Open settings' }).click();
  await page.locator('#settings-dialog').getByLabel('Dark notation').uncheck();
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await expect(page.locator('#score-card')).not.toHaveClass(/notation-dark/);
  const light = await page.locator('#notation').evaluate((notation) => {
    const styleOf = (element: SVGGraphicsElement) => getComputedStyle(element).fill;
    const labelsFor = (hand: string) =>
      [...notation.querySelectorAll('.score-note .vf-annotation > text')].filter(
        (text) => text.textContent === hand,
      ) as SVGGraphicsElement[];
    return {
      right: labelsFor('R').map(styleOf),
      left: labelsFor('L').map(styleOf),
    };
  });
  expect(light.right.length).toBeGreaterThan(0);
  expect(light.left.length).toBeGreaterThan(0);
  // Light notation keeps its single default label colour for both hands.
  for (const fill of [...light.right, ...light.left]) expect(fill).toBe(light.right[0]);
  expect(light.right[0]).not.toBe(fills.accentSymbol);
  expect(light.right[0]).not.toBe(leftFill);
});
