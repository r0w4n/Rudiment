import { writeFileSync } from 'node:fs';

// The kick, hi-hats, crash and ride — and the high/floor toms — now use
// acoustic velocity layers from Virtuosity Drums (see web/public/audio/
// ATTRIBUTION.md and scripts/prepare-virtuosity-samples.py). The source kit
// records only two toms (high and low), so the mid tom (tom2) remains the one
// synthesised sample until a genuine recording is available. This generator
// is therefore retired for every instrument except tom2; delete it here (and
// in ATTRIBUTION.md) when that gap is closed.

const sampleRate = 44_100;
let seed = 0x5eed1234;
const noise = () => {
  seed = (1664525 * seed + 1013904223) >>> 0;
  return seed / 0x80000000 - 1;
};

function wav(name, seconds, sample) {
  const count = Math.round(seconds * sampleRate);
  const bytes = Buffer.alloc(44 + count * 2);
  bytes.write('RIFF', 0);
  bytes.writeUInt32LE(36 + count * 2, 4);
  bytes.write('WAVEfmt ', 8);
  bytes.writeUInt32LE(16, 16);
  bytes.writeUInt16LE(1, 20);
  bytes.writeUInt16LE(1, 22);
  bytes.writeUInt32LE(sampleRate, 24);
  bytes.writeUInt32LE(sampleRate * 2, 28);
  bytes.writeUInt16LE(2, 32);
  bytes.writeUInt16LE(16, 34);
  bytes.write('data', 36);
  bytes.writeUInt32LE(count * 2, 40);
  for (let index = 0; index < count; index++) {
    const value = Math.max(-1, Math.min(1, sample(index / sampleRate)));
    bytes.writeInt16LE(Math.round(value * 32767), 44 + index * 2);
  }
  writeFileSync(new URL(`../web/public/audio/${name}.wav`, import.meta.url), bytes);
}

// Rack toms reuse the kick's pitch-glide model with a faster, higher base
// pitch; a short noise attack stands in for the stick contact on the head.
function tomSample(base, glide, decay, seconds, attackLevel = .18) {
  const attackSeconds = .008;
  return time => {
    const phase = 2 * Math.PI * (base * time + glide * (1 - Math.exp(-time * 45)) / 45);
    const attack = time < attackSeconds ? noise() * (1 - time / attackSeconds) * attackLevel : 0;
    return Math.tanh((Math.sin(phase) * Math.exp(-time * decay) + attack) * 1.25) * .8;
  };
}

wav('tom2', .5, tomSample(147, 90, 7.5));
