import type { Page } from '@playwright/test';
import { test, expect } from './fixtures';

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

// Plays one bar of the imported exercise through the keyboard input, waiting
// on the transport clock so the hits land on the quarter-note grid. `extra`
// adds one unattributed hit between beats to exercise the "clean pass"
// concern of full-piece assessment.
async function playBar(page: Page, { extra = false } = {}) {
  await page.evaluate(async (extra) => {
    const w = window as any;
    const beat = () => w.rudiment.currentAudioBeat();
    const hit = () => window.dispatchEvent(new KeyboardEvent('keydown', { key: 'j', bubbles: true }));
    const waitForBeat = (target: number) =>
      new Promise<void>((resolve) => {
        const check = () => {
          const value = beat();
          if (typeof value === 'number' && value >= target) resolve();
          else requestAnimationFrame(check);
        };
        check();
      });
    // A run may begin with a count-in (negative beats) or without one; both
    // cases satisfy this condition right before the first scored downbeat.
    await waitForBeat(-0.06);
    hit();
    for (const note of [0.94, 1.94]) await waitForBeat(note).then(hit);
    if (extra) {
      await waitForBeat(2.4);
      hit();
    }
    await waitForBeat(2.94);
    hit();
  }, extra);
}

// Arm the next seamless repeat before its downbeat. Waiting for the run to
// appear in the Node-side recorder first can consume more than the 100 ms
// first-note matching window. The clock's click schedule supplies the next
// audible downbeat; each keyboard event is sent when that time actually
// arrives, with no future event timestamp.
async function playNextRepeat(page: Page) {
  await page.evaluate(async () => {
    const audio = (window as any).rudiment;
    const waitForTime = (target: number) =>
      new Promise<void>((resolve) => {
        const check = () => {
          if (performance.now() >= target) resolve();
          else requestAnimationFrame(check);
        };
        check();
      });
    const downbeat = await new Promise<number>((resolve) => {
      const check = () => {
        const clicks = audio.audioDiagnostics().metronomeClickSchedule as {
          beat: number; performanceTime: number
        }[];
        const next = clicks.find((click) => click.beat === 0 && click.performanceTime > performance.now());
        if (next) resolve(next.performanceTime);
        else requestAnimationFrame(check);
      };
      check();
    });
    const beatMs = 60_000 / audio.audioDiagnostics().transportBpm;
    for (let index = 0; index < 4; index += 1) {
      await waitForTime(downbeat + index * beatMs);
      window.dispatchEvent(new KeyboardEvent('keydown', { key: 'j', bubbles: true }));
    }
  });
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
  test.setTimeout(180_000);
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

  // The initial full-sheet attempt has a count-in.
  await page.getByRole('button', { name: 'Adaptive training' }).click();
  await page.locator('.start-button').click();
  const initialStart = await nextRunStart(page, cursor);
  expect(initialStart, 'initial attempt begins with a count-in').toBeLessThan(START_THRESHOLD);

  // Clean pass with one extra hit: the full sheet repeats at the same BPM
  // and the repeat keeps the count-in.
  await playBar(page, { extra: true });
  const repeatStart = await nextRunStart(page, cursor);
  expect(repeatStart, 'same-tempo full-sheet repeat begins with a count-in').toBeLessThan(START_THRESHOLD);
  await expect(page.locator('.visual-metronome-label')).toHaveText('120 BPM');

  // Clean pass without extras: the tempo increases, the status line announces
  // the new BPM (issue 194) and the next full-sheet attempt starts with a
  // count-in at that tempo.
  await playBar(page);
  const increasedStart = await nextRunStart(page, cursor);
  expect(increasedStart, 'full-sheet attempt at an increased tempo begins with a count-in').toBeLessThan(
    START_THRESHOLD,
  );
  await expect(page.locator('.adaptive-status')).toContainText('increasing to 130 BPM');
  await expect(page.locator('.visual-metronome-label')).toHaveText('130 BPM');

  // A missed full-sheet attempt slows down and enters single-bar practice:
  // the tempo change and the remediation entry share one count-in at the new
  // tempo (issue 194), announced by the status line.
  const barPracticeStart = await nextRunStart(page, cursor);
  expect(barPracticeStart, 'entering remediation at a reduced tempo begins with one count-in').toBeLessThan(
    START_THRESHOLD,
  );
  await expect(page.locator('.adaptive-status')).toContainText('reducing tempo by 30% to 91 BPM');
  await expect(page.locator('.visual-metronome-label')).toHaveText('91 BPM');

  // Failing the bar repeats it at the unchanged tempo, continuously and
  // without a count-in.
  const barRepeatStart = await nextRunStart(page, cursor);
  expect(barRepeatStart, 'unchanged-tempo bar repetitions continue without a count-in').toBeGreaterThanOrEqual(
    START_THRESHOLD,
  );
  const secondRepeatStart = await nextRunStart(page, cursor);
  expect(secondRepeatStart, 'the next unchanged-tempo repeat also runs without a count-in').toBeGreaterThanOrEqual(
    START_THRESHOLD,
  );

  // Three consecutive failures reduce the tempo during remediation: the next
  // remedial bar begins with a count-in at the new BPM, the status line
  // announces it and the transport advances at that tempo after the count-in.
  const slowedStart = await nextRunStart(page, cursor);
  expect(slowedStart, 'a tempo decrease during remediation begins with a count-in').toBeLessThan(
    START_THRESHOLD,
  );
  await expect(page.locator('.adaptive-status')).toContainText('reducing to 86 BPM');
  await expect(page.locator('.visual-metronome-label')).toHaveText('86 BPM');
  const rate = await beatRateBetween(page, cursor, 0.3, 3.3);
  expect(rate, 'beats after the count-in advance at the new 86 BPM').toBeGreaterThan((86 * 0.94) / 60);
  expect(rate, 'beats after the count-in advance at the new 86 BPM').toBeLessThan((86 * 1.06) / 60);

  // The bar repeats again at the unchanged new tempo without another count-in.
  await playNextRepeat(page);
  const slowedRepeatStart = await nextRunStart(page, cursor);
  expect(slowedRepeatStart, 'repeats at the unchanged new tempo stay continuous').toBeGreaterThanOrEqual(
    START_THRESHOLD,
  );

  // Passing the bar returns to the full sheet, which keeps the count-in at
  // the current tempo.
  const returnStart = await nextRunStart(page, cursor);
  expect(returnStart, 'returning from single-bar practice begins with a count-in').toBeLessThan(START_THRESHOLD);
  await expect(page.locator('.visual-metronome-label')).toHaveText('86 BPM');
});
