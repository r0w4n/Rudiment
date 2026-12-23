import type { Page } from '@playwright/test';
import { test, expect } from './fixtures';
import { startIncompleteHitter } from './adaptive-input';

// Issue 131: every full-sheet adaptive attempt must begin with the normal
// count-in at the tempo of the upcoming attempt. Issue 194: whenever the
// adaptive engine changes the tempo — an increase or a decrease, including a
// change that coincides with entry into single-bar remediation — the next
// attempt also begins with one count-in at the new BPM, while unchanged-tempo
// single-bar repetitions keep running continuously without a count-in.
//
// The driver imports a one-bar MIDI of four quarter notes so each adaptive
// transition is short and the beats of the run are trivially playable through
// the keyboard input. Count-in presence is observed through the transport
// clock: during a count-in the current beat is negative for the whole lead-in
// bar, while a run without a count-in starts at beat 0 immediately.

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

async function nextRunStart(page: Page, cursor: { index: number }, countInExpected = true): Promise<number> {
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
          // A draining bar-practice attempt can briefly hand off to a filler
          // before its decided successor starts with a count-in.
          if (countInExpected && (entry.beat as number) >= START_THRESHOLD) {
            cursor.index = i;
            continue;
          }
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

// Points the cursor at the newest recorded sample so later scans only cover
// samples recorded after this moment.
async function syncCursor(page: Page, cursor: { index: number }) {
  const log = (await page.evaluate(() => (window as any).__beatLog)) as Sample[];
  cursor.index = Math.max(cursor.index, log.length - 1);
}

// Drives a range setting to an exact value: range inputs do not support
// Playwright's fill(), so set the value and dispatch the input event a drag
// produces.
async function setRangeInSettings(page: Page, labelText: string, value: string) {
  await page.getByRole('button', { name: 'Open settings' }).click();
  await page
    .locator('#settings-dialog label', { hasText: labelText })
    .locator('input[type="range"]')
    .evaluate((element, next) => {
      const input = element as HTMLInputElement;
      input.value = next;
      input.dispatchEvent(new Event('input', { bubbles: true }));
    }, value);
  await page.getByRole('button', { name: 'Close settings' }).first().click();
}

// Measures the transport beat rate (beats per second) after the recorded
// cursor, from the first logged sample at or after `fromBeat` up to `toBeat`,
// using a least-squares fit over the audio-clock beats. The window stops at
// the first time gap or backwards jump so it never spans two runs. Used to
// verify that the transport — and with it the metronome, playhead and scoring
// clock — actually runs at the new BPM once a post-change count-in finishes.
async function beatRateBetween(
  page: Page,
  cursor: { index: number },
  fromBeat: number,
  toBeat: number,
): Promise<number> {
  let rate = Number.NaN;
  await expect
    .poll(async () => {
      const log = (await page.evaluate(() => (window as any).__beatLog)) as Sample[];
      const start = log.findIndex(
        (entry, index) => index > cursor.index && entry.active && entry.beat !== null && (entry.beat as number) >= fromBeat,
      );
      if (start < 0) return false;
      const windowed: Sample[] = [];
      for (let i = start; i < log.length; i += 1) {
        const entry = log[i];
        const previous = windowed[windowed.length - 1];
        if (
          !entry.active ||
          entry.beat === null ||
          (previous && ((entry.beat as number) < (previous.beat as number) || entry.t - previous.t > 250))
        ) {
          break;
        }
        windowed.push(entry);
        if ((entry.beat as number) >= toBeat) break;
      }
      if (!windowed.some((entry) => (entry.beat as number) >= toBeat) || windowed.length < 8) return false;
      const origin = windowed[0].t;
      const xs = windowed.map((entry) => (entry.t - origin) / 1000);
      const ys = windowed.map((entry) => entry.beat as number);
      const meanX = xs.reduce((total, value) => total + value, 0) / xs.length;
      const meanY = ys.reduce((total, value) => total + value, 0) / ys.length;
      let covariance = 0;
      let variance = 0;
      for (let i = 0; i < xs.length; i += 1) {
        covariance += (xs[i] - meanX) * (ys[i] - meanY);
        variance += (xs[i] - meanX) ** 2;
      }
      if (variance <= 0) return false;
      rate = covariance / variance;
      return true;
    }, { timeout: 30_000, intervals: [100, 250] })
    .toBe(true);
  return rate;
}

// Minimal SMF: one bar of 4/4 quarter notes (snare, channel 10) at 120 BPM.
function oneBarMidi(): Buffer {
  const ppq = 480;
  const header = Buffer.alloc(14);
  header.write('MThd', 0);
  header.writeUInt32BE(6, 4);
  header.writeUInt16BE(0, 8);
  header.writeUInt16BE(1, 10);
  header.writeUInt16BE(ppq, 12);
  const varLen = (value: number): number[] => {
    if (value < 128) return [value];
    const bytes = [value & 0x7f];
    let rest = value >> 7;
    while (rest > 0) {
      bytes.unshift((rest & 0x7f) | 0x80);
      rest >>= 7;
    }
    return bytes;
  };
  const track: number[] = [];
  track.push(0x00, 0xff, 0x51, 0x03, 0x07, 0xa1, 0x20); // 120 BPM
  track.push(0x00, 0xff, 0x58, 0x04, 0x04, 0x02, 0x18, 0x08); // 4/4
  for (let note = 0; note < 4; note += 1) {
    const tick = note * ppq;
    track.push(...varLen(tick === 0 ? 0 : tick - (note - 1) * ppq - 240), 0x99, 38, 100);
    track.push(...varLen(240), 0x89, 38, 0);
  }
  track.push(...varLen(240), 0xff, 0x2f, 0x00);
  const trackData = Buffer.from(track);
  const trackHeader = Buffer.alloc(8);
  trackHeader.write('MTrk', 0);
  trackHeader.writeUInt32BE(trackData.length, 4);
  return Buffer.concat([header, trackHeader, trackData]);
}

test('adaptive tempo changes count in at the new BPM and unchanged bar repeats stay continuous', async ({ page }) => {
  test.setTimeout(240_000);
  await page.goto('/');
  await installBeatRecorder(page);
  const cursor = { index: -1 };

  // Import the one-bar exercise; the import selects itself at its own 120 BPM.
  await page.locator('#midi-library-trigger').click();
  const libraryDialog = page.getByRole('dialog', { name: 'MIDI library' });
  const chooser = page.waitForEvent('filechooser');
  await libraryDialog.getByRole('button', { name: 'Import MIDI' }).click();
  await (await chooser).setFiles({ name: 'one-bar.mid', mimeType: 'audio/midi', buffer: oneBarMidi() });
  await expect(libraryDialog).toHaveCount(0);
  await expect(page.locator('.visual-metronome-label')).toHaveText('120 BPM');

  // Clamp the supported minimum to the lowest settable value: after a few
  // reductions the policy settles into a stable guided-bar hold, so the
  // unchanged-tempo bar repeats below are observed deterministically.
  await setRangeInSettings(page, 'Minimum BPM', '100');

  // The initial full-sheet attempt has a count-in.
  await page.getByRole('button', { name: 'Coach' }).click();
  await page.locator('.start-button').click();
  // Usable but difficult evidence: half the notes are missed. A silent run is
  // missing input, which Coach C04 never turns into a tempo decision.
  await startIncompleteHitter(page);
  const initialStart = await nextRunStart(page, cursor);
  expect(initialStart, 'initial attempt begins with a count-in').toBeLessThan(START_THRESHOLD);

  // Failing the assessment repeats the full sheet at the same BPM and the
  // repeat keeps the count-in.
  const repeatStart = await nextRunStart(page, cursor);
  expect(repeatStart, 'same-tempo full-sheet repeat begins with a count-in').toBeLessThan(START_THRESHOLD);
  await expect(page.locator('.visual-metronome-label')).toHaveText('120 BPM');

  // Sustained difficulty reduces the tempo to the supported floor: the status
  // line announces the reduction and the next attempt counts in at the new
  // BPM.
  await expect
    .poll(async () => page.locator('.visual-metronome-label').textContent(), {
      timeout: 120_000,
      intervals: [100],
    })
    .toBe('110 BPM');
  await expect(page.locator('.adaptive-status')).toContainText('reducing tempo');
  await syncCursor(page, cursor);
  const slowedStart = await nextRunStart(page, cursor);
  expect(slowedStart, 'a tempo decrease begins with a count-in').toBeLessThan(START_THRESHOLD);
  const rate = await beatRateBetween(page, cursor, 0.3, 3.3);
  expect(rate, 'beats after the count-in advance at the new 110 BPM').toBeGreaterThan((110 * 0.94) / 60);
  expect(rate, 'beats after the count-in advance at the new 110 BPM').toBeLessThan((110 * 1.06) / 60);

  // The policy keeps reducing until the supported floor, where the guided bar
  // repeats at unchanged conditions. Those repeats continue seamlessly
  // without a count-in.
  await expect
    .poll(async () => page.locator('.visual-metronome-label').textContent(), {
      timeout: 180_000,
      intervals: [100],
    })
    .toBe('100 BPM');
  await syncCursor(page, cursor);
  let seamlessRepeat = false;
  while (!seamlessRepeat) {
    const nextStart = await nextRunStart(page, cursor, false);
    if (nextStart >= START_THRESHOLD) {
      const status = await page.locator('.adaptive-status').textContent();
      seamlessRepeat = status?.includes('Focused bars') ?? false;
    }
  }
  const secondSeamlessStart = await nextRunStart(page, cursor, false);
  expect(secondSeamlessStart, 'the next unchanged-tempo repeat also runs without a count-in').toBeGreaterThanOrEqual(
    START_THRESHOLD,
  );
});
