import type { Page } from '@playwright/test';
import { test, expect } from './fixtures';

// Issue #270: R/L sticking annotations below one stave must not collide with
// the stems, beams, tuplet brackets or measure numbers engraved above the next
// stave. The renderer reflows row heights from measured geometry (web/js/
// bridge.js renderScore), so this spec asserts on rendered glyph geometry
// rather than hard-coded offsets.

type Hit = {
  beat: number;
  notation_beat: number;
  notation_duration_beats: number;
  instrument: string;
  note: number;
  hand: 'R' | 'L';
};

type Exercise = {
  title: string;
  meter_numerator: number;
  meter_denominator: number;
  hits: Hit[];
};

const hit = (beat: number, duration: number, instrument: string, note: number, hand: 'R' | 'L'): Hit => ({
  beat,
  notation_beat: beat,
  notation_duration_beats: duration,
  instrument,
  note,
  hand,
});

// Eighth-note groove: simultaneous closed hi-hat (R) and snare (L) strokes on
// every eighth, so every onset stacks R/L labels below the stave.
const grooveBar = (bar: number): Hit[] => {
  const hits: Hit[] = [];
  for (let slot = 0; slot < 8; slot++) {
    const beat = bar * 4 + slot * 0.5;
    hits.push(hit(beat, 0.5, 'closed_hat', 42, 'R'), hit(beat, 0.5, 'snare', 38, 'L'));
  }
  return hits;
};

// Tom fill: a triplet group (tuplet glyphs extend above the beams) followed by
// eighth-note toms descending through the kit with alternating hands.
const fillBar = (bar: number): Hit[] => {
  const toms: Array<[string, number]> = [['tom1', 48], ['tom2', 47], ['tom3', 43]];
  const hits: Hit[] = toms.map(([instrument, note], slot) =>
    hit(bar * 4 + slot / 3, 1 / 3, instrument, note, slot % 2 ? 'L' : 'R'));
  for (let slot = 2; slot < 8; slot++) {
    const beat = bar * 4 + slot * 0.5;
    hits.push(slot % 2 === 0 ? hit(beat, 0.5, 'tom1', 48, 'R') : hit(beat, 0.5, 'tom2', 47, 'L'));
  }
  return hits;
};

const grooveAndFill = (): Exercise => ({
  title: 'Groove and fill (sticking clearance)',
  meter_numerator: 4,
  meter_denominator: 4,
  hits: [
    ...grooveBar(0), ...grooveBar(1), ...grooveBar(2), ...grooveBar(3), ...grooveBar(4),
    ...fillBar(5),
    ...grooveBar(6), ...grooveBar(7),
  ],
});

// Dense rudiment: alternating sixteenth strokes with stacking-free but
// continuously placed labels on every onset, in single-line staff mode.
const denseRudiment = (): Exercise => ({
  title: 'Dense single strokes (sticking clearance)',
  meter_numerator: 4,
  meter_denominator: 4,
  hits: Array.from({ length: 64 }, (_, index) =>
    hit(index * 0.25, 0.25, 'snare', 38, index % 2 ? 'L' : 'R')),
});

// Simple single-instrument exercise: quarter notes, one hand, sparse labels.
const simpleExercise = (): Exercise => ({
  title: 'Simple quarters (sticking clearance)',
  meter_numerator: 4,
  meter_denominator: 4,
  hits: Array.from({ length: 16 }, (_, index) =>
    hit(index, 1, 'snare', 38, 'R')),
});

type StackedLabels = { texts: string[]; groupLeft: number; groupRight: number; labelXs: number[]; spread: number };

type ClearanceGeometry = {
  rows: number;
  gaps: Array<{ row: number; gap: number }>;
  clearances: number[];
  rowHeight: number;
  svgHeight: number;
  topClearance: number;
  lastRowStickingBottom: number;
  stacked: StackedLabels[];
};

// Measure rendered geometry: the lowest point of every sticking glyph per row
// versus the highest point of every glyph (notes with stems, beams, tuplets,
// measure numbers) engraved above the following row's stave, in SVG user
// coordinates via each element's CTM.
const measureClearance = async (page: Page): Promise<ClearanceGeometry> =>
  page.evaluate(() => {
    const svg = document.querySelector('#notation svg')!;
    const y = (element: SVGGraphicsElement, x: number, yy: number) => {
      const matrix = element.getCTM()!;
      return matrix.b * x + matrix.d * yy + matrix.f;
    };
    const x = (element: SVGGraphicsElement, xx: number, yy: number) => {
      const matrix = element.getCTM()!;
      return matrix.a * xx + matrix.c * yy + matrix.e;
    };
    const stickingByRow: number[][] = [];
    for (const text of [...svg.querySelectorAll('.score-note .vf-annotation > text')]) {
      const row = Number((text.closest('.score-note') as HTMLElement | null)?.dataset.systemRow);
      if (!Number.isInteger(row)) continue;
      const box = (text as SVGGraphicsElement).getBBox();
      const bottom = Math.max(
        y(text as SVGGraphicsElement, box.x, box.y + box.height),
        y(text as SVGGraphicsElement, box.x + box.width, box.y + box.height));
      (stickingByRow[row] ??= []).push(bottom);
    }
    const glyphTopsByRow: number[][] = [];
    let minGlyphTop = Number.POSITIVE_INFINITY;
    for (const group of [...svg.querySelectorAll('.score-note, .vf-beam, .vf-tuplet')]) {
      const row = Number((group as unknown as HTMLElement).dataset.systemRow);
      if (!Number.isInteger(row)) continue;
      const box = (group as SVGGraphicsElement).getBBox();
      const top = Math.min(
        y(group as SVGGraphicsElement, box.x, box.y),
        y(group as SVGGraphicsElement, box.x + box.width, box.y));
      (glyphTopsByRow[row] ??= []).push(top);
      minGlyphTop = Math.min(minGlyphTop, top);
    }
    const staves = JSON.parse((svg as HTMLElement).dataset.staffBounds!) as Array<{ top: number; bottom: number }>;
    const rows = Number((svg as HTMLElement).dataset.systemCount);
    const gaps: Array<{ row: number; gap: number }> = [];
    for (let row = 0; row + 1 < rows; row++) {
      const bottom = Math.max(...(stickingByRow[row] ?? []));
      if (!Number.isFinite(bottom)) continue;
      const top = Math.min(...(glyphTopsByRow[row + 1] ?? []), staves[row + 1].top);
      gaps.push({ row, gap: top - bottom });
    }
    const stacked: StackedLabels[] = [];
    for (const group of [...svg.querySelectorAll('.score-note')]) {
      const groupBox = (group as SVGGraphicsElement).getBBox();
      const labels = [...group.querySelectorAll('.vf-annotation > text')].map((text) => {
        const box = (text as SVGGraphicsElement).getBBox();
        return { text: text.textContent!, yy: y(text as SVGGraphicsElement, box.x, box.y), xx: x(text as SVGGraphicsElement, box.x, box.y) };
      });
      if (labels.length !== 2) continue;
      stacked.push({
        texts: labels.map((label) => label.text),
        groupLeft: x(group as SVGGraphicsElement, groupBox.x, groupBox.y),
        groupRight: x(group as SVGGraphicsElement, groupBox.x + groupBox.width, groupBox.y),
        labelXs: labels.map((label) => label.xx),
        spread: Math.max(...labels.map((label) => label.yy)) - Math.min(...labels.map((label) => label.yy)),
      });
    }
    const lastRowSticking = stickingByRow[rows - 1] ?? [];
    return {
      rows,
      gaps,
      clearances: JSON.parse((svg as HTMLElement).dataset.systemMarkClearances || '[]') as number[],
      rowHeight: Number((svg as HTMLElement).dataset.systemRowHeight),
      svgHeight: svg.getBoundingClientRect().height,
      topClearance: Math.min(minGlyphTop, staves[0].top),
      lastRowStickingBottom: lastRowSticking.length ? Math.max(...lastRowSticking) : Number.NaN,
      stacked,
    };
  });

const expectClearLayout = (geometry: ClearanceGeometry, expectedRows: number, stackedExpected: number) => {
  expect(geometry.rows).toBe(expectedRows);
  // Every sticking label clears the next system's topmost glyph, including
  // stems, beams and tuplet brackets: a real gap, never an overlap.
  expect(geometry.gaps.length).toBeGreaterThan(0);
  for (const entry of geometry.gaps) {
    expect(entry.gap, `sticking-to-next-system gap on row ${entry.row}`).toBeGreaterThanOrEqual(18);
  }
  expect(geometry.clearances.filter(Number.isFinite).every(clearance => clearance >= 23.5)).toBe(true);
  // Nothing engraved above the first stave may be clipped, and the last row's
  // sticking labels must stay inside the rendered SVG.
  expect(geometry.topClearance).toBeGreaterThanOrEqual(0);
  expect(geometry.lastRowStickingBottom).toBeLessThanOrEqual(geometry.svgHeight);
  // Stacked simultaneous R/L labels stay legible: both hands labelled, each
  // label anchored inside its own note group (not drifting onto a neighbour),
  // and the two labels never printed on top of each other.
  expect(geometry.stacked.length).toBeGreaterThanOrEqual(stackedExpected);
  for (const pair of geometry.stacked) {
    expect(pair.texts.slice().sort()).toEqual(['L', 'R']);
    for (const labelX of pair.labelXs) {
      expect(labelX, 'sticking label stays anchored to its own note group').toBeGreaterThanOrEqual(pair.groupLeft - 2);
      expect(labelX, 'sticking label stays anchored to its own note group').toBeLessThanOrEqual(pair.groupRight + 2);
    }
    expect(Math.max(...pair.labelXs) - Math.min(...pair.labelXs) < 2 && pair.spread < 2).toBe(false);
  }
};

const renderExercise = async (page: Page, exercise: Exercise, expectedRows: number, stackedExpected: number) => {
  // Annotation metrics depend on the loaded Inter font; wait for the app's own
  // initial engraving to trigger the font and for it to finish loading so the
  // measured geometry is deterministic across viewports.
  await page.waitForSelector('#notation svg .score-note');
  await page.evaluate(() => document.fonts.ready);
  await page.evaluate((definition) => {
    (window as unknown as { rudiment: { renderScore(exercise: unknown): void } }).rudiment.renderScore(definition);
  }, exercise);
  await page.waitForSelector('#notation svg .score-note');
  await page.evaluate(() => document.fonts.ready);
  expectClearLayout(await measureClearance(page), expectedRows, stackedExpected);
};

const VIEWPORTS: Array<{ name: string; width: number; height: number }> = [
  { name: 'mobile portrait', width: 390, height: 844 },
  { name: 'tablet', width: 820, height: 1180 },
  { name: 'desktop', width: 1280, height: 800 },
];

test('sticking labels clear stems, beams and tuplets across viewports', async ({ page }) => {
  for (const viewport of VIEWPORTS) {
    await page.setViewportSize({ width: viewport.width, height: viewport.height });
    await page.goto('/');
    await renderExercise(page, grooveAndFill(), 8, 56);
  }
});

test('responsive reflow keeps clearance after viewport changes', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto('/');
  await renderExercise(page, grooveAndFill(), 8, 56);
  const before = await page.evaluate(() => document.querySelector('#notation svg')!.getBoundingClientRect().height);
  await page.setViewportSize({ width: 1280, height: 800 });
  await page.waitForFunction(
    (previous) => document.querySelector('#notation svg')!.getBoundingClientRect().height !== previous,
    before,
    { timeout: 5000 },
  );
  expectClearLayout(await measureClearance(page), 8, 56);
});

test('dense rudiments and simple single-instrument exercises keep clearance on mobile', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto('/');
  await renderExercise(page, denseRudiment(), 4, 0);
  await renderExercise(page, simpleExercise(), 4, 0);
});
