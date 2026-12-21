import type { Page } from '@playwright/test';
import { test, expect, setCountIn } from './fixtures';

// Issue 515 (Coach 3/4): every decision the learning policy applies reaches the
// learner as its own reason text. This real-app session drives the success
// side of the policy - support removal, consolidation at the supported
// maximum and completion - and checks both announcement surfaces.

// Minimal SMF: one bar of 4/4 quarter notes (snare, channel 10) at 120 BPM.
function oneBarMidi(): Buffer {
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
  track.push(0x00, 0xff, 0x51, 0x03, 0x07, 0xa1, 0x20); // 120 BPM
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

// Simulated Web MIDI input installed before the app boots.
async function installMidiInput(page: Page) {
  await page.addInitScript(() => {
    const input = {
      id: 'coach-explanations-kit',
      name: 'Coach Explanations Kit',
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
    Object.assign(window, { __coachInput: input });
  });
  await page.goto('/');
  await page.waitForFunction(
    () =>
      typeof (window as unknown as { __coachInput: { onmidimessage: unknown } }).__coachInput.onmidimessage ===
      'function',
    null,
    { timeout: 15_000 },
  );
}

async function importMidi(page: Page) {
  await page.locator('#midi-library-trigger').click();
  const libraryDialog = page.getByRole('dialog', { name: 'MIDI library' });
  const chooser = page.waitForEvent('filechooser');
  await libraryDialog.getByRole('button', { name: 'Import MIDI' }).click();
  await (await chooser).setFiles({ name: 'one-bar.mid', mimeType: 'audio/midi', buffer: oneBarMidi() });
  await expect(libraryDialog).toHaveCount(0);
}

async function setRangeInSettings(page: Page, labelText: string, value: string) {
  await page.getByRole('button', { name: 'Open settings' }).click();
  await page
    .locator('#settings-dialog label', { hasText: labelText })
    .locator('input[type="range"]')
    .evaluate((element, next) => {
      const input = element as HTMLInputElement;
      input.value = next;
      input.dispatchEvent(new Event('input', { bubbles: true }));
    }, value);
  await page.getByRole('button', { name: 'Close settings' }).first().click();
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

test('support removal, consolidation and completion each announce their own reason', async ({ page }) => {
  test.setTimeout(180_000);
  await installMidiInput(page);
  await importMidi(page);
  await expect(page.locator('.visual-metronome-label')).toHaveText('120 BPM');

  // Count-in off removes the lead-in between attempts; the supported maximum
  // stays at the starting tempo so success reaches consolidation and then
  // completion instead of another tempo advance.
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '0');
  await page.locator('#settings-dialog').getByLabel('Reference drum timing').selectOption('notes');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  // Start without support so the first difficulty decision must add it.
  await page.locator('#visual-metronome').click();
  await page.locator('#metronome-popover').getByLabel('Click during exercise').uncheck();
  await page.getByLabel('Close metronome settings').click();
  await setRangeInSettings(page, 'Minimum BPM', '100');
  await setRangeInSettings(page, 'Maximum BPM', '120');

  await page.getByRole('button', { name: 'Coach' }).click();
  await page.locator('.start-button').click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();

  // Play early (attributable but inaccurate) until support is added, then
  // play exactly on time so the policy can remove support, consolidate and
  // complete.
  const observed = await page.evaluate(
    () =>
      new Promise<{ statuses: string[]; splashes: string[] }>((resolve) => {
        const runtime = window as unknown as {
          __coachInput: { dispatch: (data: number[], timestamp?: number) => void };
          rudiment: {
            audioDiagnostics(): {
              referenceSchedule: { beat: number; performanceTime: number }[];
              transportBpm: number;
            };
          };
        };
        const waitForTime = (target: number) =>
          new Promise<void>((resolveWait) => {
            const check = () => {
              if (performance.now() >= target) resolveWait();
              else requestAnimationFrame(check);
            };
            check();
          });
        const statuses: string[] = [];
        const splashes: string[] = [];
        let status = '';
        let done = false;
        const finish = () => {
          if (done) return;
          done = true;
          observer.disconnect();
          resolve({ statuses, splashes });
        };
        const observer = new MutationObserver(() => {
          const text = document.querySelector('.adaptive-status')?.textContent?.trim() ?? '';
          if (text && text !== status) {
            status = text;
            statuses.push(text);
          }
          const splash = document.querySelector('.adaptive-splash-heading')?.textContent?.trim() ?? '';
          if (splash && splash !== splashes.at(-1)) splashes.push(splash);
          if (status.includes('Competence demonstrated under the current conditions')) finish();
        });
        observer.observe(document.body, { subtree: true, childList: true, characterData: true });
        void (async () => {
          let mode: 'early' | 'perfect' = 'early';
          const startedAt = performance.now();
          while (!done && performance.now() - startedAt < 150_000) {
            const downbeat = await new Promise<number>((resolveBeat) => {
              const check = () => {
                if (done) return;
                const schedule = runtime.rudiment.audioDiagnostics().referenceSchedule;
                const next = schedule.find(
                  (entry) => entry.beat === 0 && entry.performanceTime > performance.now() + 20,
                );
                if (next) resolveBeat(next.performanceTime);
                else requestAnimationFrame(check);
              };
              check();
            });
            if (done) return;
            const quarter = 60_000 / runtime.rudiment.audioDiagnostics().transportBpm;
            for (let index = 0; index < 4 && !done; index += 1) {
              const onset = downbeat + index * quarter;
              const strike = mode === 'early' ? onset - 80 : onset + 20;
              await waitForTime(strike);
              if (done) return;
              runtime.__coachInput.dispatch([0x99, 38, 108], performance.now());
            }
            // Keep playing early until the policy has also widened the
            // practice window, then play exactly on time for the success side.
            if (status.includes('widening the practice-only window')) mode = 'perfect';
          }
          finish();
        })().catch(() => finish());
      }),
  );

  // Every announcement is a real reason, never an internal phase name or an
  // empty message, and the splash repeats the same reason as the status line.
  expect(observed.statuses.length).toBeGreaterThan(0);
  for (const status of observed.statuses) {
    expect(status.length).toBeGreaterThan(0);
    for (const phase of PHASE_NAMES) {
      expect(status.startsWith(`${phase} · `), `phase name ${phase} in ${status}`).toBe(false);
    }
  }
  for (const splash of observed.splashes) {
    expect(observed.statuses, `splash heading ${splash} is a rendered reason`).toContain(splash);
  }

  const joined = observed.statuses.join('\n');
  expect(joined).toContain('adding metronome support');
  expect(joined).toContain('widening the practice-only window');
  expect(joined).toContain('removing metronome support');
  expect(joined).toContain('Competence demonstrated at the supported maximum; consolidating.');
  expect(joined).toContain(
    'Competence demonstrated under the current conditions at the supported maximum.',
  );
});
