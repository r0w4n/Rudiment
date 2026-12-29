import type { Page } from '@playwright/test';
import { fixedExerciseTest as test, expect, selectDisplayMode, setCountIn } from './fixtures';
import { setTempo } from './rudiment-helpers';

// Coach C03: while Coach is on and no session owns the run, a compact inline
// plan names the exact selection, the current tempo and the first objective.
// It is Practice (no stars), never a modal or an extra start step, and it
// disappears with Coach or when a session starts.

const plan = (page: import('@playwright/test').Page) => page.locator('.coach-plan');
const clueDetailRecord = (id: string, endedAt: string, source: 'midi' | 'demo' = 'midi') => ({
  id,
  endedAt,
  exerciseId: 'single-paradiddle',
  exerciseTitle: 'Single Paradiddle',
  exerciseHash: 'bfe7cb6da2132783fbad28a45a43aaaa392dd914c7e3d6ee11756db811bb5f49',
  bpm: 70,
  inputMode: 'midi',
  scoringVersion: 'v4',
  toleranceMs: 60,
  latencyMs: 0,
  summary: {
    score: 90,
    matched: 30,
    expected: 32,
    missed: 2,
    extras: 0,
    wrong_instrument: 0,
    mean_abs_error_ms: 20,
    signed_mean_error_ms: -8,
    timing_consistency_ms: 10,
    scoring_version: 'v4',
    results: [],
  },
  observed: Array.from({ length: 30 }, () => ({
    timestamp_ms: 1000,
    instrument: 'snare',
    velocity: 100,
    source,
    raw_note: 38,
    raw_channel: 9,
  })),
  schemaVersion: 1,
  mode: 'performance',
});

async function countC10DetailReads(page: Page) {
  await page.addInitScript(() => {
    (window as any).__c10DetailReads = [];
    const original = IDBObjectStore.prototype.get;
    IDBObjectStore.prototype.get = function (this: IDBObjectStore, ...args: any[]) {
      if (this.name === 'sessionDetails') {
        (window as any).__c10DetailReads.push(String(args[0]));
      }
      return original.apply(this, args as [IDBValidKey | IDBKeyRange]);
    };
  });
}

async function selectBars(page: import('@playwright/test').Page, bars: number[]) {
  await page.locator('#bar-selection-trigger').click();
  for (const bar of bars) {
    await page.getByRole('checkbox', { name: `Bar ${bar}` }).click();
  }
  await page.getByRole('button', { name: 'Close bar selection' }).click();
}

async function setNotationTheme(page: Page, theme: 'dark' | 'light') {
  await page.getByRole('button', { name: 'Open settings' }).click();
  const dark = page.locator('#settings-dialog').getByLabel('Dark notation');
  if (theme === 'dark') {
    await dark.check();
  } else {
    await dark.uncheck();
  }
  await expect(dark).toBeChecked({ checked: theme === 'dark' });
  await page.getByRole('button', { name: 'Close settings' }).first().click();
}

test('the Coach plan follows the idle tempo and selection and never collapses disjoint bars', async ({ page }) => {
  await page.goto('/');
  await setTempo(page, '70');
  await page.getByRole('button', { name: 'Coach' }).click();

  await expect(plan(page)).toBeVisible();
  await expect(plan(page)).toContainText('Bars 1–4 · 70 BPM');
  await expect(plan(page)).toContainText('Practice, no stars.');
  // No star imagery belongs to a plan that is not a performance result.
  await expect(plan(page).locator('svg')).toHaveCount(0);

  await selectBars(page, [2, 4]);
  await expect(plan(page)).toContainText('Bars 2, 4 · 70 BPM');
  await expect(plan(page)).not.toContainText('2–4');

  await setTempo(page, '90');
  await expect(plan(page)).toContainText('Bars 2, 4 · 90 BPM');

  // Coach off restores the ordinary transport presentation; turning it back on
  // rebuilds the same plan from the current selection and tempo.
  await page.getByRole('button', { name: 'Coach' }).click();
  await expect(plan(page)).toHaveCount(0);
  await expect(page.getByLabel('Timing feedback key')).toBeVisible();
  await page.getByRole('button', { name: 'Coach' }).click();
  await expect(plan(page)).toContainText('Bars 2, 4 · 90 BPM');
});

test('C10 reads a latest full-run MIDI clue lazily and clear-history removes it', async ({ page }) => {
  await countC10DetailReads(page);
  await page.goto('/');
  const id = 'c10-latest';
  await page.evaluate(
    async (record) => {
      await (window as any).rudiment.saveSession(record);
    },
    clueDetailRecord(id, new Date(Date.now() - 60_000).toISOString()),
  );
  await page.reload();
  await setTempo(page, '70');

  // Startup only pages compact session rows; C10 detail reads begin on the
  // explicit Coach entry and are bounded independently of history size.
  expect(await page.evaluate(() => (window as any).__c10DetailReads)).toEqual([]);
  await page.getByRole('button', { name: 'Coach' }).click();
  const clue = page.locator('.coach-clue');
  await expect(clue).toHaveText('Last MIDI performance at 70 BPM · 2 misses. Let’s check the full run.');
  await expect(clue).toHaveAttribute('role', 'status');
  await expect(clue).toHaveAttribute('aria-atomic', 'true');
  const reads = await page.evaluate(() => (window as any).__c10DetailReads);
  expect(reads).toEqual([id]);
  expect(reads.length).toBeLessThanOrEqual(3);

  // The clue uses the same text-only slot in both score views and remains
  // readable with compact layout, either notation theme and reduced motion.
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await selectDisplayMode(page, 'Highway');
  await expect(clue).toBeVisible();
  await setNotationTheme(page, 'light');
  await setNotationTheme(page, 'dark');
  await page.setViewportSize({ width: 390, height: 844 });
  await expect(clue).toBeVisible();
  await page.setViewportSize({ width: 1440, height: 900 });

  await page.getByRole('button', { name: 'Open settings' }).click();
  await page.getByRole('button', { name: 'Clear history', exact: true }).click();
  await page.locator('#clear-history-dialog').getByRole('button', { name: 'Clear history', exact: true }).click();
  await expect(clue).toHaveCount(0);
});

test('C10 uses the fresh plan when the newest three candidate details are mixed', async ({ page }) => {
  await countC10DetailReads(page);
  await page.goto('/');
  const base = Date.now() - 4 * 60_000;
  const records = [
    clueDetailRecord('c10-older-midi', new Date(base).toISOString(), 'midi'),
    clueDetailRecord('c10-mixed-1', new Date(base + 60_000).toISOString(), 'demo'),
    clueDetailRecord('c10-mixed-2', new Date(base + 120_000).toISOString(), 'demo'),
    clueDetailRecord('c10-mixed-3', new Date(base + 180_000).toISOString(), 'demo'),
  ];
  await page.evaluate(async (items) => {
    for (const item of items) await (window as any).rudiment.saveSession(item);
  }, records);
  await page.reload();
  await setTempo(page, '70');
  await page.getByRole('button', { name: 'Coach' }).click();

  await expect(plan(page)).toContainText('Bars 1–4 · 70 BPM');
  await expect(page.locator('.coach-clue')).toHaveCount(0);
  const reads = await page.evaluate(() => (window as any).__c10DetailReads);
  expect(reads).toEqual(['c10-mixed-3', 'c10-mixed-2', 'c10-mixed-1']);
  expect(reads).not.toContain('c10-older-midi');
  expect(reads.length).toBeLessThanOrEqual(3);
});

test('C10 rejects truncated MIDI detail and keeps the fresh plan', async ({ page }) => {
  await countC10DetailReads(page);
  await page.goto('/');
  const record = clueDetailRecord('c10-truncated-midi', new Date(Date.now() - 60_000).toISOString());
  record.observed = record.observed.slice(0, 1);
  await page.evaluate(async (item) => {
    await (window as any).rudiment.saveSession(item);
  }, record);
  await page.reload();
  await setTempo(page, '70');
  await page.getByRole('button', { name: 'Coach' }).click();

  await expect(plan(page)).toContainText('Bars 1–4 · 70 BPM');
  await expect(page.locator('.coach-clue')).toHaveCount(0);
  expect(await page.evaluate(() => (window as any).__c10DetailReads)).toEqual(['c10-truncated-midi']);
});

test('C10 leaves the existing Coach lesson in front of history before any detail read', async ({ page }) => {
  await countC10DetailReads(page);
  await page.goto('/?coach-preview=Familiarising');
  await page.evaluate(
    async (record) => {
      await (window as any).rudiment.saveSession(record);
    },
    clueDetailRecord('c10-preview-precedence', new Date(Date.now() - 60_000).toISOString()),
  );
  await page.reload();
  await page.getByRole('button', { name: 'Coach' }).click();

  await expect(page.locator('.adaptive-status')).toContainText('Familiarisation');
  await expect(page.locator('.coach-clue')).toHaveCount(0);
  expect(await page.evaluate(() => (window as any).__c10DetailReads)).toEqual([]);
});

test('C10 treats repeat imports of one session ID as one observation', async ({ page }) => {
  await countC10DetailReads(page);
  await page.goto('/');
  const record = clueDetailRecord('c10-repeat-import', new Date(Date.now() - 60_000).toISOString());
  await page.evaluate(async (item) => {
    await (window as any).rudiment.saveSession(item);
  }, record);

  await page.getByRole('button', { name: 'Open settings' }).click();
  for (let attempt = 0; attempt < 2; attempt += 1) {
    const chooser = page.waitForEvent('filechooser');
    await page.locator('#import-history').click();
    await (
      await chooser
    ).setFiles({
      name: 'c10-history.json',
      mimeType: 'application/json',
      buffer: Buffer.from(JSON.stringify([record])),
    });
    await expect(page.getByText(/Imported 0 new and 0 updated performance/)).toBeVisible();
  }
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  expect(
    await page.evaluate(async () =>
      (await (window as any).rudiment.loadSessions()).map((item: { id: string }) => item.id),
    ),
  ).toEqual(['c10-repeat-import']);

  await page.reload();
  await setTempo(page, '70');
  await page.evaluate(() => ((window as any).__c10DetailReads = []));
  await page.getByRole('button', { name: 'Coach' }).click();
  await expect(page.locator('.coach-clue')).toContainText('2 misses');
  expect(await page.evaluate(() => (window as any).__c10DetailReads)).toEqual(['c10-repeat-import']);
});

test('C10 cancels a delayed detail result when a Coach run takes precedence', async ({ page }) => {
  await countC10DetailReads(page);
  await page.goto('/');
  await page.evaluate(
    async (record) => {
      await (window as any).rudiment.saveSession(record);
    },
    clueDetailRecord('c10-delayed', new Date(Date.now() - 60_000).toISOString()),
  );
  await page.reload();
  await setTempo(page, '70');
  await page.evaluate(() => {
    const rudiment = (window as any).rudiment;
    const loadDetail = rudiment.loadSessionDetail.bind(rudiment);
    rudiment.loadSessionDetail = (id: string) => {
      (window as any).__c10PendingDetailId = id;
      return new Promise((resolve) => {
        (window as any).__releaseC10Detail = async () => resolve(await loadDetail(id));
      });
    };
  });
  await page.getByRole('button', { name: 'Coach' }).click();
  await expect.poll(() => page.evaluate(() => (window as any).__c10PendingDetailId)).toBe('c10-delayed');

  await page.locator('.start-button').click();
  await expect(page.locator('.adaptive-status')).toContainText('Coach ready at 70 BPM');
  await page.evaluate(async () => (window as any).__releaseC10Detail());
  await expect(page.locator('.adaptive-status')).toContainText('Coach ready at 70 BPM');
  await expect(page.locator('.coach-clue')).toHaveCount(0);
});

test('C10 keeps a later Coach lesson ahead of a delayed Performance detail', async ({ page }) => {
  await countC10DetailReads(page);
  await page.goto('/');
  await page.evaluate(
    async (record) => {
      await (window as any).rudiment.saveSession(record);
    },
    clueDetailRecord('c10-delayed-lesson', new Date(Date.now() - 60_000).toISOString()),
  );
  await page.reload();
  await setTempo(page, '70');
  await page.evaluate(() => {
    const rudiment = (window as any).rudiment;
    const loadDetail = rudiment.loadSessionDetail.bind(rudiment);
    rudiment.loadSessionDetail = (id: string) => {
      (window as any).__c10PendingDetailId = id;
      return new Promise((resolve) => {
        (window as any).__releaseC10Detail = async () => resolve(await loadDetail(id));
      });
    };
  });
  await page.getByRole('button', { name: 'Coach' }).click();
  await expect.poll(() => page.evaluate(() => (window as any).__c10PendingDetailId)).toBe('c10-delayed-lesson');

  // Coach entry leaves the detail promise held. Switch to ordinary practice
  // to produce a real settled-attempt diagnosis; the stale detail result must
  // not replace or accompany that higher-priority lesson when released.
  await page.getByRole('button', { name: 'Coach' }).click();
  await page.locator('#visual-metronome').click();
  await setCountIn(page, '0');
  await page.getByRole('button', { name: 'Close metronome settings' }).click();
  await selectBars(page, [1]);
  await setTempo(page, '240');
  await page.locator('#loop-control-trigger').click();
  await page.getByRole('button', { name: '4 LOOPS', exact: true }).click();
  await page.locator('.start-button').click();
  // Issue 770: with Coach off, ordinary practice surfaces no diagnosis prompt,
  // so the stale delayed detail is all that could appear. Release it after a
  // few loops have run and confirm it never surfaces a Coach clue.
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await page.waitForTimeout(4_000);
  await page.evaluate(async () => (window as any).__releaseC10Detail());
  await page.waitForTimeout(500);
  await expect(page.locator('.coach-clue')).toHaveCount(0);
  await expect(page.getByRole('region', { name: 'Practice suggestion' })).toHaveCount(0);
});

test('Start launches the announced Coach selection once with count-in off', async ({ page }) => {
  await page.goto('/');
  await setTempo(page, '70');
  await page.locator('#visual-metronome').click();
  await setCountIn(page, '0');
  await page.getByRole('button', { name: 'Close metronome settings' }).click();
  await selectBars(page, [2, 4]);
  await page.getByRole('button', { name: 'Coach' }).click();
  await expect(plan(page)).toContainText('Bars 2, 4 · 70 BPM');

  await page.locator('.start-button').click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await expect(plan(page)).toHaveCount(0);
  // With no count-in the status line is the only announcement, so it must
  // stay visible from the first moment of the run.
  await expect(page.locator('.adaptive-status')).toContainText('Coach ready at 70 BPM');
  // One pass is forced for a Coach attempt.
  await expect(page.locator('#loop-control-trigger')).toBeDisabled();
  await expect(page.locator('#loop-control-trigger')).toContainText('1/1 LOOPS');
});

test('the keyboard and an eligible drum hit launch Coach without scoring the launching hit', async ({ page }) => {
  await page.goto('/');
  await setTempo(page, '70');
  await page.locator('#visual-metronome').click();
  await setCountIn(page, '0');
  await page.getByRole('button', { name: 'Close metronome settings' }).click();
  await page.getByRole('button', { name: 'Coach' }).click();

  // Space is the practice shortcut and starts the same announced run.
  await page.keyboard.press(' ');
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await expect(page.locator('.adaptive-status')).toContainText('Coach ready at 70 BPM');

  // Reset, then let an eligible snare hit start the next run. The hit that
  // starts the transport is consumed by the launch and never becomes an
  // unmatched scoring event.
  await page.getByRole('button', { name: 'Coach' }).click();
  await page.getByRole('button', { name: 'Coach' }).click();
  await expect(plan(page)).toBeVisible();
  await page.keyboard.press('j');
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await expect(page.locator('.adaptive-status')).toContainText('Coach ready at 70 BPM');
  await expect(page.locator('.unmatched-hit-marker')).toHaveCount(0);
});

// The plan is instructional text in the transport, so it must stay legible and
// inside the viewport in every supported presentation: compact phone portrait
// (where it takes its own row), phone landscape and desktop, in both notation
// themes, under reduced motion and in both score views.
test('the Coach plan stays visible and unclipped across sizes, themes, motion and views', async ({ page }) => {
  await page.goto('/');
  await setTempo(page, '70');
  await page.getByRole('button', { name: 'Coach' }).click();

  const viewports = [
    { name: 'desktop', width: 1440, height: 900 },
    { name: 'phone-portrait', width: 390, height: 844 },
    { name: 'phone-landscape', width: 844, height: 390 },
  ];

  for (const theme of ['dark', 'light'] as const) {
    // Change theme and view at a comfortable size; only the presentation loop
    // below resizes.
    await page.setViewportSize({ width: 1440, height: 900 });
    await setNotationTheme(page, theme);
    for (const mode of ['Notation', 'Highway'] as const) {
      await selectDisplayMode(page, mode);
      await expect(page.locator('#score-card')).toHaveClass(
        mode === 'Highway' ? /highway-active/ : theme === 'dark' ? /notation-dark/ : /^score-card$/,
      );
      for (const motion of ['no-preference', 'reduce'] as const) {
        await page.emulateMedia({ reducedMotion: motion });
        for (const size of viewports) {
          await page.setViewportSize({ width: size.width, height: size.height });
          const context = `${theme} ${mode} ${motion} ${size.name}`;
          await expect(plan(page), `${context}: plan visible`).toBeVisible();
          await expect(plan(page), `${context}: announced selection and tempo`).toContainText('Bars 1–4 · 70 BPM');
          const layout = await plan(page).evaluate((element) => {
            const bounds = element.getBoundingClientRect();
            return {
              left: bounds.left,
              right: bounds.right,
              top: bounds.top,
              bottom: bounds.bottom,
              clippedX: element.scrollWidth > element.clientWidth + 1,
              clippedY: element.scrollHeight > element.clientHeight + 1,
              horizontalOverflow: document.documentElement.scrollWidth > window.innerWidth,
            };
          });
          expect(layout.left, `${context}: plan starts on screen`).toBeGreaterThanOrEqual(-1);
          expect(layout.right, `${context}: plan ends on screen`).toBeLessThanOrEqual(size.width + 1);
          expect(layout.top, `${context}: plan starts in the viewport`).toBeGreaterThanOrEqual(-1);
          expect(layout.bottom, `${context}: plan fits the viewport height`).toBeLessThanOrEqual(size.height + 1);
          expect(layout.clippedX, `${context}: plan is not horizontally clipped`).toBe(false);
          expect(layout.clippedY, `${context}: plan is not vertically clipped`).toBe(false);
          expect(layout.horizontalOverflow, `${context}: no horizontal overflow`).toBe(false);
        }
      }
    }
  }
  await page.emulateMedia({ reducedMotion: null });
});
