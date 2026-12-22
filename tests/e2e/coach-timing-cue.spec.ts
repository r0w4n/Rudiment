import { test, expect } from './fixtures';

// Issue #533 (Coach drift 2/2): the hysteretic rushing/dragging cue is driven
// by real confirmed hits through the #532 estimator. This browser proof uses
// deliberately late keyboard hits (following the transport beat) to enter the
// Dragging cue in Coach mode, checks the overlay is absent with Coach off,
// clears after early hits, and stays neutral through the count-in.

function longSnareMidi(bars = 16): Buffer {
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
  for (let note = 0; note < bars * 4; note += 1) {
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

async function importLongExercise(page: import('@playwright/test').Page, bars = 16) {
  await page.locator('#midi-library-trigger').click();
  const library = page.getByRole('dialog', { name: 'MIDI library' });
  const chooser = page.waitForEvent('filechooser');
  await library.getByRole('button', { name: 'Import MIDI' }).click();
  await (
    await chooser
  ).setFiles({
    name: 'long-snare.mid',
    mimeType: 'audio/midi',
    buffer: longSnareMidi(bars),
  });
  await expect(library).toHaveCount(0);
}

async function setCountIn(page: import('@playwright/test').Page, value: string) {
  await page.locator('#visual-metronome').click();
  await page.locator('#metronome-popover .metronome-count-in select').evaluate((select, next) => {
    (select as HTMLSelectElement).value = next;
    select.dispatchEvent(new Event('change', { bubbles: true }));
  }, value);
  await page.getByLabel('Close metronome settings').click();
}

async function driveHits(
  page: import('@playwright/test').Page,
  { hits, offsetMs, stopAtCue }: { hits: number; offsetMs: number; stopAtCue?: string },
) {
  return page.evaluate(
    async ({ hits, offsetMs, stopAtCue }) => {
      const app = (window as any).rudiment;
      const raf = () => new Promise<void>((resolve) => requestAnimationFrame(() => resolve()));
      const currentCue = () =>
        document.querySelector('.coach-cue')?.getAttribute('data-cue') ?? null;
      const deadline = performance.now() + 20_000;
      while (!(app.currentAudioBeat() > 0.05) && performance.now() < deadline) await raf();
      const bpm = app.audioDiagnostics().transportBpm || 120;
      const beatMs = 60_000 / bpm;
      let beat = Math.ceil(app.currentAudioBeat()) + 1;
      let driven = 0;
      for (let index = 0; index < hits; index += 1) {
        const target = beat + offsetMs / beatMs;
        while (app.currentAudioBeat() < target) await raf();
        window.dispatchEvent(new KeyboardEvent('keydown', { key: 'j', bubbles: true }));
        await new Promise((resolve) => setTimeout(resolve, 0));
        beat += 1;
        driven += 1;
        if (stopAtCue) {
          // Give the reactive attribute update two frames, then stop on the
          // first hit that reaches the requested cue so a later overcorrection
          // cannot re-enter the opposite cue.
          await raf();
          await raf();
          if (currentCue() === stopAtCue) break;
        }
      }
      return { driven, cue: currentCue() };
    },
    { hits, offsetMs, stopAtCue },
  );
}

test('Coach drift cue follows late hits, hides with Coach off and clears on recovery', async ({ page }) => {
  test.setTimeout(180_000);
  await page.goto('/');
  await importLongExercise(page);
  await setCountIn(page, '0');

  // Coach off: the same late hits never mount the overlay.
  await page.getByRole('button', { name: /Start practice/ }).click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible({ timeout: 15_000 });
  await driveHits(page, { hits: 14, offsetMs: 30 });
  await expect(page.locator('.coach-cue')).toHaveCount(0);
  await page.getByRole('button', { name: /Pause/ }).click();

  // Coach on with a count-in: restart a fresh run (the resume path passes zero
  // count beats), prove the transport is in its count-in phase, and that the
  // cue stays neutral for it.
  await setCountIn(page, '1');
  await page.getByRole('button', { name: 'Coach' }).click();
  await page.getByRole('button', { name: /Restart/ }).click();
  await expect(page.locator('#visual-metronome')).toHaveClass(/count-in/, { timeout: 15_000 });
  await expect(page.locator('.coach-cue')).toHaveAttribute('data-cue', 'neutral');
  await expect(page.locator('#visual-metronome')).not.toHaveClass(/count-in/, { timeout: 15_000 });
  await expect
    .poll(() => page.evaluate(() => (window as any).rudiment.currentAudioBeat()), {
      timeout: 15_000,
    })
    .toBeGreaterThan(0.05);

  // Sustained late hits enter Dragging; the overlay stays transparent and
  // non-interactive, and the polite live region carries the plain wording.
  await driveHits(page, { hits: 14, offsetMs: 30 });
  await expect(page.locator('.coach-cue')).toHaveAttribute('data-cue', 'dragging', {
    timeout: 15_000,
  });
  await expect(page.locator('.coach-cue-live')).toHaveText('Dragging. Push on.');
  // Only the active label is visible; the two labels share a grid cell.
  await expect(page.locator('.coach-cue-label.coach-cue-dragging')).toHaveCSS('opacity', '0.72');
  await expect(page.locator('.coach-cue-label.coach-cue-rushing')).toHaveCSS('opacity', '0');
  expect(await page.locator('.coach-cue').evaluate((element) => getComputedStyle(element).pointerEvents)).toBe('none');
  await expect(page.locator('#notation svg')).toBeVisible();
  await page.locator('#notation').focus();
  expect(await page.locator('#notation').evaluate((element) => document.activeElement === element)).toBe(true);

  // Early hits pull the signed bias back. Stop at the first neutral result so
  // the check proves the cue clears without depending on where a longer
  // overcorrection would leave it.
  const recovery = await driveHits(page, { hits: 30, offsetMs: -20, stopAtCue: 'neutral' });
  expect(recovery.cue).toBe('neutral');
  await expect(page.locator('.coach-cue')).toHaveAttribute('data-cue', 'neutral');
  await expect(page.locator('.coach-cue-live')).toHaveText('');

  // Coach off removes the overlay entirely.
  await page.getByRole('button', { name: /Pause/ }).click();
  await page.getByRole('button', { name: 'Coach' }).click();
  await expect(page.locator('.coach-cue')).toHaveCount(0);
});

test('Coach cue and live text clear when another exercise loads', async ({ page }) => {
  test.setTimeout(180_000);
  await page.goto('/');
  await importLongExercise(page, 6);
  await setCountIn(page, '0');
  await page.getByRole('button', { name: 'Coach' }).click();
  await page.getByRole('button', { name: /Start practice/ }).click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible({ timeout: 15_000 });

  // Enter the Dragging cue, then navigate to another exercise from the
  // library while the cue is still presenting live coaching state.
  await driveHits(page, { hits: 14, offsetMs: 30 });
  await expect(page.locator('.coach-cue')).toHaveAttribute('data-cue', 'dragging', {
    timeout: 15_000,
  });
  await page.locator('#midi-library-trigger').click();
  const library = page.getByRole('dialog', { name: 'MIDI library' });
  await library.locator('.library-card.bundled-entry .library-load').first().click();
  await expect(library).toHaveCount(0);
  await expect(page.locator('.coach-cue')).toHaveAttribute('data-cue', 'neutral');
  await expect(page.locator('.coach-cue-live')).toHaveText('');
});
