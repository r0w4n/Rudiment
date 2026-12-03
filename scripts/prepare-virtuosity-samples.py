#!/usr/bin/env python3
"""Offline one-off converter: Virtuosity Drums FLAC -> bundled mono WAV layers.

Keeps relative layer dynamics: one scale factor per instrument (loudest layer
-> target peak), never per layer. Trims to onset with pre-roll, removes silent
tail, caps length with a short fade so truncation never clicks.
"""
import os
import subprocess
import sys
import wave
from pathlib import Path

SRC = Path(os.environ.get('VIRTUOSITY_SOURCE_DIR', '/tmp/opencode/vd'))
OUT = Path(__file__).resolve().parent.parent / 'web' / 'public' / 'audio'

# instrument: (source stem per layer, max seconds, target peak, layer numbers)
# The kick is deliberately absent: its bundled sample is the original
# deterministic synthesised thud (scripts/generate-kick-sample.mjs), restored
# after the acoustic Virtuosity kick was rejected in audition (issue 140). Do
# not reintroduce a kick entry here — that would silently overwrite
# web/public/audio/kick.wav with recordings the user rejected.
INSTRUMENTS = {
    'closed-hat': ('hh_closed_vl{v}', 0.35, .8, [1, 2, 3, 4]),
    'open-hat':   ('hh_open_vl{v}',   2.5, .8, [1, 2, 3, 4]),
    'pedal-hat':  ('hh_pedal_vl{v}',  0.35, .8, [1, 2, 3, 3]),
    'tom1':       ('htom_vl{v}',      1.1, .8, [1, 2, 3, 4]),
    'tom3':       ('ltom_vl{v}',      1.7, .8, [1, 2, 3, 4]),
    'crash':      ('crash_vl{v}',     2.5, .85, [1, 2, 3, 3]),
    'ride':       ('ride_vl{v}',      2.5, .85, [1, 2, 3, 3]),
}
LAYERS = [1, 2, 3, 4]
ONSET_RATIO = 0.1
TAIL_RATIO = 0.004  # relative to the file's own peak, about -48 dB
PRE_ROLL_MS = 5
FADE_IN_MS = 1
TRUNCATION_FADE_MS = 60


def read_wav(path):
    w = wave.open(str(path))
    width, rate, frames = w.getsampwidth(), w.getframerate(), w.getnframes()
    assert width == 3 and w.getnchannels() == 2, (path, width, w.getnchannels())
    raw = w.readframes(frames)
    w.close()
    count = len(raw) // 3
    mono = [0.0] * frames
    for i in range(frames):
        lo = i * 6
        # two little-endian 24-bit samples, average to mono
        l = int.from_bytes(raw[lo:lo + 3], 'little', signed=True) / 2 ** 23
        r = int.from_bytes(raw[lo + 3:lo + 6], 'little', signed=True) / 2 ** 23
        mono[i] = (l + r) * 0.5
    return mono, rate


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


def process(name, stem, max_seconds, target_peak, layer_numbers, out_prefix=None):
    out_prefix = out_prefix or name
    labels = ['soft', 'medium', 'hard', 'accent']
    converted = []
    for layer in layer_numbers:
        src = SRC / (stem.format(v=layer) + '.flac')
        tmp = SRC / (stem.format(v=layer) + '.wav')
        subprocess.run(['flac', '-d', '-s', '-f', str(src), '-o', str(tmp)], check=True)
        samples, rate = read_wav(tmp)
        samples = trim(samples, rate)
        if not samples:
            raise SystemExit(f'{src}: trimmed to silence')
        cap = int(max_seconds * rate)
        if len(samples) > cap:
            fade = int(TRUNCATION_FADE_MS / 1000 * rate)
            tail = samples[:cap]
            for i in range(fade):
                tail[-1 - i] *= i / fade
            samples = tail
        fade_in = min(int(FADE_IN_MS / 1000 * rate), len(samples))
        for i in range(fade_in):
            samples[i] *= i / fade_in
        converted.append((samples, rate))
        print(f'{out_prefix} layer {layer}: {len(samples) / rate:.3f}s', file=sys.stderr)
    peak = max(max(abs(s) for s in samples) for samples, _ in converted)
    gain = target_peak / peak
    total = 0
    for layer, (samples, rate) in zip(layer_numbers, converted):
        dest = OUT / f'{out_prefix}-{labels[layer - 1]}.wav'
        w = wave.open(str(dest), 'w')
        w.setnchannels(1)
        w.setsampwidth(2)
        w.setframerate(rate)
        frames = bytearray()
        for value in samples:
            v = max(-1.0, min(1.0, value * gain))
            frames += b'\x00\x00'  # keep alignment readable
            frames[-2:] = int(round(v * 32767)).to_bytes(2, 'little', signed=True)
        w.writeframes(bytes(frames))
        w.close()
        total += dest.stat().st_size
    print(f'{out_prefix}: gain {gain:.3f}, {total / 1024:.0f} KiB', file=sys.stderr)


if __name__ == '__main__':
    names = sys.argv[1:] or list(INSTRUMENTS)
    for name in names:
        stem, cap, peak, layer_numbers = INSTRUMENTS[name]
        process(name, stem, cap, peak, layer_numbers)
