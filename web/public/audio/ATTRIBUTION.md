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
ride use velocity layers; every instrument except the mid tom draws from the
**same** Virtuosity Drums recordings as the snare above — the `mid`
microphone perspective throughout, so the kit shares one consistent room
sound. Each layer is an unmodified recording except for the offline
preparation listed below; relative dynamics between an instrument's layers
are preserved (a harder strike is a louder, brighter recording).

Bundled files map to upstream `Samples/mid/…` FLAC recordings:

| Rudiment files | Upstream recordings |
| --- | --- |
| `closed-hat-{soft,medium,hard,accent}.wav` | `mid/hh/mid_hh_closed_vl{1,2,3,4}_rr2.flac` |
| `open-hat-{soft,medium,hard,accent}.wav` | `mid/hh/mid_hh_open_vl{1,2,3,4}_rr2.flac` |
| `pedal-hat-{soft,medium,hard}.wav` | `mid/hh/mid_hh_pedal_vl{1,2,3}_rr2.flac` (three zones; the app's top zone repeats `vl3`) |
| `tom1-{soft,medium,hard,accent}.wav` | `mid/htom/mid_htom_center_vl{1,2,3,4}.flac` |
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
The bundled layers total about 3.9 MB (~8 MB decoded in memory).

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

## Mid tom (tom2): Karoryfer Samples Gogodze Phu Vol II

Virtuosity Drums records only two toms (high and floor), so the mid tom comes
from Karoryfer Samples' **Gogodze Phu Vol II** v1.001 — a CC0 kit of kick,
snare, three rack toms and hi-hat. The bundled layers are the **middle rack
tom** (`tm`; the high tom is `th`, the floor tom `tl`) from the **overhead
(`oh_mic`) microphone** — the cleanest full-kit perspective, closest to the
Virtuosity mid mic used everywhere else. The deliberately lo-fi/phase-offset
"b" mixes and other mic perspectives were not used.

| Rudiment file | Upstream file |
| --- | --- |
| `tom2-soft.wav` | `Samples/oh_mic/tm_vl1_rr1.wav` |
| `tom2-medium.wav` | `Samples/oh_mic/tm_vl2_rr1.wav` |
| `tom2-hard.wav` | `Samples/oh_mic/tm_vl3_rr1.wav` |
| `tom2-accent.wav` | `Samples/oh_mic/tm_vl5_rr1.wav` |

The source ships five velocity layers with four round-robin takes each; the
four app zones use source layers 1, 2, 3 and 5 (round-robin take 1
throughout). Layer 4 is skipped because it sits only ~2 dB above layer 3 —
the smallest level step in the set — so 1/2/3/5 preserves the most even
dynamics spread (~3 dB, ~3.5 dB, ~6 dB between zones). No recording was
synthesised or re-pitched.

Offline preparation (in `scripts/prepare-gogodze-tom2.py`) trimmed each
recording to the onset with 5 ms of pre-roll and a 1 ms fade-in, removed the
below −48 dB tail, capped length at 1.0 s with a 60 ms fade-out, and applied
**one scale factor** (≈1.51×) so the loudest layer peaks at 0.8, matching the
tom1/tom3 delivery level — never per-layer normalisation, so the recorded
~12 dB soft-to-loudest spread survives. The source is already mono 16-bit
44.1 kHz PCM; nothing else was processed, EQ'd or pitch-shifted. The bundled
layers total about 173 KB.

Objective measurements (bundled files; fundamental is the dominant low
spectral bin, decay is the time for the peak-referenced envelope to fall
below −40 dB):

| File | Fundamental | Decay to −40 dB |
| --- | --- | --- |
| `tom1-accent.wav` (Virtuosity high tom) | ~180 Hz | ~0.8 s |
| `tom2-accent.wav` (Gogodze mid tom) | ~134 Hz | ~0.10–0.16 s |
| `tom3-accent.wav` (Virtuosity floor tom) | ~113 Hz | ~1.6 s |

The Gogodze mid tom therefore sits between the existing high and floor toms
in pitch. Known limitation: the source toms are physically dampened, so the
Gogodze mid tom decays several times faster than either Virtuosity tom; that
short, choked character is inherent to the recording and was not concealed
with reverb, EQ or processing. Trial status: this is a user-audition trial of
this library; if it is rejected, the documented follow-up options are
pitch-shifting the existing high/low tom recordings or sourcing another CC0
recording.

Source: Gogodze Phu Vol II by Karoryfer Samples (Karoryfer Lecolds), version
1.001. Licence: **CC0 1.0 Universal (Public Domain)**.

- Official library page: https://shop.karoryfer.com/pages/free-gogodze-phu-vol-ii
- v1.001 archive: https://github.com/sfzinstruments/karoryfer.gogodze-phu-vol-ii/releases/download/v1.001/Karoryfer_Gogodze_Phu_vol_II.v1.001.zip
- Karoryfer free-samples CC0 statement: https://shop.karoryfer.com/pages/free-samples
- CC0 legal code: https://creativecommons.org/publicdomain/zero/1.0/legalcode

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
