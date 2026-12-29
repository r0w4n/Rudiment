import type { Page } from '@playwright/test';
import { expect, onboardingTest, setCountIn, startupTest as test } from './fixtures';

// Installs a Web MIDI drum kit whose input can be driven from the test, so a
// warm-up completion is dismissed by the same hit path a physical kit uses.
async function installMidiInput(page: Page) {
  await page.addInitScript(() => {
    const input = {
      id: 'warm-up-result-kit',
      name: 'Warm-up result kit',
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
      dispatch: (data: number[]) => input.onmidimessage?.({ data: new Uint8Array(data), timeStamp: performance.now() }),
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
    Object.assign(window, { __warmUpResultInput: input });
  });
}

async function seedPersonalizedSession(page: Page) {
  await page.evaluate(async () => {
    await (window as any).rudiment.saveSession({
      id: 'startup-warm-up-source',
      endedAt: '2026-01-01T00:00:00Z',
      exerciseId: 'f05_doubles_eighths',
      exerciseTitle: 'Doubles - eighths',
      exerciseHash: '',
      bpm: 72,
      inputMode: 'demo',
      scoringVersion: 'v4',
      toleranceMs: 35,
      latencyMs: 0,
      summary: {
        score: 80,
        matched: 16,
        expected: 16,
        missed: 0,
        extras: 0,
        wrong_instrument: 0,
        mean_abs_error_ms: null,
        signed_mean_error_ms: null,
        timing_consistency_ms: null,
        scoring_version: 'v4',
        results: [],
      },
      observed: [],
      schemaVersion: 1,
      mode: 'performance',
    });
  });
}

async function saveStartupPath(page: Page) {
  await page.locator('#learning-paths-trigger').click();
  const modal = page.getByRole('dialog', { name: 'Learning paths' });
  await modal.getByRole('button', { name: 'Continue Foundations → Advanced' }).click();
  await expect
    .poll(async () => page.evaluate(async () => (await (window as any).rudiment.loadSettings()).activePathway))
    .toBe('foundations');
}

async function seedPriorImport(page: Page) {
  await page.evaluate(async () => {
    const response = await fetch('public/exercises/quarter-note-reference.mid');
    const bytes = new Uint8Array(await response.arrayBuffer());
    const app = (window as any).rudiment;
    await app.saveImport('startup-prior-import', 'Prior import.mid', bytes, {});
    await app.saveLastImport('startup-prior-import');
  });
}

async function holdImportRestore(page: Page, hash: string) {
  await page.addInitScript((targetHash) => {
    let releaseRead!: () => void;
    const readGate = new Promise<void>((resolve) => {
      releaseRead = resolve;
    });
    const hold = { requested: false, release: () => releaseRead() };
    Object.defineProperty(window, '__savedImportReadHold', { configurable: true, value: hold });

    let api: any;
    Object.defineProperty(window, 'rudiment', {
      configurable: true,
      get: () => api,
      set: (value) => {
        api = value;
        const loadImport = value.loadImport;
        value.loadImport = async (requestedHash: string) => {
          if (requestedHash === targetHash) {
            hold.requested = true;
            await readGate;
          }
          return loadImport(requestedHash);
        };
        Object.defineProperty(window, 'rudiment', {
          configurable: true,
          enumerable: true,
          writable: true,
          value,
        });
      },
    });
  }, hash);
}

onboardingTest('a new player can generate one foundational warm-up from startup', async ({ page }) => {
  await page.goto('/');
  await expect(page.locator('#onboarding-warm-up')).toBeEnabled();
  await page.locator('#onboarding-warm-up').click();
  await expect(page.locator('#onboarding')).toBeHidden();
  await expect(page.locator('.exercise-heading')).toContainText('Personal warm-up');
  await expect(page.locator('#notation svg')).toBeVisible();
  await expect(page.locator('#bar-selection-current')).toContainText('/ 10');
  expect(await page.evaluate(async () => (await (window as any).rudiment.loadSessions()).length)).toBe(0);
});

onboardingTest('a failed onboarding warm-up shows an error and still allows ordinary practice', async ({ page }) => {
  await page.goto('/');
  await expect(page.locator('#onboarding-warm-up')).toBeEnabled();
  await page.route('**/public/exercises/rudiments/*.mid', (route) =>
    route.fulfill({ status: 503, body: 'Unavailable' }),
  );
  await page.locator('#onboarding-warm-up').click();
  await expect(page.locator('#onboarding [role="alert"]')).toContainText('Warm-up could not load');
  await expect(page.locator('#onboarding-warm-up')).toBeEnabled();
  await page.locator('#onboarding-enter').click();
  await expect(page.locator('#onboarding')).toBeHidden();
  await expect(page.locator('.score-note').first()).toBeVisible();
});

onboardingTest('automatic warm-up preparation waits until onboarding is dismissed', async ({ page }) => {
  await page.goto('/');
  await seedPersonalizedSession(page);
  let releaseWarmUpFetch!: () => void;
  let reportWarmUpFetch!: () => void;
  const heldFetch = new Promise<void>((resolve) => {
    releaseWarmUpFetch = resolve;
  });
  const warmUpFetch = new Promise<void>((resolve) => {
    reportWarmUpFetch = resolve;
  });
  let requested = false;
  await page.route('**/public/exercises/rudiments/*.mid', async (route) => {
    requested = true;
    reportWarmUpFetch();
    await heldFetch;
    await route.continue();
  });
  await page.reload();
  await expect(page.locator('#onboarding')).toBeVisible();
  await expect(page.locator('#onboarding-warm-up')).toBeEnabled();
  await page.evaluate(async () => (window as any).rudiment.loadSettings());
  expect(requested).toBe(false);
  await page.locator('#onboarding-enter').click();
  await warmUpFetch;
  await expect(page.locator('#onboarding')).toBeHidden();
  releaseWarmUpFetch();
  await expect(page.locator('.exercise-heading')).toContainText('Personal warm-up');
});

test('a player without a saved learning path keeps the existing default exercise', async ({ page }) => {
  await page.goto('/');
  await expect(page.locator('.exercise-heading strong')).toHaveText('Single Paradiddle');
  await expect(page.getByRole('dialog')).toHaveCount(0);
});

test('a saved learning path starts at its next recommended step', async ({ page }) => {
  await page.goto('/');
  await saveStartupPath(page);
  await page.reload();
  await expect(page.locator('.exercise-heading strong')).toHaveText('Singles - quarters');
});

test('a personalized warm-up loads automatically without a dialog', async ({ page }) => {
  await page.goto('/');
  await seedPersonalizedSession(page);
  await page.reload();
  await expect(page.locator('.exercise-heading')).toContainText('Personal warm-up');
  await expect(page.getByRole('dialog')).toHaveCount(0);
  await expect(page.locator('.warm-up-offer')).toHaveCount(0);
  await expect(page.locator('#workspace-warm-up')).toHaveCount(0);
  await expect(page.locator('#workspace-skip-warm-up')).toHaveCount(0);
});

test('a restored import does not override a personalized warm-up', async ({ page }) => {
  await page.goto('/');
  await seedPersonalizedSession(page);
  await seedPriorImport(page);
  await page.reload();
  await expect(page.locator('.exercise-heading')).toContainText('Personal warm-up');
});

test('a restored import survives history that cannot personalize a warm-up', async ({ page }) => {
  await page.goto('/');
  await seedPriorImport(page);
  await page.evaluate(async () => {
    await (window as any).rudiment.saveSession({
      id: 'startup-low-score-import',
      endedAt: '2026-01-01T00:00:00Z',
      exerciseId: 'import-not-a-builtin',
      exerciseTitle: 'Prior import',
      exerciseHash: '',
      bpm: 72,
      inputMode: 'demo',
      scoringVersion: 'v4',
      toleranceMs: 35,
      latencyMs: 0,
      summary: {
        score: 60,
        matched: 16,
        expected: 16,
        missed: 2,
        extras: 0,
        wrong_instrument: 0,
        mean_abs_error_ms: null,
        signed_mean_error_ms: null,
        timing_consistency_ms: null,
        scoring_version: 'v4',
        results: [],
      },
      observed: [],
      schemaVersion: 1,
      mode: 'performance',
    });
  });
  await page.reload();
  await expect(page.locator('.exercise-heading')).toContainText('Prior import');
  await expect(page.locator('.exercise-heading')).not.toContainText('Personal warm-up');
});

test('a current exercise choice supersedes a delayed restored import', async ({ page }) => {
  await page.goto('/');
  await seedPriorImport(page);
  await holdImportRestore(page, 'startup-prior-import');
  await page.reload();
  await page.waitForFunction(() => (window as any).__savedImportReadHold?.requested);

  await page.locator('#midi-library-trigger').click();
  await page
    .locator('.bundled-entry .library-load')
    .filter({ has: page.locator('strong', { hasText: /^Singles - eighths$/ }) })
    .click();
  await expect(page.locator('.exercise-heading strong')).toHaveText('Singles - eighths');

  await page.evaluate(() => (window as any).__savedImportReadHold.release());
  await expect(page.locator('.exercise-heading strong')).toHaveText('Singles - eighths');
});

test('a missing restored import does not block the saved learning path', async ({ page }) => {
  await page.goto('/');
  await saveStartupPath(page);
  await page.evaluate(async () => {
    const app = (window as any).rudiment;
    await app.saveLastImport('no-longer-available');
  });
  await expect
    .poll(async () => page.evaluate(async () => (await (window as any).rudiment.loadSettings()).lastImportHash))
    .toBe('no-longer-available');
  await page.reload();
  await expect(page.locator('.exercise-heading strong')).toHaveText('Singles - quarters');
});

test('a legacy default Foundations setting does not start an unchosen path', async ({ page }) => {
  await page.goto('/');
  await expect(page.locator('.exercise-heading strong')).toHaveText('Single Paradiddle');
  await page.waitForTimeout(500);
  await page.evaluate(async () => {
    await (window as any).rudiment.saveSettings({ learningPath: 'foundations' });
  });
  await page.reload();
  await expect(page.locator('.exercise-heading strong')).toHaveText('Single Paradiddle');
});

test('an explicitly saved Foundations path survives exiting its active pathway', async ({ page }) => {
  await page.goto('/');
  await saveStartupPath(page);
  const modal = page.getByRole('dialog', { name: 'Learning paths' });
  await modal.getByRole('button', { name: 'Exit Pathway · Foundations' }).click();
  await expect
    .poll(async () =>
      page.evaluate(async () => {
        const activePathway = (await (window as any).rudiment.loadSettings()).activePathway;
        return activePathway === null || activePathway === undefined;
      }),
    )
    .toBe(true);
  await page.reload();
  await expect(page.locator('.exercise-heading strong')).toHaveText('Singles - quarters');
});

test('a failed automatic warm-up falls through to the saved learning path', async ({ page }) => {
  await page.goto('/');
  await seedPersonalizedSession(page);
  await saveStartupPath(page);
  await page.route('**/public/exercises/rudiments/f05_doubles_eighths.mid', (route) =>
    route.fulfill({ status: 503, body: 'Unavailable' }),
  );
  await page.reload();
  await expect(page.locator('.exercise-heading strong')).toHaveText('Singles - quarters');
});

test('a failed automatic warm-up without a saved path keeps the existing default', async ({ page }) => {
  await page.goto('/');
  await seedPersonalizedSession(page);
  await page.route('**/public/exercises/rudiments/*.mid', (route) =>
    route.fulfill({ status: 503, body: 'Unavailable' }),
  );
  await page.reload();
  await expect(page.locator('.exercise-heading strong')).toHaveText('Single Paradiddle');
});

test('an explicit exercise choice during startup is not replaced when its default finishes loading', async ({
  page,
}) => {
  let releaseStartupFetch!: () => void;
  let reportStartupFetch!: () => void;
  const heldFetch = new Promise<void>((resolve) => {
    releaseStartupFetch = resolve;
  });
  const startupFetch = new Promise<void>((resolve) => {
    reportStartupFetch = resolve;
  });
  await page.goto('/');
  await saveStartupPath(page);
  await page.route('**/public/exercises/rudiments/f01_singles_quarters.mid', async (route) => {
    reportStartupFetch();
    await heldFetch;
    await route.continue();
  });
  await page.reload();
  await startupFetch;
  await page.locator('#midi-library-trigger').click();
  await page.locator('.bundled-entry .library-load').filter({ hasText: 'Single Paradiddle - startup' }).click();
  await expect(page.locator('.exercise-heading strong')).toHaveText('Single Paradiddle - startup');
  releaseStartupFetch();
  await expect(page.locator('.exercise-heading strong')).toHaveText('Single Paradiddle - startup');
});

test('a practice-setting choice during startup cancels the pending default load', async ({ page }) => {
  let releaseStartupFetch!: () => void;
  let reportStartupFetch!: () => void;
  const heldFetch = new Promise<void>((resolve) => {
    releaseStartupFetch = resolve;
  });
  const startupFetch = new Promise<void>((resolve) => {
    reportStartupFetch = resolve;
  });
  await page.goto('/');
  await saveStartupPath(page);
  await page.route('**/public/exercises/rudiments/f01_singles_quarters.mid', async (route) => {
    reportStartupFetch();
    await heldFetch;
    await route.continue();
  });
  await page.reload();
  await startupFetch;
  await page.locator('#visual-metronome').click();
  await page.locator('#metronome-popover').getByLabel('Tempo in BPM').fill('120');
  await page.getByLabel('Close metronome settings').click();
  releaseStartupFetch();
  await expect(page.locator('.exercise-heading strong')).toHaveText('Single Paradiddle');
  await expect(page.locator('#visual-metronome')).toHaveAttribute('aria-label', 'Metronome settings, 120 BPM');
});

test('a returning player without player data starts the existing default without a warm-up offer', async ({ page }) => {
  await page.goto('/');
  await expect(page.locator('.exercise-heading')).toContainText('Single Paradiddle');
  await expect(page.locator('.warm-up-offer')).toHaveCount(0);
  await expect(page.locator('#workspace-warm-up')).toHaveCount(0);
  await expect(page.locator('#workspace-skip-warm-up')).toHaveCount(0);
});

test('the removed warm-up offer never appears, even briefly, on arrival or warm-up load', async ({ page }) => {
  await page.goto('/');
  await seedPersonalizedSession(page);
  await page.addInitScript(() => {
    const seen = { offer: false };
    Object.assign(window, { __warmUpOfferSeen: seen });
    const check = () => {
      if (document.querySelector('.warm-up-offer, #workspace-warm-up, #workspace-skip-warm-up')) {
        seen.offer = true;
      }
    };
    new MutationObserver(check).observe(document, {
      childList: true,
      subtree: true,
      attributes: true,
    });
    check();
  });
  await page.reload();
  await expect(page.locator('.exercise-heading')).toContainText('Personal warm-up');
  expect(await page.evaluate(() => (window as any).__warmUpOfferSeen.offer)).toBe(false);
});

test('a MIDI drum-started run cancels an unfinished warm-up preparation', async ({ page }) => {
  await page.addInitScript(() => {
    const input = {
      id: 'warm-up-kit',
      name: 'Warm-up Kit',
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
      dispatch: (data: number[]) => input.onmidimessage?.({ data: new Uint8Array(data), timeStamp: performance.now() }),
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
    Object.assign(window, { __warmUpInput: input });
  });
  await page.goto('/');
  await page.waitForFunction(() => typeof (window as any).__warmUpInput?.onmidimessage === 'function');
  await seedPersonalizedSession(page);
  let releaseFetch!: () => void;
  let reportFetch!: () => void;
  const heldFetch = new Promise<void>((resolve) => {
    releaseFetch = resolve;
  });
  const fetchStarted = new Promise<void>((resolve) => {
    reportFetch = resolve;
  });
  await page.route('**/public/exercises/rudiments/*.mid', async (route) => {
    reportFetch();
    await heldFetch;
    await route.continue();
  });
  await page.reload();
  await fetchStarted;
  await page.evaluate(() => (window as any).__warmUpInput.dispatch([0x99, 38, 100]));
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  const finalSource = page.waitForResponse((response) => response.url().endsWith('/f05_doubles_eighths.mid'));
  releaseFetch();
  await finalSource;
  // Let the final fetch and its async assembly continuation settle before
  // checking that the ordinary run was not replaced.
  await page.waitForTimeout(250);
  await expect(page.locator('.exercise-heading')).toContainText('Single Paradiddle');
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
});

test('finishing a warm-up preserves saved source achievement and pathway state', async ({ page }) => {
  await page.goto('/');
  await page.evaluate(async () => {
    await (window as any).rudiment.saveSession({
      id: 'warm-up-source-achievement',
      endedAt: '2026-01-01T00:00:00Z',
      exerciseId: 'f01_singles_quarters',
      exerciseTitle: 'Singles - quarters',
      exerciseHash: '',
      bpm: 72,
      inputMode: 'demo',
      scoringVersion: 'v4',
      toleranceMs: 35,
      latencyMs: 0,
      summary: {
        score: 99,
        matched: 16,
        expected: 16,
        missed: 0,
        extras: 0,
        wrong_instrument: 0,
        mean_abs_error_ms: null,
        signed_mean_error_ms: null,
        timing_consistency_ms: null,
        scoring_version: 'v4',
        results: [],
      },
      observed: [],
      schemaVersion: 1,
      mode: 'performance',
    });
  });
  await page.reload();
  await expect(page.locator('.exercise-heading')).toContainText('Personal warm-up');
  const paths = page.getByRole('dialog', { name: 'Learning paths' });
  await page.locator('#learning-paths-trigger').click();
  await paths.getByRole('button', { name: 'Continue Foundations → Advanced' }).click();
  await page.keyboard.press('Escape');
  await expect(paths).toBeHidden();
  await expect
    .poll(async () => (await page.evaluate(() => (window as any).rudiment.loadSettings())).activePathway)
    .toBe('foundations');
  const savedBefore = await page.evaluate(async () => (window as any).rudiment.loadSessions());
  expect(savedBefore).toHaveLength(1);
  await page.locator('#visual-metronome').click();
  await page.locator('#metronome-popover').getByLabel('Tempo in BPM').fill('240');
  await setCountIn(page, '0');
  await page.getByLabel('Close metronome settings').click();
  await page.getByRole('button', { name: /Start performance/ }).click();
  const resultDialog = page.getByRole('dialog', { name: 'Session Complete' });
  await expect(resultDialog).toBeVisible({ timeout: 30_000 });
  await expect(page.locator('.warm-up-result-note')).toBeVisible();
  await expect(page.locator('.summary-best')).toBeHidden();
  // The warm-up reuses the performance feedback chart with only this run's
  // transient score, even though no warm-up session is saved.
  const chart = resultDialog.locator('.progress-chart');
  await expect(chart).toBeVisible();
  await expect(chart.locator('.progress-point')).toHaveCount(1);
  await expect(chart.locator('.progress-session-tick')).toHaveCount(1);
  await expect(chart.locator('.progress-session-label')).toHaveCount(0);
  await expect(chart.locator('.progress-point.latest')).toHaveCount(1);
  expect(await page.evaluate(async () => (window as any).rudiment.loadSessions())).toEqual(savedBefore);
  expect((await page.evaluate(() => (window as any).rudiment.loadSettings())).activePathway).toBe('foundations');
  // Performing again clears the completed run before the next one starts, so
  // the chart cannot show stale data from the warm-up just finished.
  await resultDialog.getByRole('button', { name: 'Perform again' }).click();
  await expect(page.locator('.progress-chart')).toHaveCount(0);
});

test('warm-up history persists across reloads and charts earlier sessions', async ({ page }) => {
  await page.goto('/');
  const seeded = [
    {
      id: 'warm-up-history-a',
      endedAt: '2026-01-01T00:00:00Z',
      score: 82,
      bpm: 240,
      difficulty: 'Beginner',
      exerciseIds: ['f01_singles_quarters'],
    },
    {
      id: 'warm-up-history-b',
      endedAt: '2026-01-02T00:00:00Z',
      score: 88,
      bpm: 240,
      difficulty: 'Beginner',
      exerciseIds: ['f01_singles_quarters'],
    },
  ];
  await page.evaluate(async (records) => {
    for (const record of records) await (window as any).rudiment.saveWarmUpSession(record);
  }, seeded);
  await page.reload();
  await expect(page.locator('.exercise-heading')).toContainText('Personal warm-up');
  // Warm-up history is its own record: it survives the reload without adding
  // anything to ordinary exercise history.
  expect(
    await page.evaluate(async () =>
      (await (window as any).rudiment.loadWarmUpSessions()).map((record: any) => record.score),
    ),
  ).toEqual([82, 88]);
  expect(await page.evaluate(async () => (await (window as any).rudiment.loadSessions()).length)).toBe(0);

  await page.locator('#visual-metronome').click();
  await page.locator('#metronome-popover').getByLabel('Tempo in BPM').fill('240');
  await setCountIn(page, '0');
  await page.getByLabel('Close metronome settings').click();
  await page.getByRole('button', { name: /Start performance/ }).click();
  const resultDialog = page.getByRole('dialog', { name: 'Session Complete' });
  await expect(resultDialog).toBeVisible({ timeout: 30_000 });

  const chart = resultDialog.locator('.progress-chart');
  await expect(chart.locator('.progress-point')).toHaveCount(3);
  expect(
    await chart
      .locator('.progress-point')
      .evaluateAll((nodes) => nodes.map((node) => Number(node.getAttribute('data-score')))),
  ).toEqual([82, 88, expect.any(Number)]);
  await expect(chart.locator('.progress-point.latest')).toHaveCount(1);
  // The seeded mix and tempo differ from the generated plan, so the dialog
  // says so instead of presenting the raw score change as improvement.
  await expect(resultDialog.locator('.warm-up-comparison')).toContainText('Not directly comparable');
  // The completed run is saved once to warm-up history only.
  expect(await page.evaluate(async () => (await (window as any).rudiment.loadWarmUpSessions()).length)).toBe(3);
  expect(await page.evaluate(async () => (await (window as any).rudiment.loadSessions()).length)).toBe(0);
  await page.reload();
  expect(await page.evaluate(async () => (await (window as any).rudiment.loadWarmUpSessions()).length)).toBe(3);
});

test('a MIDI drum hit dismisses a completed warm-up and the next hit continues', async ({ page }) => {
  await installMidiInput(page);
  await page.goto('/');
  await page.waitForFunction(() => typeof (window as any).__warmUpResultInput?.onmidimessage === 'function');
  await seedPersonalizedSession(page);
  await page.reload();
  await page.waitForFunction(() => typeof (window as any).__warmUpResultInput?.onmidimessage === 'function');
  await expect(page.locator('.exercise-heading')).toContainText('Personal warm-up');
  await page.locator('#visual-metronome').click();
  await page.locator('#metronome-popover').getByLabel('Tempo in BPM').fill('240');
  await setCountIn(page, '0');
  await page.getByLabel('Close metronome settings').click();
  await page.getByRole('button', { name: /Start performance/ }).click();
  const result = page.getByRole('dialog', { name: 'Session Complete' });
  await expect(result).toBeVisible({ timeout: 30_000 });
  // The hit that completed the run is inside the dismiss grace, so wait it out
  // before sending the deliberate dismissal hit.
  await page.waitForTimeout(550);
  const reviewedFeedback = await page.locator('.score-note[data-judgement]').count();
  await page.evaluate(() => (window as any).__warmUpResultInput.dispatch([0x99, 38, 100]));
  await expect(page.locator('.result-backdrop')).toBeHidden();
  await expect(page.getByRole('button', { name: /Start performance/ })).toBeVisible();
  // One hit performs exactly one action: it neither scores nor starts the next
  // warm-up performance. The completed attempt's feedback stays for review.
  await expect(page.getByRole('button', { name: /Pause/ })).toHaveCount(0);
  await expect(page.locator('.score-note[data-judgement]')).toHaveCount(reviewedFeedback);
  await page.evaluate(() => (window as any).__warmUpResultInput.dispatch([0x99, 38, 100]));
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
});
