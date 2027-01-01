// D5 — Gap click / Quiet Count. The gap cycle is a repeating span of N
// audible bars followed by M quiet bars over the EXECUTED bars: the click
// stays on the grid through quiet spans (only its level scales), the
// count-in stays the normal timing reference, and the independent option
// hides the visual timing reference (lights, playhead, live feedback) in
// quiet bars while essential static information stays visible.
import { fixedExerciseTest as test, expect, setCountIn } from './fixtures';
import { installRepeatBarRetryHits, selectLoops } from './rudiment-helpers';

async function openGapSection(page: any) {
  await page.locator('#visual-metronome').click();
  const popover = page.locator('#metronome-popover');
  await popover.locator('.metronome-gap > summary').click();
  return popover;
}

async function closePopover(page: any) {
  await page.getByLabel('Close metronome settings').click();
}

async function startWithGap(page: any, options: { bpm?: string; preset?: string; hideVisual?: boolean } = {}) {
  await page.goto('/');
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '0');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  const popover = await openGapSection(page);
  await popover.getByLabel('Repeating quiet bars').check();
  if (options.preset) await popover.getByRole('button', { name: options.preset, exact: true }).click();
  if (options.hideVisual) await popover.getByLabel('Hide visual timing in quiet bars').check();
  await closePopover(page);
  if (options.bpm) {
    await page.locator('#visual-metronome').click();
    await page.locator('#metronome-popover').getByLabel('Tempo in BPM').fill(options.bpm);
    await closePopover(page);
  }
  await page.getByRole('button', { name: /Start practice/ }).click();
}

test('gap practice scales the click level in quiet bars and keeps the click grid', async ({ page }) => {
  // 240 BPM: one beat per quarter-second, so a 2/2 cycle (4 bars) repeats
  // every four seconds.
  await startWithGap(page, { bpm: '240', preset: '2/2' });
  const schedule = () => page.evaluate(() => (window as any).rudiment.audioDiagnostics().metronomeClickSchedule);
  await expect.poll(() => page.evaluate(() => (window as any).rudiment.audioDiagnostics().activeRun)).toBe(true);
  // Cover more than one full cycle: beats 0..15 include two quiet spans.
  await expect
    .poll(
      () =>
        page.evaluate(() => {
          const beats = (window as any).rudiment
            .audioDiagnostics()
            .metronomeClickSchedule.filter((entry: any) => entry.beat >= 0)
            .map((entry: any) => entry.beat);
          return beats.length ? Math.max(...beats) : -1;
        }),
      { timeout: 15_000 },
    )
    .toBeGreaterThanOrEqual(15);
  const entries = (await schedule()).filter((entry: any) => entry.beat >= 0);
  // The click stays on the grid: every executed subdivision step is present
  // exactly once, including across the audible/quiet boundaries.
  for (let index = 1; index < entries.length; index++) {
    expect(entries[index].beat - entries[index - 1].beat, `beat ${entries[index].beat}`).toBeCloseTo(1, 5);
  }
  for (const entry of entries) {
    const bar = Math.floor(entry.beat / 4);
    const quiet = bar % 4 >= 2;
    expect(entry.quiet, `beat ${entry.beat} quiet flag`).toBe(quiet);
    // The resolved mix level scales by the quiet volume: full level in
    // audible bars, 0.25 in quiet ones. (The default mix resolves level 1.)
    expect(entry.level, `beat ${entry.beat} level`).toBeCloseTo(quiet ? 0.25 : 1, 5);
    // The bar downbeat keeps its accent sample selection in both phases.
    expect(entry.accented, `beat ${entry.beat} accent`).toBe(Math.round(entry.beat) % 4 === 0);
  }
  await page.evaluate(() => (window as any).rudiment.stopAudio());
});

test('the count-in is exempt from the gap cycle and sounds at full level', async ({ page }) => {
  await page.goto('/');
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '1');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  const popover = await openGapSection(page);
  await popover.getByLabel('Repeating quiet bars').check();
  await popover.getByRole('button', { name: '2/2', exact: true }).click();
  // The quiet bars start with the exercise grid, not with the count-in: the
  // first two practice bars are audible, so the count-in plus two bars of
  // full-level clicks precede the first quiet click.
  await closePopover(page);
  await page.locator('#visual-metronome').click();
  await page.locator('#metronome-popover').getByLabel('Tempo in BPM').fill('240');
  await closePopover(page);
  await page.getByRole('button', { name: /Start practice/ }).click();
  await expect
    .poll(
      () =>
        page.evaluate(() => {
          const entries = (window as any).rudiment
            .audioDiagnostics()
            .metronomeClickSchedule.filter((entry: any) => entry.quiet);
          return entries.length;
        }),
      { timeout: 15_000 },
    )
    .toBeGreaterThanOrEqual(6);
  const entries = await page.evaluate(() => (window as any).rudiment.audioDiagnostics().metronomeClickSchedule);
  const countIn = entries.filter((entry: any) => entry.beat < 0);
  expect(countIn.length).toBeGreaterThanOrEqual(4);
  for (const entry of countIn) {
    expect(entry.quiet, `count-in beat ${entry.beat}`).toBe(false);
    expect(entry.level, `count-in beat ${entry.beat} level`).toBeCloseTo(1, 5);
  }
  const practice = entries.filter((entry: any) => entry.beat >= 0 && entry.beat < 16);
  for (const entry of practice) {
    const quiet = Math.floor(entry.beat / 4) % 4 >= 2;
    expect(entry.quiet, `beat ${entry.beat} quiet`).toBe(quiet);
  }
  await page.evaluate(() => (window as any).rudiment.stopAudio());
});

test('quiet bars hide the visual timing reference when the option asks for it', async ({ page }) => {
  await page.addInitScript(() => {
    (window as any).__RUDIMENT_PERF__ = true;
  });
  await startWithGap(page, { bpm: '240', preset: '2/2', hideVisual: true });
  const result = (await page.evaluate(
    () =>
      new Promise((resolve) => {
        const root = document.querySelector('#visual-metronome') as HTMLElement;
        const pulses: number[] = [];
        const samples: Array<{ quiet: boolean; unsupported: boolean; label: string }> = [];
        new MutationObserver(() => {
          const scheduled = root.getAttribute('data-scheduled-at');
          if (scheduled) pulses.push(Number(scheduled));
        }).observe(root, { attributes: true, attributeFilter: ['data-pulse'] });
        const sampler = setInterval(() => {
          samples.push({
            quiet: root.classList.contains('gap-quiet'),
            unsupported: root.classList.contains('gap-unsupported'),
            label: root.getAttribute('aria-label') ?? '',
          });
        }, 50);
        setTimeout(() => {
          clearInterval(sampler);
          resolve({ pulses, samples });
        }, 9500);
      }),
  )) as { pulses: number[]; samples: Array<{ quiet: boolean; unsupported: boolean; label: string }> };
  const diagnostics = await page.evaluate(() => (window as any).rudiment.audioDiagnostics());
  const clicks = (diagnostics.metronomeClickSchedule as Array<any>).filter((entry) => entry.beat >= 0);
  const quietClicks = clicks.filter((entry) => entry.quiet);
  expect(quietClicks.length, 'the run covered quiet bars').toBeGreaterThanOrEqual(6);
  // No visual pulse fires inside a quiet span: the lights would reveal the
  // pulse the player is supposed to count without support.
  const quietStarts = quietClicks.map((entry) => entry.performanceTime);
  for (const start of quietStarts) {
    const end = start + 0.25 * 2; // one quiet bar at 240 BPM
    const intruder = (result.pulses as number[]).find((pulse) => pulse >= start - 0.002 && pulse <= end + 0.002);
    expect(intruder, `pulse at ${intruder} inside quiet span ${start}..${end}`).toBeUndefined();
  }
  // The quiet state was announced while it ran, and quiet-audio practice
  // (reduced volume) is NOT presented as fully unsupported.
  expect(result.samples.some((sample) => sample.quiet && /quiet bar/.test(sample.label))).toBe(true);
  expect(result.samples.every((sample) => !(sample.quiet && sample.unsupported))).toBe(true);
  await page.evaluate(() => (window as any).rudiment.stopAudio());
});

test('fully silent quiet bars are presented as unsupported timing', async ({ page }) => {
  await page.goto('/');
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '0');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  const popover = await openGapSection(page);
  await popover.getByLabel('Repeating quiet bars').check();
  await popover.getByRole('button', { name: '2/2', exact: true }).click();
  await popover.getByLabel('Hide visual timing in quiet bars').check();
  await popover.getByLabel('Quiet bar click volume').fill('0');
  await closePopover(page);
  await page.locator('#visual-metronome').click();
  await page.locator('#metronome-popover').getByLabel('Tempo in BPM').fill('240');
  await closePopover(page);
  await page.getByRole('button', { name: /Start practice/ }).click();
  const seen = (await page.evaluate(
    () =>
      new Promise((resolve) => {
        const root = document.querySelector('#visual-metronome') as HTMLElement;
        const unsupportedSamples: Array<{ unsupported: boolean; label: string }> = [];
        const sampler = setInterval(() => {
          if (root.classList.contains('gap-quiet')) {
            unsupportedSamples.push({
              unsupported: root.classList.contains('gap-unsupported'),
              label: root.getAttribute('aria-label') ?? '',
            });
          }
        }, 50);
        setTimeout(() => {
          clearInterval(sampler);
          resolve(unsupportedSamples);
        }, 6500);
      }),
  )) as Array<{ unsupported: boolean; label: string }>;
  expect(seen.length, 'quiet spans were observed').toBeGreaterThan(4);
  expect(
    seen.every((sample) => sample.unsupported),
    'unsupported styling during silent quiet bars',
  ).toBe(true);
  expect(seen.some((sample) => /no timing support/.test(sample.label))).toBe(true);
  await page.evaluate(() => (window as any).rudiment.stopAudio());
  await expect(page.locator('#visual-metronome')).not.toHaveClass(/gap-quiet/);
  await expect(page.locator('#visual-metronome')).not.toHaveClass(/gap-unsupported/);
});

test('quiet-audio practice keeps its visible cues when hiding is not requested', async ({ page }) => {
  await page.addInitScript(() => {
    (window as any).__RUDIMENT_PERF__ = true;
  });
  await startWithGap(page, { bpm: '240', preset: '2/2' });
  const result = (await page.evaluate(
    () =>
      new Promise<{ pulses: number[]; dimmedSamples: number }>((resolve) => {
        const root = document.querySelector('#visual-metronome') as HTMLElement;
        const collected: number[] = [];
        let dimmedSamples = 0;
        new MutationObserver(() => {
          const scheduled = root.getAttribute('data-scheduled-at');
          if (scheduled) collected.push(Number(scheduled));
        }).observe(root, { attributes: true, attributeFilter: ['data-pulse'] });
        const sampler = setInterval(() => {
          if (root.classList.contains('gap-quiet') || root.classList.contains('gap-unsupported')) dimmedSamples++;
        }, 50);
        setTimeout(() => {
          clearInterval(sampler);
          resolve({ pulses: collected, dimmedSamples });
        }, 6500);
      }),
  )) as { pulses: number[]; dimmedSamples: number };
  const clicks = (await page.evaluate(() => (window as any).rudiment.audioDiagnostics().metronomeClickSchedule)).filter(
    (entry: any) => entry.beat >= 0 && entry.quiet,
  );
  expect(clicks.length, 'the run covered quiet bars').toBeGreaterThanOrEqual(6);
  // Without the hide option the lights keep following the click grid through
  // quiet bars (the click itself sounds at the reduced volume), with normal
  // appearance rather than the suppressed/unsupported treatment.
  const quietTimes = clicks.map((entry: any) => entry.performanceTime);
  const covered = quietTimes.filter((time: number) => result.pulses.some((pulse) => Math.abs(pulse - time) < 0.002));
  expect(covered.length, 'quiet-bar clicks still pulse the lights').toBe(quietTimes.length);
  expect(result.dimmedSamples, 'quiet-audio practice never receives suppressed styling').toBe(0);
  await page.evaluate(() => (window as any).rudiment.stopAudio());
});

test('hidden-visual quiet bars filter live feedback while audible bars paint it', async ({ page }) => {
  await startWithGap(page, { bpm: '240', preset: '2/2', hideVisual: true });
  await expect.poll(() => page.evaluate(() => (window as any).rudiment.audioDiagnostics().activeRun)).toBe(true);
  await page.getByRole('button', { name: /Pause/ }).click();
  // Rust classifies each judgement at creation time (`suppressed`), binding
  // it to the owning attempt; this drives the display contract the browser
  // filter enforces: withheld entries never paint, visible ones do.
  const painted = (beat: number, suppressed: boolean) =>
    page.evaluate(
      async ({ expectedBeat, suppressed }) => {
        const rudiment = (window as any).rudiment;
        rudiment.clearScoreFeedback();
        rudiment.queueScoreFeedback([
          {
            expected_id: null,
            iteration: 0,
            expected_beat: expectedBeat,
            actual_beat: expectedBeat,
            instrument: 'snare',
            judgement: 'perfect',
            error_ms: 0,
            excellent: true,
            event_id: `gap-filter-${expectedBeat}`,
            suppressed,
          },
        ]);
        await new Promise<void>((resolve) => requestAnimationFrame(() => resolve()));
        await new Promise<void>((resolve) => setTimeout(resolve, 20));
        return document.querySelectorAll('#notation .vf-notehead[data-judgement]').length;
      },
      { expectedBeat: beat, suppressed },
    );
  // 2/2 cycle: bar 0 (beats 0-4) is audible; bar 2 (beats 8-12) is quiet and
  // hidden. A quiet-bar judgement arrives already classified as suppressed
  // and must not paint; the same payload without the flag paints.
  expect(await painted(0, false)).toBe(1);
  expect(await painted(8, true)).toBe(0);
  expect(await painted(8, false)).toBe(1);
  await page.evaluate(() => (window as any).rudiment.stopAudio());
});

test('quiet-audio practice keeps live feedback visible in quiet bars', async ({ page }) => {
  await startWithGap(page, { bpm: '240', preset: '2/2' });
  await expect.poll(() => page.evaluate(() => (window as any).rudiment.audioDiagnostics().activeRun)).toBe(true);
  await page.getByRole('button', { name: /Pause/ }).click();
  const painted = await page.evaluate(async () => {
    const rudiment = (window as any).rudiment;
    rudiment.clearScoreFeedback();
    rudiment.queueScoreFeedback([
      {
        expected_id: null,
        iteration: 0,
        expected_beat: 8,
        actual_beat: 8,
        instrument: 'snare',
        judgement: 'perfect',
        error_ms: 0,
        excellent: true,
        event_id: 'gap-filter-visible',
      },
    ]);
    await new Promise<void>((resolve) => requestAnimationFrame(() => resolve()));
    await new Promise<void>((resolve) => setTimeout(resolve, 20));
    return document.querySelectorAll('#notation .vf-notehead[data-judgement]').length;
  });
  expect(painted).toBe(1);
  await page.evaluate(() => (window as any).rudiment.stopAudio());
});

test('the moving playhead rests during suppressed quiet bars and resumes with support', async ({ page }) => {
  await startWithGap(page, { bpm: '240', preset: '2/2', hideVisual: true });
  const samples = (await page.evaluate(
    () =>
      new Promise((resolve) => {
        const collected: Array<{ beat: number; x: number }> = [];
        const overlay = document.querySelector('.playhead-overlay') as HTMLElement | null;
        const sampler = setInterval(() => {
          const beat = (window as any).rudiment.audioDiagnostics().currentBeat as number;
          const transform = overlay ? getComputedStyle(overlay).transform : 'none';
          const match = /matrix\(1, 0, 0, 1, (-?[\d.]+),/.exec(transform);
          if (match && beat >= 0) collected.push({ beat, x: Number(match[1]) });
        }, 50);
        setTimeout(() => {
          clearInterval(sampler);
          resolve(collected);
        }, 9500);
      }),
  )) as Array<{ beat: number; x: number }>;
  expect(samples.length).toBeGreaterThan(20);
  // A 2/2 cycle: bars 2 and 3 of every four-bar cycle are quiet. Once the
  // playhead has rested for most of a quiet bar its x must not advance,
  // while audible bars keep it moving.
  const heldSamples = samples.filter((sample) => {
    const bar = Math.floor(sample.beat / 4) % 4;
    const withinBar = sample.beat % 4;
    return bar >= 2 && withinBar > 1;
  });
  expect(heldSamples.length, 'samples inside quiet bars').toBeGreaterThan(4);
  const moved = heldSamples.filter(
    (sample, index) => index > 0 && Math.abs(sample.x - heldSamples[index - 1].x) > 0.75,
  );
  // Held frames only change x at the quiet-bar entry itself, so at most a
  // single adjacent pair may differ per quiet span; more means the playhead
  // kept moving through the bar.
  expect(moved.length).toBeLessThanOrEqual(2);
  await page.evaluate(() => (window as any).rudiment.stopAudio());
});

test('the gap cycle continues across loop repetitions and non-contiguous selected bars', async ({ page }) => {
  await page.goto('/');
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '0');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  // Bars 2 and 4 are non-contiguous (source bars 1 and 3), so the session
  // begins at transport beat 4 rather than 0. Two loops add a second pass
  // over the same selected pair after beat 12.
  await page.getByLabel('Select bars').click();
  await page.getByLabel('Bar 2', { exact: true }).check();
  await page.getByLabel('Bar 4', { exact: true }).check();
  await page.getByLabel('Close bar selection').click();
  const popover = await openGapSection(page);
  await popover.getByLabel('Repeating quiet bars').check();
  await popover.getByRole('button', { name: '2/2', exact: true }).click();
  await closePopover(page);
  await page.locator('#visual-metronome').click();
  await page.locator('#metronome-popover').getByLabel('Tempo in BPM').fill('240');
  await closePopover(page);
  await selectLoops(page, '2');
  await page.getByRole('button', { name: /Start practice/ }).click();
  await expect.poll(() => page.evaluate(() => (window as any).rudiment.audioDiagnostics().activeRun)).toBe(true);
  await expect
    .poll(
      () =>
        page.evaluate(() => {
          const beats = (window as any).rudiment
            .audioDiagnostics()
            .metronomeClickSchedule.filter((entry: any) => entry.beat >= 4)
            .map((entry: any) => entry.beat);
          return beats.length ? Math.max(...beats) : -1;
        }),
      { timeout: 15_000 },
    )
    .toBeGreaterThanOrEqual(19);
  const entries = await page.evaluate(() => (window as any).rudiment.audioDiagnostics().metronomeClickSchedule);
  const practice = entries.filter((entry: any) => entry.beat >= 4 && entry.beat < 20);
  expect(practice.length, 'both selected-bar loops were clicked').toBeGreaterThanOrEqual(16);
  for (const entry of practice) {
    const executed = Math.floor((entry.beat - 4 + 0.000001) / 4);
    const quiet = executed % 4 >= 2;
    expect(entry.quiet, `beat ${entry.beat} executed bar ${executed}`).toBe(quiet);
    expect(entry.level, `beat ${entry.beat} level`).toBeCloseTo(quiet ? 0.25 : 1, 5);
  }
  expect(
    practice.some((entry: any) => entry.quiet),
    'the cycle reached its quiet bars',
  ).toBe(true);
  expect(
    practice.some((entry: any) => !entry.quiet),
    'the cycle kept its audible bars',
  ).toBe(true);
  await page.evaluate(() => (window as any).rudiment.stopAudio());
});

test('a mid-bar resume continues the cycle on the musical bar grid', async ({ page }) => {
  // The reviewer-verified defect this pins: resuming from a mid-bar pause
  // must not re-anchor the cycle at the resume point — phase switches stay
  // on real bar lines for the rest of the run.
  await startWithGap(page, { bpm: '240', preset: '2/2' });
  // Anchor the pause inside the second half of bar 1 (beats 4-7), so the
  // resume point is deliberately off the bar grid. A 2/2 cycle makes bar 1
  // audible and bar 2 quiet, so any phase misalignment would show up as a
  // mid-bar quiet/audible switch after the resume. The pause is triggered
  // from the page's own animation frames (expect.poll's matured interval is
  // longer than the 0.4s window at 240 BPM).
  await page
    .evaluate(
      () =>
        new Promise<boolean>((resolve, reject) => {
          const attemptPause = () => {
            const beat = (
              window as unknown as { rudiment: { audioDiagnostics(): { currentBeat: number } } }
            ).rudiment.audioDiagnostics().currentBeat;
            if (beat >= 6.8) {
              reject(new Error(`missed the mid-bar window at beat ${beat}`));
              return;
            }
            if (beat > 5.2) {
              const pauseButton = document.querySelector<HTMLButtonElement>('button[aria-label="Pause"]');
              if (!pauseButton) {
                reject(new Error('Pause button missing'));
                return;
              }
              pauseButton.click();
              resolve(true);
              return;
            }
            requestAnimationFrame(attemptPause);
          };
          requestAnimationFrame(attemptPause);
        }),
    )
    .then((anchored) => {
      if (!anchored) throw new Error('The pause could not anchor in the mid-bar window');
    });
  await expect(page.getByRole('button', { name: 'Resume' })).toBeVisible();
  await page.getByRole('button', { name: 'Resume' }).click();
  await expect.poll(() => page.evaluate(() => (window as any).rudiment.audioDiagnostics().activeRun)).toBe(true);
  await expect
    .poll(
      () =>
        page.evaluate(() => {
          const beats = (window as any).rudiment
            .audioDiagnostics()
            .metronomeClickSchedule.filter((entry: any) => entry.beat >= 12)
            .map((entry: any) => entry.beat);
          return beats.length ? Math.max(...beats) : -1;
        }),
      { timeout: 15_000 },
    )
    .toBeGreaterThanOrEqual(12);
  const entries = await page.evaluate(() => (window as any).rudiment.audioDiagnostics().metronomeClickSchedule);
  for (const entry of entries.filter((entry: any) => entry.beat >= 4)) {
    const quiet = Math.floor(entry.beat / 4) % 4 >= 2;
    expect(entry.quiet, `beat ${entry.beat} quiet flag`).toBe(quiet);
  }
  await page.evaluate(() => (window as any).rudiment.stopAudio());
});

test('choosing a gap preset while disabled seeds an audible cycle and exposes aria-pressed', async ({ page }) => {
  await page.goto('/');
  const popover = await openGapSection(page);
  const preset = popover.getByRole('button', { name: '2/2', exact: true });
  const other = popover.getByRole('button', { name: '4/2', exact: true });
  await expect(preset).toHaveAttribute('aria-pressed', 'false');
  await preset.click();
  await expect(popover.getByLabel('Repeating quiet bars')).toBeChecked();
  await expect(preset).toHaveAttribute('aria-pressed', 'true');
  await expect(other).toHaveAttribute('aria-pressed', 'false');
  // Preset-first activation must share the checkbox path's 25% seed rather
  // than starting with the stored 0% volume (a fully silent cycle).
  await expect(popover.getByLabel('Quiet bar click volume')).toHaveValue('0.25');
});

test('re-enabling restores the configured cycle including an explicit 0% volume', async ({ page }) => {
  // Round-2 review finding: disabling then re-enabling must not bump a
  // deliberately configured fully-silent quiet volume back to 25%.
  await page.goto('/');
  const popover = await openGapSection(page);
  await popover.getByLabel('Repeating quiet bars').check();
  await popover.getByRole('button', { name: '1/3', exact: true }).click();
  await popover.getByLabel('Quiet bar click volume').fill('0');
  await popover.getByLabel('Repeating quiet bars').uncheck();
  await popover.getByLabel('Repeating quiet bars').check();
  // The configured cycle (1/3 at 0%) survives the toggle round-trip.
  await expect(popover.getByRole('button', { name: '1/3', exact: true })).toHaveAttribute('aria-pressed', 'true');
  await expect(popover.getByLabel('Quiet bar click volume')).toHaveValue('0');
  // Disable again for the runtime contract below.
  await popover.getByLabel('Repeating quiet bars').uncheck();
  await closePopover(page);
  // The runtime contract: starting while disabled schedules no quiet
  // clicks at all — the click stays at full mix level for the whole run.
  await page.locator('#visual-metronome').click();
  await page.locator('#metronome-popover').getByLabel('Tempo in BPM').fill('240');
  await closePopover(page);
  await page.getByRole('button', { name: /Start practice/ }).click();
  await expect.poll(() => page.evaluate(() => (window as any).rudiment.audioDiagnostics().activeRun)).toBe(true);
  await expect
    .poll(
      () =>
        page.evaluate(() => {
          const entries = (window as any).rudiment
            .audioDiagnostics()
            .metronomeClickSchedule.filter((entry: any) => entry.beat >= 4);
          return entries.length;
        }),
      { timeout: 10_000 },
    )
    .toBeGreaterThanOrEqual(8);
  const quietCount = await page.evaluate(
    () => (window as any).rudiment.audioDiagnostics().metronomeClickSchedule.filter((entry: any) => entry.quiet).length,
  );
  expect(quietCount, 'a disabled cycle schedules no quiet clicks').toBe(0);
  // The explicit disable survives a reload (clamped must not resurrect it).
  await page.evaluate(() => (window as any).rudiment.stopAudio());
  await page.reload();
  const reloaded = await openGapSection(page);
  await expect(reloaded.getByLabel('Repeating quiet bars')).not.toBeChecked();
  await closePopover(page);
});

test('gap settings persist and reload', async ({ page }) => {
  await page.goto('/');
  const popover = await openGapSection(page);
  await popover.getByLabel('Repeating quiet bars').check();
  await popover.getByRole('button', { name: '1/3', exact: true }).click();
  await popover.getByLabel('Quiet bar click volume').fill('0.15');
  await popover.getByLabel('Hide visual timing in quiet bars').check();
  await closePopover(page);
  await page.waitForTimeout(400);
  await page.reload();
  const reloaded = await openGapSection(page);
  await expect(reloaded.getByLabel('Repeating quiet bars')).toBeChecked();
  await expect(reloaded.getByLabel('Quiet bar click volume')).toHaveValue('0.15');
  await expect(reloaded.getByLabel('Hide visual timing in quiet bars')).toBeChecked();
  await expect(reloaded.getByRole('button', { name: '1/3', exact: true })).toHaveClass(/selected/);
  await closePopover(page);
});

test('a malformed saved gap field keeps valid settings beside it', async ({ page }) => {
  await page.goto('/__settings-persistence-seed');
  await page.evaluate(async () => {
    await new Promise<void>((resolve, reject) => {
      const request = indexedDB.open('rudiment', 2);
      request.onupgradeneeded = () => {
        const db = request.result;
        if (!db.objectStoreNames.contains('sessions')) db.createObjectStore('sessions', { keyPath: 'id' });
        if (!db.objectStoreNames.contains('settings')) db.createObjectStore('settings', { keyPath: 'key' });
        if (!db.objectStoreNames.contains('imports')) db.createObjectStore('imports', { keyPath: 'hash' });
        if (!db.objectStoreNames.contains('profiles')) db.createObjectStore('profiles', { keyPath: 'id' });
      };
      request.onerror = () => reject(request.error);
      request.onsuccess = () => {
        const db = request.result;
        const tx = db.transaction(['settings'], 'readwrite');
        tx.objectStore('settings').put({
          key: 'app',
          value: { bpm: 111, gap: 'not-a-cycle' },
        });
        tx.oncomplete = () => {
          db.close();
          resolve();
        };
        tx.onerror = () => reject(tx.error);
      };
    });
  });
  await page.goto('/');
  await page.locator('#visual-metronome').click();
  await expect(page.locator('#metronome-popover').getByLabel('Tempo in BPM')).toHaveValue('111');
  // The rejected field reads as the disabled default and the autosave
  // rewrite keeps the valid siblings.
  await expect(page.locator('#metronome-popover').getByLabel('Repeating quiet bars')).not.toBeChecked();
  await expect
    .poll(
      async () =>
        (
          await page.evaluate(async () => {
            const request = indexedDB.open('rudiment');
            return new Promise<Record<string, unknown> | null>((resolve) => {
              request.onsuccess = () => {
                const tx = request.result.transaction('settings', 'readonly');
                const read = tx.objectStore('settings').get('app');
                read.onsuccess = () => resolve((read.result as { value?: Record<string, unknown> })?.value ?? null);
              };
            });
          })
        )?.bpm,
    )
    .toBe(111);
});

test('repeat-until-good advances the gap cycle across passed bars and retries', async ({ page }) => {
  // Review finding: the passed-bar advance must not add to the carry (the
  // timeline already advanced), while every failed retry re-performs the
  // same timeline bar and must. With a 1/1 gap the phases alternate per
  // executed bar, so each branch is observable: bar 1 TRY 1 fails (executed
  // 0, audible); its retry (executed 1) is quiet and is struck through; bar
  // 2 then launches at timeline bar 1 with carry 1 -> executed 2, AUDIBLE
  // (with the blocking bug the extra increment made it executed 3, quiet);
  // its own retry accumulates to executed 3 -> quiet.
  await page.goto('/');
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '0');
  await page.getByLabel('Repeat bar until Good').check();
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await page.locator('#visual-metronome').click();
  const popover = page.locator('#metronome-popover');
  await popover.locator('.metronome-gap > summary').click();
  // A 1/1 cycle (alternating phases) via the custom counts: check first
  // (seeds the audible default), then set both counts to 1.
  await popover.getByLabel('Repeating quiet bars').check();
  await popover.getByLabel('Audible bars in the gap cycle').fill('1');
  await popover.getByLabel('Quiet bars in the gap cycle').fill('1');
  await popover.getByLabel('Quiet bar click volume').fill('0.25');
  await closePopover(page);
  await page.locator('#visual-metronome').click();
  await page.locator('#metronome-popover').getByLabel('Tempo in BPM').fill('240');
  await closePopover(page);

  // Let bar 1 TRY 1 fail, then pass it on the retry with real hits (same
  // pattern as the repeat-until-good spec).
  await installRepeatBarRetryHits(page);
  await page.getByRole('button', { name: /Start practice/ }).click();

  // Bar 2 begins at timeline bar 1 with carry 1: executed 2 -> AUDIBLE.
  // With the blocking bug the pass incremented the carry again, making
  // bar 2 quiet (executed 3).
  await expect(page.getByText(/BAR 2 \/ 4 · TRY 1/)).toBeVisible({ timeout: 6_000 });
  await expect
    .poll(
      () =>
        page.evaluate(() => {
          const d = (window as any).rudiment.audioDiagnostics();
          const bar2 = d.metronomeClickSchedule.filter((entry: any) => entry.beat >= 4 && entry.beat < 8);
          return bar2.length >= 4 ? bar2.every((entry: any) => !entry.quiet) : null;
        }),
      { timeout: 6_000 },
    )
    .toBe(true);
  // Let bar 2 fail (no hits): its retry re-performs the same timeline bar,
  // so the carry accumulates to executed 3 -> quiet.
  await expect(page.getByText(/BAR 2 \/ 4 · TRY 2/)).toBeVisible({ timeout: 4_000 });
  await expect
    .poll(
      () =>
        page.evaluate(() => {
          const d = (window as any).rudiment.audioDiagnostics();
          const bar2 = d.metronomeClickSchedule.filter((entry: any) => entry.beat >= 4 && entry.beat < 8);
          return bar2.length >= 8 ? bar2.slice(4).every((entry: any) => entry.quiet) : null;
        }),
      { timeout: 6_000 },
    )
    .toBe(true);
  await page.evaluate(() => (window as any).rudiment.stopAudio());
});

test('the gap section stays reachable in the compact popover', async ({ page }) => {
  await page.setViewportSize({ width: 844, height: 390 });
  await page.goto('/');
  await page.locator('#visual-metronome').click();
  const popover = page.locator('#metronome-popover');
  await expect(popover).toHaveClass(/metronome-compact/);
  const gapSummary = popover.locator('.metronome-gap > summary');
  await expect(gapSummary).toBeVisible();
  await gapSummary.click();
  await popover.getByLabel('Repeating quiet bars').check();
  const bounds = await popover.evaluate((element: HTMLElement) => {
    const box = element.getBoundingClientRect();
    return {
      fits: box.top >= 0 && box.bottom <= window.innerHeight,
      scrolls: element.scrollHeight > element.clientHeight,
    };
  });
  expect(bounds.fits, 'expanded gap section stays inside the viewport').toBe(true);
  expect(bounds.scrolls, 'expanded gap section scrolls inside the popover').toBe(true);
});
