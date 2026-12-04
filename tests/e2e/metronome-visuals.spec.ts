import { test, expect } from './fixtures';

// Regression tests for the visual metronome's beat-time correctness:
// - the sweep needle must never fall back to its CSS centre during the
//   scheduler look-ahead (the forward re-anchor seek produced a visible
//   centre-hold then snap at every even beat);
// - the beat-dot pulses must arm exactly on integer beats (subdivision
//   steps used to re-seek the same dot's pulse, sliding it up to three
//   quarters of a beat late at sixteenth-note subdivision);
// - the current-dot highlight must be pre-armed on the animation timeline
//   at the scheduled beat instead of toggled at frame time.
// F16 follow-up: the metronome caches its root element and the needle's
// effect duration to keep steady-state arming free of DOM queries and
// effect-timing reads inside the playhead's callback batch. A resize drops
// the cached needle so the sweep re-measures; this must not stall or hold
// the pendulum afterwards.

async function startPractice(page: any, options: { subdivision?: string; bpm?: string } = {}) {
  await page.goto('/');
  await page.getByRole('button', { name: 'Open settings' }).click();
  await page.locator('#settings-dialog').getByLabel('Count-in').selectOption('0');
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

test('sweep needle never snaps back to centre between beats', async ({ page }) => {
  await startPractice(page, { bpm: '120' });
  await expect(page.locator('#visual-metronome')).toHaveClass(/active/);
  // Sample the needle's horizontal position every animation frame once the
  // pendulum is running (after the first scheduled beat). The defect held
  // the needle exactly at the CSS centre for the whole ~100 ms look-ahead
  // before every even beat (about a tenth of every cycle at this tempo); a
  // healthy pendulum only passes through the centre at speed.
  const samples = await page.evaluate(() => new Promise<number[]>(resolve => {
    const root = document.querySelector('#visual-metronome') as HTMLElement;
    const needle = document.querySelector('.visual-metronome-sweep i') as HTMLElement;
    const sweep = document.querySelector('.visual-metronome-sweep') as HTMLElement;
    const rect = sweep.getBoundingClientRect();
    const centre = rect.left + rect.width / 2;
    const waitRunning = () => {
      if (!root.getAttribute('aria-label')?.includes('beat ')) { requestAnimationFrame(waitRunning); return; }
      // Skip the audio warm-up window: the very first scheduled beat can
      // straddle the AudioContext's cold start, which is unrelated to the
      // steady-state needle motion this test verifies.
      setTimeout(() => {
        const xs: number[] = [];
        const startedAt = performance.now();
        const tick = () => {
          if (performance.now() - startedAt >= 1800) { resolve(xs); return; }
          xs.push(needle.getBoundingClientRect().left + needle.getBoundingClientRect().width / 2 - centre);
          requestAnimationFrame(tick);
        };
        requestAnimationFrame(tick);
      }, 1200);
    };
    waitRunning();
  }));
  expect(samples.length).toBeGreaterThan(40);
  const travel = Math.max(...samples.map(Math.abs));
  expect(travel).toBeGreaterThan(8);
  // At 120 BPM, display refresh can repeatedly sample a healthy pendulum
  // exactly at its centre. Only consecutive near-centre frames indicate a hold.
  for(let i=1;i<samples.length;i++){
    expect(Math.max(Math.abs(samples[i-1]),Math.abs(samples[i]))).toBeGreaterThan(1);
  }
});

test('needle keeps sweeping after a resize invalidates the cached sweep', async ({ page }) => {
  await startPractice(page, { bpm: '120' });
  await expect(page.locator('#visual-metronome')).toHaveClass(/active/);
  const size = page.viewportSize()!;
  // Shrink the height without crossing the 600 px compact-layout breakpoint,
  // so only the resize handler's needle invalidation is exercised.
  await page.setViewportSize({ width: size.width, height: size.height - 100 });
  const samples = await page.evaluate(() => new Promise<number[]>(resolve => {
    const sweep = document.querySelector('.visual-metronome-sweep') as HTMLElement;
    const needle = sweep.querySelector('i') as HTMLElement;
    const rect = sweep.getBoundingClientRect();
    const centre = rect.left + rect.width / 2;
    const xs: number[] = [];
    const tick = () => {
      // Skip the window before the next scheduled even beat re-arms the
      // needle: during it the cached animation is deliberately absent and
      // the needle holds its CSS centre, unrelated to steady-state motion.
      if (!needle.getAnimations().length) { requestAnimationFrame(tick); return; }
      // Also skip the frames immediately after the real viewport change:
      // while the compositor rebuilds the sweep's layer during the resize,
      // the main thread can read the needle's CSS base position (the exact
      // centre) for a frame or two even though the compositor animation
      // stays attached, which is unrelated to the re-armed steady-state
      // motion the assertions verify.
      setTimeout(() => {
        const startedAt = performance.now();
        const run = () => {
          if (performance.now() - startedAt >= 1500) { resolve(xs); return; }
          xs.push(needle.getBoundingClientRect().left + needle.getBoundingClientRect().width / 2 - centre);
          requestAnimationFrame(run);
        };
        run();
      }, 1200);
    };
    tick();
  }));
  expect(samples.length).toBeGreaterThan(40);
  const travel = Math.max(...samples.map(Math.abs));
  expect(travel).toBeGreaterThan(8);
  for (let i = 1; i < samples.length; i++) {
    expect(Math.max(Math.abs(samples[i - 1]), Math.abs(samples[i]))).toBeGreaterThan(1);
  }
  // The re-armed sweep must keep the same tempo-derived half-cycle.
  const duration = await page.locator('.visual-metronome-sweep i').evaluate(needle =>
    Number(needle.getAnimations()[0]?.effect?.getTiming().duration));
  expect(duration).toBeCloseTo(500, 0);
});

test('beat dot pulses arm exactly on integer beats under sixteenth subdivision', async ({ page }) => {
  await page.addInitScript(() => { (window as any).__RUDIMENT_PERF__ = true; });
  await startPractice(page, { bpm: '120', subdivision: '4' });
  const result = await page.evaluate(() => new Promise(resolve => {
    const root = document.querySelector('#visual-metronome') as HTMLElement;
    const steps = new Map<number, number>();
    const observer = new MutationObserver(() => {
      steps.set(Number(root.getAttribute('data-pulse')), Number(root.getAttribute('data-scheduled-at')));
    });
    observer.observe(root, { attributes: true, attributeFilter: ['data-pulse'] });
    setTimeout(() => {
      observer.disconnect();
      const dots = [...root.querySelectorAll('.visual-metronome-beats i')] as (HTMLElement & { pulseAnimation?: Animation })[];
      const times = [...steps.entries()].sort((a, b) => a[0] - b[0]);
      resolve({ times, pulses: dots.map(dot => dot.pulseAnimation ? dot.pulseAnimation.startTime : null) });
    }, 2400);
  }));
  const { times, pulses } = result as { times: Array<[number, number]>; pulses: Array<number | null> };
  expect(times.length).toBeGreaterThan(8);
  expect(pulses.some(start => start !== null)).toBe(true);
  // One-beat duration from the STEADY-STATE beats (early beats can straddle
  // audio warm-up), using the median delta to reject outliers.
  const subdivision = 4;
  const beatTimes = times.filter(([step]) => step % subdivision === 0);
  expect(beatTimes.length).toBeGreaterThan(3);
  const deltas = beatTimes.slice(1).map(([, t], i) => t - beatTimes[i][1]).sort((a, b) => a - b);
  const beatMs = deltas[Math.floor(deltas.length / 2)];
  const firstBeatTime = beatTimes[beatTimes.length - 4][1];
  for (const startTime of pulses) {
    if (startTime === null) continue;
    const beats = (startTime - firstBeatTime) / beatMs;
    // The arm must land on a whole beat, within scheduling tolerance.
    expect(Math.abs(beats - Math.round(beats)) * beatMs).toBeLessThan(10);
  }
});

test('current-dot highlight is pre-armed at the scheduled beat', async ({ page }) => {
  await page.addInitScript(() => { (window as any).__RUDIMENT_PERF__ = true; });
  await startPractice(page, { bpm: '120' });
  const result = await page.evaluate(() => new Promise(resolve => {
    const root = document.querySelector('#visual-metronome') as HTMLElement;
    const steps = new Map<number, number>();
    const observer = new MutationObserver(() => {
      steps.set(Number(root.getAttribute('data-pulse')), Number(root.getAttribute('data-scheduled-at')));
    });
    observer.observe(root, { attributes: true, attributeFilter: ['data-pulse'] });
    setTimeout(() => {
      observer.disconnect();
      const dots = [...root.querySelectorAll('.visual-metronome-beats i')] as (HTMLElement & { lightAnimation?: Animation })[];
      resolve({
        times: [...steps.entries()].sort((a, b) => a[0] - b[0]),
        lights: dots.map(dot => dot.lightAnimation ? dot.lightAnimation.startTime : null),
      });
    }, 2400);
  }));
  const { times, lights } = result as { times: Array<[number, number]>; lights: Array<number | null> };
  expect(lights.some(start => start !== null)).toBe(true);
  const beatTimes = times.filter(([step]) => step % 1 === 0);
  const deltas = beatTimes.slice(1).map(([, t], i) => t - beatTimes[i][1]).sort((a, b) => a - b);
  const beatMs = deltas[Math.floor(deltas.length / 2)];
  const anchorTime = beatTimes[beatTimes.length - 4][1];
  for (const startTime of lights) {
    if (startTime === null) continue;
    const beats = (startTime - anchorTime) / beatMs;
    expect(Math.abs(beats - Math.round(beats)) * beatMs).toBeLessThan(10);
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

test('needle traversal follows the exercise tempo map',async({page})=>{
  await startPractice(page,{bpm:'120'});
  await page.evaluate(()=>(window as any).rudiment.startAudio({
    bpm:120,sourceBpm:120,totalBeats:12,exerciseBeats:16,meter:4,subdivision:1,
    tempoMap:[{beat:2,bpm:180}]
  },()=>{},()=>{}));
  const duration=()=>page.locator('.visual-metronome-sweep i').evaluate(needle=>
    Number(needle.getAnimations()[0]?.effect?.getTiming().duration));
  await expect.poll(duration).toBeCloseTo(500,0);
  await expect.poll(duration).toBeCloseTo(60000/180,0);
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
