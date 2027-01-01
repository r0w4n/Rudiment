import { expect, openApp, selectDisplayMode, setCountIn, test } from './fixtures';
import { setTempo } from './rudiment-helpers';

// Issue 848/847: Coach is a quiet, default-on observer of ordinary
// performances, not a session mode, and the timing cue is independent app
// feedback with its own setting. These checks cover the removed toggle, the
// persisted settings migration, identical ordinary results on/off, both score
// views and count-in states.

async function openSettings(page: import('@playwright/test').Page) {
  await page.getByRole('button', { name: 'Open settings' }).click();
  await expect(page.locator('#settings-dialog')).toHaveClass(/open/);
}

async function closeSettings(page: import('@playwright/test').Page) {
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await expect(page.locator('#settings-dialog')).not.toHaveClass(/open/);
}

// Simulated Web MIDI input that plays every written reference note at its
// exact scheduled performance time, so ordinary results are identical in every
// run and with Coach observation on or off.
async function installScoredHitHarness(page: import('@playwright/test').Page) {
  await page.addInitScript(() => {
    const input = {
      id: 'coach-848-harness-kit',
      name: 'Coach 848 Harness Kit',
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
    Object.assign(window, { __coach848Input: input });
    const dispatched = new Set<string>();
    const step = () => {
      const runtime = window as unknown as {
        rudiment?: {
          audioDiagnostics(): {
            referenceSchedule: Array<{ performanceTime: number; beat: number; instrument: string }>;
          };
        };
        __coach848Input?: { dispatch: (data: number[], timestamp: number) => void };
      };
      if (runtime.rudiment?.audioDiagnostics && runtime.__coach848Input) {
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
          runtime.__coach848Input.dispatch([0x99, note, 100], entry.performanceTime);
        }
      }
      requestAnimationFrame(step);
    };
    requestAnimationFrame(step);
  });
}

async function playScriptedPerformance(page: import('@playwright/test').Page) {
  await openSettings(page);
  await page.getByLabel('Reference drum timing').selectOption('notes');
  await closeSettings(page);
  await setTempo(page, '240');
  await page.locator('.start-button').click();
  const dialog = page.getByRole('dialog', { name: 'Session Complete' });
  await expect(dialog).toBeVisible({ timeout: 30_000 });
  const summary = await dialog.evaluate((node) => {
    const text = (selector: string) => node.querySelector(selector)?.textContent?.trim() ?? '';
    return {
      score: text('.summary-score strong'),
      stars: node.querySelectorAll('.summary-run-stars svg').length,
      classification: text('.summary-classification'),
      breakdown: [...node.querySelectorAll('.breakdown-row')].map((row) => row.textContent?.trim() ?? '').join('|'),
      resultTitle: text('#result-title'),
    };
  });
  const latest = await page.evaluate(async () => {
    const history = await (window as any).rudiment.loadSessions();
    return history[history.length - 1] ?? null;
  });
  return { summary, latest };
}

test('Coach has no button or session mode and both quiet settings persist', async ({ page }) => {
  await openApp(page);
  await expect(page.getByRole('button', { name: 'Coach', exact: true })).toHaveCount(0);
  await expect(page.locator('.adaptive-button')).toHaveCount(0);
  await expect(page.locator('.adaptive-status')).toHaveCount(0);
  await expect(page.locator('.coach-plan')).toHaveCount(0);

  await openSettings(page);
  await expect(page.getByLabel('Coach observation')).toBeChecked();
  await expect(page.getByLabel('Timing cue')).toBeChecked();
  await page.getByLabel('Coach observation').uncheck();
  await closeSettings(page);

  // Observation off persists and leaves ordinary controls, the timing key and
  // the independent timing cue untouched.
  await page.reload();
  await expect(page.locator('#view-toggle')).toBeVisible({ timeout: 20_000 });
  await openSettings(page);
  await expect(page.getByLabel('Coach observation')).not.toBeChecked();
  await expect(page.getByLabel('Timing cue')).toBeChecked();
  await closeSettings(page);
  await expect(page.locator('.coach-cue')).toHaveCount(1);
  await expect(page.getByRole('button', { name: /Start/ })).toBeEnabled();

  // The timing cue setting can be turned off independently.
  await openSettings(page);
  await page.getByLabel('Timing cue').uncheck();
  await closeSettings(page);
  await expect(page.locator('.coach-cue')).toHaveCount(0);
});

test('ordinary scoring, stars and saved history match with observation on and off', async ({ page }) => {
  test.setTimeout(90_000);
  await installScoredHitHarness(page);
  await openApp(page);
  await setCountIn(page, '0');
  // One settling run before measurement keeps the timed harness past first-run
  // audio start-up jitter on both sides of the comparison.
  await playScriptedPerformance(page);
  const settle = page.getByRole('dialog', { name: 'Session Complete' });
  await settle.getByRole('button', { name: 'Back to score' }).click();
  await expect(settle).toBeHidden();

  const on = await playScriptedPerformance(page);
  const dialog = page.getByRole('dialog', { name: 'Session Complete' });
  await expect(dialog.locator('.coach-offer, .coach-guidance, .coach-plan')).toHaveCount(0);
  await dialog.getByRole('button', { name: 'Back to score' }).click();
  await expect(dialog).toBeHidden();

  await openSettings(page);
  await page.getByLabel('Coach observation').uncheck();
  await closeSettings(page);
  await setCountIn(page, '0');
  const off = await playScriptedPerformance(page);

  expect(off.summary.score).toBe(on.summary.score);
  expect(off.summary.stars).toBe(on.summary.stars);
  expect(off.summary.classification).toBe(on.summary.classification);
  expect(off.summary.breakdown).toBe(on.summary.breakdown);
  expect(off.summary.resultTitle).toBe(on.summary.resultTitle);
  // Timing metrics are floating-point means over exact scheduled timestamps;
  // round sub-microsecond noise when comparing the two persisted records.
  const stable = (value: unknown) =>
    JSON.parse(JSON.stringify(value), (_key, item: unknown) =>
      typeof item === 'number' ? Math.round(item * 1e6) / 1e6 : item,
    );
  expect(stable(off.latest.summary)).toEqual(stable(on.latest.summary));
  expect(stable(off.latest.aggregates)).toEqual(stable(on.latest.aggregates));
  expect(off.latest.aggregates.stars).toBe(on.latest.aggregates.stars);
});

test('ordinary play works in both views with count-in on and observation off', async ({ page }) => {
  test.setTimeout(120_000);
  await installScoredHitHarness(page);
  await openApp(page);
  await openSettings(page);
  await page.getByLabel('Coach observation').uncheck();
  await closeSettings(page);

  for (const view of ['Notation', 'Highway'] as const) {
    await selectDisplayMode(page, view);
    await setCountIn(page, '1');
    await playScriptedPerformance(page);
    const dialog = page.getByRole('dialog', { name: 'Session Complete' });
    await expect(dialog.locator('.coach-offer, .coach-guidance, .coach-plan')).toHaveCount(0);
    await expect(page.locator('.coach-cue')).toHaveCount(1);
    await dialog.getByRole('button', { name: 'Back to score' }).click();
    await expect(dialog).toBeHidden();
  }
});
