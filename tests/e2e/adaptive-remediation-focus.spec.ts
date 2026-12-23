import type { Page } from '@playwright/test';
import { test, expect, setCountIn } from './fixtures';
import { startIncompleteHitter } from './adaptive-input';

// Issue 195: while adaptive learning is in single-bar remediation, the sheet
// music must keep the full exercise visible but subdue every bar except the
// active remediation bar. The active bar keeps normal contrast and a
// non-colour cue (subtle background highlight plus `aria-current`), the
// emphasis follows the guided bar across repeated attempts, and full-sheet
// practice, exiting adaptive mode and stopping restore normal contrast.
//
// The driver imports a two-bar MIDI of quarter notes and scopes the adaptive
// session to bar 2 only through the ordinary bar selector: the score still
// shows both bars, so the emphasis and muting are observable, while bar 1 can
// never fail. No hits are needed - the selected bar keeps failing, and the
// policy isolates it once sustained difficulty is established at the
// supported tempo floor.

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

const statusText = (page: Page) => () => page.locator('.adaptive-status').textContent();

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

  await setTempo(page, '110');
  // Keep the supported minimum just below the starting tempo so the isolated
  // section holds after its first reduction.
  await setRangeInSettings(page, 'Minimum BPM', '100');
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '0');
  await page.getByRole('button', { name: 'Close settings' }).first().click();

  // Bar 2 alone is the session scope; the score still renders both bars.
  await page.getByLabel('Select bars').click();
  await page.getByLabel('Bar 2', { exact: true }).check();
  await page.getByLabel('Bar 1', { exact: true }).uncheck();
  await page.getByLabel('Close bar selection').click();

  await page.getByRole('button', { name: 'Coach' }).click();
  await page.locator('.start-button').click();
  // Usable but difficult evidence: half the notes are missed. A silent run is
  // missing input, which Coach C04 holds instead of reducing tempo.
  await startIncompleteHitter(page);

  // Full-sheet assessment: while the whole selection is attempted, no bar is
  // emphasised and nothing is subdued.
  await expect(page.locator('.adaptive-status')).toBeVisible();
  await expect.poll(statusText(page)).toContain('Coach ready');
  await expectRestoredContrast(page);

  // No hits: sustained difficulty isolates the only selected bar and reduces
  // the tempo to the supported floor.
  await expect(page.locator('#notation svg')).toHaveAttribute('data-adaptive-focus-bar', '1', {
    timeout: 120_000,
  });
  await expect(page.locator('.visual-metronome-label')).toHaveText('100 BPM', {
    timeout: 20_000,
  });
  await expectFocusBar(page, 1);

  // The emphasis follows repeated attempts of the isolated section: once the
  // policy settles into its stable hold, the focus stays on the same bar
  // across consecutive repetitions instead of flickering back to the sheet.
  await expect(page.locator('.adaptive-status')).toContainText('holding at stable conditions', {
    timeout: 120_000,
  });
  await expectFocusBar(page, 1);
  await page.waitForTimeout(2_000);
  await expectFocusBar(page, 1);

  // Exiting adaptive mode during remediation restores normal contrast.
  await page.getByRole('button', { name: 'Coach' }).click();
  await expect(page.locator('.adaptive-status')).toHaveCount(0);
  await expectRestoredContrast(page);
});
