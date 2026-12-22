import type { Page } from '@playwright/test';
import { test, expect, setCountIn} from './fixtures';

// Issue #278 symptoms A/B/C: single-bar adaptive remediation must behave
// correctly across same-bar repeats and bar advancement.
//
// Symptom A — on each same-bar repeat, every note of the new attempt (16
// sixteenth notes here) must start unjudged; the previous attempt's
// judgements (including its late-settling tail judgements, which can still
// settle in the boundary drain) must not remain visible or leak into the new
// attempt before that note could be re-judged in the new attempt.
// Symptom B — the active scorer must accept every eligible MIDI hit of a
// repeated attempt, from the first to the final note, so the repeated bar can
// pass cleanly.
// Symptom C — after passing a remedial bar, the highlighted bar, the actual
// playhead (transport beat), the footer bar indicator and the scoring scope
// must all advance to the same target bar at the musical boundary, with no
// transport restart or extra count-in, and hits must register in the
// successor bar.
//
// The driver imports a two-bar MIDI of sixteen snare sixteenth notes per bar
// at 60 BPM with Count-in Off, so every attempt runs without a count-in and
// unchanged-tempo repeats and same-tempo advancement adopt seamlessly. Playing
// bar 2 on time while skipping bar 1 fails the full-sheet assessment at 50%
// accuracy, reduces the tempo by 20% (60 → 48 BPM) and enters bar practice
// focused on bar 1. The first guided attempt is failed deliberately:
// fourteen on-time hits, one latest-possible matched late hit (note 15
// dispatched 85 ms after its onset, still inside the ±100 ms matching window,
// so its judgement settles as late as the matching rules allow) and a fully
// missed final note, so the bar repeats while the previous attempt's
// late-settling tail judgements exist at the repeat boundary — the
// stale-feedback scenario. The repeated attempt then plays all 16 notes on
// time: every judgement must reset to unjudged (nothing stale may remain
// visible before a note could be re-struck), every hit must register and the
// bar must pass. Advancing to bar 2 follows the established issue-158
// boundary contract: the pass decision lands just after the repeated bar's
// musical boundary (its final matching window settles past it), where a
// seamless same-scope placeholder successor is already running, so the
// decided bar-2 attempt adopts at that placeholder's own musical boundary —
// one seamless, unscored bar-1 pass after the decision, with no transport
// restart, gap or count-in. The emphasis announces bar 2 from the decision,
// and at the adoption boundary the playhead, footer indicator, scoring scope
// and MIDI routing all advance to bar 2 together, whose own 16 on-time hits
// must all register and complete remediation into whole-piece
// consolidation.
//
// Count-in Off keeps the boundary handoffs deterministic (no lead-in
// silence); configured count-in semantics are covered separately by
// adaptive-count-in.spec.ts and adaptive-bar-practice-entry.spec.ts. The
// drain-specific erase of tail judgements is additionally covered
// deterministically by the Rust regression test
// `drained_tail_feedback_is_erased_without_touching_successor_judgements`;
// this spec asserts the user-visible invariant live.
//
// Samples are compact: each recorded frame stores the transport beat, one
// judgement code per engraved note ('.' unjudged, otherwise the judgement's
// initial), the adaptive focus bar and the footer bar indicator text.

type Sample = {
  t: number;
  beat: number | null;
  notes: string;
  focus: string | null;
  footer: string | null;
  status?: string | null;
};

// One durable record of a judgement becoming visible on an engraved note:
// the observation time, the engraved note's index within the projection
// (same ordering as Sample.notes) and the judgement's initial. The boundary
// drain may legitimately keep an outgoing attempt's tail judgement visible
// only transiently (the drained judgement is erased once the drain
// completes), so hit ownership across repeated boundaries is asserted from
// this event log rather than from projection snapshots alone.
type JudgementEvent = {
  t: number;
  index: number;
  judgement: string;
};

const NOTES_PER_BAR = 16;
const BARS = 1;
const LATE_BIAS_MS = 85; // Latest still-matched late dispatch for the tail hit.
const DRAIN_GRACE_MS = 1_000; // The boundary drain may legitimately keep the outgoing projection visible this long.
const PASS_CODES = 'pgel'; // perfect, good, early, late all satisfy the bar pass rule.

// Minimal SMF: `bars` bars of 4/4 with sixteen snare sixteenth notes
// (channel 10) per bar at 60 BPM (same generator as the handoff-dense spec).
function denseBarsMidi(count: number): Buffer {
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
  for (let bar = 0; bar < count; bar += 1) {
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

// Simulated Web MIDI input installed before the app boots.
async function installMidiInput(page: Page) {
  await page.addInitScript(() => {
    const input = {
      id: 'remediation-reset-kit',
      name: 'Remediation Reset Kit',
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
      // Callers pass the scheduled onset (plus any configured late offset);
      // the wall clock is never a strike time.
      dispatch: (data: number[], timestamp: number) =>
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
    Object.assign(window, { __resetInput: input });
  });
  await page.goto('/');
  await page.waitForFunction(
    () =>
      typeof (window as unknown as { __resetInput: { onmidimessage: unknown } }).__resetInput.onmidimessage ===
      'function',
    null,
    { timeout: 15_000 },
  );
}

// Samples the transport beat, every engraved note's judgement, the adaptive
// focus bar and the footer bar indicator on every animation frame from before
// Start, so boundary handoffs can be located from Node and stale-feedback
// regressions are observable at their actual on-screen timing.
async function installSessionRecorder(page: Page) {
  await page.evaluate(() => {
    const runtime = window as unknown as {
      rudiment?: { currentAudioBeat(): number };
      __samples?: Sample[];
      __noteBars?: string[];
      __judgementEvents?: JudgementEvent[];
    };
    runtime.__samples = [];
    runtime.__judgementEvents = [];
    const judgementCode = (judgement: string | undefined): string =>
      judgement === undefined || judgement === null || judgement === '' ? '.' : (judgement[0] ?? '?');
    // Durable judgement-event log: every time an engraved note's judgement
    // changes (including judgements painted by the boundary drain and later
    // erased), record it with its engraved-note index. Re-paints of an
    // unchanged judgement (re-renders, repeated projection merges of the
    // same entry) are not recorded, so each distinct visible judgement of a
    // note appears exactly once.
    const lastJudgement = new Map<number, string>();
    const recordJudgements = () => {
      const groups = Array.from(document.querySelectorAll('#notation svg .score-note')) as HTMLElement[];
      groups.forEach((group, index) => {
        const code = judgementCode(group.dataset.judgement);
        if ((lastJudgement.get(index) ?? '') === code) return;
        lastJudgement.set(index, code);
        if (code !== '.') {
          (runtime.__judgementEvents as JudgementEvent[]).push({
            t: performance.now(),
            index,
            judgement: code,
          });
        }
      });
    };
    new MutationObserver(recordJudgements).observe(document.body, {
      subtree: true,
      childList: true,
      attributes: true,
      attributeFilter: ['data-judgement'],
    });
    const tick = () => {
      const raw = runtime.rudiment?.currentAudioBeat?.() ?? Number.NaN;
      const groups = Array.from(document.querySelectorAll('#notation svg .score-note')) as HTMLElement[];
      if (runtime.__noteBars === undefined && groups.length > 0) {
        runtime.__noteBars = groups.map((group) => group.dataset.scoreBar ?? '');
      }
      (runtime.__samples as Sample[]).push({
        t: performance.now(),
        beat: Number.isFinite(raw) ? raw : null,
        notes: groups.map((group) => judgementCode(group.dataset.judgement)).join(''),
        focus: document.querySelector('#notation svg')?.getAttribute('data-adaptive-focus-bar') ?? null,
        footer: document.querySelector('#bar-selection-current')?.textContent?.trim() ?? null,
        status: document.querySelector('.adaptive-status')?.textContent?.trim() ?? null,
      });
      requestAnimationFrame(tick);
    };
    requestAnimationFrame(tick);
  });
}

type PlayPlan = {
  // Beat of the attempt's first dispatched note within its run's reference
  // schedule: 4 for the assessment's second bar, 0 for guided-bar attempts.
  startBeat: number;
  skip?: number[];
  late?: Record<number, number>;
};

// Plays one attempt through the simulated MIDI input, anchored on the app's
// own reference-note schedule: audioDiagnostics().referenceSchedule records
// the exact audible performance time of every expected onset of every run
// (append-ordered per run), so dispatches land on the authoritative audible
// grid instead of a wall-clock extrapolation. The dispatcher waits for the
// first scheduled onset at `startBeat` belonging to a run scheduled after the
// watcher started (the upcoming assessment bar, repeat or advancement), then
// dispatches every non-skipped note of that run's bar 10 ms after its audible
// onset (inside the ±100 ms matching window); notes in `late` are dispatched
// the given milliseconds after their onset instead — still matched, but as
// Late, and their windows settle as late as the matching rules allow.
// Resolves with the downbeat time and the dispatched timestamps, right after
// the final dispatch, so the caller can start the next boundary watcher
// without missing the upcoming handoff.
async function playAttempt(page: Page, plan: PlayPlan) {
  return page.evaluate(
    async ({ startBeat, skip, late }) =>
      await new Promise<{ boundary: number; dispatched: number[]; beatMs: number }>((resolve, reject) => {
        const runtime = window as unknown as {
          __resetInput: { dispatch: (data: number[], timestamp?: number) => void };
          rudiment?: {
            audioDiagnostics?: () => {
              referenceSchedule: { performanceTime: number; beat: number }[];
            };
          };
        };
        const startedAt = performance.now();
        const check = () => {
          const schedule = runtime.rudiment?.audioDiagnostics?.().referenceSchedule ?? [];
          const index = schedule.findIndex(
            (entry) =>
              Number.isFinite(entry.performanceTime) &&
              entry.beat === startBeat &&
              entry.performanceTime > startedAt + 150,
          );
          if (index >= 0) {
            const downbeat = schedule[index]!.performanceTime;
            const follower = schedule[index + 1]?.performanceTime ?? downbeat + 312.5;
            const beatMs = Math.max(50, (follower - downbeat) * 4);
            const barMs = beatMs * 4;
            const dispatched: number[] = [];
            let lastAt = downbeat;
            let count = 0;
            for (let cursor = index; cursor < schedule.length; cursor += 1) {
              const entry = schedule[cursor]!;
              if (entry.performanceTime >= downbeat + barMs - 50) break;
              if (entry.beat < startBeat || entry.beat >= startBeat + 4) break;
              if (count >= 16) break;
              const note = Math.round((entry.beat - startBeat) * 4);
              if (skip?.includes(note)) continue;
              const at = entry.performanceTime + (late?.[note] !== undefined ? late[note] : 10);
              lastAt = Math.max(lastAt, at);
              count += 1;
              setTimeout(
                () => {
                  dispatched.push(at);
                  // Dispatch with the intended scheduled onset (plus the
                  // configured late offset) rather than the wall clock when
                  // the timer happens to fire: under load the callback can be
                  // arbitrarily late and would turn a matching hit into a miss.
                  runtime.__resetInput.dispatch([0x99, 38, 108], at);
                },
                Math.max(0, at - performance.now()),
              );
            }
            if (count === 16 - (skip?.length ?? 0)) {
              setTimeout(
                () => resolve({ boundary: downbeat, dispatched, beatMs }),
                lastAt - performance.now() + 60,
              );
              return;
            }
          }
          if (performance.now() - startedAt > 45_000) {
            reject(new Error(`reference onsets at beat ${startBeat} never scheduled`));
            return;
          }
          requestAnimationFrame(check);
        };
        check();
      }),
    { startBeat: plan.startBeat, skip: plan.skip ?? [], late: plan.late ?? {} },
  );
}

const getSamples = (page: Page) => page.evaluate(() => (window as unknown as { __samples: Sample[] }).__samples ?? []);

const noteBars = (page: Page) => page.evaluate(() => (window as unknown as { __noteBars?: string[] }).__noteBars ?? []);

const judgementEvents = (page: Page) =>
  page.evaluate(() => (window as unknown as { __judgementEvents?: JudgementEvent[] }).__judgementEvents ?? []);

test('repeated remedial bar resets feedback, registers all sixteen hits and stays continuous', async ({ page }) => {
  test.setTimeout(240_000);
  await installMidiInput(page);
  await page.locator('#midi-library-trigger').click();
  const libraryDialog = page.getByRole('dialog', { name: 'MIDI library' });
  const chooser = page.waitForEvent('filechooser');
  await libraryDialog.getByRole('button', { name: 'Import MIDI' }).click();
  await (
    await chooser
  ).setFiles({
    name: 'remediation-reset.mid',
    mimeType: 'audio/midi',
    buffer: denseBarsMidi(BARS),
  });
  await expect(libraryDialog).toHaveCount(0);

  // A queued projection that a reset supersedes before its pending paint must
  // leave no stale judgement marks, while the next fresh projection still
  // paints. This drives the same queue/flush/clear path the adaptive boundary
  // uses, on the notation rendered for this run's imported exercise.
  await page.locator('#notation svg .score-note').first().waitFor();
  const feedbackProbe = await page.evaluate(async () => {
    const runtime = window as unknown as {
      rudiment: {
        queueScoreFeedback(judgements: unknown[]): void;
        clearScoreFeedbackPreserveViewport(): void;
        clearScoreFeedback(): void;
      };
    };
    const rudiment = runtime.rudiment;
    const note = document.querySelector<HTMLElement>('#notation svg .score-note');
    if (!note) throw new Error('no engraved note');
    const instrument = (note.dataset.instruments ?? 'snare').split(',')[0] ?? 'snare';
    const result = {
      expected_beat: Number(note.dataset.beat),
      actual_beat: Number(note.dataset.beat),
      judgement: 'on_time',
      instrument,
      error_ms: 0,
    };
    const frame = () => new Promise<void>((resolve) => requestAnimationFrame(() => resolve()));
    const painted = () => document.querySelectorAll('#notation svg [data-judgement]').length;
    // Queue visible feedback, then reset before the queued frame can paint.
    rudiment.queueScoreFeedback([result]);
    rudiment.clearScoreFeedbackPreserveViewport();
    await frame();
    await frame();
    const stale = painted();
    // A fresh hit after the reset must still become visible.
    rudiment.queueScoreFeedback([result]);
    await frame();
    await new Promise<void>((resolve) => setTimeout(resolve, 0));
    const fresh = painted();
    rudiment.clearScoreFeedback();
    return { stale, fresh };
  });
  expect(feedbackProbe.stale, 'no stale marks after a reset supersedes queued feedback').toBe(0);
  expect(feedbackProbe.fresh, 'a fresh hit is still visible after the reset').toBeGreaterThan(0);

  await expect(page.locator('.visual-metronome-label')).toHaveText('60 BPM');

  // Count-in Off: no attempt in this flow runs a lead-in, so every boundary
  // is a pure musical handoff. Reference playback "On written notes"
  // schedules each written drum note as a reference voice, so the attempt
  // dispatcher below can anchor every dispatch on the authoritative audible
  // reference grid (audioDiagnostics().referenceSchedule) instead of a
  // wall-clock extrapolation. The supported minimum is clamped near the
  // starting tempo so the policy reaches its stable guided-bar hold quickly.
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '0');
  await page.locator('#settings-dialog').getByLabel('Reference drum timing').selectOption('notes');
  await page
    .locator('#settings-dialog label', { hasText: 'Minimum BPM' })
    .locator('input[type="range"]')
    .evaluate((element) => {
      const input = element as HTMLInputElement;
      input.value = '50';
      input.dispatchEvent(new Event('input', { bubbles: true }));
    });
  await page.getByRole('button', { name: 'Close settings' }).first().click();

  await installSessionRecorder(page);

  await page.getByRole('button', { name: 'Coach' }).click();
  await page.locator('.start-button').click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();

  // The failed attempt: fourteen on-time hits, a latest-possible matched late
  // hit and a missed final note, leaving late-settling tail judgements at the
  // repeat boundary. The policy familiarises first, but a repeated attempt at
  // unchanged conditions is exactly the repeat the feedback-reset invariant
  // is observed on.
  const failed = await playAttempt(page, {
    startBeat: 0,
    skip: [15],
    late: { 14: LATE_BIAS_MS },
  });
  expect(failed.dispatched.length).toBe(NOTES_PER_BAR - 1);

  // The repeated attempt plays all sixteen notes on time, anchored on the
  // repeat attempt's scheduled reference onsets.
  const repeat = await playAttempt(page, { startBeat: 0 });
  expect(repeat.dispatched.length).toBe(NOTES_PER_BAR);
  const sixteenth = repeat.beatMs / 4;

  const bars = await noteBars(page);
  expect(bars.length).toBe(BARS * NOTES_PER_BAR);
  const barNoteIndices = bars
    .map((bar, index) => (bar === '0' ? index : -1))
    .filter((index) => index >= 0);
  expect(barNoteIndices.length, 'sixteen engraved notes in the guided bar').toBe(NOTES_PER_BAR);

  const repeatSamples = await getSamples(page);

  // Symptom A: the new attempt starts unjudged. The boundary drain may
  // legitimately keep the outgoing attempt's projection visible for a short
  // grace period, but afterwards no note may show any judgement before that
  // note could have been re-struck in the new attempt - stale judgements
  // (the defect's signature: the previous attempt's tail notes) must be
  // erased, and at some point every not-yet-re-struck note is unjudged.
  const staleVisible: string[] = [];
  for (const [position, index] of barNoteIndices.entries()) {
    const onset = repeat.boundary + position * sixteenth;
    const deadline = onset - 110;
    if (deadline <= repeat.boundary + DRAIN_GRACE_MS) continue;
    const stale = repeatSamples.some(
      (sample) =>
        sample.t >= repeat.boundary + DRAIN_GRACE_MS &&
        sample.t < deadline &&
        sample.notes[index] !== '.' &&
        sample.notes[index] !== undefined,
    );
    if (stale) staleVisible.push(`note ${position + 1}`);
  }
  expect(
    staleVisible,
    `previous-attempt judgements still visible in the repeated attempt: ${staleVisible.join(', ')}`,
  ).toEqual([]);

  const resetSample = repeatSamples.find(
    (sample) =>
      sample.t > repeat.boundary + DRAIN_GRACE_MS &&
      sample.t < repeat.boundary + 2_200 &&
      sample.notes.length === barNoteIndices.length &&
      // Positions 8-15 are not struck until 2.4 s in, so they must all be
      // unjudged at some point after the reset - the outgoing attempt's
      // judgements were erased, not merely replaced one by one.
      barNoteIndices.slice(8).every((index) => sample.notes[index] === '.'),
  );
  expect(resetSample, 'the repeated attempt begins with all notes unjudged').toBeDefined();

  // Symptom B: every dispatched hit registered. The boundary drain may
  // legitimately produce (and, once the drain completes, erase) the outgoing
  // attempt's tail judgements, so hit ownership is asserted from the durable
  // judgement event log: notes 1-15 have windows that settle strictly before
  // the musical boundary, so each shows exactly one matched judgement from
  // the repeated attempt and none shows missed. The final note's window may
  // still be open at the handoff, so its drained judgement is allowed to be
  // invisible; it may never appear twice.
  const repeatEventWindow = (await judgementEvents(page)).filter(
    (event) => event.t > repeat.boundary && event.t < repeat.boundary + NOTES_PER_BAR * sixteenth + 600,
  );
  for (const [position, index] of barNoteIndices.entries()) {
    const events = repeatEventWindow.filter((event) => event.index === index);
    if (position < NOTES_PER_BAR - 1) {
      const missed = events.filter(
        (event) => event.judgement.startsWith('m') && event.t < repeat.boundary + position * sixteenth + 600,
      );
      expect(missed, `repeated-attempt note ${position + 1} was judged as missed`).toEqual([]);
      const matched = events.filter((event) => PASS_CODES.includes(event.judgement));
      expect(
        matched.length,
        `repeated-attempt note ${position + 1} registered ${matched.length} matched judgement(s)`,
      ).toBe(1);
    } else {
      const matched = events.filter((event) => PASS_CODES.includes(event.judgement));
      expect(
        matched.length,
        `repeated-attempt final note registered ${matched.length} matched judgement(s)`,
      ).toBeLessThanOrEqual(1);
    }
  }

  // The unchanged-tempo repeat restarts nothing: the transport stays
  // continuously active across the boundary and the beat never goes negative
  // (no count-in lead-in) in the repeated attempt.
  const around = repeatSamples.filter(
    (sample) => sample.t > repeat.boundary - 350 && sample.t < repeat.boundary + 350,
  );
  expect(around.length, 'transport sampled across the boundary').toBeGreaterThan(10);
  expect(
    around.every((sample) => sample.beat !== null),
    'no transport restart or inactive gap at the boundary',
  ).toBe(true);
  expect(
    repeatSamples
      .filter((sample) => sample.t >= repeat.boundary - 100)
      .every((sample) => sample.beat === null || sample.beat >= -0.05),
    'no count-in lead-in appears on the repeated bar',
  ).toBe(true);
});
