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

async function playScriptedPerformance(page: import('@playwright/test').Page) {
  await setTempo(page, '240');
  await page.locator('.start-button').click();
  // Play every scheduled note on its exact audio-clock time. The event
  // timestamp is authoritative, so the same script produces the same score and
  // stars in every run and with observation on or off.
  await page.evaluate(async () => {
    const runtime = window as unknown as {
      rudiment: {
        audioDiagnostics(): {
          activeRun: boolean;
          referenceSchedule?: Array<{ performanceTime: number; beat: number; instrument: string }>;
        };
      };
    };
    const keys: Record<string, string> = {
      snare: 'j',
      kick: 'k',
      closed_hat: 'h',
      open_hat: 'o',
      pedal_hat: 'n',
      tom1: 't',
      tom2: 'y',
      tom3: 'u',
      ride: 'p',
      crash: 'c',
    };
    const seen = new Set<string>();
    for (;;) {
      const audio = runtime.rudiment.audioDiagnostics();
      const due = (audio.referenceSchedule ?? [])
        .filter(
          (entry) =>
            Number.isFinite(entry.performanceTime) &&
            entry.performanceTime <= performance.now() + 4 &&
            !seen.has(`${entry.performanceTime.toFixed(2)}|${entry.beat}|${entry.instrument}`),
        )
        .sort((a, b) => a.performanceTime - b.performanceTime);
      for (const entry of due) {
        const key = `${entry.performanceTime.toFixed(2)}|${entry.beat}|${entry.instrument}`;
        seen.add(key);
        const mapping = keys[entry.instrument];
        if (!mapping) continue;
        const wait = entry.performanceTime - performance.now();
        if (wait > 0) await new Promise((resolve) => setTimeout(resolve, wait));
        const event = new KeyboardEvent('keydown', { key: mapping, bubbles: true });
        Object.defineProperty(event, 'timeStamp', { value: entry.performanceTime });
        window.dispatchEvent(event);
      }
      if (!runtime.rudiment.audioDiagnostics().activeRun) break;
      await new Promise((resolve) => setTimeout(resolve, 8));
    }
  });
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
  await openApp(page);
  await setCountIn(page, '0');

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
  expect(off.latest?.summary?.score ?? null).toBe(on.latest?.summary?.score ?? null);
  expect(off.latest?.stars ?? null).toBe(on.latest?.stars ?? null);
});

test('ordinary play works in both views with count-in on and observation off', async ({ page }) => {
  test.setTimeout(120_000);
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
