import type { Page } from '@playwright/test';
import { expect, selectDisplayMode, setCountIn, test } from './fixtures';
import { authoredMidi } from './authored-score-fixture';

// Browser-level counterpart to the engraving boundary test. The same authored
// fixture (tests/e2e/authored-score-fixture.ts) is engraved directly in
// notation-spacing.spec.ts and imported here through the production MIDI
// parser, so the highway and transport are checked against the same expected
// bars, onsets, sticking, rests, accent and simultaneous chord.

type HighwayNote = {
  position: number;
  instrument: string;
  lane: string;
  hand: string | null;
  accent: boolean;
  iteration: number;
};

async function importAuthoredMidi(page: Page) {
  await page.locator('#midi-library-trigger').click();
  const library = page.getByRole('dialog', { name: 'MIDI library' });
  const chooser = page.waitForEvent('filechooser');
  await library.getByRole('button', { name: 'Import MIDI' }).click();
  await (await chooser).setFiles({
    name: 'authored-boundary.mid',
    mimeType: 'audio/midi',
    buffer: authoredMidi(),
  });
  await expect(library).toHaveCount(0);
  await expect(page.locator('#notation svg')).toBeVisible();
}

const highwayNotes = (page: Page) =>
  page.locator('.highway-note').evaluateAll((nodes): HighwayNote[] =>
    nodes.map(node => ({
      position: Number(node.getAttribute('data-position')),
      instrument: node.getAttribute('data-instrument') ?? '',
      lane: node.getAttribute('data-lane') ?? '',
      hand: node.querySelector('.highway-hand')?.textContent ?? null,
      accent: Boolean(node.querySelector('.highway-accent')),
      iteration: Number(node.getAttribute('data-iteration')),
    })),
  );

test('the authored fixture engraves and projects unchanged onto the highway', async ({ page }) => {
  await page.goto('/');
  await importAuthoredMidi(page);

  // Engraving: the imported material keeps the fixture's chord, sticking,
  // accent, rest and silence.
  await expect(page.locator('.score-note[data-beat="4"]')).toHaveAttribute('data-midi-notes', '36,38,42');
  await expect(page.locator('.score-sticking-r').first()).toBeVisible();
  await expect(page.locator('.score-sticking-l').first()).toBeVisible();
  await expect(page.locator('.score-accent').first()).toBeVisible();
  await expect(page.locator('[data-score-rest]').first()).toBeVisible();
  await expect(page.locator('.score-note[data-beat="2"]')).toHaveCount(0);
  await expect(page.locator('.score-note[data-score-bar="0"]').first()).toBeVisible();
  await expect(page.locator('.score-note[data-score-bar="3"]').last()).toBeVisible();

  // No count-in: the idle highway then sits exactly on the selected sequence
  // origin, so every assertion below reads musical beats, not count-in offsets.
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '0');
  await page.getByRole('button', { name: 'Close settings' }).first().click();

  await selectDisplayMode(page, 'Highway');
  await expect(page.locator('#highway svg')).toBeVisible();

  // The initial projection spans bars 1-2: the two opening strokes and the
  // simultaneous chord, with nothing invented across the rests.
  const initial = await highwayNotes(page);
  expect(initial.map(note => note.position).sort((a, b) => a - b)).toEqual([0, 1, 4, 4, 4]);
  const chord = initial.filter(note => note.position === 4);
  expect(chord.map(note => note.instrument).sort()).toEqual(['closed_hat', 'kick', 'snare']);
  expect(new Set(chord.map(note => note.lane)).size, 'simultaneous strokes stay on distinct lanes').toBe(3);
  expect(initial.find(note => note.position === 0)?.hand).toBe('R');
  expect(initial.find(note => note.position === 1)?.hand).toBe('L');
  expect(initial.some(note => note.accent), 'the accent belongs to bar 4, outside the first window').toBe(false);

  // Loop boundary: selecting the first and last bar keeps exactly those
  // events. Bar 4's accented stroke moves into the second selected slot, and
  // the bar-2 chord disappears rather than being re-timed into it.
  await page.getByLabel('Select bars').click();
  await page.getByLabel('Bar 1', { exact: true }).check();
  await page.getByLabel('Bar 4', { exact: true }).check();
  await page.getByLabel('Close bar selection').click();
  await expect.poll(async () => (await highwayNotes(page)).some(note => note.position === 7)).toBe(true);
  const selected = await highwayNotes(page);
  expect(selected.some(note => note.instrument === 'kick'), 'bar 2 is outside the selected loop').toBe(false);
  const accented = selected.find(note => note.position === 7);
  expect(accented).toMatchObject({ instrument: 'snare', hand: 'L', accent: true });
  expect(selected.filter(note => note.position === 7)).toHaveLength(1);

  // Responsive layouts keep the same projected material and stay inside the
  // viewport; the highway is not allowed to overflow on a phone or tablet.
  for (const viewport of [
    { width: 1280, height: 900 },
    { width: 420, height: 800 },
    { width: 820, height: 1180 },
  ]) {
    await page.setViewportSize(viewport);
    await expect(page.locator('#highway svg')).toBeVisible();
    const box = await page.locator('#highway-timeline').boundingBox();
    expect(box?.width ?? 0).toBeLessThanOrEqual(viewport.width);
    expect((await highwayNotes(page)).filter(note => note.position === 7)).toHaveLength(1);
  }

  // Playback: the transport drives the same projected notes past the fixed
  // centre playhead. The projected x must equal centre + (note beat - current
  // beat) * scale, and it must move left as the beat advances.
  await page.setViewportSize({ width: 1280, height: 900 });
  await page.getByRole('button', { name: /Start practice/ }).click();
  await expect.poll(() => page.evaluate(() => (window as any).rudiment.audioDiagnostics().currentBeat)).toBeGreaterThan(0.1);

  const measure = () =>
    page.evaluate(() => {
      const app = (window as any).rudiment;
      const viewport = document.querySelector('#highway-timeline')!.getBoundingClientRect();
      const note = document.querySelector('.highway-note[data-instrument="snare"][data-position="0"]') as SVGGElement | null;
      if (!note) return null;
      const rect = note.querySelector('rect')!.getBoundingClientRect();
      return {
        beat: app.audioDiagnostics().currentBeat as number,
        position: Number(note.getAttribute('data-position')),
        width: viewport.width,
        centre: viewport.left + viewport.width / 2,
        x: rect.left + rect.width / 2,
      };
    });
  const first = await measure();
  expect(first).not.toBeNull();
  await expect
    .poll(() => page.evaluate(() => (window as any).rudiment.audioDiagnostics().currentBeat))
    .toBeGreaterThan(first!.beat + 0.15);
  const second = await measure();
  expect(second).not.toBeNull();
  expect(second!.x, 'the note travels toward the playhead').toBeLessThan(first!.x);
  expect(Math.abs(second!.x - (second!.centre + (second!.position - second!.beat) * second!.width / 10))).toBeLessThan(8);

  await page.getByRole('button', { name: /Pause/ }).click();
  const paused = await measure();
  await page.waitForTimeout(150);
  const still = await measure();
  expect(still && paused ? Math.abs(still.x - paused.x) : Infinity, 'a paused highway stops moving').toBeLessThan(0.5);
});
