import type { Page } from '@playwright/test';
import { test, expect, setCountIn} from './fixtures';

// Issue 195: while adaptive learning is in single-bar remediation, the sheet
// music must keep the full exercise visible but subdue every bar except the
// active remediation bar. The active bar keeps normal contrast and a
// non-colour cue (subtle background highlight plus `aria-current`), the
// emphasis follows the guided bar across repeated attempts and advances, and
// full-sheet practice, exiting adaptive mode and stopping restore normal
// contrast.
//
// The driver imports a two-bar MIDI of quarter notes at 240 BPM with no
// count-in. Playing nothing fails the full-sheet assessment (0% accuracy) and
// enters bar practice on bar 1; playing nothing again fails the guided bar so
// it repeats while the visual focus must stay put; deliberate quarter-note
// hits through the keyboard input pass the guided bar, advance the emphasis
// to the next bar and finally move the session to whole-piece consolidation
// at the remediation tempo (the issue 208 cycle).

async function setTempo(page: Page, value: string) {
  await page.locator('#visual-metronome').click();
  await page.locator('#metronome-popover').getByLabel('Tempo in BPM').fill(value);
  await page.getByLabel('Close metronome settings').click();
}

// Minimal SMF: two bars of 4/4 quarter notes (snare, channel 10) at 120 BPM.
function twoBarMidi(): Buffer {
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
  for (let note = 0; note < 8; note += 1) {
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

const statusText = (page: Page) => () => page.locator('.adaptive-status').textContent();

// Plays one guided bar through the keyboard input. With the count-in disabled
// for this test every guided bar runs without a count-in and covers exactly
// four quarter-note beats. Adopted
// successor attempts keep the transport rolling, so `currentAudioBeat`
// reports the absolute exercise beat: guided bar `bar` occupies
// `[bar*4, bar*4+4)`.
//
// The hit matcher accepts ±100 ms around each expected note (crate default),
// tighter than a rAF sample can guarantee, so the helper anchors the bar's
// boundary on the wall clock: it samples the beat function (linear in wall
// time at a constant tempo), predicts when the boundary beat arrives, and
// schedules the four hits slightly early of the predicted note times so the
// normal dispatch latency still lands inside the window. If a repetition is
// missed, the caller retries on the next one.
async function playGuidedBar(page: Page, bar: number) {
  const origin = bar * 4;
  await page.evaluate(async (origin) => {
    const w = window as any;
    const beat = () => w.rudiment.currentAudioBeat();
    const bpm = w.rudiment.audioDiagnostics().transportBpm as number;
    const beatMs = 60000 / bpm;
    const hit = () => window.dispatchEvent(new KeyboardEvent('keydown', { key: 'j', bubbles: true }));
    // Wait for a sample near the bar's boundary: just before it, or just
    // after (when the successor run becomes active exactly at the boundary).
    let boundary = Number.NaN;
    for (;;) {
      const value = beat();
      const now = performance.now();
      if (typeof value === 'number' && value >= origin - 0.5 && value < origin) {
        boundary = now + (origin - value) * beatMs;
        break;
      }
      if (typeof value === 'number' && value >= origin && value <= origin + 0.08) {
        boundary = now;
        break;
      }
      await new Promise<void>((resolve) => requestAnimationFrame(() => resolve()));
    }
    for (let note = 0; note < 4; note += 1) {
      const delay = Math.max(0, boundary - 25 + note * beatMs - performance.now());
      if (delay > 0) await new Promise<void>((resolve) => setTimeout(resolve, delay));
      hit();
    }
  }, origin);
}

// Passes one guided bar, retrying on subsequent seamless repetitions until
// the adaptive status reports the bar's advance. Every retry is a complete
// guided attempt, so a partially matched repetition cannot leak into the
// next one.
async function passGuidedBar(page: Page, bar: number, advanceText: string) {
  for (let tryCount = 0; tryCount < 4; tryCount += 1) {
    await playGuidedBar(page, bar);
    try {
      await expect
        .poll(statusText(page), { timeout: 10_000, intervals: [100, 250, 500] })
        .toContain(advanceText);
      return;
    } catch {
      // The repetition was missed; the bar repeats seamlessly and the next
      // try anchors on its boundary.
    }
  }
  throw new Error(`guided bar ${bar + 1} never advanced; status never contained "${advanceText}"`);
}

const focusSvg = (page: Page) => page.locator('#notation svg[data-adaptive-focus-bar]');
const activeFocusBars = (page: Page) =>
  page.locator('#notation svg .score-bar-highlight.adaptive-focus-active');
const mutedNotes = (page: Page) =>
  page.locator('#notation svg .score-note.adaptive-focus-muted');
const mutedMeasureNumbers = (page: Page) =>
  page.locator('#notation svg .score-measure-number.adaptive-focus-muted');

async function expectRestoredContrast(page: Page) {
  // The SVG root carries the focus attribute only while single-bar
  // remediation is active; every class and aria cue is cleared with it.
  await expect(focusSvg(page)).toHaveCount(0);
  await expect(activeFocusBars(page)).toHaveCount(0);
  await expect(mutedNotes(page)).toHaveCount(0);
  await expect(mutedMeasureNumbers(page)).toHaveCount(0);
}

async function expectFocusBar(page: Page, bar: number) {
  const svg = page.locator('#notation svg');
  await expect(svg).toHaveAttribute('data-adaptive-focus-bar', String(bar));
  const active = page.locator(`#notation svg .score-bar-highlight[data-score-bar="${bar}"]`);
  await expect(active).toHaveClass(/adaptive-focus-active/);
  await expect(active).toHaveAttribute('aria-current', 'true');
  await expect(activeFocusBars(page)).toHaveCount(1);
  // Issue 229: the emphasis is a subtle translucent background fill behind
  // the bar's notation — never a dashed outline that could overlap sticking
  // or noteheads.
  const paint = await active.evaluate((el) => {
    const style = getComputedStyle(el);
    return { fillOpacity: style.fillOpacity, strokeDasharray: style.strokeDasharray };
  });
  expect(Number(paint.fillOpacity)).toBeGreaterThan(0);
  expect(paint.strokeDasharray).toBe('none');
  // Every other bar — completed and upcoming alike — is subdued, and the
  // active bar's own notes keep normal contrast.
  const totalBars = await page.evaluate(
    () => document.querySelectorAll('#notation svg .score-note').length,
  );
  const mutedBars = await page.evaluate(
    () =>
      new Set(
        Array.from(
          document.querySelectorAll('#notation svg .score-note.adaptive-focus-muted'),
        ).map((note) => (note as HTMLElement).dataset.scoreBar),
      ).size,
  );
  const notesPerBar = await page.evaluate(() => {
    const counts = new Map<string, number>();
    for (const note of document.querySelectorAll('#notation svg .score-note')) {
      const bar = (note as HTMLElement).dataset.scoreBar ?? '';
      counts.set(bar, (counts.get(bar) ?? 0) + 1);
    }
    return [...counts.keys()];
  });
  const otherBars = notesPerBar.filter((value) => value !== String(bar));
  expect(mutedBars, `muted bars exclude the focus bar ${bar}`).toBe(otherBars.length);
  await expect(mutedMeasureNumbers(page)).toHaveCount(otherBars.length);
  await expect(
    page.locator(`#notation svg .score-note[data-score-bar="${bar}"].adaptive-focus-muted`),
  ).toHaveCount(0);
  expect(totalBars).toBeGreaterThan(0);
}

test('adaptive remediation emphasises the active bar and restores normal contrast', async ({
  page,
}) => {
  test.setTimeout(180_000);
  await page.goto('/');
  await page.locator('#midi-library-trigger').click();
  const libraryDialog = page.getByRole('dialog', { name: 'MIDI library' });
  const chooser = page.waitForEvent('filechooser');
  await libraryDialog.getByRole('button', { name: 'Import MIDI' }).click();
  await (await chooser).setFiles({
    name: 'two-bars.mid',
    mimeType: 'audio/midi',
    buffer: twoBarMidi(),
  });
  await expect(libraryDialog).toHaveCount(0);
  await expect(page.locator('.visual-metronome-label')).toHaveText('120 BPM');

  await setTempo(page, '240');
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '0');
  await page.getByRole('button', { name: 'Close settings' }).first().click();

  await page.getByRole('button', { name: 'Adaptive training' }).click();
  await page.locator('.start-button').click();

  // Full-sheet assessment: while the whole sheet is attempted, no bar is
  // emphasised and nothing is subdued.
  await expect(page.locator('.adaptive-status')).toBeVisible();
  await expect.poll(statusText(page)).toContain('Assessment');
  await expectRestoredContrast(page);

  // Playing nothing fails the assessment and enters single-bar remediation
  // on bar 1 (30% tempo reduction at 0% accuracy: 240 → 168 BPM).
  await expect
    .poll(statusText(page), { timeout: 30_000 })
    .toContain('starting bar practice');
  await expect(page.locator('.visual-metronome-label')).toHaveText('168 BPM');
  await expectFocusBar(page, 0);

  // Playing nothing again fails the guided bar; the bar repeats and the
  // visual focus must remain on the same bar.
  await expect
    .poll(statusText(page), { timeout: 30_000 })
    .toContain('repeating at 168 BPM');
  await expectFocusBar(page, 0);

  // Passing the bar advances remediation immediately: the emphasis moves to
  // bar 2 and bar 1 becomes subdued like every other bar.
  await passGuidedBar(page, 0, 'moving to bar 2');
  await expectFocusBar(page, 1);

  // Passing the last bar moves the session to whole-piece consolidation at
  // the remediation tempo (issue 208 cycle): the emphasis clears and the
  // whole sheet is restored to normal contrast.
  await passGuidedBar(page, 1, 'All bars passed');
  await expectRestoredContrast(page);

  // The next whole-piece consolidation attempt fails again (nothing is
  // played). Every bar fails the mastery criteria, so the cycle re-enters
  // single-bar remediation and the emphasis returns to the weak bar instead
  // of pretending the sheet is in a full-piece phase.
  await expect
    .poll(statusText(page), { timeout: 30_000 })
    .toContain('did not meet the practice criteria');
  await expectFocusBar(page, 0);

  // Exiting adaptive mode during remediation restores normal contrast.
  await page.getByRole('button', { name: 'Adaptive training' }).click();
  await expect(page.locator('.adaptive-status')).toHaveCount(0);
  await expectRestoredContrast(page);
});
