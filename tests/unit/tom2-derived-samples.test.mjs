import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { test } from 'node:test';

// Issue 280: the bundled mid tom is derived offline from the bundled high tom
// (scripts/prepare-derived-tom2.py) so it matches the rest of the kit. These
// checks guard the structural and level properties of the generated layers:
// same-kit delivery format, four zones with preserved velocity dynamics, and
// the shared 0.8 delivery peak — never per-layer normalisation.
const audioDir = new URL('../../web/public/audio/', import.meta.url);

const readMonoWav = async (name) => {
  const bytes = await readFile(new URL(name, audioDir));
  assert.equal(bytes.readUInt32BE(0), 0x5249_4646, `${name}: RIFF header`);
  assert.equal(bytes.readUInt32BE(8), 0x5741_5645, `${name}: WAVE header`);
  // 16-bit mono PCM at 48 kHz, the prepared Virtuosity layer format.
  const fmtOffset = 12;
  assert.equal(bytes.readUInt16LE(fmtOffset + 8), 1, `${name}: PCM format`);
  assert.equal(bytes.readUInt16LE(fmtOffset + 10), 1, `${name}: mono channels`);
  assert.equal(bytes.readUInt32LE(fmtOffset + 12), 48000, `${name}: sample rate`);
  assert.equal(bytes.readUInt16LE(fmtOffset + 22), 16, `${name}: 16-bit samples`);
  const dataOffset = bytes.indexOf('data', fmtOffset, 'latin1');
  const dataSize = bytes.readUInt32LE(dataOffset + 4);
  const samples = [];
  for (let i = dataOffset + 8; i + 1 < dataOffset + 8 + dataSize; i += 2) {
    samples.push(bytes.readInt16LE(i) / 32768);
  }
  return { samples, bytes };
};

const peakOf = (samples) => Math.max(...samples.map(Math.abs));

test('tom2 layers are four distinct 48 kHz mono 16-bit derived zones', async () => {
  const layers = ['soft', 'medium', 'hard', 'accent'];
  const files = await Promise.all(layers.map((layer) => readMonoWav(`tom2-${layer}.wav`)));
  const digests = new Set(files.map(({ bytes }) => bytes.toString('base64')));
  assert.equal(digests.size, layers.length, 'the four zones must be distinct recordings');
  for (const layer of layers) {
    const tom1 = await readFile(new URL(`tom1-${layer}.wav`, audioDir));
    const tom2 = await readFile(new URL(`tom2-${layer}.wav`, audioDir));
    assert.notEqual(tom2.toString('base64'), tom1.toString('base64'),
      `tom2-${layer}.wav must be pitch-shifted, not a copy of tom1-${layer}.wav`);
  }
  for (const { samples } of files) {
    // Varispeed by 4 semitones stretches the capped 1.1 s high tom to ~1.39 s;
    // the cap protects against future source changes without truncation clicks.
    const seconds = samples.length / 48000;
    assert.ok(seconds > 1.2 && seconds <= 1.5, `derived duration ${seconds.toFixed(3)} s in range`);
    // Delivery level matches tom1/tom3: loudest layer peaks at 0.8, nothing clips.
    const peak = peakOf(samples);
    assert.ok(peak <= 0.81, `no clipping (peak ${peak.toFixed(4)})`);
  }
});

test('tom2 velocity dynamics are inherited from the high tom, not normalised per layer', async () => {
  const layers = ['soft', 'medium', 'hard', 'accent'];
  const tom2 = await Promise.all(layers.map((layer) => readMonoWav(`tom2-${layer}.wav`)));
  const tom1 = await Promise.all(layers.map((layer) => readMonoWav(`tom1-${layer}.wav`)));
  const tom3 = await Promise.all(layers.map((layer) => readMonoWav(`tom3-${layer}.wav`)));
  // A harder strike stays louder, and the accent layer is the loudest.
  const peaks = tom2.map(({ samples }) => peakOf(samples));
  assert.ok(peaks[3] > peaks[2] && peaks[2] >= peaks[1] && peaks[1] > peaks[0],
    `monotonic velocity ordering: ${peaks.map((p) => p.toFixed(3)).join(', ')}`);
  // Same-kit delivery: derived accent matches the tom1/tom3 delivery peak.
  const deliveryPeak = peakOf(tom1[3].samples);
  assert.ok(Math.abs(peakOf(tom2[3].samples) - deliveryPeak) < 0.01, 'tom2 accent peaks at the tom1 delivery level');
  assert.ok(Math.abs(peakOf(tom3[3].samples) - deliveryPeak) < 0.01, 'tom3 accent peaks at the tom1 delivery level');
  // Per-instrument dynamics preserved: soft-to-accent spread ~14 dB, matching tom1.
  const spread = (layers2) =>
    20 * Math.log10(peakOf(layers2[3].samples) / peakOf(layers2[0].samples));
  const tom2Spread = spread(tom2);
  const tom1Spread = spread(tom1);
  assert.ok(Math.abs(tom2Spread - tom1Spread) < 0.5,
    `tom2 soft-to-accent spread ${tom2Spread.toFixed(2)} dB matches tom1 ${tom1Spread.toFixed(2)} dB`);
  assert.ok(tom2Spread > 12, `wide preserved dynamics, not flattened (${tom2Spread.toFixed(2)} dB)`);
});
