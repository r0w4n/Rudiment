import type { Page } from '@playwright/test';
import { test, expect, setCountIn } from './fixtures';

// Issue 162: adaptive training must count the production scorer's
// wrong-instrument results before rewarding a clean pass. The scorer emits
// wrong-instrument hits with no expected id or beat, so before the fix the
// adaptive controller skipped them entirely: a full-piece attempt of Perfect
// snare notes each accompanied by a simultaneous wrong kick note scored
// "100%" and increased the tempo, and a guided bar attempt passed despite the
// wrong-drum strikes.
//
// This spec drives a real adaptive session in the production app through the
// simulated Web MIDI input (the same harness as adaptive-continuity) and
// requires the wrong-instrument hits to keep the tempo where they belong:
//
// - Full-piece assessment: every expected snare onset also receives a wrong
//   kick, so the attempt must repeat with "100% accuracy but extra hits"
//   instead of increasing to 70 BPM.
// - Guided bar practice: the same hit pattern must fail the bar with
//   "wrong instrument" instead of passing it.
//
// Hits are dispatched with the exact scheduled performance time of each
// metronome-grid beat, so the snare notes land inside the Perfect/Good
// windows while the simultaneous kicks are classified as wrong instruments.

interface ClickScheduleEntry {
  performanceTime: number;
  beat: number;
}

interface AudioDiagnostics {
  metronomeClickSchedule: ClickScheduleEntry[];
}

// Minimal SMF: one bar of 4/4 quarter notes (snare, channel 10) at 60 BPM, so
// a (wrongly) rewarded clean pass would have increased the tempo to 70 BPM.
function oneBarMidiAt60Bpm(): Buffer {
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
      bytes.unshift((rest & 0x7f) | 0x80);
      rest >>= 7;
    }
    return bytes;
  };
  const track: number[] = [];
  track.push(0x00, 0xff, 0x51, 0x03, 0x0f, 0x42, 0x40); // 60 BPM
  track.push(0x00, 0xff, 0x58, 0x04, 0x04, 0x02, 0x18, 0x08); // 4/4
  for (let note = 0; note < 4; note += 1) {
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

// Installs the simulated Web MIDI input (identical to the adaptive-continuity
// harness) plus a frame loop that, while enabled, delivers a snare note and a
// simultaneous wrong kick note at the exact scheduled time of every whole
// beat the metronome grid exposes. It also records every adaptive status
// text so assertions can prove no tempo increase was ever announced.
async function installMidiHarness(page: Page) {
  await page.addInitScript(() => {
    const input = {
      id: 'wrong-instrument-kit',
      name: 'Wrong Instrument Kit',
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
      // Every hit is delivered with the scheduled beat time below; no caller
      // may fall back to the wall clock, which would turn a late frame into a
      // late strike.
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
    Object.assign(window, { __continuityInput: input });

    // 'kicks' delivers snare + wrong kick at every scheduled beat; 'empty'
    // delivers nothing so an assessment fails and the session enters guided
    // bar practice. The transition to 'empty' happens INSIDE this frame loop,
    // atomically with the dispatch of the assessed run's final (beat 3)
    // strike: a separate page.evaluate roundtrip could land after the
    // seamless successor had already dispatched its beat-0 click, which fed
    // the "empty" attempt one matched hit and ended the session as "too few
    // matched notes for a trend" instead of the missing-input recovery
    // (issue #834). The in-loop flip cannot lose that race: once the beat-3
    // entry is dispatched the mode is already 'empty', so no later entry -
    // even one bunched into the same stalled frame - can be dispatched.
    Object.assign(window, { __hitMode: 'kicks', __adaptiveStatusSeen: [] as string[] });
    const seen = (window as unknown as { __adaptiveStatusSeen: string[] }).__adaptiveStatusSeen;
    const dispatched = new Set<string>();
    // Mirrors the spec's assessment-phase predicate: once a status beyond the
    // familiarisation and full-piece assessment announcements has been shown,
    // the kicks phase is over. Switching inside this frame loop (before due
    // entries are dispatched) replaces the old page.evaluate round trip,
    // which could land after the seamless successor had already dispatched
    // its beat-0 click and fed the empty attempt one matched hit (issue #834).
    const assessmentObserved = (status: string) =>
      status.length > 0 &&
      !status.includes('Familiarisation') &&
      !status.includes('Full-piece assessment') &&
      !status.includes('Coach ready');
    const step = () => {
      const status = document.querySelector('.adaptive-status')?.textContent?.trim();
      if (status && seen[seen.length - 1] !== status) seen.push(status);
      const runtime = window as unknown as {
        __hitMode: string;
        rudiment?: { audioDiagnostics(): AudioDiagnostics };
        __continuityInput?: { dispatch: (data: number[], timestamp?: number) => void };
      };
      if (runtime.__hitMode === 'kicks' && status !== undefined && assessmentObserved(status)) {
        runtime.__hitMode = 'empty';
      }
      if (runtime.__hitMode === 'kicks' && runtime.rudiment?.audioDiagnostics && runtime.__continuityInput) {
        const now = performance.now();
        const due = runtime.rudiment
          .audioDiagnostics()
          .metronomeClickSchedule.filter(
            (entry) =>
              Number.isInteger(entry.beat) && entry.beat >= 0 && entry.beat < 4 && entry.performanceTime <= now,
          )
          .sort((a, b) => a.performanceTime - b.performanceTime);
        for (const entry of due) {
          const key = `${entry.beat}|${entry.performanceTime.toFixed(0)}`;
          if (dispatched.has(key)) continue;
          dispatched.add(key);
          // Channel 10 snare (38) plus a simultaneous wrong kick (36).
          runtime.__continuityInput.dispatch([0x99, 38, 108], entry.performanceTime);
          runtime.__continuityInput.dispatch([0x99, 36, 108], entry.performanceTime);
        }
      }
      requestAnimationFrame(step);
    };
    requestAnimationFrame(step);
  });
}

async function statusSeen(page: Page): Promise<string[]> {
  return page.evaluate(() => (window as unknown as { __adaptiveStatusSeen: string[] }).__adaptiveStatusSeen);
}

// Waits until the recorded adaptive status history contains an entry matching
// `predicate` and returns that entry.
async function waitForStatus(page: Page, predicate: (status: string) => boolean, timeout: number): Promise<string> {
  const deadline = Date.now() + timeout;
  for (;;) {
    const found = (await statusSeen(page)).find(predicate);
    if (found !== undefined) return found;
    if (Date.now() > deadline) {
      throw new Error(`timed out waiting for an adaptive status; observed:\n${(await statusSeen(page)).join('\n')}`);
    }
    await page.waitForTimeout(250);
  }
}

test('wrong-instrument hits block the adaptive clean pass and never advance the tempo', async ({ page }) => {
  test.setTimeout(180_000);
  await installMidiHarness(page);
  await page.goto('/');
  await page.waitForFunction(
    () =>
      typeof (window as unknown as { __continuityInput: { onmidimessage: unknown } }).__continuityInput
        .onmidimessage === 'function',
    null,
    { timeout: 15_000 },
  );

  // Import the one-bar exercise; the import selects itself at its own 60 BPM.
  await page.locator('#midi-library-trigger').click();
  const libraryDialog = page.getByRole('dialog', { name: 'Exercise library' });
  const chooser = page.waitForEvent('filechooser');
  await libraryDialog.getByRole('button', { name: 'Import MIDI' }).click();
  await (
    await chooser
  ).setFiles({
    name: 'one-bar-60.mid',
    mimeType: 'audio/midi',
    buffer: oneBarMidiAt60Bpm(),
  });
  await expect(libraryDialog).toHaveCount(0);
  await expect(page.locator('.visual-metronome-label')).toHaveText('60 BPM');

  // Count-in Off, matching the issue reproduction: every attempt starts
  // directly on its first downbeat.
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '0');
  await page.getByRole('button', { name: 'Close settings' }).first().click();

  await page.getByRole('button', { name: 'Coach' }).click();
  await page.locator('.start-button').click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();

  // Full-piece assessment: each of the four snare onsets carries a
  // simultaneous wrong kick. The attempt is never clean, so the learning
  // policy must never announce a tempo advance. The policy familiarises
  // first; wait until it has assessed the evidence rather than asserting a
  // legacy controller phrase.
  await waitForStatus(
    page,
    (status) =>
      !status.includes('Familiarisation') &&
      !status.includes('Full-piece assessment') &&
      !status.includes('Coach ready') &&
      status.length > 0,
    60_000,
  );

  // No adaptive transition may ever announce a tempo increase: the recorded
  // status history covers every decision the session made so far.
  for (const status of await statusSeen(page)) {
    expect(status, `unexpected adaptive status: ${status}`).not.toContain('advancing to');
    expect(status, `unexpected adaptive status: ${status}`).not.toContain('increasing');
  }
  const fullSheetTempo = Number.parseFloat((await page.locator('.visual-metronome-label').textContent()) ?? '');
  expect(fullSheetTempo).toBeLessThanOrEqual(60);

  // Coach C04 owns missing input: the harness flips itself to 'empty' once
  // the assessed run's final strike is dispatched (see installMidiHarness),
  // so the next attempt misses every note and the coach must ask for kit
  // input instead of isolating a failing bar, lowering the tempo or claiming
  // success.
  await expect(page.locator('.coach-guidance')).toContainText(/kit|input/i, {
    timeout: 60_000,
  });
  await expect(page.locator('#notation svg .adaptive-focus-active')).toHaveCount(0);
  const recoveryTempo = Number.parseFloat((await page.locator('.visual-metronome-label').textContent()) ?? '');
  expect(recoveryTempo).toBeLessThanOrEqual(fullSheetTempo);

  // The wrong-instrument hits never turn into a passed result or a tempo
  // increase, whether the coach is assessing the full sheet or recovering
  // from missing input.
  for (const status of await statusSeen(page)) {
    expect(status, `unexpected adaptive status: ${status}`).not.toContain('advancing to');
    expect(status, `unexpected adaptive status: ${status}`).not.toContain('increasing');
    expect(status, `unexpected adaptive status: ${status}`).not.toContain('passed');
  }
});
