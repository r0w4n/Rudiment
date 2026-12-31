import { test, expect, setCountIn } from './fixtures';

// Regression tests for the visual metronome's beat-time correctness:
// - the beat-dot pulses must arm exactly on integer beats (subdivision
//   steps used to re-seek the same dot's pulse, sliding it up to three
//   quarters of a beat late at sixteenth-note subdivision);
// - the current-dot highlight must be pre-armed on the animation timeline
//   at the scheduled beat instead of toggled at frame time;
// - the first exercise bar's downbeat must light the accent dot when a
//   count-in precedes it (issue 268: the pre-armed first grid step collided
//   with the count-in's later arms for the same dot, erasing the highlight);
// - the BPM label keeps its active colour through count-in AND playback
//   while the metronome stays enabled;
// - pausing freezes the currently illuminated beat light instead of
//   clearing it, and an explicit stop still clears it.

async function startPractice(page: any, options: { subdivision?: string; bpm?: string; countIn?: string } = {}) {
  await page.goto('/');
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, options.countIn ?? '0');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await page.locator('#visual-metronome').click();
  if (options.bpm) {
    await page.locator('#metronome-popover').getByLabel('Tempo in BPM').fill(options.bpm);
  }
  if (options.subdivision) {
    await page.locator('#metronome-popover').getByLabel('Subdivision').selectOption(options.subdivision);
  }
  await page.getByLabel('Close metronome settings').click();
  await page.getByRole('button', { name: /Start practice/ }).click();
}

// Browser-side snapshot of the currently lit dot, inlined into evaluate()
// calls (test-side helpers are not serialised into the page context).
const readLitIndex =
  "[...document.querySelectorAll('#visual-metronome .visual-metronome-beats i')]" +
  ".findIndex(dot => dot.classList.contains('current'))";

test('beat glow pulses arm exactly on integer beats under sixteenth subdivision', async ({ page }) => {
  await page.addInitScript(() => {
    (window as any).__RUDIMENT_PERF__ = true;
  });
  await startPractice(page, { bpm: '120', subdivision: '4' });
  const result = await page.evaluate(
    () =>
      new Promise((resolve) => {
        const root = document.querySelector('#visual-metronome') as HTMLElement;
        const steps: Array<[number, number]> = [];
        const observer = new MutationObserver(() => {
          steps.push([Number(root.getAttribute('data-pulse')), Number(root.getAttribute('data-scheduled-at'))]);
        });
        observer.observe(root, { attributes: true, attributeFilter: ['data-pulse'] });
        const readPulses = () => {
          const dots = [...root.querySelectorAll('.visual-metronome-beats i')] as (HTMLElement & {
            firstElementChild: (Element & { glowAnimation?: Animation }) | null;
          })[];
          return dots.map((dot) => {
            const start = dot.firstElementChild?.glowAnimation?.startTime ?? null;
            return start === null ? null : Number(start);
          });
        };
        // A pulse is armed with the exact scheduled time of its beat, but
        // that time is only PUBLISHED (as a data-pulse step) when the beat
        // is reached, up to the scheduler look-ahead after this snapshot.
        // Waiting for each arm's own observation - or a later observed
        // beat proving the arm was off-grid - keeps the grid-membership
        // assertion below deterministic instead of window-luck
        // (issue #834: an unobserved arm once fell back to the modulo
        // grid, 1.016 ms off from transport tick rounding). The wait is
        // bounded by the schedule itself: the pending observation fires
        // at its scheduled time while the run is live, and a torn-down
        // metronome (null animations) settles immediately.
        const settled = (pulses: Array<number | null>) => {
          const beats = steps.filter(([step]) => step % 4 === 0).map(([, at]) => at);
          const latest = beats.length > 0 ? Math.max(...beats) : Number.NEGATIVE_INFINITY;
          return pulses.every((start) => start === null || beats.includes(start) || latest > start);
        };
        setTimeout(() => {
          const finish = () => {
            observer.disconnect();
            resolve({ steps, pulses: readPulses() });
          };
          const poll = () => {
            const pulses = readPulses();
            if (settled(pulses)) {
              finish();
              return;
            }
            requestAnimationFrame(poll);
          };
          poll();
        }, 2400);
      }),
  );
  const { steps, pulses } = result as { steps: Array<[number, number]>; pulses: Array<number | null> };
  expect(steps.length).toBeGreaterThan(8);
  expect(pulses.some((start) => start !== null)).toBe(true);
  // Compare each arm directly with the scheduled beat times: membership in
  // the scheduled grid is exact and independent of callback jitter, and
  // only integer beats are eligible, so an off-beat arm still fails.
  const subdivision = 4;
  const beatTimes = steps.filter(([step]) => step % subdivision === 0).map(([, at]) => at);
  expect(beatTimes.length).toBeGreaterThan(3);
  // Each pulse is armed with the exact scheduled performance time of its
  // beat, and the settle wait above proves that time was published, so
  // membership in the recorded grid is exact: an off-beat arm (the
  // regression this spec guards) never appears in the integer-beat record
  // and fails here directly, with no period estimation to mask it.
  for (const startTime of pulses) {
    if (startTime === null) continue;
    const phaseError = Math.min(...beatTimes.map((at) => Math.abs(startTime - at)));
    expect(phaseError, `pulse armed at ${startTime} must coincide with a scheduled beat`).toBeLessThanOrEqual(0.000001);
  }
});

test('sextuplet clicks advance one click at a time through the count-in seam', async ({ page }) => {
  await page.addInitScript(() => {
    (window as any).__RUDIMENT_PERF__ = true;
  });
  await startPractice(page, { bpm: '120', subdivision: '6', countIn: '1' });
  const steps = await page.evaluate(
    () =>
      new Promise<number[]>((resolve) => {
        const seen: number[] = [];
        const observer = new MutationObserver((records) => {
          // One frame can drain several pending clicks; each write still has its
          // own MutationRecord, so replay the old values instead of reading only
          // the final attribute (which silently lost intermediate steps). Observe
          // the document so a re-rendered trigger cannot silently detach us.
          for (const record of records) {
            if (
              !(record.target instanceof Element) ||
              record.target.id !== 'visual-metronome' ||
              record.oldValue === null
            )
              continue;
            const step = Number(record.oldValue);
            if (Number.isFinite(step) && seen[seen.length - 1] !== step) seen.push(step);
          }
          const current = Number(document.querySelector('#visual-metronome')?.getAttribute('data-pulse'));
          if (Number.isFinite(current) && seen[seen.length - 1] !== current) seen.push(current);
          if (seen.length >= 30) {
            observer.disconnect();
            resolve(seen);
          }
        });
        observer.observe(document.body, {
          subtree: true,
          attributes: true,
          attributeFilter: ['data-pulse'],
          attributeOldValue: true,
        });
      }),
  );
  expect(steps.length).toBeGreaterThanOrEqual(30);
  // Count-in steps are negative, then the exercise starts at zero; every
  // consecutive observation is exactly one sextuplet click later, with no
  // duplicated or skipped step across the seam.
  expect(
    steps.some((step) => step < 0),
    `count-in observed: ${steps.join(',')}`,
  ).toBe(true);
  expect(steps.includes(0), `exercise downbeat observed: ${steps.join(',')}`).toBe(true);
  for (let index = 1; index < steps.length; index++) {
    expect(steps[index], `step ${index} of ${steps.join(',')}`).toBe(steps[index - 1]! + 1);
  }
});

test('sextuplet clicks stay continuous across a loop boundary', async ({ page }) => {
  await page.addInitScript(() => {
    (window as any).__RUDIMENT_PERF__ = true;
  });
  await page.goto('/');
  await page.locator('#loop-control-trigger').click();
  await page.getByRole('button', { name: '2 LOOPS' }).click();
  await page.locator('#visual-metronome').click();
  await page.locator('#metronome-popover').getByLabel('Subdivision').selectOption('6');
  await page.getByLabel('Close metronome settings').click();
  await page.evaluate(() => {
    const log: number[] = [];
    (window as any).__stepLog = log;
    new MutationObserver((records) => {
      for (const record of records) {
        if (!(record.target instanceof Element) || record.target.id !== 'visual-metronome' || record.oldValue === null)
          continue;
        const step = Number(record.oldValue);
        if (Number.isFinite(step) && log[log.length - 1] !== step) log.push(step);
      }
    }).observe(document.body, {
      subtree: true,
      attributes: true,
      attributeFilter: ['data-pulse'],
      attributeOldValue: true,
    });
  });
  await page.getByRole('button', { name: /Start practice/ }).click();
  // One bar of count-in (24 sextuplet clicks) plus the default exercise's
  // first loop (96 clicks): 130 observations cross the loop boundary.
  await page.waitForFunction(() => ((window as any).__stepLog as number[]).length >= 130, undefined, {
    timeout: 25000,
  });
  const steps = await page.evaluate(() => {
    const log = [...((window as any).__stepLog as number[])];
    const current = Number(document.querySelector('#visual-metronome')!.getAttribute('data-pulse'));
    if (Number.isFinite(current) && log[log.length - 1] !== current) log.push(current);
    return log.filter((step, index) => index === 0 || step !== log[index - 1]);
  });
  expect(steps.length).toBeGreaterThanOrEqual(130);
  // Raw +1 continues through negative count-in steps; the bar wrap is the
  // only place the index returns to zero. The transport may restart once with
  // a fresh count-in (a step decrease); any other discontinuity is a skipped
  // or duplicated click and fails.
  const continues = (previous: number, step: number) =>
    step === previous + 1 || (((previous % 24) + 24) % 24 === 23 && step === 0);
  let restarts = 0;
  for (let index = 1; index < steps.length; index++) {
    const previous = steps[index - 1]!;
    const step = steps[index]!;
    if (continues(previous, step)) continue;
    expect(step, `unexpected discontinuity at ${index}: ${previous} -> ${step} in ${steps.join(',')}`).toBeLessThan(
      previous,
    );
    restarts += 1;
  }
  expect(restarts, `restarts in ${steps.join(',')}`).toBeLessThanOrEqual(1);
  // The run continued past one full loop of the four-bar exercise (96 clicks)
  // without a reset, so the loop repetition kept a continuous click grid.
  expect(Math.max(...steps), `max step in ${steps.join(',')}`).toBeGreaterThan(96);
});

test('current-dot highlight is pre-armed at the scheduled beat', async ({ page }) => {
  await page.addInitScript(() => {
    (window as any).__RUDIMENT_PERF__ = true;
  });
  await startPractice(page, { bpm: '120' });
  const result = await page.evaluate(
    () =>
      new Promise((resolve) => {
        const root = document.querySelector('#visual-metronome') as HTMLElement;
        const steps: number[] = [];
        const observer = new MutationObserver(() => {
          steps.push(Number(root.getAttribute('data-scheduled-at')));
        });
        observer.observe(root, { attributes: true, attributeFilter: ['data-pulse'] });
        setTimeout(() => {
          observer.disconnect();
          const dots = [...root.querySelectorAll('.visual-metronome-beats i')] as (HTMLElement & {
            lightAnimation?: Animation;
          })[];
          resolve({
            steps,
            lights: dots.map((dot) => (dot.lightAnimation ? dot.lightAnimation.startTime : null)),
          });
        }, 2400);
      }),
  );
  const { steps, lights } = result as { steps: number[]; lights: Array<number | null> };
  expect(lights.some((start) => start !== null)).toBe(true);
  expect(steps.length).toBeGreaterThan(3);
  // Same scheduled-grid membership as the pulse test: the highlight is armed
  // at the event's own performance time, so no beat-duration estimate (and
  // no accumulated jitter) sits between the two values. Compare modulo the
  // grid period so a highlight armed for the next, not-yet-recorded beat is
  // still recognised; an off-beat arm (for example half a beat late) fails.
  const beatMs = Math.min(
    ...steps
      .slice(1)
      .map((at, index) => at - steps[index]!)
      .filter((delta) => delta > 0),
  );
  for (const startTime of lights) {
    if (startTime === null) continue;
    const phase = Math.min(
      ...steps.map((at) => {
        const delta = Math.abs(startTime - at) % beatMs;
        return Math.min(delta, beatMs - delta);
      }),
    );
    expect(phase, `highlight armed at ${startTime} must coincide with a scheduled beat`).toBeLessThan(0.5);
  }
  // The highlight settles on exactly one dot, as before.
  await expect(page.locator('.visual-metronome-beats i.current')).toHaveCount(1);
});

test('the highlight and its shadow wait for the audible beat', async ({ page }) => {
  await startPractice(page, { bpm: '120' });
  const sample = await page.evaluate(
    () =>
      new Promise<{ early: boolean; lit: boolean }>((resolve) => {
        const root = document.querySelector('#visual-metronome')!;
        const observer = new MutationObserver(() => {
          const dot = root.querySelector<HTMLElement & { lightAnimation?: Animation }>('i.current');
          const start = Number(dot?.lightAnimation?.startTime);
          if (!dot || start - performance.now() < 25) return;
          observer.disconnect();
          const highlight = dot.querySelector('.visual-metronome-highlight');
          const visible = () =>
            getComputedStyle(dot).boxShadow !== 'none' ||
            Boolean(
              highlight &&
              Number(getComputedStyle(highlight).opacity) > 0.01 &&
              getComputedStyle(highlight).boxShadow !== 'none',
            );
          const early = visible();
          setTimeout(() => resolve({ early, lit: visible() }), start - performance.now() + 120);
        });
        observer.observe(root, { subtree: true, attributes: true, attributeFilter: ['class'] });
      }),
  );
  expect(sample).toEqual({ early: false, lit: true });
});

test("the first exercise bar's downbeat lights the accent dot after the count-in", async ({ page }) => {
  // Issue 268, reported at 60 BPM in 4/4 with a one-bar count-in: the first
  // grid step used to pre-arm its visuals at launch, before the count-in's
  // own arms; the count-in's later write for the same dot re-seeked the
  // dot's single highlight animation and erased the first downbeat's
  // pre-armed transition, so the accented light stayed dark until the
  // second bar. The visual arm must instead follow every count-in arm, in
  // per-dot chronological order.
  await page.goto('/');
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '1');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await page.locator('#visual-metronome').click();
  await page.locator('#metronome-popover').getByLabel('Tempo in BPM').fill('60');
  await page.getByLabel('Close metronome settings').click();
  // Install the collector BEFORE the run starts, so the first captured arm
  // is guaranteed to be the count-in's own first beat and the arm order
  // itself can be asserted without timing anchors.
  await page.evaluate(() => {
    const timeline: Array<{ at: number; dot: number }> = [];
    (window as any).__lightEvents = timeline;
    const dots = [...document.querySelectorAll<HTMLElement>('.visual-metronome-beats i')];
    const observer = new MutationObserver((records) => {
      for (const record of records) {
        const dot = record.target as HTMLElement;
        if (dot.classList.contains('current')) {
          // The animation's scheduled start, not the callback's wall clock:
          // the seam assertion then measures the musical handoff itself.
          timeline.push({
            at: Number((dot as HTMLElement & { lightAnimation?: Animation }).lightAnimation?.startTime ?? 0),
            dot: dots.indexOf(dot),
          });
        }
      }
    });
    observer.observe(dots[0].parentElement!.parentElement!, {
      subtree: true,
      attributes: true,
      attributeFilter: ['class'],
    });
  });
  await page.getByRole('button', { name: /Start practice/ }).click();
  await page.waitForFunction(() => ((window as any).__lightEvents as unknown[]).length >= 6, undefined, {
    timeout: 12000,
  });
  const events = (await page.evaluate(() => (window as any).__lightEvents)) as Array<{ at: number; dot: number }>;
  // The count-in's four beats light dots 0..3, then the first exercise
  // downbeat must light the accented dot 0 again, followed by dot 1.
  expect(
    events.slice(0, 4).map((event) => event.dot),
    'count-in lights one dot per beat',
  ).toEqual([0, 1, 2, 3]);
  expect(events[4].dot, 'the first exercise downbeat must light the accented dot').toBe(0);
  expect(events[5].dot, 'the second beat of the first bar must light the next dot').toBe(1);
  // Tie the seam to the reported tempo: one bar of count-in at 60 BPM.
  const seamDelta = events[4].at - events[0].at;
  expect(seamDelta).toBeGreaterThan(3500);
  expect(seamDelta).toBeLessThan(4500);
});

test('half-bar count-in lasts half a bar and hands over to the score downbeat', async ({ page }) => {
  // The half-bar option is the final half of the count-in bar: in 4/4 it
  // lights dots 2 and 3, then the score's downbeat lights the accent dot 0.
  // The seam is two beats at 60 BPM, half the one-bar count-in.
  await page.goto('/');
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '3');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await page.locator('#visual-metronome').click();
  await page.locator('#metronome-popover').getByLabel('Tempo in BPM').fill('60');
  await page.getByLabel('Close metronome settings').click();
  await page.evaluate(() => {
    const timeline: Array<{ at: number; dot: number }> = [];
    (window as any).__halfBarLightEvents = timeline;
    const dots = [...document.querySelectorAll<HTMLElement>('.visual-metronome-beats i')];
    const observer = new MutationObserver((records) => {
      for (const record of records) {
        const dot = record.target as HTMLElement;
        if (dot.classList.contains('current')) {
          // The animation's scheduled start, not the callback's wall clock:
          // the seam assertion then measures the musical handoff itself.
          timeline.push({
            at: Number((dot as HTMLElement & { lightAnimation?: Animation }).lightAnimation?.startTime ?? 0),
            dot: dots.indexOf(dot),
          });
        }
      }
    });
    observer.observe(dots[0].parentElement!.parentElement!, {
      subtree: true,
      attributes: true,
      attributeFilter: ['class'],
    });
  });
  await page.getByRole('button', { name: /Start practice/ }).click();
  await expect
    .poll(() => page.locator('#visual-metronome').getAttribute('aria-label'))
    .toMatch(/count-in, beat [34] of 4/);
  await page.waitForFunction(() => ((window as any).__halfBarLightEvents as unknown[]).length >= 4, undefined, {
    timeout: 12000,
  });
  const events = (await page.evaluate(() => (window as any).__halfBarLightEvents)) as Array<{
    at: number;
    dot: number;
  }>;
  expect(
    events.slice(0, 2).map((event) => event.dot),
    'half a bar lights the last two beats of the bar',
  ).toEqual([2, 3]);
  expect(events[2].dot, 'the score downbeat follows the half-bar count-in').toBe(0);
  const seamDelta = events[2].at - events[0].at;
  expect(seamDelta).toBeGreaterThan(1700);
  expect(seamDelta).toBeLessThan(2300);
});

test('the BPM label keeps its active colour through count-in and playback', async ({ page }) => {
  const label = page.locator('.visual-metronome-label');
  const trigger = page.locator('#visual-metronome');
  await startPractice(page, { bpm: '60', countIn: '1' });
  await expect(trigger).toHaveClass(/count-in/);
  await expect(label).toHaveCSS('color', 'rgb(165, 109, 45)');
  // Cross the count-in boundary into exercise playback: the metronome is
  // still enabled, so the label must not fall back to the idle colour.
  await expect(trigger).toHaveAttribute('aria-label', /PLAY/, { timeout: 8000 });
  await expect(label).toHaveCSS('color', 'rgb(165, 109, 45)');
  await expect(trigger).not.toHaveClass(/count-in/);
});

test('pausing freezes the currently illuminated beat light', async ({ page }) => {
  await startPractice(page, { bpm: '120' });
  await expect(page.locator('#visual-metronome')).toHaveClass(/active/);
  await expect.poll(() => page.evaluate<number>(readLitIndex)).toBeGreaterThanOrEqual(0);
  // Read the lit dot and pause in the same main-thread turn, so the beat
  // cannot advance between the two.
  const pausedIndex = await page.evaluate<number>(`(() => {
    const index = ${readLitIndex};
    const pause = [...document.querySelectorAll('button')]
      .find(button => button.getAttribute('aria-label') === 'Pause');
    pause?.click();
    return index;
  })()`);
  expect(pausedIndex, 'a beat light must be illuminated before pausing').toBeGreaterThanOrEqual(0);
  const dots = page.locator('.visual-metronome-beats i');
  // The frozen dot keeps its highlight (including the downbeat accent when
  // applicable) and must not advance while the transport is stopped.
  const highlight = dots.nth(pausedIndex).locator('.visual-metronome-highlight');
  await expect(highlight).toHaveCSS('opacity', '1');
  await page.waitForTimeout(700);
  expect(await page.evaluate(readLitIndex)).toBe(pausedIndex);
  // Resuming restores normal synchronised progression: the lit dot follows
  // actual playback timing again and advances past the frozen beat.
  await page.getByRole('button', { name: /Resume/ }).click();
  await expect
    .poll(
      async () => {
        const index = await page.evaluate<number>(readLitIndex);
        return index < 0 ? 'cleared' : index === pausedIndex ? 'frozen' : 'advanced';
      },
      { timeout: 4000, intervals: [100] },
    )
    .toBe('advanced');
  await expect(page.locator('.visual-metronome-beats i.current')).toHaveCount(1);
});

test('an explicit stop clears the beat indicator and the active styling', async ({ page }) => {
  await startPractice(page, { bpm: '120' });
  await expect(page.locator('#visual-metronome')).toHaveClass(/active/);
  await expect.poll(() => page.evaluate<number>(readLitIndex)).toBeGreaterThanOrEqual(0);
  await page.evaluate(() => (window as any).rudiment.stopAudio());
  await expect(page.locator('.visual-metronome-beats i.current')).toHaveCount(0);
  await expect(page.locator('#visual-metronome')).not.toHaveClass(/active/);
  // Idle styling returns once the metronome is no longer running (the
  // default score theme is dark, whose muted idle colour differs from the
  // light theme's, so assert the absence of the active orange instead).
  await expect(page.locator('.visual-metronome-label')).not.toHaveCSS('color', 'rgb(165, 109, 45)');
});

test('the pulse animates glow opacity only and never the dot geometry', async ({ page }) => {
  await startPractice(page, { bpm: '120', subdivision: '4' });
  const dot = page.locator('.visual-metronome-beats i').first();
  // D1: the pulse used to scale the dot, so its apparent diameter depended on
  // the pulse phase. It now animates the glow child's opacity only.
  await expect
    .poll(() =>
      dot.evaluate((element) => {
        const glow = element.firstElementChild!;
        const glowAnimation = glow.getAnimations()[0];
        return (
          element.getAnimations().length === 0 &&
          (!glowAnimation || glowAnimation.playState === 'finished') &&
          getComputedStyle(element).transform === 'none' &&
          getComputedStyle(glow).transform === 'none'
        );
      }),
    )
    .toBe(true);
  // The dot's own box never changes while the pulse runs.
  const before = await dot.boundingBox();
  await page.waitForTimeout(250);
  const after = await dot.boundingBox();
  expect(after?.width).toBeCloseTo(before!.width, 3);
  expect(after?.height).toBeCloseTo(before!.height, 3);
  expect(after?.x).toBeCloseTo(before!.x, 3);
  expect(after?.y).toBeCloseTo(before!.y, 3);
  await page.getByRole('button', { name: /Pause/ }).click();
  await expect
    .poll(() =>
      dot.evaluate((element) => element.getAnimations().length + element.firstElementChild!.getAnimations().length),
    )
    .toBe(0);
  await expect(dot).toHaveCSS('transform', 'none');
});

test('sixteenths only change the accessible label on beat boundaries in normal playback', async ({ page }) => {
  await startPractice(page, { bpm: '120', subdivision: '4' });
  const metronome = page.locator('#visual-metronome');
  await expect(metronome).toHaveAttribute('aria-label', /PLAY, beat/);
  const labels = await metronome.evaluate(
    (root) =>
      new Promise<string[]>((resolve) => {
        const changes: string[] = [];
        const observer = new MutationObserver((records) => {
          for (const record of records) changes.push(record.oldValue ?? '');
          if (changes.length >= 4) {
            observer.disconnect();
            resolve(changes);
          }
        });
        observer.observe(root, { attributes: true, attributeFilter: ['aria-label'], attributeOldValue: true });
      }),
  );
  expect(new Set(labels.slice(0, 4)).size).toBe(4);
  for (const name of ['data-beat', 'data-step', 'data-pulse', 'data-scheduled-at']) {
    expect(await metronome.getAttribute(name)).toBeNull();
  }
});

test('the indicator strip reflects the selected subdivision, grouped by beat', async ({ page }) => {
  await page.goto('/');
  await page.locator('#visual-metronome').click();
  const popover = page.locator('#metronome-popover');
  const groups = page.locator('.visual-metronome-beats .visual-metronome-beat-group');
  for (const [value, steps] of [
    ['1', 1],
    ['2', 2],
    ['3', 3],
    ['4', 4],
    ['6', 6],
  ] as const) {
    await popover.getByLabel('Subdivision').selectOption(value);
    // The default exercise is in 4/4: four groups, one per beat.
    await expect(groups).toHaveCount(4);
    for (let beat = 0; beat < 4; beat++) {
      await expect(groups.nth(beat).locator('i')).toHaveCount(steps);
    }
    await expect(page.locator('.visual-metronome-beats i')).toHaveCount(4 * steps);
    await expect(page.locator('.visual-metronome-beat')).toHaveCount(4);
    await expect(page.locator('.visual-metronome-subdivision')).toHaveCount(4 * (steps - 1));
  }
  // Accents: the downbeat is amber and the remaining main beats are green.
  const accents = await page.evaluate(() =>
    [...document.querySelectorAll('.visual-metronome-beat-group')].map(
      (group) =>
        getComputedStyle(group.querySelector('.visual-metronome-beat .visual-metronome-highlight')!).backgroundColor,
    ),
  );
  expect(accents[0]).toBe('rgb(216, 148, 66)');
  expect(accents.slice(1)).toEqual(['rgb(67, 173, 145)', 'rgb(67, 173, 145)', 'rgb(67, 173, 145)']);
  // Subdivision lights are smaller than main-beat lights, so the distinction
  // does not depend on colour alone.
  const sizes = await page.evaluate(() => {
    const main = document.querySelector('.visual-metronome-beats .visual-metronome-beat')!;
    const sub = document.querySelector('.visual-metronome-beats .visual-metronome-subdivision')!;
    return { main: parseFloat(getComputedStyle(main).width), sub: parseFloat(getComputedStyle(sub).width) };
  });
  expect(sizes.main).toBeGreaterThan(sizes.sub);
});

// D1: the anchor geometry is reserved for the densest supported grid, so the
// four main-beat lights keep their positions and diameter while the
// subdivision changes; only the small trailing lights appear/disappear.
test('main-beat anchors keep their position and size across subdivisions', async ({ page }, testInfo) => {
  type Box = { left: number; right: number; top: number; bottom: number; width: number; height: number; cx: number };
  type Geometry = {
    trigger: Box;
    beats: Box;
    label: Box;
    reserved: number;
    groups: Array<{ main: Box; subs: Box[]; order: string[] }>;
  };
  const readGeometry = () =>
    page.evaluate((): Geometry => {
      const box = (element: Element): Box => {
        const rect = element.getBoundingClientRect();
        return {
          left: rect.left,
          right: rect.right,
          top: rect.top,
          bottom: rect.bottom,
          width: rect.width,
          height: rect.height,
          cx: (rect.left + rect.right) / 2,
        };
      };
      const trigger = document.querySelector('#visual-metronome')!;
      const beats = trigger.querySelector('.visual-metronome-beats')!;
      return {
        trigger: box(trigger),
        beats: box(beats),
        label: box(trigger.querySelector('.visual-metronome-label')!),
        reserved: Number(getComputedStyle(beats).getPropertyValue('--metronome-reserved-steps')),
        groups: [...beats.querySelectorAll('.visual-metronome-beat-group')].map((group) => ({
          main: box(group.querySelector('.visual-metronome-beat')!),
          subs: [...group.querySelectorAll('.visual-metronome-subdivision')].map(box),
          order: [...group.children].map((child) =>
            child.classList.contains('visual-metronome-beat') ? 'main' : 'sub',
          ),
        })),
      };
    });

  // Exact tiers: desktop reserves sextuplet space; compact and small phone
  // layouts reserve four and three steps with their own light sizes.
  for (const viewport of [
    { width: 1280, height: 900, name: 'desktop', main: 8, sub: 3, gap: 0.5, reserved: 6 },
    { width: 600, height: 900, name: 'tablet', main: 8, sub: 2.5, gap: 0.2, reserved: 6 },
    { width: 390, height: 844, name: 'compact', main: 8, sub: 1.8, gap: 0.2, reserved: 6 },
    { width: 360, height: 800, name: 'small', main: 6, sub: 1, gap: 0.05, reserved: 6 },
    { width: 320, height: 800, name: 'tiny', main: 5, sub: 1, gap: 0.05, reserved: 6 },
  ]) {
    await page.setViewportSize({ width: viewport.width, height: viewport.height });
    await page.goto('/');
    await page.locator('#visual-metronome').click();
    const popover = page.locator('#metronome-popover');
    let baseline: Geometry | null = null;
    for (const value of ['1', '2', '3', '4', '6']) {
      await popover.getByLabel('Subdivision').selectOption(value);
      const geometry = await readGeometry();
      // Four beats in 4/4, each group leading with its main light.
      expect(geometry.groups, `${viewport.name} ${value}: beat groups`).toHaveLength(4);
      for (const [index, group] of geometry.groups.entries()) {
        expect(group.order[0], `${viewport.name} ${value}: group ${index} starts with the main light`).toBe('main');
        expect(
          group.order.slice(1).every((kind) => kind === 'sub'),
          `${viewport.name} ${value}: group ${index} trailing lights`,
        ).toBe(true);
        expect(group.subs, `${viewport.name} ${value}: group ${index} indicator count`).toHaveLength(Number(value) - 1);
      }
      const mains = geometry.groups.map((group) => group.main);
      const subs = geometry.groups.flatMap((group) => group.subs);
      // Constant main diameter, and a smaller consistent subdivision light.
      for (const main of mains)
        expect(main.width, `${viewport.name} ${value}: main diameter`).toBeCloseTo(viewport.main, 2);
      for (const main of mains)
        expect(main.height, `${viewport.name} ${value}: main height`).toBeCloseTo(viewport.main, 2);
      if (subs.length) {
        for (const sub of subs)
          expect(sub.width, `${viewport.name} ${value}: subdivision diameter`).toBeCloseTo(viewport.sub, 2);
        expect(subs[0]!.width, `${viewport.name} ${value}: subdivision smaller than main`).toBeLessThan(
          mains[0]!.width,
        );
      }
      // No indicator overlaps its neighbour and none leaves the trigger.
      const dots = [...mains, ...subs].sort((a, b) => a.left - b.left);
      for (let index = 1; index < dots.length; index++) {
        expect(
          dots[index]!.left,
          `${viewport.name} ${value}: dot ${index} clears its neighbour`,
        ).toBeGreaterThanOrEqual(dots[index - 1]!.right - 0.01);
      }
      for (const dot of dots) {
        expect(dot.left, `${viewport.name} ${value}: dot inside trigger (left)`).toBeGreaterThanOrEqual(
          geometry.trigger.left - 0.01,
        );
        expect(dot.right, `${viewport.name} ${value}: dot inside trigger (right)`).toBeLessThanOrEqual(
          geometry.trigger.right + 0.5,
        );
      }
      // The beat cell is driven by the RESERVED step budget, not by the
      // selected subdivision: the desktop/tablet layout reserves sextuplet
      // space (six) while phone widths reserve the sixteenth grid (four).
      const cell = geometry.groups[1]!.main.cx - geometry.groups[0]!.main.cx;
      expect(geometry.reserved, `${viewport.name}: reserved steps`).toBe(viewport.reserved);
      expect(cell, `${viewport.name} ${value}: cell follows the reserved budget`).toBeCloseTo(
        viewport.main + viewport.reserved * (viewport.sub + viewport.gap),
        1,
      );
      // Equal spacing in the interval between main beats: the gaps between
      // consecutive subdivision lights match, and the margins against the
      // main light and the next cell edge are symmetric.
      if (subs.length > 1) {
        // Each slot is (cell - main) / steps wide, for every grid (not only
        // the ones with more than one delta to compare with themselves).
        const expected = (cell - mains[0]!.width) / Number(value);
        for (const [index, group] of geometry.groups.entries()) {
          const centres = group.subs.map((sub) => (sub.left + sub.right) / 2);
          for (let light = 1; light < centres.length; light++) {
            expect(
              centres[light]! - centres[light - 1]!,
              `${viewport.name} ${value}: group ${index} subdivision spacing`,
            ).toBeCloseTo(expected, 1);
          }
        }
      }
      for (const [index, group] of geometry.groups.entries()) {
        if (!group.subs.length || index === geometry.groups.length - 1) continue;
        const first = group.subs[0]!;
        const last = group.subs[group.subs.length - 1]!;
        expect(first.left - group.main.right, `${viewport.name} ${value}: group ${index} leading margin`).toBeCloseTo(
          geometry.groups[index + 1]!.main.left - last.right,
          1,
        );
      }
      // The strip width and BPM row do not churn, and the BPM stays centred.
      if (baseline) {
        expect(geometry.beats.width, `${viewport.name} ${value}: strip width stable`).toBeCloseTo(
          baseline.beats.width,
          2,
        );
      }
      expect(geometry.label.cx, `${viewport.name} ${value}: BPM centred`).toBeCloseTo(geometry.beats.cx, 1);
      expect(geometry.label.top, `${viewport.name} ${value}: BPM row stable`).toBeCloseTo(
        baseline?.label.top ?? geometry.label.top,
        1,
      );
      if (baseline) {
        for (const [index, group] of geometry.groups.entries()) {
          expect(group.main.cx, `${viewport.name} ${value}: main anchor ${index} fixed`).toBeCloseTo(
            baseline.groups[index]!.main.cx,
            1,
          );
          expect(group.main.width, `${viewport.name} ${value}: main anchor ${index} diameter fixed`).toBeCloseTo(
            baseline.groups[index]!.main.width,
            2,
          );
        }
      }
      baseline ??= geometry;
      const shot = await page.locator('#visual-metronome').screenshot();
      await testInfo.attach(`metronome-${viewport.name}-subdivision-${value}.png`, {
        body: shot,
        contentType: 'image/png',
      });
    }
  }
});

// A minimal metered SMF at 120 BPM, one snare quarter per beat for four bars.
// The built-in catalogue is all 4/4, so an imported exercise is the supported
// way to exercise a different metre end to end.
function meteredMidi(numerator: number, denominator: number): Buffer {
  const ppq = 480;
  const header = Buffer.alloc(14);
  header.write('MThd', 0);
  header.writeUInt32BE(6, 4);
  header.writeUInt16BE(0, 8);
  header.writeUInt16BE(1, 10);
  header.writeUInt16BE(ppq, 12);
  const varLen = (value: number): number[] => {
    if (value < 128) return [value];
    const bytes = [value & 0x7f];
    let rest = value >> 7;
    while (rest > 0) {
      bytes.unshift((rest & 0x7f) | 0x80);
      rest >>= 7;
    }
    return bytes;
  };
  const track: number[] = [];
  track.push(0x00, 0xff, 0x51, 0x03, 0x07, 0xa1, 0x20); // 120 BPM
  track.push(0x00, 0xff, 0x58, 0x04, numerator, Math.log2(denominator), 0x18, 0x08);
  const barBeats = (numerator * 4) / denominator;
  const beats = Math.ceil(barBeats * 4);
  let position = 0;
  for (let beat = 0; beat < beats; beat += 1) {
    const tick = beat * ppq;
    track.push(...varLen(tick - position), 0x99, 38, 100);
    track.push(...varLen(120), 0x89, 38, 0);
    position = tick + 120;
  }
  track.push(...varLen(beats * ppq - position), 0xff, 0x2f, 0x00);
  const trackData = Buffer.from(track);
  const trackHeader = Buffer.alloc(8);
  trackHeader.write('MTrk', 0);
  trackHeader.writeUInt32BE(trackData.length, 4);
  return Buffer.concat([header, trackHeader, trackData]);
}

async function importMidi(page: any, buffer: Buffer, name: string) {
  await page.locator('#midi-library-trigger').click();
  const library = page.getByRole('dialog', { name: 'Exercise library' });
  const chooser = page.waitForEvent('filechooser');
  await library.getByRole('button', { name: 'Import MIDI' }).click();
  await (await chooser).setFiles({ name, mimeType: 'audio/midi', buffer });
  await expect(library).toHaveCount(0);
}

test('a 3/4 imported exercise keeps three invariant beat anchors', async ({ page }) => {
  await page.goto('/');
  await importMidi(page, meteredMidi(3, 4), 'three-four.mid');
  await expect(page.locator('.visual-metronome-beats')).toHaveAttribute('data-beats', '3');
  await page.locator('#visual-metronome').click();
  const popover = page.locator('#metronome-popover');
  const read = () =>
    page.evaluate(() => {
      const beats = document.querySelector('#visual-metronome .visual-metronome-beats')!;
      const rect = (element: Element) => {
        const box = element.getBoundingClientRect();
        return { left: box.left, right: box.right, width: box.width, cx: (box.left + box.right) / 2 };
      };
      return {
        trigger: rect(document.querySelector('#visual-metronome')!),
        groups: [...beats.querySelectorAll('.visual-metronome-beat-group')].map((group) => ({
          main: rect(group.querySelector('.visual-metronome-beat')!),
          subs: [...group.querySelectorAll('.visual-metronome-subdivision')].map(rect),
        })),
      };
    });
  let baseline: Awaited<ReturnType<typeof read>> | null = null;
  for (const value of ['1', '2', '3', '4', '6']) {
    await popover.getByLabel('Subdivision').selectOption(value);
    const geometry = await read();
    expect(geometry.groups, `3/4 subdivision ${value}: beat groups`).toHaveLength(3);
    for (const group of geometry.groups) {
      expect(group.subs, `3/4 subdivision ${value}: indicators per group`).toHaveLength(Number(value) - 1);
    }
    const dots = geometry.groups.flatMap((group) => [group.main, ...group.subs]).sort((a, b) => a.left - b.left);
    for (let index = 1; index < dots.length; index++) {
      expect(dots[index]!.left, `3/4 subdivision ${value}: dot ${index} clears its neighbour`).toBeGreaterThanOrEqual(
        dots[index - 1]!.right - 0.01,
      );
    }
    for (const dot of dots) {
      expect(dot.right, `3/4 subdivision ${value}: dot inside trigger`).toBeLessThanOrEqual(
        geometry.trigger.right + 0.5,
      );
    }
    if (baseline) {
      for (const [index, group] of geometry.groups.entries()) {
        expect(group.main.cx, `3/4 subdivision ${value}: anchor ${index} fixed`).toBeCloseTo(
          baseline.groups[index]!.main.cx,
          1,
        );
        expect(group.main.width, `3/4 subdivision ${value}: anchor ${index} diameter fixed`).toBeCloseTo(
          baseline.groups[index]!.main.width,
          2,
        );
      }
    }
    baseline ??= geometry;
  }
});

test('a fractional 3/8 bar shows six sixteenth lights with a partial last group', async ({ page }) => {
  await page.goto('/');
  await importMidi(page, meteredMidi(3, 8), 'three-eight.mid');
  // 3/8 is 1.5 quarter notes: two groups (one whole beat and one partial), not
  // a rounded-up two-beat bar that would desynchronise the accent.
  await expect(page.locator('.visual-metronome-beats')).toHaveAttribute('data-beats', '2');
  await page.locator('#visual-metronome').click();
  await page.locator('#metronome-popover').getByLabel('Subdivision').selectOption('4');
  const groups = page.locator('.visual-metronome-beats .visual-metronome-beat-group');
  await expect(groups).toHaveCount(2);
  await expect(groups.first().locator('i')).toHaveCount(4);
  await expect(groups.last().locator('i')).toHaveCount(2);
  await expect(page.locator('.visual-metronome-beats i')).toHaveCount(6);
  // The partial group's light sits at 1/4 of the beat interval (the sixth
  // sixteenth click, beat 1.25), not at the group's own midpoint.
  const geometry = await page.evaluate(() => {
    const box = (element: Element) => {
      const rect = element.getBoundingClientRect();
      return { cx: (rect.left + rect.right) / 2, width: rect.width };
    };
    return [...document.querySelectorAll('#visual-metronome .visual-metronome-beat-group')].map((group) => ({
      main: box(group.querySelector('.visual-metronome-beat')!),
      subs: [...group.querySelectorAll('.visual-metronome-subdivision')].map(box),
    }));
  });
  const cell = geometry[1]!.main.cx - geometry[0]!.main.cx;
  expect(geometry[1]!.subs[0]!.cx, 'partial group light position').toBeCloseTo(
    geometry[1]!.main.cx + geometry[1]!.main.width / 2 + (cell - geometry[1]!.main.width) / 4,
    1,
  );
  // The accessible name announces the reserved cell count, never the
  // fractional bar length ("beat 2 of 1.5" was the bug).
  await page.getByRole('button', { name: /Start practice/ }).click();
  await expect(page.locator('#visual-metronome')).toHaveAttribute('aria-label', /beat [12] of 2/);
});

test('exactly one indicator is current and it advances one step at a time', async ({ page }) => {
  await startPractice(page, { bpm: '120', subdivision: '4' });
  const sequence = await page.evaluate(
    () =>
      new Promise<number[]>((resolve) => {
        const root = document.querySelector('#visual-metronome')!;
        const dots = [...root.querySelectorAll('.visual-metronome-beats i')];
        const seen: number[] = [];
        const observer = new MutationObserver(() => {
          const current = dots.flatMap((dot, index) => (dot.classList.contains('current') ? [index] : []));
          if (!current.length) return;
          // A batch that ends with two lit dots is a failure, not a step.
          if (current.length !== 1) {
            observer.disconnect();
            resolve([-current.length]);
            return;
          }
          seen.push(current[0]!);
          // Long enough to cross the bar wrap, not just the first bar.
          if (seen.length >= 20) {
            observer.disconnect();
            resolve(seen);
          }
        });
        observer.observe(root, { subtree: true, attributes: true, attributeFilter: ['class'] });
      }),
  );
  expect(sequence, `current-light sequence: ${sequence.join(',')}`).toHaveLength(20);
  // Startup can re-light the same downbeat (the launch pre-arm followed by the
  // real first click), so the strict one-step check begins at the first
  // observed change. Every later observation must advance by exactly one,
  // including the 15 -> 0 wrap.
  const firstChange = sequence.findIndex((value, index) => index > 0 && value !== sequence[index - 1]);
  expect(firstChange, `current-light sequence: ${sequence.join(',')}`).toBeGreaterThan(0);
  for (let index = firstChange; index < sequence.length; index++) {
    expect(sequence[index], `step ${index} advances one indicator (sequence ${sequence.join(',')})`).toBe(
      (sequence[index - 1]! + 1) % 16,
    );
  }
  // Pause freezes exactly the one lit indicator, and resume must release it
  // before adopting the next one - the defensive clearing path in armLights.
  await page.getByRole('button', { name: /Pause/ }).click();
  const frozen = await page.evaluate<number>(readLitIndex);
  expect(frozen).toBeGreaterThanOrEqual(0);
  await page.waitForTimeout(250);
  expect(await page.evaluate<number>(readLitIndex)).toBe(frozen);
  await page.getByRole('button', { name: /Resume/ }).click();
  await expect.poll(() => page.evaluate<number>(readLitIndex), { timeout: 4000 }).not.toBe(frozen);
  await expect(page.locator('.visual-metronome-beats i.current')).toHaveCount(1);
});

test('click mix scales each metronome role live and persists', async ({ page }) => {
  await page.goto('/');
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '0');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await page.locator('#visual-metronome').click();
  const popover = page.locator('#metronome-popover');
  await popover.locator('.metronome-mix summary').click();
  // The selected grid defines which positions have a level.
  await popover.getByLabel('Subdivision').selectOption('4');
  await popover.getByLabel('Tempo in BPM').fill('120');
  const setSlider = (label: string, value: string) =>
    popover
      .locator('.metronome-mix-grid label', { hasText: label })
      .locator('input')
      .evaluate((element, next) => {
        (element as HTMLInputElement).value = next;
        element.dispatchEvent(new Event('input', { bubbles: true }));
      }, value);
  // The default sound is unchanged until a level is moved.
  expect(await page.evaluate(() => (window as any).rudiment.audioDiagnostics().clickMix)).toEqual({
    accent: 1,
    main: 1,
    subdivisions: [1, 1, 1, 1, 1],
  });
  await setSlider('Main pulse', '0.5');
  await setSlider('Sixteenth 2', '0.2');
  const mix = await page.evaluate(() => (window as any).rudiment.audioDiagnostics().clickMix);
  expect(mix.main).toBe(0.5);
  expect(mix.subdivisions[0]).toBe(0.2);
  await page.getByLabel('Close metronome settings').click();
  await page.getByRole('button', { name: /Start practice/ }).click();
  await expect
    .poll(
      () =>
        page.evaluate(
          () =>
            (window as any).rudiment
              .audioDiagnostics()
              .metronomeClickSchedule.filter((entry: any) => entry.level !== undefined).length,
        ),
      { timeout: 8000 },
    )
    .toBeGreaterThan(8);
  // Exactly one resolved level per click: accent > main pulse > subdivision.
  const entries = await page.evaluate(() => (window as any).rudiment.audioDiagnostics().metronomeClickSchedule);
  const expected = (beat: number) => {
    const step = Math.round(beat * 4);
    const position = ((step % 4) + 4) % 4;
    const accent = ((step % 16) + 16) % 16 === 0;
    if (accent) return 1;
    if (position === 0) return 0.5;
    if (position === 1) return 0.2;
    return 1;
  };
  for (const entry of entries) expect(entry.level, `beat ${entry.beat}`).toBeCloseTo(expected(entry.beat), 5);
  // A live change reaches clicks scheduled after it, without a restart.
  // Opening the metronome popover pauses the run (existing behaviour), so
  // the mix is changed while paused and observed after resuming.
  await page.locator('#visual-metronome').click();
  const beforeChange = await page.evaluate(
    () => (window as any).rudiment.audioDiagnostics().metronomeClickSchedule.length,
  );
  expect(beforeChange, 'click log still below its 64-entry cap').toBeLessThan(64);
  await setSlider('Offbeat eighth', '0.05');
  expect((await page.evaluate(() => (window as any).rudiment.audioDiagnostics().clickMix)).subdivisions[1]).toBe(0.05);
  await page.getByLabel('Close metronome settings').click();
  await page.getByRole('button', { name: /Resume/ }).click();
  await page.waitForTimeout(1500);
  const live = await page.evaluate(() => (window as any).rudiment.audioDiagnostics().metronomeClickSchedule);
  // Fewer than the 64-entry cap have been logged, so the suffix is exactly
  // what was scheduled after the change.
  const afterChange = live.slice(beforeChange);
  expect(
    afterChange
      .filter((entry: any) => ((Math.round(entry.beat * 4) % 4) + 4) % 4 === 2)
      .every((entry: any) => Math.abs(entry.level - 0.05) < 1e-6),
    `live schedule after change: ${JSON.stringify(afterChange)}`,
  ).toBe(true);
  expect(afterChange.some((entry: any) => ((Math.round(entry.beat * 4) % 4) + 4) % 4 === 2)).toBe(true);
  // Persisted across reload.
  await page.evaluate(() => (window as any).rudiment.stopAudio());
  await page.reload();
  await expect.poll(() => page.evaluate(() => (window as any).rudiment.audioDiagnostics().clickMix.main)).toBe(0.5);
});

test('beat pattern mutes and accents clicks and persists', async ({ page }) => {
  await page.goto('/');
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '0');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await page.locator('#visual-metronome').click();
  const popover = page.locator('#metronome-popover');
  await popover.locator('.metronome-pattern > summary').click();
  // Backbeat accents 2 and 4; then cycle beat 4 to muted (accent -> normal -> muted).
  await popover.getByRole('button', { name: 'Backbeat', exact: true }).click();
  await expect(popover.getByRole('button', { name: /2\s*Accent/ })).toBeVisible();
  const beat4 = popover.locator('.beat-option').nth(3);
  await beat4.click();
  await beat4.click();
  await expect(popover.getByRole('button', { name: /4\s*Muted/ })).toBeVisible();
  // The visual pulse distinguishes the muted beat without changing geometry.
  await expect(page.locator('.visual-metronome-beat-group').nth(3)).toHaveClass(/muted/);
  await expect(page.locator('.visual-metronome-beat-group').nth(1)).toHaveClass(/accented/);
  await popover.getByLabel('Tempo in BPM').fill('120');
  await page.getByLabel('Close metronome settings').click();
  await page.getByRole('button', { name: /Start practice/ }).click();
  await expect
    .poll(
      () =>
        page.evaluate(
          () =>
            (window as any).rudiment
              .audioDiagnostics()
              .metronomeClickSchedule.filter((entry: any) => entry.level !== undefined).length,
        ),
      { timeout: 8000 },
    )
    .toBeGreaterThan(8);
  const entries = await page.evaluate(() => (window as any).rudiment.audioDiagnostics().metronomeClickSchedule);
  // The default exercise is 4/4 with one click per quarter, so beat * 4 is
  // the step index used to derive the bar position here.
  for (const entry of entries) {
    const step = Math.round(entry.beat * 4);
    const inBar = ((step % 16) + 16) % 16;
    const beat = Math.floor(inBar / 4);
    // A muted main beat silences its subdivisions too.
    if (beat === 3) expect(entry.level, `beat ${entry.beat} muted`).toBe(0);
    else expect(entry.level, `beat ${entry.beat} audible`).toBeGreaterThan(0);
    // The explicit pattern owns the accent: only beat 2 is accented, so the
    // bar downbeat (beat 1 is Normal) does not take the accent sample.
    expect(entry.accented, `beat ${entry.beat} accent`).toBe(inBar === 4);
  }
  expect(entries.some((entry: any) => entry.accented && entry.beat > 0)).toBe(true);
  expect(entries.some((entry: any) => entry.level === 0)).toBe(true);
  // Persisted pattern survives a reload and is re-applied.
  await page.evaluate(() => (window as any).rudiment.stopAudio());
  await page.reload();
  await expect.poll(() => page.evaluate(() => (window as any).rudiment.audioDiagnostics().beatPattern)).toBe('NANM');
});

test('beat pattern visuals defer to the standard count-in and return for the exercise', async ({ page }) => {
  await page.goto('/');
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '1');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await page.locator('#visual-metronome').click();
  const popover = page.locator('#metronome-popover');
  await popover.locator('.metronome-pattern > summary').click();
  await popover.getByRole('button', { name: 'Downbeat only', exact: true }).click();
  await popover.getByLabel('Tempo in BPM').fill('60');
  await page.getByLabel('Close metronome settings').click();
  await page.getByRole('button', { name: /Start practice/ }).click();
  const root = page.locator('#visual-metronome');
  await expect(root).toHaveClass(/count-in/, { timeout: 8000 });
  const beat2Highlight = page
    .locator('.visual-metronome-beat-group')
    .nth(1)
    .locator('.visual-metronome-beat .visual-metronome-highlight');
  // Count-in uses the standard pattern even though beat 2 is muted in the exercise pattern.
  await expect
    .poll(() => beat2Highlight.evaluate((el) => getComputedStyle(el).backgroundColor))
    .not.toBe('rgba(0, 0, 0, 0)');
  await expect(root).not.toHaveClass(/count-in/, { timeout: 9000 });
  // The muted-pattern styling takes over as soon as the exercise grid starts.
  await expect
    .poll(() => beat2Highlight.evaluate((el) => getComputedStyle(el).backgroundColor))
    .toBe('rgba(0, 0, 0, 0)');
  await page.evaluate(() => (window as any).rudiment.stopAudio());
});

test('subdivision lights advance one click at a time and a reset restarts them', async ({ page }) => {
  await startPractice(page, { bpm: '120', subdivision: '2' });
  const readSequence = () =>
    page.evaluate(
      () =>
        new Promise<number[]>((resolve) => {
          const seen: number[] = [];
          const root = document.querySelector('#visual-metronome')!;
          const dots = [...root.querySelectorAll('.visual-metronome-beats i')];
          const observer = new MutationObserver((records) => {
            for (const record of records) {
              const dot = record.target as HTMLElement;
              if (dot.classList.contains('current')) seen.push(dots.indexOf(dot));
            }
            if (seen.length >= 8) {
              observer.disconnect();
              resolve(seen);
            }
          });
          observer.observe(root, { subtree: true, attributes: true, attributeFilter: ['class'] });
        }),
    );
  const eighths = await readSequence();
  for (let i = 1; i < eighths.length; i++) {
    expect(eighths[i], 'eighth-note lights advance one indicator at a time').toBe((eighths[i - 1] + 1) % 8);
  }
  // Main beats keep their own larger indicator at every second step.
  const mainIndexes = await page.evaluate(() =>
    [...document.querySelectorAll('.visual-metronome-beats i')].flatMap((dot, index) =>
      dot.classList.contains('visual-metronome-beat') ? [index] : [],
    ),
  );
  expect(mainIndexes).toEqual([0, 2, 4, 6]);

  await page.evaluate(() => (window as any).rudiment.stopAudio());
  await expect(page.locator('.visual-metronome-beats i.current')).toHaveCount(0);

  await page.locator('#visual-metronome').click();
  await page.locator('#metronome-popover').getByLabel('Subdivision').selectOption('4');
  await page.getByLabel('Close metronome settings').click();
  await expect(page.locator('.visual-metronome-beats i')).toHaveCount(16);
  await page.locator('#restart-button').click();
  const sixteenths = await readSequence();
  // A restart schedules from the downbeat, but the very first step can already
  // be due when the immediate start begins, so allow it to be skipped by the
  // audio look-ahead; the sequence must still restart at the top of the bar.
  expect(sixteenths[0], 'a fresh run restarts at the top of the bar').toBeLessThanOrEqual(1);
  for (let i = 1; i < sixteenths.length; i++) {
    expect(sixteenths[i], 'sixteenth-note lights advance one indicator at a time').toBe((sixteenths[i - 1] + 1) % 16);
  }
});

// Issue 781: a 3/8 bar is 1.5 quarter notes, so the click must follow each
// bar's own grid. The second bar's downbeat used to be missing and a mid-bar
// beat was accented because it was the first slot of the global grid.
test('a 3/8 bar keeps every downbeat and no false accent', async ({ page }) => {
  await page.goto('/');
  await importMidi(page, meteredMidi(3, 8), 'three-eight.mid');
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '0');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await page.getByRole('button', { name: /Start practice/ }).click();
  await expect
    .poll(
      () =>
        page.evaluate(
          () =>
            (window as any).rudiment
              .audioDiagnostics()
              .metronomeClickSchedule.filter((entry: any) => entry.level !== undefined).length,
        ),
      { timeout: 12000 },
    )
    .toBeGreaterThanOrEqual(6);
  const entries = await page.evaluate(() =>
    (window as any).rudiment
      .audioDiagnostics()
      .metronomeClickSchedule.filter((entry: any) => entry.level !== undefined),
  );
  const near = (beat: number) => entries.filter((entry: any) => Math.abs(entry.beat - beat) < 1e-3);
  // Both later downbeats are scheduled and accented.
  for (const downbeat of [0, 1.5, 3]) {
    expect(near(downbeat).length, `click at downbeat ${downbeat}`).toBeGreaterThan(0);
    expect(
      near(downbeat).every((entry: any) => entry.accented),
      `downbeat ${downbeat} accented`,
    ).toBe(true);
  }
  // No global-quarter slot survives halfway through the second bar.
  expect(near(2), 'no off-downbeat click at beat 2').toHaveLength(0);
  // A mid-bar step is never accented just because it opens its bar's grid.
  expect(
    near(1).every((entry: any) => !entry.accented),
    'beat 1 is not a downbeat',
  ).toBe(true);
  expect(
    near(2.5).every((entry: any) => !entry.accented),
    'beat 2.5 is not a downbeat',
  ).toBe(true);
});

// Issue 782: with a later bar selected, the score-axis beat stays nonnegative
// through the lead-in, so the metronome announced PLAY for the whole count-in.
// Preparation must be announced until the selected bar's first playable beat.
test('a later-bar count-in announces preparation, then playback', async ({ page }) => {
  await page.goto('/');
  await page.locator('.score-note[data-score-bar="2"]').first().click();
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '1');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await page.locator('#visual-metronome').click();
  await page.locator('#metronome-popover').getByLabel('Tempo in BPM').fill('60');
  await page.getByLabel('Close metronome settings').click();
  await page.getByRole('button', { name: /Start practice/ }).click();
  const label = () => page.locator('#visual-metronome').getAttribute('aria-label');
  // One bar of count-in at 60 BPM leaves four seconds of preparation.
  await expect.poll(label, { timeout: 3000 }).toMatch(/count-in, beat \d of 4/);
  await expect.poll(label, { timeout: 8000 }).toMatch(/PLAY, beat \d of 4/);
});
