// Split from rudiment.spec.ts by feature area (issue 461).
import {
  ASSESSMENT_EXERCISE_IDS,
  BUILTIN_EXERCISE_COUNT,
  BUILTIN_MANIFEST_EXERCISE_COUNT,
  fixedExerciseTest as test,
  expect,
  setCountIn,
} from './fixtures';
import { setTempo } from './rudiment-helpers';
import { readFileSync } from 'node:fs';
import path from 'node:path';

test('startup pages 1,000 mixed sessions and bounds legacy inline detail', async ({ page }) => {
  const legacy = 500,
    compact = 500,
    hitsPerLegacy = 40;
  await page.addInitScript(
    ({ legacy, compact, hitsPerLegacy }) => {
      const observed = Array.from({ length: hitsPerLegacy }, (_, index) => ({ timestamp_ms: 1000 + index * 10 }));
      const results = Array.from({ length: hitsPerLegacy }, (_, index) => ({ expected_id: `note-${index}` }));
      const base = (index: number): any => ({
        id: `session-${String(index).padStart(4, '0')}`,
        endedAt: new Date(Date.UTC(2026, 0, 1, 0, 0, index)).toISOString(),
        exerciseId: 'single-paradiddle',
        exerciseTitle: 'Single Paradiddle',
        exerciseHash: 'builtin-paradiddle-v1',
        bpm: 120,
        inputMode: 'demo',
        scoringVersion: 'v5',
        toleranceMs: 60,
        latencyMs: 0,
        summary: {
          score: 90,
          matched: hitsPerLegacy,
          expected: hitsPerLegacy,
          missed: 0,
          extras: 0,
          wrong_instrument: 0,
          mean_abs_error_ms: 20,
          signed_mean_error_ms: 0,
          timing_consistency_ms: 10,
          scoring_version: 'v5',
          results: [],
        },
        observed: [],
        schemaVersion: 2,
        mode: 'performance',
      });
      const request = indexedDB.open('rudiment', 2);
      request.onupgradeneeded = () => {
        const db = request.result;
        if (!db.objectStoreNames.contains('sessions')) db.createObjectStore('sessions', { keyPath: 'id' });
        if (!db.objectStoreNames.contains('settings')) db.createObjectStore('settings', { keyPath: 'key' });
        if (!db.objectStoreNames.contains('imports')) db.createObjectStore('imports', { keyPath: 'hash' });
        if (!db.objectStoreNames.contains('profiles')) db.createObjectStore('profiles', { keyPath: 'id' });
      };
      request.onsuccess = () => {
        const db = request.result,
          transaction = db.transaction('sessions', 'readwrite'),
          store = transaction.objectStore('sessions');
        for (let index = 0; index < legacy; index++) {
          const record = base(index);
          record.observed = observed;
          record.summary.results = results;
          store.put(record);
        }
        for (let index = legacy; index < legacy + compact; index++) {
          const record = base(index);
          record.aggregates = { perfect: 30, good: 10, early: 0, late: 0, mastery: false, stars: 3 };
          store.put(record);
        }
        transaction.oncomplete = () => db.close();
      };
    },
    { legacy, compact, hitsPerLegacy },
  );
  await page.goto('/');
  await expect
    .poll(() => page.evaluate(() => (window as any).rudiment.sessionLoadStats().finished), { timeout: 30000 })
    .toBe(true);
  const stats = await page.evaluate(() => (window as any).rudiment.sessionLoadStats());
  expect(stats.records).toBe(legacy + compact);
  // Startup never materialises more than one page of raw records (20).
  expect(stats.peakRecords).toBeLessThanOrEqual(20);
  const totalDetailBytes = legacy * hitsPerLegacy * (525 + 377);
  expect(stats.detailBytes).toBe(totalDetailBytes);
  expect(stats.peakDetailBytes * 10).toBeLessThan(totalDetailBytes);
  const evidence = await page.evaluate(async () => {
    const db = await new Promise<IDBDatabase>((resolve, reject) => {
      const request = indexedDB.open('rudiment');
      request.onerror = () => reject(request.error);
      request.onsuccess = () => resolve(request.result);
    });
    const sessions = await new Promise<any[]>((resolve, reject) => {
      const request = db.transaction('sessions', 'readonly').objectStore('sessions').getAll();
      request.onerror = () => reject(request.error);
      request.onsuccess = () => resolve(request.result);
    });
    db.close();
    let retainedCompactBytes = 0,
      legacyInlineRecords = 0;
    for (const record of sessions) {
      const { observed, summary, ...rest } = record;
      retainedCompactBytes += JSON.stringify({ ...rest, observed: [], summary: { ...summary, results: [] } }).length;
      if ((observed?.length ?? 0) > 0 || (summary?.results?.length ?? 0) > 0) legacyInlineRecords += 1;
    }
    return { retainedCompactBytes, legacyInlineRecords };
  });
  // Retained history is compact even though legacy records stay inline in the
  // store (their detail is preserved, not deleted).
  expect(evidence.legacyInlineRecords).toBe(legacy);
  expect(evidence.retainedCompactBytes).toBeLessThan(4 * 1024 * 1024);
  console.log(
    `issue 380 startup: ${stats.records} sessions, peak ${stats.peakRecords} records / ${stats.peakDetailBytes} detail B of ${stats.detailBytes} B, retained compact ${evidence.retainedCompactBytes} B`,
  );
});

test('one drum hit dismisses results and a second hit starts the next run', async ({ page }) => {
  await page.goto('/');
  await setTempo(page, '240');
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '0');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await page.getByRole('button', { name: /Start performance/ }).click();
  await page.evaluate(async () => {
    await new Promise((resolve) => setTimeout(resolve, 165));
    for (let i = 0; i < 32; i++) {
      window.dispatchEvent(new KeyboardEvent('keydown', { key: 'j', bubbles: true }));
      await new Promise((resolve) => setTimeout(resolve, 125));
    }
  });
  await expect(page.getByRole('dialog', { name: 'Session Complete' })).toBeVisible();
  await page.keyboard.press('j');
  await expect(page.getByRole('dialog', { name: 'Session Complete' })).toBeVisible();
  await page.waitForTimeout(550);
  await page.keyboard.press('j');
  await expect(page.locator('.result-backdrop')).toBeHidden();
  // One hit dismisses the results; the completed attempt's feedback is still
  // available for review and is cleared only when the next run starts.
  await expect(page.locator('.score-note[data-judgement]')).not.toHaveCount(0);
  await expect(page.getByRole('button', { name: /Start performance/ })).toBeVisible();
  await expect(page.getByRole('button', { name: /Pause/ })).toHaveCount(0);
  await page.keyboard.press('j');
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await page.getByRole('button', { name: /Restart/ }).click();
});

test('a completed performance keeps its note feedback until the next performance starts', async ({ page }) => {
  await page.goto('/');
  await setTempo(page, '240');
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '0');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await page.getByRole('button', { name: /Start performance/ }).click();
  await page.evaluate(async () => {
    await new Promise((resolve) => setTimeout(resolve, 165));
    for (let i = 0; i < 32; i++) {
      window.dispatchEvent(new KeyboardEvent('keydown', { key: 'j', bubbles: true }));
      await new Promise((resolve) => setTimeout(resolve, 125));
    }
  });
  const resultDialog = page.getByRole('dialog', { name: 'Session Complete' });
  await expect(resultDialog).toBeVisible();
  const judged = page.locator('.score-note[data-judgement]');
  const completedFeedback = await judged.count();
  expect(completedFeedback).toBeGreaterThan(0);

  // Dismissing the results leaves every per-note judgement (hits, misses and
  // early/late indicators) in the exercise display for review.
  await resultDialog.getByRole('button', { name: 'Back to score' }).click();
  await expect(page.locator('.result-backdrop')).toBeHidden();
  await expect(judged).toHaveCount(completedFeedback);

  // The next performance starts by clearing the previous attempt's feedback.
  // A two-bar count-in gives a deterministic window in which no new feedback
  // can have been collected yet.
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '2');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await page.getByRole('button', { name: /Start performance/ }).click();
  expect(await judged.count()).toBe(0);

  await page.getByRole('button', { name: /Restart/ }).click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
});

test('authored dynamics appear only from matched same-pad MIDI contrast', async ({ page }) => {
  await page.addInitScript(() => {
    const input = {
      id: 'issue-565-kit',
      name: 'Issue 565 Kit',
      manufacturer: 'Rudiment',
      type: 'input',
      state: 'connected',
      connection: 'open',
      onmidimessage: null as null | ((event: { data: Uint8Array; timeStamp: number }) => void),
      onstatechange: null,
      open: async () => input,
      close: async () => input,
      addEventListener: (type: string, listener: (event: { data: Uint8Array; timeStamp: number }) => void) => {
        if (type === 'midimessage') input.onmidimessage = listener;
      },
      removeEventListener: (type: string) => {
        if (type === 'midimessage') input.onmidimessage = null;
      },
      dispatch: (data: number[]) =>
        input.onmidimessage?.({
          data: new Uint8Array(data),
          timeStamp: performance.now(),
        }),
    };
    const access = {
      inputs: new Map([[input.id, input]]),
      outputs: new Map(),
      sysexEnabled: false,
      onstatechange: null,
      addEventListener: () => {},
      removeEventListener: () => {},
    };
    Object.defineProperty(navigator, 'requestMIDIAccess', {
      configurable: true,
      value: async () => access,
    });
    Object.defineProperty(navigator, 'permissions', {
      configurable: true,
      value: { query: async () => ({ state: 'granted', onchange: null }) },
    });
    Object.assign(window, { __issue565Input: input });
  });

  await page.goto('/');
  await expect(page.locator('#onboarding .midi-state')).toContainText('Issue 565 Kit · connected');
  await setTempo(page, '240');
  await page.locator('#visual-metronome').click();
  await setCountIn(page, '0');
  await page.getByLabel('Close metronome settings').click();
  await page.getByRole('button', { name: /Start performance/ }).click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await page.evaluate(async () => {
    const app = (window as any).rudiment;
    const input = (window as any).__issue565Input;
    const raf = () => new Promise<void>((resolve) => requestAnimationFrame(() => resolve()));
    const deadline = performance.now() + 10_000;
    while (
      (!Number.isFinite(app.currentAudioBeat()) || app.currentAudioBeat() <= 0.05) &&
      performance.now() < deadline
    ) {
      await raf();
    }
    if (!Number.isFinite(app.currentAudioBeat())) {
      throw new Error('The authoritative audio beat was not available to the MIDI driver.');
    }
    // The first onset may already have passed when the start control settles.
    // Later downbeats still provide more than the minimum matched accent and
    // tap samples on the authored single-paradiddle snare pad.
    const firstHalfBeat = Math.max(1, Math.ceil(app.currentAudioBeat() * 2));
    let delivered = 0;
    for (let halfBeat = firstHalfBeat; halfBeat < 32; halfBeat += 1) {
      const target = halfBeat / 2;
      while (app.currentAudioBeat() < target) await raf();
      input.dispatch([0x99, 38, halfBeat % 4 === 0 ? 110 : 80]);
      delivered += 1;
    }
    if (!delivered) throw new Error('The scripted MIDI driver did not deliver any strokes.');
  });

  const result = page.getByRole('dialog', { name: 'Session Complete' });
  await expect(result).toBeVisible({ timeout: 15_000 });
  await expect(result.locator('.dynamics-result')).toHaveText('Accents showed clear velocity contrast with taps.');
});

test('a drum hit starts practice from idle', async ({ page }) => {
  await page.goto('/');
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '0');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await page.keyboard.press('j');
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await expect(page.locator('.result-backdrop')).toBeHidden();
  await page.getByRole('button', { name: /Restart/ }).click();
  await expect(page.locator('.feedback-strip')).toHaveCount(0);
});

test('a drum hit starts the selected bars after changing loops during playback', async ({ page }) => {
  await page.addInitScript(() => {
    const input = {
      id: 'issue-442-kit',
      name: 'Issue 442 Kit',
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
      dispatch: (data: number[], timestamp = performance.now()) =>
        input.onmidimessage?.({ data: new Uint8Array(data), timeStamp: timestamp }),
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
    Object.assign(window, { __issue442Input: input });
  });
  const hit = () =>
    page.evaluate(() =>
      (window as unknown as { __issue442Input: { dispatch(data: number[]): void } }).__issue442Input.dispatch([
        0x99, 38, 108,
      ]),
    );
  await page.goto('/');
  await expect(page.locator('#onboarding .midi-state')).toContainText('Issue 442 Kit · connected');
  await setTempo(page, '120');
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '0');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  // The existing normal drum-hit start from idle stays intact.
  await hit();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  // Opening the loop settings during playback pauses into the ready state.
  await page.locator('#loop-control-trigger').click();
  await expect(page.getByRole('button', { name: 'Resume' })).toBeVisible();
  // A hit while the loop dialog is open must not start playback.
  await hit();
  await expect(page.getByRole('button', { name: /Pause/ })).toHaveCount(0);
  await page.getByRole('button', { name: '2 LOOPS', exact: true }).click();
  await expect(page.getByRole('button', { name: 'Start selected bars' })).toBeVisible();
  // Returning to the exercise, a drum hit starts the changed loop config
  // through the same path as the on-screen Play button.
  await hit();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await expect(page.locator('#loop-control-trigger')).toHaveText('1/2 LOOPS');
  await page.getByRole('button', { name: /Pause/ }).click();
});

test('held keyboard auto-repeat is not recorded as evenly spaced drum strikes', async ({ page }) => {
  await page.goto('/');
  await page.evaluate(() => {
    for (let index = 0; index < 4; index++)
      window.dispatchEvent(new KeyboardEvent('keydown', { key: 'j', repeat: true, bubbles: true }));
  });
  await expect(page.getByRole('button', { name: /Start practice/ })).toBeVisible();
  await expect(page.locator('.score-note[data-judgement]')).toHaveCount(0);
  await expect(page.locator('.unmatched-hit-marker')).toHaveCount(0);
  await page.evaluate(() => window.dispatchEvent(new KeyboardEvent('keydown', { key: 'j', bubbles: true })));
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
});

test('a run with no drum input never shows hit circles', async ({ page }) => {
  await page.goto('/');
  await setTempo(page, '240');
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '0');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await page.getByRole('button', { name: /Start performance/ }).click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await expect(page.locator('.judgement-halo')).toHaveCount(0);
  await expect(page.locator('.score-note[data-judgement="missed"]')).toHaveCount(0);
  await expect(page.locator('.missed-note-marker')).toHaveCount(0);
  await expect(page.locator('.judgement-halo')).toHaveCount(0);
  await expect(page.getByRole('dialog', { name: 'Session Complete' })).toBeVisible({ timeout: 10000 });
  await expect(page.locator('.judgement-halo')).toHaveCount(0);
  await expect(page.locator('.missed-note-marker')).toHaveCount(0);
  await expect(page.locator('.dynamics-result')).toHaveCount(0);
});

// The catalogue-wide engraving walk performs real engraving work for the whole
// catalogue, which fills most of a single test's 30 s budget on its own; under
// fully-parallel CI load it was killed at the last entry (PR #135). Split the
// manifest across sibling chunk tests so each keeps a wide timing margin while
// every entry still receives the identical per-entry assertions.
const MANIFEST_PATH = 'web/public/exercises/rudiments/manifest.json';
const manifest = JSON.parse(readFileSync(MANIFEST_PATH, 'utf8')) as {
  schema_version: number;
  exercises: Array<{
    id: string;
    title: string;
    meter: string;
    bars: number;
    starting_bpm: number;
    note_count: number;
    asset_path: string;
  }>;
};
const ENGRAVE_CHUNK_SIZE = 10;

function readVariableLengthQuantity(bytes: Buffer, start: number): [number, number] {
  let value = 0;
  let offset = start;
  let byte: number;
  do {
    byte = bytes[offset++];
    value = (value << 7) | (byte & 0x7f);
  } while (byte & 0x80);
  return [value, offset];
}

// Hand sticking is authored as MIDI lyric meta events (FF 05) containing R or
// L. Derive the expected letters from each entry's own MIDI instead of assuming
// every exercise uses both hands: a single-hand reader over a foot ostinato is
// legitimate and engraves only its hand letter(s).
function midiStickingLetters(assetPath: string): Set<string> {
  const bytes = readFileSync(path.join(path.dirname(MANIFEST_PATH), path.basename(assetPath)));
  const letters = new Set<string>();
  let offset = 8 + bytes.readUInt32BE(4);
  while (offset + 8 <= bytes.length) {
    const chunkId = bytes.toString('ascii', offset, offset + 4);
    const chunkLength = bytes.readUInt32BE(offset + 4);
    const chunkEnd = offset + 8 + chunkLength;
    if (chunkId === 'MTrk') {
      let cursor = offset + 8;
      let runningStatus = 0;
      while (cursor < chunkEnd) {
        const [, afterDelta] = readVariableLengthQuantity(bytes, cursor);
        cursor = afterDelta;
        let status = bytes[cursor];
        if (status < 0x80) {
          status = runningStatus;
        } else {
          cursor += 1;
        }
        if (status === 0xff) {
          const type = bytes[cursor++];
          const [length, afterLength] = readVariableLengthQuantity(bytes, cursor);
          cursor = afterLength;
          if (type === 0x05) {
            const text = bytes.toString('ascii', cursor, cursor + length).trim();
            if (text === 'R' || text === 'L') letters.add(text);
          }
          cursor += length;
          if (type === 0x2f) break;
        } else if (status === 0xf0 || status === 0xf7) {
          const [length, afterLength] = readVariableLengthQuantity(bytes, cursor);
          cursor = afterLength + length;
        } else {
          runningStatus = status;
          const kind = status & 0xf0;
          cursor += kind === 0xc0 || kind === 0xd0 ? 1 : 2;
        }
      }
    }
    offset = chunkEnd;
  }
  return letters;
}

const browsableExercises = manifest.exercises.filter((entry) => !ASSESSMENT_EXERCISE_IDS.has(entry.id));
for (
  let engraveChunkStart = 0;
  engraveChunkStart < browsableExercises.length;
  engraveChunkStart += ENGRAVE_CHUNK_SIZE
) {
  const engraveChunk = browsableExercises.slice(engraveChunkStart, engraveChunkStart + ENGRAVE_CHUNK_SIZE);
  test(`every built-in catalogue entry matches the versioned manifest when engraved (entries ${engraveChunkStart + 1}-${engraveChunkStart + engraveChunk.length})`, async ({
    page,
  }) => {
    await page.goto('/');
    expect(manifest.schema_version).toBe(1);
    expect(manifest.exercises).toHaveLength(BUILTIN_MANIFEST_EXERCISE_COUNT);
    const trigger = page.locator('#midi-library-trigger');
    await trigger.click();
    const dialog = page.getByRole('dialog', { name: 'Exercise library' });
    await expect(dialog.locator('.bundled-entry')).toHaveCount(BUILTIN_EXERCISE_COUNT);
    await page.keyboard.press('Tab');
    await expect
      .poll(() =>
        page.evaluate(() => document.querySelector('#midi-library-dialog')?.contains(document.activeElement) ?? false),
      )
      .toBe(true);
    await dialog.getByRole('button', { name: 'Close exercise library' }).click();

    for (const piece of engraveChunk) {
      await trigger.click();
      // Locate by the engraved stable title rather than the manifest index:
      // the library presents PAS rudiments in learning order (issue 122).
      const titles = await dialog.locator('.bundled-entry strong').allTextContents();
      const index = titles.findIndex((title) => title.trim() === piece.title);
      expect(index, `catalogued entry "${piece.title}" is displayed`).toBeGreaterThanOrEqual(0);
      const entry = dialog.locator('.bundled-entry').nth(index);
      await expect(entry.locator('strong')).toHaveText(piece.title);
      await entry.locator('.library-load').click();
      await expect(page.locator('.exercise-heading strong')).toHaveText(piece.title);
      await expect(page.locator('#metronome-popover').getByLabel('Tempo in BPM')).toHaveValue(
        String(piece.starting_bpm),
      );
      // The manifest counts note events. Simultaneous onsets (kick under snare)
      // engrave as one chord note group, so groups are fewer than events; every
      // note event still owns exactly one engraved notehead.
      await expect(page.locator('.score-note .vf-notehead')).toHaveCount(piece.note_count);
      await expect(page.locator('#notation svg')).toHaveAttribute('data-system-count', String(piece.bars));
      await expect(page.locator('#notation svg')).toHaveAttribute('data-bars-per-line', '1');
      const expectedSticking = midiStickingLetters(piece.asset_path);
      expect(expectedSticking.size, `"${piece.title}" authors hand sticking`).toBeGreaterThan(0);
      for (const hand of expectedSticking) {
        await expect(page.locator('#notation'), `"${piece.title}" engraves ${hand} sticking`).toContainText(hand);
      }
      await expect(page.locator('.warning-row')).toHaveCount(0);
    }
  });
}
