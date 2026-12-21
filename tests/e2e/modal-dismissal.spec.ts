// Issue 559: a drum hit is a Back/Close action for the topmost dismissible
// modal or nested view only. These specs drive a real Web MIDI input through
// the app so the assertions cover the same hit path a physical kit uses.
import type { Page } from '@playwright/test';
import { test, expect } from './fixtures';

// Installs a Web MIDI drum kit whose input can be driven from the test.
async function installMidiInput(page: Page) {
  await page.addInitScript(() => {
    const input = {
      id: 'modal-dismissal-kit',
      name: 'Modal dismissal kit',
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
      dispatch: (data: number[]) =>
        input.onmidimessage?.({ data: new Uint8Array(data), timeStamp: performance.now() }),
    };
    const access = {
      inputs: new Map([[input.id, input]]),
      outputs: new Map(),
      sysexEnabled: false,
      onstatechange: null,
      addEventListener: () => {},
      removeEventListener: () => {},
    };
    Object.defineProperty(navigator, 'requestMIDIAccess', { configurable: true, value: async () => access });
    Object.defineProperty(navigator, 'permissions', {
      configurable: true,
      value: { query: async () => ({ state: 'granted', onchange: null }) },
    });
    Object.assign(window, { __dismissInput: input });
  });
}

async function waitForMidiInput(page: Page) {
  await page.waitForFunction(() => typeof (window as any).__dismissInput?.onmidimessage === 'function');
}

async function midiHit(page: Page) {
  await page.evaluate(() => (window as any).__dismissInput.dispatch([0x99, 38, 100]));
}

async function seedSession(page: Page) {
  await page.evaluate(async () => {
    await (window as any).rudiment.saveSession({
      id: 'nested-history',
      endedAt: '2026-11-10T18:00:00Z',
      exerciseId: 'single-paradiddle',
      exerciseTitle: 'Single Paradiddle',
      exerciseHash: 'builtin-paradiddle-v1',
      bpm: 80,
      inputMode: 'demo',
      scoringVersion: 'v4',
      toleranceMs: 60,
      latencyMs: 0,
      summary: {
        score: 50,
        matched: 8,
        expected: 10,
        missed: 2,
        extras: 0,
        wrong_instrument: 0,
        mean_abs_error_ms: 20,
        signed_mean_error_ms: 0,
        timing_consistency_ms: 10,
        scoring_version: 'v4',
        results: [],
      },
      observed: [],
      schemaVersion: 1,
      mode: 'performance',
    });
  });
}

test('one MIDI hit returns from a history detail to Stats and the next closes it', async ({ page }) => {
  await installMidiInput(page);
  await page.goto('/');
  await waitForMidiInput(page);
  await seedSession(page);
  await page.reload();
  await waitForMidiInput(page);

  await page.getByRole('button', { name: 'Stats' }).click();
  const history = page.getByRole('dialog', { name: 'Performance history' });
  await expect(history).toBeVisible();
  await history.locator('.stats-session').first().click();
  await expect(page.locator('.result-backdrop')).toBeVisible();

  // One level: the historical result returns to the history list.
  await midiHit(page);
  await expect(page.locator('.result-backdrop')).toBeHidden();
  await expect(history).toBeVisible();
  await expect(page.getByRole('button', { name: /Pause/ })).toHaveCount(0);

  // One level: the history list closes, without starting the exercise.
  await midiHit(page);
  await expect(history).toHaveCount(0);
  await expect(page.getByRole('button', { name: /Pause/ })).toHaveCount(0);

  // Normal drum behaviour resumes once no modal is open.
  await midiHit(page);
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
});

test('one MIDI hit backs out of a nested learning-path roadmap only one level', async ({ page }) => {
  await installMidiInput(page);
  await page.goto('/');
  await waitForMidiInput(page);

  await page.locator('#learning-paths-trigger').click();
  const modal = page.getByRole('dialog', { name: 'Learning paths' });
  await expect(modal).toBeVisible();
  await modal.getByRole('button', { name: 'Continue Foundations → Advanced' }).click();
  const back = modal.getByRole('button', { name: 'Back to all learning paths' });
  await expect(back).toBeVisible();

  // The roadmap closes back to the path overview; the modal stays open.
  await midiHit(page);
  await expect(back).toHaveCount(0);
  await expect(modal).toBeVisible();
  await expect(page.getByRole('button', { name: /Pause/ })).toHaveCount(0);

  // The next hit closes the overview.
  await midiHit(page);
  await expect(modal).toHaveCount(0);
  await expect(page.getByRole('button', { name: /Pause/ })).toHaveCount(0);
});

test('a MIDI hit cancels a nested confirmation and then closes its parent', async ({ page }) => {
  await installMidiInput(page);
  await page.goto('/');
  await waitForMidiInput(page);
  await seedSession(page);
  await page.reload();
  await waitForMidiInput(page);

  await page.getByRole('button', { name: 'Open settings' }).click();
  const settings = page.getByRole('dialog', { name: 'Sound & drums' });
  await expect(settings).toBeVisible();
  await page.getByRole('button', { name: 'Clear history' }).click();
  const confirm = page.locator('#clear-history-dialog');
  await expect(confirm).toBeVisible();

  // The hit dismisses (cancels) the confirmation; it never activates the
  // destructive action or closes the settings drawer behind it.
  await midiHit(page);
  await expect(confirm).toHaveCount(0);
  await expect(settings).toBeVisible();
  await expect(settings).toContainText('1 completed performance(s) stored only in this browser.');

  await midiHit(page);
  await expect(settings).toBeHidden();
  await expect(page.getByRole('button', { name: /Pause/ })).toHaveCount(0);
});
