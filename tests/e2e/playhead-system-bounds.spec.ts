import { test, expect } from './fixtures';
import type { Page } from '@playwright/test';

type Rudiment = {
  renderScore(exercise: unknown): void;
  updateScore(beat: number, items: unknown[], loopAware?: boolean): void;
};

const renderRestTrailExercise = (page: Page) =>
  page.evaluate(() => {
    const hits = Array.from({ length: 3 }, (_, bar) => ([
      { beat: bar * 4, notation_beat: bar * 4, notation_duration_beats: 1, instrument: 'snare', note: 38, hand: 'R' },
      { beat: bar * 4 + 1, notation_beat: bar * 4 + 1, notation_duration_beats: 1, instrument: 'snare', note: 38, hand: 'L' },
    ])).flat();
    (window as unknown as { rudiment: Rudiment }).rudiment.renderScore({ title: 'System bounds', meter_numerator: 4, meter_denominator: 4, hits });
  });

const app = (page: Page) => page.evaluateHandle(() => (window as unknown as { rudiment: Rudiment }).rudiment);

// The hidden #playhead line mirrors its geometry attributes only while the
// opt-in perfCounters channel is enabled; normal playback writes nothing.
const enablePlayheadMirror = (page: Page) =>
  page.evaluate(() => (window as unknown as { rudiment: { setDiagnostic(name: string, value: boolean): void } }).rudiment.setDiagnostic('perfCounters', true));

test('playhead stays inside each system and ends at its barline', async ({ page }) => {
  await page.goto('/');
  await enablePlayheadMirror(page);
  await renderRestTrailExercise(page);
  const bounds = await page.evaluate(async (handle) => {
    const rudiment = handle as unknown as Rudiment;
    const svg = document.querySelector('#notation svg')!;
    const barlines = Array.from(svg.querySelectorAll('g.vf-stave')).map((group) => {
      const box = (group as SVGGraphicsElement).getBBox();
      return box.x + box.width;
    });
    const bars = [0, 1, 2].map((bar) => {
      let max = -Infinity;
      let end = 0;
      for (let step = 0; step < 100; step++) {
        const beat = bar * 4 + Math.min(3.999, step * 0.04);
        rudiment.updateScore(beat, [], true);
        const x = Number(document.querySelector('#playhead')?.getAttribute('data-x'));
        max = Math.max(max, x);
        end = x;
      }
      rudiment.updateScore(bar * 4 + 3.999, [], true);
      end = Number(document.querySelector('#playhead')?.getAttribute('data-x'));
      return { max, end };
    });
    return { barlines, bars };
  }, await app(page));
  for (const [bar, entry] of bounds.bars.entries()) {
    expect(entry.max, `bar ${bar} playhead must not pass its barline`).toBeLessThanOrEqual(bounds.barlines[bar] + .5);
    expect(entry.end, `bar ${bar} playhead must reach its barline at the final beat`).toBeCloseTo(bounds.barlines[bar], 0);
  }
});

// Regression for issue 124: the former lead-in preview rendered an anticipatory
// playhead-like marker at the next bar's first beat during the final quarter of
// the current bar. No such marker may exist: only the active playhead is
// visible, and it must stay in the current bar until the boundary is crossed.
test('no anticipatory playhead appears in the next bar before a boundary is crossed', async ({ page }) => {
  await page.goto('/');
  await enablePlayheadMirror(page);
  await renderRestTrailExercise(page);
  const observed = await page.evaluate(async (handle) => {
    const rudiment = handle as unknown as Rudiment;
    const svg = document.querySelector('#notation svg')!;
    const barlines = Array.from(svg.querySelectorAll('g.vf-stave')).map((group) => {
      const box = (group as SVGGraphicsElement).getBBox();
      return box.x + box.width;
    });
    const playhead = () => document.querySelector('#playhead')!;
    const sample = (beat: number) => {
      rudiment.updateScore(beat, [], true);
      const line = playhead();
      return {
        beat,
        x: Number(line.getAttribute('data-x')),
        row: Number(line.getAttribute('data-row')),
      };
    };
    // Every bar is engraved as its own system (barsPerLine = 1), so both
    // boundaries below are also notation line breaks.
    return {
      barlines,
      entries: [4, 8].map((boundary) => ({
        boundary,
        before: [boundary - 0.8, boundary - 0.3, boundary - 0.01].map(sample),
        at: sample(boundary),
        after: sample(boundary + 0.25),
      })),
    };
  }, await app(page));
  // The former lead-in preview must not exist at all.
  expect(await page.locator('.playhead-preview').count()).toBe(0);
  for (const entry of observed.entries) {
    const previousBar = entry.boundary / 4 - 1;
    // Final quarter of the current bar: the only playhead is the active one,
    // still inside the current bar and never past its barline.
    for (const frame of entry.before) {
      expect(frame.row, `beat ${frame.beat} must stay in bar ${previousBar}`).toBe(previousBar);
      expect(frame.x, `beat ${frame.beat} must not pass bar ${previousBar}'s barline`).toBeLessThanOrEqual(observed.barlines[previousBar] + 0.5);
    }
    // From the boundary onward the playhead has transitioned into the next
    // bar's system.
    expect(entry.at.row).toBe(previousBar + 1);
    expect(entry.after.row).toBe(previousBar + 1);
  }
});

test('playhead crosses each bar boundary exactly once, without flickering or jumping early', async ({ page }) => {
  await page.goto('/');
  await enablePlayheadMirror(page);
  await renderRestTrailExercise(page);
  const steps = await page.evaluate((handle) => {
    const rudiment = handle as unknown as Rudiment;
    const read = () => {
      const line = document.querySelector('#playhead')!;
      return {
        x: Number(line.getAttribute('data-x')),
        bar: Number(line.getAttribute('data-bar')),
        visible: line.classList.contains('visible'),
        overlays: Array.from(document.querySelectorAll('.playhead-overlay.visible')).length,
      };
    };
    return [3.99, 4, 4.01, 4.25].map((beat) => {
      rudiment.updateScore(beat, [], true);
      return { beat, ...read() };
    });
  }, await app(page));
  // Exactly one visible playhead on every frame around the boundary.
  for (const step of steps) expect(step.overlays).toBe(1);
  expect(steps[0].visible).toBe(true);
  // The active playhead is still in the previous bar just before the boundary
  // and in the new bar from the boundary onward; it never flickers back.
  expect(steps[0].bar).toBe(0);
  expect(steps[1].bar).toBe(1);
  expect(steps[2].bar).toBe(1);
  expect(steps[3].bar).toBe(1);
});
