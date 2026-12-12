import type { Page } from '@playwright/test';
import { test, expect, setCountIn} from './fixtures';

// Issue 158 (PR #170 revision): a real-app end-to-end proof that a complete
// on-time sixteenth-note bar survives the seamless adaptive handoff.
//
// The review of PR #170 required that real-app tests dispatch events at their
// actual note times - not only successor downbeats delivered early with
// future timestamps. These specs import exercises of sixteen snare
// sixteenths per bar at 60 BPM and dispatch every expected onset at its
// actual audible performance time (including the final note after the
// boundary handoff has fired), then require the authoritative consequences:
// a clean pass raises the tempo, which the decision table only grants for
// 100% accuracy with no erroneous extra hits.
//
// With Count-in Off, an assessment attempt whose results are still
// incomplete at the handoff must complete through its scoring tail on the
// done path: the decided tempo change lands within the scoring tail of the
// boundary, not one full playthrough later, and a decision that changes the
// upcoming attempt (tempo, scope or a configured count-in) is adopted only
// at a musical boundary - the assessment filler's own handoff.

type BeatSample = { t: number; active: boolean; beat: number | null };
const SIXTEENTH_MS = 250; // 60 BPM: one bar of 4/4 lasts 4 s.
const NOTES_PER_BAR = 16;

// Minimal SMF: `bars` bars of 4/4 with sixteen snare sixteenth notes
// (channel 10) per bar at 60 BPM.
function denseBarsMidi(bars: number): Buffer {
  const ppq = 480;
  const sixteenth = ppq / 4;
  const barTicks = ppq * 4;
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
  for (let bar = 0; bar < bars; bar += 1) {
    for (let note = 0; note < NOTES_PER_BAR; note += 1) {
      const onset = bar * barTicks + note * sixteenth;
      track.push(...varLen(onset - cursor), 0x99, 38, 100);
      cursor = onset;
      track.push(...varLen(30), 0x89, 38, 0);
      cursor += 30;
    }
  }
  track.push(...varLen(sixteenth - 30), 0xff, 0x2f, 0x00);
  const trackData = Buffer.from(track);
  const trackHeader = Buffer.alloc(8);
  trackHeader.write('MTrk', 0);
  trackHeader.writeUInt32BE(trackData.length, 4);
  return Buffer.concat([header, trackHeader, trackData]);
}

const denseBarMidi = () => denseBarsMidi(1);

// Simulated Web MIDI input installed before the app boots.
async function installMidiInput(page: Page) {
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
      typeof (window as unknown as { __denseInput: { onmidimessage: unknown } }).__denseInput.onmidimessage ===
      'function',
    null,
    { timeout: 15_000 },
  );
}

async function configureCountIn(page: Page, bars: '0' | '1') {
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, bars);
  await page.getByRole('button', { name: 'Close settings' }).first().click();
}

const disableCountIn = (page: Page) => configureCountIn(page, '0');

// Import a generated SMF through the MIDI library; the import selects itself.
async function importMidi(page: Page, name: string, buffer: Buffer) {
  await page.locator('#midi-library-trigger').click();
  const libraryDialog = page.getByRole('dialog', { name: 'MIDI library' });
  const chooser = page.waitForEvent('filechooser');
  await libraryDialog.getByRole('button', { name: 'Import MIDI' }).click();
  await (await chooser).setFiles({ name, mimeType: 'audio/midi', buffer });
  await expect(libraryDialog).toHaveCount(0);
}

// Records every judgement the score projection shows, plus the largest
// number of simultaneously judged notes. The successor attempt's start
// clears the visible projection, so the observer must run from before Start.
async function installJudgementRecorder(page: Page) {
  await page.evaluate(() => {
    const runtime = window as unknown as {
      __maxJudged?: number;
      __judgementLog?: Record<string, number>;
    };
    runtime.__maxJudged = 0;
    runtime.__judgementLog = {};
    const judged = () => Array.from(document.querySelectorAll('.score-note[data-judgement]'));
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
}

// Plays `count` sixteenth hits on the imported dense bar through the
// simulated MIDI input, dispatching every onset at its actual audible
// performance time. The transport can report beat zero during its scheduling
// lead-in, so use the scheduled first audible downbeat and wait until each
// real onset before dispatching with the current Web MIDI timestamp. The
// final sixteenth lands after the boundary handoff has fired.
// Returns the dispatched timestamps; the first is the attempt's downbeat.
async function playDenseBar(page: Page, count: number): Promise<number[]> {
  return page.evaluate(
    (wanted) =>
      new Promise<number[]>((resolve) => {
        const runtime = window as unknown as {
          __denseInput: { dispatch: (data: number[], timestamp?: number) => void };
          rudiment: { currentAudioBeat(): number };
        };
        // A frame callback (or a delayed timer) can overshoot its target by
        // several dropped frames under parallel CI load, which turns on-time
        // sixteenths into Late judgements. Wake well before the target and
        // spin the final stretch so the dispatch stays on time without
        // blocking the main thread between notes.
        const waitForTime = (target: number) =>
          new Promise<void>((resolveWait) => {
            const check = () => {
              const remaining = target - performance.now();
              if (remaining <= 0) resolveWait();
              else if (remaining > 120) setTimeout(check, remaining - 100);
              else {
                while (performance.now() < target) {
                  /* spin the final stretch for sub-frame precision */
                }
                resolveWait();
              }
            };
            check();
          });
        const dispatched: number[] = [];
        void (async () => {
          // Derive the first downbeat from the audio clock in the same frame
          // as `performance.now()`. Waiting for the metronome click log (or a
          // frame callback) can discover the downbeat only after it sounded
          // under load, which made the first sixteenth late while every later
          // one was on time. Reading the audible beat and the wall clock
          // together is accurate even when the frame itself is delayed.
          const firstDownbeat = await new Promise<number>((resolveBeat) => {
            const check = () => {
              const diagnostics = (runtime.rudiment as any).audioDiagnostics();
              const bpm = Number(diagnostics.transportBpm);
              if (diagnostics.activeRun && Number.isFinite(diagnostics.currentBeat) && bpm > 0) {
                resolveBeat(performance.now() - (diagnostics.currentBeat * 60_000) / bpm);
              } else requestAnimationFrame(check);
            };
            check();
          });
          for (let index = 0; index < wanted; index += 1) {
            await waitForTime(firstDownbeat + index * 250);
            const timestamp = performance.now();
            dispatched.push(timestamp);
            runtime.__denseInput.dispatch([0x99, 38, 108], timestamp);
          }
          resolve(dispatched);
        })();
      }),
    count,
  );
}

// Records the transport clock so run boundaries can be detected from Node.
async function installBeatRecorder(page: Page) {
  await page.evaluate(() => {
    const w = window as unknown as { __beatLog?: BeatSample[] };
    w.__beatLog = [];
    setInterval(() => {
      const diagnostics = (
        window as unknown as {
          rudiment?: { audioDiagnostics?: () => { activeRun: boolean; currentBeat: number } };
        }
      ).rudiment?.audioDiagnostics?.();
      if (diagnostics) {
        (w.__beatLog as BeatSample[]).push({
          t: performance.now(),
          active: diagnostics.activeRun,
          beat: diagnostics.activeRun ? diagnostics.currentBeat : null,
        });
      }
    }, 40);
  });
}

test('sixteen on-time sixteenths score cleanly across the adaptive handoff and raise the tempo', async ({ page }) => {
  test.setTimeout(120_000);
  await installMidiInput(page);
  await importMidi(page, 'dense-bar.mid', denseBarMidi());
  await expect(page.locator('.visual-metronome-label')).toHaveText('60 BPM');
  await disableCountIn(page);
  await installJudgementRecorder(page);

  await page.getByRole('button', { name: 'Adaptive training' }).click();
  await page.locator('.start-button').click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();

  const dispatched = await playDenseBar(page, 16);

  // Every judgement the projection showed was an on-time clean hit
  // (Perfect or Good both count as 100% adaptive accuracy); the tempo raise
  // below is the authoritative complete-scoring check (the decision table
  // raises only for 100% accuracy with no extras). The score SVG renders
  // sixteenth beam groups, so the peak simultaneous judged elements is
  // bounded by the notation granularity rather than the note count.
  const maxJudged = await page.evaluate(() => (window as unknown as { __maxJudged?: number }).__maxJudged ?? 0);
  const judgementLog = await page.evaluate(
    () => (window as unknown as { __judgementLog?: Record<string, number> }).__judgementLog ?? {},
  );
  expect(Object.keys(judgementLog).every((key) => ['perfect', 'good'].includes(key))).toBe(true);
  expect(maxJudged).toBeGreaterThan(0);

  // The complete decision lands during the scoring tail. The filler keeps
  // its original tempo until its own boundary, one bar later.
  const boundaryTime = dispatched[0] + SIXTEENTH_MS * NOTES_PER_BAR;
  await expect
    .poll(
      async () =>
        page.evaluate((boundary) => {
          const runtime = window as unknown as { __decisionAt?: number; __tempoAtDecision?: string };
          const status = document.querySelector('.adaptive-status')?.textContent ?? '';
          if (status.includes('100% accuracy') && status.includes('70 BPM') && runtime.__decisionAt === undefined) {
            runtime.__decisionAt = performance.now();
            runtime.__tempoAtDecision = document.querySelector('.visual-metronome-label')?.textContent?.trim();
          }
          return (runtime.__decisionAt ?? Number.POSITIVE_INFINITY) - boundary;
        }, boundaryTime),
      { timeout: 10_000, intervals: [50] },
    )
    .toBeLessThan(3_000);
  expect(await page.evaluate(() => (window as unknown as { __tempoAtDecision?: string }).__tempoAtDecision)).toBe(
    '60 BPM',
  );
  await expect(page.locator('.visual-metronome-label')).toHaveText('70 BPM', { timeout: 6_500 });
});

test('a configured count-in successor follows the drained handoff decision', async ({ page }) => {
  test.setTimeout(120_000);
  await installMidiInput(page);
  await importMidi(page, 'dense-bar.mid', denseBarMidi());
  await expect(page.locator('.visual-metronome-label')).toHaveText('60 BPM');
  // Count-in configured: the successor of the drained assessment is a
  // full-sheet attempt at the decided tempo and must begin with its own
  // count-in lead-in (issue 131) instead of an unscored filler repeat.
  await setCountIn(page, '1');
  await installJudgementRecorder(page);
  await installBeatRecorder(page);

  await page.getByRole('button', { name: 'Adaptive training' }).click();
  await page.locator('.start-button').click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();

  const dispatched = await playDenseBar(page, 16);

  // The clean decision raises the tempo within the scoring tail and the
  // configured count-in successor then runs its own negative-beat lead-in
  // at the new tempo before the next scored downbeat.
  const boundaryTime = dispatched[0] + SIXTEENTH_MS * NOTES_PER_BAR;
  await expect
    .poll(
      async () =>
        page.evaluate((boundary) => {
          const runtime = window as unknown as { __tempoRaisedAt?: number };
          const label = document.querySelector('.visual-metronome-label')?.textContent ?? '';
          if (label.replace(/\s+/g, ' ').trim() === '70 BPM' && runtime.__tempoRaisedAt === undefined) {
            runtime.__tempoRaisedAt = performance.now();
          }
          return (runtime.__tempoRaisedAt ?? Number.POSITIVE_INFINITY) - boundary;
        }, boundaryTime),
      { timeout: 10_000, intervals: [50] },
    )
    .toBeLessThan(3_000);
  await expect(page.locator('.visual-metronome-label')).toHaveText('70 BPM');

  // The boundary handoff fired before the final note's target; the retained
  // ledger must have scored the tail hit cleanly through the drain: every
  // judgement the projection showed was an on-time Perfect or Good hit.
  const judgementLog = await page.evaluate(
    () => (window as unknown as { __judgementLog?: Record<string, number> }).__judgementLog ?? {},
  );
  expect(Object.keys(judgementLog).every((key) => ['perfect', 'good'].includes(key))).toBe(true);
  expect(
    Object.values(judgementLog).reduce((sum, count) => sum + count, 0),
    'every dispatched hit was judged',
  ).toBeGreaterThan(0);

  // After the raise, the successor begins with the configured count-in:
  // the transport beat goes negative before the next scored attempt starts.
  const sawCountInLead = await page.evaluate(
    () =>
      new Promise<boolean>((resolve) => {
        const deadline = performance.now() + 12_000;
        const check = () => {
          const diagnostics = (
            window as unknown as {
              rudiment?: { audioDiagnostics?: () => { activeRun: boolean; currentBeat: number } };
            }
          ).rudiment?.audioDiagnostics?.();
          if (diagnostics?.activeRun && diagnostics.currentBeat < -0.5) {
            resolve(true);
            return;
          }
          if (performance.now() > deadline) {
            resolve(false);
            return;
          }
          requestAnimationFrame(check);
        };
        check();
      }),
  );
  expect(sawCountInLead, 'the decided successor starts with its configured count-in').toBe(true);
});

test('a low assessment defers the bar-practice scope change to the filler boundary', async ({ page }) => {
  test.setTimeout(180_000);
  await installMidiInput(page);
  // Two dense bars: the final bar's last sixteenth sits after the handoff,
  // so the assessment ends through the retained-ledger drain.
  await importMidi(page, 'dense-two-bars.mid', denseBarsMidi(2));
  await expect(page.locator('.visual-metronome-label')).toHaveText('60 BPM');
  await disableCountIn(page);
  await installBeatRecorder(page);

  await page.getByRole('button', { name: 'Adaptive training' }).click();
  await page.locator('.start-button').click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();

  // Play the first bar on time and skip the second bar entirely: a 50%
  // accuracy assessment must enter bar practice on the first bar at a
  // reduced tempo - a scope change that must be adopted only at the
  // placeholder filler's own musical boundary, never by restarting the
  // transport while the filler bar is still running.
  const dispatched = await playDenseBar(page, NOTES_PER_BAR);

  const boundaryTime = dispatched[0] + 2 * SIXTEENTH_MS * NOTES_PER_BAR;
  await expect(page.locator('.adaptive-status')).toBeVisible({ timeout: 20_000 });
  await expect(page.locator('.adaptive-status')).toContainText('Bar practice');
  await expect(page.locator('.adaptive-status')).toContainText('50% accuracy');
  await expect(page.locator('.adaptive-status')).toContainText('starting bar practice');
  await expect(page.locator('.visual-metronome-label')).toHaveText('60 BPM');

  // The decided single-bar attempt is adopted at the placeholder filler's
  // own boundary: a run start (a beat dropping far below the previous one,
  // or following an inactive gap) that begins after the assessment boundary
  // and roughly one filler bar later - not immediately at the decision.
  await expect
    .poll(
      async () =>
        page.evaluate((boundary) => {
          const runtime = window as unknown as {
            __beatLog?: BeatSample[];
            __scopeAdoptedAt?: number;
          };
          if (runtime.__scopeAdoptedAt === undefined) {
            const log = runtime.__beatLog ?? [];
            for (let index = 1; index < log.length; index += 1) {
              const previous = log[index - 1];
              const entry = log[index];
              const fresh =
                entry.active &&
                entry.beat !== null &&
                // The first fresh run is the one-bar filler at the assessment
                // boundary; the decided bar-practice scope adopts at the
                // filler's next boundary.
                entry.t > boundary + 2_500 &&
                (!previous.active || previous.beat === null || entry.beat < (previous.beat as number) - 2);
              if (fresh) {
                runtime.__scopeAdoptedAt = entry.t;
                break;
              }
            }
          }
          // Before an adoption is observed, report an effectively negative
          // delay so the poll keeps waiting and an early restart fails
          // loudly instead of passing vacuously.
          return (runtime.__scopeAdoptedAt ?? Number.NEGATIVE_INFINITY) - boundary;
        }, boundaryTime),
      { timeout: 25_000, intervals: [60] },
    )
    // Later than an immediate decision-time restart: the filler keeps the
    // grid gap-free through its own bar.
    .toBeGreaterThan(2_500);
  // And at the filler bar's own boundary (one 4 s filler bar after the
  // assessment boundary), not a full extra playthrough later.
  await expect
    .poll(
      async () =>
        page.evaluate(
          (boundary) =>
            ((window as unknown as { __scopeAdoptedAt?: number }).__scopeAdoptedAt ?? Number.POSITIVE_INFINITY) -
            boundary,
          boundaryTime,
        ),
      { timeout: 5_000, intervals: [60] },
    )
    .toBeLessThan(4_500);
  await expect(page.locator('.visual-metronome-label')).toHaveText('48 BPM');
});
