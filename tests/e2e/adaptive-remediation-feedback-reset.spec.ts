import type { Page } from '@playwright/test';
import { test, expect } from './fixtures';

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
const BARS = 2;
const REMEDIATION_BPM = 48; // 50% accuracy: 20% reduction of 60 BPM.
const SIXTEENTH_MS = 60_000 / REMEDIATION_BPM / 4; // 312.5 ms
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
      await new Promise<{ boundary: number; dispatched: number[] }>((resolve, reject) => {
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
                  dispatched.push(performance.now());
                  runtime.__resetInput.dispatch([0x99, 38, 108], performance.now());
                },
                Math.max(0, at - performance.now()),
              );
            }
            if (count === 16 - (skip?.length ?? 0)) {
              setTimeout(() => resolve({ boundary: downbeat, dispatched }), lastAt - performance.now() + 60);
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

// Finds the observed session sample where the transport re-entered a fresh
// window at `origin`: the previous finite beat sat at the old window's end
// (wrap drop) or below the origin, and the beat now sits just inside the
// window. Used to locate run boundaries from recorded samples.
function findWindowStart(samples: Sample[], origin: number, afterT: number): Sample {
  let previousFinite: number | null = null;
  for (const sample of samples) {
    if (sample.beat === null) continue;
    if (sample.t > afterT && previousFinite !== null) {
      const fresh =
        (previousFinite < origin || previousFinite >= origin + 2.9) &&
        sample.beat >= origin - 0.05 &&
        sample.beat <= origin + 0.35;
      if (fresh) return sample;
    }
    previousFinite = sample.beat;
  }
  throw new Error(`no observed window start at origin ${origin} after ${afterT.toFixed(0)}`);
}

test('repeated remedial bar resets feedback, registers all sixteen hits and advances coherently', async ({ page }) => {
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
  await expect(page.locator('.visual-metronome-label')).toHaveText('60 BPM');

  // Count-in Off: no attempt in this flow runs a lead-in, so every boundary
  // is a pure musical handoff. Reference playback "On written notes"
  // schedules each written drum note as a reference voice, so the attempt
  // dispatcher below can anchor every dispatch on the authoritative audible
  // reference grid (audioDiagnostics().referenceSchedule) instead of a
  // wall-clock extrapolation.
  await page.getByRole('button', { name: 'Open settings' }).click();
  await page.locator('#settings-dialog').getByLabel('Count-in').selectOption('0');
  await page.locator('#settings-dialog').getByLabel('Reference drum timing').selectOption('notes');
  await page.getByRole('button', { name: 'Close settings' }).first().click();

  await installSessionRecorder(page);

  await page.getByRole('button', { name: 'Adaptive training' }).click();
  await page.locator('.start-button').click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();

  // Full-sheet assessment: bar 1 is skipped, bar 2 is played on time.
  const assessment = await playAttempt(page, { startBeat: 4 });
  expect(assessment.dispatched.length).toBe(NOTES_PER_BAR);

  // The failed guided attempt is planned before the entry boundary so its
  // dispatcher anchors on the first guided attempt's scheduled reference
  // onsets: fourteen on-time hits, a latest-possible matched late hit and a
  // missed final note fail the bar while leaving late-settling tail
  // judgements at the repeat boundary.
  const firstAttemptPlan = playAttempt(page, {
    startBeat: 0,
    skip: [15],
    late: { 14: LATE_BIAS_MS },
  });

  // 50% accuracy reduces the tempo by 20% to 48 BPM and enters bar practice
  // focused on bar 1 (the skipped bar).
  await expect(page.locator('.adaptive-status')).toContainText('starting bar practice', {
    timeout: 30_000,
  });
  await expect(page.locator('.visual-metronome-label')).toHaveText('48 BPM');

  const firstAttempt = await firstAttemptPlan;
  expect(firstAttempt.dispatched.length).toBe(NOTES_PER_BAR - 1);

  // The repeated attempt is pre-anchored before the repeat boundary so its
  // dispatcher waits for the repeat run's scheduled reference onsets (set up
  // at the failed attempt's handoff) and every dispatch lands inside the
  // matching window; creating it after the "repeating" status appears could
  // race the boundary and clamp the first dispatches late.
  const repeatPlan = playAttempt(page, { startBeat: 0 });

  const bars = await noteBars(page);
  expect(bars.length).toBe(BARS * NOTES_PER_BAR);
  const bar1NoteIndices = bars.map((bar, index) => (bar === '0' ? index : -1)).filter((index) => index >= 0);
  const bar2NoteIndices = bars.map((bar, index) => (bar === '1' ? index : -1)).filter((index) => index >= 0);
  expect(bar1NoteIndices.length, 'sixteen engraved notes in the guided bar').toBe(NOTES_PER_BAR);
  expect(bar2NoteIndices.length).toBe(NOTES_PER_BAR);

  const samplesAfterEntry = await getSamples(page);
  const entryWrap = findWindowStart(samplesAfterEntry, 0, firstAttempt.boundary - 2_000);

  // The guided bar is emphasised and the footer reports it, without a
  // count-in and with the transport on bar 1's window.
  const entryAgreement = samplesAfterEntry.filter(
    (sample) =>
      sample.t > entryWrap.t &&
      sample.t < entryWrap.t + 1_500 &&
      sample.focus === '0' &&
      (sample.footer ?? '').includes('BAR 1 / 2') &&
      sample.beat !== null &&
      sample.beat >= 0 &&
      sample.beat < 4,
  );
  expect(entryAgreement.length, 'entry emphasises bar 1 of 2 with the playhead on it').toBeGreaterThan(0);

  // Symptom B precondition: the failed attempt paints feedback — its
  // unplayed notes become missed while the playhead passes them.
  await expect
    .poll(
      async () => {
        const current = await getSamples(page);
        return current
          .filter((sample) => sample.t > firstAttempt.boundary && sample.t < firstAttempt.boundary + 4_400)
          .reduce((max, sample) => {
            const judged = Array.from(sample.notes).filter((code) => code !== '.').length;
            return Math.max(max, judged);
          }, 0);
      },
      { timeout: 15_000, intervals: [100] },
    )
    .toBeGreaterThan(NOTES_PER_BAR / 2);

  // The failed attempt repeats: "Bar 1: missed note — repeating at 48 BPM."
  await expect(page.locator('.adaptive-status')).toContainText('missed note — repeating at 48 BPM', {
    timeout: 20_000,
  });

  // The repeated attempt plays all sixteen notes on time, anchored on the
  // repeat attempt's scheduled reference onsets.
  const repeat = await repeatPlan;
  expect(repeat.dispatched.length).toBe(NOTES_PER_BAR);

  const repeatSamples = await getSamples(page);

  // Symptom A: the new attempt starts unjudged. The boundary drain may
  // legitimately keep the outgoing attempt's projection visible for a short
  // grace period, but afterwards no note may show any judgement before that
  // note could have been re-struck in the new attempt — stale judgements
  // (the defect's signature: the previous attempt's tail notes) must be
  // erased, and at some point every not-yet-re-struck note is unjudged.
  const staleVisible: string[] = [];
  for (const [position, index] of bar1NoteIndices.entries()) {
    const onset = repeat.boundary + position * SIXTEENTH_MS;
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
      sample.notes.length === bar1NoteIndices.length + bar2NoteIndices.length &&
      // Positions 8–15 are not struck until 2.5 s in, so they must all be
      // unjudged at some point after the reset — the outgoing attempt's
      // judgements were erased, not merely replaced one by one.
      bar1NoteIndices.slice(8).every((index) => sample.notes[index] === '.'),
  );
  expect(resetSample, 'the repeated attempt begins with all notes unjudged').toBeDefined();

  // Symptom B: every dispatched hit registered. The boundary drain may
  // legitimately produce (and, once the drain completes, erase) the
  // outgoing attempt's tail judgements — including the repeated attempt's
  // own final note, whose window is still open at the handoff (issue 158
  // ownership) — so a projection snapshot cannot durably observe the final
  // note's judgement. Assert hit ownership from the durable judgement event
  // log instead: after the drain settles, each of the sixteen notes shows
  // exactly one matched judgement from the repeated attempt and none shows
  // missed, and every matching judgement of the first fourteen notes (whose
  // windows all settled before the handoff) appears exactly once.
  // Notes 1–15 of the repeated attempt have windows that settle strictly
  // before the musical boundary, so their judgements are painted normally
  // and durably: exactly one matched judgement each, and none judged missed
  // before its own matching window could have closed. The final note's
  // window may still be open at the handoff; its judgement is then produced
  // by the boundary drain (issue 158 ownership) and erased in the same frame
  // it is painted (the symptom-A fix), so it may be invisible — its
  // registration is proven below by the pass decision, which the complete
  // post-drain summary only issues when every expected note of the bar was
  // matched (missed == 0 and matched == expected). Missed checks are scoped
  // to each note's own window so the placeholder successor's discarded
  // extra pass (which paints misses for the notes nobody plays) cannot be
  // confused with the repeated attempt's own results.
  const repeatEventWindow = (await judgementEvents(page)).filter(
    (event) => event.t > repeat.boundary && event.t < repeat.boundary + 5_500,
  );
  for (const [position, index] of bar1NoteIndices.entries()) {
    const events = repeatEventWindow.filter((event) => event.index === index);
    if (position < NOTES_PER_BAR - 1) {
      const missed = events.filter(
        (event) => event.judgement.startsWith('m') && event.t < repeat.boundary + position * SIXTEENTH_MS + 600,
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

  await expect(page.locator('.adaptive-status')).toContainText('Bar 1 passed — moving to bar 2', {
    timeout: 15_000,
  });

  // Symptom C: the next remedial bar's attempt adopts at the musical
  // boundary. The decided bar-2 attempt cannot launch into the boundary that
  // just passed: the pass decision lands just after it, where the seamless
  // same-scope placeholder successor (issue 158) is already playing one
  // unscored bar-1 pass, and the decided attempt adopts at that placeholder's
  // own boundary handoff. Wait for that pass to begin (the transport wraps
  // into the placeholder's window), so the dispatcher can only anchor on the
  // bar-2 attempt's own scheduled reference onsets, which are set up when the
  // placeholder's handoff launches the decided attempt. Bar 2's reference
  // onsets are logged at their absolute exercise beats (4–7.75), so the
  // dispatcher anchors on the successor's first downbeat at beat 4.
  await expect
    .poll(
      async () => {
        const current = await getSamples(page);
        return current.some(
          (sample) =>
            sample.t > repeat.boundary + 4_800 && sample.beat !== null && sample.beat < 0.5,
        );
      },
      { timeout: 15_000, intervals: [50] },
    )
    .toBe(true);

  const nextBarPlan = playAttempt(page, { startBeat: 4 });
  const nextBar = await nextBarPlan;
  expect(nextBar.dispatched.length).toBe(NOTES_PER_BAR);

  const advancedSamples = await getSamples(page);

  // Highlighted bar, footer indicator, playhead and scoring scope agree:
  // shortly after the adoption boundary the focus is on bar 2, the footer
  // reports bar 2 of 2 and the transport beat is inside bar 2's window.
  const advancedAgreement = advancedSamples.filter(
    (sample) =>
      sample.t > nextBar.boundary &&
      sample.t < nextBar.boundary + 2_000 &&
      sample.focus === '1' &&
      (sample.footer ?? '').includes('BAR 2 / 2') &&
      sample.beat !== null &&
      sample.beat >= 3.9 &&
      sample.beat < 5.5,
  );
  expect(advancedAgreement.length, 'highlight, footer and playhead advance together').toBeGreaterThan(0);
  const duringRepeat = advancedSamples.filter(
    (sample) =>
      sample.t > repeat.boundary + 500 &&
      sample.t < repeat.boundary + 4_500 &&
      sample.focus === '0' &&
      (sample.footer ?? '').includes('BAR 1 / 2'),
  );
  expect(duringRepeat.length, 'the repeated attempt is announced as bar 1 of 2').toBeGreaterThan(0);

  // Ordinary same-tempo repeats and advancement restart nothing: the
  // transport stays continuously active across both boundaries, and the beat
  // never goes negative anywhere in the flow (no extra count-in).
  for (const boundary of [repeat.boundary, nextBar.boundary]) {
    const around = advancedSamples.filter((sample) => sample.t > boundary - 350 && sample.t < boundary + 350);
    expect(around.length, 'transport sampled across the boundary').toBeGreaterThan(10);
    expect(
      around.every((sample) => sample.beat !== null),
      'no transport restart or inactive gap at the boundary',
    ).toBe(true);
  }
  expect(
    advancedSamples.every((sample) => sample.beat === null || sample.beat >= -0.05),
    'no count-in lead-in appears anywhere in the flow',
  ).toBe(true);

  // Same durable ownership proof for the successor bar: notes 1–15 show
  // exactly one matched judgement each (the repeated attempt's windows all
  // settled before the successor adopted, so no drained predecessor events
  // can appear here), none shows missed, and the final note's possibly
  // drained judgement is proven by the completion decision below, which the
  // complete summary only issues when every successor note was matched.
  const successorEvents = (await judgementEvents(page)).filter(
    (event) => event.t > nextBar.boundary && event.t < nextBar.boundary + 5_800,
  );
  for (const [position, index] of bar2NoteIndices.entries()) {
    const events = successorEvents.filter((event) => event.index === index);
    const missed = events.filter((event) => event.judgement.startsWith('m'));
    expect(missed, `successor-bar note ${position + 1} was judged as missed`).toEqual([]);
    const matched = events.filter((event) => PASS_CODES.includes(event.judgement));
    if (position < NOTES_PER_BAR - 1) {
      expect(
        matched.length,
        `successor-bar note ${position + 1} registered ${matched.length} matched judgement(s)`,
      ).toBe(1);
    } else {
      expect(
        matched.length,
        `successor-bar final note registered ${matched.length} matched judgement(s)`,
      ).toBeLessThanOrEqual(1);
    }
  }

  await expect(page.locator('.adaptive-status')).toContainText('All bars passed', {
    timeout: 15_000,
  });
});
