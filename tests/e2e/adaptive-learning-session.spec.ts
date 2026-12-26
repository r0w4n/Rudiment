import type { Page } from '@playwright/test';
import { test, expect } from './fixtures';
import {
  dispatchMidiHit,
  installMidiDrumInput,
  startIncompleteHitter,
  startKeyboardHitter,
} from './adaptive-input';

// Issue #513 (Coach 1/4): the Adaptive toggle must drive
// `LearningSession<AdaptiveLearningPolicy>` end to end - attempt ->
// observation -> decision -> applied scope/tempo/metronome at the attempt
// boundary - with no legacy controller in that path.
//
// This is the full-session browser proof: a real adaptive session runs with no
// player input (a legitimate learner case), and the recorded decision stream
// is checked against the *policy's* observable contract rather than the old
// controller's wording:
// - familiarisation decisions come first and change nothing;
// - once evidence is assessed, a tempo decision changes only the tempo (the
//   metronome state stays put at that boundary: one difficulty dimension at a
//   time), and the announced BPM is actually applied;
// - bar practice scope is applied to the notation focus;
// - the session keeps running and making decisions afterwards.

type Sample = {
  t: number;
  status: string;
  tempo: string;
  metronome: boolean;
  focus: string | null;
};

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

// Minimal SMF with a note on the first beat and another on beat 9, so bar 2
// exists but contains no required notes. Selecting only bar 2 is a real,
// playable selection whose expected-note count is zero.
function gappedMidi(): Buffer {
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
  track.push(0x00, 0x99, 38, 100);
  track.push(...varLen(240), 0x89, 38, 0);
  track.push(...varLen(8 * ppq - 240), 0x99, 38, 100);
  track.push(...varLen(240), 0x89, 38, 0);
  track.push(...varLen(240), 0xff, 0x2f, 0x00);
  const trackData = Buffer.from(track);
  const trackHeader = Buffer.alloc(8);
  trackHeader.write('MTrk', 0);
  trackHeader.writeUInt32BE(trackData.length, 4);
  return Buffer.concat([header, trackHeader, trackData]);
}

async function importMidi(page: Page, name: string, buffer: Buffer): Promise<void> {
  await page.locator('#midi-library-trigger').click();
  const libraryDialog = page.getByRole('dialog', { name: 'MIDI library' });
  const chooser = page.waitForEvent('filechooser');
  await libraryDialog.getByRole('button', { name: 'Import MIDI' }).click();
  await (await chooser).setFiles({ name, mimeType: 'audio/midi', buffer });
  await expect(libraryDialog).toHaveCount(0);
}

// Count-in off keeps the attempt boundary a pure musical handoff. Returns the
// configured click support so the successor's conditions can be compared with
// the conditions the run actually started under.
async function setCountInOff(page: Page): Promise<boolean> {
  await page.getByRole('button', { name: 'Open settings' }).click();
  const click = await page.locator('#metronome-popover .metronome-enabled input').isChecked();
  await page.locator('#metronome-popover .metronome-count-in select').evaluate((select) => {
    (select as HTMLSelectElement).value = '0';
    select.dispatchEvent(new Event('change', { bubbles: true }));
  });
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  return click;
}

function clickPhrase(click: boolean): string {
  return click ? 'with the click' : 'without the click';
}

test('a full adaptive session applies the learning policy decisions at attempt boundaries', async ({
  page,
}) => {
  test.setTimeout(240_000);
  await page.goto('/');
  await page.locator('#midi-library-trigger').click();
  const libraryDialog = page.getByRole('dialog', { name: 'MIDI library' });
  const chooser = page.waitForEvent('filechooser');
  await libraryDialog.getByRole('button', { name: 'Import MIDI' }).click();
  await (await chooser).setFiles({
    name: 'one-bar.mid',
    mimeType: 'audio/midi',
    buffer: oneBarMidi(),
  });
  await expect(libraryDialog).toHaveCount(0);
  await expect(page.locator('.visual-metronome-label')).toHaveText('120 BPM');

  // Count-in off keeps every boundary a pure musical handoff. The minimum is
  // clamped just below the starting tempo so the policy reaches its stable
  // guided-bar hold quickly.
  await page.getByRole('button', { name: 'Open settings' }).click();
  await page.locator('#metronome-popover .metronome-count-in select').evaluate((select) => {
    (select as HTMLSelectElement).value = '0';
    select.dispatchEvent(new Event('change', { bubbles: true }));
  });
  await page
    .locator('#settings-dialog label', { hasText: 'Minimum BPM' })
    .locator('input[type="range"]')
    .evaluate((element) => {
      const input = element as HTMLInputElement;
      input.value = '100';
      input.dispatchEvent(new Event('input', { bubbles: true }));
    });
  await page.getByRole('button', { name: 'Close settings' }).first().click();

  await page.evaluate(() => {
    const runtime = window as unknown as {
      rudiment?: { audioDiagnostics?(): { runMetronome: boolean } };
      __sessionSamples?: Sample[];
    };
    runtime.__sessionSamples = [];
    const tick = () => {
      const diagnostics = runtime.rudiment?.audioDiagnostics?.();
      (runtime.__sessionSamples as Sample[]).push({
        t: performance.now(),
        status: document.querySelector('.adaptive-status')?.textContent?.trim() ?? '',
        tempo: document.querySelector('.visual-metronome-label')?.textContent?.trim() ?? '',
        metronome: diagnostics?.runMetronome ?? false,
        focus: document.querySelector('#notation svg')?.getAttribute('data-adaptive-focus-bar') ?? null,
      });
      requestAnimationFrame(tick);
    };
    requestAnimationFrame(tick);
  });

  await page.getByRole('button', { name: 'Coach' }).click();
  await page.locator('.start-button').click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  // Usable but difficult evidence: half the notes are missed. A silent run is
  // missing input, which Coach C04 never turns into a tempo decision.
  await startIncompleteHitter(page);

  // Wait until the policy has applied a tempo decision and then kept running
  // in guided bar practice.
  await expect(page.locator('.adaptive-status')).toContainText('reducing tempo', {
    timeout: 150_000,
  });
  await expect(page.locator('.visual-metronome-label')).toHaveText('110 BPM', {
    timeout: 15_000,
  });
  await expect(page.locator('#notation svg')).toHaveAttribute('data-adaptive-focus-bar', '0', {
    timeout: 30_000,
  });
  // A later decision proves the session continues after the cutover.
  await expect(page.locator('.adaptive-status')).toContainText('Focused bars', {
    timeout: 60_000,
  });
  await expect(page.locator('.adaptive-status')).toContainText('Practice conditions changed', {
    timeout: 30_000,
  });

  const samples = await page.evaluate(
    () => (window as unknown as { __sessionSamples: Sample[] }).__sessionSamples,
  );

  // Familiarisation comes first and changes nothing.
  const firstStatuses = samples
    .map((sample) => sample.status)
    .filter((status, index, all) => status.length > 0 && status !== all[index - 1]);
  // Every announcement is the learning policy's reason text: internal phase
  // names must never be the coach's user-facing message.
  for (const status of firstStatuses) {
    for (const phase of [
      'Inactive',
      'Assessment',
      'Bar practice',
      'Consolidation',
      'Acceleration',
      'Deceleration',
      'Reassessment',
      'Progress check',
    ]) {
      expect(status.startsWith(`${phase} · `), `phase name ${phase} in ${status}`).toBe(false);
    }
  }
  const firstNonFamiliar = firstStatuses.findIndex(
    (status) => !status.includes('Familiarisation') && !status.includes('Coach ready'),
  );
  expect(firstNonFamiliar).toBeGreaterThanOrEqual(1);
  expect(firstStatuses.slice(0, firstNonFamiliar).join('\n')).toContain('Familiarisation: 2');
  expect(firstStatuses.slice(0, firstNonFamiliar).join('\n')).toContain('Familiarisation: 1');
  for (const status of firstStatuses.slice(0, firstNonFamiliar)) {
    expect(status).not.toContain('Focused bars');
  }
  const familiarTempos = samples
    .filter((sample) => sample.status.includes('Familiarisation'))
    .map((sample) => sample.tempo);
  expect(new Set(familiarTempos)).toEqual(new Set(['120 BPM']));
  const familiarMetronome = samples
    .filter((sample) => sample.status.includes('Familiarisation'))
    .map((sample) => sample.metronome);
  expect(new Set(familiarMetronome).size).toBe(1);

  // The tempo decision is applied at the boundary and changes exactly one
  // difficulty dimension: the metronome state around it never changes.
  const reduction = samples.find((sample) => sample.status.includes('reducing tempo'));
  expect(reduction, 'a tempo reduction decision was observed').toBeDefined();
  const reductionAt = reduction!.t;
  const before = samples.filter((sample) => sample.t < reductionAt).at(-1)!;
  const after = samples.filter(
    (sample) => sample.t > reductionAt + 200 && sample.t < reductionAt + 1_500,
  );
  expect(after.length).toBeGreaterThan(0);
  // The decided tempo is applied at the next musical boundary (the filler's
  // own handoff), and no other difficulty dimension changes meanwhile.
  const tempoChange = samples.find(
    (sample) => sample.t > reductionAt && sample.tempo !== '120 BPM',
  );
  expect(tempoChange, 'the decided tempo was applied').toBeDefined();
  expect(tempoChange!.tempo).toBe('110 BPM');
  const metronomeDuringTransition = samples
    .filter((sample) => sample.t > reductionAt - 500 && sample.t < tempoChange!.t)
    .map((sample) => sample.metronome);
  expect(new Set(metronomeDuringTransition).size, 'one difficulty dimension at a time').toBe(1);
  expect(metronomeDuringTransition[0]).toBe(familiarMetronome[0]);

  // The bar-practice scope is applied to the notation focus.
  expect(samples.some((sample) => sample.focus === '0')).toBe(true);

  // The session is still alive: decisions continue after the applied change.
  const laterStatuses = samples
    .filter((sample) => sample.t > reductionAt + 2_000)
    .map((sample) => sample.status)
    .filter((status, index, all) => status.length > 0 && status !== all[index - 1]);
  expect(laterStatuses.length, 'the adaptive session keeps deciding').toBeGreaterThan(0);
});

test('a silent attempt offers input recovery and never changes difficulty', async ({ page }) => {
  test.setTimeout(120_000);
  await page.goto('/');
  await page.locator('#midi-library-trigger').click();
  const libraryDialog = page.getByRole('dialog', { name: 'MIDI library' });
  const chooser = page.waitForEvent('filechooser');
  await libraryDialog.getByRole('button', { name: 'Import MIDI' }).click();
  await (await chooser).setFiles({
    name: 'one-bar.mid',
    mimeType: 'audio/midi',
    buffer: oneBarMidi(),
  });
  await expect(libraryDialog).toHaveCount(0);
  await expect(page.locator('.visual-metronome-label')).toHaveText('120 BPM');

  await page.getByRole('button', { name: 'Open settings' }).click();
  await page.locator('#metronome-popover .metronome-count-in select').evaluate((select) => {
    (select as HTMLSelectElement).value = '0';
    select.dispatchEvent(new Event('change', { bubbles: true }));
  });
  await page.getByRole('button', { name: 'Close settings' }).first().click();

  await page.getByRole('button', { name: 'Coach' }).click();
  await page.locator('.start-button').click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();

  // No input at all: after familiarisation the coach must ask for kit input
  // instead of lowering tempo, adding support, focusing a bar or claiming
  // success.
  await expect(page.locator('.coach-guidance')).toContainText(/kit|input/i, {
    timeout: 60_000,
  });
  await expect(page.locator('.visual-metronome-label')).toHaveText('120 BPM');
  await expect(page.locator('#notation svg')).not.toHaveAttribute('data-adaptive-focus-bar', /.*/);
});

interface CoachSnapshot {
  status: string;
  guidance: string;
  success: string;
  tempo: string;
}

// The three recovery classes below are reached by ordinary live attempts, not
// by the diagnostic preview: a selected bar without required notes, a wrong
// drum only, and a single matched note. Each asserts the rendered action and
// that tempo, click support and the practice window were held.
test('a bar with no required notes offers a playable selection and holds every dimension', async ({ page }) => {
  test.setTimeout(120_000);
  await page.goto('/');
  await importMidi(page, 'gapped.mid', gappedMidi());
  await page.locator('#bar-selection-trigger').click();
  await page.getByRole('checkbox', { name: 'Bar 2', exact: true }).check();
  await page.getByRole('button', { name: 'Close bar selection' }).click();
  const click = await setCountInOff(page);
  await page.getByRole('button', { name: 'Coach' }).click();
  await page.locator('.start-button').click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();

  const handle = await page.waitForFunction(
    () => {
      const status = document.querySelector('.adaptive-status')?.textContent?.trim() ?? '';
      if (!status.includes('No required notes in this selection')) return null;
      return {
        status,
        guidance: document.querySelector('.coach-guidance')?.textContent?.trim() ?? '',
        success: document.querySelector('.coach-guidance-success')?.textContent?.trim() ?? '',
        tempo: document.querySelector('.visual-metronome-label')?.textContent?.trim() ?? '',
      };
    },
    null,
    { timeout: 60_000 },
  );
  const snapshot = (await handle.jsonValue()) as CoachSnapshot;
  expect(snapshot.tempo).toBe('120 BPM');
  expect(snapshot.guidance).toContain('Choose a bar with notes, or edit the selection.');
  expect(snapshot.success).toContain('No progress is recorded until this is resolved.');
  expect(snapshot.success).toContain(clickPhrase(click));
  expect(snapshot.success).not.toContain('Practice window:');
});

test('wrong-instrument hits offer mapping help and hold tempo, support and precision', async ({ page }) => {
  test.setTimeout(120_000);
  await page.goto('/');
  await importMidi(page, 'one-bar.mid', oneBarMidi());
  const click = await setCountInOff(page);
  await page.getByRole('button', { name: 'Coach' }).click();
  await page.locator('.start-button').click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  // A kick at every expected snare onset: real input, but no attributable match.
  await startKeyboardHitter(page, { key: 'k' });

  const handle = await page.waitForFunction(
    () => {
      const status = document.querySelector('.adaptive-status')?.textContent?.trim() ?? '';
      if (!status.includes('Hits received but none matched')) return null;
      return {
        status,
        guidance: document.querySelector('.coach-guidance')?.textContent?.trim() ?? '',
        success: document.querySelector('.coach-guidance-success')?.textContent?.trim() ?? '',
        tempo: document.querySelector('.visual-metronome-label')?.textContent?.trim() ?? '',
      };
    },
    null,
    { timeout: 60_000 },
  );
  const snapshot = (await handle.jsonValue()) as CoachSnapshot;
  expect(snapshot.tempo).toBe('120 BPM');
  expect(snapshot.guidance).toContain('Check the detected instrument and mapping, then retry.');
  expect(snapshot.success).toContain('No progress is recorded until this is resolved.');
  expect(snapshot.success).toContain(clickPhrase(click));
  expect(snapshot.success).not.toContain('Practice window:');
});

test('one matched note asks for a note-count check without a trend', async ({ page }) => {
  test.setTimeout(120_000);
  await page.goto('/');
  await importMidi(page, 'one-bar.mid', oneBarMidi());
  const click = await setCountInOff(page);
  await page.getByRole('button', { name: 'Coach' }).click();
  // Arm the bounded hitter before the transport starts. On a loaded runner,
  // arming it after the Pause control appears can miss every on-beat window
  // of this short, one-bar familiarisation pass.
  await startKeyboardHitter(page, { key: 'j', limit: 1 });
  await page.locator('.start-button').click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();

  // The first completed pass reports the short result; it is still inside
  // familiarisation, so tempo, support and precision must be untouched.
  const handle = await page.waitForFunction(
    () => {
      const guidance = document.querySelector('.coach-guidance')?.textContent?.trim() ?? '';
      if (!guidance.includes('too few matched notes')) return null;
      return {
        status: document.querySelector('.adaptive-status')?.textContent?.trim() ?? '',
        guidance,
        success: document.querySelector('.coach-guidance-success')?.textContent?.trim() ?? '',
        tempo: document.querySelector('.visual-metronome-label')?.textContent?.trim() ?? '',
      };
    },
    null,
    { timeout: 60_000 },
  );
  const snapshot = (await handle.jsonValue()) as CoachSnapshot;
  expect(snapshot.status).toContain('Familiarisation');
  expect(snapshot.tempo).toBe('120 BPM');
  expect(snapshot.guidance).toContain('1 of 4 matched; too few matched notes for a trend.');
  expect(snapshot.guidance).toContain('Check the note count for this bar, then retry.');
  expect(snapshot.success).toContain(clickPhrase(click));
  expect(snapshot.success).not.toContain('No progress');
});

interface GuidanceLayout {
  left: number;
  right: number;
  top: number;
  bottom: number;
  clippedX: boolean;
  clippedY: boolean;
}

test('guidance from a MIDI drum-started run fits a compact viewport and does not block input', async ({ page }) => {
  test.setTimeout(120_000);
  await installMidiDrumInput(page);
  await page.goto('/');
  await page.waitForFunction(
    () =>
      typeof (window as unknown as { __adaptiveMidiInput?: { onmidimessage: unknown } }).__adaptiveMidiInput
        ?.onmidimessage === 'function',
  );
  await importMidi(page, 'one-bar.mid', oneBarMidi());
  await setCountInOff(page);
  await page.setViewportSize({ width: 390, height: 844 });
  await page.getByRole('button', { name: 'Coach' }).click();
  // A drum hit, not the Start button, launches the run.
  await dispatchMidiHit(page);
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible({ timeout: 15_000 });

  const handle = await page.waitForFunction(
    () => {
      const guidance = document.querySelector('.coach-guidance');
      const success = document.querySelector('.coach-guidance-success');
      if (!guidance?.textContent?.trim() || !success?.textContent?.trim()) return null;
      const bounds = (element: Element): GuidanceLayout => {
        const rect = element.getBoundingClientRect();
        return {
          left: rect.left,
          right: rect.right,
          top: rect.top,
          bottom: rect.bottom,
          clippedX: element.scrollWidth > element.clientWidth + 1,
          clippedY: element.scrollHeight > element.clientHeight + 1,
        };
      };
      const notation = document.querySelector('#notation');
      if (!notation) return null;
      const notationBounds = notation.getBoundingClientRect();
      const hit = document.elementFromPoint(
        notationBounds.left + notationBounds.width / 2,
        notationBounds.top + notationBounds.height / 2,
      );
      return {
        guidance: bounds(guidance),
        success: bounds(success),
        viewport: { width: window.innerWidth, height: window.innerHeight },
        horizontalOverflow: document.documentElement.scrollWidth > window.innerWidth,
        notationHit: hit === notation || (hit instanceof Node && notation.contains(hit)),
      };
    },
    null,
    { timeout: 60_000 },
  );
  const layout = (await handle.jsonValue()) as {
    guidance: GuidanceLayout;
    success: GuidanceLayout;
    viewport: { width: number; height: number };
    horizontalOverflow: boolean;
    notationHit: boolean;
  };

  for (const [name, box] of Object.entries({
    guidance: layout.guidance,
    success: layout.success,
  })) {
    expect(box.left, `${name} starts on screen`).toBeGreaterThanOrEqual(-1);
    expect(box.right, `${name} ends on screen`).toBeLessThanOrEqual(layout.viewport.width + 1);
    expect(box.top, `${name} starts in the viewport`).toBeGreaterThanOrEqual(-1);
    expect(box.bottom, `${name} fits the viewport height`).toBeLessThanOrEqual(layout.viewport.height + 1);
    expect(box.clippedX, `${name} is not horizontally clipped`).toBe(false);
    expect(box.clippedY, `${name} is not vertically clipped`).toBe(false);
  }
  expect(layout.horizontalOverflow, 'no horizontal overflow').toBe(false);
  expect(layout.notationHit, 'the notation still wins hit-testing').toBe(true);

  // Input still reaches the running session while the guidance is visible.
  await dispatchMidiHit(page);
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await expect(page.locator('.coach-guidance')).toBeVisible();
  await page.getByRole('button', { name: /Pause/ }).click();
});
