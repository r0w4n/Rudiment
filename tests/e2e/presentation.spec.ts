import { expect, fixedExerciseTest as test, selectDisplayMode, setCountIn } from './fixtures';
import type { Page } from '@playwright/test';

// The combined loop progress/count control opens its own popover; pick a
// configured loop count from it (`'0'` selects the infinite option).
async function selectLoops(page: Page, count: '1' | '2' | '3' | '4' | '5' | '6' | '0') {
  await page.locator('#loop-control-trigger').click();
  const name = count === '0' ? '∞ LOOPS' : count === '1' ? '1 LOOP' : `${count} LOOPS`;
  await page.getByRole('button', { name, exact: true }).click();
}

// Minimal SMF for the shared engraving/highway/playback fixture: two 4/4 bars
// at 60 BPM with simultaneous strokes, sticking lyrics, an accent and rests.
function authoredValidationMidi(): Buffer {
  type Event = { tick: number; bytes: number[] };
  const events: Event[] = [];
  const push = (tick: number, ...bytes: number[]) => events.push({ tick, bytes });
  push(0, 0xff, 0x51, 0x03, 0x0f, 0x42, 0x40); // 60 BPM
  push(0, 0xff, 0x58, 0x04, 0x04, 0x02, 0x18, 0x08); // 4/4
  const lyric = (tick: number, text: string) =>
    push(tick, 0xff, 0x05, text.length, ...Array.from(text, (character) => character.charCodeAt(0)));
  const on = (tick: number, note: number, velocity: number) => push(tick, 0x99, note, velocity);
  const off = (tick: number, note: number) => push(tick, 0x89, note, 0);
  const stroke = (tick: number, note: number, velocity: number, hand: string) => {
    on(tick, note, velocity);
    lyric(tick, hand);
    off(tick + 60, note);
  };
  // Bar 1: simultaneous kick+snare, accented snare, hi-hat, then a rest.
  on(0, 36, 100);
  lyric(0, 'F');
  on(0, 38, 90);
  lyric(0, 'R');
  off(60, 36);
  off(60, 38);
  stroke(480, 38, 120, 'L');
  stroke(1440, 42, 90, 'R');
  // Bar 2 starts with a rest, then snare, snare, and a simultaneous
  // kick+hi-hat at the final onset.
  stroke(2400, 38, 90, 'R');
  stroke(2880, 38, 90, 'L');
  on(3360, 36, 100);
  lyric(3360, 'F');
  on(3360, 42, 90);
  lyric(3360, 'R');
  off(3420, 36);
  off(3420, 42);
  push(3840, 0xff, 0x2f, 0x00);
  events.sort((left, right) => left.tick - right.tick);
  const variableLength = (value: number): number[] => {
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
  let cursor = 0;
  for (const event of events) {
    track.push(...variableLength(event.tick - cursor), ...event.bytes);
    cursor = event.tick;
  }
  const trackData = Buffer.from(track);
  const header = Buffer.alloc(14);
  header.write('MThd', 0);
  header.writeUInt32BE(6, 4);
  header.writeUInt16BE(0, 8);
  header.writeUInt16BE(1, 10);
  header.writeUInt16BE(480, 12);
  const trackHeader = Buffer.alloc(8);
  trackHeader.write('MTrk', 0);
  trackHeader.writeUInt32BE(trackData.length, 4);
  return Buffer.concat([header, trackHeader, trackData]);
}

async function importMidi(page: Page, name: string, buffer: Buffer) {
  await page.locator('#midi-library-trigger').click();
  const libraryDialog = page.getByRole('dialog', { name: 'Exercise library' });
  const chooser = page.waitForEvent('filechooser');
  await libraryDialog.getByRole('button', { name: 'Import MIDI' }).click();
  await (await chooser).setFiles({ name, mimeType: 'audio/midi', buffer });
  await expect(libraryDialog).toHaveCount(0);
}

test('Highway replaces notation, persists and keeps the transport running', async ({ page }, testInfo) => {
  await page.goto('/');
  // The display toggle lives in the score header, grouped with the workspace
  // action buttons (#100); switching views must not pause or restart a running
  // practice session.
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '0');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  const viewToggle = page.locator('#view-toggle');
  await expect(viewToggle).toHaveAttribute('aria-label', 'Switch to Highway');
  await viewToggle.click();
  await expect(viewToggle).toHaveAttribute('aria-label', 'Switch to Notation');
  await expect(page.locator('#highway svg')).toBeVisible();
  expect((await page.locator('#highway-timeline').boundingBox())!.height).toBeGreaterThan(100);
  await expect(page.locator('#notation')).toBeHidden();
  await expect(page.locator('#score-card')).toHaveCSS('background-color', 'rgb(23, 28, 25)');
  await page.getByRole('button', { name: /Start practice/ }).click();
  await expect
    .poll(() => page.evaluate(() => (window as any).rudiment.audioDiagnostics().currentBeat))
    .toBeGreaterThan(0.1);
  const before = await page.evaluate(() => (window as any).rudiment.audioDiagnostics().currentBeat);
  await expect
    .poll(() => page.evaluate(() => (window as any).rudiment.audioDiagnostics().currentBeat))
    .toBeGreaterThan(before);
  expect(await page.evaluate(() => (window as any).rudiment.audioDiagnostics().activeRun)).toBe(true);
  await page.screenshot({ path: testInfo.outputPath('highway-desktop.png') });
  await page.setViewportSize({ width: 1180, height: 820 });
  await expect.poll(async () => (await page.locator('#highway-timeline').boundingBox())!.width).toBeLessThan(1150);
  await page.screenshot({ path: testInfo.outputPath('highway-ipad-landscape.png') });
  await selectDisplayMode(page, 'Notation');
  await expect(page.locator('#notation svg')).toBeVisible();
  await expect(page.locator('#highway')).toBeHidden();
  // Switching views keeps the run active; the transport never restarts.
  await expect
    .poll(() => page.evaluate(() => (window as any).rudiment.audioDiagnostics().currentBeat))
    .toBeGreaterThan(before);
  expect(await page.evaluate(() => (window as any).rudiment.audioDiagnostics().activeRun)).toBe(true);
  for (let index = 0; index < 3; index++) {
    await selectDisplayMode(page, 'Highway');
    await expect(page.locator('#highway svg')).toHaveCount(1);
    await selectDisplayMode(page, 'Notation');
    await expect(page.locator('#highway svg')).toHaveCount(0);
    expect(await page.evaluate(() => (window as any).rudiment.presentationActive())).toBe(false);
  }
  await selectDisplayMode(page, 'Highway');
  await page.reload();
  await expect(page.locator('#highway svg')).toBeVisible();
  await expect(page.locator('#view-toggle')).toHaveAttribute('aria-label', 'Switch to Notation');
});

test('engraving, highway and playback agree on one authored fixture', async ({ page }) => {
  // Independent expected data, authored here rather than read back from the
  // candidate: bar-relative onsets, instruments, sticking, accents and rests.
  const expected = [
    { beat: 0, instrument: 'kick', hand: 'Unknown', accent: false },
    { beat: 0, instrument: 'snare', hand: 'R', accent: false },
    { beat: 1, instrument: 'snare', hand: 'L', accent: true },
    { beat: 3, instrument: 'closed_hat', hand: 'R', accent: false },
    { beat: 5, instrument: 'snare', hand: 'R', accent: false },
    { beat: 6, instrument: 'snare', hand: 'L', accent: false },
    { beat: 7, instrument: 'kick', hand: 'Unknown', accent: false },
    { beat: 7, instrument: 'closed_hat', hand: 'R', accent: false },
  ];
  const ordered = (rows: typeof expected) =>
    [...rows].sort((left, right) => left.beat - right.beat || left.instrument.localeCompare(right.instrument));

  await page.goto('/');
  await importMidi(page, 'authored-validation.mid', authoredValidationMidi());

  // Engraving: the same onsets, chord members, sticking, accents and rests.
  await expect(page.locator('#notation svg')).toBeVisible();
  const notation = await page.locator('.score-note').evaluateAll((nodes) =>
    nodes.map((node) => ({
      beat: Number(node.getAttribute('data-beat')),
      instruments: (node.getAttribute('data-instruments') ?? '').split(','),
      accent: node.getAttribute('data-accent') === 'true',
    })),
  );
  expect(notation.map((group) => group.beat)).toEqual([0, 1, 3, 5, 6, 7]);
  expect(notation[0].instruments.sort()).toEqual(['kick', 'snare']);
  expect(notation[5].instruments.sort()).toEqual(['closed_hat', 'kick']);
  expect(notation.filter((group) => group.accent).map((group) => group.beat)).toEqual([1]);
  await expect(page.locator('.score-sticking-r')).toHaveCount(4);
  await expect(page.locator('.score-sticking-l')).toHaveCount(2);
  await expect(page.locator('[data-score-rest]').first()).toBeVisible();
  await expect(page.locator('.score-note[data-beat="2"]')).toHaveCount(0);
  await expect(page.locator('.score-note[data-beat="4"]')).toHaveCount(0);
  await expect(page.locator('.score-note[data-score-bar="0"]').first()).toBeVisible();
  await expect(page.locator('.score-note[data-score-bar="1"]').last()).toBeVisible();

  // Highway: the same events projected with the same bars, onsets, lanes,
  // sticking, accents and simultaneous strokes.
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '0');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await selectDisplayMode(page, 'Highway');
  await expect(page.locator('.highway-svg')).toBeVisible();
  const highway = await page.locator('.highway-note').evaluateAll((nodes) =>
    nodes.map((node) => ({
      beat: Number(node.getAttribute('data-position')),
      instrument: node.getAttribute('data-instrument') ?? '',
      hand: node.getAttribute('data-hand') ?? '',
      accent: node.getAttribute('data-accent') === 'true',
    })),
  );
  expect(ordered(highway)).toEqual(ordered(expected));
  await expect(page.locator('.highway-note[data-position="0"]')).toHaveCount(2);
  await expect(page.locator('.highway-note[data-position="7"]')).toHaveCount(2);
  await expect(page.locator('.highway-note[data-position="2"]')).toHaveCount(0);
  await expect(page.locator('.highway-note[data-position="4"]')).toHaveCount(0);
  expect(await page.locator('.highway-grid-bar text').allTextContents()).toEqual(['BAR 1', 'BAR 2']);

  // Tablet layout keeps the same projection legible inside the viewport.
  await page.setViewportSize({ width: 820, height: 1180 });
  await expect(page.locator('.highway-svg')).toBeVisible();
  expect((await page.locator('#highway-timeline').boundingBox())!.width).toBeLessThanOrEqual(820);
  await expect(page.locator('.highway-note[data-position="0"]')).toHaveCount(2);

  // Playback: the projected note stays on the transport-derived beat map, then
  // freezes when paused and moves again when resumed.
  const measure = () =>
    page.evaluate(() => {
      const app = (window as unknown as { rudiment: { audioDiagnostics(): { currentBeat: number } } }).rudiment;
      const viewport = document.querySelector('#highway-timeline')!.getBoundingClientRect();
      const svg = document.querySelector<SVGSVGElement>('.highway-svg')!;
      const width = svg.viewBox.baseVal.width;
      const beat = app.audioDiagnostics().currentBeat;
      const marker = document.querySelector('.highway-note[data-position="5"] rect')?.getBoundingClientRect();
      return marker
        ? { beat, width, centre: viewport.left + viewport.width / 2, note: marker.left + marker.width / 2, expected: 5 }
        : null;
    });
  await page.getByRole('button', { name: /Start practice/ }).click();
  await expect
    .poll(() =>
      page.evaluate(
        () =>
          (
            window as unknown as { rudiment: { audioDiagnostics(): { currentBeat: number } } }
          ).rudiment.audioDiagnostics().currentBeat,
      ),
    )
    .toBeGreaterThan(0.4);
  await expect
    .poll(async () => {
      const sample = await measure();
      return sample
        ? Math.abs(sample.note - (sample.centre + ((sample.expected - sample.beat) * sample.width) / 10))
        : Infinity;
    })
    .toBeLessThan(8);
  await page.getByRole('button', { name: /Pause/ }).click();
  await expect
    .poll(() =>
      page.evaluate(
        () =>
          (
            window as unknown as { rudiment: { audioDiagnostics(): { activeRun: boolean } } }
          ).rudiment.audioDiagnostics().activeRun,
      ),
    )
    .toBe(false);
  const paused = await measure();
  await page.waitForTimeout(200);
  const still = await measure();
  expect(Math.abs((still?.note ?? 0) - (paused?.note ?? 0))).toBeLessThan(1);
  await page.getByRole('button', { name: /Resume/ }).click();
  await expect.poll(async () => (await measure())?.note ?? Infinity).toBeLessThan(paused!.note);
});

test('Highway uses the transport position beneath a fixed centre playhead', async ({ page }) => {
  await page.goto('/');
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '0');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await selectDisplayMode(page, 'Highway');
  await expect(page.locator('.highway-note').first()).toBeVisible();
  await page.getByRole('button', { name: /Start practice/ }).click();
  const measure = () =>
    page.evaluate(() => {
      const app = (window as any).rudiment;
      const viewport = document.querySelector('#highway-timeline')!.getBoundingClientRect();
      const line = document.querySelector('.highway-playhead line')!.getBoundingClientRect();
      const note = document.querySelector('.highway-note[data-note-id="p-0-2"]')!;
      const marker = note.querySelector('rect')!.getBoundingClientRect();
      return {
        beat: app.audioDiagnostics().currentBeat,
        width: viewport.width,
        centre: viewport.left + viewport.width / 2,
        line: line.left,
        note: marker.left + marker.width / 2,
        expected: Number(note.getAttribute('data-position')),
      };
    });
  const first = await measure();
  await page.waitForTimeout(300);
  const second = await measure();
  expect(Math.abs(first.line - first.centre)).toBeLessThan(1);
  expect(Math.abs(second.line - second.centre)).toBeLessThan(1);
  expect(second.note).toBeLessThan(first.note);
  expect(Math.abs(second.note - (second.centre + ((second.expected - second.beat) * second.width) / 10))).toBeLessThan(
    8,
  );
  await page.getByRole('button', { name: /Pause/ }).click();
  const paused = await measure();
  await page.waitForTimeout(150);
  expect((await measure()).note).toBe(paused.note);
  await page.locator('#visual-metronome').click();
  await page.locator('#metronome-popover').getByLabel('Tempo in BPM').fill('120');
  await page.getByLabel('Close metronome settings').click();
  await page.getByRole('button', { name: /Resume/ }).click();
  await expect.poll(async () => (await measure()).note).toBeLessThan(paused.note);
  await expect.poll(() => page.evaluate(() => (window as any).rudiment.audioDiagnostics().transportBpm)).toBe(120);
  await expect
    .poll(async () => {
      const faster = await measure();
      return Math.abs(faster.note - (faster.centre + ((faster.expected - faster.beat) * faster.width) / 10));
    })
    .toBeLessThan(8);
});

test('Highway rests at the count-in position without jumping on start', async ({ page }) => {
  await page.goto('/');
  await selectDisplayMode(page, 'Highway');
  const position = () =>
    page.evaluate(() => {
      const svg = document.querySelector<SVGSVGElement>('.highway-svg')!;
      const moving = svg.querySelector<SVGGElement>('.highway-moving')!;
      const width = svg.viewBox.baseVal.width;
      const x = moving.transform.baseVal.consolidate()!.matrix.e;
      return (width / 2 - x) / Math.max(80, width / 10);
    });
  await expect.poll(position).toBeCloseTo(-4, 3);
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '2');
  await expect.poll(position).toBeCloseTo(-8, 3);
  await setCountIn(page, '0');
  await expect.poll(position).toBeCloseTo(0, 3);
  await setCountIn(page, '1');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await page.getByLabel('Select bars').click();
  await page.getByLabel('Bar 3', { exact: true }).check();
  await page.getByLabel('Close bar selection').click();
  await expect.poll(position).toBeCloseTo(4, 3);
  await page.evaluate(() => {
    const svg = document.querySelector<SVGSVGElement>('.highway-svg')!;
    const moving = svg.querySelector<SVGGElement>('.highway-moving')!;
    const positions: number[] = [];
    (window as any).__highwayStartPositions = positions;
    const observer = new MutationObserver(() => {
      const width = svg.viewBox.baseVal.width;
      const x = moving.transform.baseVal.consolidate()!.matrix.e;
      positions.push((width / 2 - x) / Math.max(80, width / 10));
    });
    observer.observe(moving, { attributes: true, attributeFilter: ['transform'] });
    (window as any).__highwayStartObserver = observer;
  });
  await page.getByRole('button', { name: /Start practice/ }).click();
  await expect.poll(() => page.evaluate(() => (window as any).rudiment.audioDiagnostics().activeRun)).toBe(true);
  await page.waitForTimeout(100);
  const observed = await page.evaluate(() => {
    (window as any).__highwayStartObserver.disconnect();
    return (window as any).__highwayStartPositions as number[];
  });
  expect(observed.length).toBeGreaterThan(0);
  expect(Math.min(...observed)).toBeGreaterThan(3.9);
  expect(Math.max(...observed)).toBeLessThan(5);
  await page.getByRole('button', { name: /Restart/ }).click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await expect.poll(() => page.evaluate(() => (window as any).rudiment.audioDiagnostics().activeRun)).toBe(true);
  await expect.poll(position).toBeGreaterThanOrEqual(3.9);
});

test('Highway freezes at the paused count-in position and resumes without jumping', async ({ page }, testInfo) => {
  test.setTimeout(60_000);
  await page.goto('/');
  await selectDisplayMode(page, 'Highway');
  // A slow tempo keeps the four-beat count-in long enough to pause inside it,
  // and a 1180px iPad-landscape viewport exercises the responsive layout.
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '1');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await page.locator('#visual-metronome').click();
  await page.locator('#metronome-popover').getByLabel('Tempo in BPM').fill('60');
  await page.getByLabel('Close metronome settings').click();
  // The rendered highway position expressed in beats, as in the start test.
  const position = () =>
    page.evaluate(() => {
      const svg = document.querySelector<SVGSVGElement>('.highway-svg')!;
      const moving = svg.querySelector<SVGGElement>('.highway-moving')!;
      const width = svg.viewBox.baseVal.width;
      const x = moving.transform.baseVal.consolidate()!.matrix.e;
      return (width / 2 - x) / Math.max(80, width / 10);
    });
  const beatsAt = () => page.evaluate(() => (window as any).rudiment.audioDiagnostics().currentBeat);
  const pauseInsideCountIn = async (range: [number, number]) => {
    await page.waitForFunction(([low, high]) => {
      const beat = (window as any).rudiment.audioDiagnostics().currentBeat;
      return Number.isFinite(beat) && beat <= high && beat >= low;
    }, range);
    await page.getByRole('button', { name: /Pause/ }).click();
    await expect.poll(() => page.evaluate(() => (window as any).rudiment.audioDiagnostics().activeRun)).toBe(false);
    const frozen = await position();
    expect(frozen, 'stays inside the count-in instead of jumping to the first note').toBeGreaterThan(range[0]);
    expect(frozen).toBeLessThan(range[1]);
    // Stationary for the whole paused period.
    await page.waitForTimeout(400);
    expect(Math.abs((await position()) - frozen)).toBeLessThan(0.02);
    return frozen;
  };
  await expect.poll(position).toBeCloseTo(-4, 1);
  await page.getByRole('button', { name: /Start practice/ }).click();
  await expect.poll(() => page.evaluate(() => (window as any).rudiment.audioDiagnostics().activeRun)).toBe(true);
  const first = await pauseInsideCountIn([-2.0, -0.9]);
  // A paused count-in keeps its position across an iPad-landscape resize.
  await page.setViewportSize({ width: 1180, height: 820 });
  await page.waitForTimeout(200);
  expect(Math.abs((await position()) - first)).toBeLessThan(0.05);
  await page.screenshot({ path: testInfo.outputPath('highway-paused-countin-ipad.png') });
  // Record every transform the highway paints from here until past beat 0,
  // spanning a repeated pause/resume cycle inside the same count-in.
  await page.evaluate(() => {
    const svg = document.querySelector<SVGSVGElement>('.highway-svg')!;
    const moving = svg.querySelector<SVGGElement>('.highway-moving')!;
    const read = () => {
      const width = svg.viewBox.baseVal.width;
      const x = moving.transform.baseVal.consolidate()!.matrix.e;
      return (width / 2 - x) / Math.max(80, width / 10);
    };
    const positions: number[] = [];
    (window as any).__highwayPositions = positions;
    const observer = new MutationObserver(() => positions.push(read()));
    observer.observe(moving, { attributes: true, attributeFilter: ['transform'] });
    (window as any).__highwayObserver = observer;
  });
  await page.getByRole('button', { name: /Resume/ }).click();
  const second = await pauseInsideCountIn([-0.95, -0.35]);
  expect(second - first, 'resuming never replays the whole count-in').toBeLessThan(2.0);
  await page.getByRole('button', { name: /Resume/ }).click();
  await expect.poll(beatsAt).toBeGreaterThan(0.2);
  const [beatNow, positions] = await page.evaluate(() => {
    (window as any).__highwayObserver.disconnect();
    return [(window as any).rudiment.audioDiagnostics().currentBeat, (window as any).__highwayPositions];
  });
  expect(positions.length).toBeGreaterThan(0);
  // Resuming must start at the frozen beat and never jump backwards to a
  // restarted count-in or forwards to the first playable note.
  expect(Math.min(...positions)).toBeGreaterThanOrEqual(first - 0.05);
  expect(Math.min(...positions)).toBeLessThanOrEqual(first + 0.1);
  expect(Math.max(...positions)).toBeLessThan(beatNow + 0.1);
  await page.getByRole('button', { name: /Pause/ }).click();
});

test('Highway colours the expected note directly without secondary hit markers', async ({ page }) => {
  await page.goto('/');
  await selectDisplayMode(page, 'Highway');
  const note = page.locator('.highway-note[data-note-id="p-0-0"][data-iteration="0"]');
  await expect(note).toBeAttached();
  const rect = note.locator('rect');
  await expect(rect).toBeAttached();
  const readStyle = () =>
    rect.evaluate((element) => {
      const style = getComputedStyle(element);
      return { fill: style.fill, stroke: style.stroke };
    });
  await expect.poll(readStyle).toEqual({
    fill: 'rgba(0, 0, 0, 0)',
    stroke: 'rgb(244, 240, 231)',
  });
  const expectedStyle = await readStyle();
  expect(expectedStyle.fill).toBe('rgba(0, 0, 0, 0)');
  expect(expectedStyle.stroke).toBe('rgb(244, 240, 231)');
  const fills: Record<string, string> = {
    perfect: 'rgb(47, 207, 136)',
    good: 'rgb(115, 217, 147)',
    early: 'rgb(239, 138, 62)',
    late: 'rgb(168, 121, 221)',
  };
  for (const judgement of ['perfect', 'good', 'early', 'late', 'missed']) {
    await page.evaluate(
      (value) =>
        (window as any).rudiment.presentationJudgements([{ expected_id: 'p-0-0', iteration: 0, judgement: value }]),
      judgement,
    );
    await expect(note).toHaveAttribute('data-judgement', judgement);
    await expect(note).toHaveAttribute('aria-label', new RegExp(judgement));
    await expect(note.locator('.highway-judgement')).toHaveCount(0);
    const style = await rect.evaluate((element) => {
      const computed = getComputedStyle(element);
      return { fill: computed.fill, stroke: computed.stroke };
    });
    if (judgement === 'missed') expect(style).toEqual(expectedStyle);
    else expect(style).toEqual({ fill: fills[judgement], stroke: fills[judgement] });
  }
  await expect(note.locator('.highway-hand')).toHaveText('R');
});

test('authoritative misses remain neutral in Highway while Notation receives the same result', async ({ page }) => {
  await page.goto('/');
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '0');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await page.locator('#visual-metronome').click();
  await page.locator('#metronome-popover').getByLabel('Tempo in BPM').fill('240');
  await page.getByLabel('Close metronome settings').click();
  await page.getByLabel('Select bars').click();
  await page.getByLabel('Bar 1', { exact: true }).check();
  await page.getByLabel('Close bar selection').click();
  // Four loops keep the run active well past the post-switch assertions
  // below; the transport toggle no longer pauses it (#100).
  await selectLoops(page, '4');
  await selectDisplayMode(page, 'Highway');
  await page.getByRole('button', { name: /Start practice/ }).click();

  const first = page.locator('.highway-note[data-note-id="p-0-0"][data-iteration="0"]');
  await expect(first).toHaveAttribute('data-judgement', 'missed', { timeout: 3000 });
  await expect(first).toHaveAttribute('aria-label', /missed/);
  await expect(first.locator('.highway-judgement')).toHaveCount(0);
  expect(
    await first.locator('rect').evaluate((element) => {
      const style = getComputedStyle(element);
      return { fill: style.fill, stroke: style.stroke };
    }),
  ).toEqual({ fill: 'rgba(0, 0, 0, 0)', stroke: 'rgb(244, 240, 231)' });

  await selectDisplayMode(page, 'Notation');
  await expect(page.locator('.vf-notehead[data-judgement="missed"]').first()).toBeAttached();
  // Switching views via the header toggle (#100) never pauses the run.
  expect(await page.evaluate(() => (window as any).rudiment.audioDiagnostics().activeRun)).toBe(true);
});

test('unmatched live strikes render as lane-aligned red dots and clear on restart', async ({ page }) => {
  await page.goto('/');
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '0');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await selectDisplayMode(page, 'Highway');
  await page.getByRole('button', { name: /Start practice/ }).click();
  await page.evaluate(async () => {
    const app = (window as any).rudiment;
    while (app.audioDiagnostics().currentBeat < 0.24)
      await new Promise<void>((resolve) => requestAnimationFrame(() => resolve()));
    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'j', bubbles: true }));
    while (app.audioDiagnostics().currentBeat < 0.28)
      await new Promise<void>((resolve) => requestAnimationFrame(() => resolve()));
    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'j', bubbles: true }));
  });

  const dot = page.locator('.highway-unmatched-hit');
  await expect(dot).toHaveCount(2);
  await expect(dot.first()).toHaveAttribute('data-judgement', 'extra');
  await expect(dot.first()).toHaveAttribute('data-instrument', 'snare');
  await expect(dot.first()).toHaveCSS('fill', 'rgb(216, 61, 53)');
  const positions = await dot.evaluateAll((elements) =>
    elements.map((element) => Number(element.getAttribute('data-position'))),
  );
  expect(positions[0]).toBeGreaterThan(0.2);
  expect(positions[1]).toBeGreaterThan(positions[0]);
  expect(positions[1]).toBeLessThan(0.4);
  const lane = (await page.locator('.highway-lane[data-lane="snare"]').boundingBox())!;
  const marker = (await dot.first().boundingBox())!;
  expect(marker.y + marker.height / 2).toBeCloseTo(lane.y + lane.height / 2, 0);

  await selectDisplayMode(page, 'Notation');
  await expect(page.locator('.unmatched-hit-marker')).toHaveCount(2);
  await selectDisplayMode(page, 'Highway');
  await expect(dot).toHaveCount(2);
  await page.getByRole('button', { name: /Restart/ }).click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await expect(dot).toHaveCount(0);
  await expect(page.locator('.highway-note[data-judgement="expected"]')).not.toHaveCount(0);
  await page.getByRole('button', { name: /Pause/ }).click();
});

test('Highway colours only the scored repetition and disposes when switched away', async ({ page }) => {
  await page.goto('/');
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '0');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await page.locator('#visual-metronome').click();
  await page.locator('#metronome-popover').getByLabel('Tempo in BPM').fill('120');
  await page.getByLabel('Close metronome settings').click();
  await page.getByLabel('Select bars').click();
  await page.getByLabel('Bar 1', { exact: true }).check();
  await page.getByLabel('Close bar selection').click();
  // Leave enough musical time for the view switches even on a loaded runner;
  // the transport toggle itself must not pause the run (#100).
  await selectLoops(page, '6');
  await selectDisplayMode(page, 'Highway');
  await page.getByRole('button', { name: /Start practice/ }).click();
  const hit = async (target: number) =>
    page.evaluate(async (beat) => {
      const app = (window as any).rudiment;
      // Keep the intended 10 ms lead at 240 BPM; RAF polling can quantize the
      // input past the target and make this repeated-note scoring proof flaky.
      while (app.audioDiagnostics().currentBeat < beat - 0.04) {
        await new Promise<void>((resolve) => setTimeout(resolve, 1));
      }
      window.dispatchEvent(new KeyboardEvent('keydown', { key: 'j', bubbles: true }));
    }, target);
  await hit(1);
  const first = page.locator('.highway-note[data-note-id="p-0-2"][data-iteration="0"]');
  await expect(first).toHaveAttribute('data-judgement', /perfect|good|early|late/);
  await expect(first.locator('.highway-judgement')).toHaveCount(0);
  await expect(page.locator('.highway-unmatched-hit')).toHaveCount(0);
  await expect(first).toHaveAttribute('aria-label', /perfect|good|early|late/);
  const second = page.locator('.highway-note[data-note-id="p-0-2"][data-iteration="1"]');
  await expect(second).toHaveAttribute('data-judgement', 'expected');
  await hit(5);
  await expect(second).toHaveAttribute('data-judgement', /perfect|good|early|late/);
  const assessment = await second.getAttribute('data-judgement');
  await selectDisplayMode(page, 'Notation');
  expect(await page.evaluate(() => (window as any).rudiment.presentationActive())).toBe(false);
  await expect(page.locator('#highway svg')).toHaveCount(0);
  // Switching views via the header toggle (#100) never pauses the run.
  expect(await page.evaluate(() => (window as any).rudiment.audioDiagnostics().activeRun)).toBe(true);
  await selectDisplayMode(page, 'Highway');
  await expect(second).toHaveAttribute('data-judgement', assessment!);
});

test('a confirmed judgement survives pause and resume with the scorer preserved', async ({ page }) => {
  await page.goto('/');
  // Throttle the page so a transport frame can plausibly land after the
  // pause stops the transport, like on a loaded CI runner.
  const session = await page.context().newCDPSession(page);
  await session.send('Emulation.setCPUThrottlingRate', { rate: 4 });
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '0');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await page.locator('#visual-metronome').click();
  await page.locator('#metronome-popover').getByLabel('Tempo in BPM').fill('60');
  await page.getByLabel('Close metronome settings').click();
  await page.getByLabel('Select bars').click();
  await page.getByLabel('Bar 1', { exact: true }).check();
  await page.getByLabel('Close bar selection').click();
  await selectLoops(page, '2');
  await selectDisplayMode(page, 'Highway');
  await page.getByRole('button', { name: /Start practice/ }).click();
  const hit = async (target: number) =>
    page.evaluate(async (beat) => {
      const app = (window as any).rudiment;
      while (app.audioDiagnostics().currentBeat < beat - 0.03)
        await new Promise<void>((resolve) => requestAnimationFrame(() => resolve()));
      window.dispatchEvent(new KeyboardEvent('keydown', { key: 'j', bubbles: true }));
    }, target);
  await hit(1);
  const first = page.locator('.highway-note[data-note-id="p-0-2"][data-iteration="0"]');
  await expect(first).toHaveAttribute('data-judgement', /perfect|good|early|late/);
  const assessment = await first.getAttribute('data-judgement');
  // Repeated pause/resume cycles inside the first loop. If a straggler
  // transport frame ever consumes the resume marker, the next resume would
  // launch as a fresh run, discard the preserved scorer and re-score the
  // already-decided hit over the confirmed feedback.
  // The two clicks and the observation are driven from inside the page at
  // exact beat thresholds: a throttled runner can pause for well over a
  // second between Playwright round trips, which let the transport wrap the
  // selected bar's 4-beat loop (clearing the previous loop's judgements by
  // design) before the assertion ran (issue #834). The paused frames before
  // Resume still let any queued straggler frame run while paused.
  const cycles = await page.evaluate(
    async ({ thresholds, assessment: expected }) => {
      const app = (window as any).rudiment;
      const button = () => document.querySelector<HTMLButtonElement>('.start-button')!;
      const note = () => document.querySelector('.highway-note[data-note-id="p-0-2"][data-iteration="0"]');
      const frame = () => new Promise<void>((resolve) => requestAnimationFrame(() => resolve()));
      const results: Array<{
        pauseAt: number;
        before: number;
        paused: number;
        resumed: number;
        active: boolean;
        judgement: string | null;
      }> = [];
      for (const pauseAt of thresholds) {
        const deadline = performance.now() + 15_000;
        while (app.audioDiagnostics().currentBeat < pauseAt) {
          if (performance.now() > deadline) throw new Error(`beat did not reach ${pauseAt}`);
          await frame();
        }
        const before = app.audioDiagnostics().currentBeat;
        button().click();
        const paused = app.audioDiagnostics().currentBeat;
        await frame();
        await frame();
        button().click();
        let activeWait = 0;
        while (!app.audioDiagnostics().activeRun && activeWait++ < 600) await frame();
        for (let tick = 0; tick < 3; tick++) await frame();
        const result = {
          pauseAt,
          before,
          paused,
          resumed: app.audioDiagnostics().currentBeat,
          active: Boolean(app.audioDiagnostics().activeRun),
          judgement: note()?.getAttribute('data-judgement') ?? null,
        };
        results.push(result);
        if (!result.active || result.judgement !== expected) break;
      }
      return results;
    },
    { thresholds: [1.4, 2, 2.6], assessment },
  );
  expect(cycles.map((cycle) => cycle.pauseAt)).toEqual([1.4, 2, 2.6]);
  for (const cycle of cycles) {
    expect(cycle.before, 'cycle stays inside the first loop').toBeLessThan(4);
    expect(cycle.judgement, `judgement after resume at beat ${cycle.pauseAt}`).toBe(assessment);
    expect(cycle.active).toBe(true);
  }
  await page.getByRole('button', { name: 'Pause', exact: true }).click();
});

test('pause and resume preserve scoring from a later bar with a negative run origin', async ({ page }) => {
  await page.goto('/');
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '0');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await page.locator('#visual-metronome').click();
  await page.locator('#metronome-popover').getByLabel('Tempo in BPM').fill('40');
  await page.getByLabel('Close metronome settings').click();
  // Practising bar 2 alone starts the segment at beat 4, so beat 0 maps
  // before the performance clock and the run origin is negative.
  await page.getByLabel('Select bars').click();
  await page.getByLabel('Bar 1', { exact: true }).uncheck();
  await page.getByLabel('Bar 2', { exact: true }).check();
  await page.getByLabel('Close bar selection').click();
  await selectLoops(page, '2');
  await selectDisplayMode(page, 'Highway');
  await page.getByRole('button', { name: /Start practice/ }).click();
  const beat = () => page.evaluate(() => (window as any).rudiment.audioDiagnostics().currentBeat as number);
  await expect.poll(beat).toBeGreaterThan(4.0);
  const hit = async (target: number) =>
    page.evaluate(async (targetBeat) => {
      const app = (window as any).rudiment;
      while (app.audioDiagnostics().currentBeat < targetBeat - 0.03)
        await new Promise<void>((resolve) => requestAnimationFrame(() => resolve()));
      window.dispatchEvent(new KeyboardEvent('keydown', { key: 'j', bubbles: true }));
    }, target);
  // Bar 2's notes sit at beats 4.0, 4.5, ... 7.5; hit the middle note so the
  // scorer exists and the next note is still ahead.
  await hit(5);
  const first = page.locator('.highway-note[data-note-id="p-1-2"][data-iteration="0"]');
  await expect(first).toHaveAttribute('data-judgement', /perfect|good|early|late/);
  const assessment = await first.getAttribute('data-judgement');
  const pauseBeat = await beat();
  await page.getByRole('button', { name: 'Pause', exact: true }).click();
  await page.getByRole('button', { name: 'Resume', exact: true }).click();
  expect(await page.evaluate(() => (window as any).rudiment.audioDiagnostics().activeRun)).toBe(true);
  // Losing the negative origin would resume as a fresh run and discard the
  // scorer, resetting this already-confirmed judgement.
  await expect(first).toHaveAttribute('data-judgement', assessment!);
  await expect(first).toHaveCount(1);
  // The resumed position continues from the pause rather than restarting at
  // bar 2's first beat, so the next note is neither duplicated nor missed.
  expect(await beat()).toBeGreaterThanOrEqual(pauseBeat - 0.25);
  const next = page.locator('.highway-note[data-note-id="p-1-3"][data-iteration="0"]');
  await expect(next).toHaveAttribute('data-judgement', 'expected');
  await hit(5.5);
  await expect(next).toHaveAttribute('data-judgement', /perfect|good|early|late/);
  await expect(page.locator('.highway-unmatched-hit')).toHaveCount(0);
  await page.getByRole('button', { name: 'Pause', exact: true }).click();
});

test('unsupported instruments are announced and a later snare exercise remounts', async ({ page }) => {
  // GM 39 is a hand clap: classified as other_percussion, which has no
  // dedicated highway lane, so it must still be rejected and announced.
  const track = [0, 0x99, 39, 100, 0x83, 0x60, 0x99, 38, 100, 0x83, 0x60, 0xff, 0x2f, 0];
  const midi = Buffer.from([
    0x4d,
    0x54,
    0x68,
    0x64,
    0,
    0,
    0,
    6,
    0,
    0,
    0,
    1,
    1,
    0xe0,
    0x4d,
    0x54,
    0x72,
    0x6b,
    0,
    0,
    0,
    track.length,
    ...track,
  ]);
  await page.route('**/unsupported-highway.mid', (route) =>
    route.fulfill({ status: 200, body: midi, contentType: 'audio/midi' }),
  );
  await page.goto('/');
  await selectDisplayMode(page, 'Highway');
  await expect(page.locator('#highway svg')).toBeVisible();
  await page.evaluate(() =>
    (window as any).rudiment.loadBundledFromLibrary('unsupported-highway.mid', 'Unsupported drums'),
  );
  await expect(page.locator('#highway-error')).toContainText('other_percussion');
  await expect(page.locator('#highway-error')).toBeVisible();
  await expect(page.locator('#highway svg')).toHaveCount(0);
  await page.evaluate(() =>
    (window as any).rudiment.loadBundledFromLibrary(
      'public/exercises/rudiments/pas16_single_paradiddle.mid',
      'Single Paradiddle',
      'pas16_single_paradiddle',
    ),
  );
  await expect(page.locator('#highway-error')).toBeHidden();
  await expect(page.locator('#highway svg')).toBeVisible();
});

test('an unsupported strike appears in OTHER, not a supported lane', async ({ page }) => {
  await page.goto('/');
  await selectDisplayMode(page, 'Highway');
  await page.evaluate(() =>
    (window as any).rudiment.presentationJudgements([
      {
        expected_id: null,
        event_id: 'clap-hit',
        actual_beat: 0.5,
        iteration: 0,
        instrument: 'other_percussion',
        judgement: 'wrong_instrument',
      },
    ]),
  );
  await expect(page.locator('.highway-lane[data-lane="other"]')).toBeVisible();
  const marker = page.locator('.highway-unmatched-hit[data-event-id="clap-hit"]');
  await expect(marker).toBeVisible();
  const other = await page.locator('.highway-lane[data-lane="other"]').boundingBox();
  const kick = await page.locator('.highway-lane[data-lane="kick"]').boundingBox();
  const hit = await marker.boundingBox();
  expect(hit!.y + hit!.height / 2).toBeGreaterThan(other!.y);
  expect(hit!.y + hit!.height / 2).toBeLessThan(other!.y + other!.height);
  expect(hit!.y).toBeGreaterThan(kick!.y + kick!.height);
  await page.evaluate(() => (window as any).rudiment.presentationJudgements([]));
  await expect(page.locator('.highway-lane[data-lane="other"]')).toHaveCount(0);
});

test('a late earlier MIDI download cannot replace the most recently selected exercise', async ({ page }) => {
  const track = [0, 0x99, 36, 100, 0, 0xff, 0x2f, 0];
  const midi = Buffer.from([
    0x4d,
    0x54,
    0x68,
    0x64,
    0,
    0,
    0,
    6,
    0,
    0,
    0,
    1,
    1,
    0xe0,
    0x4d,
    0x54,
    0x72,
    0x6b,
    0,
    0,
    0,
    track.length,
    ...track,
  ]);
  let release!: () => void;
  const blocked = new Promise<void>((resolve) => {
    release = resolve;
  });
  await page.route('**/slow-exercise.mid', async (route) => {
    await blocked;
    await route.fulfill({ status: 200, body: midi, contentType: 'audio/midi' });
  });
  await page.goto('/');
  const request = page.waitForRequest('**/slow-exercise.mid');
  await page.evaluate(() => {
    (window as any).__slowMidiLoad = (window as any).rudiment.loadBundledFromLibrary(
      'slow-exercise.mid',
      'Older exercise',
    );
  });
  await request;
  await page.evaluate(() =>
    (window as any).rudiment.loadBundledFromLibrary(
      'public/exercises/rudiments/pas16_single_paradiddle.mid',
      'Newer exercise',
    ),
  );
  await expect(page.locator('.exercise-heading strong')).toHaveText('Newer exercise');
  release();
  await page.evaluate(() => (window as any).__slowMidiLoad);
  await expect(page.locator('.exercise-heading strong')).toHaveText('Newer exercise');
});

test('Highway renders simultaneous kit notes in kick, snare and hi-hat lanes', async ({ page }) => {
  const track = [
    0, 0x99, 36, 100, 0, 0x99, 38, 100, 0, 0x99, 42, 100, 0, 0x99, 50, 100, 0, 0x99, 43, 100, 0, 0x99, 49, 100, 0, 0x99,
    51, 100, 0x81, 0x70, 0x99, 46, 100, 0, 0xff, 0x2f, 0,
  ];
  const midi = Buffer.from([
    0x4d,
    0x54,
    0x68,
    0x64,
    0,
    0,
    0,
    6,
    0,
    0,
    0,
    1,
    1,
    0xe0,
    0x4d,
    0x54,
    0x72,
    0x6b,
    0,
    0,
    0,
    track.length,
    ...track,
  ]);
  await page.route('**/kit-highway.mid', (route) =>
    route.fulfill({ status: 200, body: midi, contentType: 'audio/midi' }),
  );
  await page.goto('/');
  await selectDisplayMode(page, 'Highway');
  await page.evaluate(() => (window as any).rudiment.loadBundledFromLibrary('kit-highway.mid', 'Kit Highway'));
  await expect(page.locator('#highway-error')).toBeHidden();
  await expect(page.locator('.highway-note[data-instrument="kick"]')).toHaveCount(1);
  await expect(page.locator('.highway-note[data-instrument="snare"]')).toHaveCount(1);
  await expect(page.locator('.highway-note[data-instrument="closed_hat"][data-lane="hi_hat"]')).toHaveCount(1);
  await expect(page.locator('.highway-note[data-instrument="open_hat"][data-articulation="open"]')).toHaveCount(1);
  await expect(page.locator('.highway-note[data-instrument="tom1"][data-lane="tom1"]')).toHaveCount(1);
  await expect(page.locator('.highway-note[data-instrument="tom3"][data-lane="tom3"]')).toHaveCount(1);
  await expect(page.locator('.highway-note[data-instrument="crash"][data-lane="crash"]')).toHaveCount(1);
  await expect(page.locator('.highway-note[data-instrument="ride"][data-lane="ride"]')).toHaveCount(1);
  // Left-hand lane labels appear once per lane in the pitch-ladder order.
  await expect(page.locator('.highway-lane-name')).toHaveText([
    'KICK',
    'TOM 3',
    'SNARE',
    'TOM 2',
    'TOM 1',
    'HI-HAT',
    'RIDE',
    'CRASH',
  ]);
  const laneY = await page.locator('.highway-note').evaluateAll((notes) =>
    Object.fromEntries(
      notes.map((note) => {
        const transform = note.getAttribute('transform') ?? '';
        return [note.getAttribute('data-instrument'), Number(transform.match(/ ([\d.]+)\)$/)?.[1])];
      }),
    ),
  );
  expect(laneY.kick).not.toBe(laneY.snare);
  expect(laneY.snare).not.toBe(laneY.closed_hat);
  // Every lane hosts at most one note except the shared hi-hat lane, so the
  // eight notes occupy exactly seven distinct vertical centres.
  expect(new Set(Object.values(laneY)).size).toBe(7);
});

test('Highway shares the notation timing legend behaviour across widths', async ({ page }) => {
  await page.setViewportSize({ width: 375, height: 812 });
  await page.goto('/');
  await selectDisplayMode(page, 'Highway');
  // The display toggle lives in the score header, grouped with the workspace
  // action buttons (#100); its touch target still meets the 44 px minimum at
  // narrow widths.
  const toggle = (await page.locator('#view-toggle').boundingBox())!;
  expect(toggle.height).toBeGreaterThanOrEqual(44);
  // The icon-only toggle must fit without growing the score header.
  const headerBefore = (await page.locator('.score-meta').boundingBox())!.height;
  await selectDisplayMode(page, 'Notation');
  expect((await page.locator('.score-meta').boundingBox())!.height).toBe(headerBefore);
  // Both views hide the legend at narrow widths rather than shrinking it into
  // an unreadable strip.
  await expect(page.getByLabel('Timing feedback key')).toBeHidden();
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(375);

  await page.setViewportSize({ width: 1024, height: 812 });
  await expect(page.getByLabel('Timing feedback key')).toBeVisible();
  await expect(page.getByLabel('Timing feedback key')).toBeInViewport();
});

test('Highway repositions stable note IDs when a noncontiguous selection changes', async ({ page }) => {
  await page.goto('/');
  // Keep the later selected bar in the visible range while testing mapping.
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '0');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await selectDisplayMode(page, 'Highway');
  await page.getByLabel('Select bars').click();
  await page.getByLabel('Bar 1', { exact: true }).check();
  await page.getByLabel('Bar 3', { exact: true }).check();
  const note = page.locator('.highway-note[data-note-id="p-2-0"][data-iteration="0"]');
  await expect(note).toHaveAttribute('data-position', '4');
  await page.getByLabel('Bar 1', { exact: true }).uncheck();
  await expect(note).toHaveAttribute('data-position', '8');
  await page.getByLabel('Close bar selection').click();
});

test('grace strokes remain distinct without changing their onset positions', async ({ page }, testInfo) => {
  await page.goto('/');
  await page.evaluate(() =>
    (window as any).rudiment.loadBundledFromLibrary('public/exercises/rudiments/pas20_flam.mid', 'Flam'),
  );
  await expect(page.locator('.exercise-heading strong')).toHaveText('Flam');
  await selectDisplayMode(page, 'Highway');
  await expect(page.locator('.highway-note[data-grace="true"]').first()).toBeVisible();
  const pairs = await page.evaluate(() => {
    const notes = [...document.querySelectorAll('.highway-note')];
    return notes.flatMap((note, index) => {
      const next = notes[index + 1];
      if (note.getAttribute('data-grace') !== 'true' || !next || next.getAttribute('data-grace') !== 'false') return [];
      const gap = Number(next.getAttribute('data-position')) - Number(note.getAttribute('data-position'));
      if (gap <= 0 || gap >= 0.15) return [];
      const grace = note.querySelector('rect')!.getBoundingClientRect();
      const principal = next.querySelector('rect')!.getBoundingClientRect();
      return [{ gap, xGap: principal.x - grace.x, verticalGap: principal.top - grace.bottom }];
    });
  });
  expect(pairs.length).toBeGreaterThan(0);
  for (const pair of pairs) {
    expect(pair.xGap).toBeGreaterThan(0);
    expect(pair.verticalGap).toBeGreaterThanOrEqual(0);
  }
  const graceNote = page.locator('.highway-note[data-grace="true"]').first();
  const graceId = await graceNote.getAttribute('data-note-id');
  await page.evaluate(
    (id) => (window as any).rudiment.presentationJudgements([{ expected_id: id, iteration: 0, judgement: 'good' }]),
    graceId,
  );
  await expect(graceNote).toHaveAttribute('data-judgement', 'good');
  await expect(graceNote.locator('.highway-judgement')).toHaveCount(0);
  await expect(graceNote.locator('rect')).toHaveCSS('fill', 'rgb(115, 217, 147)');
  await page.screenshot({ path: testInfo.outputPath('highway-flams.png') });
  await page.evaluate(() =>
    (window as any).rudiment.loadBundledFromLibrary('public/exercises/rudiments/pas31_drag.mid', 'Drag'),
  );
  await expect(page.locator('.exercise-heading strong')).toHaveText('Drag');
  await expect(page.locator('.highway-note[data-grace-row="2"]').first()).toBeVisible();
  const drag = await page.evaluate(() => {
    const notes = [...document.querySelectorAll('.highway-note[data-grace="true"]')];
    return notes.flatMap((note, index) => {
      const next = notes[index + 1];
      if (!next || Number(next.getAttribute('data-position')) - Number(note.getAttribute('data-position')) >= 0.15)
        return [];
      const first = note.querySelector('rect')!.getBoundingClientRect();
      const second = next.querySelector('rect')!.getBoundingClientRect();
      return [{ xGap: second.x - first.x, verticalGap: first.top - second.bottom }];
    });
  });
  expect(drag.length).toBeGreaterThan(0);
  for (const pair of drag) {
    expect(pair.xGap).toBeGreaterThan(0);
    expect(pair.verticalGap).toBeGreaterThanOrEqual(0);
  }
});

test('real transport, noncontiguous selection and Rust feedback reach a mounted renderer', async ({ page }) => {
  await page.goto('/');
  await expect(page.locator('#notation svg')).toBeVisible();
  await page.evaluate(() => {
    const app = (window as any).rudiment;
    const state = { updates: 0, disposed: 0, initialized: 0, model: null as any, handle: null as any };
    state.handle = app.mountPresentationRenderer({
      initialize() {
        state.initialized++;
      },
      update(model: unknown) {
        state.model = model;
        state.updates++;
      },
      resize() {},
      dispose() {
        state.disposed++;
      },
    });
    (window as any).__presentation = state;
  });
  await expect.poll(() => page.evaluate(() => (window as any).__presentation.model?.notes.length)).toBeGreaterThan(0);
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '0');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await page.locator('#visual-metronome').click();
  // Leave enough wall-clock time between the loop boundary and its first note
  // for a contended CI renderer to observe the new iteration before striking.
  const tempo = page.locator('#metronome-popover').getByLabel('Tempo in BPM');
  await tempo.fill('60');
  await tempo.press('Enter');
  await page.getByLabel('Close metronome settings').click();
  await page.getByLabel('Select bars').click();
  await page.getByLabel('Bar 1', { exact: true }).check();
  await page.getByLabel('Bar 3', { exact: true }).check();
  await page.getByLabel('Close bar selection').click();
  await selectLoops(page, '2');
  await expect.poll(() => page.evaluate(() => (window as any).__presentation.model.timeline.bars)).toEqual([0, 2]);
  await expect.poll(() => page.evaluate(() => (window as any).__presentation.model.playback.tempoBpm)).toBe(60);
  const mapped = await page.evaluate(() =>
    (window as any).__presentation.model.notes.find((note: any) => note.id === 'p-2-0'),
  );
  expect(mapped.beat).toBe(8);
  expect(mapped.position).toBe(4);
  await page.getByRole('button', { name: /Start practice/ }).click();
  await expect.poll(() => page.evaluate(() => (window as any).__presentation.model.playback.phase)).toBe('running');
  const hit = await page.evaluate(async () => {
    const app = (window as any).rudiment,
      state = (window as any).__presentation;
    const next = () => new Promise<void>((resolve) => requestAnimationFrame(() => resolve()));
    while (app.audioDiagnostics().currentBeat < 0.96) await next();
    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'j', bubbles: true }));
    for (let frame = 0; frame < 20; frame++) {
      await next();
      const note = state.model.notes.find((item: any) => item.id === 'p-0-2' && item.iteration === 0);
      const notation = document.querySelector('.score-note[data-beat="1"]')?.getAttribute('data-judgement');
      if (note?.judgement && notation) return { note, notation };
    }
    return null;
  });
  expect(hit).not.toBeNull();
  if (!hit) throw new Error('No matching live feedback');
  expect(hit.note.judgement).toMatch(/perfect|good|early|late/);
  expect(hit.note.judgement).toBe(hit.notation);
  await expect
    .poll(() => page.evaluate(() => (window as any).__presentation.model.timeline.iteration), { timeout: 10_000 })
    .toBe(1);
  // The first note in the new loop may already be a legitimate live miss;
  // feedback from iteration zero must not colour the still-future target.
  expect(
    await page.evaluate(
      () =>
        (window as any).__presentation.model.notes.find((note: any) => note.id === 'p-0-2' && note.iteration === 1)
          ?.judgement,
    ),
  ).toBeNull();
  const repeatedHit = await page.evaluate(async () => {
    const app = (window as any).rudiment,
      state = (window as any).__presentation;
    const next = () => new Promise<void>((resolve) => requestAnimationFrame(() => resolve()));
    while (app.audioDiagnostics().currentBeat < 8.96) await next();
    if (app.audioDiagnostics().currentBeat > 9.15) throw new Error('Missed repeated hit window');
    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'j', bubbles: true }));
    for (let frame = 0; frame < 20; frame++) {
      await next();
      const note = state.model.notes.find((item: any) => item.id === 'p-0-2' && item.iteration === 1);
      const notation = document.querySelector('.score-note[data-beat="1"]')?.getAttribute('data-judgement');
      if (note?.judgement && notation) return { note, notation };
    }
    return null;
  });
  expect(repeatedHit).not.toBeNull();
  if (!repeatedHit) throw new Error('No matching repeated-loop feedback');
  expect(repeatedHit.note.judgement).toMatch(/perfect|good|early|late/);
  expect(repeatedHit.note.judgement).toBe(repeatedHit.notation);
  await page.getByRole('button', { name: /Pause/ }).click();
  await expect.poll(() => page.evaluate(() => (window as any).__presentation.model.playback.phase)).toBe('paused');
  const paused = await page.evaluate(() => (window as any).__presentation.model.position);
  await page.waitForTimeout(150);
  expect(await page.evaluate(() => (window as any).__presentation.model.position)).toBe(paused);
  await page.getByRole('button', { name: /Resume/ }).click();
  await expect.poll(() => page.evaluate(() => (window as any).__presentation.model.position)).toBeGreaterThan(paused);
  await page.evaluate(() => (window as any).__presentation.handle.dispose());
  const updates = await page.evaluate(() => (window as any).__presentation.updates);
  await page.waitForTimeout(150);
  expect(await page.evaluate(() => (window as any).__presentation.updates)).toBe(updates);
  expect(await page.evaluate(() => (window as any).__presentation.disposed)).toBe(1);
  expect(await page.evaluate(() => (window as any).rudiment.audioDiagnostics().activeRun)).toBe(true);
});

test('a late-mounted or failing renderer does not own the transport', async ({ page }) => {
  await page.goto('/');
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '0');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await page.getByRole('button', { name: /Start practice/ }).click();
  await expect
    .poll(() => page.evaluate(() => (window as any).rudiment.audioDiagnostics().currentBeat))
    .toBeGreaterThan(0.1);
  const result = await page.evaluate(() => {
    const app = (window as any).rudiment;
    const state = { model: null as any, failed: false, disposed: 0, viewport: null as any };
    (window as any).__latePresentation = state;
    const handle = app.mountPresentationRenderer({
      initialize() {},
      update(model: unknown) {
        if (state.failed) throw new Error('test renderer failure');
        state.model = model;
      },
      resize(viewport: unknown) {
        state.viewport = viewport;
      },
      dispose() {
        state.disposed++;
      },
    });
    handle.resize({ width: 800, height: 300 });
    const beat = app.audioDiagnostics().currentBeat;
    const position = state.model.position;
    let duplicateRejected = false;
    try {
      app.mountPresentationRenderer({});
    } catch {
      duplicateRejected = true;
    }
    state.failed = true;
    return { beat, position, duplicateRejected };
  });
  expect(Math.abs(result.position - result.beat)).toBeLessThan(0.1);
  expect(result.duplicateRejected).toBe(true);
  await expect.poll(() => page.evaluate(() => (window as any).__latePresentation.disposed)).toBe(1);
  expect(await page.evaluate(() => (window as any).__latePresentation.viewport)).toEqual({ width: 800, height: 300 });
  expect(await page.evaluate(() => (window as any).rudiment.presentationActive())).toBe(false);
  await expect
    .poll(() => page.evaluate(() => (window as any).rudiment.audioDiagnostics().currentBeat))
    .toBeGreaterThan(result.beat);
  expect(await page.evaluate(() => (window as any).rudiment.audioDiagnostics().activeRun)).toBe(true);
});

test('paused selection seeks through the normal app flow and restart resets the presentation', async ({ page }) => {
  await page.goto('/');
  await expect(page.locator('#notation svg')).toBeVisible();
  await page.evaluate(() => {
    const state = { model: null as any };
    (window as any).__presentation = state;
    (window as any).rudiment.mountPresentationRenderer({
      initialize() {},
      update(model: unknown) {
        state.model = model;
      },
      resize() {},
      dispose() {},
    });
  });
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '0');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await page.getByRole('button', { name: /Start practice/ }).click();
  await expect.poll(() => page.evaluate(() => (window as any).__presentation.model.position)).toBeGreaterThan(0.1);
  await page.getByRole('button', { name: /Pause/ }).click();
  await page.getByLabel('Select bars').click();
  await page.getByLabel('Bar 3', { exact: true }).check();
  await page.getByLabel('Close bar selection').click();
  await page.getByRole('button', { name: 'Start selected bars' }).click();
  await expect.poll(() => page.evaluate(() => (window as any).__presentation.model.position)).toBeGreaterThanOrEqual(8);
  await expect.poll(() => page.evaluate(() => (window as any).__presentation.model.timeline.bars)).toEqual([2]);
  await page.getByRole('button', { name: /Restart/ }).click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await page.getByRole('button', { name: /Pause/ }).click();
  await expect.poll(() => page.evaluate(() => (window as any).__presentation.model.playback.phase)).toBe('paused');
  expect(await page.evaluate(() => (window as any).__presentation.model.position)).toBeGreaterThanOrEqual(8);
  // The restart clears the old run's judgements. By the time the test pauses,
  // the new run may legitimately have missed its first note; notes still
  // ahead of the paused playhead must remain unjudged.
  const future = await page.evaluate(() => {
    const model = (window as any).__presentation.model;
    return model.notes.filter((note: any) => note.position > model.position + 0.5).map((note: any) => note.judgement);
  });
  expect(future.length).toBeGreaterThan(0);
  expect(future.every((judgement: unknown) => !judgement)).toBe(true);
});

// The stylesheet extraction (#608) keeps one loaded file per UI region while
// preserving the cascade. Characterise the computed presentation of the open
// library and pathway dialogs at desktop and compact widths, plus the coach
// cue's pointer behaviour and reduced-motion transition, so moving rules
// between files cannot silently change the rendered result.
test('separated stylesheets keep dialog, cue and reduced-motion presentation', async ({ page }) => {
  await page.goto('/');
  // Every region is represented in the loaded stylesheets. Before the split
  // all anchors come from the single stylesheet; afterwards each comes from
  // its own <link>, so a missing or reordered file fails here.
  const selectors = await page.evaluate(() => {
    const collect = (rules: CSSRuleList): string[] =>
      [...rules].flatMap((rule) => {
        if (rule instanceof CSSStyleRule) return [rule.selectorText];
        if ('cssRules' in rule) return collect((rule as CSSGroupingRule).cssRules);
        return [];
      });
    return [...document.styleSheets]
      .flatMap((sheet) => {
        try {
          return collect(sheet.cssRules);
        } catch {
          return [];
        }
      })
      .join('\n');
  });
  for (const anchor of [
    '.library-topbar-trigger',
    '.learning-paths-modal',
    '.modal-shell',
    '.delete-confirm-backdrop',
    '.coach-cue',
    '.drawer-scroll a.wide-button',
  ]) {
    expect(selectors, `${anchor} stays loaded`).toContain(anchor);
  }

  const readDialogs = async () => {
    await page.locator('#midi-library-trigger').click();
    const libraryDialog = page.getByRole('dialog', { name: 'Exercise library' });
    await expect(libraryDialog).toBeVisible();
    const library = await page.locator('.library-modal').evaluate((element) => {
      const modal = getComputedStyle(element);
      return {
        width: modal.width,
        height: modal.height,
        display: modal.display,
        direction: modal.flexDirection,
        overflow: modal.overflow,
        filterDisplay: getComputedStyle(document.querySelector('.library-filter-bar')!).display,
      };
    });
    await page.locator('#midi-library-close').click();
    await expect(libraryDialog).toBeHidden();

    await page.locator('#learning-paths-trigger').click();
    const pathsDialog = page.getByRole('dialog', { name: 'Learning paths' });
    await expect(pathsDialog).toBeVisible();
    const pathways = await page.locator('.learning-paths-modal').evaluate((element) => {
      const modal = getComputedStyle(element);
      return {
        width: modal.width,
        display: modal.display,
        direction: modal.flexDirection,
        overviewDisplay: getComputedStyle(document.querySelector('.learning-path-overview')!).display,
      };
    });
    await page.locator('#learning-paths-close').click();
    await expect(pathsDialog).toBeHidden();
    return { library, pathways };
  };

  expect(await readDialogs()).toEqual({
    library: {
      width: '680px',
      height: '650px',
      display: 'flex',
      direction: 'column',
      overflow: 'hidden',
      filterDisplay: 'flex',
    },
    pathways: { width: '680px', display: 'flex', direction: 'column', overviewDisplay: 'flex' },
  });
  const readCue = () =>
    page.evaluate(() => {
      const cue = document.createElement('div');
      cue.className = 'coach-cue';
      const label = document.createElement('span');
      label.className = 'coach-cue-label';
      cue.append(label);
      document.body.append(cue);
      const labelStyle = getComputedStyle(label);
      const value = {
        pointerEvents: getComputedStyle(cue).pointerEvents,
        transitionProperty: labelStyle.transitionProperty,
        transitionDuration: labelStyle.transitionDuration,
      };
      cue.remove();
      return value;
    });
  // Desktop first, then the compact width already used above: the cue keeps
  // its non-interactive presentation and motion at both sizes.
  expect(await readCue()).toEqual({
    pointerEvents: 'none',
    transitionProperty: 'opacity',
    transitionDuration: '0.18s',
  });
  await page.setViewportSize({ width: 375, height: 812 });
  expect(await readDialogs()).toEqual({
    library: {
      width: '335px',
      height: '700px',
      display: 'flex',
      direction: 'column',
      overflow: 'hidden',
      filterDisplay: 'flex',
    },
    pathways: { width: '335px', display: 'flex', direction: 'column', overviewDisplay: 'flex' },
  });
  expect(await readCue()).toEqual({
    pointerEvents: 'none',
    transitionProperty: 'opacity',
    transitionDuration: '0.18s',
  });
  await page.emulateMedia({ reducedMotion: 'reduce' });
  const reduced = await readCue();
  expect(reduced.pointerEvents).toBe('none');
  expect(reduced.transitionProperty).toBe('none');
  expect(parseFloat(reduced.transitionDuration)).toBeLessThanOrEqual(0.001);
});

test('simulated Web MIDI still reaches the shared scorer and notation while a renderer is mounted', async ({
  page,
}) => {
  await page.addInitScript(() => {
    const input = {
      id: 'presentation-kit',
      name: 'Presentation Kit',
      manufacturer: 'Rudiment',
      type: 'input',
      state: 'connected',
      connection: 'open',
      onmidimessage: null as null | ((event: unknown) => void),
      onstatechange: null,
      open: async () => input,
      close: async () => input,
      addEventListener: () => {},
      removeEventListener: () => {},
      dispatch: (data: number[]) => input.onmidimessage?.({ data: new Uint8Array(data), timeStamp: performance.now() }),
    };
    const access = {
      inputs: new Map([[input.id, input]]),
      outputs: new Map(),
      sysexEnabled: false,
      onstatechange: null,
      addEventListener: () => {},
      removeEventListener: () => {},
    };
    Object.defineProperty(navigator, 'requestMIDIAccess', { configurable: true, value: async () => access });
    Object.defineProperty(navigator, 'permissions', {
      configurable: true,
      value: { query: async () => ({ state: 'granted', onchange: null }) },
    });
    (window as any).__presentationInput = input;
  });
  await page.goto('/');
  await expect(page.locator('#notation svg')).toBeVisible();
  await page.evaluate(() => {
    const state = { model: null as any };
    (window as any).__presentation = state;
    (window as any).rudiment.mountPresentationRenderer({
      initialize() {},
      update(model: unknown) {
        state.model = model;
      },
      resize() {},
      dispose() {},
    });
  });
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '0');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await expect
    .poll(() => page.evaluate(() => typeof (window as any).__presentationInput.onmidimessage))
    .toBe('function');
  await page.getByRole('button', { name: /Start practice/ }).click();
  const result = await page.evaluate(async () => {
    const app = (window as any).rudiment,
      state = (window as any).__presentation;
    const next = () => new Promise<void>((resolve) => requestAnimationFrame(() => resolve()));
    while (app.audioDiagnostics().currentBeat < 0.96) await next();
    (window as any).__presentationInput.dispatch([0x99, 38, 100]);
    for (let frame = 0; frame < 20; frame++) {
      await next();
      const note = state.model.notes.find((item: any) => item.id === 'p-0-2' && item.iteration === 0);
      const notation = document.querySelector('.score-note[data-beat="1"]')?.getAttribute('data-judgement');
      if (note?.judgement && notation) return { judgement: note.judgement, notation };
    }
    return null;
  });
  expect(result).not.toBeNull();
  if (!result) throw new Error('No matching Web MIDI feedback');
  expect(result.judgement).toMatch(/perfect|good|early|late/);
  expect(result.judgement).toBe(result.notation);
});
