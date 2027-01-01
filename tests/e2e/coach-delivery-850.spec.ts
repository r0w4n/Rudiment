import { expect, openApp, selectDisplayMode, setCountIn, test } from './fixtures';
import { setTempo } from './rudiment-helpers';

// Issue 850: the results view keeps its existing score/history hierarchy and
// adds at most one quiet "What next" offer, presented as a plainly named
// optional keyboard action. Ignoring an offer behaves like replaying and
// suppresses that same recommendation until newer evidence appears.

async function openSettings(page: import('@playwright/test').Page) {
  await page.getByRole('button', { name: 'Open settings' }).click();
  await expect(page.locator('#settings-dialog')).toHaveClass(/open/);
}

async function closeSettings(page: import('@playwright/test').Page) {
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await expect(page.locator('#settings-dialog')).not.toHaveClass(/open/);
}

// Plays only every other scheduled reference note, producing a broad accuracy
// difficulty that settles into one slower-tempo recommendation after the run.
async function installSparseHitHarness(page: import('@playwright/test').Page) {
  await page.addInitScript(() => {
    const input = {
      id: 'coach-850-harness-kit',
      name: 'Coach 850 Harness Kit',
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
    Object.assign(window, { __coach850Input: input });
    const dispatched = new Set<string>();
    const ordinals = new Map<string, number>();
    let nextOrdinal = 0;
    const step = () => {
      const runtime = window as unknown as {
        rudiment?: {
          audioDiagnostics(): {
            referenceSchedule: Array<{ performanceTime: number; beat: number; instrument: string }>;
          };
        };
        __coach850Input?: { dispatch: (data: number[], timestamp: number) => void };
      };
      if (runtime.rudiment?.audioDiagnostics && runtime.__coach850Input) {
        const dispatchHorizon = performance.now() + 200;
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
          if (!ordinals.has(key)) ordinals.set(key, nextOrdinal++);
          const ordinal = ordinals.get(key) ?? 0;
          const note = NOTES[entry.instrument];
          if (note === undefined) continue;
          if (ordinal % 2 !== 0) continue;
          runtime.__coach850Input.dispatch([0x99, note, 100], entry.performanceTime);
        }
      }
      requestAnimationFrame(step);
    };
    requestAnimationFrame(step);
  });
}

async function prepareSparsePerformance(page: import('@playwright/test').Page) {
  await openSettings(page);
  await page.getByLabel('Reference drum timing').selectOption('notes');
  await closeSettings(page);
  await setCountIn(page, '0');
}

async function playToResult(page: import('@playwright/test').Page) {
  await page.locator('.start-button').click();
  const dialog = page.getByRole('dialog', { name: 'Session Complete' });
  await expect(dialog).toBeVisible({ timeout: 30_000 });
  return dialog;
}

test('results offer one accessible optional next step and keyboard acceptance applies it', async ({ page }) => {
  test.setTimeout(90_000);
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await installSparseHitHarness(page);
  await openApp(page);
  await prepareSparsePerformance(page);
  await setTempo(page, '120');
  const dialog = await playToResult(page);
  await expect(dialog.locator('.summary-score strong')).not.toBeEmpty();
  await expect(dialog.locator('.coach-offer')).toHaveCount(1);
  await expect(dialog.locator('.coach-offer').getByRole('heading', { name: 'What next' })).toBeVisible();
  const action = dialog.getByRole('button', { name: /Use this tempo/ });
  await expect(action).toHaveCount(1);
  await expect(dialog.locator('.coach-offer strong')).toHaveText('Try 115 BPM next');
  await expect(action).toHaveAccessibleName(/Try 115 BPM next/);
  await action.focus();
  await page.keyboard.press('Enter');
  await expect(dialog).toBeHidden();
  await expect(page.getByLabel('Tempo in BPM')).toHaveValue('115');
  await expect(page.locator('.start-button')).toHaveText(/Pause|Stop/i);
});

test('ignoring an offer behaves like replay and preserves results in Highway', async ({ page }) => {
  test.setTimeout(120_000);
  await installSparseHitHarness(page);
  await openApp(page);
  await selectDisplayMode(page, 'Highway');
  await prepareSparsePerformance(page);
  await setTempo(page, '120');
  let dialog = await playToResult(page);
  await expect(dialog.locator('.coach-offer')).toHaveCount(1);
  const scoreBefore = await dialog.locator('.summary-score strong').textContent();
  await dialog.getByRole('button', { name: 'Back to score' }).click();
  await expect(dialog).toBeHidden();
  // Ignoring is not an action: it closes like replay, leaves tempo untouched,
  // and ordinary results still show on the next run with at most one offer.
  await expect(page.getByLabel('Tempo in BPM')).toHaveValue('120');
  dialog = await playToResult(page);
  await expect(dialog.locator('.summary-score strong')).toHaveText(scoreBefore ?? '');
  await expect(dialog.locator('.coach-offer')).toHaveCount(1);
  await expect(dialog.locator('#coach-offer-action')).toHaveCount(1);
});
