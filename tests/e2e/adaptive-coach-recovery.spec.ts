import { test, expect, setCountIn } from './fixtures';

// Coach C04 (#580): the four missing-prerequisite classes each offer one
// recovery action, and the first three never progress, slow down or claim
// success. These drive the real practice path with a short imported exercise
// and keyboard input, then assert both the rendered guidance and the actual
// playback conditions.

type Sample = { tempo: string; guidance: string; success: string; status: string };

// Minimal SMF: `bars` bars of 4/4 quarter notes (snare, channel 10); every bar
// after the first is left empty so an empty-bar selection is playable.
function snareMidi(bars = 2, bpm = 60): Buffer {
  const ppq = 480;
  const microsecondsPerBeat = Math.round(60_000_000 / bpm);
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
  track.push(
    0x00,
    0xff,
    0x51,
    0x03,
    (microsecondsPerBeat >> 16) & 0xff,
    (microsecondsPerBeat >> 8) & 0xff,
    microsecondsPerBeat & 0xff,
  );
  track.push(0x00, 0xff, 0x58, 0x04, 0x04, 0x02, 0x18, 0x08); // 4/4
  let previousTick = 0;
  for (let bar = 0; bar < bars; bar += 1) {
    for (let note = 0; note < 4; note += 1) {
      const tick = (bar * 4 + note) * ppq;
      if (bar > 0) continue;
      track.push(...varLen(tick - previousTick), 0x99, 38, 100);
      track.push(...varLen(240), 0x89, 38, 0);
      previousTick = tick + 240;
    }
  }
  track.push(...varLen(Math.max(0, bars * 4 * ppq - previousTick)), 0xff, 0x2f, 0x00);
  const trackData = Buffer.from(track);
  const trackHeader = Buffer.alloc(8);
  trackHeader.write('MTrk', 0);
  trackHeader.writeUInt32BE(trackData.length, 4);
  return Buffer.concat([header, trackHeader, trackData]);
}

async function importExercise(page: import('@playwright/test').Page, buffer: Buffer) {
  await page.locator('#midi-library-trigger').click();
  const library = page.getByRole('dialog', { name: 'MIDI library' });
  const chooser = page.waitForEvent('filechooser');
  await library.getByRole('button', { name: 'Import MIDI' }).click();
  await (await chooser).setFiles({ name: 'coach-recovery.mid', mimeType: 'audio/midi', buffer });
  await expect(library).toHaveCount(0);
}

async function prepare(page: import('@playwright/test').Page, buffer = snareMidi(1)) {
  await page.goto('/');
  await importExercise(page, buffer);
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '0');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
}

// Records the rendered Coach lines and the transport tempo every frame, so a
// later assertion can prove what the player actually saw and heard.
async function record(page: import('@playwright/test').Page) {
  await page.evaluate(() => {
    const runtime = window as unknown as { __coachSamples?: Sample[] };
    runtime.__coachSamples = [];
    const tick = () => {
      const text = (selector: string) => document.querySelector(selector)?.textContent?.trim() ?? '';
      runtime.__coachSamples!.push({
        tempo: text('.visual-metronome-label'),
        guidance: text('.coach-guidance'),
        success: text('.coach-guidance-success'),
        status: text('.adaptive-status'),
      });
      requestAnimationFrame(tick);
    };
    requestAnimationFrame(tick);
  });
}

async function samples(page: import('@playwright/test').Page): Promise<Sample[]> {
  return page.evaluate(() => (window as unknown as { __coachSamples: Sample[] }).__coachSamples);
}

// Delivers `hits` keyboard hits, one per following beat, so they land inside
// the expected-note windows. `key` is the kit element: `j` is snare, `k` kick.
async function driveHits(page: import('@playwright/test').Page, { hits, key }: { hits: number; key: string }) {
  await page.evaluate(
    async ({ hits, key }) => {
      const app = (window as any).rudiment;
      const raf = () => new Promise<void>((resolve) => requestAnimationFrame(() => resolve()));
      const read = () => app.currentAudioBeat() as number;
      const deadline = performance.now() + 20_000;
      while (!(read() > 0.05) && performance.now() < deadline) await raf();
      // Wait for the next whole beat. The transport loops, so a target beat
      // beyond the current bar would never arrive: detect the wrap instead of
      // waiting for a monotonically increasing beat number.
      let previous = read();
      const nextBeat = async () => {
        const target = Math.floor(previous) + 1;
        for (;;) {
          const now = read();
          if (now < previous - 0.001 || now >= target) {
            previous = now;
            return;
          }
          previous = now;
          await raf();
        }
      };
      for (let index = 0; index < hits; index += 1) {
        await nextBeat();
        window.dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true }));
        await new Promise((resolve) => setTimeout(resolve, 0));
      }
    },
    { hits, key },
  );
}

test('missing input keeps the same tempo and one recovery action', async ({ page }) => {
  test.setTimeout(180_000);
  await prepare(page);
  await record(page);
  await page.getByRole('button', { name: 'Coach' }).click();
  await page.locator('.start-button').click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();

  // No input at all for several complete passes, past familiarisation.
  await expect(page.locator('.coach-guidance')).toContainText('Check the kit, then retry.', {
    timeout: 60_000,
  });
  await page.waitForTimeout(20_000);
  await expect(page.locator('.coach-guidance-success')).toContainText(
    'No progress is recorded until this is resolved.',
  );

  const recorded = await samples(page);
  expect(new Set(recorded.map((sample) => sample.tempo))).toEqual(new Set(['60 BPM']));
  for (const sample of recorded) {
    expect(sample.status).not.toContain('reducing tempo');
    expect(sample.status).not.toContain('advancing to');
    expect(sample.guidance).not.toContain('Next: 55 BPM');
    expect(sample.guidance).not.toContain('Next: 65 BPM');
  }
});

test('unattributable hits offer mapping help instead of a timing diagnosis', async ({ page }) => {
  test.setTimeout(180_000);
  await prepare(page);
  await record(page);
  await page.getByRole('button', { name: 'Coach' }).click();
  await page.locator('.start-button').click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();

  // Kick hits on a snare exercise: input arrives, but nothing matches.
  for (let pass = 0; pass < 2; pass += 1) await driveHits(page, { hits: 4, key: 'k' });

  await expect(page.locator('.coach-guidance')).toContainText(
    'Check the detected instrument and mapping, then retry.',
    { timeout: 60_000 },
  );
  const recorded = await samples(page);
  expect(new Set(recorded.map((sample) => sample.tempo))).toEqual(new Set(['60 BPM']));
  for (const sample of recorded) {
    expect(sample.guidance).not.toContain('late');
    expect(sample.guidance).not.toContain('early');
    expect(sample.status).not.toContain('reducing tempo');
  }
});

test('one matched note asks for a note-count check', async ({ page }) => {
  test.setTimeout(180_000);
  await prepare(page);
  await record(page);
  await page.getByRole('button', { name: 'Coach' }).click();
  await page.locator('.start-button').click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();

  // Exactly one attributable hit: a real count, but no trend.
  await driveHits(page, { hits: 1, key: 'j' });

  await expect(page.locator('.coach-guidance')).toContainText('Check the note count for this bar, then retry.', {
    timeout: 60_000,
  });
  await expect(page.locator('.coach-guidance')).toContainText('1 of 4 matched');
});

// The no-required-notes recovery is covered deterministically by the Rust
// guidance test (`coach_guidance_reports_counts_and_recovers_from_missing_input`):
// a selection with zero required notes has no scored attempt boundary to drive
// through normal playback, so a browser run cannot exercise that action without
// inventing a result. The three input-related recovery actions above are driven
// through the real practice path.

test('guidance stays readable at both widths, both themes and reduced motion', async ({ page }) => {
  await page.goto('/?coach-preview=Fallback');
  const guidance = page.locator('.coach-guidance');
  const success = page.locator('.coach-guidance-success');
  const expected = 'No hits received for 4 required notes. Check the kit, then retry.';
  await expect(guidance).toHaveText(expected);

  const assertVisible = async (label: string) => {
    await expect(guidance, label).toBeVisible();
    await expect(guidance, label).toHaveText(expected);
    await expect(success, label).toBeVisible();
    await expect(success, label).toContainText('Next attempt: the full selection at 60 BPM with the click.');
  };

  // The app defaults to dark notation: start from the supported light theme
  // through its real control, then switch back for the dark pass.
  await page.getByRole('button', { name: 'Open settings' }).click();
  await page.getByLabel('Dark notation').uncheck();
  await page.getByRole('button', { name: 'Close settings' }).first().click();

  for (const width of [1280, 375]) {
    await page.setViewportSize({ width, height: 812 });
    await assertVisible(`light ${width}px`);
  }

  await page.getByRole('button', { name: 'Open settings' }).click();
  await page.getByLabel('Dark notation').check();
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  for (const width of [1280, 375]) {
    await page.setViewportSize({ width, height: 812 });
    await assertVisible(`dark ${width}px`);
  }

  await page.emulateMedia({ reducedMotion: 'reduce' });
  await assertVisible('reduced motion');
});
