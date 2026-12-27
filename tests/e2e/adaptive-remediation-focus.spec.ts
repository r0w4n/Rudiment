import type { Page } from '@playwright/test';
import { test, expect } from './fixtures';

// Issue 195: while adaptive learning is in single-bar remediation, the sheet
// music must keep the full exercise visible but subdue every bar except the
// active remediation bar. The active bar keeps normal contrast and a
// non-colour cue (subtle background highlight plus `aria-current`), the
// emphasis follows the guided bar across repeated attempts, and full-sheet
// practice, exiting adaptive mode and stopping restore normal contrast.
//
// Coach no longer enters isolation during the check. Exercise the existing
// renderer integration directly so the focus and accessibility cues stay covered.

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

test('notation focus emphasises only the requested bar and restores normal contrast', async ({
  page,
}) => {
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

  await expect(page.locator('#notation svg .score-note')).toHaveCount(8);
  await expectRestoredContrast(page);

  await page.evaluate(() => (window as any).rudiment.setAdaptiveFocusBar(1));
  await expectFocusBar(page, 1);
  await page.evaluate(() => (window as any).rudiment.setAdaptiveFocusBar(null));
  await expectRestoredContrast(page);
});
