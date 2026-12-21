import { test, expect, setCountIn} from './fixtures';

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

test('beat dot pulses arm exactly on integer beats under sixteenth subdivision', async ({ page }) => {
  await page.addInitScript(() => { (window as any).__RUDIMENT_PERF__ = true; });
  await startPractice(page, { bpm: '120', subdivision: '4' });
  const result = await page.evaluate(() => new Promise(resolve => {
    const root = document.querySelector('#visual-metronome') as HTMLElement;
    const steps: Array<[number, number]> = [];
    const observer = new MutationObserver(() => {
      steps.push([Number(root.getAttribute('data-pulse')), Number(root.getAttribute('data-scheduled-at'))]);
    });
    observer.observe(root, { attributes: true, attributeFilter: ['data-pulse'] });
    setTimeout(() => {
      observer.disconnect();
      const dots = [...root.querySelectorAll('.visual-metronome-beats i')] as (HTMLElement & { pulseAnimation?: Animation })[];
      resolve({ steps, pulses: dots.map(dot => dot.pulseAnimation ? dot.pulseAnimation.startTime : null) });
    }, 2400);
  }));
  const { steps, pulses } = result as { steps: Array<[number, number]>; pulses: Array<number | null> };
  expect(steps.length).toBeGreaterThan(8);
  expect(pulses.some(start => start !== null)).toBe(true);
  // Compare each arm directly with the scheduled beat times. Estimating a
  // beat duration from observed deltas multiplied its error by the beat
  // distance (an 11.297 ms measurement once exceeded the 10 ms tolerance),
  // while membership in the scheduled grid is exact and independent of
  // callback jitter. Only integer beats are eligible, so an off-beat arm
  // still fails.
  const subdivision = 4;
  const beatTimes = steps.filter(([step]) => step % subdivision === 0).map(([, at]) => at);
  expect(beatTimes.length).toBeGreaterThan(3);
  // The grid period comes from the recorded scheduled times themselves, so
  // this stays correct if the tempo changes. Comparing modulo the period (not
  // only with already-recorded beats) keeps an animation armed for the next
  // beat on the grid even when a loaded mutation callback has not run yet.
  const beatMs = Math.min(
    ...beatTimes.slice(1).map((at, index) => at - beatTimes[index]!).filter(delta => delta > 0),
  );
  for (const startTime of pulses) {
    if (startTime === null) continue;
    const phase = Math.min(
      ...beatTimes.map(at => {
        const delta = Math.abs(startTime - at) % beatMs;
        return Math.min(delta, beatMs - delta);
      }),
    );
    expect(phase, `pulse armed at ${startTime} must coincide with a scheduled beat`).toBeLessThan(0.5);
  }
});

test('current-dot highlight is pre-armed at the scheduled beat', async ({ page }) => {
  await page.addInitScript(() => { (window as any).__RUDIMENT_PERF__ = true; });
  await startPractice(page, { bpm: '120' });
  const result = await page.evaluate(() => new Promise(resolve => {
    const root = document.querySelector('#visual-metronome') as HTMLElement;
    const steps: number[] = [];
    const observer = new MutationObserver(() => {
      steps.push(Number(root.getAttribute('data-scheduled-at')));
    });
    observer.observe(root, { attributes: true, attributeFilter: ['data-pulse'] });
    setTimeout(() => {
      observer.disconnect();
      const dots = [...root.querySelectorAll('.visual-metronome-beats i')] as (HTMLElement & { lightAnimation?: Animation })[];
      resolve({
        steps,
        lights: dots.map(dot => dot.lightAnimation ? dot.lightAnimation.startTime : null),
      });
    }, 2400);
  }));
  const { steps, lights } = result as { steps: number[]; lights: Array<number | null> };
  expect(lights.some(start => start !== null)).toBe(true);
  expect(steps.length).toBeGreaterThan(3);
  // Same scheduled-grid membership as the pulse test: the highlight is armed
  // at the event's own performance time, so no beat-duration estimate (and
  // no accumulated jitter) sits between the two values. Compare modulo the
  // grid period so a highlight armed for the next, not-yet-recorded beat is
  // still recognised; an off-beat arm (for example half a beat late) fails.
  const beatMs = Math.min(...steps.slice(1).map((at, index) => at - steps[index]!).filter(delta => delta > 0));
  for (const startTime of lights) {
    if (startTime === null) continue;
    const phase = Math.min(
      ...steps.map(at => {
        const delta = Math.abs(startTime - at) % beatMs;
        return Math.min(delta, beatMs - delta);
      }),
    );
    expect(phase, `highlight armed at ${startTime} must coincide with a scheduled beat`).toBeLessThan(0.5);
  }
  // The highlight settles on exactly one dot, as before.
  await expect(page.locator('.visual-metronome-beats i.current')).toHaveCount(1);
});

test('the highlight and its shadow wait for the audible beat',async({page})=>{
  await startPractice(page,{bpm:'120'});
  const sample=await page.evaluate(()=>new Promise<{early:boolean,lit:boolean}>(resolve=>{
    const root=document.querySelector('#visual-metronome')!;
    const observer=new MutationObserver(()=>{
      const dot=root.querySelector<HTMLElement & {lightAnimation?:Animation}>('i.current');
      const start=Number(dot?.lightAnimation?.startTime);
      if(!dot||start-performance.now()<25)return;
      observer.disconnect();
      const highlight=dot.querySelector('.visual-metronome-highlight');
      const visible=()=>getComputedStyle(dot).boxShadow!=='none'||Boolean(highlight
        &&Number(getComputedStyle(highlight).opacity)>.01&&getComputedStyle(highlight).boxShadow!=='none');
      const early=visible();
      setTimeout(()=>resolve({early,lit:visible()}),start-performance.now()+120);
    });
    observer.observe(root,{subtree:true,attributes:true,attributeFilter:['class']});
  }));
  expect(sample).toEqual({early:false,lit:true});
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
    const observer = new MutationObserver(records => {
      for (const record of records) {
        const dot = record.target as HTMLElement;
        if (dot.classList.contains('current')) {
          // The animation's scheduled start, not the callback's wall clock:
          // the seam assertion then measures the musical handoff itself.
          timeline.push({ at: Number((dot as HTMLElement & { lightAnimation?: Animation }).lightAnimation?.startTime ?? 0), dot: dots.indexOf(dot) });
        }
      }
    });
    observer.observe(dots[0].parentElement!.parentElement!, { subtree: true, attributes: true, attributeFilter: ['class'] });
  });
  await page.getByRole('button', { name: /Start practice/ }).click();
  await page.waitForFunction(() => ((window as any).__lightEvents as unknown[]).length >= 6, undefined, { timeout: 12000 });
  const events = await page.evaluate(() => (window as any).__lightEvents) as Array<{ at: number; dot: number }>;
  // The count-in's four beats light dots 0..3, then the first exercise
  // downbeat must light the accented dot 0 again, followed by dot 1.
  expect(events.slice(0, 4).map(event => event.dot), 'count-in lights one dot per beat').toEqual([0, 1, 2, 3]);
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
    const observer = new MutationObserver(records => {
      for (const record of records) {
        const dot = record.target as HTMLElement;
        if (dot.classList.contains('current')) {
          // The animation's scheduled start, not the callback's wall clock:
          // the seam assertion then measures the musical handoff itself.
          timeline.push({ at: Number((dot as HTMLElement & { lightAnimation?: Animation }).lightAnimation?.startTime ?? 0), dot: dots.indexOf(dot) });
        }
      }
    });
    observer.observe(dots[0].parentElement!.parentElement!, { subtree: true, attributes: true, attributeFilter: ['class'] });
  });
  await page.getByRole('button', { name: /Start practice/ }).click();
  await page.waitForFunction(() => ((window as any).__halfBarLightEvents as unknown[]).length >= 4, undefined, { timeout: 12000 });
  const events = await page.evaluate(() => (window as any).__halfBarLightEvents) as Array<{ at: number; dot: number }>;
  expect(events.slice(0, 2).map(event => event.dot), 'half a bar lights the last two beats of the bar').toEqual([2, 3]);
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
  await expect.poll(async () => {
    const index = await page.evaluate<number>(readLitIndex);
    return index < 0 ? 'cleared' : index === pausedIndex ? 'frozen' : 'advanced';
  }, { timeout: 4000, intervals: [100] }).toBe('advanced');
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

test('pulse holds its neutral transform between beats and releases it on pause', async ({ page }) => {
  await startPractice(page, { bpm: '120', subdivision: '4' });
  const dot = page.locator('.visual-metronome-beats i').first();
  await expect.poll(() => dot.evaluate(element => {
    const animation = element.getAnimations()[0];
    return animation?.playState === 'finished'
      && animation.effect?.getComputedTiming().progress === 1
      && getComputedStyle(element).transform === 'matrix(1, 0, 0, 1, 0, 0)';
  })).toBe(true);
  await page.getByRole('button', { name: /Pause/ }).click();
  await expect.poll(() => dot.evaluate(element => element.getAnimations().length)).toBe(0);
  await expect(dot).toHaveCSS('transform', 'none');
});

test('sixteenths only change the accessible label on beat boundaries in normal playback', async ({ page }) => {
  await startPractice(page, { bpm: '120', subdivision: '4' });
  const metronome = page.locator('#visual-metronome');
  await expect(metronome).toHaveAttribute('aria-label', /PLAY, beat/);
  const labels = await metronome.evaluate(root => new Promise<string[]>(resolve => {
    const changes: string[] = [];
    const observer = new MutationObserver(records => {
      for (const record of records) changes.push(record.oldValue ?? '');
      if (changes.length >= 4) { observer.disconnect(); resolve(changes); }
    });
    observer.observe(root, { attributes: true, attributeFilter: ['aria-label'], attributeOldValue: true });
  }));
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
  for (const [value, steps] of [['1', 1], ['2', 2], ['4', 4]] as const) {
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
  const accents = await page.evaluate(() => [...document.querySelectorAll('.visual-metronome-beat-group')]
    .map(group => getComputedStyle(group.querySelector('.visual-metronome-beat .visual-metronome-highlight')!).backgroundColor));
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

test('subdivision lights advance one click at a time and a reset restarts them', async ({ page }) => {
  await startPractice(page, { bpm: '120', subdivision: '2' });
  const readSequence = () => page.evaluate(() => new Promise<number[]>(resolve => {
    const seen: number[] = [];
    const root = document.querySelector('#visual-metronome')!;
    const dots = [...root.querySelectorAll('.visual-metronome-beats i')];
    const observer = new MutationObserver(records => {
      for (const record of records) {
        const dot = record.target as HTMLElement;
        if (dot.classList.contains('current')) seen.push(dots.indexOf(dot));
      }
      if (seen.length >= 8) { observer.disconnect(); resolve(seen); }
    });
    observer.observe(root, { subtree: true, attributes: true, attributeFilter: ['class'] });
  }));
  const eighths = await readSequence();
  for (let i = 1; i < eighths.length; i++) {
    expect(eighths[i], 'eighth-note lights advance one indicator at a time').toBe((eighths[i - 1] + 1) % 8);
  }
  // Main beats keep their own larger indicator at every second step.
  const mainIndexes = await page.evaluate(() => [...document.querySelectorAll('.visual-metronome-beats i')]
    .flatMap((dot, index) => dot.classList.contains('visual-metronome-beat') ? [index] : []));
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
