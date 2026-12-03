// Regenerates web/public/audio/kick.wav byte-for-byte from the original
// deterministic synthesised kick recipe (commit f6fda9cf856efb0f61222b88ecb7
// da3feefa1fec; restored by issue 140 after the acoustic Virtuosity Drums kick
// from PR #112 was rejected in audition). Run with: node
// scripts/generate-kick-sample.mjs. The output is deterministic: the noise
// LCG starts from a fixed seed and kick is the only sample generated here, so
// every run reproduces the identical file — never replace it with a recording
// or a different synthesis recipe without a fresh audition.
import { writeFileSync } from 'node:fs';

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

// Short, deep thud: 0.48 s, 43 Hz base with a downward pitch glide, a 12 ms
// noise attack and an exponential decay envelope.
wav('kick', .48, time => {
  const envelope = Math.exp(-time * 9.5);
  const phase = 2 * Math.PI * (43 * time + 38 * (1 - Math.exp(-time * 25)) / 25);
  const attack = time < .012 ? noise() * (1 - time / .012) * .2 : 0;
  return Math.tanh((Math.sin(phase) * envelope + attack) * 1.35) * .82;
});
