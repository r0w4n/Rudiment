import type { Page } from '@playwright/test';
import { test, expect } from './fixtures';
import { startIncompleteHitter } from './adaptive-input';

// Issue 230: entering adaptive bar practice must announce the upcoming
// remedial bars — "Entering bar practice mode — bar 1" — during the one
// count-in that precedes the first bar-practice attempt, without any user
// interaction. Unchanged-tempo repetitions inside that bar-practice session
// neither announce again nor count in, and the transport controls keep
// working: pausing during the announcement cancels the pending practice.

type Sample = { t: number; active: boolean; beat: number | null };

const START_THRESHOLD = -1; // A count-in lead-in bar starts around beat -4.

// Records the transport clock in the page so run boundaries can be detected
// from Node: a fresh run begins when the beat is observed again after an
// inactive gap or drops discontinuously (count-in beats are negative, so the
// drop is unambiguous).
async function installBeatRecorder(page: Page) {
  await page.evaluate(() => {
    const w = window as any;
    w.__beatLog = [] as Sample[];
    setInterval(() => {
      const diagnostics = w.rudiment?.audioDiagnostics?.();
      if (diagnostics) {
        (w.__beatLog as Sample[]).push({
          t: performance.now(),
          active: diagnostics.activeRun,
          beat: diagnostics.activeRun ? diagnostics.currentBeat : null,
        });
      }
    }, 40);
  });
}

async function nextRunStart(page: Page, cursor: { index: number }): Promise<number> {
  let firstBeat = Number.NaN;
  await expect
    .poll(async () => {
      const log = (await page.evaluate(() => (window as any).__beatLog)) as Sample[];
      for (let i = cursor.index + 1; i < log.length; i += 1) {
        const previous = log[i - 1];
        const entry = log[i];
        const freshRun =
          entry.active &&
          entry.beat !== null &&
          (!previous.active || previous.beat === null || entry.beat < (previous.beat as number) - 2);
        if (freshRun) {
          firstBeat = entry.beat as number;
          cursor.index = i;
          return true;
        }
      }
      if (log.length > 0) cursor.index = log.length - 1;
      return false;
    }, { timeout: 30_000, intervals: [50, 100, 250] })
    .toBe(true);
  return firstBeat;
}

// Waits `ms` milliseconds and then asserts that no fresh run started after
// the recorded cursor: a stopped transport must stay stopped.
async function expectNoFurtherRun(page: Page, cursor: { index: number }, ms: number) {
  await page.waitForTimeout(ms);
  const log = (await page.evaluate(() => (window as any).__beatLog)) as Sample[];
  for (let i = cursor.index + 1; i < log.length; i += 1) {
    const entry = log[i];
    expect(
      entry.active && entry.beat !== null,
      'no attempt may start after the user stopped the announced entry',
    ).toBe(false);
  }
}

// Points the cursor at the newest recorded sample so later scans only cover
// samples recorded after this moment.
async function syncCursor(page: Page, cursor: { index: number }) {
  await expect
    .poll(async () => {
      const log = (await page.evaluate(() => (window as any).__beatLog)) as Sample[];
      cursor.index = Math.max(cursor.index, log.length - 1);
      return cursor.index;
    })
    .toBeGreaterThanOrEqual(0);
}

// Minimal SMF: `bars` bars of 4/4 quarter notes (snare, channel 10) at 120 BPM.
function exerciseMidi(bars: number): Buffer {
  const ppq = 480;
  const varLen = (value: number): number[] => {
    if (value < 128) return [value];
    const bytes = [value & 0x7f];
    let rest = value >> 7;
    while (rest > 0) {
      bytes.unshift((rest % 0x80) | 0x80);
      rest = Math.floor(rest / 0x80);
    }
    return bytes;
  };
  const header = Buffer.alloc(14);
  header.write('MThd', 0);
  header.writeUInt32BE(6, 4);
  header.writeUInt16BE(0, 8);
  header.writeUInt16BE(1, 10);
  header.writeUInt16BE(ppq, 12);
  const track: number[] = [];
  track.push(0x00, 0xff, 0x51, 0x03, 0x07, 0xa1, 0x20); // 120 BPM
  track.push(0x00, 0xff, 0x58, 0x04, 0x04, 0x02, 0x18, 0x08); // 4/4
  for (let bar = 0; bar < bars; bar += 1) {
    for (let note = 0; note < 4; note += 1) {
      const tick = (bar * 4 + note) * ppq;
      track.push(...varLen(tick === 0 ? 0 : 240), 0x99, 38, 100);
      track.push(...varLen(240), 0x89, 38, 0);
    }
  }
  track.push(...varLen(240), 0xff, 0x2f, 0x00);
  const trackData = Buffer.from(track);
  const trackHeader = Buffer.alloc(8);
  trackHeader.write('MTrk', 0);
  trackHeader.writeUInt32BE(trackData.length, 4);
  return Buffer.concat([header, trackHeader, trackData]);
}

async function importExercise(page: Page, bars: number) {
  await page.goto('/');
  await installBeatRecorder(page);
  await page.locator('#midi-library-trigger').click();
  const libraryDialog = page.getByRole('dialog', { name: 'MIDI library' });
  const chooser = page.waitForEvent('filechooser');
  await libraryDialog.getByRole('button', { name: 'Import MIDI' }).click();
  await (await chooser).setFiles({
    name: 'exercise.mid',
    mimeType: 'audio/midi',
    buffer: exerciseMidi(bars),
  });
  await expect(libraryDialog).toHaveCount(0);
  await expect(page.locator('.visual-metronome-label')).toHaveText('120 BPM');
}

async function setTempo(page: Page, value: string) {
  await page.locator('#visual-metronome').click();
  await page.locator('#metronome-popover').getByLabel('Tempo in BPM').fill(value);
  await page.getByLabel('Close metronome settings').click();
}

// Range inputs cannot be filled like text inputs: set the value and dispatch
// the input event a drag produces.
async function setMinimumBpm(page: Page, value: string) {
  await page.getByRole('button', { name: 'Open settings' }).click();
  await page
    .locator('#settings-dialog label', { hasText: 'Minimum BPM' })
    .locator('input[type="range"]')
    .evaluate((element, next) => {
      const input = element as HTMLInputElement;
      input.value = next;
      input.dispatchEvent(new Event('input', { bubbles: true }));
    }, value);
  await page.getByRole('button', { name: 'Close settings' }).first().click();
}

// Speeds the exercise up and clamps the supported minimum just below it, so
// the learning policy settles into a stable guided-bar hold after its first
// tempo reduction instead of cycling back to full-sheet holds.
async function configureShortStableSession(page: Page) {
  await setTempo(page, '240');
  await setMinimumBpm(page, '230');
}

test('entering bar practice announces the target bars once and repeats stay continuous', async ({ page }) => {
  test.setTimeout(240_000);
  await importExercise(page, 2);
  await configureShortStableSession(page);
  const cursor = { index: -1 };

  await page.getByRole('button', { name: 'Coach' }).click();
  await page.locator('.start-button').click();
  // Usable but difficult evidence: half the notes are missed. A silent run is
  // missing input, which Coach C04 holds instead of reducing tempo or
  // isolating a failing bar.
  await startIncompleteHitter(page);
  const initialStart = await nextRunStart(page, cursor);
  expect(initialStart, 'the initial assessment begins with a count-in').toBeLessThan(START_THRESHOLD);

  // The learning policy familiarises and assesses before isolating the
  // failing bars. The entry announcement names the target bars in the
  // displayed numbering during the count-in, without any interaction. Wait
  // for the entry at the supported floor so the following repeats are the
  // stable guided-bar hold rather than a transient reduction.
  const entryHeading = page.locator('.adaptive-splash-heading');
  await expect
    .poll(
      () =>
        page.evaluate(() => {
          const heading = document.querySelector('.adaptive-splash-heading')?.textContent?.trim();
          if (!heading || !heading.startsWith('Focused bars')) return null;
          return document.querySelector('.visual-metronome-label')?.textContent?.trim() ?? null;
        }),
      { timeout: 120_000, intervals: [100] },
    )
    .toBe('230 BPM');
  await expect(entryHeading).toHaveText(/^Focused bars \u2014 /);
  await expect(page.locator('.adaptive-splash-detail')).toContainText(/^bars? \d/);
  await expect(page.locator('.adaptive-splash-detail')).toContainText('% accuracy at');

  // The first bar-practice attempt begins with the one count-in.
  const barPracticeStart = await nextRunStart(page, cursor);
  expect(barPracticeStart, 'entry into bar practice begins with a count-in').toBeLessThan(
    START_THRESHOLD,
  );

  // Once the tempo is at its floor the guided bar repeats unchanged: those
  // repetitions continue seamlessly, without another count-in or
  // announcement.
  let seamlessRepeats = 0;
  while (seamlessRepeats < 2) {
    const repeatStart = await nextRunStart(page, cursor);
    if (repeatStart >= START_THRESHOLD) {
      seamlessRepeats += 1;
      await expect(page.locator('.adaptive-splash')).toHaveCount(0);
    }
  }
});

test('pausing during the entry announcement cancels the pending bar practice', async ({ page }) => {
  test.setTimeout(240_000);
  await importExercise(page, 2);
  await configureShortStableSession(page);
  const cursor = { index: -1 };

  await page.getByRole('button', { name: 'Coach' }).click();
  await page.locator('.start-button').click();
  // See the previous test: usable but difficult input, not a silent run.
  await startIncompleteHitter(page);
  await nextRunStart(page, cursor);

  // Wait for the entry announcement and the announced count-in to begin,
  // then stop the transport while the pending practice has not started yet.
  await expect(page.locator('.adaptive-splash-heading')).toHaveText(
    /^Focused bars \u2014 /,
    { timeout: 120_000 },
  );
  await expect(page.locator('.adaptive-splash-detail')).toContainText(/^bars? \d/);
  const entryStart = await nextRunStart(page, cursor);
  expect(entryStart, 'the announced entry begins with a count-in').toBeLessThan(START_THRESHOLD);
  await page.locator('.start-button').click();

  // The announcement clears with the cancelled count-in and the transport
  // stays stopped: no practice starts on its own afterwards.
  await expect(page.locator('.adaptive-splash')).toHaveCount(0);
  await expect
    .poll(async () => {
      const diagnostics = await page.evaluate(() => (window as any).rudiment?.audioDiagnostics?.());
      return diagnostics ? diagnostics.activeRun : false;
    })
    .toBe(false);
  await syncCursor(page, cursor);
  await expectNoFurtherRun(page, cursor, 2_500);
});
