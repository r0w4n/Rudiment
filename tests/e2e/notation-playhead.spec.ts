// Split from rudiment.spec.ts by feature area (issue 461).
import { test, expect, setCountIn, waitForWorkspaceBootRender } from './fixtures';
import { selectLoops, setTempo } from './rudiment-helpers';

test('count-in for a selected bar never traverses the preceding bar', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto('/');
  await setTempo(page, '240');
  await page.getByLabel('Select bars').click();
  await page.getByLabel('Bar 4', { exact: true }).check();
  await page.getByLabel('Close bar selection').click();
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '1');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await expect(page.getByLabel('Select bars')).toContainText('BAR 4 / 4');

  await page.evaluate(() => (window as any).rudiment.setDiagnostic('perfCounters', true));
  await page.getByRole('button', { name: /Start practice/ }).click();
  // The count-in camera must present the selected bar before the first
  // playable beat. An engraved score that overflows the notation viewport
  // must be scrolled; one that fits already shows every bar, so the camera
  // has nothing to move and scrollTop legitimately stays 0.
  await expect
    .poll(() =>
      page.locator('#notation').evaluate((element) => {
        const view = element.getBoundingClientRect();
        const bar = element.querySelector('.score-bar-highlight[data-score-bar="3"]')?.getBoundingClientRect();
        if (!bar) return false;
        if (element.scrollHeight > element.clientHeight + 1)
          return element.scrollTop > 0 && bar.bottom <= view.bottom + 1;
        return bar.top >= view.top - 1 && bar.bottom <= view.bottom + 1;
      }),
    )
    .toBe(true);
  await expect
    .poll(() => page.evaluate(() => (window as any).rudiment.audioDiagnostics().currentBeat))
    .toBeGreaterThan(8.25);
  expect(await page.evaluate(() => (window as any).rudiment.audioDiagnostics().currentBeat)).toBeLessThan(12);
  await expect(page.locator('#playhead')).not.toHaveClass(/visible/);

  await expect(page.locator('#playhead')).toHaveClass(/visible/, { timeout: 3_000 });
  await expect(page.locator('#playhead')).toHaveAttribute('data-bar', '3');
  await expect(page.getByText(/BAR 4 \/ 4/)).toBeVisible();
  await page.getByRole('button', { name: /Restart/ }).click();
});

test('early first downbeat and later loop hits stay on the selected bar', async ({ page }) => {
  await page.goto('/');
  await setTempo(page, '240');
  await page.getByLabel('Select bars').click();
  await page.getByLabel('Bar 2', { exact: true }).check();
  await page.getByLabel('Close bar selection').click();
  await selectLoops(page, '4');
  await page.getByRole('button', { name: /Start practice/ }).click();

  // Capture feedback in the page while its loop is still visible. A Playwright
  // round trip can otherwise miss it when the next loop clears the score.
  const feedback = await page.evaluate(async () => {
    const beat = () => (window as any).rudiment.audioDiagnostics().currentBeat as number;
    const nextFrame = () => new Promise<void>((resolve) => requestAnimationFrame(() => resolve()));
    const strike = async (
      start: number,
      end: number,
      count: number,
      feedbackDeadline: number,
      needsMarker: boolean,
    ) => {
      while (beat() < start) await nextFrame();
      const hitBeat = beat();
      if (hitBeat >= end) throw new Error(`Missed strike window ${start}–${end}; beat was ${hitBeat}`);
      for (let index = 0; index < count; index++)
        window.dispatchEvent(new KeyboardEvent('keydown', { key: 'j', bubbles: true }));
      let judgement: string | null = null,
        markerRow: string | null = null;
      while (beat() < feedbackDeadline) {
        await nextFrame();
        judgement = document.querySelector('.score-note[data-beat="4"]')?.getAttribute('data-judgement') ?? null;
        markerRow = document.querySelector('.unmatched-hit-marker')?.getAttribute('data-system-row') ?? null;
        if (judgement && (!needsMarker || markerRow)) break;
      }
      return {
        hitBeat,
        feedbackBeat: beat(),
        judgement,
        markerRow,
        wrongBarNotes: document.querySelectorAll('.score-note[data-score-bar="2"][data-judgement]').length,
      };
    };
    return [
      await strike(3.82, 4, 1, 7.9, false),
      await strike(8.02, 8.3, 6, 11.9, true),
      await strike(12.02, 12.3, 6, 15.9, true),
    ];
  });
  expect(feedback[0].judgement, JSON.stringify(feedback[0])).toMatch(/perfect|good|early/);
  for (const loop of feedback.slice(1)) {
    expect(loop.judgement, JSON.stringify(loop)).toMatch(/perfect|good|early|late/);
    expect(loop.markerRow, JSON.stringify(loop)).toBe('1');
    expect(loop.wrongBarNotes, JSON.stringify(loop)).toBe(0);
  }
  await page.getByRole('button', { name: /Restart/ }).click();
});

test('score keeps one bar per system and follows playback vertically without horizontal scrolling', async ({
  page,
}) => {
  await page.goto('/');
  await waitForWorkspaceBootRender(page);
  // The hidden #playhead line mirrors its geometry attributes only while the
  // opt-in perfCounters channel is enabled; normal playback writes nothing.
  await page.evaluate(() => (window as any).rudiment.setDiagnostic('perfCounters', true));
  await page.evaluate(() => {
    const hits = Array.from({ length: 64 }, (_, index) => ({
      beat: index * 0.5,
      notation_beat: index * 0.5,
      notation_duration_beats: 0.5,
      instrument: 'snare',
      articulation: 'center',
      note: 38,
      hand: index % 2 === 0 ? 'R' : 'L',
      accent: false,
    }));
    (window as unknown as { rudiment: { renderScore(exercise: unknown): void } }).rudiment.renderScore({
      title: 'Multi-line Test',
      meter_numerator: 4,
      meter_denominator: 4,
      hits,
    });
  });
  const score = page.locator('#notation'),
    svg = score.locator('svg');
  await expect(svg).toHaveAttribute('aria-label', /Multi-line Test percussion notation/);
  await expect(svg).toHaveAttribute('data-staff-bounds', /^\[/);
  await expect.poll(() => svg.getAttribute('data-bars-per-line')).toBe('1');
  await expect(svg).toHaveAttribute('data-staff-lines', '5');
  const desktopRows = await page
    .locator('.score-note')
    .evaluateAll((notes) => new Set(notes.map((note) => note.getAttribute('data-system-row'))).size);
  expect(desktopRows).toBeGreaterThan(1);
  const playheadCoversStaves = await page.evaluate(() => {
    const app = (window as unknown as { rudiment: { updateScore(beat: number, items: unknown[]): void } }).rudiment;
    const svg = document.querySelector<SVGSVGElement>('#notation svg')!,
      barsPerLine = Number(svg.dataset.barsPerLine),
      meter = 4;
    const bounds = JSON.parse(svg.dataset.staffBounds!) as Array<{ top: number; bottom: number }>;
    return bounds.map((staff, row) => {
      app.updateScore(row * barsPerLine * meter + 0.1, []);
      const line = document.querySelector('#playhead')!;
      return Number(line.getAttribute('y1')) <= staff.top && Number(line.getAttribute('y2')) >= staff.bottom;
    });
  });
  expect(playheadCoversStaves.length).toBeGreaterThan(1);
  expect(playheadCoversStaves.every(Boolean)).toBe(true);
  const systemLayout = await page.evaluate(() => {
    const center = (note: Element) => {
      const bounds = (note.querySelector('.vf-notehead > text') as SVGGraphicsElement).getBBox();
      return bounds.x + bounds.width / 2;
    };
    const firstBar = [...document.querySelectorAll('.score-note[data-score-bar="0"]')],
      secondBar = [...document.querySelectorAll('.score-note[data-score-bar="1"]')];
    const innerGaps = [
      ...firstBar.slice(1).map((note, index) => center(note) - center(firstBar[index])),
      ...secondBar.slice(1).map((note, index) => center(note) - center(secondBar[index])),
    ];
    return {
      counts: JSON.parse(document.querySelector('#notation svg')?.getAttribute('data-system-bar-counts') || '[]'),
      firstStart: center(firstBar[0]),
      secondStart: center(secondBar[0]),
      gapSpread: Math.max(...innerGaps) - Math.min(...innerGaps),
    };
  });
  expect(systemLayout.counts.every((count: number) => count === 1)).toBe(true);
  expect(systemLayout.firstStart).toBeCloseTo(systemLayout.secondStart, 1);
  expect(systemLayout.gapSpread).toBeLessThan(2);

  const cameraMotion = await page.evaluate(() => {
    const app = (window as unknown as { rudiment: { updateScore(beat: number, items: unknown[]): void } }).rudiment;
    const notation = document.querySelector<HTMLElement>('#notation')!;
    const positions = [3.99, 4, 4.25, 4.5, 4.75, 5].map((beat) => {
      app.updateScore(beat, []);
      return notation.scrollTop;
    });
    app.updateScore(4.5, []);
    const repeated = notation.scrollTop;
    return { positions, repeated };
  });
  expect(Math.abs(cameraMotion.positions[1] - cameraMotion.positions[0])).toBeLessThan(1);
  expect(
    cameraMotion.positions.slice(1).every((position, index, items) => index === 0 || position >= items[index - 1]),
  ).toBe(true);
  expect(cameraMotion.positions[2]).toBeGreaterThan(cameraMotion.positions[1]);
  expect(cameraMotion.positions[4]).toBeLessThan(cameraMotion.positions[5]);
  expect(cameraMotion.repeated).toBeCloseTo(cameraMotion.positions[3], 5);

  const nextSystemTransition = await page.evaluate(() => {
    const app = (window as unknown as { rudiment: { updateScore(beat: number, items: unknown[]): void } }).rudiment;
    app.updateScore(3.99, []);
    const before = Number(document.querySelector('#playhead')?.getAttribute('data-x'));
    app.updateScore(4, []);
    const after = Number(document.querySelector('#playhead')?.getAttribute('data-x'));
    return { before, after, row: document.querySelector('#playhead')?.getAttribute('data-row') };
  });
  expect(nextSystemTransition.row).toBe('1');
  expect(nextSystemTransition.after).toBeLessThan(nextSystemTransition.before);

  await page.setViewportSize({ width: 390, height: 844 });
  await expect.poll(() => svg.getAttribute('data-bars-per-line')).toBe('1');
  await expect
    .poll(() => score.evaluate((element) => element.querySelector('svg')?.getBoundingClientRect().width))
    .toBeLessThanOrEqual(390);
  expect(
    await score.evaluate((element) => element.scrollWidth <= element.clientWidth && element.scrollLeft === 0),
  ).toBe(true);

  await page.evaluate(() => {
    const app = (window as unknown as { rudiment: { updateScore(beat: number, items: unknown[]): void } }).rudiment;
    app.updateScore(0, []);
    const first = Number(document.querySelector('#playhead')?.getAttribute('data-x'));
    app.updateScore(0.5, []);
    const next = Number(document.querySelector('#playhead')?.getAttribute('data-x'));
    (window as unknown as { __scoreXProgresses: boolean }).__scoreXProgresses = next > first;
    app.updateScore(7.99, []);
    const endOfBar = Number(document.querySelector('#playhead')?.getAttribute('data-x'));
    app.updateScore(8, []);
    const nextBar = Number(document.querySelector('#playhead')?.getAttribute('data-x'));
    (window as unknown as { __scoreBarWraps: boolean }).__scoreBarWraps = nextBar < endOfBar;
    for (let frame = 0; frame < 30; frame++) app.updateScore(8, []);
  });
  expect(await page.evaluate(() => (window as unknown as { __scoreXProgresses: boolean }).__scoreXProgresses)).toBe(
    true,
  );
  expect(await page.evaluate(() => (window as unknown as { __scoreBarWraps: boolean }).__scoreBarWraps)).toBe(true);
  await expect(page.locator('#playhead')).toHaveAttribute('data-row', '2');
  expect(await score.evaluate((element) => element.scrollTop)).toBeGreaterThan(0);
  expect(await score.evaluate((element) => element.scrollLeft)).toBe(0);
  expect(
    await score.evaluate((element) => {
      const viewport = element.getBoundingClientRect();
      return [2, 3].every((bar) => {
        const note = element.querySelector(`.score-note[data-score-bar="${bar}"]`);
        if (!note) return false;
        const bounds = note.getBoundingClientRect();
        return bounds.top < viewport.bottom && bounds.bottom > viewport.top;
      });
    }),
  ).toBe(true);

  await page.setViewportSize({ width: 1440, height: 900 });
  await expect.poll(() => svg.getAttribute('data-bars-per-line')).toBe('1');
});

test('single-line snare notation is available only when explicitly selected', async ({ page }) => {
  await page.goto('/');
  // A late boot render would replace this exercise before the staff-mode
  // assertion reads the svg (issue #834).
  await waitForWorkspaceBootRender(page);
  await page.evaluate(() => {
    const hits = Array.from({ length: 8 }, (_, index) => ({
      beat: index * 0.5,
      notation_beat: index * 0.5,
      notation_duration_beats: 0.5,
      instrument: 'snare',
      note: 38,
      hand: index % 2 ? 'L' : 'R',
    }));
    (window as unknown as { rudiment: { renderScore(exercise: unknown): void } }).rudiment.renderScore({
      title: 'Snare Rudiment',
      meter_numerator: 4,
      meter_denominator: 4,
      hits,
      staff_mode: 'single_line',
    });
  });
  await expect(page.locator('#notation svg')).toHaveAttribute('data-staff-lines', '1');
});

test('notation uses Rust-classified instruments instead of guessing from MIDI note numbers', async ({ page }) => {
  await page.goto('/');
  await waitForWorkspaceBootRender(page);
  await page.evaluate(() => {
    const hits = [
      {
        id: 'mapped-snare',
        beat: 0,
        notation_beat: 0,
        notation_duration_beats: 1,
        instrument: 'snare',
        articulation: 'rim',
        note: 36,
        hand: 'R',
      },
    ];
    (window as unknown as { rudiment: { renderScore(exercise: unknown): void } }).rudiment.renderScore({
      title: 'Mapped snare',
      meter_numerator: 4,
      meter_denominator: 4,
      hits,
    });
  });
  await expect(page.locator('.score-note[data-midi-notes="36"]')).toHaveAttribute('data-instruments', 'snare');
  await expect(page.locator('.score-note[data-midi-notes="36"]')).toHaveAttribute('data-articulations', 'rim');
});

test('kit MIDI maps to drum staff positions with mixed rhythms and one-bar systems', async ({ page }) => {
  await page.goto('/');
  // A late boot render would replace this exercise before the layout
  // assertions read the svg (issue #834).
  await waitForWorkspaceBootRender(page);
  await page.evaluate(() => {
    const hits = [
      {
        beat: 0,
        notation_beat: 0,
        notation_duration_beats: 0.5,
        instrument: 'kick',
        note: 36,
        hand: 'R',
        accent: true,
      },
      {
        beat: 0,
        notation_beat: 0,
        notation_duration_beats: 0.5,
        instrument: 'snare',
        note: 38,
        hand: 'R',
        accent: true,
      },
      {
        beat: 0,
        notation_beat: 0,
        notation_duration_beats: 0.5,
        instrument: 'closed_hat',
        note: 42,
        hand: 'R',
        accent: true,
      },
      {
        beat: 1.5,
        notation_beat: 1.5,
        notation_duration_beats: 0.75,
        instrument: 'snare',
        note: 38,
        hand: 'L',
        accent: false,
      },
      {
        beat: 2.5,
        notation_beat: 2.5,
        notation_duration_beats: 0.25,
        instrument: 'open_hat',
        articulation: 'open',
        note: 46,
        hand: 'R',
        accent: false,
      },
      {
        beat: 2.25,
        notation_beat: 2.25,
        notation_duration_beats: 0.25,
        instrument: 'snare',
        note: 38,
        hand: 'R',
        accent: false,
      },
      {
        beat: 3,
        notation_beat: 3,
        notation_duration_beats: 0.5,
        instrument: 'snare',
        note: 40,
        hand: 'L',
        accent: false,
      },
      {
        beat: 4,
        notation_beat: 4,
        notation_duration_beats: 0.5,
        instrument: 'ride',
        note: 51,
        hand: 'R',
        accent: false,
      },
      {
        beat: 6,
        notation_beat: 6,
        notation_duration_beats: 0.5,
        instrument: 'tom',
        note: 50,
        hand: 'L',
        accent: false,
      },
      {
        beat: 7,
        notation_beat: 7,
        notation_duration_beats: 0.5,
        instrument: 'closed_hat',
        note: 42,
        hand: 'R',
        accent: false,
      },
      {
        beat: 9,
        notation_beat: 9,
        notation_duration_beats: 0.5,
        instrument: 'snare',
        note: 38,
        hand: 'L',
        accent: false,
      },
      {
        beat: 10,
        notation_beat: 10,
        notation_duration_beats: 0.5,
        instrument: 'crash',
        note: 49,
        hand: 'R',
        accent: true,
      },
      {
        beat: 12,
        notation_beat: 12,
        notation_duration_beats: 0.5,
        instrument: 'kick',
        note: 36,
        hand: 'R',
        accent: false,
      },
      {
        beat: 12.5,
        notation_beat: 12.5,
        notation_duration_beats: 0.5,
        instrument: 'snare',
        note: 40,
        hand: 'L',
        accent: false,
      },
    ];
    (window as unknown as { rudiment: { renderScore(exercise: unknown): void } }).rudiment.renderScore({
      title: 'Kit and mixed meter',
      meter_numerator: 6,
      meter_denominator: 8,
      hits,
    });
  });
  const svg = page.locator('#notation svg');
  await expect(svg).toHaveAttribute('data-staff-lines', '5');
  await expect(svg).toHaveAttribute('data-system-bar-counts');
  const layout = await svg.evaluate((element) => ({
    counts: JSON.parse(element.getAttribute('data-system-bar-counts')!),
    widths: JSON.parse(element.getAttribute('data-system-widths')!),
    barsPerLine: Number(element.getAttribute('data-bars-per-line')),
  }));
  expect(layout.counts.reduce((sum: number, count: number) => sum + count, 0)).toBe(5);
  expect(layout.barsPerLine).toBe(1);
  expect(layout.counts.every((count: number) => count === 1)).toBe(true);
  expect(Math.max(...layout.widths) - Math.min(...layout.widths)).toBeLessThan(1);
  await expect(page.locator('.score-measure-number')).toHaveCount(5);
  await expect(page.locator('.score-barline')).toHaveCount(0);
  await expect(page.locator('[data-score-rest="true"]').first()).toBeVisible();
  await expect(page.locator('.score-note[data-beat="1.5"]')).toHaveAttribute('data-dotted', 'true');
  const chord = page.locator('.score-note[data-beat="0"]');
  await expect(chord).toHaveAttribute('data-midi-notes', '36,38,42');
  const chordY = await chord
    .locator('.vf-notehead')
    .evaluateAll((heads) => heads.map((head) => (head as SVGGraphicsElement).getBBox().y));
  expect(new Set(chordY).size).toBeGreaterThan(1);
  await expect(page.locator('.score-note[data-beat="2.5"] .open-hat-articulation')).toHaveCount(1);
  await expect(page.locator('.score-note[data-beat="2.5"]')).toHaveAttribute('data-articulations', 'open');
});

test('triplet onsets render as grouped triplet notation', async ({ page }) => {
  await page.goto('/');
  // A late boot render would replace this exercise before the tuplet
  // assertions read the svg (issue #834).
  await waitForWorkspaceBootRender(page);
  await page.evaluate(() => {
    const hits = Array.from({ length: 12 }, (_, index) => ({
      beat: index / 3,
      notation_beat: index / 3,
      notation_duration_beats: 1 / 3,
      instrument: 'snare',
      note: 38,
      hand: index % 2 ? 'L' : 'R',
    }));
    (window as unknown as { rudiment: { renderScore(exercise: unknown): void } }).rudiment.renderScore({
      title: 'Triplet Test',
      meter_numerator: 4,
      meter_denominator: 4,
      hits,
    });
  });
  await expect(page.locator('.score-note[data-written-duration="8t"]')).toHaveCount(12);
  await expect(page.locator('.vf-tuplet')).toHaveCount(4);
});

test('playhead interpolates between noteheads and aligns with each note beat', async ({ page }) => {
  await page.goto('/');
  await waitForWorkspaceBootRender(page);
  // The hidden #playhead line's data-x mirror only while the opt-in
  // perfCounters channel is enabled; normal playback writes nothing to it.
  await page.evaluate(() => (window as any).rudiment.setDiagnostic('perfCounters', true));
  const hit = page.locator('.score-note[data-beat="1"]');
  const headX = await hit.locator('.vf-notehead > text').evaluate((head) => {
    const bounds = (head as SVGGraphicsElement).getBBox();
    return bounds.x + bounds.width / 2;
  });
  const xAtBeat = async (beat: number) =>
    page.evaluate((value) => {
      (window as unknown as { rudiment: { updateScore(beat: number, items: unknown[]): void } }).rudiment.updateScore(
        value,
        [],
      );
      return Number(document.querySelector('#playhead')?.getAttribute('data-x'));
    }, beat);
  const exact = await xAtBeat(1);
  const before = await xAtBeat(0.99);
  const between = await xAtBeat(1.25);
  const after = await xAtBeat(1.5);
  expect(exact).toBeCloseTo(headX, 1);
  expect(before).toBeLessThan(exact);
  expect(between).toBeGreaterThan(exact);
  expect(between).toBeLessThan(after);
});

test('playhead keeps an even beat spacing across measures with different rhythms', async ({ page }) => {
  await page.goto('/');
  await waitForWorkspaceBootRender(page);
  await page.evaluate(() => {
    const hits = [
      ...Array.from({ length: 4 }, (_, index) => ({
        beat: index,
        notation_beat: index,
        notation_duration_beats: 1,
        instrument: 'snare',
        note: 38,
        hand: index % 2 ? 'L' : 'R',
      })),
      { beat: 4, notation_beat: 4, notation_duration_beats: 2, instrument: 'snare', note: 38, hand: 'R' },
      { beat: 6, notation_beat: 6, notation_duration_beats: 2, instrument: 'snare', note: 38, hand: 'L' },
      ...Array.from({ length: 8 }, (_, index) => ({
        beat: 8 + index * 0.5,
        notation_beat: 8 + index * 0.5,
        notation_duration_beats: 0.5,
        instrument: 'snare',
        note: 38,
        hand: index % 2 ? 'L' : 'R',
      })),
    ];
    (window as unknown as { rudiment: { renderScore(exercise: unknown): void } }).rudiment.renderScore({
      title: 'Different rhythms',
      meter_numerator: 4,
      meter_denominator: 4,
      hits,
    });
  });
  await expect(page.locator('#notation svg')).toHaveAttribute('data-bars-per-line', '1');
  await page.evaluate(() => (window as any).rudiment.setDiagnostic('perfCounters', true));
  const beatSpacing = await page.evaluate(() => {
    const app = (window as unknown as { rudiment: { updateScore(beat: number, items: unknown[]): void } }).rudiment;
    return Array.from({ length: 3 }, (_, bar) =>
      Array.from({ length: 7 }, (_, step) => {
        const start = bar * 4 + 0.25 + step * 0.5;
        app.updateScore(start, []);
        const before = Number(document.querySelector('#playhead')?.getAttribute('data-x'));
        app.updateScore(start + 0.5, []);
        const after = Number(document.querySelector('#playhead')?.getAttribute('data-x'));
        return after - before;
      }),
    ).flat();
  });
  expect(Math.max(...beatSpacing) - Math.min(...beatSpacing)).toBeLessThan(
    (beatSpacing.reduce((sum, value) => sum + value, 0) / beatSpacing.length) * 0.2,
  );
});

test('playhead keeps a constant visual speed through the end of the final bar', async ({ page }) => {
  await page.goto('/');
  await waitForWorkspaceBootRender(page);
  // The hidden #playhead line's data-x mirror only while the opt-in
  // perfCounters channel is enabled; normal playback writes nothing to it.
  await page.evaluate(() => (window as any).rudiment.setDiagnostic('perfCounters', true));
  const measureDistances = () =>
    page.evaluate(() => {
      const app = (window as unknown as { rudiment: { updateScore(beat: number, items: unknown[]): void } }).rudiment;
      const positions = [14.5, 15, 15.5, 16].map((beat) => {
        app.updateScore(beat, []);
        return Number(document.querySelector('#playhead')?.getAttribute('data-x'));
      });
      return positions.slice(1).map((x, index) => x - positions[index]);
    });
  let distances = await measureDistances();
  const reference = (distances[0] + distances[1]) / 2;
  expect(distances[2]).toBeGreaterThan(reference * 0.9);
  expect(distances[2]).toBeLessThan(reference * 1.1);
  await page.setViewportSize({ width: 390, height: 844 });
  await expect.poll(() => page.locator('#notation svg').getAttribute('data-bars-per-line')).toBe('1');
  distances = await measureDistances();
  expect(Math.max(...distances) - Math.min(...distances)).toBeLessThan(1);
});

test('note glyphs keep their color and opacity as the playhead passes', async ({ page }) => {
  await page.goto('/');
  await waitForWorkspaceBootRender(page);
  const first = page.locator('.score-note[data-beat="0"]');
  const before = await first.evaluate((note) => {
    const head = note.querySelector('.vf-notehead > text')!;
    return {
      fill: getComputedStyle(head).fill,
      opacity: getComputedStyle(note).opacity,
      filter: getComputedStyle(note).filter,
    };
  });
  await page.evaluate(() => {
    const update = (window as unknown as { rudiment: { updateScore(beat: number, items: unknown[]): void } }).rudiment
      .updateScore;
    for (const beat of [0, 1, 2, 3.5, 4, 8]) update(beat, []);
  });
  const after = await first.evaluate((note) => {
    const head = note.querySelector('.vf-notehead > text')!;
    return {
      fill: getComputedStyle(head).fill,
      opacity: getComputedStyle(note).opacity,
      filter: getComputedStyle(note).filter,
    };
  });
  expect(after).toEqual(before);
  expect(after.fill).toBe('rgb(244, 240, 231)');
});

test('notation theme defaults to dark from the first render and respects a saved light preference after reload', async ({
  page,
}) => {
  await page.goto('/');
  await expect(page.locator('#notation svg')).toHaveCount(1);
  await expect(page.locator('.score-measure-number').first()).toBeVisible();
  await expect(page.locator('#score-card')).toHaveClass(/notation-dark/);
  const notationColors = () => {
    return page.evaluate(() => {
      const number = document.querySelector('.score-measure-number') as SVGTextElement | null;
      if (!number) throw new Error('notation chrome missing');
      return { measureNumber: getComputedStyle(number).fill };
    });
  };
  const dark = await notationColors();
  expect(dark.measureNumber).toBe('rgb(158, 169, 163)');
  await expect(page.locator('.score-view-controls')).toHaveCount(0);
  await page.getByRole('button', { name: 'Open settings' }).click();
  const darkToggle = page.locator('#settings-dialog').getByLabel('Dark notation');
  await expect(darkToggle).toBeChecked();
  await darkToggle.uncheck();
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  expect(await notationColors()).toEqual({ measureNumber: 'rgb(102, 109, 104)' });
  await expect(page.locator('#score-card')).not.toHaveClass(/notation-dark/);
  await page.reload();
  await expect(page.locator('#notation svg')).toHaveCount(1);
  await expect(page.locator('#score-card')).not.toHaveClass(/notation-dark/);
  expect(await notationColors()).toEqual({ measureNumber: 'rgb(102, 109, 104)' });
  await page.getByRole('button', { name: 'Open settings' }).click();
  await expect(page.locator('#settings-dialog').getByLabel('Dark notation')).not.toBeChecked();
  await page.locator('#settings-dialog').getByLabel('Dark notation').check();
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await expect(page.locator('#score-card')).toHaveClass(/notation-dark/);
});
