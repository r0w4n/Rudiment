import { test, expect } from './fixtures';
import { startIncompleteHitter } from './adaptive-input';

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
