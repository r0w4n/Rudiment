import { test, expect } from './fixtures';

// Issues #533 and #638: the hysteretic timing cue is driven by real confirmed
// hits through the #532 estimator. This browser proof uses deliberately late
// keyboard hits (following the transport beat) to show that a flat offset asks
// for placement rather than speed, then uses genuinely drifting hits to enter
// the Dragging correction. It also checks the overlay is absent with Coach off,
// clears after early hits, and stays neutral through the count-in.

function longSnareMidi(bars = 16, mixedVoiceEighths = false): Buffer {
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
  const notesPerBar = mixedVoiceEighths ? 8 : 4;
  const spacing = (4 * ppq) / notesPerBar;
  const duration = spacing / 2;
  for (let note = 0; note < bars * notesPerBar; note += 1) {
    const instrument = mixedVoiceEighths && note < notesPerBar ? 36 : 38;
    track.push(...varLen(note === 0 ? 0 : spacing - duration), 0x99, instrument, 100);
    track.push(...varLen(duration), 0x89, instrument, 0);
  }
  track.push(...varLen(duration), 0xff, 0x2f, 0x00);
  const trackData = Buffer.from(track);
  const trackHeader = Buffer.alloc(8);
  trackHeader.write('MTrk', 0);
  trackHeader.writeUInt32BE(trackData.length, 4);
  return Buffer.concat([header, trackHeader, trackData]);
}

async function importLongExercise(page: import('@playwright/test').Page, bars = 16, mixedVoiceEighths = false) {
  await page.locator('#midi-library-trigger').click();
  const library = page.getByRole('dialog', { name: 'Exercise library' });
  const chooser = page.waitForEvent('filechooser');
  await library.getByRole('button', { name: 'Import MIDI' }).click();
  await (
    await chooser
  ).setFiles({
    name: 'long-snare.mid',
    mimeType: 'audio/midi',
    buffer: longSnareMidi(bars, mixedVoiceEighths),
  });
  await expect(library).toHaveCount(0);
}

test('a switch between two steady drum voices does not trigger a speed cue', async ({ page }) => {
  await page.goto('/');
  // A third bar gives the live cue time to render before the pass settles.
  await importLongExercise(page, 3, true);
  await setCountIn(page, '0');
  await page.getByRole('button', { name: 'Coach', exact: true }).click();
  const result = page.evaluate(async () => {
    const app = (window as any).rudiment;
    const cue = document.querySelector('.coach-cue')!;
    const cues = new Set<string | null>();
    const observer = new MutationObserver((records) => {
      for (const record of records) cues.add(record.oldValue);
      cues.add(cue.getAttribute('data-cue'));
    });
    observer.observe(cue, { attributes: true, attributeFilter: ['data-cue'], attributeOldValue: true });
    try {
      const deadline = performance.now() + 5_000;
      let audio = app.audioDiagnostics();
      while ((!audio.activeRun || audio.originProvisional) && performance.now() < deadline) {
        await new Promise<void>((resolve) => requestAnimationFrame(() => resolve()));
        audio = app.audioDiagnostics();
      }
      if (!audio.activeRun || audio.originProvisional) throw new Error('Coach transport has no settled origin');
      for (let index = 0; index < 16; index += 1) {
        const kick = index < 8;
        const strikeTime = audio.originPerformanceMs + index * 250 - (kick ? 3 : 55);
        await new Promise<void>((resolve) => setTimeout(resolve, strikeTime - performance.now() + 2));
        const event = new KeyboardEvent('keydown', { key: kick ? 'k' : 'j', bubbles: true });
        Object.defineProperty(event, 'timeStamp', { value: strikeTime });
        window.dispatchEvent(event);
      }
      await new Promise<void>((resolve) => setTimeout(resolve, 180));
      const judged = [...document.querySelectorAll('.score-note[data-judgement]')]
        .filter((note) => Number(note.getAttribute('data-beat')) < 8)
        .map((note) => note.getAttribute('data-judgement'));
      return { cues: [...cues], judged };
    } finally {
      observer.disconnect();
    }
  });
  await page.locator('.start-button').click();
  const { cues, judged } = await result;
  expect(judged).toHaveLength(16);
  expect(judged).not.toContain('missed');
  expect(cues).not.toContain('rushing');
  expect(cues).not.toContain('dragging');
});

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
  { hits, offsetMs, driftMs = 0, stopAtCue }: { hits: number; offsetMs: number; driftMs?: number; stopAtCue?: string },
) {
  return page.evaluate(
    async ({ hits, offsetMs, driftMs, stopAtCue }) => {
      const app = (window as any).rudiment;
      const raf = () => new Promise<void>((resolve) => requestAnimationFrame(() => resolve()));
      const currentCue = () => document.querySelector('.coach-cue')?.getAttribute('data-cue') ?? null;
      const deadline = performance.now() + 20_000;
      while (!(app.currentAudioBeat() > 0.05) && performance.now() < deadline) await raf();
      const bpm = app.audioDiagnostics().transportBpm || 120;
      const beatMs = 60_000 / bpm;
      let beat = Math.ceil(app.currentAudioBeat()) + 1;
      let driven = 0;
      // What the driver actually delivered, so a recovery assertion can
      // require genuinely corrective (early) hits rather than accepting any
      // cue change.
      const samples: { actualBeat: number; errorMs: number }[] = [];
      for (let index = 0; index < hits; index += 1) {
        const target = beat + (offsetMs + index * driftMs) / beatMs;
        // Poll the authoritative transport more frequently than display refresh.
        // RAF quantizes a requested early hit to the next frame and can turn a
        // -20 ms recovery into barely-early input on a 60 Hz browser.
        while (app.currentAudioBeat() < target) {
          await new Promise((resolve) => setTimeout(resolve, 1));
        }
        const actualBeat = app.currentAudioBeat();
        window.dispatchEvent(new KeyboardEvent('keydown', { key: 'j', bubbles: true }));
        await new Promise((resolve) => setTimeout(resolve, 0));
        samples.push({ actualBeat, errorMs: (actualBeat - beat) * beatMs });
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
      return { driven, cue: currentCue(), samples };
    },
    { hits, offsetMs, driftMs, stopAtCue },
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

  // Coach on with a count-in: start a fresh run, prove the transport is in its
  // count-in phase, and that the cue stays neutral for it.
  await setCountIn(page, '1');
  await page.getByRole('button', { name: 'Coach' }).click();
  await page.locator('.start-button').click();
  await expect(page.locator('#visual-metronome')).toHaveClass(/count-in/, { timeout: 15_000 });
  await expect(page.locator('.coach-cue')).toHaveAttribute('data-cue', 'neutral');
  await expect(page.locator('#visual-metronome')).not.toHaveClass(/count-in/, { timeout: 15_000 });
  await expect
    .poll(() => page.evaluate(() => (window as any).rudiment.currentAudioBeat()), {
      timeout: 15_000,
    })
    .toBeGreaterThan(0.05);

  // A flat +30 ms offset is a placement problem, not a speed problem: the cue
  // must ask for the pulse and never tell the player to speed up or slow down.
  // Drive until it settles: a noisy slope can briefly enter Dragging first and
  // the direction then clears to neutral before Placement re-enters, so a
  // fixed hit count asserts a transient instead of the settled cue.
  const placement = await driveHits(page, { hits: 28, offsetMs: 30, stopAtCue: 'placement' });
  expect(placement.cue).toBe('placement');
  // The delivered hits were late, so the placement cue is evidence about a
  // real offset rather than about on-time input.
  const meanPlacementError =
    placement.samples.reduce((sum, sample) => sum + sample.errorMs, 0) / placement.samples.length;
  expect(meanPlacementError, JSON.stringify(placement.samples)).toBeGreaterThan(5);
  await expect(page.locator('.coach-cue-live')).toHaveText('Match the pulse.');
  await expect(page.locator('.coach-cue-label')).toHaveText('Match the pulse');
  await expect(page.locator('.coach-cue-label')).toHaveCSS('opacity', '1');
  expect(await page.locator('.coach-cue').evaluate((element) => getComputedStyle(element).pointerEvents)).toBe('none');
  // Recovery B: first feedback is a large icon overlay, not small top text.
  const placementIcon = page.locator('.coach-cue-icon svg');
  await expect(placementIcon).toBeVisible();
  const placementIconBox = await placementIcon.boundingBox();
  expect(placementIconBox?.width).toBeGreaterThanOrEqual(40);
  expect(placementIconBox?.height).toBeGreaterThanOrEqual(40);
  const placementCueBox = await page.locator('.coach-cue').boundingBox();
  expect(placementCueBox?.height).toBeGreaterThanOrEqual(70);
  await expect(page.locator('#notation svg')).toBeVisible();
  await page.locator('#notation').focus();
  expect(await page.locator('#notation').evaluate((element) => document.activeElement === element)).toBe(true);

  // Restart so the drift is judged on its own, then feed truly drifting late
  // hits (each later than the last) to earn the speed correction, with the
  // action first and the cause second.
  await page.getByRole('button', { name: /Restart/ }).click();
  await driveHits(page, { hits: 16, offsetMs: 0, driftMs: 3, stopAtCue: 'dragging' });
  await expect(page.locator('.coach-cue')).toHaveAttribute('data-cue', 'dragging', {
    timeout: 15_000,
  });
  await expect(page.locator('.coach-cue-live')).toHaveText('Pick up. Dragging.');
  await expect(page.locator('.coach-cue-label')).toHaveText('Pick up · Dragging');
  await expect(page.locator('.coach-cue-icon svg')).toBeVisible();
  const draggingIconBox = await page.locator('.coach-cue-icon svg').boundingBox();
  expect(draggingIconBox?.width).toBeGreaterThanOrEqual(40);
  expect(draggingIconBox?.height).toBeGreaterThanOrEqual(40);

  // Early hits pull the signed bias back. Stop at the first neutral result so
  // the check proves the cue clears without depending on where a longer
  // overcorrection would leave it.
  // The scripted driver polls currentAudioBeat once per animation frame, so a
  // 20 ms lead can be reduced to only a few milliseconds by frame quantisation.
  // Leave enough margin that the delivered events remain unambiguously early.
  const recovery = await driveHits(page, { hits: 40, offsetMs: -50, stopAtCue: 'neutral' });
  expect(recovery.cue).toBe('neutral');
  // The recovery is genuine corrective evidence inside one active attempt:
  // the delivered hits were early on average, the audible beat stayed
  // monotonic and never reached the end of the 16-bar pass, so neither a
  // transport wrap nor an attempt-boundary reset can explain the neutral cue.
  expect(recovery.samples.length).toBeGreaterThan(0);
  const meanDeliveredError =
    recovery.samples.reduce((sum, sample) => sum + sample.errorMs, 0) / recovery.samples.length;
  expect(meanDeliveredError, JSON.stringify(recovery.samples)).toBeLessThan(-5);
  const recoveryBeats = recovery.samples.map((sample) => sample.actualBeat);
  expect(recoveryBeats.every((beat, index) => index === 0 || beat > recoveryBeats[index - 1])).toBe(true);
  expect(Math.max(...recoveryBeats)).toBeLessThan(16 * 4 - 2);
  await expect(page.locator('.coach-cue')).toHaveAttribute('data-cue', 'neutral');
  await expect(page.locator('.coach-cue-live')).toHaveText('');
  await expect(page.locator('.coach-cue-icon svg')).toHaveCount(0);

  // Coach off removes the overlay entirely.
  await page.getByRole('button', { name: /Pause/ }).click();
  await page.getByRole('button', { name: 'Coach' }).click();
  await expect(page.locator('.coach-cue')).toHaveCount(0);
});

test('Coach cue mounts for a MIDI drum-started run', async ({ page }) => {
  test.setTimeout(120_000);
  await page.addInitScript(() => {
    const input = {
      id: 'coach-midi-kit',
      name: 'Coach Kit',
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
      dispatch: (data: number[]) => input.onmidimessage?.({ data: new Uint8Array(data), timeStamp: performance.now() }),
    };
    const access = {
      inputs: new Map([[input.id, input]]),
      outputs: new Map(),
      sysexEnabled: false,
      onstatechange: null,
      addEventListener: () => {},
      removeEventListener: () => {},
    };
    Object.defineProperty(navigator, 'requestMIDIAccess', { configurable: true, value: async () => access });
    Object.defineProperty(navigator, 'permissions', {
      configurable: true,
      value: { query: async () => ({ state: 'granted', onchange: null }) },
    });
    Object.assign(window, { __coachMidiInput: input });
  });
  await page.goto('/');
  await page.waitForFunction(() => typeof (window as any).__coachMidiInput?.onmidimessage === 'function');
  await setCountIn(page, '0');
  await page.getByRole('button', { name: 'Coach' }).click();
  // A physical drum hit, not the Start button or a keyboard shortcut, starts
  // the run; the cue is mounted for it and stays neutral before evidence.
  await page.evaluate(() => (window as any).__coachMidiInput.dispatch([0x99, 38, 100]));
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible({ timeout: 15_000 });
  await expect(page.locator('.coach-cue')).toHaveAttribute('data-cue', 'neutral');
  await expect(page.locator('.coach-cue-live')).toHaveText('');
  await page.getByRole('button', { name: /Pause/ }).click();
});

test('Coach cue and live text clear when another exercise loads', async ({ page }) => {
  test.setTimeout(180_000);
  await page.goto('/');
  await importLongExercise(page, 6);
  await setCountIn(page, '0');
  await page.getByRole('button', { name: 'Coach' }).click();
  await page.getByRole('button', { name: /Start practice/ }).click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible({ timeout: 15_000 });

  // Enter the Dragging cue with genuinely drifting hits, then navigate to
  // another exercise from the library while the cue still presents live
  // coaching state.
  await driveHits(page, { hits: 16, offsetMs: 0, driftMs: 3, stopAtCue: 'dragging' });
  await expect(page.locator('.coach-cue')).toHaveAttribute('data-cue', 'dragging', {
    timeout: 15_000,
  });
  await page.locator('#midi-library-trigger').click();
  const library = page.getByRole('dialog', { name: 'Exercise library' });
  await library.locator('.library-card.bundled-entry .library-load').first().click();
  await expect(library).toHaveCount(0);
  await expect(page.locator('.coach-cue')).toHaveAttribute('data-cue', 'neutral');
  await expect(page.locator('.coach-cue-live')).toHaveText('');
});
