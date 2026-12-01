import type { Page } from '@playwright/test';
import { test, expect } from './fixtures';

type Rudiment = {
  renderScore(exercise: unknown): void;
  ensureAudio(): unknown;
  playDrum(instrument: string, articulation: string, velocity: number): boolean;
  audioDiagnostics(): Record<string, unknown>;
};

type Hit = {
  beat: number;
  notation_beat: number;
  notation_duration_beats: number;
  instrument: string;
  articulation?: string;
  note: number;
  hand: string;
};

// Render one hit per beat so each instrument occupies its own score-note
// group, then return {key: notehead bbox y} for the requested beats. When
// keyByNote is set, keys include the MIDI note so GM variants of one
// instrument can be compared.
const measureYs = async (
  page: Page,
  hits: Hit[],
  keyByNote = false,
): Promise<Record<string, number>> =>
  page.evaluate(({ hits, keyByNote }: { hits: Hit[]; keyByNote: boolean }) => {
    const rudiment = (window as unknown as { rudiment: Rudiment }).rudiment;
    rudiment.renderScore({ title: 'Full kit', meter_numerator: 16, meter_denominator: 4, hits });
    const svg = document.querySelector('#notation svg')!;
    const result: Record<string, number> = {};
    for (const group of svg.querySelectorAll<SVGGElement>('.score-note')) {
      // The VexFlow notehead text y attribute is the engraved staff
      // position in user units (larger = lower), independent of the glyph
      // drawn there, so cross and oval noteheads compare exactly.
      const heads = group.querySelectorAll('.vf-notehead > text');
      const head = heads[heads.length - 1];
      const key = keyByNote
        ? `${group.dataset.instruments}-${group.dataset.midiNotes}`
        : group.dataset.instruments!;
      result[key] = Number(head?.getAttribute('y') ?? Number.NaN);
    }
    return result;
  }, { hits, keyByNote });

const kitHits = (): Hit[] => [
  { beat: 0, notation_beat: 0, notation_duration_beats: 0.5, instrument: 'kick', note: 36, hand: 'R' },
  { beat: 1, notation_beat: 1, notation_duration_beats: 0.5, instrument: 'snare', note: 38, hand: 'R' },
  { beat: 2, notation_beat: 2, notation_duration_beats: 0.5, instrument: 'closed_hat', articulation: 'closed', note: 42, hand: 'R' },
  { beat: 3, notation_beat: 3, notation_duration_beats: 0.5, instrument: 'open_hat', articulation: 'open', note: 46, hand: 'R' },
  { beat: 4, notation_beat: 4, notation_duration_beats: 0.5, instrument: 'tom1', note: 50, hand: 'R' },
  { beat: 5, notation_beat: 5, notation_duration_beats: 0.5, instrument: 'tom2', note: 47, hand: 'R' },
  { beat: 6, notation_beat: 6, notation_duration_beats: 0.5, instrument: 'tom3', note: 43, hand: 'R' },
  { beat: 7, notation_beat: 7, notation_duration_beats: 0.5, instrument: 'crash', note: 49, hand: 'R' },
  { beat: 8, notation_beat: 8, notation_duration_beats: 0.5, instrument: 'ride', note: 51, hand: 'R' },
  { beat: 9, notation_beat: 9, notation_duration_beats: 0.5, instrument: 'unknown', note: 82, hand: 'R' },
];

const noteheadYs = async (page: Page): Promise<Record<string, number>> => measureYs(page, kitHits());

test('every supported kit instrument engraves at its own percussion staff position', async ({ page }) => {
  await page.goto('/');
  const ys = await noteheadYs(page);
  // Lower staff positions render at larger y coordinates.
  expect(ys.kick).toBeGreaterThan(ys.snare);
  // Standard percussion ladder (PAS drum-kit layout): bass f/4, floor tom
  // a/4, snare c/5, mid tom d/5, high tom e/5, then cymbals above. Every
  // non-snare instrument must sit at its own position, never on the snare
  // slot.
  expect(ys.tom1).toBeLessThan(ys.snare);
  expect(ys.tom2).toBeGreaterThan(ys.tom1);
  expect(ys.tom2).not.toBeCloseTo(ys.snare, 1);
  expect(ys.tom3).toBeGreaterThan(ys.tom2);
  expect(ys.tom3).not.toBeCloseTo(ys.snare, 1);
  expect(ys.kick).not.toBeCloseTo(ys.snare, 1);
  // Cymbals sit above the drums with distinct positions; the ride ladder
  // runs ride f/5/x, hi-hat g/5/x, crash a/5/x.
  expect(ys.closed_hat).toBeLessThan(ys.snare);
  expect(ys.open_hat).toBeCloseTo(ys.closed_hat, 1);
  expect(ys.ride).toBeLessThan(ys.tom1);
  expect(ys.ride).not.toBeCloseTo(ys.snare, 1);
  expect(ys.crash).not.toBeCloseTo(ys.ride, 1);
  expect(ys.crash).not.toBeCloseTo(ys.snare, 1);
  expect(ys.crash).toBeLessThan(ys.snare);
  // Instrument identity is preserved end-to-end; nothing is rewritten to snare.
  const identities = await page.evaluate(() =>
    Array.from(document.querySelectorAll('#notation svg .score-note')).map(
      (group) => (group as SVGGElement).dataset.instruments,
    ),
  );
  expect(identities).toEqual(
    expect.arrayContaining(['kick', 'snare', 'closed_hat', 'open_hat', 'tom1', 'tom2', 'tom3', 'crash', 'ride']),
  );
  // Open hi-hat keeps its articulation marking.
  await expect(page.locator('.score-note[data-instruments="open_hat"] .open-hat-articulation')).toHaveCount(1);
});

test('every GM variant of one instrument engraves at that instrument’s single position', async ({ page }) => {
  await page.goto('/');
  // Each tom and the ride are reachable through several GM notes depending
  // on the module or mapping; all variants must share one staff position.
  const hits: Hit[] = [
    { beat: 0, notation_beat: 0, notation_duration_beats: 0.5, instrument: 'snare', note: 38, hand: 'R' },
    { beat: 1, notation_beat: 1, notation_duration_beats: 0.5, instrument: 'tom1', note: 48, hand: 'R' },
    { beat: 2, notation_beat: 2, notation_duration_beats: 0.5, instrument: 'tom1', note: 50, hand: 'R' },
    { beat: 3, notation_beat: 3, notation_duration_beats: 0.5, instrument: 'tom2', note: 45, hand: 'R' },
    { beat: 4, notation_beat: 4, notation_duration_beats: 0.5, instrument: 'tom2', note: 47, hand: 'R' },
    { beat: 5, notation_beat: 5, notation_duration_beats: 0.5, instrument: 'tom3', note: 41, hand: 'R' },
    { beat: 6, notation_beat: 6, notation_duration_beats: 0.5, instrument: 'tom3', note: 43, hand: 'R' },
    { beat: 7, notation_beat: 7, notation_duration_beats: 0.5, instrument: 'ride', note: 51, hand: 'R' },
    { beat: 8, notation_beat: 8, notation_duration_beats: 0.5, instrument: 'ride', note: 59, hand: 'R' },
  ];
  const ys = await measureYs(page, hits, true);
  for (const [instrument, low, high] of [
    ['tom1', 48, 50],
    ['tom2', 45, 47],
    ['tom3', 41, 43],
    ['ride', 51, 59],
  ] as Array<[string, number, number]>) {
    expect(ys[`${instrument}-${low}`], `${instrument}`).toBe(ys[`${instrument}-${high}`]);
  }
  // And none of them may land on the snare slot.
  expect(ys['tom1-50']).not.toBeCloseTo(ys['snare-38'], 1);
  expect(ys['tom2-47']).not.toBeCloseTo(ys['snare-38'], 1);
  expect(ys['tom3-43']).not.toBeCloseTo(ys['snare-38'], 1);
  expect(ys['ride-51']).not.toBeCloseTo(ys['snare-38'], 1);
});

test('unmapped MIDI notes keep an unknown identity instead of rendering as snare', async ({ page }) => {
  await page.goto('/');
  await noteheadYs(page);
  const unknown = page.locator('.score-note[data-midi-notes="82"]');
  await expect(unknown).toHaveAttribute('data-instruments', 'unknown');
  await expect(unknown).toHaveCount(1);
  // The unmapped note must use the cross ("other") notehead glyph, not the
  // plain snare notehead glyph: compare the engraved glyph characters.
  const glyphDiffers = await page.evaluate(() => {
    const glyph = (selector: string) =>
      document.querySelector(`#notation svg .score-note${selector} .vf-notehead > text`)?.textContent ?? '';
    const snare = glyph('[data-midi-notes="38"]');
    const unknown = glyph('[data-midi-notes="82"]');
    return snare !== '' && unknown !== '' && snare !== unknown;
  });
  expect(glyphDiffers).toBe(true);
});

test('kit audio plays a distinct sample for every supported instrument, never snare', async ({ page }) => {
  await page.goto('/');
  await page.evaluate(() => (window as unknown as { rudiment: Rudiment }).rudiment.ensureAudio());
  await expect
    .poll(() => page.evaluate(() => (window as unknown as { rudiment: Rudiment }).rudiment.audioDiagnostics().drumSampleCount))
    .toBe(9);
  await expect
    .poll(() => page.evaluate(() => (window as unknown as { rudiment: Rudiment }).rudiment.audioDiagnostics().drumLayerCount))
    .toBe(33);
  expect(await page.evaluate(() => (window as unknown as { rudiment: Rudiment }).rudiment.playDrum('kick', 'center', 110))).toBe(true);
  expect(await page.evaluate(() => (window as unknown as { rudiment: Rudiment }).rudiment.playDrum('snare', 'center', 110))).toBe(true);
  expect(await page.evaluate(() => (window as unknown as { rudiment: Rudiment }).rudiment.playDrum('closed_hat', 'closed', 100))).toBe(true);
  expect(await page.evaluate(() => (window as unknown as { rudiment: Rudiment }).rudiment.playDrum('open_hat', 'open', 100))).toBe(true);
  expect(await page.evaluate(() => (window as unknown as { rudiment: Rudiment }).rudiment.playDrum('pedal_hat', 'pedal', 100))).toBe(true);
  // Toms, crash and ride must trigger their own acoustic recordings — never a
  // snare voice and never silence standing in for a mapped instrument.
  const snareStartsBefore = (await page.evaluate(() => (window as unknown as { rudiment: Rudiment }).rudiment.audioDiagnostics().snareStarts)) as number;
  for (const instrument of ['tom1', 'tom2', 'tom3', 'crash', 'ride']) {
    expect(
      await page.evaluate((name) => (window as unknown as { rudiment: Rudiment }).rudiment.playDrum(name, 'unspecified', 100), instrument),
    ).toBe(true);
  }
  await expect
    .poll(() => page.evaluate(() => (window as unknown as { rudiment: Rudiment }).rudiment.audioDiagnostics().drumStarts))
    .toEqual({
      kick: 1,
      closed_hat: 1,
      pedal_hat: 1,
      open_hat: 1,
      tom1: 1,
      tom2: 1,
      tom3: 1,
      crash: 1,
      ride: 1,
    });
  expect((await page.evaluate(() => (window as unknown as { rudiment: Rudiment }).rudiment.audioDiagnostics().snareStarts)) as number).toBe(snareStartsBefore);
  // No supported kit instrument is left without a sample.
  expect(await page.evaluate(() => (window as unknown as { rudiment: Rudiment }).rudiment.audioDiagnostics().missingDrumSamples)).toEqual([]);
});

test('kick velocity layers interpolate timbre and gain across the acoustic recordings', async ({ page }) => {
  await page.goto('/');
  await page.evaluate(() => (window as unknown as { rudiment: Rudiment }).rudiment.ensureAudio());
  await expect
    .poll(() => page.evaluate(() => (window as unknown as { rudiment: Rudiment }).rudiment.audioDiagnostics().drumLayerCount))
    .toBe(33);
  // Gain values are assigned before connect(), and Tone's standardized
  // wrapper can reach the native connect twice per voice, so capture the
  // delivered gain at connect and record one entry per voice at start().
  await page.evaluate(() => {
    const connectPrototype = AudioBufferSourceNode.prototype as any;
    const originalConnect = connectPrototype.connect;
    const ids = new Map();
    (window as any).__drumVoices = [];
    connectPrototype.connect = function (destination: any, ...args: unknown[]) {
      if (this.buffer) {
        this.__voiceGain = destination?.gain?.value;
        if (!ids.has(this.buffer)) ids.set(this.buffer, ids.size);
        this.__voiceId = ids.get(this.buffer);
      }
      return originalConnect.apply(this, [destination, ...args]);
    };
    const startPrototype = AudioBufferSourceNode.prototype as any;
    const originalStart = startPrototype.start;
    startPrototype.start = function (...args: unknown[]) {
      if (this.buffer && typeof this.__voiceGain === 'number') {
        (window as any).__drumVoices.push({ id: this.__voiceId, gain: this.__voiceGain });
      }
      return originalStart.apply(this, args as [number?]);
    };
  });
  const play = (velocity: number) =>
    page.evaluate((v) => (window as unknown as { rudiment: Rudiment }).rudiment.playDrum('kick', 'center', v), velocity);
  const voices = async () => page.evaluate(() => (window as any).__drumVoices as Array<{ id: number; gain: number }>);
  await play(1);
  const soft = (await voices()).slice(-1);
  expect(soft).toHaveLength(1);
  // A mid velocity blends two adjacent recordings; a hard strike is a single
  // louder layer. Every layer of the kick is a distinct decoded recording.
  await play(64);
  const mid = (await voices()).slice(-2);
  expect(mid).toHaveLength(2);
  expect(mid[0].id).not.toBe(mid[1].id);
  await play(127);
  const hard = (await voices()).slice(-1);
  expect(hard).toHaveLength(1);
  // Velocity must scale delivered loudness across the full MIDI range.
  const totalGain = (voices: Array<{ id: number; gain: number }>) => voices.reduce((sum, voice) => sum + voice.gain, 0);
  expect(totalGain(hard)).toBeGreaterThan(totalGain(soft));
  expect(totalGain(mid)).toBeGreaterThan(totalGain(soft));
  expect(totalGain(hard)).toBeGreaterThan(totalGain(mid));
});

const vlq = (n: number): number[] => { const out = [n & 127]; while ((n >>= 7)) out.unshift((n & 127) | 128); return out; };
const meta = (type: number, s: string): number[] => {
  const bytes = Array.from(Buffer.from(s));
  return [0xff, type, ...vlq(bytes.length), ...bytes];
};

// Format-0 channel-10 GM drum MIDI: one hit per beat covering every kit
// instrument, imported through the real UI path rather than renderScore.
const kitMidi = (): Buffer => {
  const notes: Array<[number, string]> = [
    [36, 'kick'], [38, 'snare'], [42, 'closed hat'], [46, 'open hat'], [50, 'tom 1'],
    [47, 'tom 2'], [43, 'tom 3'], [49, 'crash'], [51, 'ride'],
  ];
  const track: number[] = [
    ...vlq(0), ...meta(0x03, 'Kit Exercise'), ...vlq(0), 0xff, 0x51, 0x03, 0x0f, 0x42, 0x40,
    ...vlq(0), 0xff, 0x58, 0x04, 0x04, 0x02, 0x18, 0x08,
  ];
  for (let i = 0; i < notes.length; i++) {
    track.push(...vlq(i === 0 ? 0 : 240), ...meta(0x05, 'R'), ...vlq(0), 0x99, notes[i][0], 100);
    track.push(...vlq(120), 0x89, notes[i][0], 0);
  }
  track.push(...vlq(0), 0xff, 0x2f, 0x00);
  const head = Buffer.from([0x4d, 0x54, 0x68, 0x64, 0, 0, 0, 6, 0, 0, 0, 1, 0x01, 0xe0]);
  const th = Buffer.from([
    0x4d, 0x54, 0x72, 0x6b,
    (track.length >>> 24) & 255, (track.length >>> 16) & 255, (track.length >>> 8) & 255, track.length & 255,
  ]);
  return Buffer.concat([head, th, Buffer.from(track)]);
};

test('imported kit MIDI engraves each instrument off the snare line', async ({ page }) => {
  await page.goto('/');
  await expect(page.locator('.score-note')).toHaveCount(32);
  const chooserPromise = page.waitForEvent('filechooser');
  await page.getByRole('button', { name: /MIDI library/ }).click();
  await page.getByRole('dialog', { name: 'MIDI library' }).getByRole('button', { name: 'Import MIDI' }).click();
  await (await chooserPromise).setFiles({
    name: 'kit-exercise.mid',
    mimeType: 'audio/midi',
    buffer: kitMidi(),
  });
  // Importing replaces the score asynchronously, so wait for the first
  // imported hit to render before reading the engraved groups.
  await expect(page.locator('.score-note[data-midi-notes="36"]')).toHaveCount(1);
  const groups = await page.evaluate(() =>
    Array.from(document.querySelectorAll('#notation svg .score-note')).map((group) => ({
      row: Number((group as HTMLElement).dataset.systemRow ?? 0),
      instruments: (group as HTMLElement).dataset.instruments ?? '',
      midi: (group as HTMLElement).dataset.midiNotes ?? '',
      heads: Array.from(group.querySelectorAll('.vf-notehead > text')).map((head) =>
        Number(head.getAttribute('y') ?? Number.NaN),
      ),
    })),
  );
  const y = (group: (typeof groups)[number]) => group.heads[group.heads.length - 1];
  const instruments = groups.map((group) => group.instruments);
  expect(instruments).toEqual([
    'kick', 'snare', 'closed_hat', 'open_hat', 'tom1', 'tom2',
    'tom3', 'crash', 'ride',
  ]);
  // Within a system row the engraved notehead positions descend exactly with
  // the standard percussion ladder, so no non-snare drum shares the snare's
  // staff slot.
  const row = (index: number) => groups.filter((group) => group.row === index);
  const [kick, snare, closedHat, openHat, tom1, tom2] = row(0);
  expect(kick.midi).toBe('36');
  expect(y(kick)).toBeGreaterThan(y(snare));
  expect(y(snare)).toBeGreaterThan(y(closedHat));
  expect(y(openHat)).toBe(y(closedHat));
  expect(y(tom1)).toBeGreaterThan(y(closedHat));
  expect(y(tom2)).toBeGreaterThan(y(tom1));
  const [tom3, crash, ride] = row(1);
  expect(y(crash)).toBeLessThan(y(ride));
  expect(y(ride)).toBeLessThan(y(tom3));
});
