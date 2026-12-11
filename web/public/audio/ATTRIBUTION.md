# Rudiment acoustic snare samples

These four velocity layers are unmodified acoustic snare recordings from Keyboardia's `acoustic-snare` instrument:

| Rudiment file | Upstream file |
| --- | --- |
| `snare-soft.m4a` | `source-0004.m4a` |
| `snare-medium.m4a` | `source-0012.m4a` |
| `snare-hard.m4a` | `source-0024.m4a` |
| `snare-accent.m4a` | `source-0034.m4a` |

The matching `.wav` files are mono, 44.1 kHz PCM conversions of those same
CC0 recordings, included for browsers whose embedded Web Audio implementation
does not reliably decode AAC/M4A.

Source: Virtuosity Drums by Versilian Studios and Karoryfer Samples (mid mic), repackaged by Keyboardia.

Licence: **CC0 1.0 Universal (Public Domain)**.

- Upstream licence manifest: https://github.com/adewale/keyboardia/blob/main/app/public/instruments/LICENSE.md
- Upstream instrument directory: https://github.com/adewale/keyboardia/tree/main/app/public/instruments/acoustic-snare
- CC0 legal code: https://creativecommons.org/publicdomain/zero/1.0/legalcode

## Acoustic kit samples (kick, hi-hats, toms, crash, ride)

The closed/open/pedal hi-hats, high tom, mid tom, floor tom, crash and
ride use velocity layers; every instrument draws from the **same**
Virtuosity Drums recordings as the snare above — the `mid`
microphone perspective throughout, so the kit shares one consistent room
sound. Each layer is an unmodified recording except for the offline
preparation listed below (the mid tom is additionally offline-derived from
the high tom; see its section below); relative dynamics between an
instrument's layers are preserved (a harder strike is a louder, brighter
recording).

Bundled files map to upstream `Samples/mid/…` FLAC recordings:

| Rudiment files | Upstream recordings |
| --- | --- |
| `closed-hat-{soft,medium,hard,accent}.wav` | `mid/hh/mid_hh_closed_vl{1,2,3,4}_rr2.flac` |
| `open-hat-{soft,medium,hard,accent}.wav` | `mid/hh/mid_hh_open_vl{1,2,3,4}_rr2.flac` |
| `pedal-hat-{soft,medium,hard}.wav` | `mid/hh/mid_hh_pedal_vl{1,2,3}_rr2.flac` (three zones; the app's top zone repeats `vl3`) |
| `tom1-{soft,medium,hard,accent}.wav` | `mid/htom/mid_htom_center_vl{1,2,3,4}.flac` |
| `tom2-{soft,medium,hard,accent}.wav` | derived offline from `tom1-{soft,medium,hard,accent}.wav` (see below) |
| `tom3-{soft,medium,hard,accent}.wav` | `mid/ltom/mid_ltom_center_vl{1,2,3,4}.flac` |
| `crash-{soft,medium,hard}.wav` | `mid/crash/mid_crash_crash_vl{1,2,3}_rr2.flac` (three zones; top zone repeats `vl3`) |
| `ride-{soft,medium,hard}.wav` | `mid/ride/mid_ride_ride_vl{1,2,3}_rr2.flac` (three zones; top zone repeats `vl3`) |

Ride and crash use round-robin take 2.
Offline preparation (in `scripts/prepare-virtuosity-samples.py`) decoded each
FLAC, downmixed stereo to mono, trimmed to the onset with 5 ms of pre-roll and
a 1 ms fade-in, removed the below‑−48 dB tail, capped length with a 60 ms
fade-out (hi-hats 0.35 s, open hat and cymbals 2.5 s, high tom
1.1 s, floor tom 1.7 s), and applied **one scale factor per instrument** so
its loudest layer peaks near 0.8–0.85 — never per-layer normalisation, so
layer dynamics survive. Files are 16-bit mono PCM at the source's 48 kHz.
The bundled layers total about 4.2 MB (~8.5 MB decoded in memory).

Known limitations:

- Crash, ride and pedal hi-hat have three source velocity zones, not four;
  the top zone plays the hardest recording for the top two app zones.
- The ride source recordings are quiet and were amplified ~15× during the
  per-instrument scaling; some layering noise is audible at soft velocities.

Source: Virtuosity Drums by Versilian Studios and Karoryfer Samples (mid mic),
mirrored on GitHub as `sfzinstruments/virtuosity_drums`. Licence: **CC0 1.0
Universal (Public Domain)**.

- Upstream repository: https://github.com/sfzinstruments/virtuosity_drums
- Upstream licence: https://github.com/sfzinstruments/virtuosity_drums/blob/master/LICENSE
- CC0 legal code: https://creativecommons.org/publicdomain/zero/1.0/legalcode

## Kick: original synthesised thud (restored)

The kick is Rudiment's original deterministic synthesised sample — a short,
deep thud (0.48 s, 43 Hz base frequency with a downward pitch glide, a 12 ms
noise attack and an exponential decay). The acoustic Virtuosity Drums kick
layers introduced by PR #112 were rejected in audition (too resonant, lacking
the original's punch), so `kick.wav` was restored **byte-for-byte** from Git
history in issue 140:

- Source commit: `f6fda9cf856efb0f61222b88ecb7da3feefa1fec` (identical to the
  parent of the acoustic replacement commit `7b2b09e82616deac768c289f9c73cfe1770dee90`).
- SHA-256: `b24f5a33bfd2073db3a94611f08dcc69a7e11d4cf5cb431b0316ec0c52b8256a`
- 16-bit mono PCM, 44.1 kHz, 42,380 bytes.

The file is regenerated with `node scripts/generate-kick-sample.mjs`, which
reproduces these exact bytes deterministically (fixed noise LCG seed, the
original recipe). The acoustic kick layers (`kick-{soft,medium,hard,accent}.wav`)
were removed, and `scripts/prepare-virtuosity-samples.py` no longer has a kick
entry so the rejected recordings cannot be reinstated accidentally.

## Mid tom (tom2): derived from the Virtuosity high tom

Virtuosity Drums records only two toms (high and floor). The earlier trial
bundling the Karoryfer Samples **Gogodze Phu Vol II** v1.001 middle rack tom
(overhead microphone, issue 139) was rejected in audition: those source toms
are physically dampened, so the mid tom decayed to −40 dB in ~0.10–0.29 s
against ~0.9–1.1 s for the high tom and ~1.6 s for the floor tom — a short,
choked hit that does not match the rest of the kit. The bundled mid tom is
now derived offline from the same-kit Virtuosity high-tom layers so pitch,
attack, resonance, loudness and room character all match the neighbouring
toms.

| Rudiment file | Derived from (same source recording) |
| --- | --- |
| `tom2-soft.wav` | `tom1-soft.wav` (`mid/htom/mid_htom_center_vl1.flac`) |
| `tom2-medium.wav` | `tom1-medium.wav` (`mid/htom/mid_htom_center_vl2.flac`) |
| `tom2-hard.wav` | `tom1-hard.wav` (`mid/htom/mid_htom_center_vl3.flac`) |
| `tom2-accent.wav` | `tom1-accent.wav` (`mid/htom/mid_htom_center_vl4.flac`) |

Offline preparation (in `scripts/prepare-derived-tom2.py`) starts from the
bundled CC0 high-tom layers (themselves prepared as described above), trims
to onset with 5 ms of pre-roll and a 1 ms fade-in again for safety, shifts
the pitch down **4 semitones** by varispeed resampling (reading the input at
n/2^(4/12) with Catmull-Rom interpolation at the source's 48 kHz; slowing
down cannot alias), caps length at 1.5 s with a 60 ms fade-out, and applies
**one scale factor** so the loudest layer peaks at 0.8, matching the
tom1/tom3 delivery level — never per-layer normalisation, so the ~14 dB
soft-to-loudest spread is inherited from the high tom unchanged. No EQ,
reverb or per-layer processing is applied; varispeed preserves the waveform
shape, transient and mid-mic room character exactly, and lengthens the decay
by the same factor. The bundled layers total about 506 KB.

Objective measurements of the bundled files (fundamental is the dominant low
spectral bin, decay is the time from the peak frame to the first 10 ms-frame
envelope sample below −40 dB, referenced to the file's own peak; per-layer
values are listed in soft → medium → hard → accent order):

| File | Fundamental | Decay to −40 dB | Peak (soft/medium/hard/accent) |
| --- | --- | --- | --- |
| `tom1-{soft..accent}.wav` | ~180–181 Hz | 0.82–1.07 s | 0.17 / 0.45 / 0.48 / 0.80 |
| `tom2-*.wav` before (Gogodze trial) | ~135 Hz | 0.13–0.29 s | 0.19 / 0.27 / 0.41 / 0.80 |
| `tom2-{soft..accent}.wav` now | 143–144 Hz | 1.03–1.35 s | 0.17 / 0.45 / 0.48 / 0.80 |
| `tom3-{soft..accent}.wav` | ~113 Hz | 1.65–1.67 s | 0.24 / 0.43 / 0.70 / 0.80 |

Pitch now descends naturally across the toms (181 → 143 → 113 Hz, ~4
semitones per step) and the decay sits between its neighbours instead of
being several times shorter. Known limitation: varispeed pitch-down also
slows the attack and room tail by the same 4/12 factor, so the derived tom
is marginally "larger" sounding than a true mid-tom recording would be; no
listening audition has yet confirmed the result — that is what the PR
preview is for. For the preview audition, compare the three toms at one
fixed MIDI velocity (live input at the same velocity, or the built-in tom
fill exercise); the rejected before audio remains available for A/B
listening from this repository's history (the `web/public/audio/tom2-*.wav`
files as of commit `b3d1ee4`). Trial status: if this derivation is rejected,
the remaining documented option is sourcing another appropriately licensed
coherent acoustic middle-tom recording.

## Sampled metronome

These six percussion recordings are from the Versilian Community Sample
Library (VCSL), distributed under **CC0 1.0 Universal**. The files were
selected from the VCSL-for-Estuary mirror after comparing their velocity
layers, attack and decay; the mirror describes itself as a formatted version
of VCSL.

| Bundled file | Original filename | Source recording |
| --- | --- | --- |
| `woodblock-accent.wav` | `wood_click_ff.wav` | [woodblock/wood_click_ff.wav](https://github.com/carltesta/vcsl_for_estuary/blob/main/woodblock/wood_click_ff.wav) |
| `woodblock-regular.wav` | `wood_click_pp_rr1.wav` | [woodblock/wood_click_pp_rr1.wav](https://github.com/carltesta/vcsl_for_estuary/blob/main/woodblock/wood_click_pp_rr1.wav) |
| `click-accent.wav` | `01_Claves1_Hit_v3_rr1_Mid.wav` | [clave/01_Claves1_Hit_v3_rr1_Mid.wav](https://github.com/carltesta/vcsl_for_estuary/blob/main/clave/01_Claves1_Hit_v3_rr1_Mid.wav) |
| `click-regular.wav` | `00_Claves1_Hit_v2_rr1_Mid.wav` | [clave/00_Claves1_Hit_v2_rr1_Mid.wav](https://github.com/carltesta/vcsl_for_estuary/blob/main/clave/00_Claves1_Hit_v2_rr1_Mid.wav) |
| `cowbell-accent.wav` | `Cowbell1_Hit_v4_rr1_Mid.wav` | [cowbell/Cowbell1_Hit_v4_rr1_Mid.wav](https://github.com/carltesta/vcsl_for_estuary/blob/main/cowbell/Cowbell1_Hit_v4_rr1_Mid.wav) |
| `cowbell-regular.wav` | `Cowbell1_Hit_v2_rr1_Mid.wav` | [cowbell/Cowbell1_Hit_v2_rr1_Mid.wav](https://github.com/carltesta/vcsl_for_estuary/blob/main/cowbell/Cowbell1_Hit_v2_rr1_Mid.wav) |

The original velocity layers are retained: `ff`/`pp` for woodblock, VCSL
velocity layers `v3`/`v2` for claves, and `v4`/`v2` for cowbell. The
recording-level contributor is not identified in the sample filenames or
library README; VCSL is credited to Versilian Studios LLC and community
contributors. The Estuary mirror was formatted by Carl Testa.

Processing was offline and did not add EQ or pitch changes. Each stereo
recording was downmixed to mono PCM, trimmed to its first clear attack with
2 ms of pre-roll, and capped at 160 ms (claves) or 180 ms (woodblock and
cowbell). A 1 ms fade-in and 15 ms fade-out preserve a clean onset and avoid
truncation clicks. Files remain at 44.1 kHz, are encoded as 16-bit PCM, and
are peak-normalized per instrument/layer for consistent delivery level and a
clear accent-to-regular contrast. The six bundled files total about 91 KB.

- VCSL-for-Estuary source repository: https://github.com/carltesta/vcsl_for_estuary
- Original VCSL repository and CC0 statement: https://github.com/sgossner/VCSL
- VCSL license file: https://github.com/sgossner/VCSL/blob/master/LICENSE
- CC0 legal code: https://creativecommons.org/publicdomain/zero/1.0/legalcode
