import type { Page } from '@playwright/test';
import { test, expect } from './fixtures';

type Rudiment = {
  renderScore(exercise: unknown): void;
  ensureAudio(): unknown;
  playDrum(instrument: string, articulation: string, velocity: number): boolean;
  audioDiagnostics(): Record<string, unknown>;
};

type Hit = {
  beat: number;
  notation_beat: number;
  notation_duration_beats: number;
  instrument: string;
  articulation?: string;
  note: number;
  hand: string;
};

// Render one hit per beat so each instrument occupies its own score-note
// group, then return {instrument: notehead bbox y} for the requested beats.
const noteheadYs = async (page: Page, beats: number[]) =>
  page.evaluate((beats) => {
    const rudiment = (window as unknown as { rudiment: Rudiment }).rudiment;
    const hits: Hit[] = [
      { beat: 0, notation_beat: 0, notation_duration_beats: 0.5, instrument: 'kick', note: 36, hand: 'R' },
      { beat: 1, notation_beat: 1, notation_duration_beats: 0.5, instrument: 'snare', note: 38, hand: 'R' },
      { beat: 2, notation_beat: 2, notation_duration_beats: 0.5, instrument: 'closed_hat', articulation: 'closed', note: 42, hand: 'R' },
      { beat: 3, notation_beat: 3, notation_duration_beats: 0.5, instrument: 'open_hat', articulation: 'open', note: 46, hand: 'R' },
      { beat: 4, notation_beat: 4, notation_duration_beats: 0.5, instrument: 'tom1', note: 50, hand: 'R' },
      { beat: 5, notation_beat: 5, notation_duration_beats: 0.5, instrument: 'tom2', note: 45, hand: 'R' },
      { beat: 6, notation_beat: 6, notation_duration_beats: 0.5, instrument: 'tom3', note: 41, hand: 'R' },
      { beat: 7, notation_beat: 7, notation_duration_beats: 0.5, instrument: 'crash', note: 49, hand: 'R' },
      { beat: 8, notation_beat: 8, notation_duration_beats: 0.5, instrument: 'ride', note: 51, hand: 'R' },
      { beat: 9, notation_beat: 9, notation_duration_beats: 0.5, instrument: 'unknown', note: 82, hand: 'R' },
    ];
    rudiment.renderScore({ title: 'Full kit', meter_numerator: 10, meter_denominator: 4, hits });
    const svg = document.querySelector('#notation svg')!;
    const groups = svg.querySelectorAll<SVGGElement>('.score-note');
    const result: Record<string, number> = {};
    for (const group of groups) {
      const beat = Number(group.dataset.beat);
      if (!beats.includes(beat)) continue;
      const head = group.querySelector('.vf-notehead');
      result[group.dataset.instruments!] = (head as SVGGraphicsElement).getBBox().y;
    }
    return result;
  }, beats);

test('every supported kit instrument engraves at its own percussion staff position', async ({ page }) => {
  await page.goto('/');
  const ys = await noteheadYs(page, [0, 1, 2, 3, 4, 5, 6, 7, 8, 9]);
  // Lower staff positions render at larger y coordinates.
  expect(ys.kick).toBeGreaterThan(ys.snare);
  // Tom 1 (high), tom 2 (mid) and tom 3 (floor) descend distinctly and
  // never collapse onto the snare line.
  expect(ys.tom1).toBeLessThan(ys.snare);
  expect(ys.tom2).toBeGreaterThan(ys.tom1);
  expect(ys.tom2).not.toBeCloseTo(ys.snare, 1);
  expect(ys.tom3).toBeGreaterThan(ys.tom2);
  // Cymbals sit above the staff with distinct positions.
  expect(ys.closed_hat).toBeLessThan(ys.snare);
  expect(ys.open_hat).toBeCloseTo(ys.closed_hat, 1);
  expect(ys.crash).not.toBeCloseTo(ys.ride, 1);
  expect(ys.crash).toBeLessThan(ys.snare);
  expect(ys.ride).toBeLessThan(ys.snare);
  // Instrument identity is preserved end-to-end; nothing is rewritten to snare.
  const identities = await page.evaluate(() =>
    Array.from(document.querySelectorAll('#notation svg .score-note')).map(
      (group) => (group as SVGGElement).dataset.instruments,
    ),
  );
  expect(identities).toEqual(
    expect.arrayContaining(['kick', 'snare', 'closed_hat', 'open_hat', 'tom1', 'tom2', 'tom3', 'crash', 'ride']),
  );
  // Open hi-hat keeps its articulation marking.
  await expect(page.locator('.score-note[data-instruments="open_hat"] .open-hat-articulation')).toHaveCount(1);
});

test('unmapped MIDI notes keep an unknown identity instead of rendering as snare', async ({ page }) => {
  await page.goto('/');
  await noteheadYs(page, [1, 9]);
  const unknown = page.locator('.score-note[data-midi-notes="82"]');
  await expect(unknown).toHaveAttribute('data-instruments', 'unknown');
  await expect(unknown).toHaveCount(1);
  // The unmapped note must use the cross ("other") notehead glyph, not the
  // plain snare notehead glyph: compare the engraved glyph characters.
  const glyphDiffers = await page.evaluate(() => {
    const glyph = (selector: string) =>
      document.querySelector(`#notation svg .score-note${selector} .vf-notehead > text`)?.textContent ?? '';
    const snare = glyph('[data-midi-notes="38"]');
    const unknown = glyph('[data-midi-notes="82"]');
    return snare !== '' && unknown !== '' && snare !== unknown;
  });
  expect(glyphDiffers).toBe(true);
});

test('kit audio plays existing samples and documented gaps stay silent, not snare', async ({ page }) => {
  await page.goto('/');
  await page.evaluate(() => (window as unknown as { rudiment: Rudiment }).rudiment.ensureAudio());
  await expect
    .poll(() => page.evaluate(() => (window as unknown as { rudiment: Rudiment }).rudiment.audioDiagnostics().drumSampleCount))
    .toBe(3);
  expect(await page.evaluate(() => (window as unknown as { rudiment: Rudiment }).rudiment.playDrum('kick', 'center', 110))).toBe(true);
  expect(await page.evaluate(() => (window as unknown as { rudiment: Rudiment }).rudiment.playDrum('snare', 'center', 110))).toBe(true);
  expect(await page.evaluate(() => (window as unknown as { rudiment: Rudiment }).rudiment.playDrum('closed_hat', 'closed', 100))).toBe(true);
  expect(await page.evaluate(() => (window as unknown as { rudiment: Rudiment }).rudiment.playDrum('open_hat', 'open', 100))).toBe(true);
  // Toms, crash and ride have no samples in the existing library yet:
  // playDrum must not start any voice for them (they stay silent) rather
  // than substitute a snare sound.
  const snareStartsBefore = (await page.evaluate(() => (window as unknown as { rudiment: Rudiment }).rudiment.audioDiagnostics().snareStarts)) as number;
  for (const instrument of ['tom1', 'tom2', 'tom3', 'crash', 'ride']) {
    await page.evaluate((name) => (window as unknown as { rudiment: Rudiment }).rudiment.playDrum(name, 'unspecified', 100), instrument);
  }
  const starts = (await page.evaluate(() => (window as unknown as { rudiment: Rudiment }).rudiment.audioDiagnostics().drumStarts)) as Record<string, number>;
  for (const instrument of ['tom1', 'tom2', 'tom3', 'crash', 'ride']) {
    expect(starts[instrument], `${instrument} must not start a voice without a sample`).toBeUndefined();
  }
  expect((await page.evaluate(() => (window as unknown as { rudiment: Rudiment }).rudiment.audioDiagnostics().snareStarts)) as number).toBe(snareStartsBefore);
  expect(await page.evaluate(() => (window as unknown as { rudiment: Rudiment }).rudiment.audioDiagnostics().missingDrumSamples)).toEqual([
    'tom1',
    'tom2',
    'tom3',
    'crash',
    'ride',
  ]);
});
