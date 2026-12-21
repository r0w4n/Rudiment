import type { Page } from '@playwright/test';
import { test, expect, setCountIn } from './fixtures';

// Issue #515 (Coach 3/4): every coach decision must surface the learning
// policy's own explanation in the announcement area - the status line and the
// count-in splash - never an internal phase name and never an empty message.
//
// This spec drives a real coach session through the production app with the
// simulated Web MIDI input. Hits are scripted per attempt so the session walks
// through each decision kind: familiarisation, insufficient evidence, metronome
// support added, a widened practice window, support removed, consistent
// success (precision tightening down to the floor), sustained success, a tempo
// advance, mastery under conditions and completion. Each announcement is
// recorded and checked against the policy's reason vocabulary.

interface ClickScheduleEntry {
  performanceTime: number;
  beat: number;
}

interface AudioDiagnostics {
  metronomeClickSchedule: ClickScheduleEntry[];
  transportBpm: number;
  runMetronome: boolean;
}

interface CoachLog {
  statuses: string[];
  splashHeadings: string[];
  splashDetails: string[];
  attempts: number;
}

// Minimal SMF: one bar of 2/4 quarter notes (snare, channel 10) at 240 BPM so
// a session can cover many decisions quickly while every bar stays musical.
function oneBarMidiAt240Bpm(): Buffer {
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
  const track: number[] = [];
  // 250000 microseconds per quarter note = 240 BPM.
  track.push(0x00, 0xff, 0x51, 0x03, 0x03, 0xd0, 0x90);
  track.push(0x00, 0xff, 0x58, 0x04, 0x02, 0x02, 0x18, 0x08); // 2/4
  for (let note = 0; note < 2; note += 1) {
    const tick = note * ppq;
    track.push(...varLen(tick === 0 ? 0 : tick - (note - 1) * ppq - 240), 0x99, 38, 100);
    track.push(...varLen(240), 0x89, 38, 0);
  }
  track.push(...varLen(240), 0xff, 0x2f, 0x00);
  const trackData = Buffer.from(track);
  const trackHeader = Buffer.alloc(8);
  trackHeader.write('MTrk', 0);
  trackHeader.writeUInt32BE(trackData.length, 4);
  return Buffer.concat([header, trackHeader, trackData]);
}

// Simulated Web MIDI input plus a scripted attempt driver. The driver waits
// for each bar downbeat, reads the announcement the previous decision
// produced, chooses how many of the bar's notes to play and dispatches them at
// their scheduled performance times. The script only steers hit accuracy; the
// learning policy itself makes every decision.
async function installScriptedCoachSession(page: Page) {
  await page.addInitScript(() => {
    const input = {
      id: 'coach-explanation-kit',
      name: 'Coach Explanation Kit',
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
    Object.assign(window, { __coachInput: input });

    const log: CoachLog = { statuses: [], splashHeadings: [], splashDetails: [], attempts: 0 };
    Object.assign(window, { __coachLog: log });

    const record = () => {
      const status = document.querySelector('.adaptive-status')?.textContent?.trim() ?? '';
      if (status && log.statuses[log.statuses.length - 1] !== status) log.statuses.push(status);
      const splash = document.querySelector('.adaptive-splash:not(.learning-path-splash)');
      const heading = splash?.querySelector('.adaptive-splash-heading')?.textContent?.trim() ?? '';
      const detail = splash?.querySelector('.adaptive-splash-detail')?.textContent?.trim() ?? '';
      if (heading && log.splashHeadings[log.splashHeadings.length - 1] !== heading) {
        log.splashHeadings.push(heading);
      }
      if (detail && log.splashDetails[log.splashDetails.length - 1] !== detail) {
        log.splashDetails.push(detail);
      }
    };

    // The script's intent, not the policy: which fraction of the bar to play.
    // 'all' plays every quarter note, 'half' plays two of four, 'none' plays
    // nothing. Every mode dispatches at the scheduled audible time.
    type Mode = 'all' | 'half' | 'none';
    let phase: 'start' | 'remove' | 'tighten' | 'advance' = 'start';
    let removeHalfPending = false;
    let tightenHalfPending = false;
    let consistentSuccesses = 0;
    let lastDownbeat = 0;
    let stopped = false;

    const chooseMode = (status: string): Mode => {
      if (log.attempts < 3) return 'all'; // familiarisation
      if (log.attempts === 3) return 'half'; // first assessed attempt: mixed
      if (phase === 'start') {
        if (status.includes('adding metronome support')) {
          phase = 'remove';
          removeHalfPending = true;
          return 'half';
        }
        return 'none';
      }
      if (phase === 'remove') {
        if (removeHalfPending) {
          removeHalfPending = false;
          return 'half';
        }
        if (status.includes('removing metronome support')) {
          phase = 'tighten';
          tightenHalfPending = true;
          return 'half';
        }
        return 'all';
      }
      if (phase === 'tighten') {
        if (status.includes('Consistent success')) {
          consistentSuccesses += 1;
          if (consistentSuccesses >= 6) {
            phase = 'advance';
            return 'all';
          }
          tightenHalfPending = true;
        }
        if (tightenHalfPending && !status.includes('Practice conditions changed')) {
          tightenHalfPending = false;
          return 'half';
        }
        return 'all';
      }
      return 'all';
    };

    const waitForTime = (target: number) =>
      new Promise<void>((resolve) => {
        const check = () => (performance.now() >= target ? resolve() : requestAnimationFrame(check));
        check();
      });

    const run = async () => {
      const runtime = window as unknown as {
        __coachInput: { dispatch: (data: number[], timestamp?: number) => void };
        rudiment: { audioDiagnostics(): AudioDiagnostics };
      };
      while (!stopped) {
        record();
        const diagnostics = runtime.rudiment?.audioDiagnostics?.();
        if (!diagnostics) {
          await new Promise((resolve) => requestAnimationFrame(resolve));
          continue;
        }
        const now = performance.now();
        const downbeat = diagnostics.metronomeClickSchedule
          .filter((entry) => entry.beat === 0 && entry.performanceTime > now + 20)
          .sort((a, b) => a.performanceTime - b.performanceTime)
          .find((entry) => entry.performanceTime > lastDownbeat + 250);
        if (!downbeat) {
          await new Promise((resolve) => requestAnimationFrame(resolve));
          continue;
        }
        lastDownbeat = downbeat.performanceTime;
        const status = document.querySelector('.adaptive-status')?.textContent?.trim() ?? '';
        const mode = chooseMode(status);
        log.attempts += 1;
        const beatMs = 60_000 / (diagnostics.transportBpm || 240);
        const barEnd = downbeat.performanceTime + beatMs * 2;
        const beats = diagnostics.metronomeClickSchedule
          .filter(
            (entry) =>
              Number.isInteger(entry.beat) &&
              entry.beat >= 0 &&
              entry.beat < 2 &&
              entry.performanceTime >= downbeat.performanceTime - 5 &&
              entry.performanceTime < barEnd,
          )
          .sort((a, b) => a.performanceTime - b.performanceTime);
        for (const [index, entry] of beats.entries()) {
          if (mode === 'none') break;
          if (mode === 'half' && index % 2 !== 0) continue;
          await waitForTime(entry.performanceTime);
          runtime.__coachInput.dispatch([0x99, 38, 108], entry.performanceTime);
        }
        // Wait for the bar to finish before looking for the next downbeat, so
        // the same schedule entry is never dispatched twice.
        await waitForTime(barEnd + 10);
      }
    };
    void run();
    const frame = () => {
      record();
      requestAnimationFrame(frame);
    };
    requestAnimationFrame(frame);
  });
}

async function setRange(
  page: Page,
  label: string,
  value: string,
) {
  await page
    .locator('#settings-dialog label', { hasText: label })
    .locator('input[type="range"]')
    .evaluate((element, next) => {
      const input = element as HTMLInputElement;
      input.value = next;
      input.dispatchEvent(new Event('input', { bubbles: true }));
    }, value);
}

const PHASE_NAMES = [
  'Inactive',
  'Assessment',
  'Bar practice',
  'Consolidation',
  'Acceleration',
  'Deceleration',
  'Reassessment',
  'Progress check',
];

test('every coach announcement is the policy reason, never a phase name or empty', async ({ page }) => {
  test.setTimeout(300_000);
  await installScriptedCoachSession(page);
  await page.goto('/');
  await page.waitForFunction(
    () =>
      typeof (window as unknown as { __coachInput: { onmidimessage: unknown } }).__coachInput
        .onmidimessage === 'function',
    null,
    { timeout: 15_000 },
  );

  await page.locator('#midi-library-trigger').click();
  const libraryDialog = page.getByRole('dialog', { name: 'MIDI library' });
  const chooser = page.waitForEvent('filechooser');
  await libraryDialog.getByRole('button', { name: 'Import MIDI' }).click();
  await (await chooser).setFiles({
    name: 'coach-one-bar.mid',
    mimeType: 'audio/midi',
    buffer: oneBarMidiAt240Bpm(),
  });
  await expect(libraryDialog).toHaveCount(0);
  await expect(page.locator('.visual-metronome-label')).toHaveText('240 BPM');

  // One bar of count-in is required for the transition splashes to render;
  // a supported tempo range with a small step lets the policy reach its
  // ceiling and floor inside the session.
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '1');
  await setRange(page, 'Minimum BPM', '20');
  await setRange(page, 'Maximum BPM', '250');
  await setRange(page, 'Tempo increase after a clean pass', '10');
  await setRange(page, 'Failures before slowing', '5');
  await page.getByRole('button', { name: 'Close settings' }).first().click();

  await page.getByRole('button', { name: 'Coach' }).click();
  await page.locator('.start-button').click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();

  await expect
    .poll(
      () =>
        page.evaluate(
          () =>
            (window as unknown as { __coachLog: CoachLog }).__coachLog.statuses.some(
              (status) => status.includes('under the current conditions at the supported maximum'),
            ),
        ),
      { timeout: 280_000, intervals: [1_000] },
    )
    .toBe(true);
  const log = await page.evaluate(
    () => (window as unknown as { __coachLog: CoachLog }).__coachLog,
  );

  // Every status and splash announcement is a non-empty policy reason.
  const announcements = [
    ...log.statuses.map((status) => ['status', status] as const),
    ...log.splashHeadings.map((heading) => ['splash', heading] as const),
  ];
  expect(announcements.length).toBeGreaterThan(0);
  for (const [where, text] of announcements) {
    expect(text.trim(), `${where} announcement is empty`).not.toBe('');
    for (const phase of PHASE_NAMES) {
      expect(text.startsWith(`${phase} \u00b7 `), `${where} shows phase ${phase}: ${text}`).toBe(false);
      expect(text, `${where} shows phase ${phase}: ${text}`).not.toBe(phase);
    }
  }

  // Each decision kind surfaces its policy reason. PrecisionAdjusted and
  // SustainedSuccess share the success summary by design, so the widening
  // branch and the success branch are asserted separately.
  const statusText = log.statuses.join('\n');
  for (const reason of [
    'Not enough comparable settled evidence yet',
    'adding metronome support',
    'widening the practice-only window',
    'removing metronome support',
    'Consistent success: consolidating',
    'advancing to',
    'Competence demonstrated at the supported maximum',
    'Competence demonstrated under the current conditions at the supported maximum',
  ]) {
    expect(statusText, `status missing reason: ${reason}`).toContain(reason);
    expect(log.splashHeadings.join('\n'), `splash missing reason: ${reason}`).toContain(reason);
  }
  // Familiarisation is the only pre-decision announcement and it too is a
  // reason rather than a phase name.
  expect(statusText).toContain('Familiarisation');
  // The factual detail stays factual: it carries the attempt accuracy rather
  // than praise.
  expect(log.splashDetails.join('\n')).toMatch(/\d+% accuracy at \d+ BPM/);
});
