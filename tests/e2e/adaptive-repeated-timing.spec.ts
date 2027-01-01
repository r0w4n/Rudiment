import type { Page } from '@playwright/test';
import { fixedExerciseTest as test, startupTest, expect, selectDisplayMode, setCountIn } from './fixtures';
import { installMidiDrumInput } from './adaptive-input';

// Issue #677 (Coach C05b1): after two comparable passes the boundary result
// text names one repeated matched timing error with its source bar and one
// playable placement instruction. The proof drives real scripted MIDI hits on
// the authoritative audio clock through the actual attempt boundary, then
// reads the rendered `.coach-guidance` line in both score views.

// Straight snares in 4/4 at 120 BPM.
function snareMidi(bars: number, eighths = false): Buffer {
  const ppq = 480;
  const header = Buffer.alloc(14);
  header.write('MThd', 0);
  header.writeUInt32BE(6, 4);
  header.writeUInt16BE(0, 8);
  header.writeUInt16BE(1, 10);
  header.writeUInt16BE(ppq, 12);
  const halfBeat = [0x81, 0x70]; // 240 MIDI ticks in variable-length encoding
  const noteGate = eighths ? [120] : halfBeat;
  const track: number[] = [];
  track.push(0x00, 0xff, 0x51, 0x03, 0x07, 0xa1, 0x20); // 120 BPM
  track.push(0x00, 0xff, 0x58, 0x04, 0x04, 0x02, 0x18, 0x08); // 4/4
  for (let note = 0; note < (eighths ? 8 : 4) * bars; note += 1) {
    track.push(...(note === 0 ? [0] : noteGate), 0x99, 38, 100);
    track.push(...noteGate, 0x89, 38, 0);
  }
  track.push(...noteGate, 0xff, 0x2f, 0x00);
  const trackData = Buffer.from(track);
  const trackHeader = Buffer.alloc(8);
  trackHeader.write('MTrk', 0);
  trackHeader.writeUInt32BE(trackData.length, 4);
  return Buffer.concat([header, trackHeader, trackData]);
}

function fourBarPolyphonicMidi(duplicateSnare: boolean): Buffer {
  const ppq = 480;
  const header = Buffer.alloc(14);
  header.write('MThd', 0);
  header.writeUInt32BE(6, 4);
  header.writeUInt16BE(0, 8);
  header.writeUInt16BE(1, 10);
  header.writeUInt16BE(ppq, 12);
  const varLen = (value: number): number[] => {
    const bytes = [value & 0x7f];
    for (let rest = value >> 7; rest > 0; rest >>= 7) bytes.unshift((rest & 0x7f) | 0x80);
    return bytes;
  };
  // Two snares with different authored pitches plus a closed hat share bar 3
  // beat 3. The renderer must distinguish the selected second snare head from
  // both the first snare and the stable simultaneous hat.
  const events: { tick: number; order: number; bytes: number[] }[] = [];
  for (let beat = 0; beat < 16; beat += 1) {
    const notes = beat === 10 ? (duplicateSnare ? [38, 37, 42] : [38, 42]) : beat === 11 && !duplicateSnare ? [] : [38];
    for (const [index, note] of notes.entries()) {
      events.push({ tick: beat * ppq, order: index + 1, bytes: [0x99, note, 100] });
      events.push({ tick: beat * ppq + ppq / 2, order: 0, bytes: [0x89, note, 0] });
    }
  }
  events.sort((left, right) => left.tick - right.tick || left.order - right.order);
  const track: number[] = [0x00, 0xff, 0x51, 0x03, 0x07, 0xa1, 0x20, 0x00, 0xff, 0x58, 0x04, 0x04, 0x02, 0x18, 0x08];
  let previousTick = 0;
  for (const event of events) {
    track.push(...varLen(event.tick - previousTick), ...event.bytes);
    previousTick = event.tick;
  }
  track.push(...varLen(ppq / 2), 0xff, 0x2f, 0x00);
  const trackData = Buffer.from(track);
  const trackHeader = Buffer.alloc(8);
  trackHeader.write('MTrk', 0);
  trackHeader.writeUInt32BE(trackData.length, 4);
  return Buffer.concat([header, trackHeader, trackData]);
}

function fourBarMixedDrumMidi(): Buffer {
  const ppq = 480;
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
      bytes.unshift((rest % 0x80) | 0x80);
      rest = Math.floor(rest / 80);
    }
    return bytes;
  };
  const track: number[] = [
    0x00,
    0xff,
    0x51,
    0x03,
    0x07,
    0xa1,
    0x20, // 120 BPM
    0x00,
    0xff,
    0x58,
    0x04,
    0x04,
    0x02,
    0x18,
    0x08, // 4/4
  ];
  for (let note = 0; note < 16; note += 1) {
    const midiNote = note === 12 ? 36 : 38; // bar 4 beat 1 is the required kick
    track.push(...varLen(note === 0 ? 0 : ppq - 240), 0x99, midiNote, 100);
    track.push(...varLen(240), 0x89, midiNote, 0);
  }
  track.push(...varLen(240), 0xff, 0x2f, 0x00);
  const trackData = Buffer.from(track);
  const trackHeader = Buffer.alloc(8);
  trackHeader.write('MTrk', 0);
  trackHeader.writeUInt32BE(trackData.length, 4);
  return Buffer.concat([header, trackHeader, trackData]);
}

function fourBarKickHatMidi(bpm = 120): Buffer {
  const ppq = 480;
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
      bytes.unshift((rest % 0x80) | 0x80);
      rest = Math.floor(rest / 0x80);
    }
    return bytes;
  };
  const microsecondsPerBeat = Math.round(60_000_000 / bpm);
  const tempo = [
    0x51,
    0x03,
    (microsecondsPerBeat >> 16) & 0xff,
    (microsecondsPerBeat >> 8) & 0xff,
    microsecondsPerBeat & 0xff,
  ];
  const track: number[] = [0x00, 0xff, ...tempo, 0x00, 0xff, 0x58, 0x04, 0x04, 0x02, 0x18, 0x08];
  for (let beat = 0; beat < 16; beat += 1) {
    const midiNote = beat % 2 === 0 ? 36 : 42;
    track.push(...varLen(beat === 0 ? 0 : 240), 0x99, midiNote, 100);
    track.push(...varLen(240), 0x89, midiNote, 0);
  }
  track.push(...varLen(240), 0xff, 0x2f, 0x00);
  const trackData = Buffer.from(track);
  const trackHeader = Buffer.alloc(8);
  trackHeader.write('MTrk', 0);
  trackHeader.writeUInt32BE(trackData.length, 4);
  return Buffer.concat([header, trackHeader, trackData]);
}

async function importExercise(
  page: Page,
  mixedDrums = false,
  kickHatVoices = false,
  kickHatBpm = 120,
  polyphonic?: 'stable-hat' | 'duplicate-snare',
  snareBars = 4,
  eighths = false,
): Promise<void> {
  await page.locator('#midi-library-trigger').click();
  const library = page.getByRole('dialog', { name: 'Exercise library' });
  const chooser = page.waitForEvent('filechooser');
  await library.getByRole('button', { name: 'Import MIDI' }).click();
  await (
    await chooser
  ).setFiles({
    name: polyphonic
      ? 'four-bar-polyphonic.mid'
      : kickHatVoices
        ? 'four-bar-kick-hat.mid'
        : mixedDrums
          ? 'four-bar-mixed-drums.mid'
          : `snare-${snareBars}-bars.mid`,
    mimeType: 'audio/midi',
    buffer: polyphonic
      ? fourBarPolyphonicMidi(polyphonic === 'duplicate-snare')
      : kickHatVoices
        ? fourBarKickHatMidi(kickHatBpm)
        : mixedDrums
          ? fourBarMixedDrumMidi()
          : snareMidi(snareBars, eighths),
  });
  await expect(library).toHaveCount(0);
}

async function setMetronome(page: Page, enabled: boolean): Promise<void> {
  await page.locator('#visual-metronome').click();
  const checkbox = page.locator('#metronome-popover .metronome-enabled input');
  if (enabled) {
    await checkbox.check();
  } else {
    await checkbox.uncheck();
  }
  await page.locator('#metronome-popover .metronome-count-in select').evaluate((select) => {
    (select as HTMLSelectElement).value = '0';
    select.dispatchEvent(new Event('change', { bubbles: true }));
  });
  await page.getByLabel('Close metronome settings').click();
}

// Reference drums on written notes: the app schedules each expected note as
// an audible guide, and `audioDiagnostics().referenceSchedule` then exposes
// the exact `performanceTime` of every expected onset. The scripted driver
// anchors on those absolute times, so it neither drifts against the audio
// clock nor depends on the audible-beat axis that caps at the run's end.
// The reference drums are muted so the guide track is inaudible in the test.
async function enableWrittenNoteReference(page: Page): Promise<void> {
  await page.getByRole('button', { name: 'Open settings' }).click();
  const mode = page.getByLabel('Reference drum timing');
  await mode.selectOption('notes');
  await page.getByLabel('Drum volume').fill('0');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
}

type PassPlan = {
  noteCount?: number;
  lateBeats: number[];
  lateNoteIndices?: number[];
  earlyBeats?: number[];
  missedBeats?: number[];
  kickBeats?: number[];
};
type DriveReport = { delivered: number; consumed: number };

// C05b4 (#680): the selected repeated timing target is marked on the authored
// expected note in notation with a non-colour dashed ring and the accessible
// instruction. The marker must exist on exactly one note: the authored
// position the Rust target names, never the late strike, another late note,
// a simultaneous voice, or any other score note.
async function expectRepeatedTargetMarker(
  page: Page,
  expected: { bar: number; beat: number; instrument: string; authoredOrder: number; instruction: string },
): Promise<void> {
  const marker = page.locator(`.score-note[data-repeated-target="true"]`);
  await expect(marker).toHaveCount(1, { timeout: 15_000 });
  await expect(marker).toHaveAttribute('data-score-bar', String(expected.bar));
  await expect(marker).toHaveAttribute('data-target-instrument', expected.instrument);
  await expect(marker).toHaveAttribute('data-target-authored-order', String(expected.authoredOrder));
  await expect(
    marker.locator(`.vf-notehead[data-authored-order="${expected.authoredOrder}"] > .repeated-target-ring`),
  ).toHaveCount(1);
  // The authored notehead position within the bar, in integer micro-beats
  // from its source beat, matches the Rust target exactly.
  const withinBarMicroBeats = await marker.evaluate((group) => {
    const bar = Number((group as SVGElement).dataset.scoreBar);
    const beat = Number((group as SVGElement).dataset.beat);
    return { bar, beat, offsetMicro: Math.round((beat - bar * 4) * 1_000_000) };
  });
  expect(withinBarMicroBeats.bar).toBe(expected.bar);
  expect(withinBarMicroBeats.offsetMicro).toBe(Math.round((expected.beat - 1) * 1_000_000));
  // The ring is the non-colour cue and carries the accessible instruction.
  const ring = marker.locator('.repeated-target-ring');
  await expect(ring).toHaveCount(1);
  await expect(ring).toHaveAttribute('aria-label', expected.instruction);
  const geometry = await ring.evaluate((element) => {
    const ellipse = element as SVGEllipseElement;
    const cx = Number(ellipse.getAttribute('cx'));
    const cy = Number(ellipse.getAttribute('cy'));
    const rx = Number(ellipse.getAttribute('rx'));
    const ry = Number(ellipse.getAttribute('ry'));
    const head = ellipse.parentElement?.querySelector<SVGTextElement>(':scope > text');
    const bounds = head?.getBBox();
    const style = getComputedStyle(ellipse);
    return {
      cx,
      cy,
      rx,
      ry,
      headCx: bounds ? bounds.x + bounds.width / 2 : NaN,
      headCy: bounds ? bounds.y + bounds.height / 2 : NaN,
      visible: style.visibility !== 'hidden' && style.display !== 'none',
    };
  });
  expect(geometry.visible).toBe(true);
  expect(geometry.rx).toBeGreaterThan(0);
  expect(geometry.ry).toBeGreaterThan(0);
  expect(geometry.cx).toBeCloseTo(geometry.headCx, 3);
  expect(geometry.cy).toBeCloseTo(geometry.headCy, 3);
}

async function expectNoRepeatedTargetMarker(page: Page): Promise<void> {
  await expect(page.locator(`.score-note[data-repeated-target="true"]`)).toHaveCount(0);
  await expect(page.locator('.repeated-target-ring')).toHaveCount(0);
  await expect(page.locator('.highway-repeated-target')).toHaveCount(0);
}

async function expectHighwayTarget(page: Page, lane: string, position: number, instruction: string) {
  const ring = page.locator('.highway-repeated-target');
  await expect(ring).toHaveCount(1, { timeout: 15_000 });
  const note = page.locator(`.highway-note[data-lane="${lane}"][data-position="${position}"]`).filter({ has: ring });
  await expect(note).toHaveCount(1);
  await expect(note).toHaveAttribute('aria-label', new RegExp(instruction.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')));
  const geometry = await note.evaluate((group) => {
    const body = group.querySelector('rect')!.getBoundingClientRect();
    const ring = group.querySelector('.highway-repeated-target')!.getBoundingClientRect();
    const lane = group
      .closest('svg')!
      .querySelector(`.highway-lane[data-lane="${group.getAttribute('data-lane')}"]`)!
      .getBoundingClientRect();
    return {
      width: ring.width,
      height: ring.height,
      xError: ring.left + ring.width / 2 - (body.left + body.width / 2),
      yError: ring.top + ring.height / 2 - (lane.top + lane.height / 2),
    };
  });
  expect(geometry.width).toBeGreaterThan(0);
  expect(geometry.height).toBeGreaterThan(0);
  expect(geometry.xError).toBeCloseTo(0, 1);
  expect(geometry.yError).toBeCloseTo(0, 1);
}

// Drives whole passes of scripted MIDI snare hits against the app's own
// reference schedule. `audioDiagnostics().referenceSchedule` exposes the
// exact `performanceTime` at which the transport expects each required
// note. The schedule may be recorded before cold-start output correlation
// corrects the run origin, so the driver waits for that correction and
// re-anchors each pass before dispatching. The log refills on every launch (16 notes per pass),
// so the driver snapshots any unseen entries each frame, sorts them, and
// dispatches each once with its intended event timestamp: on-time beats at
// onset, planned late beats 85 ms later — within the 100 ms match window but
// outside the 60 ms Good band. The fake port may deliver after that timestamp
// if a runner frame is delayed; that does not change the timestamp scored.
async function drivePasses(
  page: Page,
  { passes, plans, beatsPerPass = 16 }: { passes: number; plans: PassPlan[]; beatsPerPass?: number },
): Promise<DriveReport> {
  return page.evaluate(
    async ({ passes, plans, beatsPerPass }) => {
      const runtime = window as unknown as {
        rudiment: {
          audioDiagnostics(): any;
          selectedMidiInputId(): string | null;
        };
        __repeatedTimingMidiInputAccess: {
          inputs: Map<string, { dispatch(data: number[], timestamp?: number): void }>;
        };
      };
      const app = runtime.rudiment;
      const inputAccess = runtime.__repeatedTimingMidiInputAccess;
      const raf = () => new Promise<void>((resolve) => requestAnimationFrame(() => resolve()));
      const deadline = performance.now() + 240_000;
      const total = plans.slice(0, passes).reduce((sum, pass) => sum + (pass.noteCount ?? beatsPerPass), 0);
      // Reference beats are per-run (0..15). Each launch refills the schedule
      // with fresh absolute times, so a batch of new entries marks a new
      // pass: sort each batch by onset and index it as the next pass's
      // notes. Waiting for the batch keeps the pass attribution immune to
      // raf polling order and to entries that arrive mid-poll.
      const seen = new Set<string>();
      let passIndex = -1;
      let passStart = 0;
      const pending: {
        dispatchTime: number;
        beat: number;
        missed: boolean;
        kick: boolean;
        hat: boolean;
      }[] = [];
      let delivered = 0;
      let consumed = 0;
      while (consumed < total && performance.now() < deadline) {
        const diagnostics = app.audioDiagnostics();
        // On cold start the bridge can initially use a provisional
        // performance/audio-clock correlation. Rust rebases scoring when the
        // correlated output arrives; don't consume reference entries until
        // that correction is settled.
        if (diagnostics.originProvisional || diagnostics.originPerformanceMs == null) {
          await raf();
          continue;
        }
        const schedule = diagnostics.referenceSchedule as {
          performanceTime: number;
          beat: number;
          instrument: string;
        }[];
        const batch: { time: number; beat: number; instrument: string }[] = [];
        for (const entry of schedule) {
          const key = `${entry.performanceTime}:${entry.beat}:${entry.instrument}`;
          if (seen.has(key)) continue;
          seen.add(key);
          batch.push({ time: entry.performanceTime, beat: entry.beat, instrument: entry.instrument });
        }
        if (batch.length > 0 && passIndex + 1 < passes) {
          // A new run's schedule arrives as one batch; but the first batch
          // may also be observed mid-fill. Only commit a batch whose size
          // covers its pass's note span, so a partial observation cannot
          // split one pass into two.
          batch.sort((a, b) => a.time - b.time);
          const nextPass = passIndex + 1;
          const plan = plans[nextPass];
          const noteCount = plan.noteCount ?? beatsPerPass;
          const fresh = batch.filter((note) => note.time >= passStart);
          if (fresh.length >= noteCount) {
            const referenceStart = fresh[0].time;
            for (const [index, note] of fresh.slice(0, noteCount).entries()) {
              const hat = note.instrument === 'closed_hat';
              const late = plan.lateBeats.includes(note.beat) || plan.lateNoteIndices?.includes(index);
              pending.push({
                dispatchTime:
                  diagnostics.originPerformanceMs +
                  (note.time - referenceStart) +
                  (!hat && late ? 85 : 0) -
                  (plan.earlyBeats?.includes(note.beat) ? 25 : 0),
                beat: note.beat,
                missed: plan.missedBeats?.includes(note.beat) ?? false,
                kick: plan.kickBeats?.includes(note.beat) ?? false,
                hat,
              });
            }
            passIndex = nextPass;
            passStart = Math.max(...fresh.slice(0, noteCount).map((note) => note.time));
          }
        }
        pending.sort((a, b) => a.dispatchTime - b.dispatchTime);
        const now = performance.now();
        // Deliver at/after the intended event time and carry that exact
        // performance timestamp through the fake MIDI port. A busy CI frame
        // can arrive after the narrow 95 ms late-hit band; dropping the
        // scripted event would test runner scheduling rather than scoring.
        // Timing is still judged from the event timestamp, and all
        // non-missed events must reach the scorer.
        while (pending.length > 0 && now >= pending[0].dispatchTime) {
          const note = pending.shift()!;
          if (!note.missed) {
            const input = inputAccess.inputs.get(app.selectedMidiInputId() ?? '');
            if (!input) throw new Error('No selected scripted MIDI input is available.');
            input.dispatch([0x99, note.kick ? 36 : note.hat ? 42 : 38, 100], note.dispatchTime);
            delivered += 1;
          }
          consumed += 1;
        }
        await raf();
      }
      return { delivered, consumed };
    },
    { passes, plans, beatsPerPass },
  );
}

async function startCoachedRun(page: Page): Promise<void> {
  await expect.poll(() => page.evaluate(() => (window as any).rudiment?.selectedMidiInputId?.())).toBe('adaptive-kit');
  await page.getByRole('button', { name: 'Coach' }).click();
  await page.locator('.start-button').click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible({ timeout: 15_000 });
}

async function pauseRun(page: Page): Promise<void> {
  await page.getByRole('button', { name: /Pause/ }).click();
  // Give the boundary a moment to settle without advancing into the next pass.
  await page.waitForTimeout(1_000);
}

async function expectCoachFinished(page: Page) {
  await expect(page.getByRole('button', { name: /Pause/ })).toHaveCount(0);
  await expect.poll(() => page.evaluate(() => (window as any).rudiment.audioDiagnostics().activeRun)).toBe(false);
}

async function pauseFocusedPass(page: Page) {
  await expect(page.locator('.adaptive-status')).toContainText('Focused pass 1');
  await page.getByRole('button', { name: 'Pause' }).click();
  await expect(page.getByRole('button', { name: 'Resume' })).toBeVisible();
}

async function roadmapResult(page: Page) {
  await page.locator('#learning-paths-trigger').click();
  const modal = page.getByRole('dialog', { name: 'Learning paths' });
  await expect(modal).toBeVisible();
  await modal.getByRole('button', { name: 'Continue Foundations → Advanced' }).click();
  const step = page.locator('#learning-path-step-list .learning-path-step').filter({ hasText: 'Singles - eighths' });
  await expect(step).toHaveCount(1);
  const result = {
    progress: (await modal.locator('.learning-path-progress').textContent())?.trim(),
    stepLabel: await step.getAttribute('aria-label'),
    stepClass: await step.getAttribute('class'),
  };
  await page.locator('#learning-paths-close').click();
  await expect(modal).toBeHidden();
  return result;
}

async function performanceScoringOutput(page: Page) {
  const resultDialog = page.getByRole('dialog', { name: 'Session Complete' });
  await expect(resultDialog).toBeVisible({ timeout: 30_000 });
  await expect.poll(() => page.evaluate(async () => (await (window as any).rudiment.loadSessions()).length)).toBe(1);
  const dialogScore = Number(await resultDialog.locator('.summary-score strong').textContent());
  const dialogStars = await resultDialog.locator('.summary-run-stars').getAttribute('aria-label');
  const saved = await page.evaluate(async () => {
    const rudiment = (window as any).rudiment;
    const sessions = await rudiment.loadSessions();
    const session = sessions.at(-1);
    const detail = await rudiment.loadSessionDetail(session.id);
    return {
      exerciseTitle: session.exerciseTitle,
      mode: session.mode,
      scoringVersion: session.scoringVersion,
      bpm: session.bpm,
      score: session.summary.score,
      matched: session.summary.matched,
      expected: session.summary.expected,
      missed: session.summary.missed,
      extras: session.summary.extras,
      wrongInstrument: session.summary.wrong_instrument,
      stars: session.aggregates?.stars,
      mastery: session.aggregates?.mastery,
      judgements: (detail.results as any[])
        .filter((result) => result.expected_id !== null && result.expected_id !== undefined)
        .sort((left, right) => (left.expected_beat ?? 0) - (right.expected_beat ?? 0))
        .map((result) => ({
          expectedBeat: result.expected_beat,
          instrument: result.instrument,
          judgement: result.judgement,
          missed: result.missed,
          errorMs: result.error_ms,
          observedMs: result.observed_ms,
        })),
    };
  });
  await resultDialog.getByRole('button', { name: 'Close session results' }).click();
  await expect(resultDialog).toBeHidden();
  return { dialogScore, dialogStars, ...saved, roadmap: await roadmapResult(page) };
}

for (const scenario of [
  { name: 'off', enabled: false, steps: 4, countIn: '0', assisted: true },
  { name: 'disabled, held on the original setup', enabled: false, steps: 4, countIn: '0', assisted: true, held: true },
  { name: 'quarter', enabled: true, steps: 1, countIn: '1', assisted: true },
  { name: 'eighth', enabled: true, steps: 2, countIn: '0', assisted: false },
  { name: 'eighth triplet', enabled: true, steps: 3, countIn: '1', assisted: true },
  { name: 'sixteenth', enabled: true, steps: 4, countIn: '1', assisted: false },
]) {
  test(`Coach offbeat drill checks and restores the original click (${scenario.name})`, async ({ page }) => {
    test.setTimeout(75_000);
    await installMidiDrumInput(page, '__repeatedTimingMidiInput');
    await page.goto('/');
    await importExercise(page, false, false, 120, undefined, 1, true);
    await setMetronome(page, scenario.enabled);
    await page.locator('#visual-metronome').click();
    await page.locator('#metronome-popover .metronome-subdivision select').selectOption(String(scenario.steps));
    await setCountIn(page, scenario.countIn);
    await page.getByLabel('Close metronome settings').click();
    await enableWrittenNoteReference(page);
    await expect.poll(() => page.evaluate(() => (window as any).rudiment.selectedMidiInputId())).toBe('adaptive-kit');
    await page.getByRole('button', { name: 'Coach' }).click();

    const late = { lateBeats: [3.5] };
    const clean = { lateBeats: [] };
    const playback = drivePasses(page, {
      passes: 5,
      beatsPerPass: 8,
      plans: [late, late, late, clean, scenario.assisted && !scenario.held ? late : clean],
    });
    await page.evaluate(() => {
      const runtime = window as any;
      runtime.__offbeatUnmatchedMarkers = 0;
      const observer = new MutationObserver((records) => {
        for (const record of records) {
          if (record.type !== 'childList') continue;
          for (const node of record.addedNodes) {
            if (
              node instanceof Element &&
              (node.matches('.unmatched-hit-marker') || node.querySelector('.unmatched-hit-marker'))
            ) {
              runtime.__offbeatUnmatchedMarkers += 1;
            }
          }
        }
      });
      observer.observe(document.body, { subtree: true, childList: true });
      runtime.__offbeatUnmatchedObserver = observer;
    });
    await page.locator('.start-button').click();
    const status = page.locator('.adaptive-status');
    const guidance = page.locator('.coach-guidance');
    const instruction = 'Count 1 and 2 and. I’ll play the offbeats this time.';
    const click = () =>
      page.evaluate(() => {
        const audio = (window as any).rudiment.audioDiagnostics();
        const firstBeat = audio.metronomeClickSchedule
          .filter(
            (event: { performanceTime: number; beat: number }) =>
              event.performanceTime >= audio.originPerformanceMs - 40 && event.beat >= 0 && event.beat < 1,
          )
          .map((event: { beat: number }) => event.beat);
        return { enabled: audio.runMetronome, positions: [...new Set<number>(firstBeat)] };
      });
    const positions = (steps: number) => Array.from({ length: steps }, (_, i) => i / steps);

    await expect(status).toContainText('Focused pass 1 of 2', { timeout: 20_000 });
    if (scenario.assisted) {
      await expect(guidance).toContainText(instruction);
    } else {
      await expect(guidance).not.toContainText(instruction);
    }
    await expect.poll(click).toEqual({
      enabled: true,
      positions: positions(scenario.assisted ? 2 : scenario.steps),
    });
    // A late outgoing hit from focused pass 1 drains into pass 2 while the
    // targeted click stays active.
    await expect(status).toContainText('Focused pass 2 of 2');
    // The outgoing focused pass's drained final strike is matched once as Late
    // to that attempt: its settled observation reports one late, not missed.
    await expect(guidance).toContainText('7 of 8 on time.');
    await expect(guidance).toContainText('One late in bar 1.');
    expect(await guidance.textContent()).not.toMatch(/\b(missed|extra)\b/);
    await expect.poll(click).toEqual({
      enabled: true,
      positions: positions(scenario.assisted ? 2 : scenario.steps),
    });
    await expect(status).toContainText('Play the original selection once');
    // The successor focused pass is clean: the drained strike did not become
    // one of its hits or an extra.
    await expect(guidance).toContainText('8 of 8 on time.');
    expect(await guidance.textContent()).not.toMatch(/\b(late|missed|extra)\b/);
    await expect(guidance).not.toContainText(instruction);
    await expect.poll(click).toEqual({ enabled: scenario.enabled, positions: positions(scenario.steps) });
    expect(await playback).toEqual({ consumed: 40, delivered: 40 });
    await expectCoachFinished(page);
    expect(
      await page.evaluate(() => {
        const runtime = window as any;
        runtime.__offbeatUnmatchedObserver?.disconnect();
        return runtime.__offbeatUnmatchedMarkers as number;
      }),
    ).toBe(0);
    await expect(status).toContainText(
      scenario.assisted && !scenario.held ? '7 of 8 on time (was 7)' : '8 of 8 on time (was 7). Held.',
    );
    if (scenario.held) {
      await expect(page.locator('.coach-lesson-save')).toContainText('This lesson was saved on this device.');
      await page.getByRole('button', { name: 'Coach', exact: true }).click();
      await page.getByRole('button', { name: 'Coach', exact: true }).click();
      await expect(page.locator('.coach-lesson-recap')).toContainText('Last lesson');
      await expect(page.locator('.coach-followup')).toHaveCount(0);
    } else if (scenario.assisted) {
      await expect(status).toContainText('assisted');
      await expect(status).toContainText('Retry the full selection with an eighth-note click');
      const retry = page.getByRole('button', { name: 'Retry with eighth-note click' });
      const retryPlayback = drivePasses(page, {
        passes: 2,
        beatsPerPass: 8,
        plans: [{ lateBeats: [] }, { lateBeats: [] }],
      });
      await retry.click();
      await expect.poll(click).toEqual({ enabled: true, positions: positions(2) });
      await expect(status).toContainText('First pass clean', { timeout: 30_000 });
      await expect.poll(click).toEqual({ enabled: true, positions: positions(2) });
      expect(await retryPlayback).toEqual({ consumed: 16, delivered: 16 });
      await expectCoachFinished(page);
      await expect(status).toContainText('Two steady passes');
      await expect(guidance).toContainText('8 of 8 on time');
    }
  });
}

test('exact sixteenth-note strikes on both sides of a Coach seam score in their own passes', async ({ page }) => {
  await installMidiDrumInput(page, '__repeatedTimingMidiInput');
  await page.goto('/');
  await page.evaluate(() =>
    (window as any).rudiment.loadBundledFromLibrary(
      'public/exercises/rudiments/f04_singles_sixteenths.mid',
      'Singles - sixteenths',
    ),
  );
  await page.getByLabel('Select bars').click();
  await page.getByLabel('Bar 1', { exact: true }).check();
  await page.getByLabel('Close bar selection').click();
  await setMetronome(page, false);
  await page.locator('#visual-metronome').click();
  await page.locator('#metronome-popover').getByLabel('Tempo in BPM').fill('180');
  await page.getByLabel('Close metronome settings').click();
  await enableWrittenNoteReference(page);
  await expect.poll(() => page.evaluate(() => (window as any).rudiment.selectedMidiInputId())).toBe('adaptive-kit');
  await page.getByRole('button', { name: 'Coach', exact: true }).click();

  const playback = page.evaluate(async () => {
    const { rudiment: app, __repeatedTimingMidiInputAccess: access } = window as any;
    const input = access.inputs.get(app.selectedMidiInputId());
    const deadline = performance.now() + 10_000;
    const origins: number[] = [];
    const pending: number[] = [];
    let firstPass = '';
    const status = () => document.querySelector('.adaptive-status')?.textContent ?? '';
    const finished = /Two (steady passes|passes heard)/;
    while (performance.now() < deadline && !finished.test(status())) {
      const audio = app.audioDiagnostics();
      const origin = audio.originPerformanceMs;
      if (audio.activeRun && !audio.originProvisional && origin > 0) {
        if (origin !== origins.at(-1)) {
          origins.push(origin);
          const stepMs = 60_000 / (4 * audio.transportBpm);
          // Adoption is announced before the boundary. Keep the outgoing
          // notes queued so they still sound before the successor downbeat.
          for (let index = 0; index < 16; index += 1) pending.push(origin + index * stepMs);
        }
        if (!firstPass && status().includes('Play again')) firstPass = status();
      }
      while (pending.length > 0 && performance.now() >= pending[0]) {
        input.dispatch([0x99, 38, 100], pending.shift()!);
      }
      await new Promise<void>((resolve) => setTimeout(resolve, 2));
    }
    return { origins, firstPass };
  });
  await page.locator('.start-button').click();
  const result = await playback;
  expect(result.firstPass).toContain('First pass clean: 16 of 16 on time');
  expect(result.firstPass).not.toMatch(/extra|missed/i);
  expect(result.origins[1] - result.origins[0]).toBeCloseTo((4 * 60_000) / 180, -1);
  await expect(page.locator('.adaptive-status')).toContainText(/Two (steady passes|passes heard)/);
  await expect(page.locator('.coach-guidance')).toContainText('16 of 16 on time');
  await expect(page.locator('.coach-guidance')).not.toContainText(/extra|missed/i);
});

test('ordinary Performance after assisted Coach and cancelled speed work matches a clean replay', async ({
  page,
  browser,
}) => {
  test.setTimeout(180_000);
  const fullLate = { noteCount: 32, lateBeats: [2.5, 3.5] };
  const focusedLate = { noteCount: 8, lateBeats: [2.5] };
  const focusedClean = { noteCount: 8, lateBeats: [] };
  const fullClean = { noteCount: 32, lateBeats: [] };
  const performanceLate = { noteCount: 32, lateBeats: [3.5] };
  const click = (target: Page) =>
    target.evaluate(() => {
      const audio = (window as any).rudiment.audioDiagnostics();
      const firstBeat = audio.metronomeClickSchedule
        .filter(
          (event: { performanceTime: number; beat: number }) =>
            event.performanceTime >= audio.originPerformanceMs - 40 && event.beat >= 0 && event.beat < 1,
        )
        .map((event: { beat: number }) => event.beat);
      return {
        enabled: audio.runMetronome,
        halfBeat: [...new Set<number>(firstBeat)].includes(0.5),
      };
    });
  const prepare = async (target: Page) => {
    await target.addInitScript(() => {
      localStorage.setItem('rudiment-onboarding-skipped', 'true');
    });
    await installMidiDrumInput(target, '__repeatedTimingMidiInput');
    await target.goto('/');
    await target.getByRole('button', { name: /Exercise library/ }).click();
    const library = target.getByRole('dialog', { name: 'Exercise library' });
    await library
      .locator('.bundled-entry .library-load')
      .filter({ has: target.locator('strong', { hasText: /^Singles - eighths$/ }) })
      .click();
    await expect(library).toHaveCount(0);
    await expect(target.locator('.exercise-heading strong')).toHaveText('Singles - eighths');
    await target.locator('#visual-metronome').click();
    const popover = target.locator('#metronome-popover');
    await popover.getByLabel('Tempo in BPM').fill('120');
    await popover.locator('.metronome-enabled input').uncheck();
    await popover.locator('.metronome-subdivision select').selectOption('1');
    await setCountIn(target, '0');
    await target.getByLabel('Close metronome settings').click();
    await enableWrittenNoteReference(target);
    await expect.poll(() => target.evaluate(() => (window as any).rudiment.selectedMidiInputId())).toBe('adaptive-kit');
  };
  const noteIdentities = (
    judgements: Array<{
      expectedBeat: number;
      instrument: string;
      judgement: string;
      missed: boolean;
    }>,
  ) =>
    judgements.map(({ expectedBeat, instrument, judgement, missed }) => ({
      expectedBeat,
      instrument,
      judgement,
      missed,
    }));

  // Baseline: ordinary Performance on a fresh profile, with no prior Coach
  // use, playing the catalogue pathway step with one late offbeat.
  await prepare(page);
  await page.locator('.start-button').click();
  await expect.poll(() => click(page)).toEqual({ enabled: false, halfBeat: false });
  expect(
    await drivePasses(page, {
      passes: 1,
      beatsPerPass: 32,
      plans: [performanceLate],
    }),
  ).toEqual({ consumed: 32, delivered: 32 });
  const baseline = await performanceScoringOutput(page);
  expect(baseline.mode).toBe('performance');
  expect(baseline.exerciseTitle).toBe('Singles - eighths');
  expect(baseline.bpm).toBe(120);
  expect(baseline.score).toBe(98.8);
  expect(baseline.stars).toBe(3);
  expect(baseline.mastery).toBe(false);
  expect(baseline.matched).toBe(32);
  expect(baseline.judgements.filter((result) => result.judgement === 'late')).toHaveLength(1);
  expect(baseline.judgements.filter((result) => result.judgement === 'perfect')).toHaveLength(31);
  expect(
    baseline.judgements.every((result) => Number.isFinite(result.errorMs) && Number.isFinite(result.observedMs)),
  ).toBe(true);
  expect(baseline.roadmap).toEqual({
    progress: '1 of 30 completed · 3% complete',
    stepLabel: 'Singles - eighths: completed, best result 3 of 3 gold stars, currently loaded in the workspace',
    stepClass: 'learning-path-step completed current',
  });

  // Same setup in a clean context, but first run the assisted Coach path and
  // its eighth-click retry, which holds the override across both retry passes.
  const coachedContext = await browser.newContext({
    baseURL: new URL(page.url()).origin,
    viewport: page.viewportSize() ?? { width: 1440, height: 900 },
  });
  try {
    const coachedPage = await coachedContext.newPage();
    await prepare(coachedPage);
    await coachedPage.getByRole('button', { name: 'Coach' }).click();
    const coachedPlayback = drivePasses(coachedPage, {
      passes: 5,
      plans: [fullLate, fullLate, focusedLate, focusedClean, fullLate],
    });
    await coachedPage.locator('.start-button').click();
    const status = coachedPage.locator('.adaptive-status');
    await expect(status).toContainText('Focused pass 1 of 2', { timeout: 20_000 });
    expect(await coachedPlayback).toEqual({ consumed: 112, delivered: 112 });
    await expectCoachFinished(coachedPage);
    await expect(status).toContainText('assisted');
    await expect(status).toContainText('Retry the full selection with an eighth-note click');

    const retry = coachedPage.getByRole('button', { name: 'Retry with eighth-note click' });
    const retryPlayback = drivePasses(coachedPage, {
      passes: 2,
      beatsPerPass: 32,
      plans: [fullClean, fullClean],
    });
    await retry.click();
    await expect.poll(() => click(coachedPage)).toEqual({ enabled: true, halfBeat: true });
    await expect(status).toContainText('First pass clean', { timeout: 30_000 });
    await expect.poll(() => click(coachedPage)).toEqual({ enabled: true, halfBeat: true });
    expect(await retryPlayback).toEqual({ consumed: 64, delivered: 64 });
    await expectCoachFinished(coachedPage);
    await expect(status).toContainText('Two steady passes');
    await expect(coachedPage.getByRole('button', { name: /Build speed/ })).toHaveCount(0);

    // An unassisted check with the player's click off can earn a speed step.
    const unassistedPlayback = drivePasses(coachedPage, {
      passes: 2,
      beatsPerPass: 32,
      plans: [fullClean, fullClean],
    });
    await coachedPage.getByRole('button', { name: 'Retry Coach check' }).click();
    await expect.poll(() => click(coachedPage)).toEqual({ enabled: false, halfBeat: false });
    expect(await unassistedPlayback).toEqual({ consumed: 64, delivered: 64 });
    await expectCoachFinished(coachedPage);
    await coachedPage.getByRole('button', { name: 'Build speed to 130 BPM' }).click();
    await expect(coachedPage.locator('.visual-metronome-label')).toHaveText('130 BPM');

    // Cancel speed work and replay the exact ordinary Performance fixture.
    await coachedPage.getByRole('button', { name: 'Coach', exact: true }).click();
    await expect(coachedPage.getByRole('button', { name: 'Coach', exact: true })).toHaveAttribute(
      'aria-pressed',
      'false',
    );
    await expect(coachedPage.locator('.start-button')).toHaveAttribute('aria-label', /^Start performance/);
    await expect(coachedPage.locator('.visual-metronome-label')).toHaveText('120 BPM');
    await coachedPage.locator('.start-button').click();
    await expect.poll(() => click(coachedPage)).toEqual({ enabled: false, halfBeat: false });
    expect(
      await drivePasses(coachedPage, {
        passes: 1,
        beatsPerPass: 32,
        plans: [performanceLate],
      }),
    ).toEqual({ consumed: 32, delivered: 32 });
    const coached = await performanceScoringOutput(coachedPage);
    const { judgements: baselineJudgements, ...baselineResult } = baseline;
    const { judgements: coachedJudgements, ...coachedResult } = coached;
    expect(coachedResult).toEqual(baselineResult);
    expect(noteIdentities(coachedJudgements)).toEqual(noteIdentities(baselineJudgements));
    expect(coachedJudgements).toHaveLength(baselineJudgements.length);
    expect(
      coachedJudgements.every((result) => Number.isFinite(result.errorMs) && Number.isFinite(result.observedMs)),
    ).toBe(true);
    // Each browser context correlates the audio and performance clocks
    // independently, so a run's errorMs carries a context-specific
    // projection offset that steps when the output-timestamp anchor
    // resamples. That offset is environment-owned, not pipeline-owned:
    // it reached 2.71 ms on a CI shard with identical judgements, score
    // and roadmap (issue #834), far beyond the former 2 ms cross-context
    // bound, while a locally probed coached run measured exactly 0/85 ms.
    // Comparing the two contexts' absolute errorMs therefore asserts the
    // runners' clock drift, not the app. Assert what the pipeline owns
    // instead: within one run, the scripted plan places every clean note
    // exactly on its reference onset and the beat-3.5 note exactly 85 ms
    // late, so the clean notes cluster on that context's drift level
    // (spread bounded far inside the perfect band) and the late note
    // rises 85 ms above that same level.
    const lateBeat = 3.5;
    const scriptedLateOffsetMs = 85;
    for (const [label, judgements] of [
      ['baseline', baselineJudgements],
      ['coached', coachedJudgements],
    ] as const) {
      const clean = judgements.filter((result) => result.expectedBeat !== lateBeat).map((result) => result.errorMs);
      const late = judgements.find((result) => result.expectedBeat === lateBeat);
      expect(clean.length, `${label} clean judgements`).toBe(31);
      expect(late, `${label} scripted late judgement`).toBeDefined();
      const sorted = [...clean].sort((a, b) => a - b);
      const level = sorted[Math.floor(sorted.length / 2)]!;
      const spread = sorted[sorted.length - 1]! - sorted[0]!;
      // Clean notes sit on one context-drift level: a per-note grid error
      // beyond this bound cannot hide, because every judgement is already
      // asserted equal above.
      expect(spread, `${label} clean-note timing spread`).toBeLessThanOrEqual(10);
      // The late strike is exactly 85 ms past the same level, not merely
      // anywhere in the late band.
      const lateRise = late!.errorMs - level;
      expect(lateRise, `${label} scripted late rise`).toBeGreaterThanOrEqual(scriptedLateOffsetMs - 5);
      expect(lateRise, `${label} scripted late rise`).toBeLessThanOrEqual(scriptedLateOffsetMs + 5);
    }
  } finally {
    await coachedContext.close();
  }
});

test('a muted offbeat click falls back to the marked-target drill', async ({ page }) => {
  test.setTimeout(75_000);
  await installMidiDrumInput(page, '__repeatedTimingMidiInput');
  await page.goto('/');
  await importExercise(page, false, false, 120, undefined, 1, true);
  await setMetronome(page, true);
  await page.locator('#visual-metronome').click();
  await page.locator('#metronome-popover .metronome-subdivision select').selectOption('2');
  await page.locator('#metronome-popover .metronome-mix summary').click();
  await page
    .locator('#metronome-popover .metronome-mix-grid label', { hasText: 'Offbeat eighth' })
    .locator('input')
    .evaluate((element) => {
      (element as HTMLInputElement).value = '0';
      element.dispatchEvent(new Event('input', { bubbles: true }));
    });
  // Return to a quarter-note starting grid so the guarded eligibility check,
  // not the starting grid, must reject the muted offbeat slot.
  await page.locator('#metronome-popover .metronome-subdivision select').selectOption('1');
  await setCountIn(page, '0');
  await page.getByLabel('Close metronome settings').click();
  await enableWrittenNoteReference(page);
  await expect.poll(() => page.evaluate(() => (window as any).rudiment.selectedMidiInputId())).toBe('adaptive-kit');
  await page.getByRole('button', { name: 'Coach' }).click();

  const late = { lateBeats: [3.5] };
  const clean = { lateBeats: [] };
  const playback = drivePasses(page, {
    passes: 5,
    beatsPerPass: 8,
    plans: [late, late, clean, clean, clean],
  });
  await page.locator('.start-button').click();
  const status = page.locator('.adaptive-status');
  const guidance = page.locator('.coach-guidance');
  const instruction = 'Count 1 and 2 and. I’ll play the offbeats this time.';
  const click = () =>
    page.evaluate(() => {
      const audio = (window as any).rudiment.audioDiagnostics();
      const entries = audio.metronomeClickSchedule
        .filter(
          (event: { performanceTime: number; beat: number }) =>
            event.performanceTime >= audio.originPerformanceMs - 40 && event.beat >= 0 && event.beat < 1,
        )
        .map((event: { beat: number; level: number }) => ({ beat: event.beat, level: event.level }));
      return { enabled: audio.runMetronome, entries };
    });

  await expect(status).toContainText('Focused pass 1 of 2', { timeout: 20_000 });
  await expect(guidance).toContainText('landed late twice');
  await expect(guidance).not.toContainText(instruction);
  await expect.poll(click).toEqual({
    enabled: true,
    entries: [{ beat: 0, level: 1 }],
  });
  expect(await page.evaluate(() => (window as any).rudiment.audioDiagnostics().clickMix.subdivisions[0])).toBe(0);
  await expect(status).toContainText('Play the original selection once');
  expect(await playback).toEqual({ consumed: 40, delivered: 40 });
  await expectCoachFinished(page);
  await expect(status).toContainText('8 of 8 on time (was 7). Held.');
  expect(await status.textContent()).not.toContain('assisted');
});

test('a muted metronome master volume falls back to the marked-target drill', async ({ page }) => {
  test.setTimeout(75_000);
  await installMidiDrumInput(page, '__repeatedTimingMidiInput');
  await page.goto('/');
  await importExercise(page, false, false, 120, undefined, 1, true);
  await setMetronome(page, true);
  await page.locator('#visual-metronome').click();
  await page.locator('#metronome-popover .metronome-subdivision select').selectOption('1');
  await page.locator('#metronome-popover .metronome-volume input').evaluate((element) => {
    (element as HTMLInputElement).value = '0';
    element.dispatchEvent(new Event('input', { bubbles: true }));
  });
  await page.getByLabel('Close metronome settings').click();
  await enableWrittenNoteReference(page);
  await expect.poll(() => page.evaluate(() => (window as any).rudiment.selectedMidiInputId())).toBe('adaptive-kit');
  await page.getByRole('button', { name: 'Coach' }).click();

  const late = { lateBeats: [3.5] };
  const clean = { lateBeats: [] };
  const playback = drivePasses(page, {
    passes: 5,
    beatsPerPass: 8,
    plans: [late, late, clean, clean, clean],
  });
  await page.locator('.start-button').click();
  const status = page.locator('.adaptive-status');
  const guidance = page.locator('.coach-guidance');
  const instruction = 'Count 1 and 2 and. I’ll play the offbeats this time.';
  const click = () =>
    page.evaluate(() => {
      const audio = (window as any).rudiment.audioDiagnostics();
      const entries = audio.metronomeClickSchedule
        .filter(
          (event: { performanceTime: number; beat: number }) =>
            event.performanceTime >= audio.originPerformanceMs - 40 && event.beat >= 0 && event.beat < 1,
        )
        .map((event: { beat: number; level: number }) => ({ beat: event.beat, level: event.level }));
      return { enabled: audio.runMetronome, clickGain: audio.clickGain, entries };
    });

  await expect(status).toContainText('Focused pass 1 of 2', { timeout: 20_000 });
  await expect(guidance).toContainText('landed late twice');
  await expect(guidance).not.toContainText(instruction);
  // The quarter grid stays in place; its level is nominal, but the muted
  // master gain makes every scheduled click silent.
  await expect.poll(click).toEqual({
    enabled: true,
    clickGain: 0,
    entries: [{ beat: 0, level: 1 }],
  });
  await expect(status).toContainText('Play the original selection once');
  expect(await playback).toEqual({ consumed: 40, delivered: 40 });
  await expectCoachFinished(page);
  await expect(status).toContainText('8 of 8 on time (was 7). Held.');
  expect(await status.textContent()).not.toContain('assisted');
});

for (const control of ['offbeat mix', 'master volume'] as const) {
  test(`a live ${control} mute ends the Coach comparison without credit`, async ({ page }) => {
    test.setTimeout(75_000);
    await installMidiDrumInput(page, '__repeatedTimingMidiInput');
    await page.goto('/');
    await importExercise(page, false, false, 120, undefined, 1, true);
    await page.locator('#visual-metronome').click();
    await page.locator('#metronome-popover .metronome-enabled input').uncheck();
    await page.locator('#metronome-popover .metronome-subdivision select').selectOption('2');
    await setCountIn(page, '0');
    await page.getByLabel('Close metronome settings').click();
    await enableWrittenNoteReference(page);
    await expect.poll(() => page.evaluate(() => (window as any).rudiment.selectedMidiInputId())).toBe('adaptive-kit');
    await page.getByRole('button', { name: 'Coach' }).click();

    const late = { lateBeats: [3.5] };
    const playback = drivePasses(page, {
      passes: 2,
      beatsPerPass: 8,
      plans: [late, late],
    });
    await page.locator('.start-button').click();
    const status = page.locator('.adaptive-status');
    const guidance = page.locator('.coach-guidance');
    const instruction = 'Count 1 and 2 and. I’ll play the offbeats this time.';
    expect(await playback).toEqual({ consumed: 16, delivered: 16 });
    await expect(status).toContainText('Focused pass 1 of 2', { timeout: 20_000 });
    await expect(guidance).toContainText(instruction);
    if (control === 'offbeat mix') {
      await page
        .locator('#metronome-popover .metronome-mix-grid label', { hasText: 'Offbeat eighth' })
        .locator('input')
        .evaluate((element) => {
          (element as HTMLInputElement).value = '0';
          element.dispatchEvent(new Event('input', { bubbles: true }));
        });
    } else {
      await page.locator('#metronome-popover .metronome-volume input').evaluate((element) => {
        (element as HTMLInputElement).value = '0';
        element.dispatchEvent(new Event('input', { bubbles: true }));
      });
    }
    // A live mute ends the comparison instead of crediting the focus pass
    // from the scheduled grid alone.
    await expectCoachFinished(page);
    await expect(status).toHaveCount(0);
    await expect(guidance).toHaveCount(0);
    await expect(page.getByRole('button', { name: 'Start practice' })).toBeVisible();
  });
}

test('an assisted retry click does not survive an exercise reset', async ({ page }) => {
  test.setTimeout(75_000);
  await installMidiDrumInput(page, '__repeatedTimingMidiInput');
  await page.goto('/');
  await importExercise(page, false, false, 120, undefined, 1, true);
  await setMetronome(page, false);
  await enableWrittenNoteReference(page);
  await expect.poll(() => page.evaluate(() => (window as any).rudiment.selectedMidiInputId())).toBe('adaptive-kit');
  await page.getByRole('button', { name: 'Coach' }).click();

  const late = { lateBeats: [3.5] };
  const clean = { lateBeats: [] };
  const playback = drivePasses(page, {
    passes: 5,
    beatsPerPass: 8,
    plans: [late, late, clean, clean, late],
  });
  await page.locator('.start-button').click();
  const status = page.locator('.adaptive-status');
  const click = () =>
    page.evaluate(() => {
      const audio = (window as any).rudiment.audioDiagnostics();
      const firstBeat = audio.metronomeClickSchedule
        .filter(
          (event: { performanceTime: number; beat: number }) =>
            event.performanceTime >= audio.originPerformanceMs - 40 && event.beat >= 0 && event.beat < 1,
        )
        .map((event: { beat: number }) => event.beat);
      return { enabled: audio.runMetronome, positions: [...new Set<number>(firstBeat)] };
    });

  expect(await playback).toEqual({ consumed: 40, delivered: 40 });
  await expectCoachFinished(page);
  await page.getByRole('button', { name: 'Retry with eighth-note click' }).click();
  await expect.poll(click).toEqual({ enabled: true, positions: [0, 0.5] });
  await page.keyboard.press('Shift+R');
  await expect(page.locator('#reset-exercise-dialog')).toHaveCount(0);
  // A drum hit starts a fresh lesson from idle: it uses the saved off click,
  // not the cancelled retry's eighth-note click.
  await page.keyboard.press('j');
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible({ timeout: 15_000 });
  await expect.poll(click).toEqual({ enabled: false, positions: [0] });
  await expect(status).toBeVisible();
  await page.getByRole('button', { name: 'Pause' }).click();
});

test('two clean four-note passes finish without starting a third attempt', async ({ page }) => {
  await installMidiDrumInput(page, '__repeatedTimingMidiInput');
  await page.goto('/');
  await importExercise(page);
  await page.getByLabel('Select bars').click();
  await page.getByLabel('Bar 1', { exact: true }).check();
  await page.getByLabel('Close bar selection').click();
  await setMetronome(page, true);
  await enableWrittenNoteReference(page);
  await startCoachedRun(page);

  expect(
    await drivePasses(page, {
      passes: 2,
      beatsPerPass: 4,
      plans: [{ lateBeats: [] }, { lateBeats: [] }],
    }),
  ).toEqual({ consumed: 8, delivered: 8 });
  await expect(page.locator('.adaptive-status')).toContainText('Two steady passes at your chosen tempo');
  await expect(page.locator('.coach-guidance')).toContainText('4 of 4 on time');
  await expectCoachFinished(page);
  await selectDisplayMode(page, 'Highway');
  await expect(page.locator('.coach-guidance')).toContainText('4 of 4 on time');
  await expectNoRepeatedTargetMarker(page);
  await page.evaluate(() => {
    const runtime = window as any;
    runtime.__repeatedTimingMidiInputAccess.inputs.get('adaptive-kit').dispatch([0x99, 38, 100], performance.now());
  });
  await expectCoachFinished(page);
  await expect(page.getByRole('dialog', { name: 'Session Complete' })).toHaveCount(0);
  await page.getByRole('button', { name: 'Stats' }).click();
  await expect(page.getByRole('dialog', { name: 'Performance history' })).toContainText(
    'Complete a performance to see your statistics here.',
  );
  await page.locator('#stats-close').click();
  await page.getByRole('button', { name: 'Retry Coach check' }).click();
  await expect(page.getByRole('button', { name: 'Pause' })).toBeVisible();
  await expect(page.locator('.adaptive-status')).toContainText('Coach ready');
});

for (const scenario of [
  { start: 60, next: 55, floor: 30, ceiling: 250, difficult: true, earlyOffer: true },
  { start: 70, next: 65, floor: 30, ceiling: 250, difficult: true },
  { start: 62, next: 60, floor: 60, ceiling: 250, difficult: true },
  { start: 70, next: 80, floor: 30, ceiling: 250, difficult: false, speed: 'held' },
  { start: 96, next: 100, floor: 30, ceiling: 100, difficult: false, speed: 'held' },
  { start: 80, next: 90, floor: 30, ceiling: 250, difficult: false, speed: 'cancel' },
  { start: 90, next: 100, floor: 30, ceiling: 250, difficult: false, speed: 'revisit' },
  { start: 100, next: null, floor: 30, ceiling: 100, difficult: false },
]) {
  test(`a new Coach check visibly schedules ${scenario.start} to ${scenario.next} BPM`, async ({ page }) => {
    test.setTimeout(75_000);
    await installMidiDrumInput(page, '__repeatedTimingMidiInput');
    await page.goto('/');
    await importExercise(page);
    await page.getByLabel('Select bars').click();
    await page.getByLabel('Bar 1', { exact: true }).check();
    await page.getByLabel('Close bar selection').click();
    const clickEnabled = scenario.start !== 80;
    await setMetronome(page, clickEnabled);
    await page.locator('#visual-metronome').click();
    await page.locator('#metronome-popover').getByLabel('Tempo in BPM').fill(String(scenario.start));
    await page.getByLabel('Close metronome settings').click();
    await enableWrittenNoteReference(page);
    await page.getByRole('button', { name: 'Open settings' }).click();
    const settings = page.locator('#settings-dialog');
    for (const [label, bpm] of [
      ['Minimum BPM', scenario.floor],
      ['Maximum BPM', scenario.ceiling],
    ] as const) {
      await settings.locator('label', { hasText: label }).locator('input').fill(String(bpm));
    }
    await page.getByRole('button', { name: 'Close settings' }).first().click();
    await startCoachedRun(page);

    const earlyOffer = 'earlyOffer' in scenario && scenario.earlyOffer;
    // Recovery A: two mixed passes finish the check, so the slowdown offer is
    // made at the second boundary (earlyOffer replaces the first with a clean
    // pass to exercise the pre-threshold slower offer).
    const plans = scenario.difficult
      ? [0, 1].map((beat) => ({ lateBeats: [], missedBeats: [beat] }))
      : [{ lateBeats: [] }, { lateBeats: [] }];
    if (earlyOffer) plans[0] = { lateBeats: [], missedBeats: [] };
    expect(await drivePasses(page, { passes: plans.length, beatsPerPass: 4, plans })).toEqual({
      consumed: plans.length * 4,
      delivered: scenario.difficult ? 6 + Number(earlyOffer) : 8,
    });
    await expectCoachFinished(page);
    await expect(page.locator('.visual-metronome-label')).toHaveText(`${scenario.start} BPM`);
    const speedOffer = page.getByRole('button', { name: /Build speed/ });
    if (scenario.next === null) {
      await expect(speedOffer).toHaveCount(0);
      await expect(page.getByRole('button', { name: 'Finish', exact: true })).toBeVisible();
      await page.locator('#visual-metronome').click();
      await expect(page.locator('#metronome-popover .metronome-enabled input')).toBeChecked();
      return;
    }
    if (earlyOffer) {
      await expect(page.locator('.adaptive-status')).toContainText('before the slowdown threshold');
    }
    if (!scenario.difficult) {
      await expect(page.locator('.adaptive-status')).toContainText(
        `Build speed to ${scenario.next} BPM? Two consecutive clean full passes at ${scenario.next} BPM`,
      );
    }
    await page
      .getByRole('button', {
        name: scenario.difficult ? `Try slower at ${scenario.next} BPM` : `Build speed to ${scenario.next} BPM`,
      })
      .click();
    await expect(page.getByRole('button', { name: 'Pause' })).toBeVisible();
    await expect(page.locator('.visual-metronome-label')).toHaveText(`${scenario.next} BPM`);
    await expect
      .poll(() =>
        page.evaluate(() => {
          const audio = (window as any).rudiment.audioDiagnostics();
          // The click diagnostic is a ring buffer across runs. Reference notes
          // are the scheduled audio for the current run only.
          const notes = audio.referenceSchedule;
          return !audio.activeRun || notes.length < 2
            ? null
            : {
                bpm: Math.round(audio.transportBpm),
                spacing: Math.round(notes[1].performanceTime - notes[0].performanceTime),
                click: audio.runMetronome,
              };
        }),
      )
      .toEqual({ bpm: scenario.next, spacing: Math.round(60_000 / scenario.next), click: clickEnabled });
    if (!('speed' in scenario)) return;
    if (scenario.speed === 'cancel') {
      await page.getByRole('button', { name: 'Coach', exact: true }).click();
      await expect(page.locator('.adaptive-status')).toHaveCount(0);
    } else if (scenario.speed === 'held') {
      expect(
        await drivePasses(page, {
          passes: 2,
          beatsPerPass: 4,
          plans: [{ lateBeats: [] }, { lateBeats: [] }],
        }),
      ).toEqual({ consumed: 8, delivered: 8 });
      await expectCoachFinished(page);
      await expect(page.locator('.adaptive-status')).toContainText(`${scenario.next} held twice`);
      await expect(speedOffer).toHaveCount(0);
      if (scenario.start === 70) {
        await expect(page.locator('.coach-lesson-save')).toContainText('This lesson was saved on this device.');
      }
      await page.getByRole('button', { name: 'Finish', exact: true }).click();
      if (scenario.start === 70) {
        await page.clock.setFixedTime(new Date(Date.now() + 86_400_000));
        const coach = page.getByRole('button', { name: 'Coach', exact: true });
        await coach.click();
        await coach.click();
        await expect(page.locator('.coach-lesson-recap')).toContainText('Last lesson');
        await expect(page.locator('.coach-lesson-recap')).not.toContainText(/held twice|retained/i);
        await expect(speedOffer).toHaveCount(0);
      }
    } else {
      const miss = { lateBeats: [], missedBeats: [0] };
      expect(
        await drivePasses(page, {
          passes: 3,
          beatsPerPass: 4,
          plans: [miss, miss, miss],
        }),
      ).toEqual({ consumed: 12, delivered: 9 });
      await expectCoachFinished(page);
      await expect(page.locator('.adaptive-status')).toContainText(`Last demonstrated tempo: ${scenario.start} BPM`);
      await page.getByRole('button', { name: `Back to ${scenario.start} BPM` }).click();
      await expect(page.getByRole('button', { name: 'Pause' })).toBeVisible();
    }
    // Issue 771: a successful speed check keeps the earned tempo through
    // Finish. Cancellation and the failed revisit still restore the start.
    const finishedBpm = scenario.speed === 'held' ? scenario.next : scenario.start;
    await expect(
      page.getByRole('button', {
        name: new RegExp(`Metronome settings, ${finishedBpm} BPM`),
      }),
    ).toBeVisible();
  });
}

async function setCoachSpeedSettings(
  page: Page,
  options: { max?: number; increase?: number; failures?: number; slowdown?: number },
) {
  await page.getByRole('button', { name: 'Open settings' }).click();
  const settings = page.locator('#settings-dialog');
  const labels: [RegExp, number | undefined][] = [
    [/Maximum BPM/, options.max],
    [/Tempo increase after a clean check/, options.increase],
    [/Failures before slowing/, options.failures],
    [/Slowdown/, options.slowdown],
  ];
  for (const [label, value] of labels) {
    if (value === undefined) continue;
    await settings.locator('label', { hasText: label }).locator('input').fill(String(value));
  }
  await page.getByRole('button', { name: 'Close settings' }).first().click();
}

test('Build speed shows its finite target and criterion, then stops at held twice', async ({ page }) => {
  test.setTimeout(90_000);
  await installMidiDrumInput(page, '__repeatedTimingMidiInput');
  await page.goto('/');
  await importExercise(page);
  await page.getByLabel('Select bars').click();
  await page.getByLabel('Bar 1', { exact: true }).check();
  await page.getByLabel('Close bar selection').click();
  await setMetronome(page, true);
  await enableWrittenNoteReference(page);
  await page.locator('#visual-metronome').click();
  await page.locator('#metronome-popover').getByLabel('Tempo in BPM').fill('70');
  await page.getByLabel('Close metronome settings').click();
  await setCoachSpeedSettings(page, { increase: 5 });
  await startCoachedRun(page);

  expect(
    await drivePasses(page, {
      passes: 2,
      beatsPerPass: 4,
      plans: [{ lateBeats: [] }, { lateBeats: [] }],
    }),
  ).toEqual({ consumed: 8, delivered: 8 });
  await expectCoachFinished(page);
  const status = page.locator('.adaptive-status');
  await expect(status).toContainText('Build speed to 75 BPM?');
  await expect(status).toContainText('Two consecutive clean full passes at 75 BPM');
  await page.getByRole('button', { name: 'Build speed to 75 BPM' }).click();
  await expect(page.getByRole('button', { name: 'Pause' })).toBeVisible();
  await expect(page.locator('.visual-metronome-label')).toHaveText('75 BPM');

  expect(
    await drivePasses(page, {
      passes: 2,
      beatsPerPass: 4,
      plans: [{ lateBeats: [] }, { lateBeats: [] }],
    }),
  ).toEqual({ consumed: 8, delivered: 8 });
  await expectCoachFinished(page);
  await expect(status).toContainText('75 held twice');
  await expect(page.locator('.visual-metronome-label')).toHaveText('75 BPM');
  await expect(page.getByRole('button', { name: 'Finish', exact: true })).toBeVisible();
  await expect(page.getByRole('button', { name: 'Retry Coach check' })).toBeVisible();
  await expect(page.getByRole('button', { name: /Build speed|Try slower|Back to/ })).toHaveCount(0);
  // Issue 771: the earned tempo survives the normal Finish action instead of
  // reverting to the tempo the speed check started from.
  await page.getByRole('button', { name: 'Finish', exact: true }).click();
  await expect(page.getByRole('button', { name: /Start/ })).toBeVisible();
  await expect(page.locator('.visual-metronome-label')).toHaveText('75 BPM');
});

test('Build speed ends after three failed attempts with a revisit to the prior tempo', async ({ page }) => {
  test.setTimeout(120_000);
  await installMidiDrumInput(page, '__repeatedTimingMidiInput');
  await page.goto('/');
  await importExercise(page);
  await page.getByLabel('Select bars').click();
  await page.getByLabel('Bar 1', { exact: true }).check();
  await page.getByLabel('Close bar selection').click();
  await setMetronome(page, true);
  await enableWrittenNoteReference(page);
  await page.locator('#visual-metronome').click();
  await page.locator('#metronome-popover').getByLabel('Tempo in BPM').fill('70');
  await page.getByLabel('Close metronome settings').click();
  await setCoachSpeedSettings(page, { increase: 5 });
  await startCoachedRun(page);

  await drivePasses(page, {
    passes: 2,
    beatsPerPass: 4,
    plans: [{ lateBeats: [] }, { lateBeats: [] }],
  });
  await expectCoachFinished(page);
  await page.getByRole('button', { name: 'Build speed to 75 BPM' }).click();
  await expect(page.getByRole('button', { name: 'Pause' })).toBeVisible();
  expect(
    await drivePasses(page, {
      passes: 3,
      beatsPerPass: 4,
      plans: [
        { lateBeats: [], missedBeats: [0] },
        { lateBeats: [], missedBeats: [0] },
        { lateBeats: [], missedBeats: [0] },
      ],
    }),
  ).toEqual({ consumed: 12, delivered: 9 });
  await expectCoachFinished(page);
  const status = page.locator('.adaptive-status');
  await expect(status).toContainText('Last demonstrated tempo: 70 BPM');
  await page.getByRole('button', { name: 'Back to 70 BPM' }).click();
  await expect(page.getByRole('button', { name: 'Pause' })).toBeVisible();
  await expect(page.locator('.visual-metronome-label')).toHaveText('70 BPM');
});

test('cancelling an active speed check restores the prior tempo', async ({ page }) => {
  test.setTimeout(90_000);
  await installMidiDrumInput(page, '__repeatedTimingMidiInput');
  await page.goto('/');
  await importExercise(page);
  await page.getByLabel('Select bars').click();
  await page.getByLabel('Bar 1', { exact: true }).check();
  await page.getByLabel('Close bar selection').click();
  // Issue 772: the player's own loop count must survive a cancelled speed
  // check; the Coach run forces one loop of its own.
  await page.locator('#loop-control-trigger').click();
  await page.getByRole('button', { name: '4 LOOPS', exact: true }).click();
  await setMetronome(page, true);
  await enableWrittenNoteReference(page);
  await page.locator('#visual-metronome').click();
  await page.locator('#metronome-popover').getByLabel('Tempo in BPM').fill('70');
  await page.getByLabel('Close metronome settings').click();
  await setCoachSpeedSettings(page, { increase: 5 });
  await startCoachedRun(page);

  await drivePasses(page, {
    passes: 2,
    beatsPerPass: 4,
    plans: [{ lateBeats: [] }, { lateBeats: [] }],
  });
  await expectCoachFinished(page);
  await page.getByRole('button', { name: 'Build speed to 75 BPM' }).click();
  await expect(page.getByRole('button', { name: 'Pause' })).toBeVisible();
  await expect(page.locator('.visual-metronome-label')).toHaveText('75 BPM');
  await page.getByRole('button', { name: 'Coach', exact: true }).click();
  await expect(page.locator('.visual-metronome-label')).toHaveText('70 BPM');
  await expect(page.locator('#loop-control-trigger')).toHaveText('1/4 LOOPS');
  await expect(page.locator('.adaptive-status')).toHaveCount(0);
  await expect(page.getByRole('button', { name: /Start/ })).toBeVisible();
});

test('a player at the tempo ceiling finishes with click on and no identical launch', async ({ page }) => {
  test.setTimeout(90_000);
  await installMidiDrumInput(page, '__repeatedTimingMidiInput');
  await page.goto('/');
  await importExercise(page);
  await page.getByLabel('Select bars').click();
  await page.getByLabel('Bar 1', { exact: true }).check();
  await page.getByLabel('Close bar selection').click();
  await setMetronome(page, true);
  await enableWrittenNoteReference(page);
  await page.locator('#visual-metronome').click();
  await page.locator('#metronome-popover').getByLabel('Tempo in BPM').fill('100');
  await page.getByLabel('Close metronome settings').click();
  await setCoachSpeedSettings(page, { max: 100, increase: 5 });
  await startCoachedRun(page);

  await drivePasses(page, {
    passes: 2,
    beatsPerPass: 4,
    plans: [{ lateBeats: [] }, { lateBeats: [] }],
  });
  await expectCoachFinished(page);
  await expect(page.locator('.adaptive-status')).toContainText('Two steady passes at your chosen tempo');
  await expect(page.locator('.adaptive-status')).not.toContainText('Build speed');
  await expect(page.getByRole('button', { name: 'Build speed to 100 BPM' })).toHaveCount(0);
  await expect(page.getByRole('button', { name: 'Finish', exact: true })).toBeVisible();
  await expect(page.getByRole('button', { name: 'Retry Coach check' })).toBeVisible();
  await expect(page.locator('.visual-metronome-label')).toHaveText('100 BPM');
});

for (const scenario of [
  { title: 'all five bars', selection: [], fullNotes: 20, focusNotes: 8, countIn: '0', focusText: 'bars 4 into 5' },
  { title: 'disjoint bars 2 and 5', selection: [2, 5], fullNotes: 8, focusNotes: 4, countIn: '1', focusText: 'bar 5' },
  { title: 'bar 5 alone', selection: [5], fullNotes: 4, focusNotes: 4, countIn: '0', focusText: 'bar 5' },
]) {
  test(`a repeated entry error focuses ${scenario.focusText} and checks ${scenario.title} once`, async ({ page }) => {
    test.setTimeout(75_000);
    await installMidiDrumInput(page, '__repeatedTimingMidiInput');
    await page.goto('/');
    await importExercise(page, false, false, 120, undefined, 5);
    if (scenario.selection.length > 0) {
      await page.getByLabel('Select bars').click();
      for (const bar of scenario.selection) {
        await page.getByLabel(`Bar ${bar}`, { exact: true }).check();
      }
      await page.getByLabel('Close bar selection').click();
    }
    await setMetronome(page, true);
    await page.locator('#visual-metronome').click();
    await setCountIn(page, scenario.countIn);
    await page.getByLabel('Close metronome settings').click();
    await enableWrittenNoteReference(page);
    await startCoachedRun(page);

    const entryNote = scenario.fullNotes - 4;
    const totalNotes = 3 * scenario.fullNotes + 2 * scenario.focusNotes;
    const playback = drivePasses(page, {
      passes: 5,
      beatsPerPass: scenario.fullNotes,
      plans: [
        { lateBeats: [], lateNoteIndices: [entryNote, entryNote + 2] },
        { lateBeats: [], lateNoteIndices: [entryNote, entryNote + 2] },
        { lateBeats: [], noteCount: scenario.focusNotes },
        { lateBeats: [], noteCount: scenario.focusNotes },
        { lateBeats: [] },
      ],
    });
    const status = page.locator('.adaptive-status');
    await expect(status).toContainText(`Focused pass 1 of 2. Play ${scenario.focusText}.`, { timeout: 25_000 });
    await expect(page.locator('.coach-guidance')).toContainText('Bar 5');
    await expect(status).toContainText('Focused pass 2 of 2');
    await expect(status).toContainText('Play the original selection once');
    await expectNoRepeatedTargetMarker(page);
    expect(await playback).toEqual({ consumed: totalNotes, delivered: totalNotes });
    await expect(status).toContainText('Original-selection check complete');
    await expect(page.locator('.coach-guidance')).toContainText(
      `${scenario.fullNotes} of ${scenario.fullNotes} on time`,
    );
    await expect(page.locator('.visual-metronome-label')).toHaveText('120 BPM');
    await expectCoachFinished(page);
  });
}

for (const scenario of [
  { name: 'held', final: { lateBeats: [] }, result: '16 of 16 on time (was 14). Held.', marked: false },
  {
    name: 'same late notes',
    final: { lateBeats: [10, 13] },
    result: '14 of 16 on time (was 14). Still difficult.',
    marked: true,
  },
  {
    name: 'a new miss',
    final: { lateBeats: [], missedBeats: [1] },
    result: '15 of 16 on time (was 14). Still difficult.',
    marked: true,
  },
  {
    name: 'no comparable input',
    final: { lateBeats: [], missedBeats: Array.from({ length: 16 }, (_, index) => index) },
    result: 'Inconclusive.',
    marked: true,
  },
]) {
  test(`the original-selection retest reports ${scenario.name} after two clean focused passes`, async ({ page }) => {
    test.setTimeout(75_000);
    await installMidiDrumInput(page, '__repeatedTimingMidiInput');
    await page.goto('/');
    await importExercise(page);
    await setMetronome(page, true);
    await enableWrittenNoteReference(page);
    await startCoachedRun(page);

    const playback = drivePasses(page, {
      passes: 5,
      plans: [
        { lateBeats: [10, 13] },
        { lateBeats: [10, 13] },
        { lateBeats: [], noteCount: 4 },
        { lateBeats: [], noteCount: 4 },
        scenario.final,
      ],
    });
    const status = page.locator('.adaptive-status');
    await expect(status).toContainText('Focused pass 1 of 2', { timeout: 22_000 });
    await expect(status).toContainText('Focused pass 2 of 2');
    await expect(status).toContainText('Play the original selection once');
    await expectNoRepeatedTargetMarker(page);
    expect(await playback).toEqual({
      consumed: 56,
      delivered: 56 - (scenario.final.missedBeats?.length ?? 0),
    });
    await expect(status).toContainText(scenario.result);
    await expectCoachFinished(page);
    if (scenario.marked) {
      await expect(page.locator('.repeated-target-ring')).toHaveCount(1);
    } else {
      await expectNoRepeatedTargetMarker(page);
    }
    await expect(page.getByRole('button', { name: 'Retry Coach check' })).toBeVisible();
    await expect(page.getByRole('dialog', { name: 'Session Complete' })).toHaveCount(0);
    await expect(page.locator('.coach-lesson-save')).toContainText('This lesson was saved on this device.');
    await expect(page.locator('.coach-lesson-recap')).toHaveCount(0);
    await page.getByRole('button', { name: 'Finish', exact: true }).click();
    await expectCoachFinished(page);
    await expect(page.locator('.adaptive-status')).toHaveCount(0);
    await expect(page.getByRole('button', { name: /Start practice/ })).toBeVisible();
    if (scenario.name === 'same late notes') {
      const coach = page.getByRole('button', { name: 'Coach', exact: true });
      if ((await coach.getAttribute('aria-pressed')) === 'true') await coach.click();
      await coach.click();
      await expect(page.locator('.coach-followup')).toContainText('Last time bar 3 was');
    }
  });
}

test('two comparable passes with the same late snare name it once in both views', async ({ page }) => {
  test.setTimeout(240_000);
  await installMidiDrumInput(page, '__repeatedTimingMidiInput');
  await page.goto('/');
  await importExercise(page, false, false, 120, 'stable-hat');
  await setMetronome(page, true);
  await enableWrittenNoteReference(page);
  await startCoachedRun(page);

  // Two full passes with the same two late snare positions: source bar 3
  // beat 3 (timeline beat 10) first, and bar 4 beat 2 (timeline beat 13)
  // later in score order.
  const { consumed, delivered } = await drivePasses(page, {
    passes: 2,
    plans: [{ lateBeats: [10, 13] }, { lateBeats: [10, 13] }],
  });
  expect(consumed).toBe(32);
  expect(delivered).toBe(32);

  // The boundary names exactly one target with its source bar and the
  // playable instruction; the click is audible, so it may name the click.
  const guidance = page.locator('.coach-guidance');
  await expect(guidance).toContainText('The snare on beat 3 landed late twice. Place it with the click.', {
    timeout: 15_000,
  });
  await expect(guidance).toContainText('Bar 3');
  await expect(guidance).toContainText('14 of 16 on time');
  // Just that target: the second recurring position is not named.
  expect(await guidance.textContent()).not.toContain('beat 2 landed late');
  // C05b4: the target is marked on the authored bar 3 beat 3 snare only —
  // not the other late position (bar 4 beat 2), not any other note.
  await expectRepeatedTargetMarker(page, {
    bar: 2,
    beat: 3,
    instrument: 'snare',
    authoredOrder: 10,
    instruction: 'Bar 3: The snare on beat 3 landed late twice. Place it with the click.',
  });
  const chord = page.locator('.score-note[data-midi-notes="38,42"]');
  await expect(chord.locator('.vf-notehead[data-authored-order="11"]')).toHaveCount(1);
  await expect(chord.locator('.vf-notehead[data-authored-order="11"] .repeated-target-ring')).toHaveCount(0);
  await expect(page.locator('.score-note[data-beat="13"] .repeated-target-ring')).toHaveCount(0);
  // The same single line survives the view switch unchanged, in both score
  // views, with no duplicate.
  await pauseFocusedPass(page);
  await selectDisplayMode(page, 'Highway');
  const instruction = 'Bar 3: The snare on beat 3 landed late twice. Place it with the click.';
  await expectHighwayTarget(page, 'snare', 10, instruction);
  await expect(page.locator('.highway-note[data-lane="hi_hat"][data-position="10"]')).toHaveCount(1);
  await expect(
    page.locator('.highway-note[data-lane="hi_hat"][data-position="10"] .highway-repeated-target'),
  ).toHaveCount(0);
  await expect(page.locator('.highway-note[data-position="13"] .highway-repeated-target')).toHaveCount(0);
  await page.setViewportSize({ width: 500, height: 900 });
  await expectHighwayTarget(page, 'snare', 10, instruction);
  await page.setViewportSize({ width: 1280, height: 720 });
  await expect(page.locator('.coach-guidance')).toHaveCount(1);
  await expect(page.locator('.coach-guidance')).toContainText(
    'The snare on beat 3 landed late twice. Place it with the click.',
  );
  await expect(page.locator('.coach-guidance')).toContainText('Bar 3');
  const readTransport = () =>
    page.evaluate(() => {
      const { currentBeat, transportTicks, transportBpm, continuationAdoptions } = (
        window as any
      ).rudiment.audioDiagnostics();
      return { currentBeat, transportTicks, transportBpm, continuationAdoptions };
    });
  const beforeSwitch = await readTransport();
  await selectDisplayMode(page, 'Notation');
  await expect(page.locator('.coach-guidance')).toHaveCount(1);
  await expect(page.locator('.coach-guidance')).toContainText('landed late twice');
  expect(await readTransport()).toEqual(beforeSwitch);

  // Compact width keeps the instruction visible on its own row.
  await page.setViewportSize({ width: 390, height: 844 });
  await expect(page.locator('.coach-guidance')).toBeVisible();
  await expect(page.locator('.coach-guidance')).toContainText('landed late twice');
  await page.setViewportSize({ width: 1280, height: 720 });
  await selectDisplayMode(page, 'Highway');
  await expectHighwayTarget(page, 'snare', 10, instruction);
  await page.getByRole('button', { name: 'Coach', exact: true }).click();
  await expectNoRepeatedTargetMarker(page);
});

test('two recurring kick misses outrank a repeated late snare in both views', async ({ page }) => {
  test.setTimeout(240_000);
  await installMidiDrumInput(page, '__repeatedTimingMidiInput');
  await page.goto('/');
  await importExercise(page, true);
  await setMetronome(page, true);
  await enableWrittenNoteReference(page);
  await startCoachedRun(page);

  const { consumed, delivered } = await drivePasses(page, {
    passes: 2,
    plans: [
      { lateBeats: [10], missedBeats: [12], kickBeats: [12] },
      { lateBeats: [10], missedBeats: [12], kickBeats: [12] },
    ],
  });
  expect(consumed).toBe(32);
  expect(delivered).toBe(30);

  const guidance = page.locator('.coach-guidance');
  await expect(guidance).toContainText('Bar 4');
  await expect(guidance).toContainText('The kick on beat 1 was missed twice. Play it on beat 1.', {
    timeout: 15_000,
  });
  expect(await guidance.textContent()).not.toContain('landed late twice');

  const instruction = 'Bar 4: The kick on beat 1 was missed twice. Play it on beat 1.';
  await expectRepeatedTargetMarker(page, { bar: 3, beat: 1, instrument: 'kick', authoredOrder: 12, instruction });
  await pauseFocusedPass(page);
  await selectDisplayMode(page, 'Highway');
  await expectHighwayTarget(page, 'kick', 12, instruction);
  await expect(page.locator('.coach-guidance')).toContainText('The kick on beat 1 was missed twice.');
  await selectDisplayMode(page, 'Notation');
  await expect(page.locator('.coach-guidance')).toContainText('The kick on beat 1 was missed twice.');
});

test('a MIDI setup edit interrupts Coach without starting another pass', async ({ page }) => {
  await installMidiDrumInput(page, '__repeatedTimingMidiInput', ['alternate-kit']);
  await page.addInitScript(() => localStorage.setItem('rudiment-midi-input', 'adaptive-kit'));
  await page.goto('/');
  await expect.poll(() => page.evaluate(() => (window as any).rudiment?.selectedMidiInputId?.())).toBe('adaptive-kit');

  await startCoachedRun(page);
  await page.evaluate(() => (window as any).rudiment.selectMidi('alternate-kit'));
  await expect.poll(() => page.evaluate(() => (window as any).rudiment?.selectedMidiInputId?.())).toBe('alternate-kit');
  await expectCoachFinished(page);
  await expect(page.locator('.coach-guidance')).toHaveCount(0);
});

test('editing the chosen tempo ends the check and the next start uses the new tempo', async ({ page }) => {
  await installMidiDrumInput(page, '__repeatedTimingMidiInput');
  await page.goto('/');
  await importExercise(page);
  await startCoachedRun(page);
  await page.locator('#visual-metronome').click();
  await page.locator('#metronome-popover').getByLabel('Tempo in BPM').fill('90');
  await page.getByLabel('Close metronome settings').click();
  await expectCoachFinished(page);
  await expect(page.locator('.coach-guidance')).toHaveCount(0);
  await expect(page.locator('.visual-metronome-label')).toHaveText('90 BPM');

  await page.locator('.start-button').click();
  await expect(page.getByRole('button', { name: 'Pause' })).toBeVisible();
  await expect(page.locator('.adaptive-status')).toContainText('Coach ready');
  await expect(page.locator('.visual-metronome-label')).toHaveText('90 BPM');
});

test('a MIDI comparison edit discards earlier evidence even after switching back', async ({ page }) => {
  test.setTimeout(240_000);
  await installMidiDrumInput(page, '__repeatedTimingMidiInput', ['alternate-kit']);
  await page.addInitScript(() => localStorage.setItem('rudiment-midi-input', 'adaptive-kit'));
  await page.goto('/');
  await importExercise(page);
  await setMetronome(page, true);
  await enableWrittenNoteReference(page);
  await startCoachedRun(page);

  const pass = { passes: 1, plans: [{ lateBeats: [10, 13] }] };
  expect(await drivePasses(page, pass)).toEqual({ consumed: 16, delivered: 16 });
  await expect(page.locator('.coach-guidance')).toContainText('14 of 16 on time', { timeout: 15_000 });
  await page.evaluate(() => (window as any).rudiment.selectMidi('alternate-kit'));
  await expectCoachFinished(page);
  await expect(page.locator('.coach-guidance')).toHaveCount(0);
  await page.evaluate(() => (window as any).rudiment.selectMidi('adaptive-kit'));
  await expect.poll(() => page.evaluate(() => (window as any).rudiment?.selectedMidiInputId?.())).toBe('adaptive-kit');
  await page.locator('.start-button').click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  expect(await drivePasses(page, pass)).toEqual({ consumed: 16, delivered: 16 });

  const guidance = page.locator('.coach-guidance');
  await expect(guidance).toContainText('14 of 16 on time', { timeout: 15_000 });
  // Matching errors must not inherit evidence from the ended comparison.
  expect(await guidance.textContent()).not.toContain('landed late twice');
  await pauseRun(page);
});

test('two canonically missed notes name the expected source note in both views', async ({ page }) => {
  test.setTimeout(240_000);
  await installMidiDrumInput(page, '__repeatedTimingMidiInput');
  await page.goto('/');
  await importExercise(page);
  await setMetronome(page, true);
  await enableWrittenNoteReference(page);
  await startCoachedRun(page);

  const { consumed, delivered } = await drivePasses(page, {
    passes: 2,
    plans: [
      { lateBeats: [], missedBeats: [10] },
      { lateBeats: [], missedBeats: [10] },
    ],
  });
  expect(consumed).toBe(32);
  expect(delivered).toBe(30);
  const guidance = page.locator('.coach-guidance');
  const instruction = 'Bar 3: The snare on beat 3 was missed twice. Play it on beat 3.';
  await expect(guidance).toContainText(instruction, { timeout: 15_000 });
  // C05b4: a winning repeated miss marks the absent hit's expected position.
  await expectRepeatedTargetMarker(page, {
    bar: 2,
    beat: 3,
    instrument: 'snare',
    authoredOrder: 10,
    instruction,
  });
  await pauseFocusedPass(page);
  const transportBeforeViewSwitch = await page.evaluate(() => {
    const audio = (window as any).rudiment.audioDiagnostics();
    return {
      activeRun: audio.activeRun,
      currentBeat: audio.currentBeat,
      runMetronome: audio.runMetronome,
      transportBpm: audio.transportBpm,
    };
  });

  await selectDisplayMode(page, 'Highway');
  await expect(guidance).toHaveCount(1);
  await expect(guidance).toContainText(instruction);
  await selectDisplayMode(page, 'Notation');
  await expect(guidance).toHaveCount(1);
  await expect(guidance).toContainText(instruction);
  expect(
    await page.evaluate(() => {
      const audio = (window as any).rudiment.audioDiagnostics();
      return {
        activeRun: audio.activeRun,
        currentBeat: audio.currentBeat,
        runMetronome: audio.runMetronome,
        transportBpm: audio.transportBpm,
      };
    }),
  ).toEqual(transportBeforeViewSwitch);
});

test('with the click off the instruction refers to the pulse', async ({ page }) => {
  test.setTimeout(240_000);
  await installMidiDrumInput(page, '__repeatedTimingMidiInput');
  await page.goto('/');
  await importExercise(page);
  await setMetronome(page, false);
  await enableWrittenNoteReference(page);
  await startCoachedRun(page);

  const { consumed, delivered } = await drivePasses(page, {
    passes: 2,
    plans: [{ lateBeats: [10, 13] }, { lateBeats: [10, 13] }],
  });
  expect(consumed).toBe(32);
  expect(delivered).toBe(32);

  const guidance = page.locator('.coach-guidance');
  await expect(guidance).toContainText('14 of 16 on time', { timeout: 15_000 });
  await expect(guidance).toContainText('The snare on beat 3 landed late twice. Place it with the pulse.', {
    timeout: 15_000,
  });
  // The pulse wording never claims an audible click.
  expect(await guidance.textContent()).not.toContain('with the click');
  await pauseFocusedPass(page);
  await selectDisplayMode(page, 'Highway');
  await expectHighwayTarget(
    page,
    'snare',
    10,
    'Bar 3: The snare on beat 3 landed late twice. Place it with the pulse.',
  );
});

test('a repeated miss in a noncontiguous selection marks the source bar', async ({ page }) => {
  test.setTimeout(120_000);
  await installMidiDrumInput(page, '__repeatedTimingMidiInput', ['alternate-kit']);
  await page.addInitScript(() => localStorage.setItem('rudiment-midi-input', 'adaptive-kit'));
  await page.goto('/');
  await importExercise(page);
  await page.getByLabel('Select bars').click();
  await page.getByLabel('Bar 1', { exact: true }).check();
  await page.getByLabel('Bar 3', { exact: true }).check();
  await page.getByLabel('Close bar selection').click();
  await setMetronome(page, true);
  await enableWrittenNoteReference(page);
  await startCoachedRun(page);

  const report = await drivePasses(page, {
    passes: 2,
    beatsPerPass: 8,
    plans: [
      { lateBeats: [], missedBeats: [6] },
      { lateBeats: [], missedBeats: [6] },
    ],
  });
  expect(report).toEqual({ consumed: 16, delivered: 14 });
  const instruction = 'Bar 3: The snare on beat 3 was missed twice. Play it on beat 3.';
  await expect(page.locator('.coach-guidance')).toContainText(instruction, { timeout: 15_000 });
  await expectRepeatedTargetMarker(page, { bar: 2, beat: 3, instrument: 'snare', authoredOrder: 10, instruction });

  await pauseFocusedPass(page);
  await selectDisplayMode(page, 'Highway');
  // The focused run contains only bar 3 and uses that source bar's origin.
  await expectHighwayTarget(page, 'snare', 10, instruction);
  await page.evaluate(() => (window as any).rudiment.selectMidi('alternate-kit'));
  await expectNoRepeatedTargetMarker(page);
  await expectCoachFinished(page);
  await expect(page.locator('.adaptive-status')).toHaveCount(0);
  await expect(page.getByRole('button', { name: /Start practice/ })).toBeVisible();
});

test('one comparable pass alone is a fact and names no recurrence', async ({ page }) => {
  test.setTimeout(180_000);
  await installMidiDrumInput(page, '__repeatedTimingMidiInput');
  await page.goto('/');
  await importExercise(page);
  await setMetronome(page, true);
  await enableWrittenNoteReference(page);
  await startCoachedRun(page);

  const { consumed } = await drivePasses(page, {
    passes: 1,
    plans: [{ lateBeats: [13] }],
  });
  expect(consumed).toBe(16);

  const guidance = page.locator('.coach-guidance');
  // The ordinary factual result is present, but nothing is called repeated.
  await expect(guidance).toContainText('of 16 on time', { timeout: 15_000 });
  await expect(guidance).toContainText('late in bar 4');
  expect(await guidance.textContent()).not.toContain('landed late twice');
  await expectNoRepeatedTargetMarker(page);
  await selectDisplayMode(page, 'Highway');
  await expectNoRepeatedTargetMarker(page);
  await pauseRun(page);
});

test('disjoint late positions finish after two mixed passes with no repeated marker', async ({ page }) => {
  test.setTimeout(240_000);
  await installMidiDrumInput(page, '__repeatedTimingMidiInput');
  await page.goto('/');
  await importExercise(page);
  await setMetronome(page, true);
  await enableWrittenNoteReference(page);
  await startCoachedRun(page);
  const bpmBefore = await page.evaluate(() => (window as any).rudiment.audioDiagnostics().transportBpm);

  // Recovery A: two mixed passes give feedback and finish the check; no
  // third forced "final check" is launched.
  const { consumed } = await drivePasses(page, {
    passes: 2,
    plans: [{ lateBeats: [10], missedBeats: [14] }, { lateBeats: [1] }],
  });
  expect(consumed).toBe(32);
  const guidance = page.locator('.coach-guidance');
  await expect(guidance).toContainText('One late in bar 1', { timeout: 15_000 });
  await expect(page.locator('.adaptive-status')).toContainText('Two passes heard');
  await expectCoachFinished(page);

  await expect(guidance).toHaveCount(1);
  await expect(guidance).toContainText('of 16 on time');
  const text = await guidance.textContent();
  expect(text).not.toContain('landed late twice');
  // No repeated target was selected, so no note is marked.
  await expectNoRepeatedTargetMarker(page);
  await selectDisplayMode(page, 'Highway');
  await expectNoRepeatedTargetMarker(page);
  expect(await page.evaluate(() => (window as any).rudiment.audioDiagnostics().transportBpm)).toBe(bpmBefore);
  await page.locator('#visual-metronome').click();
  await expect(page.locator('#metronome-popover .metronome-enabled input')).toBeChecked();
  await page.getByLabel('Close metronome settings').click();
});

test('the repeated target marker survives view changes and reflow, then clears on Coach exit', async ({ page }) => {
  test.setTimeout(240_000);
  await installMidiDrumInput(page, '__repeatedTimingMidiInput');
  await page.goto('/');
  await importExercise(page);
  await setMetronome(page, true);
  await enableWrittenNoteReference(page);
  await startCoachedRun(page);

  const report = await drivePasses(page, {
    passes: 2,
    plans: [{ lateBeats: [10] }, { lateBeats: [10] }],
  });
  expect(report).toEqual({ consumed: 32, delivered: 32 });
  const instruction = 'Bar 3: The snare on beat 3 landed late twice. Place it with the click.';
  await expect(page.locator('.coach-guidance')).toContainText(instruction, { timeout: 30_000 });
  const target = { bar: 2, beat: 3, instrument: 'snare', authoredOrder: 10, instruction };
  await expectRepeatedTargetMarker(page, target);
  await pauseFocusedPass(page);

  // The active marker survives switching to Highway and back: the notation is
  // re-rendered on return and the ring is re-engraved from the same target.
  await selectDisplayMode(page, 'Highway');
  await expect(page.locator('.coach-guidance')).toContainText(instruction);
  await selectDisplayMode(page, 'Notation');
  await expectRepeatedTargetMarker(page, target);

  // A reflow (narrow viewport forcing a different system layout) re-renders
  // the notation; the marker is re-engraved from the unchanged target.
  await page.setViewportSize({ width: 500, height: 900 });
  await expectRepeatedTargetMarker(page, target);
  await page.setViewportSize({ width: 1280, height: 720 });
  await expectRepeatedTargetMarker(page, target);

  // Reset clears the displayed target without erasing adaptive session state;
  // switching views afterward must not re-engrave stale cached target data.
  await page.locator('.restart-button').click();
  await expectNoRepeatedTargetMarker(page);
  await selectDisplayMode(page, 'Highway');
  await selectDisplayMode(page, 'Notation');
  await expectNoRepeatedTargetMarker(page);

  // Exiting Coach also leaves no stale marker.
  await page.getByRole('button', { name: 'Coach' }).click();
  await expectNoRepeatedTargetMarker(page);
});

test('authored order marks the second same-position snare head, not the stable hat', async ({ page }) => {
  await page.goto('/');
  await importExercise(page, false, false, 120, 'duplicate-snare');
  const firstTarget = {
    bar: 2,
    offset_micro_beats: 2_000_000,
    instrument: 'snare',
    authored_order: 10,
    instruction: 'Bar 3: practise the first snare note.',
  };
  const target = { ...firstTarget, authored_order: 11, instruction: 'Bar 3: practise the second snare note.' };
  await page.evaluate((selected) => (window as any).rudiment.setRepeatedTarget(selected), firstTarget);
  const marked = page.locator('.score-note[data-repeated-target="true"]');
  await expect(marked).toHaveCount(1);
  await expect(marked).toHaveAttribute('data-target-head-index', '0');
  await expect(marked.locator('.vf-notehead').nth(0).locator('.repeated-target-ring')).toHaveCount(1);

  // Replace the target at the same score position with a distinct authored
  // same-voice event. The ring must move to its head, not the stable hat.
  await page.evaluate((selected) => (window as any).rudiment.setRepeatedTarget(selected), target);

  await expect(marked).toHaveAttribute('data-target-authored-order', '11');
  await expect(marked).toHaveAttribute('data-target-head-index', '1');
  const markedHead = marked.locator('.vf-notehead').nth(1);
  await expect(markedHead).toHaveAttribute('data-authored-order', '11');
  await expect(markedHead.locator('.repeated-target-ring')).toHaveCount(1);
  await expect(marked.locator('.vf-notehead').nth(0).locator('.repeated-target-ring')).toHaveCount(0);
  await expect(marked.locator('.vf-notehead').nth(2).locator('.repeated-target-ring')).toHaveCount(0);
  await expect(markedHead.locator('.repeated-target-ring')).toHaveAttribute('aria-label', target.instruction);

  await importExercise(page, true);
  await expectNoRepeatedTargetMarker(page);
});

test('Highway replaces a target and clears it on restart and exercise change', async ({ page }) => {
  await page.goto('/');
  await importExercise(page);
  await selectDisplayMode(page, 'Highway');
  const first = page.locator('.highway-note[data-position="0"][data-lane="snare"]');
  const second = page.locator('.highway-note[data-position="1"][data-lane="snare"]');
  const setTarget = async (note: typeof first, authoredOrder: number, instruction: string) => {
    const expectedId = await note.getAttribute('data-note-id');
    await page.evaluate((target) => (window as any).rudiment.setRepeatedTarget(target), {
      bar: 0,
      offset_micro_beats: authoredOrder * 1_000_000,
      instrument: 'snare',
      authored_order: authoredOrder,
      expected_id: expectedId,
      instruction,
    });
  };
  await setTarget(first, 0, 'Bar 1: Play the first snare.');
  await expectHighwayTarget(page, 'snare', 0, 'Bar 1: Play the first snare.');
  await setTarget(second, 1, 'Bar 1: Play the second snare.');
  await expectHighwayTarget(page, 'snare', 1, 'Bar 1: Play the second snare.');
  await expect(first).not.toHaveAttribute('aria-label', /Play the first snare/);
  await setTarget(second, 1, 'Bar 1: Place the second snare with the pulse.');
  await expectHighwayTarget(page, 'snare', 1, 'Bar 1: Place the second snare with the pulse.');

  await page.getByRole('button', { name: /Start performance/ }).click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await page.locator('.restart-button').click();
  await expectNoRepeatedTargetMarker(page);
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await pauseRun(page);
  await setTarget(second, 1, 'Bar 1: Play the second snare.');
  await expectHighwayTarget(page, 'snare', 1, 'Bar 1: Play the second snare.');
  await importExercise(page, true);
  await expectNoRepeatedTargetMarker(page);
});

test('a kick-only offset is localized and survives both score views', async ({ page }) => {
  test.setTimeout(240_000);
  await installMidiDrumInput(page, '__repeatedTimingMidiInput');
  await page.goto('/');
  await importExercise(page, false, true);
  await setMetronome(page, true);
  await enableWrittenNoteReference(page);
  await startCoachedRun(page);

  const { consumed, delivered } = await drivePasses(page, {
    passes: 1,
    plans: [
      {
        lateBeats: [],
        earlyBeats: [0, 2, 4, 6, 8, 10, 12, 14],
        kickBeats: [0, 2, 4, 6, 8, 10, 12, 14],
      },
    ],
  });
  expect(consumed).toBe(16);
  expect(delivered).toBe(16);

  const guidance = page.locator('.coach-guidance');
  await expect(guidance).toContainText('The kick is landing early. Place it with the click.', { timeout: 15_000 });
  expect(await guidance.textContent()).not.toContain('Overall timing');
  await expectNoRepeatedTargetMarker(page);
  await pauseRun(page);
  await selectDisplayMode(page, 'Highway');
  await expect(page.locator('.coach-guidance')).toHaveCount(1);
  await expect(page.locator('.coach-guidance')).toContainText('The kick is landing early. Place it with the click.');
  await expectNoRepeatedTargetMarker(page);
  await selectDisplayMode(page, 'Notation');
  await expect(page.locator('.coach-guidance')).toHaveCount(1);
  await expect(page.locator('.coach-guidance')).toContainText('The kick is landing early. Place it with the click.');
});

test('a delayed handoff keeps kick advice and launches one successor after drain', async ({ page }) => {
  test.setTimeout(240_000);
  await installMidiDrumInput(page, '__repeatedTimingMidiInput');
  await page.goto('/');
  // Observe actual successor starts and replay the exact transport frame that
  // first publishes the drained advice. This exercises the real frame ->
  // retained-scorer -> adaptive-advance path twice, rather than calling the
  // once-only claim helper directly.
  await page.evaluate(() => {
    const runtime = window as any;
    const app = runtime.rudiment;
    const originalStartAudio = app.startAudio.bind(app);
    runtime.__delayedHandoffProbe = {
      continuationLaunches: 0,
      duplicateEnabled: false,
      duplicateDelivered: false,
    };
    app.startAudio = (
      options: any,
      frame: (...args: any[]) => void,
      done: (...args: any[]) => void,
      handoff: (...args: any[]) => void,
    ) => {
      const probe = runtime.__delayedHandoffProbe;
      if (options.continuation) probe.continuationLaunches += 1;
      const observedFrame = (...args: any[]) => {
        frame(...args);
        if (!options.continuation || !probe.duplicateEnabled || probe.duplicateDelivered) return;
        // Replay this exact transport frame before returning to the scheduler.
        // Keep doing so until the delayed scorer publishes its boundary cue;
        // therefore the completion frame itself is delivered twice.
        frame(...args);
        queueMicrotask(() => {
          const guidance = document.querySelector('.coach-guidance')?.textContent ?? '';
          if (guidance.includes('The kick is landing early. Place it with the pulse.')) {
            probe.duplicateDelivered = true;
          }
        });
      };
      return originalStartAudio(options, observedFrame, done, handoff);
    };
  });
  // The exercise itself is authored at 240 BPM: a coach session launches at
  // the material's tempo, so the transport really runs at 240. One beat is
  // 250 ms there, so the last hat's decision frontier (target + 2×100 ms =
  // +0.8 beats) sits past the handoff point (boundary − ~0.52 beats): its
  // scorer is genuinely unsettled when the transport hands off to the
  // seamless placeholder, and the retained ledger settles on the
  // successor's frames — the real delayed drain.
  await importExercise(page, false, true, 240);
  // Click and count-in off: the boundary must hand off seamlessly, and the
  // instruction refers to the pulse.
  await setMetronome(page, false);
  await enableWrittenNoteReference(page);
  await startCoachedRun(page);
  // The coach launches at the material's own 240 BPM; wait for the transport
  // to actually reach it before capturing the unchanged-BPM baseline.
  await expect.poll(() => page.evaluate(() => (window as any).rudiment.audioDiagnostics().transportBpm)).toBe(240);
  const bpmBefore = await page.evaluate(() => (window as any).rudiment.audioDiagnostics().transportBpm);
  const barsBefore = await page.evaluate(() => document.querySelectorAll('.score-bar-highlight.selected').length);

  // One pass: every kick 25 ms early, hats on time. The pass ends with the
  // final hat still unsettled, so the boundary hands off before settlement.
  const { consumed, delivered } = await drivePasses(page, {
    passes: 1,
    plans: [
      {
        lateBeats: [],
        earlyBeats: [0, 2, 4, 6, 8, 10, 12],
        kickBeats: [0, 2, 4, 6, 8, 10, 12, 14],
      },
    ],
  });
  expect(consumed).toBe(16);
  expect(delivered).toBe(16);
  await page.evaluate(() => {
    (window as any).__delayedHandoffProbe.duplicateEnabled = true;
  });

  // The outgoing scorer settles on a successor frame that is delivered twice.
  // Exactly one successor launch publishes one kick/pulse instruction (click
  // is off), while the tempo and selection stay unchanged.
  const guidance = page.locator('.coach-guidance');
  await expect(guidance).toHaveCount(1, { timeout: 20_000 });
  await expect(guidance).toContainText('The kick is landing early. Place it with the pulse.');
  expect(await guidance.textContent()).not.toContain('Overall timing');
  await expect
    .poll(() => page.evaluate(() => (window as any).__delayedHandoffProbe.duplicateDelivered as boolean))
    .toBe(true);
  expect(await page.evaluate(() => (window as any).__delayedHandoffProbe.continuationLaunches as number)).toBe(1);
  await expect
    .poll(() => page.evaluate(() => (window as any).rudiment.audioDiagnostics().transportBpm))
    .toBe(bpmBefore);
  expect(await page.evaluate(() => document.querySelectorAll('.score-bar-highlight.selected').length)).toBe(barsBefore);
  await pauseRun(page);
});

startupTest(
  'the stored lesson becomes a fresh follow-up check, outranks the clue, and retires after a clean run',
  async ({ page }) => {
    test.setTimeout(240_000);
    await installMidiDrumInput(page, '__repeatedTimingMidiInput');
    await page.goto('/');
    await importExercise(page);
    await setMetronome(page, true);
    await enableWrittenNoteReference(page);
    await page.evaluate(() => {
      const w = window as any;
      const api = w.rudiment;
      const save = api.saveCoachLesson.bind(api);
      api.saveCoachLesson = async (value: unknown) => {
        w.__lastCoachLesson = value;
        return save(value);
      };
    });
    // Start from the real Coach toggle.
    await startCoachedRun(page);

    // Repeated 14/16 pattern: two full passes miss the same late snare, Coach
    // selects that target, its focused passes are clean, then it misses again in
    // the original full run.
    const playback = drivePasses(page, {
      passes: 5,
      plans: [
        { lateBeats: [10, 13] },
        { lateBeats: [10, 13] },
        { lateBeats: [], noteCount: 4 },
        { lateBeats: [], noteCount: 4 },
        { lateBeats: [10, 13] },
      ],
    });
    const status = page.locator('.adaptive-status');
    await expect(status).toContainText('Focused pass 1 of 2', { timeout: 22_000 });
    expect(await playback).toEqual({ consumed: 56, delivered: 56 });
    await expect(status).toContainText('Still difficult.');
    await expectCoachFinished(page);
    await expect(page.locator('.repeated-target-ring')).toHaveCount(1);
    await expect(page.locator('.coach-lesson-save')).toContainText('This lesson was saved on this device.');
    const savedLesson = await page.evaluate(() => (window as any).__lastCoachLesson);
    expect(savedLesson.retest.status).toBe('target_unresolved');
    expect(savedLesson.target.bar).toBe(2);
    // The stored record distinguishes the player's original click from any
    // focused assistance, and carries the target note's own late error rather
    // than only the whole-run signed mean.
    expect(savedLesson.support).toMatchObject({ metronome: true, subdivision: 1 });
    expect(typeof savedLesson.support.focused_eighth_click).toBe('boolean');
    expect(savedLesson.retest.target_signed_error_ms).toBeGreaterThan(0);

    // Finish and re-enter Coach: the follow-up hint replaces the generic recap.
    await page.getByRole('button', { name: 'Finish', exact: true }).click();
    await expectCoachFinished(page);
    const coach = page.getByRole('button', { name: 'Coach', exact: true });
    if ((await coach.getAttribute('aria-pressed')) === 'true') await coach.click();
    await coach.click();
    const followup = page.locator('.coach-followup');
    await expect(followup).toContainText('Last time bar 3 was late. Let’s check it in the full run.', {
      timeout: 15_000,
    });

    // Seed a matching Performance clue: the lesson hint still owns the slot.
    await page.evaluate(async (lesson) => {
      const bpm = lesson.tempo.actual_bpm ?? lesson.tempo.target_bpm;
      const observed = Array.from({ length: 14 }, () => ({
        timestamp_ms: 1000,
        instrument: 'snare',
        velocity: 100,
        source: 'midi',
        raw_note: 38,
        raw_channel: 9,
      }));
      await (window as any).rudiment.saveSession({
        id: 'c11b-clue',
        endedAt: new Date(Date.now() - 60_000).toISOString(),
        exerciseId: lesson.material.exercise_id,
        exerciseTitle: 'Imported exercise',
        exerciseHash: lesson.material.content_hash,
        bpm,
        inputMode: 'midi',
        scoringVersion: 'v5',
        toleranceMs: 60,
        latencyMs: 0,
        summary: {
          // Keep this clue below the two-star warm-up threshold so the restored
          // import still owns startup after the reload.
          score: 60,
          matched: 14,
          expected: 16,
          missed: 2,
          extras: 0,
          wrong_instrument: 0,
          mean_abs_error_ms: 20,
          signed_mean_error_ms: 8,
          timing_consistency_ms: 10,
          scoring_version: 'v5',
          results: [],
        },
        observed,
        schemaVersion: 1,
        mode: 'performance',
      });
      // A second comparable clue at the fresh-start tempo proves the same slot
      // remains available after Start fresh.
      await (window as any).rudiment.saveSession({
        id: 'c11b-clue-60',
        endedAt: new Date(Date.now() - 30_000).toISOString(),
        exerciseId: lesson.material.exercise_id,
        exerciseTitle: 'Imported exercise',
        exerciseHash: lesson.material.content_hash,
        bpm: 60,
        inputMode: 'midi',
        scoringVersion: 'v5',
        toleranceMs: 60,
        latencyMs: 0,
        summary: {
          score: 60,
          matched: 14,
          expected: 16,
          missed: 2,
          extras: 0,
          wrong_instrument: 0,
          mean_abs_error_ms: 20,
          signed_mean_error_ms: 8,
          timing_consistency_ms: 10,
          scoring_version: 'v5',
          results: [],
        },
        observed,
        schemaVersion: 1,
        mode: 'performance',
      });
    }, savedLesson);
    await page.reload();
    await expect
      .poll(() => page.evaluate(() => (window as any).rudiment?.selectedMidiInputId?.()))
      .toBe('adaptive-kit');
    // Start from a clearly different context: displaying the hint must not
    // change tempo or click before the player starts the check.
    await page.locator('#visual-metronome').click();
    await page.locator('#metronome-popover').getByLabel('Tempo in BPM').fill('60');
    await page.locator('#metronome-popover .metronome-enabled input').uncheck();
    await page.getByLabel('Close metronome settings').click();
    await expect(page.locator('.visual-metronome-label')).toHaveText('60 BPM');
    const reloadedCoach = page.getByRole('button', { name: 'Coach', exact: true });
    if ((await reloadedCoach.getAttribute('aria-pressed')) !== 'true') await reloadedCoach.click();
    await expect(page.locator('.coach-followup')).toContainText(
      'Last time bar 3 was late. Let’s check it in the full run.',
      { timeout: 15_000 },
    );
    await expect(page.locator('.visual-metronome-label')).toHaveText('60 BPM');
    // One ranked entry slot: the seeded Performance clue does not stack beside it.
    await expect(page.locator('.coach-clue')).toHaveCount(0);

    // Coach off clears the reminder without leaving stored context applied.
    await reloadedCoach.click();
    await expect(page.locator('.coach-followup')).toHaveCount(0);
    await expect(page.locator('.visual-metronome-label')).toHaveText('60 BPM');
    await reloadedCoach.click();
    await expect(page.locator('.coach-followup')).toContainText('Last time bar 3 was late.', { timeout: 15_000 });

    // Start fresh ignores the hint for this entry without deleting history or
    // changing the player's tempo and click; the Performance clue remains in
    // the same slot.
    await page.getByRole('button', { name: 'Start fresh' }).click();
    await expect(page.locator('.coach-followup')).toHaveCount(0);
    await expect(page.locator('.visual-metronome-label')).toHaveText('60 BPM');
    await expect(page.locator('.coach-clue')).toContainText('2 misses', { timeout: 15_000 });
    await page.locator('#visual-metronome').click();
    await expect(page.locator('#metronome-popover .metronome-enabled input')).not.toBeChecked();
    await page.getByLabel('Close metronome settings').click();
    const historyStillStored = await page.evaluate(async (material) => {
      return Boolean(await (window as any).rudiment.loadLatestCoachLesson(material));
    }, savedLesson.material);
    expect(historyStillStored).toBe(true);

    // Re-enter Coach, accept the hint by starting, and run a fresh clean full
    // check. The stored tempo and click are applied at Start, then retire it.
    await reloadedCoach.click();
    await reloadedCoach.click();
    await expect(page.locator('.coach-followup')).toContainText('Last time bar 3 was late.', { timeout: 15_000 });
    await page.locator('.start-button').click();
    await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible({ timeout: 15_000 });
    await expect(page.locator('.visual-metronome-label')).toHaveText('120 BPM');
    expect(
      await drivePasses(page, {
        passes: 2,
        plans: [{ lateBeats: [] }, { lateBeats: [] }],
      }),
    ).toEqual({ consumed: 32, delivered: 32 });
    await expectCoachFinished(page);
    await page.getByRole('button', { name: 'Finish', exact: true }).click();
    await expectCoachFinished(page);
    if ((await reloadedCoach.getAttribute('aria-pressed')) === 'true') await reloadedCoach.click();
    await reloadedCoach.click();
    await expect(page.locator('.coach-followup')).toHaveCount(0);
  },
);

startupTest(
  'a finished Coach lesson is saved, recapped on re-entry, can be forgotten, and reports a failed save',
  async ({ page }) => {
    test.setTimeout(75_000);
    await installMidiDrumInput(page, '__repeatedTimingMidiInput');
    await page.goto('/');
    await importExercise(page);
    await page.getByLabel('Select bars').click();
    await page.getByLabel('Bar 1', { exact: true }).check();
    await page.getByLabel('Close bar selection').click();
    await setMetronome(page, true);
    await enableWrittenNoteReference(page);
    await startCoachedRun(page);

    await page.evaluate(async () => {
      const w = window as any;
      w.__coachSaveResults = [];
      const api = w.rudiment;
      const orig = api.saveCoachLesson.bind(api);
      api.saveCoachLesson = async (value: unknown) => {
        try {
          const r = await orig(value);
          w.__coachSaveResults.push({ ok: true, value, r });
          return r;
        } catch (e: any) {
          w.__coachSaveResults.push({ ok: false, value, e: String(e) });
          throw e;
        }
      };
    });
    expect(
      await drivePasses(page, {
        passes: 2,
        beatsPerPass: 4,
        plans: [{ lateBeats: [] }, { lateBeats: [] }],
      }),
    ).toEqual({ consumed: 8, delivered: 8 });
    await expectCoachFinished(page);
    await expect(page.locator('.coach-lesson-save')).toContainText('This lesson was saved on this device.', {
      timeout: 15_000,
    });
    const saveResults = await page.evaluate(() => (window as any).__coachSaveResults);
    expect(saveResults).toHaveLength(1);
    expect(saveResults[0].r).toMatchObject({ saved: true });
    expect(
      await page.evaluate(async () => {
        const lesson = (window as any).__coachSaveResults[0].value;
        return (window as any).rudiment.loadLatestCoachLesson(lesson.material);
      }),
    ).toMatchObject({ lesson_id: saveResults[0].value.lesson_id });

    // Re-enter Coach on the same material and see the dated recap.
    await page.getByRole('button', { name: 'Coach', exact: true }).click(); // off
    await page.getByRole('button', { name: 'Coach', exact: true }).click(); // on
    await expect(page.locator('.coach-lesson-recap')).toContainText('Last lesson', { timeout: 15_000 });
    await expect(page.locator('.coach-lesson-recap')).toContainText('4 of 4 on time');

    // A later check on the same material is a distinct attempt and replaces
    // the compact recap rather than colliding with the first attempt.
    await page.locator('.start-button').click();
    await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible({ timeout: 15_000 });
    await expect(page.locator('.coach-lesson-recap')).toHaveCount(0);
    expect(
      await drivePasses(page, {
        passes: 2,
        beatsPerPass: 4,
        plans: [{ lateBeats: [] }, { lateBeats: [] }],
      }),
    ).toEqual({ consumed: 8, delivered: 8 });
    await expectCoachFinished(page);
    await expect(page.locator('.coach-lesson-save')).toContainText('This lesson was saved on this device.', {
      timeout: 15_000,
    });
    const repeatedSaveResults = await page.evaluate(() => (window as any).__coachSaveResults);
    expect(repeatedSaveResults).toHaveLength(2);
    expect(repeatedSaveResults[1].r).toMatchObject({ saved: true });
    expect(repeatedSaveResults[1].value.attempt_id).not.toBe(repeatedSaveResults[0].value.attempt_id);
    expect(
      await page.evaluate(async () => {
        const lesson = (window as any).__coachSaveResults[1].value;
        return (window as any).rudiment.loadLatestCoachLesson(lesson.material);
      }),
    ).toMatchObject({ lesson_id: repeatedSaveResults[1].value.lesson_id });

    const material = repeatedSaveResults[1].value.material;
    const previousIds = repeatedSaveResults.map((save: any) => save.value.attempt_id);
    await page.reload();
    await expect
      .poll(() => page.evaluate(() => (window as any).rudiment?.selectedMidiInputId?.()))
      .toBe('adaptive-kit');
    await page.getByLabel('Select bars').click();
    await page.getByLabel('Bar 1', { exact: true }).check();
    await page.getByLabel('Close bar selection').click();
    await setMetronome(page, true);
    await enableWrittenNoteReference(page);
    await startCoachedRun(page);
    expect(
      await drivePasses(page, {
        passes: 2,
        beatsPerPass: 4,
        plans: [{ lateBeats: [] }, { lateBeats: [] }],
      }),
    ).toEqual({ consumed: 8, delivered: 8 });
    await expectCoachFinished(page);
    await expect(page.locator('.coach-lesson-save')).toContainText('This lesson was saved on this device.');
    const afterReload = await page.evaluate(
      (material) => (window as any).rudiment.loadLatestCoachLesson(material),
      material,
    );
    expect(afterReload.attempt_id).toBeTruthy();
    expect(previousIds).not.toContain(afterReload.attempt_id);

    // Hold the next recap read across Forget; it has already obtained the old record.
    await page.getByRole('button', { name: 'Coach', exact: true }).click(); // off
    await page.evaluate(() => {
      const w = window as any;
      const load = w.rudiment.loadLatestCoachLesson.bind(w.rudiment);
      w.rudiment.loadLatestCoachLesson = async (material: unknown) => {
        w.rudiment.loadLatestCoachLesson = load;
        const lesson = await load(material);
        return new Promise((resolve) => {
          w.__resolveStaleRecap = () => resolve(lesson);
        });
      };
    });
    await page.getByRole('button', { name: 'Coach', exact: true }).click(); // on
    await expect.poll(() => page.evaluate(() => typeof (window as any).__resolveStaleRecap)).toBe('function');
    await page.getByRole('button', { name: 'Open settings' }).click();
    const forget = page.getByRole('button', { name: 'Forget Coach history' });
    await forget.click();
    await expect(forget).toBeEnabled();
    await page.evaluate(async () => {
      (window as any).__resolveStaleRecap();
      // Give the completed promise and pending UI effects an opportunity to render.
      await new Promise<void>((resolve) => requestAnimationFrame(() => requestAnimationFrame(() => resolve())));
    });
    expect(
      await page.evaluate((material) => (window as any).rudiment.loadLatestCoachLesson(material), material),
    ).toBeNull();
    await page.getByRole('dialog').getByLabel('Close settings').click();
    await expect(page.locator('.coach-lesson-recap')).toHaveCount(0);

    // A failed save leaves the lesson usable for this session only.
    await page.evaluate(() => {
      const api = (window as any).rudiment;
      api.saveCoachLesson = async () => {
        throw new Error('disk full');
      };
    });
    await page.locator('.start-button').click();
    await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible({ timeout: 15_000 });
    expect(
      await drivePasses(page, {
        passes: 2,
        beatsPerPass: 4,
        plans: [{ lateBeats: [] }, { lateBeats: [] }],
      }),
    ).toEqual({ consumed: 8, delivered: 8 });
    await expectCoachFinished(page);
    await expect(page.locator('.coach-lesson-save')).toContainText('This lesson will last for this session only.', {
      timeout: 15_000,
    });
  },
);
