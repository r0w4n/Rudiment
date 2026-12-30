// Split from rudiment.spec.ts by feature area (issue 461).
import { test, expect, setCountIn } from './fixtures';
import { selectLoops, setTempo } from './rudiment-helpers';

test('tempo changes pause and retime the transport on explicit resume', async ({ page }) => {
  await page.addInitScript(() => {
    const originalStart = AudioBufferSourceNode.prototype.start;
    (window as any).__metronomeClickTimes = [];
    AudioBufferSourceNode.prototype.start = function (...args) {
      const name = (window as any).rudiment?.identifyMetronomeBuffer(this.buffer);
      if (name) (window as any).__metronomeClickTimes.push({ name, time: args[0] ?? 0 });
      return originalStart.apply(this, args);
    };
  });
  await page.goto('/');
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '0');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await page.getByRole('button', { name: /Start practice/ }).click();
  await expect.poll(() => page.evaluate(() => (window as any).__metronomeClickTimes.length)).toBeGreaterThanOrEqual(2);
  const clickCount = await page.evaluate(() => (window as any).__metronomeClickTimes.length);
  const before = await page.evaluate(() => (window as any).rudiment.audioDiagnostics());
  await setTempo(page, '120');
  await expect(page.getByRole('button', { name: 'Resume' })).toBeVisible();
  const paused = await page.evaluate(() => (window as any).rudiment.audioDiagnostics());
  expect(paused.currentBeat).toBeGreaterThanOrEqual(before.currentBeat);
  expect(paused.activeRun).toBe(false);
  await page.getByRole('button', { name: 'Resume' }).click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await expect
    .poll(() => page.evaluate(() => (window as any).rudiment.audioDiagnostics().transportBpm))
    .toBeCloseTo(120, 0);
  await expect
    .poll(() => page.evaluate(() => (window as any).__metronomeClickTimes.length))
    .toBeGreaterThanOrEqual(clickCount + 5);
  const after = await page.evaluate(() => (window as any).rudiment.audioDiagnostics());
  expect(after.currentBeat).toBeGreaterThan(paused.currentBeat);
  const clickTimes = await page.evaluate(() =>
    (window as any).__metronomeClickTimes.map((click: { time: number }) => click.time),
  );
  for (let index = clickTimes.length - 3; index < clickTimes.length; index++) {
    expect(clickTimes[index] - clickTimes[index - 1]).toBeCloseTo(0.5, 1);
  }
  await page.getByRole('button', { name: /Restart/ }).click();
});

test('BPM can be replaced directly without partial values being clamped mid-entry', async ({ page }) => {
  await page.goto('/');
  await page.locator('#visual-metronome').click();
  const tempo = page.locator('#metronome-popover').getByLabel('Tempo in BPM');

  await tempo.click();
  await page.keyboard.type('120');
  await expect(tempo).toHaveValue('120');

  await page.locator('#metronome-popover .bar-selection-popover-head strong').click();
  await tempo.click();
  await page.keyboard.type('12');
  await expect(tempo).toHaveValue('12');
  await page.keyboard.type('0');
  await expect(tempo).toHaveValue('120');

  await page.locator('#metronome-popover .bar-selection-popover-head strong').click();
  await tempo.click();
  await page.keyboard.type('999');
  await expect(tempo).toHaveValue('999');
  await page.locator('#metronome-popover .bar-selection-popover-head strong').click();
  await expect(tempo).toHaveValue('250');

  await tempo.click();
  await page.keyboard.type('90');
  await expect(tempo).toHaveValue('90');
  await tempo.press('ArrowUp');
  await expect(tempo).toHaveValue('91');
});

test('visual metronome pulses from the audible transport clock and marks the downbeat', async ({ page }) => {
  await page.addInitScript(() => {
    (window as any).__RUDIMENT_PERF__ = true;
  });
  await page.goto('/');
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '0');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await page.evaluate(() => {
    const root = document.querySelector('#visual-metronome')!;
    (window as any).__visualPulses = [];
    new MutationObserver(() => {
      if (root.getAttribute('data-scheduled-at')) {
        (window as any).__visualPulses.push({
          scheduled: Number(root.getAttribute('data-scheduled-at')),
          observed: performance.now(),
        });
      }
    }).observe(root, { attributes: true, attributeFilter: ['data-pulse'] });
  });
  await page.getByRole('button', { name: /Start practice/ }).click();
  const visual = page.locator('#visual-metronome');
  await expect(visual).toHaveClass(/active/);
  await expect.poll(() => page.evaluate(() => (window as any).__visualPulses.length)).toBeGreaterThanOrEqual(2);
  const pulses = await page.evaluate(
    () => (window as any).__visualPulses as Array<{ scheduled: number; observed: number }>,
  );
  expect(Math.abs(pulses[0].observed - pulses[0].scheduled)).toBeLessThan(40);
  expect(Math.abs(pulses[1].observed - pulses[1].scheduled)).toBeLessThan(40);
  await expect(visual).toHaveAttribute('aria-label', /beat [1-4] of 4/);
  await expect(page.locator('.visual-metronome-beats i.current')).toHaveCount(1);
  await page.getByRole('button', { name: /Pause/ }).click();
  await expect(visual).not.toHaveClass(/active/);
  await expect(page.locator('.visual-metronome-label')).toHaveText('60 BPM');
});

test('pausing during count-in resumes the remaining count-in', async ({ page }) => {
  await page.goto('/');
  await setTempo(page, '240');
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '2');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await page.getByRole('button', { name: /Start practice/ }).click();

  const currentBeat = () => page.evaluate(() => (window as any).rudiment.audioDiagnostics().currentBeat as number);
  await expect.poll(() => page.evaluate(() => (window as any).rudiment.audioDiagnostics().activeRun)).toBe(true);
  await expect.poll(currentBeat).toBeGreaterThan(-7);
  expect(await currentBeat()).toBeLessThan(-1);

  await page.getByRole('button', { name: /Pause/ }).click();
  const pausedBeat = await currentBeat();
  await page.waitForTimeout(200);
  expect(await currentBeat()).toBeCloseTo(pausedBeat, 2);

  await page.getByRole('button', { name: 'Resume' }).click();
  await expect.poll(() => page.evaluate(() => (window as any).rudiment.audioDiagnostics().activeRun)).toBe(true);
  const resumedBeat = await currentBeat();
  expect(resumedBeat).toBeGreaterThanOrEqual(pausedBeat - 0.15);
  expect(resumedBeat).toBeLessThan(pausedBeat + 0.5);
  expect(resumedBeat).toBeLessThan(0);

  await expect.poll(currentBeat).toBeGreaterThan(0);
});

test('sampled metronome uses the accented and regular recordings on the transport grid', async ({ page }) => {
  await page.addInitScript(() => {
    (window as any).__RUDIMENT_PERF__ = true;
    const originalStart = AudioBufferSourceNode.prototype.start;
    const originalOscillator = AudioContext.prototype.createOscillator;
    (window as any).__metronomeSourceEvents = [];
    (window as any).__oscillatorCreations = 0;
    AudioBufferSourceNode.prototype.start = function (...args) {
      if (this.buffer) (window as any).__metronomeSourceEvents.push({ buffer: this.buffer, time: args[0] ?? 0 });
      return originalStart.apply(this, args);
    };
    AudioContext.prototype.createOscillator = function (...args) {
      (window as any).__oscillatorCreations++;
      return originalOscillator.apply(this, args);
    };
  });
  await page.goto('/');
  await setTempo(page, '240');
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '0');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  // Optional runner-contention emulation (issue 266): throttle the page's CPU
  // only for the playback phase, after the settings setup above, mirroring
  // the adaptive-continuity revision. Default QA runs unthrottled.
  const throttleRate = Number(process.env.RUDIMENT_E2E_CPU_THROTTLE_RATE || 0);
  if (throttleRate > 1) {
    const cdp = await page.context().newCDPSession(page);
    await cdp.send('Emulation.setCPUThrottlingRate', { rate: throttleRate });
  }
  const oscillatorBaseline = await page.evaluate(() => (window as any).__oscillatorCreations);
  await page.getByRole('button', { name: /Start practice/ }).click();
  await expect
    .poll(() =>
      page.evaluate(
        () =>
          (window as any).__metronomeSourceEvents.filter((event: any) =>
            (window as any).rudiment.identifyMetronomeBuffer(event.buffer),
          ).length,
      ),
    )
    .toBeGreaterThanOrEqual(8);
  // The bridge schedules the first practice-grid step directly on the audio
  // timeline (immune to main-thread dispatch latency on resume), so
  // AudioBufferSourceNode.start() call order no longer equals audio-time
  // order: the direct step is recorded synchronously while Tone's tick walk
  // dispatches other grid steps later. The assertion is about the musical
  // sequence on the audio timeline, so consume the events in audio-time order.
  const clicks = await page.evaluate(() =>
    ((window as any).__metronomeSourceEvents as Array<{ buffer: AudioBuffer; time: number }>)
      .map((event) => ({ name: (window as any).rudiment.identifyMetronomeBuffer(event.buffer), time: event.time }))
      .filter((event) => event.name)
      .sort((left, right) => left.time - right.time),
  );
  expect(clicks.slice(0, 8).map((click) => click.name)).toEqual([
    'woodblock-accent',
    'woodblock-regular',
    'woodblock-regular',
    'woodblock-regular',
    'woodblock-accent',
    'woodblock-regular',
    'woodblock-regular',
    'woodblock-regular',
  ]);
  for (let index = 1; index < 8; index++) expect(clicks[index].time - clicks[index - 1].time).toBeCloseTo(0.25, 1);
  expect(await page.evaluate(() => (window as any).__oscillatorCreations)).toBe(oscillatorBaseline);
  const scheduling = await page.evaluate(
    () => (window as any).rudiment.performanceDiagnostics().metronome_audio_scheduling_ms as number[],
  );
  expect(scheduling.length).toBeGreaterThanOrEqual(8);
  const orderedScheduling = [...scheduling].sort((left, right) => left - right);
  expect(orderedScheduling[Math.floor(orderedScheduling.length / 2)]).toBeLessThan(2);
  expect(Math.max(...scheduling)).toBeLessThan(10);
  // The pause must land in an accent-expected window so the first resumed
  // click exercises the accent path (issue 266): the historical failure was
  // exactly "expected woodblock-accent, received woodblock-regular", and the
  // former beat-8 anchor always let the pause land at ceil 9-11, so the
  // accent expectation (resumedStep % 4 === 0) was practically unreachable
  // in the mandatory gate. Anchoring just past beat 11 pins ceil(paused
  // beat) to 12 (12 % 4 === 0 → accent) while still leaving the four
  // scheduled grid steps 12..15 for the resumed run, and it cannot
  // undershoot because the pause only happens after the observed beat has
  // already passed 11.05. The post-resume four-click poll rejects an
  // overshoot past 12: beat 13 or later leaves fewer than four scheduled
  // steps (13..15), so a late pause fails loudly instead of silently
  // skipping the accent case. The anchor cannot pass vacuously because the
  // initial eight-click poll above already proves the grid is audible.
  // The pause is triggered from the page's own animation-frame loop instead
  // of a Playwright round trip (issue 266): under runner contention a
  // cross-process click (even actionability-free dispatchEvent) can land
  // several beats after the observed anchor and overshoot the accent window
  // - observed under CPU throttling, where late pauses at ceil 13 left only
  // three scheduled steps and failed the four-click poll below. Clicking the
  // real Pause button from inside the frame that first observes beat 11.05
  // pins the landing to one frame past the threshold (at most ~0.25 beat
  // even at 4x throttling), so the accent window is a contract rather than a
  // cross-process latency race.
  await page
    .evaluate(
      () =>
        new Promise<boolean>((resolve) => {
          const attemptPause = () => {
            const diagnostics = (
              window as unknown as { rudiment: { audioDiagnostics(): { activeRun: boolean; currentBeat: number } } }
            ).rudiment.audioDiagnostics();
            if (!diagnostics.activeRun) {
              resolve(false);
              return;
            }
            if (diagnostics.currentBeat < 11.05) {
              requestAnimationFrame(attemptPause);
              return;
            }
            const pauseButton = document.querySelector<HTMLButtonElement>('button[aria-label="Pause"]');
            if (!pauseButton) {
              resolve(false);
              return;
            }
            pauseButton.click();
            resolve(true);
          };
          requestAnimationFrame(attemptPause);
        }),
    )
    .then((anchored) => {
      if (!anchored)
        throw new Error('The pause could not anchor in the accent window (run ended or Pause button missing)');
    });
  // The paused beat must be the settled position the resume path reuses, not
  // a live transport read that races the pause landing on slow or loaded
  // runners (the click can resolve before the renderer applies the pause, so
  // currentBeat would still advance and ceil() could land a step early).
  // activeRun is cleared last in the bridge's stop(), so observing it false
  // means the pause fully landed and lastBeat is final.
  await expect.poll(() => page.evaluate(() => !(window as any).rudiment.audioDiagnostics().activeRun)).toBe(true);
  const paused = await page.evaluate(() => (window as any).rudiment.audioDiagnostics());
  expect(paused.scheduledVoices).toBe(0);
  await page.evaluate(() => ((window as any).__metronomeSourceEvents = []));
  await page.getByRole('button', { name: /Resume/ }).click();
  await expect
    .poll(() =>
      page.evaluate(
        () =>
          (window as any).__metronomeSourceEvents.filter((event: any) =>
            (window as any).rudiment.identifyMetronomeBuffer(event.buffer),
          ).length,
      ),
    )
    .toBeGreaterThanOrEqual(4);
  const resumed = await page.evaluate(() =>
    ((window as any).__metronomeSourceEvents as Array<{ buffer: AudioBuffer; time: number }>)
      .map((event) => ({ name: (window as any).rudiment.identifyMetronomeBuffer(event.buffer), time: event.time }))
      .filter((event) => event.name)
      .sort((left, right) => left.time - right.time),
  );
  const resumedStep = Math.ceil(paused.currentBeat);
  // The accent window is a contract, not a hope (issue 266): the anchor
  // above cannot undershoot beat 11.05 and the four-click poll below cannot
  // pass once the pause lands past 12, so the pause is pinned to the (11,12]
  // window and the first resumed click must be the accent sample - exactly
  // the sample mismatch reported by the historical run.
  expect(resumedStep % 4).toBe(0);
  expect(resumed[0].name).toBe('woodblock-accent');
  // The whole resumed grid keeps the transport accent pattern and spacing
  // (issue 266): the remaining steps continue the 4/4 pattern (accent on
  // every fourth beat, regular in between) at the 0.25 s grid spacing of
  // 240 BPM, ordered by their audio-timeline times because the resumed
  // first step is scheduled directly while Tone's tick walk dispatches the
  // later steps.
  const expectedResumed = [0, 1, 2, 3].map((step) =>
    (resumedStep + step) % 4 === 0 ? 'woodblock-accent' : 'woodblock-regular',
  );
  expect(resumed.map((click) => click.name)).toEqual(expectedResumed);
  for (let index = 1; index < resumed.length; index++)
    expect(resumed[index].time - resumed[index - 1].time).toBeCloseTo(0.25, 1);
});

test('pause/resume keeps the accent grid across exact and near beat boundaries', async ({ page }) => {
  // Issue 266 acceptance criteria (issue 267 review): the mandatory test
  // above pins the pause to the single (11,12] window, so the resume
  // arithmetic ceil(settled beat) was only ever exercised at one accent
  // step. These anchors straddle the exact beat-12 boundary (just below it,
  // effectively at it, just past it) and walk the following steps, so both
  // sides of an integer boundary and the regular steps that follow are
  // covered in the mandatory gate. The expected first resumed click is
  // derived from the settled paused beat exactly as the bridge computes the
  // resume anchor, so a divergence between the settled transport position,
  // the exact integer boundary and the scheduler's first resumed source
  // fails here exactly as it did in the historical run - the expected
  // sample is never relaxed to match a defect. Two loops keep at least four
  // scheduled grid steps available after every anchor.
  test.setTimeout(150_000);
  await page.addInitScript(() => {
    (window as any).__RUDIMENT_PERF__ = true;
    const originalStart = AudioBufferSourceNode.prototype.start;
    (window as any).__metronomeSourceEvents = [];
    AudioBufferSourceNode.prototype.start = function (...args) {
      if (this.buffer) (window as any).__metronomeSourceEvents.push({ buffer: this.buffer, time: args[0] ?? 0 });
      return originalStart.apply(this, args);
    };
  });
  await page.goto('/');
  await setTempo(page, '240');
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '0');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await selectLoops(page, '2');
  // Optional runner-contention emulation, mirroring the sampled-metronome
  // test above: throttle only during playback, after the settings setup.
  const throttleRate = Number(process.env.RUDIMENT_E2E_CPU_THROTTLE_RATE || 0);
  if (throttleRate > 1) {
    const cdp = await page.context().newCDPSession(page);
    await cdp.send('Emulation.setCPUThrottlingRate', { rate: throttleRate });
  }
  const anchors = [11.95, 12.0, 12.05, 13.05, 14.05];
  for (const [index, anchor] of anchors.entries()) {
    if (index === 0) await page.getByRole('button', { name: /Start practice/ }).click();
    await expect.poll(() => page.evaluate(() => (window as any).rudiment.audioDiagnostics().activeRun)).toBe(true);
    // The pause is triggered from the page's own animation-frame loop
    // instead of a Playwright round trip, mirroring the sampled-metronome
    // test above: a cross-process click can land several beats after the
    // observed anchor under runner contention.
    const landed = await page.evaluate(
      (threshold) =>
        new Promise<boolean>((resolve) => {
          const attemptPause = () => {
            const diagnostics = (
              window as unknown as { rudiment: { audioDiagnostics(): { activeRun: boolean; currentBeat: number } } }
            ).rudiment.audioDiagnostics();
            if (!diagnostics.activeRun) {
              resolve(false);
              return;
            }
            if (diagnostics.currentBeat < threshold) {
              requestAnimationFrame(attemptPause);
              return;
            }
            const pauseButton = document.querySelector<HTMLButtonElement>('button[aria-label="Pause"]');
            if (!pauseButton) {
              resolve(false);
              return;
            }
            pauseButton.click();
            resolve(true);
          };
          requestAnimationFrame(attemptPause);
        }),
      anchor,
    );
    if (!landed) throw new Error(`The pause could not anchor past beat ${anchor} (run ended or Pause button missing)`);
    // The settled position the resume path reuses: activeRun is cleared
    // last in the bridge's stop(), so observing it false means lastBeat is
    // final (same contract as the sampled-metronome test above).
    await expect.poll(() => page.evaluate(() => !(window as any).rudiment.audioDiagnostics().activeRun)).toBe(true);
    const paused = await page.evaluate(() => (window as any).rudiment.audioDiagnostics());
    expect(paused.scheduledVoices).toBe(0);
    await page.evaluate(() => {
      (window as any).__metronomeSourceEvents = [];
    });
    await page.getByRole('button', { name: /Resume/ }).click();
    await expect
      .poll(() =>
        page.evaluate(
          () =>
            (window as any).__metronomeSourceEvents.filter((event: any) =>
              (window as any).rudiment.identifyMetronomeBuffer(event.buffer),
            ).length,
        ),
      )
      .toBeGreaterThanOrEqual(4);
    const resumed = await page.evaluate(() =>
      ((window as any).__metronomeSourceEvents as Array<{ buffer: AudioBuffer; time: number }>)
        .map((event) => ({ name: (window as any).rudiment.identifyMetronomeBuffer(event.buffer), time: event.time }))
        .filter((event) => event.name)
        .sort((left, right) => left.time - right.time),
    );
    const resumedStep = Math.ceil(paused.currentBeat);
    const expectedResumed = [0, 1, 2, 3].map((step) =>
      (resumedStep + step) % 4 === 0 ? 'woodblock-accent' : 'woodblock-regular',
    );
    expect(
      resumed.slice(0, 4).map((click) => click.name),
      `anchor ${anchor}: paused beat ${paused.currentBeat} resumed at step ${resumedStep}`,
    ).toEqual(expectedResumed);
    for (let index = 1; index < resumed.length; index++)
      expect(resumed[index].time - resumed[index - 1].time).toBeCloseTo(0.25, 1);
    if (index < anchors.length - 1) {
      // Restart begins a fresh run immediately (reset_for_restart plus
      // start_for_restart keep the run active from beat 0), so the next
      // anchor does not need another Start click and must not wait for the
      // run to stop.
      await page.getByRole('button', { name: 'Restart practice' }).click();
    }
  }
});

test('three-beat count-in and preset changes select the matching VCSL samples', async ({ page }) => {
  await page.addInitScript(() => {
    const originalStart = AudioBufferSourceNode.prototype.start;
    (window as any).__metronomeSourceEvents = [];
    AudioBufferSourceNode.prototype.start = function (...args) {
      if (this.buffer) (window as any).__metronomeSourceEvents.push({ buffer: this.buffer, time: args[0] ?? 0 });
      return originalStart.apply(this, args);
    };
  });
  await page.goto('/');
  await page.getByRole('button', { name: /Start practice/ }).click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await page.locator('#visual-metronome').click();
  for (const [value, accentName] of [
    ['crisp', 'click-accent'],
    ['cowbell', 'cowbell-accent'],
  ] as const) {
    await page.locator('#metronome-popover').getByLabel('Click timbre').selectOption(value);
    await page.evaluate(async (presetValue) => {
      await (window as any).rudiment.ensureAudio();
      await (window as any).rudiment.previewClick(presetValue, true);
      await (window as any).rudiment.previewClick(presetValue, false);
    }, value);
    const previews = await page.evaluate(() =>
      ((window as any).__metronomeSourceEvents as Array<{ buffer: AudioBuffer }>)
        .map((event) => (window as any).rudiment.identifyMetronomeBuffer(event.buffer))
        .filter(Boolean),
    );
    expect(previews.slice(-2)).toEqual([accentName, accentName.replace('accent', 'regular')]);
  }
  await page.getByLabel('Close metronome settings').click();
  await page.evaluate(() => {
    (window as any).rudiment.stopAudio();
    (window as any).__metronomeSourceEvents = [];
  });
  await page.evaluate(async () => {
    await (window as any).rudiment.startAudio(
      {
        bpm: 240,
        sourceBpm: 240,
        tempoMap: [],
        countInBars: 1,
        meter: 3,
        totalBeats: 9,
        offsetBeat: 0,
        exerciseBeats: 9,
        displayRangeStart: 0,
        displayRangeBeats: 9,
        subdivision: 1,
        metronome: true,
        timbre: 'cowbell',
        referenceNotes: [],
      },
      () => {},
      () => {},
    );
  });
  await expect
    .poll(() =>
      page.evaluate(
        () =>
          (window as any).__metronomeSourceEvents.filter((event: any) =>
            (window as any).rudiment.identifyMetronomeBuffer(event.buffer),
          ).length,
      ),
    )
    .toBeGreaterThanOrEqual(8);
  // Same audio-time ordering as above: the direct first practice-grid step
  // is recorded synchronously, before the count-in steps the Tone tick walk
  // dispatches, even though it sounds later. Sort by audio time so the
  // sequence and spacing assertions describe the audible click grid.
  const clicks = await page.evaluate(() =>
    ((window as any).__metronomeSourceEvents as Array<{ buffer: AudioBuffer; time: number }>)
      .map((event) => ({ name: (window as any).rudiment.identifyMetronomeBuffer(event.buffer), time: event.time }))
      .filter((event) => event.name)
      .sort((left, right) => left.time - right.time),
  );
  expect(clicks.slice(0, 8).map((click) => click.name)).toEqual([
    'cowbell-accent',
    'cowbell-regular',
    'cowbell-regular',
    'cowbell-accent',
    'cowbell-regular',
    'cowbell-regular',
    'cowbell-accent',
    'cowbell-regular',
  ]);
  for (let index = 1; index < 8; index++) expect(clicks[index].time - clicks[index - 1].time).toBeCloseTo(0.25, 1);
  await page.evaluate(() => (window as any).rudiment.stopAudio());
  expect((await page.evaluate(() => (window as any).rudiment.audioDiagnostics())).scheduledVoices).toBe(0);
});

test('a missing selected metronome recording reports an explicit playback error', async ({ page }) => {
  await page.route('**/audio/cowbell-accent.wav', (route) => route.abort());
  await page.goto('/');
  await page.locator('#visual-metronome').click();
  await page.locator('#metronome-popover').getByLabel('Click timbre').selectOption('cowbell');
  await page.locator('#metronome-popover').getByRole('button', { name: 'Preview' }).click();
  await expect(page.locator('#metronome-popover .metronome-preview-error')).toContainText('Metronome preview failed');
  await page.getByLabel('Close metronome settings').click();
  await page.getByRole('button', { name: /Start practice/ }).click();
  await expect(page.locator('.error-row')).toContainText('Unable to load metronome samples');
  const diagnostics = await page.evaluate(() => (window as any).rudiment.audioDiagnostics());
  expect(diagnostics.metronomeSampleErrors['cowbell-accent']).toContain('Failed to fetch');
});

test('navigation and configuration controls pause an active practice without resetting it', async ({ page }) => {
  await page.goto('/');
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '0');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await page.getByRole('button', { name: /Start practice/ }).click();
  await expect
    .poll(() => page.evaluate(() => (window as any).rudiment.audioDiagnostics().currentBeat))
    .toBeGreaterThan(0.1);
  await page.keyboard.press('j');
  const feedback = page.locator('.score-note[data-judgement], .unmatched-hit-marker').first();
  await expect(feedback).toBeVisible();
  await page.getByRole('button', { name: 'Open settings' }).click();
  await expect(page.getByRole('button', { name: 'Resume' })).toBeVisible();
  const paused = await page.evaluate(() => (window as any).rudiment.audioDiagnostics().currentBeat);
  await expect(feedback).toBeVisible();
  await page.waitForTimeout(200);
  expect(await page.evaluate(() => (window as any).rudiment.audioDiagnostics().currentBeat)).toBe(paused);
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await expect(page.getByRole('button', { name: 'Resume' })).toBeVisible();
  await page.getByRole('button', { name: 'Resume' }).click();
  await expect(page.getByRole('button', { name: 'Pause' })).toBeVisible();
  await page.getByRole('button', { name: /Exercise library/ }).click();
  await expect(page.getByRole('button', { name: 'Resume' })).toBeVisible();
  await expect(page.getByRole('dialog', { name: 'Exercise library' })).toBeVisible();
});

test('Enter commits and clamps tempo without starting or resuming playback', async ({ page }) => {
  await page.goto('/');
  await page.locator('#visual-metronome').click();
  const tempo = page.locator('#metronome-popover').getByLabel('Tempo in BPM');
  await tempo.fill('300');
  await tempo.press('Enter');
  await expect(tempo).toHaveValue('250');
  await expect(page.getByRole('button', { name: /Start performance/ })).toBeVisible();
  await page.getByLabel('Close metronome settings').click();
  await page.getByRole('button', { name: /Start performance/ }).click();
  await expect(page.getByRole('button', { name: 'Pause' })).toBeVisible();
  await page.locator('#visual-metronome').click();
  await expect(page.getByRole('button', { name: 'Resume' })).toBeVisible();
  await tempo.fill('125');
  await tempo.press('Enter');
  await expect(tempo).toHaveValue('125');
  await page.getByLabel('Close metronome settings').click();
  await expect(page.getByRole('button', { name: 'Resume' })).toBeVisible();
  expect(await page.evaluate(() => (window as any).rudiment.audioDiagnostics().activeRun)).toBe(false);
});
