import type { Page } from '@playwright/test';
import { test, expect } from './fixtures';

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
    Object.assign(window, { __continuityInput: input });

    // 'kicks' delivers snare + wrong kick at every scheduled beat; 'empty'
    // delivers nothing so an assessment fails and the session enters guided
    // bar practice.
    Object.assign(window, { __hitMode: 'kicks', __adaptiveStatusSeen: [] as string[] });
    const seen = (window as unknown as { __adaptiveStatusSeen: string[] }).__adaptiveStatusSeen;
    const dispatched = new Set<string>();
    const step = () => {
      const status = document.querySelector('.adaptive-status')?.textContent?.trim();
      if (status && seen[seen.length - 1] !== status) seen.push(status);
      const runtime = window as unknown as {
        __hitMode: string;
        rudiment?: { audioDiagnostics(): AudioDiagnostics };
        __continuityInput?: { dispatch: (data: number[], timestamp?: number) => void };
      };
      if (
        runtime.__hitMode === 'kicks' &&
        runtime.rudiment?.audioDiagnostics &&
        runtime.__continuityInput
      ) {
        const now = performance.now();
        const due = runtime
          .rudiment.audioDiagnostics()
          .metronomeClickSchedule.filter(
            (entry) =>
              Number.isInteger(entry.beat) &&
              entry.beat >= 0 &&
              entry.beat < 4 &&
              entry.performanceTime <= now,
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
  return page.evaluate(
    () => (window as unknown as { __adaptiveStatusSeen: string[] }).__adaptiveStatusSeen,
  );
}

// Waits until the recorded adaptive status history contains an entry matching
// `predicate` and returns that entry.
async function waitForStatus(
  page: Page,
  predicate: (status: string) => boolean,
  timeout: number,
): Promise<string> {
  const deadline = Date.now() + timeout;
  for (;;) {
    const found = (await statusSeen(page)).find(predicate);
    if (found !== undefined) return found;
    if (Date.now() > deadline) {
      throw new Error(
        `timed out waiting for an adaptive status; observed:\n${(await statusSeen(page)).join('\n')}`,
      );
    }
    await page.waitForTimeout(250);
  }
}

test('wrong-instrument hits block the adaptive clean pass and fail the guided bar', async ({ page }) => {
  test.setTimeout(180_000);
  await installMidiHarness(page);
  await page.goto('/');
  await page.waitForFunction(
    () =>
      typeof (window as unknown as { __continuityInput: { onmidimessage: unknown } })
        .__continuityInput.onmidimessage === 'function',
    null,
    { timeout: 15_000 },
  );

  // Import the one-bar exercise; the import selects itself at its own 60 BPM.
  await page.locator('#midi-library-trigger').click();
  const libraryDialog = page.getByRole('dialog', { name: 'MIDI library' });
  const chooser = page.waitForEvent('filechooser');
  await libraryDialog.getByRole('button', { name: 'Import MIDI' }).click();
  await (await chooser).setFiles({
    name: 'one-bar-60.mid',
    mimeType: 'audio/midi',
    buffer: oneBarMidiAt60Bpm(),
  });
  await expect(libraryDialog).toHaveCount(0);
  await expect(page.locator('.visual-metronome-label')).toHaveText('60 BPM');

  // Count-in Off, matching the issue reproduction: every attempt starts
  // directly on its first downbeat.
  await page.getByRole('button', { name: 'Open settings' }).click();
  await page.locator('#settings-dialog').getByLabel('Count-in').selectOption('0');
  await page.getByRole('button', { name: 'Close settings' }).first().click();

  await page.getByRole('button', { name: 'Adaptive training' }).click();
  await page.locator('.start-button').click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();

  // Full-piece assessment: each of the four snare onsets carries a
  // simultaneous wrong kick, so the attempt must repeat at 60 BPM with the
  // extra-hits explanation instead of being rewarded as a clean pass that
  // increases the tempo to 70 BPM.
  await waitForStatus(
    page,
    (status) => status.includes('extra hits') && status.includes('repeating at 60 BPM'),
    60_000,
  );

  // No adaptive transition may ever announce a tempo increase: the recorded
  // status history covers every decision the session made so far.
  for (const status of await statusSeen(page)) {
    expect(status, `unexpected adaptive status: ${status}`).not.toContain('increasing to 70 BPM');
    expect(status, `unexpected adaptive status: ${status}`).not.toContain('increasing');
  }
  await expect(page.locator('.visual-metronome-label')).toHaveText('60 BPM');

  // Enter guided bar practice: with the kicks switched off the whole-piece
  // attempt misses every note and the session starts bar practice.
  await page.evaluate(
    () => ((window as unknown as { __hitMode: string }).__hitMode = 'empty'),
  );
  await waitForStatus(page, (status) => status.includes('starting bar practice'), 60_000);

  // Guided bar attempt with the same wrong kick accompaniment: the bar must
  // fail with "wrong instrument" instead of passing as a clean bar.
  await page.evaluate(() => ((window as unknown as { __hitMode: string }).__hitMode = 'kicks'));
  const wrongInstrumentStatus = await waitForStatus(
    page,
    (status) => status.includes('wrong instrument'),
    60_000,
  );

  // The bar repeats at the tempo the failure message names: no hidden tempo
  // increase may accompany the wrong-instrument failure.
  const bpm = wrongInstrumentStatus.match(/repeating at (\S+) BPM/);
  expect(bpm, `wrong-instrument status without a tempo: ${wrongInstrumentStatus}`).toBeTruthy();
  await expect(page.locator('.visual-metronome-label')).toHaveText(`${bpm![1]} BPM`);
  for (const status of await statusSeen(page)) {
    expect(status, `unexpected adaptive status: ${status}`).not.toContain('increasing');
    expect(status, `unexpected adaptive status: ${status}`).not.toContain('passed');
  }
});
