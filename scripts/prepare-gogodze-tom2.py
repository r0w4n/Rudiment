#!/usr/bin/env python3
"""Offline one-off converter: Gogodze Phu Vol II middle tom -> bundled tom2 layers.

Replaces the synthesised tom2.wav with the Karoryfer Samples Gogodze Phu
Vol II acoustic middle rack tom (`tm`) overhead-mic recordings. The source
ships five velocity layers (`tm_vl1..vl5`, each with four round-robin takes);
the four app zones use source layers 1, 2, 3 and 5 — layer 4 is skipped
because it sits only ~2 dB above layer 3, the smallest level step in the set,
so 1/2/3/5 preserves the most even dynamics spread. Round-robin take 1 is
used for every layer to keep one consistent performance.

Keeps relative layer dynamics: one scale factor for the instrument (loudest
selected layer -> target peak), never per layer. Trims to onset with
pre-roll, removes the below -48 dB tail, caps length with a short fade so
truncation never clicks. The source is already mono 16-bit 44.1 kHz PCM, so
no downmix or resampling is applied.
"""
import os
import wave
from pathlib import Path

SRC = Path(os.environ.get('GOGODZE_SOURCE_DIR',
                          '/tmp/opencode/gogodze/Gogodze_Phu_vol_II/Samples/oh_mic'))
OUT = Path(__file__).resolve().parent.parent / 'web' / 'public' / 'audio'

STEM = 'tm_vl{v}_rr1.wav'
# app zone order: soft, medium, hard, accent
LAYERS = [1, 2, 3, 5]
TARGET_PEAK = .8
MAX_SECONDS = 1.0
ONSET_RATIO = 0.1
TAIL_RATIO = 0.004  # relative to the file's own peak, about -48 dB
PRE_ROLL_MS = 5
FADE_IN_MS = 1
TRUNCATION_FADE_MS = 60


def read_wav(path):
    w = wave.open(str(path))
    width, rate, frames = w.getsampwidth(), w.getframerate(), w.getnframes()
    assert width == 2 and w.getnchannels() == 1, (path, width, w.getnchannels())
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


def main():
    labels = ['soft', 'medium', 'hard', 'accent']
    converted = []
    for layer in LAYERS:
        src = SRC / STEM.format(v=layer)
        samples, rate = read_wav(src)
        samples = trim(samples, rate)
        if not samples:
            raise SystemExit(f'{src}: trimmed to silence')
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
        converted.append((samples, rate))
        print(f'tom2 zone layer {layer}: {len(samples) / rate:.3f}s')
    peak = max(max(abs(s) for s in samples) for samples, _ in converted)
    gain = TARGET_PEAK / peak
    total = 0
    for layer, (samples, rate) in zip(LAYERS, converted):
        dest = OUT / f'tom2-{labels[LAYERS.index(layer)]}.wav'
        w = wave.open(str(dest), 'w')
        w.setnchannels(1)
        w.setsampwidth(2)
        w.setframerate(rate)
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
