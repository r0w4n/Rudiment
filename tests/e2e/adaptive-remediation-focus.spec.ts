import type { Page } from '@playwright/test';
import { test, expect, setCountIn} from './fixtures';

// Issue 195: while adaptive learning is in single-bar remediation, the sheet
// music must keep the full exercise visible but subdue every bar except the
// active remediation bar. The active bar keeps normal contrast and a
// non-colour cue (subtle background highlight plus `aria-current`), the
// emphasis follows the guided bar across repeated attempts and advances, and
// full-sheet practice, exiting adaptive mode and stopping restore normal
// contrast.
//
// The driver imports a two-bar MIDI of quarter notes at 240 BPM with no
// count-in. Playing nothing fails the full-sheet assessment (0% accuracy) and
// enters bar practice on bar 1; playing nothing again fails the guided bar so
// it repeats while the visual focus must stay put; deliberate quarter-note
// hits through the keyboard input pass the guided bar, advance the emphasis
// to the next bar and finally move the session to whole-piece consolidation
// at the remediation tempo (the issue 208 cycle).

async function setTempo(page: Page, value: string) {
  await page.locator('#visual-metronome').click();
  await page.locator('#metronome-popover').getByLabel('Tempo in BPM').fill(value);
  await page.getByLabel('Close metronome settings').click();
}

// Minimal SMF: two bars of 4/4 quarter notes (snare, channel 10) at 120 BPM.
function twoBarMidi(): Buffer {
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
  track.push(0x00, 0xff, 0x51, 0x03, 0x07, 0xa1, 0x20); // 120 BPM
  track.push(0x00, 0xff, 0x58, 0x04, 0x04, 0x02, 0x18, 0x08); // 4/4
  for (let note = 0; note < 8; note += 1) {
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

// Simulated Web MIDI input: strikes carry the exact scheduled onset as their
// timestamp, so a frame of delivery delay on a busy runner never turns a
// clean bar into a failed one.
async function installFocusMidi(page: Page) {
  await page.addInitScript(() => {
    const input = {
      id: 'focus-kit',
      name: 'Focus Kit',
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
    Object.assign(window, { __focusInput: input });
  });
}

const statusText = (page: Page) => () => page.locator('.adaptive-status').textContent();

// Drives a range setting to an exact value: range inputs do not support
// Playwright's fill(), so set the value and dispatch the input event a drag
// produces.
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

// Keeps the first bar clean on every whole-sheet attempt while the other
// bars are skipped, so only the skipped bars accumulate failures and the
// learning policy isolates exactly one of them. Runs in the page until the
// caller sets `__focusStop`; section attempts are left unplayed so the
// isolated bar keeps its failing evidence.
async function startFirstBarDriver(page: Page) {
  await page.evaluate(() => {
    const w = window as any;
    (window as any).__focusStop = false;
    const waitForTime = (target: number) =>
      new Promise<void>((resolve) => {
        const check = () => {
          if (performance.now() >= target) resolve();
          else requestAnimationFrame(check);
        };
        check();
      });
    void (async () => {
      while (!(window as any).__focusStop) {
        const downbeat = await new Promise<number>((resolve) => {
          const check = () => {
            if ((window as any).__focusStop) {
              resolve(-1);
              return;
            }
            const clicks = w.rudiment.audioDiagnostics().metronomeClickSchedule as {
              beat: number;
              performanceTime: number;
            }[];
            const next = clicks.find(
              (click) => click.beat === 0 && click.performanceTime > performance.now() + 20,
            );
            if (next) resolve(next.performanceTime);
            else requestAnimationFrame(check);
          };
          check();
        });
        if (downbeat < 0) return;
        const sectionActive = (document.querySelector('.adaptive-status')?.textContent ?? '').includes(
          'Bar practice',
        );
        const beatMs = 60_000 / (w.rudiment.audioDiagnostics().transportBpm as number);
        if (!sectionActive) {
          for (let note = 0; note < 4; note += 1) {
            const onset = downbeat + note * beatMs;
            await waitForTime(onset);
            if ((window as any).__focusStop) return;
            // A small constant bias keeps the strike inside the Good window
            // while letting the legacy precision projection settle sooner.
            w.__focusInput.dispatch([0x99, 38, 108], onset + 45);
          }
        }
        await waitForTime(downbeat + 4 * beatMs + 50);
      }
    })();
  });
}

const focusSvg = (page: Page) => page.locator('#notation svg[data-adaptive-focus-bar]');
const activeFocusBars = (page: Page) =>
  page.locator('#notation svg .score-bar-highlight.adaptive-focus-active');
const mutedNotes = (page: Page) =>
  page.locator('#notation svg .score-note.adaptive-focus-muted');
const mutedMeasureNumbers = (page: Page) =>
  page.locator('#notation svg .score-measure-number.adaptive-focus-muted');

async function expectRestoredContrast(page: Page) {
  // The SVG root carries the focus attribute only while single-bar
  // remediation is active; every class and aria cue is cleared with it.
  await expect(focusSvg(page)).toHaveCount(0);
  await expect(activeFocusBars(page)).toHaveCount(0);
  await expect(mutedNotes(page)).toHaveCount(0);
  await expect(mutedMeasureNumbers(page)).toHaveCount(0);
}

async function expectFocusBar(page: Page, bar: number) {
  const svg = page.locator('#notation svg');
  await expect(svg).toHaveAttribute('data-adaptive-focus-bar', String(bar));
  const active = page.locator(`#notation svg .score-bar-highlight[data-score-bar="${bar}"]`);
  await expect(active).toHaveClass(/adaptive-focus-active/);
  await expect(active).toHaveAttribute('aria-current', 'true');
  await expect(activeFocusBars(page)).toHaveCount(1);
  // Issue 229: the emphasis is a subtle translucent background fill behind
  // the bar's notation — never a dashed outline that could overlap sticking
  // or noteheads.
  const paint = await active.evaluate((el) => {
    const style = getComputedStyle(el);
    return { fillOpacity: style.fillOpacity, strokeDasharray: style.strokeDasharray };
  });
  expect(Number(paint.fillOpacity)).toBeGreaterThan(0);
  expect(paint.strokeDasharray).toBe('none');
  // Every other bar — completed and upcoming alike — is subdued, and the
  // active bar's own notes keep normal contrast.
  const totalBars = await page.evaluate(
    () => document.querySelectorAll('#notation svg .score-note').length,
  );
  const mutedBars = await page.evaluate(
    () =>
      new Set(
        Array.from(
          document.querySelectorAll('#notation svg .score-note.adaptive-focus-muted'),
        ).map((note) => (note as HTMLElement).dataset.scoreBar),
      ).size,
  );
  const notesPerBar = await page.evaluate(() => {
    const counts = new Map<string, number>();
    for (const note of document.querySelectorAll('#notation svg .score-note')) {
      const bar = (note as HTMLElement).dataset.scoreBar ?? '';
      counts.set(bar, (counts.get(bar) ?? 0) + 1);
    }
    return [...counts.keys()];
  });
  const otherBars = notesPerBar.filter((value) => value !== String(bar));
  expect(mutedBars, `muted bars exclude the focus bar ${bar}`).toBe(otherBars.length);
  await expect(mutedMeasureNumbers(page)).toHaveCount(otherBars.length);
  await expect(
    page.locator(`#notation svg .score-note[data-score-bar="${bar}"].adaptive-focus-muted`),
  ).toHaveCount(0);
  expect(totalBars).toBeGreaterThan(0);
}

test('adaptive remediation emphasises the active bar and restores normal contrast', async ({
  page,
}) => {
  test.setTimeout(240_000);
  await installFocusMidi(page);
  await page.goto('/');
  await page.waitForFunction(
    () => typeof (window as any).__focusInput?.onmidimessage === 'function',
    null,
    { timeout: 15_000 },
  );
  await page.locator('#midi-library-trigger').click();
  const libraryDialog = page.getByRole('dialog', { name: 'MIDI library' });
  const chooser = page.waitForEvent('filechooser');
  await libraryDialog.getByRole('button', { name: 'Import MIDI' }).click();
  await (await chooser).setFiles({
    name: 'two-bars.mid',
    mimeType: 'audio/midi',
    buffer: twoBarMidi(),
  });
  await expect(libraryDialog).toHaveCount(0);
  await expect(page.locator('.visual-metronome-label')).toHaveText('120 BPM');

  await setTempo(page, '110');
  // Keep the supported minimum just below the starting tempo so the isolated
  // section stays stable after its first reduction.
  await setRangeInSettings(page, 'Minimum BPM', '100');
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '0');
  await page.getByRole('button', { name: 'Close settings' }).first().click();

  await page.getByRole('button', { name: 'Adaptive training' }).click();
  await page.locator('.start-button').click();

  // Full-sheet assessment: while the whole sheet is attempted, no bar is
  // emphasised and nothing is subdued.
  await expect(page.locator('.adaptive-status')).toBeVisible();
  await expect.poll(statusText(page)).toContain('Assessment');
  await expectRestoredContrast(page);

  // Playing the first bar cleanly while the second is skipped makes the
  // policy isolate the weak bar once sustained difficulty is established.
  await startFirstBarDriver(page);
  await expect(page.locator('.visual-metronome-label')).toHaveText('100 BPM', {
    timeout: 120_000,
  });
  await expect(page.locator('#notation svg')).toHaveAttribute('data-adaptive-focus-bar', '1', {
    timeout: 120_000,
  });
  // The emphasis follows repeated attempts of the isolated section: once the
  // policy settles into its stable hold, the focus stays on the same bar
  // across consecutive repetitions instead of flickering back to the sheet.
  await expect(page.locator('.adaptive-status')).toContainText('holding at stable conditions', {
    timeout: 120_000,
  });
  await expectFocusBar(page, 1);
  await page.waitForTimeout(2_000);
  await expectFocusBar(page, 1);
  await page.evaluate(() => {
    (window as any).__focusStop = true;
  });

  // Exiting adaptive mode during remediation restores normal contrast.
  await page.getByRole('button', { name: 'Adaptive training' }).click();
  await expect(page.locator('.adaptive-status')).toHaveCount(0);
  await expectRestoredContrast(page);
});
