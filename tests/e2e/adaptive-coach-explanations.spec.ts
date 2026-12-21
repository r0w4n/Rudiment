import type { Page } from '@playwright/test';
import { test, expect, setCountIn } from './fixtures';

// Issue #515 (Coach 3/4): every coach announcement is the learning policy's
// own DecisionExplanation reason text, never an internal phase name.
//
// A real adaptive session is driven with a simulated MIDI input so the policy
// walks through its decision kinds:
// - misses first produce familiarisation, insufficient evidence, metronome
//   support, condition holds and a practice-tolerance adjustment;
// - accurate play afterwards removes the support, tightens the practice
//   window, consolidates, and demonstrates mastery at the supported maximum;
// - a second session with headroom raises the tempo.
// Each rendered status/splash is collected and checked against the reason text
// the policy owns, so a phase name or an empty announcement fails the test.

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

// Minimal SMF: one bar of 4/4 eighth notes (snare, channel 10) at 120 BPM.
// Eight notes make an 87.5% attempt possible: enough to sit between the
// difficulty and acceptance thresholds without a failed required note.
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
  const eighth = ppq / 2;
  for (let note = 0; note < 8; note += 1) {
    track.push(...varLen(note === 0 ? 0 : eighth - 120), 0x99, 38, 100);
    track.push(...varLen(120), 0x89, 38, 0);
  }
  track.push(...varLen(120), 0xff, 0x2f, 0x00);
  const trackData = Buffer.from(track);
  const trackHeader = Buffer.alloc(8);
  trackHeader.write('MTrk', 0);
  trackHeader.writeUInt32BE(trackData.length, 4);
  return Buffer.concat([header, trackHeader, trackData]);
}

// A simulated Web MIDI input installed before the app boots. Hits carry the
// scheduled onset they represent as their Web MIDI timestamp.
async function installMidiInput(page: Page) {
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
  });
  await seedPrecision(page);
  await page.goto('/');
  await page.waitForFunction(
    () =>
      typeof (window as unknown as { __coachInput: { onmidimessage: unknown } }).__coachInput
        .onmidimessage === 'function',
    null,
    { timeout: 15_000 },
  );
}

// Seed the persisted practice tolerance on a same-origin page with no app
// scripts, then load the app. Writing it from the app page itself would race
// with the app's own settings read; this ordering is deterministic.
async function seedPrecision(page: Page) {
  const fixturePath = '/__coach-settings-seed__';
  await page.route(`**${fixturePath}`, (route) =>
    route.fulfill({ contentType: 'text/html', body: '<!doctype html>' }),
  );
  await page.goto(fixturePath);
  await page.evaluate(
    () =>
      new Promise<void>((resolve, reject) => {
        const request = indexedDB.open('rudiment', 2);
        request.onupgradeneeded = () => {
          const db = request.result;
          if (!db.objectStoreNames.contains('settings')) {
            db.createObjectStore('settings', { keyPath: 'key' });
          }
        };
        request.onerror = () => reject(request.error);
        request.onsuccess = () => {
          const db = request.result;
          if (!db.objectStoreNames.contains('settings')) {
            db.close();
            resolve();
            return;
          }
          const tx = db.transaction('settings', 'readwrite');
          tx.objectStore('settings').put({
            key: 'app',
            value: {
              precision: {
                schema_version: 1,
                tolerance_ms: 20,
                recent_abs_errors_ms: [],
                attempts_observed: 0,
              },
            },
          });
          tx.oncomplete = () => {
            db.close();
            resolve();
          };
          tx.onerror = () => reject(tx.error);
        };
      }),
  );
  await page.unroute(`**${fixturePath}`);
}

async function importMidi(page: Page, name: string, buffer: Buffer) {
  await page.locator('#midi-library-trigger').click();
  const libraryDialog = page.getByRole('dialog', { name: 'MIDI library' });
  const chooser = page.waitForEvent('filechooser');
  await libraryDialog.getByRole('button', { name: 'Import MIDI' }).click();
  await (await chooser).setFiles({ name, mimeType: 'audio/midi', buffer });
  await expect(libraryDialog).toHaveCount(0);
}

async function setTempo(page: Page, bpm: number, click: boolean) {
  await page.locator('#visual-metronome').click();
  const popover = page.locator('#metronome-popover');
  await popover.getByLabel('Tempo in BPM').fill(String(bpm));
  const toggle = popover.getByRole('checkbox', { name: 'Click during exercise' });
  if (click) await toggle.check();
  else await toggle.uncheck();
  await page.getByLabel('Close metronome settings').click();
}

async function configure(
  page: Page,
  { countIn, minBpm, maxBpm }: { countIn: '0' | '1'; minBpm: number; maxBpm: number },
) {
  await page.getByRole('button', { name: 'Open settings' }).click();
  const dialog = page.locator('#settings-dialog');
  await setCountIn(page, countIn);
  // Reference voices are scheduled for every written note, so the driver can
  // observe attempt downbeats even after coach support turns the click off.
  await dialog.getByLabel('Reference drum timing').selectOption('notes');
  const setRange = async (label: string, value: number) => {
    await dialog
      .locator('label', { hasText: label })
      .locator('input[type="range"]')
      .evaluate((element, next) => {
        const input = element as HTMLInputElement;
        input.value = String(next);
        input.dispatchEvent(new Event('input', { bubbles: true }));
      }, value);
  };
  await setRange('Minimum BPM', minBpm);
  await setRange('Maximum BPM', maxBpm);
  await page.getByRole('button', { name: 'Close settings' }).first().click();
}

interface AnnouncementLog {
  statuses: string[];
  splashHeadings: string[];
  splashDetails: string[];
}

// Record every distinct announcement, then play one-bar attempts. Attempts
// are missed until the policy widens the practice window; afterwards every
// written note is struck on time. Stops once `stopWhen` appears in the status.
async function driveCoach(
  page: Page,
  {
    stopWhen,
    timeoutMs,
    startAccurate = false,
  }: { stopWhen: string; timeoutMs: number; startAccurate?: boolean },
): Promise<AnnouncementLog> {
  await page.evaluate(
    ({ stopWhen, timeoutMs, startAccurate }) => {
      const runtime = window as unknown as {
        __coachInput: { dispatch: (data: number[], timestamp: number) => void };
        __coachLog: AnnouncementLog;
        __coachRunning: boolean;
        rudiment: {
          audioDiagnostics(): {
            referenceSchedule: { beat: number; performanceTime: number }[];
          };
        };
      };
      const log: AnnouncementLog = { statuses: [], splashHeadings: [], splashDetails: [] };
      runtime.__coachLog = log;
      runtime.__coachRunning = true;
      const seen = new Set<string>();
      const push = (list: string[], seenKey: string, value: string) => {
        if (!value || seen.has(seenKey)) return;
        seen.add(seenKey);
        list.push(value);
      };
      const record = () => {
        const status = document.querySelector('.adaptive-status')?.textContent?.trim() ?? '';
        push(log.statuses, `status:${status}`, status);
        const heading = document.querySelector('.adaptive-splash-heading')?.textContent?.trim() ?? '';
        push(log.splashHeadings, `heading:${heading}`, heading);
        const detail = document.querySelector('.adaptive-splash-detail')?.textContent?.trim() ?? '';
        push(log.splashDetails, `detail:${detail}`, detail);
      };
      record();
      new MutationObserver(record).observe(document.body, {
        subtree: true,
        childList: true,
        characterData: true,
        attributes: true,
      });

      const waitForTime = (target: number) =>
        new Promise<void>((resolve) => {
          const check = () => {
            if (performance.now() >= target) resolve();
            else requestAnimationFrame(check);
          };
          check();
        });

      void (async () => {
        const startedAt = performance.now();
        let lastDownbeat = 0;
        let attempts = 0;
        let accurate = startAccurate;
        while (runtime.__coachRunning) {
          if (performance.now() - startedAt > timeoutMs) return;
          const status = document.querySelector('.adaptive-status')?.textContent ?? '';
          if (status.includes(stopWhen)) return;
          if (status.includes('widening the practice-only window')) accurate = true;
          const downbeat = await new Promise<number>((resolve) => {
            const check = () => {
              if (!runtime.__coachRunning) return;
              const schedule = runtime.rudiment.audioDiagnostics().referenceSchedule;
              const next = schedule.find(
                (entry) =>
                  entry.beat === 0 &&
                  entry.performanceTime > performance.now() + 20 &&
                  entry.performanceTime > lastDownbeat + 100,
              );
              if (next) resolve(next.performanceTime);
              else requestAnimationFrame(check);
            };
            check();
          });
          lastDownbeat = downbeat;
          attempts += 1;
          const notes = runtime.rudiment
            .audioDiagnostics()
            .referenceSchedule.filter(
              (entry) =>
                entry.performanceTime >= downbeat - 1 && entry.performanceTime < downbeat + 10_000,
            );
          // Attempt 4 (the first after familiarisation) is a mixed attempt:
          // seven clean hits and one early hit. It is clean with no failed
          // required note but below the acceptance accuracy, which is exactly
          // the trailing evidence that yields no sustained verdict. Later
          // attempts before support stabilises strike every note but two early
          // ones: fully attributable (so precision may adapt) yet below the
          // difficulty threshold.
          const mixed = !accurate && attempts === 4;
          const earlyCount = accurate ? 0 : mixed ? 1 : 2;
          for (let index = 0; index < notes.length; index += 1) {
            if (!runtime.__coachRunning) return;
            const note = notes[index];
            const offset = index >= notes.length - earlyCount ? -70 : 10;
            await waitForTime(note.performanceTime + offset);
            runtime.__coachInput.dispatch([0x99, 38, 108], note.performanceTime + offset);
          }
        }
      })().catch(() => {
        runtime.__coachRunning = false;
      });
    },
    { stopWhen, timeoutMs, startAccurate },
  );

  await expect
    .poll(
      () =>
        page.evaluate(
          () => (window as unknown as { __coachLog: AnnouncementLog }).__coachLog.statuses,
        ),
      { timeout: timeoutMs, intervals: [250] },
    )
    .toEqual(expect.arrayContaining([expect.stringContaining(stopWhen)]));
  const log = await page.evaluate(() => {
    const runtime = window as unknown as {
      __coachLog: AnnouncementLog;
      __coachRunning: boolean;
    };
    runtime.__coachRunning = false;
    return runtime.__coachLog;
  });
  return log;
}

function expectReason(log: AnnouncementLog, reason: string) {
  expect(
    log.statuses.some((status) => status.includes(reason)),
    `missing coach reason ${JSON.stringify(reason)} in:\n${log.statuses.join('\n')}`,
  ).toBe(true);
}

function expectNoPhaseNames(log: AnnouncementLog) {
  for (const text of [...log.statuses, ...log.splashHeadings, ...log.splashDetails]) {
    expect(text.length, 'announcements are never empty').toBeGreaterThan(0);
    for (const phase of PHASE_NAMES) {
      expect(text, `${phase} leaked into ${text}`).not.toContain(phase);
    }
  }
}

test('coach explanations render for support, precision, success, mastery and completion', async ({
  page,
}) => {
  test.setTimeout(240_000);
  await installMidiInput(page);
  await importMidi(page, 'one-bar.mid', oneBarMidi());
  await setTempo(page, 180, false);
  await configure(page, { countIn: '0', minBpm: 150, maxBpm: 180 });

  await page.getByRole('button', { name: 'Coach' }).click();
  await page.locator('.start-button').click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();

  const log = await driveCoach(page, {
    stopWhen: 'Competence demonstrated under the current conditions',
    timeoutMs: 180_000,
  });

  expectReason(log, 'Familiarisation:');
  expectReason(log, 'Not enough comparable settled evidence');
  expectReason(log, 'adding metronome support');
  expectReason(log, 'Practice conditions changed');
  expectReason(log, 'widening the practice-only window');
  expectReason(log, 'removing metronome support');
  expectReason(log, 'Consistent success');
  expectReason(log, 'Competence demonstrated at the supported maximum');
  expectReason(log, 'Competence demonstrated under the current conditions');
  expectNoPhaseNames(log);
});

test('coach raises the tempo and announces it with the policy reason', async ({ page }) => {
  test.setTimeout(120_000);
  await installMidiInput(page);
  await importMidi(page, 'one-bar.mid', oneBarMidi());
  await setTempo(page, 180, false);
  await configure(page, { countIn: '1', minBpm: 150, maxBpm: 250 });

  await page.getByRole('button', { name: 'Coach' }).click();
  await page.locator('.start-button').click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();

  const log = await driveCoach(page, {
    stopWhen: 'advancing to',
    timeoutMs: 90_000,
    startAccurate: true,
  });

  expectReason(log, 'advancing to');
  expectReason(log, 'Familiarisation:');
  expect(log.splashHeadings.some((heading) => heading.includes('advancing to'))).toBe(true);
  expectNoPhaseNames(log);
});
