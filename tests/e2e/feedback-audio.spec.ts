// Split from rudiment.spec.ts by feature area (issue 461).
import { fixedExerciseTest as test, expect, setCountIn, waitForWorkspaceBootRender } from './fixtures';
import { setTempo } from './rudiment-helpers';

test('notehead feedback and unmatched strike markers stay at their own timestamps', async ({ page }) => {
  await page.goto('/');
  await waitForWorkspaceBootRender(page);
  const hit = page.locator('.score-note[data-beat="1"]');
  const originalFill = await hit
    .locator(':scope > .vf-notehead > text')
    .first()
    .evaluate((element) => getComputedStyle(element).fill);
  const originalOpacity = await hit.evaluate((element) => getComputedStyle(element).opacity);
  await page.evaluate(() =>
    (window as unknown as { rudiment: { updateScore(beat: number, items: unknown[]): void } }).rudiment.updateScore(1, [
      { expected_beat: 1, actual_beat: 1.01, judgement: 'perfect', error_ms: 4, excellent: true, event_id: 'hit' },
      { expected_beat: null, actual_beat: 1.25, judgement: 'extra', error_ms: 0, excellent: false, event_id: 'extra' },
    ]),
  );
  await expect(hit).toHaveAttribute('data-judgement', 'perfect');
  await expect(hit).not.toHaveClass(/excellent-flash/);
  expect(
    await hit
      .locator(':scope > .vf-notehead > text')
      .first()
      .evaluate((element) => getComputedStyle(element).fill),
  ).toBe('rgb(13, 118, 83)');
  await expect(hit.locator(':scope > .vf-notehead').first()).toHaveAttribute('aria-label', 'perfect +4 milliseconds');
  const halo = hit.locator(':scope > .vf-notehead > .judgement-halo');
  await expect(halo).toHaveCount(1);
  expect(await halo.evaluate((element) => getComputedStyle(element).fill)).toBe('rgb(22, 132, 95)');
  await expect
    .poll(async () => Number(await halo.evaluate((element) => getComputedStyle(element).opacity)))
    .toBeGreaterThan(0.6);
  const haloSize = await halo.evaluate((element) => {
    const head = element.parentElement!.querySelector(':scope > text') as SVGGraphicsElement,
      bounds = head.getBBox();
    return { radius: Number(element.getAttribute('r')), headWidth: bounds.width };
  });
  expect(haloSize.radius).toBeCloseTo(haloSize.headWidth * 0.84, 5);
  expect(await halo.evaluate((element) => getComputedStyle(element).filter)).not.toContain('drop-shadow');
  expect(
    await halo.evaluate(
      (element) =>
        element.compareDocumentPosition(element.parentElement!.querySelector(':scope > text')!) &
        Node.DOCUMENT_POSITION_FOLLOWING,
    ),
  ).toBeTruthy();
  const marker = page.locator('.unmatched-hit-marker');
  await expect(marker).toHaveCount(1);
  await expect(marker).toHaveAttribute('data-beat', '1.25');
  const markerX = Number(await marker.getAttribute('cx')),
    expectedX = await hit.evaluate((element) => {
      const box = (element as SVGGElement).getBBox();
      return box.x + box.width / 2;
    });
  expect(markerX).not.toBeCloseTo(expectedX, 1);
  const unmatchedY = await marker.evaluate((element) => {
    const notes = [...document.querySelectorAll<SVGGElement>('.score-note')];
    const nearest = notes.reduce(
      (best, note) =>
        Math.abs(Number(note.dataset.beat) - 1.25) < Math.abs(Number(best.dataset.beat) - 1.25) ? note : best,
      notes[0],
    );
    const head = nearest.querySelector('.vf-notehead > text')!,
      markerRect = element.getBoundingClientRect(),
      headRect = head.getBoundingClientRect();
    return { marker: markerRect.y + markerRect.height / 2, head: headRect.y + headRect.height / 2 };
  });
  expect(unmatchedY.marker).toBeCloseTo(unmatchedY.head, 0);
  await page.evaluate(() =>
    (window as unknown as { rudiment: { updateScore(beat: number, items: unknown[]): void } }).rudiment.updateScore(
      1.5,
      [{ expected_beat: 1, actual_beat: null, judgement: 'missed', error_ms: 0, excellent: false, event_id: null }],
    ),
  );
  await expect(hit).toHaveAttribute('data-judgement', 'missed');
  await expect(hit.locator('.judgement-halo')).toHaveCount(0);
  await expect(hit.locator('.missed-note-marker')).toHaveCount(0);
  await expect(hit.locator(':scope > .vf-notehead > circle')).toHaveCount(0);
  expect(
    await hit
      .locator(':scope > .vf-notehead > text')
      .first()
      .evaluate((element) => getComputedStyle(element).fill),
  ).toBe(originalFill);

  await page.getByRole('button', { name: /Start practice/ }).click();
  await page.keyboard.press('r');
  await expect(page.getByRole('button', { name: /Start practice/ })).toBeVisible();
  await expect(page.locator('.feedback-strip')).toHaveCount(0);
  expect(await hit.evaluate((element) => getComputedStyle(element).opacity)).toBe(originalOpacity);
  await expect(marker).toHaveCount(0);
});

test('adding live feedback preserves existing notehead feedback nodes', async ({ page }) => {
  await page.goto('/');
  // The feedback sequence below runs against the boot exercise's noteheads;
  // a boot render landing mid-sequence would replace the nodes it compares
  // (issue #834).
  await waitForWorkspaceBootRender(page);
  const preserved = await page.evaluate(async () => {
    const app = (window as unknown as { rudiment: { updateScore(beat: number, items: unknown[]): void } }).rudiment;
    // Coalesced feedback paints as a macrotask after the fence frame's
    // rendering steps, so a following animation frame observes the painted
    // DOM deterministically.
    const haloPainted = () => document.querySelectorAll('.judgement-halo').length;
    const until = (condition: () => boolean) =>
      new Promise<void>((resolve) => {
        const step = () => {
          if (condition()) resolve();
          else requestAnimationFrame(step);
        };
        requestAnimationFrame(step);
      });
    const first = {
      expected_beat: 0,
      actual_beat: 0,
      judgement: 'good',
      error_ms: 20,
      excellent: false,
      event_id: 'first',
    };
    const second = {
      expected_beat: 0.5,
      actual_beat: 0.5,
      judgement: 'perfect',
      error_ms: 2,
      excellent: true,
      event_id: 'second',
    };
    app.updateScore(0.25, [first]);
    await until(() => haloPainted() >= 1);
    const original = document.querySelector('.score-note[data-beat="0"] .judgement-halo');
    app.updateScore(0.75, [first, second]);
    await until(() => haloPainted() >= 2);
    return Boolean(original) && original === document.querySelector('.score-note[data-beat="0"] .judgement-halo');
  });
  expect(preserved).toBe(true);
  await expect(page.locator('.judgement-halo')).toHaveCount(2);
});

test('confirmed judgements reuse visually unchanged notation feedback', async ({ page }) => {
  await page.addInitScript(() => {
    (window as any).__RUDIMENT_PERF__ = true;
  });
  await page.goto('/');
  // The halo-reuse comparison below asserts node identity; a boot render
  // landing between its snapshots would replace the node and fail the
  // comparison for reasons unrelated to feedback reuse (issue #834).
  await waitForWorkspaceBootRender(page);
  const result = await page.evaluate(async () => {
    type Judgement = {
      expected_id?: string | null;
      expected_beat: number | null;
      actual_beat: number | null;
      instrument?: string;
      judgement: string;
      error_ms: number;
      excellent: boolean;
      note_score?: number;
      event_id: string | null;
      confirmed?: boolean;
    };
    const app = (
      window as unknown as {
        rudiment: {
          updateScore(beat: number, items: Judgement[]): void;
          resetPerformanceDiagnostics(): void;
          performanceDiagnostics(): Record<string, number[]>;
        };
      }
    ).rudiment;
    const note = () => document.querySelector<SVGGElement>('.score-note[data-beat="1"]')!;
    const head = () => note().querySelector<SVGGElement>('.vf-notehead')!;
    const halo = () => note().querySelector<SVGCircleElement>('.judgement-halo');
    const until = (condition: () => boolean) =>
      new Promise<void>((resolve) => {
        const step = () => {
          if (condition()) resolve();
          else requestAnimationFrame(step);
        };
        requestAnimationFrame(step);
      });
    // Feedback paints as a macrotask after the fence frame's rendering steps.
    const settle = () => new Promise<void>((resolve) => requestAnimationFrame(() => setTimeout(resolve, 0)));
    const provisional: Judgement = {
      expected_id: 'issue-39-note',
      expected_beat: 1,
      actual_beat: 1.01,
      instrument: 'snare',
      judgement: 'perfect',
      error_ms: 4,
      excellent: true,
      note_score: 100,
      event_id: 'issue-39-event',
      confirmed: false,
    };
    app.updateScore(1, [provisional]);
    await until(() => Boolean(halo()));
    app.resetPerformanceDiagnostics();
    const originalHalo = halo();
    const records: MutationRecord[] = [];
    const observer = new MutationObserver((list) => records.push(...list));
    observer.observe(note(), { subtree: true, childList: true, attributes: true });
    // Confirmation changes identity and final score but not the halo, colour
    // or text alternative, so the projection must not touch the DOM.
    app.updateScore(1.1, [{ ...provisional, confirmed: true }]);
    await settle();
    const confirmation = {
      records: records.length,
      haloReused: halo() === originalHalo,
      label: head().getAttribute('aria-label'),
    };
    const confirmationDiagnostics = app.performanceDiagnostics();
    // A repeated confirmation is also visually identical.
    records.length = 0;
    app.updateScore(1.2, [{ ...provisional, confirmed: true }]);
    await settle();
    const repeated = { records: records.length, haloReused: halo() === originalHalo };
    // A real timing correction rewrites the text alternative in place.
    records.length = 0;
    app.updateScore(1.3, [{ ...provisional, confirmed: true, error_ms: 30 }]);
    await settle();
    const correction = {
      records: records.length,
      haloReused: halo() === originalHalo,
      label: head().getAttribute('aria-label'),
    };
    const correctionDiagnostics = app.performanceDiagnostics();
    // A different timing classification updates colour and text on the same
    // halo node rather than replacing it.
    records.length = 0;
    app.updateScore(1.35, [{ ...provisional, confirmed: true, judgement: 'early', error_ms: -60, excellent: false }]);
    await settle();
    const reclassified = {
      records: records.length,
      haloReused: halo() === originalHalo,
      judgement: head().getAttribute('data-judgement'),
      label: head().getAttribute('aria-label'),
    };
    observer.disconnect();
    app.updateScore(1.4, [
      {
        ...provisional,
        actual_beat: null,
        judgement: 'missed',
        error_ms: 0,
        excellent: false,
        event_id: null,
        confirmed: true,
      },
    ]);
    await until(() => !halo());
    const missed = {
      halo: Boolean(halo()),
      judgement: note().getAttribute('data-judgement'),
      headJudgement: head().getAttribute('data-judgement'),
      role: head().getAttribute('role'),
      label: head().getAttribute('aria-label'),
    };
    return { confirmation, repeated, correction, reclassified, missed, confirmationDiagnostics, correctionDiagnostics };
  });
  expect(result.confirmation).toEqual({ records: 0, haloReused: true, label: 'perfect +4 milliseconds' });
  expect(result.repeated).toEqual({ records: 0, haloReused: true });
  expect(result.correction.haloReused).toBe(true);
  expect(result.correction.label).toBe('perfect +30 milliseconds');
  expect(result.correction.records).toBeGreaterThan(0);
  expect(result.reclassified.haloReused).toBe(true);
  expect(result.reclassified.judgement).toBe('early');
  expect(result.reclassified.label).toBe('early -60 milliseconds');
  expect(result.missed).toEqual({
    halo: false,
    judgement: 'missed',
    headJudgement: 'missed',
    role: 'img',
    label: 'missed',
  });
  expect(result.confirmationDiagnostics.feedback_visible_mutations).toEqual([0]);
  expect(result.confirmationDiagnostics.feedback_geometry_fallbacks).toEqual([0]);
  expect(result.confirmationDiagnostics.feedback_reused_judgements).toEqual([1]);
  expect(result.correctionDiagnostics.feedback_visible_mutations?.at(-1)).toBe(1);
  expect(result.correctionDiagnostics.feedback_geometry_fallbacks?.at(-1)).toBe(0);
  expect(result.correctionDiagnostics.feedback_reused_judgements?.at(-1)).toBe(0);
});

test('chord feedback keeps each notehead halo across confirmation, correction and resize', async ({ page }) => {
  await page.addInitScript(() => {
    (window as any).__RUDIMENT_PERF__ = true;
  });
  await page.goto('/');
  // The in-page waits below observe the exercise this test renders; a boot
  // render landing after it would erase the halos they wait for and stall
  // the evaluate until the test timeout (issue #834).
  await waitForWorkspaceBootRender(page);
  const result = await page.evaluate(async () => {
    type Judgement = {
      expected_beat: number;
      actual_beat: number | null;
      instrument: string;
      judgement: string;
      error_ms: number;
      excellent: boolean;
      note_score?: number;
      event_id: string | null;
      confirmed?: boolean;
    };
    const app = (
      window as unknown as {
        rudiment: { renderScore(exercise: unknown): void; updateScore(beat: number, items: Judgement[]): void };
      }
    ).rudiment;
    app.renderScore({
      title: 'Chord feedback',
      meter_numerator: 4,
      meter_denominator: 4,
      hits: [
        { beat: 0, notation_beat: 0, notation_duration_beats: 1, instrument: 'kick', note: 36, hand: 'R' },
        { beat: 0, notation_beat: 0, notation_duration_beats: 1, instrument: 'snare', note: 38, hand: 'L' },
        { beat: 0, notation_beat: 0, notation_duration_beats: 1, instrument: 'closed_hat', note: 42, hand: 'R' },
      ],
    });
    const note = () => document.querySelector<SVGGElement>('.score-note[data-beat="0"]')!;
    const heads = () => [...note().querySelectorAll<SVGGElement>('.vf-notehead')];
    const halos = () => [...note().querySelectorAll<SVGCircleElement>('.judgement-halo')];
    const until = (condition: () => boolean) =>
      new Promise<void>((resolve) => {
        const step = () => {
          if (condition()) resolve();
          else requestAnimationFrame(step);
        };
        requestAnimationFrame(step);
      });
    const settle = () => new Promise<void>((resolve) => requestAnimationFrame(() => setTimeout(resolve, 0)));
    await until(() => heads().length === 3);
    const kick: Judgement = {
      expected_beat: 0,
      actual_beat: 0,
      instrument: 'kick',
      judgement: 'perfect',
      error_ms: 0,
      excellent: true,
      note_score: 100,
      event_id: 'chord-kick',
      confirmed: false,
    };
    const snare: Judgement = {
      expected_beat: 0,
      actual_beat: 0,
      instrument: 'snare',
      judgement: 'good',
      error_ms: 30,
      excellent: false,
      note_score: 90,
      event_id: 'chord-snare',
      confirmed: false,
    };
    const hat: Judgement = {
      expected_beat: 0,
      actual_beat: 0,
      instrument: 'closed_hat',
      judgement: 'early',
      error_ms: -60,
      excellent: false,
      note_score: 53.7,
      event_id: 'chord-hat',
      confirmed: false,
    };
    app.updateScore(0, [kick, snare, hat]);
    await until(() => halos().length === 3);
    const originals = halos();
    const originalLabels = heads()
      .map((head) => head.getAttribute('aria-label'))
      .sort();
    const records: MutationRecord[] = [];
    const observer = new MutationObserver((list) => records.push(...list));
    observer.observe(note(), { subtree: true, childList: true, attributes: true });
    app.updateScore(0.1, [
      { ...kick, confirmed: true },
      { ...snare, confirmed: true },
      { ...hat, confirmed: true },
    ]);
    await settle();
    const confirmation = {
      records: records.length,
      halosReused: originals.every((circle) => halos().includes(circle)),
      labels: heads()
        .map((head) => head.getAttribute('aria-label'))
        .sort(),
    };
    records.length = 0;
    app.updateScore(0.2, [
      { ...kick, confirmed: true },
      { ...snare, confirmed: true, error_ms: 40 },
      { ...hat, confirmed: true },
    ]);
    await settle();
    const correction = {
      records: records.length,
      halosReused: originals.every((circle) => halos().includes(circle)),
      labels: heads()
        .map((head) => head.getAttribute('aria-label'))
        .sort(),
    };
    records.length = 0;
    app.updateScore(0.3, [
      {
        ...kick,
        confirmed: true,
        actual_beat: null,
        judgement: 'missed',
        error_ms: 0,
        excellent: false,
        event_id: null,
      },
      { ...snare, confirmed: true, error_ms: 40 },
      { ...hat, confirmed: true },
    ]);
    await until(() => halos().length === 2);
    const missed = {
      records: records.length,
      halos: halos().length,
      labels: heads()
        .map((head) => head.getAttribute('aria-label'))
        .sort(),
      groupJudgement: note().getAttribute('data-judgement'),
    };
    observer.disconnect();
    return { originalLabels, confirmation, correction, missed };
  });
  expect(result.originalLabels).toEqual(['early -60 milliseconds', 'good +30 milliseconds', 'perfect +0 milliseconds']);
  expect(result.confirmation).toEqual({ records: 0, halosReused: true, labels: result.originalLabels });
  expect(result.correction.halosReused).toBe(true);
  expect(result.correction.labels).toEqual([
    'early -60 milliseconds',
    'good +40 milliseconds',
    'perfect +0 milliseconds',
  ]);
  expect(result.correction.records).toBeGreaterThan(0);
  expect(result.missed).toMatchObject({
    halos: 2,
    labels: ['early -60 milliseconds', 'good +40 milliseconds', 'missed'],
    groupJudgement: null,
  });
  // Re-engraving after a viewport resize restores the projection from the
  // latest judgements without leaving stale halos or labels behind.
  await page.setViewportSize({ width: 1000, height: 800 });
  await expect(page.locator('.score-note[data-beat="0"] .judgement-halo')).toHaveCount(2);
  await expect(page.locator('.score-note[data-beat="0"] .vf-notehead[aria-label="good +40 milliseconds"]')).toHaveCount(
    1,
  );
  await expect(page.locator('.score-note[data-beat="0"] .vf-notehead[aria-label="missed"]')).toHaveCount(1);
  await expect(
    page.locator('.score-note[data-beat="0"] .vf-notehead[aria-label="early -60 milliseconds"]'),
  ).toHaveCount(1);
});

test('unmatched marker positions preserve millisecond offsets without rhythmic snapping', async ({ page }) => {
  await page.goto('/');
  await waitForWorkspaceBootRender(page);
  const offsets = [0, 7, 20, 43, 80, -35, -91];
  await page.evaluate((values) => {
    const baseBeat = 1.5;
    (window as unknown as { rudiment: { updateScore(beat: number, items: unknown[]): void } }).rudiment.updateScore(
      2,
      values.map((offset, index) => ({
        expected_beat: null,
        actual_beat: baseBeat + offset / 1000,
        judgement: 'extra',
        error_ms: 0,
        excellent: false,
        event_id: `precision-${index}`,
      })),
    );
  }, offsets);
  await expect(page.locator('.unmatched-hit-marker')).toHaveCount(offsets.length);
  const markers = await page.locator('.unmatched-hit-marker').evaluateAll((elements) =>
    elements.map((element) => ({
      beat: Number((element as SVGCircleElement).dataset.beat),
      x: Number(element.getAttribute('cx')),
    })),
  );
  expect(markers).toHaveLength(offsets.length);
  expect(new Set(markers.map((marker) => marker.x)).size).toBe(offsets.length);
  for (let index = 0; index < offsets.length; index++)
    expect(markers[index].beat).toBeCloseTo(1.5 + offsets[index] / 1000, 10);
  const scale = (markers[4].x - markers[0].x) / 0.08;
  expect(scale).toBeGreaterThan(0);
  for (let index = 0; index < offsets.length; index++)
    expect(markers[index].x).toBeCloseTo(markers[0].x + (offsets[index] / 1000) * scale, 5);
});

test('keyed unmatched marker updates only touch the markers that changed', async ({ page }) => {
  await page.goto('/');
  await waitForWorkspaceBootRender(page);
  const result = await page.evaluate(async () => {
    const app = (window as unknown as { rudiment: { updateScore(beat: number, items: unknown[]): void } }).rudiment;
    const until = (condition: () => boolean) =>
      new Promise<void>((resolve) => {
        const step = () => {
          if (condition()) resolve();
          else requestAnimationFrame(step);
        };
        requestAnimationFrame(step);
      });
    const markers = () => [...document.querySelectorAll('.unmatched-hit-marker')] as SVGCircleElement[];
    const markerSet = () => new Set(markers());
    const beatKey = (beat: number) => Math.round(beat * 1e3);
    const marker = (beat: number) =>
      markers().find((element) => beatKey(Number(element.dataset.beat)) === beatKey(beat))!;
    const markersLayer = document.querySelector('#unmatched-markers')!;
    const observedNodes: Node[] = [];
    // MutationObserver delivers queued records to its callback, so accumulate
    // them there; takeRecords only drains what the callback has not seen yet.
    const observer = new MutationObserver((records) => {
      for (const record of records) observedNodes.push(...record.addedNodes, ...record.removedNodes);
    });
    observer.observe(markersLayer, { childList: true });
    const records = () => {
      observer.takeRecords();
      return observedNodes.splice(0);
    };
    const base = (index: number) => 1.125 + index * 0.02;
    const initial = Array.from({ length: 200 }, (_, index) => ({
      expected_beat: null,
      actual_beat: base(index),
      judgement: 'extra',
      error_ms: 0,
      excellent: false,
      event_id: `keyed-${index}`,
    }));
    app.updateScore(2, initial);
    await until(() => markers().length === 200);
    records();
    const originals = markers();
    // Confirmation-only projection: identical content must not recreate nodes.
    app.updateScore(2, [...initial]);
    await until(() => markers().length === 200);
    const confirmationRecreated = records().filter((node) =>
      (node as SVGCircleElement).classList?.contains('unmatched-hit-marker'),
    ).length;
    // One additional strike appends one node; a corrected strike rewrites its
    // keyed circle in place; every other circle is reused.
    const correction = { ...initial[100], judgement: 'wrong_instrument', actual_beat: base(100) + 0.004 };
    const addedBeat = base(200);
    app.updateScore(2, [
      ...initial.slice(0, 100),
      correction,
      ...initial.slice(101),
      {
        expected_beat: null,
        actual_beat: addedBeat,
        judgement: 'extra',
        error_ms: 0,
        excellent: false,
        event_id: 'keyed-200',
      },
    ]);
    await until(() => markers().length === 201);
    const growMutations = records().filter((node) =>
      (node as SVGCircleElement).classList?.contains('unmatched-hit-marker'),
    );
    const current = markerSet();
    const preserved = originals.every((element, index) => index === 100 || current.has(element));
    const correctedElement = marker(base(100) + 0.004);
    const corrected = originals[100] === correctedElement && correctedElement.dataset.judgement === 'wrong_instrument';
    const orderAfterGrow = markers().map((element) => beatKey(Number(element.dataset.beat)));
    const expectedOrder = [
      ...initial.slice(0, 100).map((item) => beatKey(item.actual_beat)),
      beatKey(correction.actual_beat),
      ...initial.slice(101).map((item) => beatKey(item.actual_beat)),
      beatKey(addedBeat),
    ];
    // Evicting the oldest strike removes exactly that node.
    app.updateScore(2, [
      ...initial.slice(1, 100),
      correction,
      ...initial.slice(101),
      {
        expected_beat: null,
        actual_beat: addedBeat,
        judgement: 'extra',
        error_ms: 0,
        excellent: false,
        event_id: 'keyed-200',
      },
    ]);
    await until(() => markers().length === 200);
    const evictMutations = records().filter((node) =>
      (node as SVGCircleElement).classList?.contains('unmatched-hit-marker'),
    );
    const evictedSet = markerSet();
    return {
      confirmationRecreated,
      growAdded: growMutations.filter((node) => evictedSet.has(node as SVGCircleElement)).length,
      growRemoved: growMutations.filter((node) => !evictedSet.has(node as SVGCircleElement)).length,
      preserved,
      corrected,
      orderKept:
        orderAfterGrow.length === expectedOrder.length &&
        orderAfterGrow.every((beat, index) => beat === expectedOrder[index]),
      evictedGone: !evictedSet.has(originals[0]),
      evictRemovedOldest: evictMutations.includes(originals[0]),
      evictKeptOthers: evictMutations.filter((node) => node !== originals[0]).length === 0,
    };
  });
  expect(result.confirmationRecreated).toBe(0);
  expect(result.growAdded).toBe(1);
  expect(result.growRemoved).toBe(0);
  expect(result.preserved).toBe(true);
  expect(result.corrected).toBe(true);
  expect(result.evictedGone).toBe(true);
  expect(result.evictRemovedOldest).toBe(true);
  expect(result.evictKeptOthers).toBe(true);
});

test('an unmatched strike before a bar line stays on the preceding system', async ({ page }) => {
  await page.goto('/');
  await waitForWorkspaceBootRender(page);
  await page.evaluate(() =>
    (window as unknown as { rudiment: { updateScore(beat: number, items: unknown[]): void } }).rudiment.updateScore(4, [
      {
        expected_beat: null,
        actual_beat: 3.999,
        judgement: 'extra',
        error_ms: 0,
        excellent: false,
        event_id: 'before-bar-line',
      },
    ]),
  );
  const marker = page.locator('.unmatched-hit-marker');
  await expect(marker).toHaveAttribute('data-system-row', '0');
  const alignment = await marker.evaluate((element) => {
    const centre = (target: Element) => {
      const box = target.getBoundingClientRect();
      return box.top + box.height / 2;
    };
    const row0 = document.querySelector('.score-note[data-system-row="0"] .vf-notehead > text')!;
    const row1 = document.querySelector('.score-note[data-system-row="1"] .vf-notehead > text')!;
    const markerY = centre(element);
    return { row0: Math.abs(markerY - centre(row0)), row1: Math.abs(markerY - centre(row1)) };
  });
  expect(alignment.row0).toBeLessThan(2);
  expect(alignment.row1).toBeGreaterThan(20);
});

test('restarting practice clears the previous session note colours', async ({ page }) => {
  await page.goto('/');
  await waitForWorkspaceBootRender(page);
  const hit = page.locator('.score-note[data-beat="1"]');
  const originalFill = await hit
    .locator(':scope > .vf-notehead > text')
    .first()
    .evaluate((element) => getComputedStyle(element).fill);
  await page.getByRole('button', { name: /Start practice/ }).click();
  await page.evaluate(() =>
    (window as unknown as { rudiment: { updateScore(beat: number, items: unknown[]): void } }).rudiment.updateScore(1, [
      {
        expected_beat: 1,
        actual_beat: 1,
        judgement: 'good',
        error_ms: 30,
        excellent: false,
        event_id: 'previous-session-hit',
      },
    ]),
  );
  await expect(hit).toHaveAttribute('data-judgement', 'good');
  await expect(hit.locator('.judgement-halo')).toHaveCount(1);
  expect(
    await hit
      .locator(':scope > .vf-notehead > text')
      .first()
      .evaluate((element) => getComputedStyle(element).fill),
  ).toBe('rgb(36, 147, 87)');

  await page.getByRole('button', { name: /Restart/ }).click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await page.getByRole('button', { name: /Pause/ }).click();
  await expect(page.locator('.feedback-strip')).toHaveCount(0);
  await expect(hit).not.toHaveAttribute('data-judgement', 'good');
  await expect(hit.locator('.judgement-halo')).toHaveCount(0);
  expect(
    await hit
      .locator(':scope > .vf-notehead > text')
      .first()
      .evaluate((element) => getComputedStyle(element).fill),
  ).toBe(originalFill);
});

test('all five timing judgements colour the notehead and expose text alternatives', async ({ page }) => {
  await page.goto('/');
  // The judgement sequence below paints on the boot exercise's noteheads;
  // wait for that render so it cannot replace the nodes mid-sequence
  // (issue #834).
  await waitForWorkspaceBootRender(page);
  const missedHead = page.locator('.score-note[data-beat="2"] .vf-notehead > text').first();
  const missedOriginalFill = await missedHead.evaluate((element) => getComputedStyle(element).fill);
  await page.evaluate(() =>
    (window as unknown as { rudiment: { updateScore(beat: number, items: unknown[]): void } }).rudiment.updateScore(2, [
      {
        expected_beat: 0,
        actual_beat: 0,
        judgement: 'perfect',
        error_ms: 0,
        excellent: true,
        note_score: 100,
        event_id: 'perfect',
      },
      {
        expected_beat: 0.5,
        actual_beat: 0.53,
        judgement: 'good',
        error_ms: 30,
        excellent: false,
        note_score: 90,
        event_id: 'good',
      },
      {
        expected_beat: 1,
        actual_beat: 0.94,
        judgement: 'early',
        error_ms: -60,
        excellent: false,
        note_score: 53.7,
        event_id: 'early',
      },
      {
        expected_beat: 1.5,
        actual_beat: 1.56,
        judgement: 'late',
        error_ms: 60,
        excellent: false,
        note_score: 53.7,
        event_id: 'late',
      },
      {
        expected_beat: 2,
        actual_beat: null,
        judgement: 'missed',
        error_ms: 0,
        excellent: false,
        note_score: 0,
        event_id: null,
      },
    ]),
  );
  const expected = [
    { beat: '0', judgement: 'perfect', fill: 'rgb(13, 118, 83)', label: 'perfect +0 milliseconds' },
    { beat: '0.5', judgement: 'good', fill: 'rgb(36, 147, 87)', label: 'good +30 milliseconds' },
    { beat: '1', judgement: 'early', fill: 'rgb(197, 91, 20)', label: 'early -60 milliseconds' },
    { beat: '1.5', judgement: 'late', fill: 'rgb(112, 64, 167)', label: 'late +60 milliseconds' },
    { beat: '2', judgement: 'missed', fill: missedOriginalFill, label: 'missed' },
  ];
  for (const item of expected) {
    const note = page.locator(`.score-note[data-beat="${item.beat}"]`).first(),
      head = note.locator(':scope > .vf-notehead').first();
    await expect(note).toHaveAttribute('data-judgement', item.judgement);
    await expect(head).toHaveAttribute('aria-label', item.label);
    expect(
      await head
        .locator(':scope > text')
        .first()
        .evaluate((element) => getComputedStyle(element).fill),
    ).toBe(item.fill);
  }
  await expect(page.locator('.score-note[data-beat="2"] .judgement-halo')).toHaveCount(0);
  await expect(page.locator('.score-note[data-beat="2"] .missed-note-marker')).toHaveCount(0);
});

test('missed notes keep their original notehead color', async ({ page }) => {
  await page.goto('/');
  await waitForWorkspaceBootRender(page);
  const note = page.locator('.score-note[data-beat="2"]').first();
  const notehead = note.locator('.vf-notehead').first();
  const glyph = notehead.locator(':scope > text').first();
  const originalFill = await glyph.evaluate((element) => getComputedStyle(element).fill);
  await page.evaluate(() =>
    (window as unknown as { rudiment: { updateScore(beat: number, items: unknown[]): void } }).rudiment.updateScore(2, [
      { expected_beat: 2, actual_beat: null, judgement: 'missed', error_ms: 0, excellent: false, event_id: null },
    ]),
  );
  await expect(note).toHaveAttribute('data-judgement', 'missed');
  await expect(notehead).toHaveAttribute('data-judgement', 'missed');
  expect(await glyph.evaluate((element) => getComputedStyle(element).fill)).toBe(originalFill);
  await expect(notehead.locator(':scope > .judgement-halo')).toHaveCount(0);
  await expect(notehead.locator(':scope > circle')).toHaveCount(0);
});

test('rapid repeated monitored strikes allocate an audio voice for every hit', async ({ page }) => {
  await page.goto('/');
  await page.evaluate(() => {
    const prototype = AudioBufferSourceNode.prototype,
      original = prototype.start;
    (window as unknown as { __voiceStarts: number }).__voiceStarts = 0;
    prototype.start = function (...args) {
      (window as unknown as { __voiceStarts: number }).__voiceStarts++;
      return original.apply(this, args as [number]);
    };
  });
  await page.evaluate(() =>
    (window as unknown as { rudiment: { ensureAudio(): Promise<void> } }).rudiment.ensureAudio(),
  );
  await expect.poll(() => page.evaluate(() => (window as any).rudiment.audioDiagnostics().sampleLayers)).toBe(4);
  const levels = await page.evaluate(() =>
    (
      window as unknown as {
        rudiment: {
          audioDiagnostics(): {
            layerPeaks: number[];
            layerGains: number[];
            velocityGains: number[];
            velocityLayers: Array<Array<{ index: number; weight: number }>>;
          };
          playSnare(velocity: number): boolean;
        };
      }
    ).rudiment.audioDiagnostics(),
  );
  expect(levels.layerPeaks).toHaveLength(4);
  expect(levels.layerGains).toHaveLength(4);
  for (let index = 0; index < 4; index++)
    expect(levels.layerPeaks[index] * levels.layerGains[index]).toBeCloseTo(0.32, 2);
  expect(levels.velocityGains).toHaveLength(127);
  expect(levels.velocityGains[0]).toBeGreaterThan(0);
  expect(levels.velocityGains[126]).toBeCloseTo(1, 5);
  expect(levels.velocityGains[126] / levels.velocityGains[0]).toBeGreaterThan(30);
  for (let index = 1; index < 127; index++) {
    expect(levels.velocityGains[index]).toBeGreaterThan(levels.velocityGains[index - 1]);
    expect(levels.velocityGains[index] - levels.velocityGains[index - 1]).toBeLessThan(0.03);
  }
  for (const blend of levels.velocityLayers)
    expect(blend.reduce((sum, layer) => sum + layer.weight * layer.weight, 0)).toBeCloseTo(1, 5);
  const beforeLow = await page.evaluate(() => (window as unknown as { __voiceStarts: number }).__voiceStarts);
  expect(
    await page.evaluate(() =>
      (window as unknown as { rudiment: { playSnare(velocity: number): boolean } }).rudiment.playSnare(1),
    ),
  ).toBe(true);
  await expect
    .poll(() => page.evaluate(() => (window as unknown as { __voiceStarts: number }).__voiceStarts))
    .toBeGreaterThan(beforeLow);
  const beforeZero = await page.evaluate(() => (window as unknown as { __voiceStarts: number }).__voiceStarts);
  expect(
    await page.evaluate(() =>
      (window as unknown as { rudiment: { playSnare(velocity: number): boolean } }).rudiment.playSnare(0),
    ),
  ).toBe(false);
  expect(await page.evaluate(() => (window as unknown as { __voiceStarts: number }).__voiceStarts)).toBe(beforeZero);
  await page.evaluate(() => {
    for (let i = 0; i < 40; i++) window.dispatchEvent(new KeyboardEvent('keydown', { key: 'j', bubbles: true }));
  });
  await expect
    .poll(() => page.evaluate(() => (window as unknown as { __voiceStarts: number }).__voiceStarts))
    .toBeGreaterThanOrEqual(41);
});

test('kick and hi-hat samples play independently and closed hi-hat chokes only open hi-hat', async ({ page }) => {
  await page.goto('/');
  await page.evaluate(() => (window as any).rudiment.ensureAudio());
  await expect.poll(() => page.evaluate(() => (window as any).rudiment.audioDiagnostics().drumSampleCount)).toBe(9);
  expect(await page.evaluate(() => (window as any).rudiment.playDrum('open_hat', 'open', 100))).toBe(true);
  // Velocity 100 blends the two hardest open-hat recordings, so two voices
  // of the same instrument ring together until the choke cuts them.
  await expect.poll(() => page.evaluate(() => (window as any).rudiment.audioDiagnostics().openHatVoices)).toBe(2);
  expect(await page.evaluate(() => (window as any).rudiment.playDrum('kick', 'center', 110))).toBe(true);
  expect(await page.evaluate(() => (window as any).rudiment.audioDiagnostics().openHatVoices)).toBe(2);
  expect(await page.evaluate(() => (window as any).rudiment.playDrum('closed_hat', 'closed', 90))).toBe(true);
  await expect.poll(() => page.evaluate(() => (window as any).rudiment.audioDiagnostics().openHatVoices)).toBe(0);
  const starts = await page.evaluate(() => (window as any).rudiment.audioDiagnostics().drumStarts);
  expect(starts).toMatchObject({ kick: 1, closed_hat: 1, open_hat: 1 });
});

test('reference drums can follow written notes instead of physical hits', async ({ page }) => {
  await page.goto('/');
  await setTempo(page, '240');
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '0');
  const playbackMode = page.getByLabel('Reference drum timing');
  await playbackMode.selectOption('notes');
  await expect(playbackMode).toHaveValue('notes');
  await expect
    .poll(() =>
      page.evaluate(
        () =>
          new Promise<string | undefined>((resolve, reject) => {
            const request = indexedDB.open('rudiment');
            request.onerror = () => reject(request.error);
            request.onsuccess = () => {
              const get = request.result.transaction('settings').objectStore('settings').get('app');
              get.onerror = () => reject(get.error);
              get.onsuccess = () => resolve(get.result?.value?.snareReferenceMode);
            };
          }),
      ),
    )
    .toBe('notes');
  await page.getByRole('button', { name: 'Close settings' }).first().click();

  const before = await page.evaluate(() => (window as any).rudiment.audioDiagnostics().snareStarts);
  await page.getByRole('button', { name: /Start practice/ }).click();
  await expect.poll(() => page.evaluate(() => (window as any).rudiment.audioDiagnostics().referenceNoteCount)).toBe(32);
  await expect
    .poll(() => page.evaluate(() => (window as any).rudiment.audioDiagnostics().snareStarts))
    .toBeGreaterThan(before);

  await page.getByRole('button', { name: /Pause/ }).click();
  await page.waitForTimeout(100);
  const paused = await page.evaluate(() => (window as any).rudiment.audioDiagnostics().snareStarts);
  await page.keyboard.press('j');
  await page.waitForTimeout(150);
  expect(await page.evaluate(() => (window as any).rudiment.audioDiagnostics().snareStarts)).toBe(paused);

  await page.reload();
  await page.getByRole('button', { name: 'Open settings' }).click();
  await expect(page.getByLabel('Reference drum timing')).toHaveValue('notes');
});
