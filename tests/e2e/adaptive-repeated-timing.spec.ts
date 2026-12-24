import type { Page } from '@playwright/test';
import { test, expect, selectDisplayMode } from './fixtures';
import { installMidiDrumInput } from './adaptive-input';

// Issue #677 (Coach C05b1): after two comparable passes the boundary result
// text names one repeated matched timing error with its source bar and one
// playable placement instruction. The proof drives real scripted MIDI hits on
// the authoritative audio clock through the actual attempt boundary, then
// reads the rendered `.coach-guidance` line in both score views.

// Four bars of 4/4 quarter-note snares (16 required notes) at 120 BPM.
function fourBarSnareMidi(): Buffer {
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
  const track: number[] = [];
  track.push(0x00, 0xff, 0x51, 0x03, 0x07, 0xa1, 0x20); // 120 BPM
  track.push(0x00, 0xff, 0x58, 0x04, 0x04, 0x02, 0x18, 0x08); // 4/4
  for (let note = 0; note < 16; note += 1) {
    track.push(...varLen(note === 0 ? 0 : ppq - 240), 0x99, 38, 100);
    track.push(...varLen(240), 0x89, 38, 0);
  }
  track.push(...varLen(240), 0xff, 0x2f, 0x00);
  const trackData = Buffer.from(track);
  const trackHeader = Buffer.alloc(8);
  trackHeader.write('MTrk', 0);
  trackHeader.writeUInt32BE(trackData.length, 4);
  return Buffer.concat([header, trackHeader, trackData]);
}

async function importExercise(page: Page): Promise<void> {
  await page.locator('#midi-library-trigger').click();
  const library = page.getByRole('dialog', { name: 'MIDI library' });
  const chooser = page.waitForEvent('filechooser');
  await library.getByRole('button', { name: 'Import MIDI' }).click();
  await (
    await chooser
  ).setFiles({
    name: 'four-bar-snare.mid',
    mimeType: 'audio/midi',
    buffer: fourBarSnareMidi(),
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
  await page
    .locator('#metronome-popover .metronome-count-in select')
    .evaluate((select) => {
      (select as HTMLSelectElement).value = '0';
      select.dispatchEvent(new Event('change', { bubbles: true }));
    });
  await page.getByLabel('Close metronome settings').click();
}

type PassPlan = { lateBeats: number[] };
type DriveReport = { delivered: number; consumed: number };

// Drives whole passes of scripted MIDI snare hits on the audio clock. Every
// expected beat is either dispatched once or skipped when a stalled frame
// left it unreachable, so a degraded beat becomes a miss instead of an
// uncontrolled judgement. Planned beats aim +75 ms past their onset: inside
// the canonical match window (100 ms) but outside Good (60 ms), so a
// delivered planned hit is a matched canonical Late with one frame of
// margin. The transport restarts its beat clock every pass; the driver
// detects the wrap and continues into the successor pass, skipping beats the
// wrap already left behind. Stops when `passes` passes have been consumed
// and reports both counts.
async function drivePasses(
  page: Page,
  {
    passes,
    plans,
    beatsPerPass = 16,
  }: { passes: number; plans: PassPlan[]; beatsPerPass?: number },
): Promise<DriveReport> {
  return page.evaluate(
    async ({ passes, plans, beatsPerPass }) => {
      const app = (window as any).rudiment;
      const input = (window as any).__repeatedTimingMidiInput;
      const raf = () => new Promise<void>((resolve) => requestAnimationFrame(() => resolve()));
      const deadline = performance.now() + 150_000;
      while (!(app.currentAudioBeat() > 0.05) && performance.now() < deadline) await raf();
      const bpm = app.audioDiagnostics().transportBpm || 120;
      const beatMs = 60_000 / bpm;
      const lateBeats = new Set(
        plans.flatMap((plan, index) => (index < passes ? plan.lateBeats : [])),
      );
      const total = passes * beatsPerPass;
      let delivered = 0;
      let consumed = 0;
      // Skip whatever the start (or a pass wrap) already left behind: a hit
      // dispatched far past its onset proves nothing about placement.
      let nextBeat = Math.ceil(app.currentAudioBeat());
      let lastRaw = -1;
      while (consumed < total && performance.now() < deadline) {
        const raw = app.currentAudioBeat();
        if (!Number.isFinite(raw) || raw < 0) {
          await raf();
          continue;
        }
        if (lastRaw >= 0 && raw + 0.5 < lastRaw) {
          // The transport wrapped into the successor pass.
          nextBeat = Math.ceil(raw);
        }
        lastRaw = raw;
        if (nextBeat >= beatsPerPass) {
          await raf();
          continue;
        }
        // Judgement-safe dispatch bands (all in ms past the onset):
        // - on-time beats dispatch inside Perfect/Good (<= 55 ms) and are
        //   skipped beyond, so a stalled frame can never fake a Late;
        // - planned late beats dispatch inside (75, 95] ms, within the
        //   canonical match window (100 ms) but outside Good (60 ms), with
        //   the same stall guard.
        const late = lateBeats.has(nextBeat);
        const earliest = late ? 75 / beatMs : 0;
        const latest = (late ? 95 : 55) / beatMs;
        const past = raw - nextBeat;
        if (past >= earliest) {
          if (past <= latest) {
            input.dispatch([0x99, 38, 100]);
            delivered += 1;
          }
          consumed += 1;
          nextBeat += 1;
        }
        await raf();
      }
      return { delivered, consumed };
    },
    { passes, plans, beatsPerPass },
  );
}

async function startCoachedRun(page: Page): Promise<void> {
  await page.getByRole('button', { name: 'Coach' }).click();
  await page.locator('.start-button').click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible({ timeout: 15_000 });
}

async function pauseRun(page: Page): Promise<void> {
  await page.getByRole('button', { name: /Pause/ }).click();
  await expect(page.getByRole('button', { name: /Start practice|Play/ })).toBeVisible({
    timeout: 15_000,
  });
}

test('two comparable passes with the same late snare name it once in both views', async ({
  page,
}) => {
  test.setTimeout(240_000);
  await installMidiDrumInput(page, '__repeatedTimingMidiInput');
  await page.goto('/');
  await importExercise(page);
  await setMetronome(page, true);
  await startCoachedRun(page);

  // Two full passes with the same two late snare positions: source bar 3
  // beat 3 (timeline beat 10) first, and bar 4 beat 2 (timeline beat 13)
  // later in score order.
  const { consumed } = await drivePasses(page, {
    passes: 2,
    plans: [{ lateBeats: [10, 13] }, { lateBeats: [10, 13] }],
  });
  expect(consumed).toBe(32);

  // The boundary names exactly one target with its source bar and the
  // playable instruction; the click is audible, so it may name the click.
  const guidance = page.locator('.coach-guidance');
  await expect(guidance).toContainText(
    'The snare on beat 3 landed late twice. Place it with the click.',
    { timeout: 15_000 },
  );
  await expect(guidance).toContainText('Bar 3');
  // Just that target: the second recurring position is not named.
  expect(await guidance.textContent()).not.toContain('beat 2 landed late');
  await pauseRun(page);

  // The same single line survives the view switch unchanged, in both score
  // views, with no duplicate.
  await selectDisplayMode(page, 'Highway');
  await expect(page.locator('.coach-guidance')).toHaveCount(1);
  await expect(page.locator('.coach-guidance')).toContainText(
    'The snare on beat 3 landed late twice. Place it with the click.',
  );
  await expect(page.locator('.coach-guidance')).toContainText('Bar 3');
  await selectDisplayMode(page, 'Notation');
  await expect(page.locator('.coach-guidance')).toHaveCount(1);
  await expect(page.locator('.coach-guidance')).toContainText('landed late twice');

  // Compact width keeps the instruction visible on its own row.
  await page.setViewportSize({ width: 390, height: 844 });
  await expect(page.locator('.coach-guidance')).toBeVisible();
  await expect(page.locator('.coach-guidance')).toContainText('landed late twice');
  await page.setViewportSize({ width: 1280, height: 720 });
});

test('with the click off the instruction refers to the pulse', async ({ page }) => {
  test.setTimeout(240_000);
  await installMidiDrumInput(page, '__repeatedTimingMidiInput');
  await page.goto('/');
  await importExercise(page);
  await setMetronome(page, false);
  await startCoachedRun(page);

  const { consumed } = await drivePasses(page, {
    passes: 2,
    plans: [{ lateBeats: [10, 13] }, { lateBeats: [10, 13] }],
  });
  expect(consumed).toBe(32);

  const guidance = page.locator('.coach-guidance');
  await expect(guidance).toContainText(
    'The snare on beat 3 landed late twice. Place it with the pulse.',
    { timeout: 15_000 },
  );
  // The pulse wording never claims an audible click.
  expect(await guidance.textContent()).not.toContain('with the click');
  await pauseRun(page);
});

test('one comparable pass alone is a fact and names no recurrence', async ({ page }) => {
  test.setTimeout(180_000);
  await installMidiDrumInput(page, '__repeatedTimingMidiInput');
  await page.goto('/');
  await importExercise(page);
  await setMetronome(page, true);
  await startCoachedRun(page);

  const { consumed } = await drivePasses(page, {
    passes: 1,
    plans: [{ lateBeats: [10, 13] }],
  });
  expect(consumed).toBe(16);
  await pauseRun(page);

  const guidance = page.locator('.coach-guidance');
  // The ordinary factual result is present, but nothing is called repeated.
  await expect(guidance).toContainText('of 16 on time');
  await expect(guidance).toContainText('late in bar 3');
  expect(await guidance.textContent()).not.toContain('landed late twice');
});

test('disjoint late positions across passes never earn "twice"', async ({ page }) => {
  test.setTimeout(240_000);
  await installMidiDrumInput(page, '__repeatedTimingMidiInput');
  await page.goto('/');
  await importExercise(page);
  await setMetronome(page, true);
  await startCoachedRun(page);

  const { consumed } = await drivePasses(page, {
    passes: 2,
    plans: [{ lateBeats: [10, 13] }, { lateBeats: [1, 6] }],
  });
  expect(consumed).toBe(32);
  await pauseRun(page);

  const guidance = page.locator('.coach-guidance');
  await expect(guidance).toContainText('of 16 on time');
  expect(await guidance.textContent()).not.toContain('landed late twice');
});
