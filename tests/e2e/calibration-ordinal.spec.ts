import { expect, test } from '@playwright/test';

// Issue #286: the ten audible measurement cues must display exactly 1/10
// through 10/10 in order, driven by each audio-scheduled cue itself — never
// by a hit or a closed window. The two settling cues are unnumbered pulses.
// The same guided calibration surface is also offered on the first-run
// onboarding page and drives the shared session, persistence and controls.

// Twelve cues 750 ms apart (two settling cues, then the ten measured ones).

async function installCalibrationStub(
  page: import('@playwright/test').Page,
  cues: number[],
) {
  await page.evaluate(stubbedCues => {
    (window as any).rudiment.startCalibration = () => Promise.resolve(stubbedCues);
    (window as any).__samples = [];
    const sample = () => {
      const label = document.querySelector('.onboarding-calibration .cal-label')?.textContent ?? '';
      const beat = document.querySelector('.onboarding-calibration .cal-beat')?.textContent ?? '';
      (window as any).__samples.push({ at: performance.now(), label, beat });
    };
    setInterval(sample, 60);
  }, cues);
}

test('all ten measured cues count 1/10 through 10/10 in order on onboarding', async ({ page }) => {
  test.setTimeout(45_000);
  await page.goto('/');
  await expect(page.locator('#onboarding')).toBeVisible();
  // The shared instructional copy never describes the settling beats as a
  // numbered practice phase on either surface.
  await expect(page.locator('#onboarding')).not.toContainText(/first two|don't count/);
  await expect(page.locator('#onboarding')).not.toContainText(/Practice \d\/\d/);

  const invoke = await page.evaluate(() => performance.now());
  // Leave a full four-beat count-in headroom before the first settling cue,
  // like the real audio-scheduled schedule.
  const base = invoke + 4000;
  const cues = Array.from({ length: 12 }, (_, index) => base + index * 750);
  await installCalibrationStub(page, cues);

  await page.locator('.onboarding-calibration').getByRole('button', { name: 'Start guided calibration' }).click();
  await expect(page.locator('.onboarding-calibration .cal-status')).toBeVisible();

  // Strike the two settling cues and the measured cues 1-3, 5-10 on beat;
  // measured cue 4 is left to expire as a miss, and one extra strike lands
  // between cues 4 and 5. Ordinals must never move because of any of that.
  // The keyboard demo hit is stamped when the event arrives, so a late timer
  // callback becomes a late hit and can be rejected as a calibration outlier
  // (Quality assurance run 50671035544). Sleep until shortly before the
  // target and spin the last few milliseconds: the busy wait is bounded (at
  // most 25 ms per strike) and removes timer slack without touching the
  // assertions.
  const strikeAt = (at: number) =>
    page.evaluate(
      ({ at }) =>
        new Promise<void>(resolve => {
          const fire = () => {
            window.dispatchEvent(new KeyboardEvent('keydown', { key: 'j', bubbles: true }));
            resolve();
          };
          const tick = () => {
            const remaining = at - performance.now();
            if (remaining <= 0) fire();
            else if (remaining <= 25) {
              while (performance.now() < at) {
                /* bounded spin */
              }
              fire();
            } else setTimeout(tick, Math.min(remaining - 20, 100));
          };
          tick();
        }),
      { at },
    );
  // The extra strike is scheduled first and awaited last: strikeAt now
  // resolves when its hit fires, so awaiting it in place would schedule it
  // after the measured phase instead of between cues 4 and 5.
  const extraStrike = strikeAt(cues[4] + 400);
  await strikeAt(cues[0] + 100);
  await strikeAt(cues[1] + 100);
  for (const index of [2, 3, 5, 6, 7, 8, 9, 10, 11]) {
    await strikeAt(cues[index] + 100);
  }
  await extraStrike;

  await expect(page.locator('.onboarding-calibration .cal-suggested')).toHaveText(/\+[1-9]\d+ ms/, {
    timeout: 20_000,
  });

  const samples = await page.evaluate(() => (window as any).__samples as { at: number; label: string; beat: string }[]);
  const measured = samples
    .map(sample => ({ label: sample.label, ordinal: /Calibrating (\d+)\/10/.exec(sample.label)?.[1] }))
    .filter(sample => sample.ordinal !== undefined)
    .map(sample => Number(sample.ordinal));
  expect(measured.length, 'the measured phase was sampled').toBeGreaterThan(20);
  // Every ordinal is presented exactly once per cue: monotonically ascending
  // by exactly one, 1 through 10, with no premature advance, repeated 10,
  // zero, skipped or duplicated ordinal — even with a missed beat and an
  // extra strike in between.
  expect(measured[0]).toBe(1);
  for (let index = 1; index < measured.length; index += 1) {
    // Ascending by exactly one step per audible cue: no premature advance,
    // no repeated terminal 10, no regression to a lower ordinal between
    // clicks — a missed beat and the extra strike never move it.
    expect(measured[index] - measured[index - 1], `ordinal step at sample ${index}`).toBeLessThanOrEqual(1);
    expect(measured[index], `ordinal never regresses at sample ${index}`).toBeGreaterThanOrEqual(measured[index - 1]);
  }
  const firstOccurrences = [...new Set(measured)];
  expect(firstOccurrences).toEqual([1, 2, 3, 4, 5, 6, 7, 8, 9, 10]);

  const labels = samples.map(sample => sample.label);
  expect(labels.some(label => label.includes("Get ready — listen for the count-in"))).toBe(true);
  // The settling cues are unnumbered pulses with the measured phase's own
  // concise instruction; no numbered practice copy ever appears.
  const practiceSamples = samples.filter(sample => sample.label === 'Strike on each click');
  expect(practiceSamples.length).toBeGreaterThan(4);
  expect(practiceSamples.every(sample => sample.beat === '·')).toBe(true);
  expect(labels.some(label => /don't count|first two hits/.test(label))).toBe(false);

  // Count-in beats count down 4, 3, 2, 1 at the audible count-in clicks.
  const countIn = samples
    .map(sample => sample.beat)
    .filter(beat => ['1', '2', '3', '4'].includes(beat));
  expect([...new Set(countIn)]).toEqual(['4', '3', '2', '1']);

  // One missed beat plus one uncounted extra strike, everything else usable.
  await expect(page.locator('.onboarding-calibration .cal-result')).toContainText(
    'From 9 of 10 measured beats · 1 missed · 0 rejected as outliers · 1 uncounted extra hits',
  );
  await page.locator('.onboarding-calibration').getByRole('button', { name: 'Apply offset' }).click();
  await expect(page.locator('.onboarding-calibration .cal-value')).toHaveText(/\+[1-9]\d+ ms/);

  // Entering the workspace keeps the applied offset; it is still persisted
  // when the startup setup is shown again on reload (checked below).
  await page.getByRole('button', { name: 'Enter practice workspace' }).click();
  await expect(page.locator('main.app')).not.toHaveAttribute('inert', '');

  // The applied offset persists across a reload and shows on the onboarding
  // calibration surface, the only place calibration is exposed (issue 345).
  await page.reload();
  await expect(page.locator('#onboarding')).toBeVisible();
  await expect(page.locator('.onboarding-calibration .cal-value')).toHaveText(/\+[1-9]\d+ ms/, {
    timeout: 15_000,
  });
});

// Issue #308: cancellation must release every owned timer and audio callback.
// A pending preparation promise that resolves after cancellation is stale and
// must never schedule count-in or cue timers.
test('cancelling while preparing leaves no pending cues or callbacks', async ({ page }) => {
  test.setTimeout(30_000);
  const errors: string[] = [];
  page.on('pageerror', error => errors.push(String(error)));
  await page.goto('/');
  await expect(page.locator('#onboarding')).toBeVisible();
  const invoke = await page.evaluate(() => performance.now());
  const cues = Array.from({ length: 12 }, (_, index) => invoke + 4000 + index * 750);
  await page.evaluate(stubbedCues => {
    (window as any).__resolveCalibration = null;
    (window as any).__stubbedCues = stubbedCues;
    (window as any).rudiment.startCalibration = () =>
      new Promise<number[]>(resolve => {
        (window as any).__resolveCalibration = resolve;
      });
  }, cues);

  await page.locator('.onboarding-calibration').getByRole('button', { name: 'Start guided calibration' }).click();
  await expect(page.locator('.onboarding-calibration .cal-label')).toHaveText('Preparing audio…');
  await page.locator('.onboarding-calibration').getByRole('button', { name: 'Cancel calibration' }).click();
  const start = page.locator('.onboarding-calibration').getByRole('button', { name: 'Start guided calibration' });
  await expect(start).toBeVisible();

  // The in-flight preparation resolves only after the cancellation.
  await page.evaluate(() => (window as any).__resolveCalibration((window as any).__stubbedCues));
  // Long enough for the first count-in timer to have fired if it leaked.
  await page.waitForTimeout(2000);
  await expect(page.locator('.onboarding-calibration .cal-status')).toHaveCount(0);
  await expect(page.locator('.onboarding-calibration .cal-result')).toHaveCount(0);
  await expect(start).toBeVisible();
  expect(errors, `page errors: ${errors.join('\n')}`).toEqual([]);
});

// Issue #308: each cancel/restart cycle must clear its pending timeouts before
// their WASM closures are dropped. Otherwise repeated cancellation invokes
// freed callbacks and raises recurring closure errors.
test('repeated cancel and restart leaves no stale calibration callbacks', async ({ page }) => {
  test.setTimeout(45_000);
  const errors: string[] = [];
  page.on('pageerror', error => errors.push(String(error)));
  await page.goto('/');
  await expect(page.locator('#onboarding')).toBeVisible();
  const invoke = await page.evaluate(() => performance.now());
  const cues = Array.from({ length: 12 }, (_, index) => invoke + 3000 + index * 750);
  await installCalibrationStub(page, cues);
  const start = page.locator('.onboarding-calibration').getByRole('button', { name: 'Start guided calibration' });

  for (let round = 0; round < 3; round += 1) {
    await expect(start).toBeVisible();
    await start.click();
    await expect(page.locator('.onboarding-calibration .cal-label')).toHaveText('Get ready — listen for the count-in');
    await page.locator('.onboarding-calibration').getByRole('button', { name: 'Cancel calibration' }).click();
    await expect(start).toBeVisible();
  }

  // Count-in, cue and window-closure timers from the cancelled attempts would
  // fire in this window if they had not been cleared.
  await page.waitForTimeout(4000);
  await expect(page.locator('.onboarding-calibration .cal-status')).toHaveCount(0);
  expect(errors, `page errors: ${errors.join('\n')}`).toEqual([]);
});

test('entering the workspace mid-attempt stops calibration cleanly without saving', async ({ page }) => {
  test.setTimeout(30_000);
  await page.goto('/');
  await expect(page.locator('#onboarding')).toBeVisible();
  const invoke = await page.evaluate(() => performance.now());
  const cues = Array.from({ length: 12 }, (_, index) => invoke + 6000 + index * 750);
  await installCalibrationStub(page, cues);
  await page.locator('.onboarding-calibration').getByRole('button', { name: 'Start guided calibration' }).click();
  await expect(page.locator('.onboarding-calibration .cal-status')).toBeVisible();

  await page.getByRole('button', { name: 'Enter practice workspace' }).click();
  await expect(page.locator('main.app')).not.toHaveAttribute('inert', '');
  await expect(page.locator('#onboarding')).toBeHidden();

  // Leaving the active surface cancels the attempt: the session is idle and
  // the saved offset is untouched. Reopening startup setup after a reload
  // shows the calibration surface back at rest (issue 345).
  await page.reload();
  await expect(page.locator('#onboarding')).toBeVisible();
  await expect(page.locator('.onboarding-calibration .cal-value')).toHaveText('+0 ms');
  await expect(page.locator('.onboarding-calibration').getByRole('button', { name: 'Start guided calibration' })).toBeVisible();
  await expect(page.locator('.onboarding-calibration .cal-status')).toHaveCount(0);
});

test('a remembered kit arriving mid-attempt neither dismisses onboarding nor cancels calibration', async ({ page }) => {
  test.setTimeout(45_000);
  await page.addInitScript(() => {
    localStorage.setItem('rudiment-midi-input', 'returning-kit');
    const input = {
      id: 'returning-kit',
      name: 'Returning Kit',
      manufacturer: 'Test',
      type: 'input',
      state: 'connected',
      connection: 'open',
      onmidimessage: null,
      onstatechange: null,
      open: async () => input,
      close: async () => input,
    };
    const access = {
      inputs: new Map([[input.id, input]]),
      outputs: new Map(),
      sysexEnabled: false,
      onstatechange: null,
    };
    Object.defineProperty(navigator, 'permissions', {
      configurable: true,
      value: { query: async () => ({ state: 'granted', onchange: null }) },
    });
    Object.defineProperty(navigator, 'requestMIDIAccess', {
      configurable: true,
      value: () =>
        new Promise(resolve => {
          (window as any).__resolveAccess = resolve;
        }),
    });
  });
  await page.goto('/');
  await expect(page.locator('#onboarding')).toBeVisible();
  const invoke = await page.evaluate(() => performance.now());
  const cues = Array.from({ length: 12 }, (_, index) => invoke + 12_000 + index * 750);
  await installCalibrationStub(page, cues);
  await page.locator('.onboarding-calibration').getByRole('button', { name: 'Start guided calibration' }).click();
  await expect(page.locator('.onboarding-calibration .cal-status')).toBeVisible();

  // The configured kit reports connected while the attempt is running.
  await page.evaluate(() => (window as any).__resolveAccess({
    inputs: new Map([[ 'returning-kit', {
      id: 'returning-kit', name: 'Returning Kit', manufacturer: 'Test', type: 'input',
      state: 'connected', connection: 'open',
      onmidimessage: null, onstatechange: null,
      open: async () => ({}), close: async () => ({}),
    }]]),
    outputs: new Map(),
    sysexEnabled: false,
    onstatechange: null,
  }));
  await page.waitForTimeout(1500);
  // Mid-calibration the page must neither auto-dismiss onboarding nor cancel
  // the running attempt.
  await expect(page.locator('#onboarding')).toBeVisible();
  await expect(page.locator('.onboarding-calibration .cal-status')).toBeVisible();
  await expect(page.locator('main.app')).toHaveAttribute('inert', '');

  // The user can still finish deliberately: entering the workspace closes
  // onboarding and stops the attempt as usual.
  await page.getByRole('button', { name: 'Enter practice workspace' }).click();
  await expect(page.locator('#onboarding')).toBeHidden();
  await expect(page.locator('main.app')).not.toHaveAttribute('inert', '');
});

// Issue 347 F4: the calibration cue times are projected into the performance
// clock. While getOutputTimestamp() is unusable and output latency is not yet
// established, that projection misses the output latency, and the saved offset
// absorbs the error (6-12 ms measured). The bridge now waits, bounded, for a
// usable output clock before scheduling. This test keeps the clock cold while
// the attempt starts, then makes it usable, and strikes every cue at its true
// audible time: a contaminated projection would report the output latency as
// the suggested offset instead of ~0.
test('a cold output clock cannot contaminate the suggested calibration offset', async ({ page }) => {
  test.setTimeout(90_000);
  await page.addInitScript(() => {
    let warmed = false;
    Object.assign(window, { __setWarmClock: () => { warmed = true; } });
    Object.defineProperty(AudioContext.prototype, 'outputLatency', { get: () => (warmed ? 0.024 : 0) });
    AudioContext.prototype.getOutputTimestamp = function () {
      return warmed
        ? { contextTime: this.currentTime - 0.024, performanceTime: performance.now() }
        : { contextTime: 0, performanceTime: 0 };
    };
    const start = AudioBufferSourceNode.prototype.start;
    AudioBufferSourceNode.prototype.start = function (...args) {
      const name = (window as any).rudiment?.identifyMetronomeBuffer?.(this.buffer);
      if (name?.startsWith('woodblock')) {
        // Physical audible time of this scheduled cue.
        const audible = performance.now() + ((args[0] ?? 0) - this.context.currentTime + 0.024) * 1000;
        setTimeout(
          () => window.dispatchEvent(new KeyboardEvent('keydown', { key: 'j', bubbles: true })),
          Math.max(0, audible - performance.now()),
        );
      }
      return start.apply(this, args);
    };
  });
  await page.goto('/');
  await expect(page.locator('#onboarding')).toBeVisible();
  // Warm the modelled output clock after a fixed number of frames, so the
  // attempt starts against the unusable clock and the guard has to wait.
  await page.evaluate(() => {
    let frames = 0;
    const tick = () => {
      frames += 1;
      if (frames >= 20) (window as any).__setWarmClock();
      else requestAnimationFrame(tick);
    };
    requestAnimationFrame(tick);
  });
  await page.locator('.onboarding-calibration').getByRole('button', { name: 'Start guided calibration' }).click();
  const suggested = page.locator('.onboarding-calibration .cal-suggested');
  await expect(suggested).toHaveText(/[+-]\d+ ms/, { timeout: 45_000 });
  const value = Number((await suggested.textContent())?.replace(/[^\d+.-]/g, '') ?? Number.NaN);
  expect(Math.abs(value), `suggested offset ${value} ms`).toBeLessThan(12);
});
