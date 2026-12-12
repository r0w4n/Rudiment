#!/usr/bin/env python3
"""Offline one-off converter: derived mid-tom layers from the bundled high tom.

Virtuosity Drums records only two toms, and the Gogodze Phu Vol II middle tom
trial (issue 139) was rejected for its physically dampened, choked character.
This script derives a coherent same-kit middle tom instead: the four bundled
Virtuosity high-tom layers (`tom1-*.wav`, CC0) are pitch-shifted down
SEMITONES semitones offline so the fundamental lands between the high tom
(~181 Hz) and floor tom (~113 Hz), then rescaled with one per-instrument gain
so the loudest layer matches the tom1/tom3 delivery peak (0.8). Relative
layer dynamics, transient, and mid-mic room character are inherited from the
source recordings; varispeed preserves the waveform shape exactly and
lengthens the decay by the same factor, so the derived tom decays like a
neighbouring Virtuosity tom instead of a short choked hit.

Varispeed is implemented as rate-ratio resampling (reading the input at
n / 2^(semitones/12) with Catmull-Rom interpolation, output at the source's
48 kHz): slowing down cannot alias, and interpolation quality is that of an
upsampler, which is well-conditioned. No EQ, reverb or per-layer
normalisation is applied.
"""
import math
import wave
from pathlib import Path

OUT = Path(__file__).resolve().parent.parent / 'web' / 'public' / 'audio'
SRC = OUT  # derive from the bundled (CC0) high-tom layers: fully offline
SEMITONES = 4
TARGET_PEAK = .8
MAX_SECONDS = 1.5
ONSET_RATIO = 0.1
TAIL_RATIO = 0.004  # relative to the file's own peak, about -48 dB
PRE_ROLL_MS = 5
FADE_IN_MS = 1
TRUNCATION_FADE_MS = 60

# app zone order: soft, medium, hard, accent
LAYERS = ['soft', 'medium', 'hard', 'accent']


def read_wav(path):
    w = wave.open(str(path))
    rate, frames = w.getframerate(), w.getnframes()
    raw = w.readframes(frames)
    w.close()
    return [int.from_bytes(raw[i:i + 2], 'little', signed=True) / 2 ** 15
            for i in range(0, len(raw), 2)], rate


def trim(samples, rate):
    peak = max(abs(s) for s in samples)
    onset_threshold = peak * ONSET_RATIO
    tail_threshold = peak * TAIL_RATIO
    start = 0
    while start < len(samples) and abs(samples[start]) < onset_threshold:
        start += 1
    start = max(0, start - int(PRE_ROLL_MS / 1000 * rate))
    end = len(samples)
    while end > start and abs(samples[end - 1]) < tail_threshold:
        end -= 1
    return samples[start:end]


def varispeed_down(samples, semitones):
    """Read the input at n/rate_ratio (Catmull-Rom), output at the same rate."""
    ratio = 2 ** (semitones / 12)
    count = int(math.ceil(len(samples) * ratio)) + 4
    out = [0.0] * count
    last = len(samples) - 3
    for n in range(count):
        p = n / ratio
        i = int(p)
        if i < 1 or i > last:
            continue
        t = p - i
        pm1, p0, p1, p2 = samples[i - 1], samples[i], samples[i + 1], samples[i + 2]
        c1 = .5 * (p1 - pm1)
        c2 = pm1 - 2.5 * p0 + 2 * p1 - .5 * p2
        c3 = -.5 * pm1 + 1.5 * p0 - 1.5 * p1 + .5 * p2
        # standard Catmull-Rom cubic: c3 t^3 + c2 t^2 + c1 t + p0
        out[n] = ((c3 * t + c2) * t + c1) * t + p0
    return out


def main():
    converted = []
    for layer in LAYERS:
        samples, rate = read_wav(SRC / f'tom1-{layer}.wav')
        samples = trim(samples, rate)
        if not samples:
            raise SystemExit(f'tom1-{layer}.wav: trimmed to silence')
        samples = varispeed_down(samples, SEMITONES)
        cap = int(MAX_SECONDS * rate)
        if len(samples) > cap:
            fade = int(TRUNCATION_FADE_MS / 1000 * rate)
            tail = samples[:cap]
            for i in range(fade):
                tail[-1 - i] *= i / fade
            samples = tail
        fade_in = min(int(FADE_IN_MS / 1000 * rate), len(samples))
        for i in range(fade_in):
            samples[i] *= i / fade_in
        converted.append(samples)
        print(f'tom2 zone from tom1-{layer}: {len(samples) / rate:.3f}s')
    peak = max(max(abs(s) for s in samples) for samples in converted)
    gain = TARGET_PEAK / peak
    total = 0
    for layer, samples in zip(LAYERS, converted):
        dest = OUT / f'tom2-{layer}.wav'
        w = wave.open(str(dest), 'w')
        w.setnchannels(1)
        w.setsampwidth(2)
        w.setframerate(48000)
        frames = bytearray()
        for value in samples:
            v = max(-1.0, min(1.0, value * gain))
            frames += int(round(v * 32767)).to_bytes(2, 'little', signed=True)
        w.writeframes(bytes(frames))
        w.close()
        total += dest.stat().st_size
    print(f'tom2: gain {gain:.3f}, {total / 1024:.0f} KiB')


if __name__ == '__main__':
    main()
