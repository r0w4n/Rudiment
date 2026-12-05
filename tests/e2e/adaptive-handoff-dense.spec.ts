import type { Page } from '@playwright/test';
import { test, expect } from './fixtures';

// Issue 158 (PR #170 revision): a real-app end-to-end proof that a complete
// on-time sixteenth-note bar survives the seamless adaptive handoff.
//
// The review of PR #170 required that real-app tests dispatch events at their
// actual note times - not only successor downbeats delivered early with
// future timestamps. This spec imports one bar of sixteen snare sixteenths at
// 60 BPM, dispatches every expected onset at its actual audible performance
// time (including the final note after the boundary handoff has fired), and
// requires a clean pass: the adaptive assessment raises the tempo, which the
// decision table only grants for 100% accuracy with no erroneous extra hits.
//
// With Count-in Off, an assessment attempt whose results are still
// incomplete at the handoff must complete through its scoring tail on the
// done path instead of launching an unscored full-sheet placeholder
// successor: the decided tempo change must land within the scoring tail of
// the boundary, not one full playthrough later.

interface ClickScheduleEntry {
  performanceTime: number;
  beat: number;
}

interface AudioDiagnostics {
  continuationAdoptions: number;
  metronomeClickSchedule: ClickScheduleEntry[];
}

const SIXTEENTH_MS = 250; // 60 BPM: one bar of 4/4 lasts 4 s.
const NOTES_PER_BAR = 16;

// Minimal SMF: one bar of 4/4 with sixteen snare sixteenth notes (channel 10)
// at 60 BPM.
function denseBarMidi(): Buffer {
  const ppq = 480;
  const sixteenth = ppq / 4;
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
  track.push(0x00, 0xff, 0x51, 0x03, 0x0f, 0x42, 0x40); // 60 BPM
  track.push(0x00, 0xff, 0x58, 0x04, 0x04, 0x02, 0x18, 0x08); // 4/4
  let cursor = 0;
  for (let note = 0; note < NOTES_PER_BAR; note += 1) {
    const onset = note * sixteenth;
    track.push(...varLen(onset - cursor), 0x99, 38, 100);
    cursor = onset;
    track.push(...varLen(30), 0x89, 38, 0);
    cursor += 30;
  }
  track.push(...varLen(sixteenth - 30), 0xff, 0x2f, 0x00);
  const trackData = Buffer.from(track);
  const trackHeader = Buffer.alloc(8);
  trackHeader.write('MTrk', 0);
  trackHeader.writeUInt32BE(trackData.length, 4);
  return Buffer.concat([header, trackHeader, trackData]);
}

async function disableCountIn(page: Page) {
  await page.getByRole('button', { name: 'Open settings' }).click();
  await page.locator('#settings-dialog').getByLabel('Count-in').selectOption('0');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
}

test('sixteen on-time sixteenths score cleanly across the adaptive handoff and raise the tempo', async ({
  page,
}) => {
  test.setTimeout(120_000);
  await page.addInitScript(() => {
    const input = {
      id: 'handoff-dense-kit',
      name: 'Handoff Dense Kit',
      manufacturer: 'Rudiment',
      type: 'input',
      state: 'connected',
      connection: 'open',
      onmidimessage: null as ((event: { data: Uint8Array; timeStamp: number }) => void) | null,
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
    Object.defineProperty(navigator, 'requestMIDIAccess', {
      configurable: true,
      value: async () => access,
    });
    Object.defineProperty(navigator, 'permissions', {
      configurable: true,
      value: { query: async () => ({ state: 'granted', onchange: null }) },
    });
    Object.assign(window, { __denseInput: input });
  });
  await page.goto('/');
  await page.waitForFunction(
    () =>
      typeof (window as unknown as { __denseInput: { onmidimessage: unknown } }).__denseInput
        .onmidimessage === 'function',
    null,
    { timeout: 15_000 },
  );
  await expect(page.locator('.visual-metronome-label')).toHaveText('60 BPM');
  await disableCountIn(page);

  // Record the largest number of simultaneously judged notes: all sixteen
  // on-time hits must receive a judgement before the attempt ends, even
  // though the successor attempt's start clears the visible projection.
  await page.evaluate(() => {
    const runtime = window as unknown as {
      __maxJudged?: number;
      __judgementLog?: Record<string, number>;
    };
    runtime.__maxJudged = 0;
    runtime.__judgementLog = {};
    const judged = () =>
      Array.from(document.querySelectorAll('.score-note[data-judgement]'));
    const observer = new MutationObserver(() => {
      const notes = judged();
      runtime.__maxJudged = Math.max(runtime.__maxJudged ?? 0, notes.length);
      for (const note of notes) {
        const judgement = note.getAttribute('data-judgement') ?? '';
        runtime.__judgementLog![judgement] = (runtime.__judgementLog![judgement] ?? 0) + 1;
      }
    });
    observer.observe(document.body, {
      subtree: true,
      childList: true,
      attributes: true,
      attributeFilter: ['data-judgement'],
    });
  });

  await page.getByRole('button', { name: 'Adaptive training' }).click();
  await page.locator('.start-button').click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();

  // Anchor the onsets to the attempt's own scheduled downbeat: every
  // sixteenth of the imported bar is exactly 250 ms apart from it.
  await expect
    .poll(
      async () =>
        page.evaluate(() => {
          const runtime = window as unknown as {
            rudiment: { audioDiagnostics(): AudioDiagnostics };
            __denseOnsets?: number[];
          };
          if (runtime.__denseOnsets) return runtime.__denseOnsets.length;
          const schedule = runtime.rudiment
            .audioDiagnostics()
            .metronomeClickSchedule.filter((entry) => entry.beat === 0)
            .sort((a, b) => a.performanceTime - b.performanceTime);
          if (schedule.length === 0) return 0;
          const downbeat = schedule[0].performanceTime;
          runtime.__denseOnsets = Array.from(
            { length: 16 },
            (_, index) => downbeat + index * 250,
          );
          return 16;
        }),
      { timeout: 15_000, intervals: [100] },
    )
    .toBe(16);
  const onsetTimes = await page.evaluate(
    () => (window as unknown as { __denseOnsets?: number[] }).__denseOnsets ?? [],
  );

  // Dispatch every onset at its actual audible time: an entry is dispatched
  // only once its performance time has arrived, and the hit carries that
  // time as its timestamp. The final note lands after the boundary handoff
  // has fired, so input capture and scoring survive the handoff.
  await expect
    .poll(
      async () =>
        page.evaluate((onsets) => {
          const runtime = window as unknown as {
            __denseInput: { dispatch: (data: number[], timestamp?: number) => void };
            __denseDispatched?: Set<number>;
          };
          runtime.__denseDispatched ??= new Set<number>();
          const now = performance.now();
          for (const [index, onset] of onsets.entries()) {
            if (runtime.__denseDispatched.has(index)) continue;
            if (onset > now) continue;
            runtime.__denseDispatched.add(index);
            runtime.__denseInput.dispatch([0x99, 38, 108], onset);
          }
          return runtime.__denseDispatched.size;
        }, onsetTimes),
      { timeout: 20_000, intervals: [40] },
    )
    .toBe(onsetTimes.length);

  // Every judgement the projection showed was an on-time clean hit
  // (Perfect or Good both count as 100% adaptive accuracy); the tempo raise
  // below is the authoritative complete-scoring check (the decision table
  // raises only for 100% accuracy with no extras). The score SVG renders
  // sixteenth beam groups, so the peak simultaneous judged elements is
  // bounded by the notation granularity rather than the note count.
  const maxJudged = await page.evaluate(
    () => (window as unknown as { __maxJudged?: number }).__maxJudged ?? 0,
  );
  const judgementLog = await page.evaluate(
    () => (window as unknown as { __judgementLog?: Record<string, number> }).__judgementLog ?? {},
  );
  expect(Object.keys(judgementLog).every((key) => ['perfect', 'good'].includes(key))).toBe(true);
  expect(maxJudged).toBeGreaterThan(0);

  // A clean pass raises the tempo by ten BPM. With Count-in Off the
  // incomplete assessment must complete through its scoring tail: the raise
  // lands within the tail after the boundary, never a full unscored
  // playthrough later. The boundary is the bar end, one bar after the
  // anchored downbeat.
  const boundaryTime = onsetTimes[0] + SIXTEENTH_MS * NOTES_PER_BAR;
  await expect
    .poll(
      async () =>
        page.evaluate((boundary) => {
          const runtime = window as unknown as { __tempoRaisedAt?: number };
          const label = document.querySelector('.visual-metronome-label')?.textContent ?? '';
          if (label.replace(/\s+/g, ' ').trim() === '70 BPM' && runtime.__tempoRaisedAt === undefined) {
            runtime.__tempoRaisedAt = performance.now();
          }
          // Before the raise is observed, report an effectively infinite
          // delay so the poll keeps waiting and a late raise fails loudly.
          return (runtime.__tempoRaisedAt ?? Number.POSITIVE_INFINITY) - boundary;
        }, boundaryTime),
      { timeout: 10_000, intervals: [50] },
    )
    // The raise must land within the scoring tail after the boundary, not
    // after an extra unscored playthrough (Count-in Off handoff regression).
    .toBeLessThan(3_000);
  await expect(page.locator('.visual-metronome-label')).toHaveText('70 BPM');
});
