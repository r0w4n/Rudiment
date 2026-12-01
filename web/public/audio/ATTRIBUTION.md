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

The kick, closed/open/pedal hi-hats, high tom, floor tom, crash and ride use
velocity layers from the **same** Virtuosity Drums recordings as the snare
above — the `mid` microphone perspective throughout, so the kit shares one
consistent room sound. Each layer is an unmodified recording except for the
offline preparation listed below; relative dynamics between an instrument's
layers are preserved (a harder strike is a louder, brighter recording).

Bundled files map to upstream `Samples/mid/…` FLAC recordings:

| Rudiment files | Upstream recordings |
| --- | --- |
| `kick-{soft,medium,hard,accent}.wav` | `mid/kick/mid_kick_snon_vl{1,2,3,4}_rr2.flac` |
| `closed-hat-{soft,medium,hard,accent}.wav` | `mid/hh/mid_hh_closed_vl{1,2,3,4}_rr2.flac` |
| `open-hat-{soft,medium,hard,accent}.wav` | `mid/hh/mid_hh_open_vl{1,2,3,4}_rr2.flac` |
| `pedal-hat-{soft,medium,hard}.wav` | `mid/hh/mid_hh_pedal_vl{1,2,3}_rr2.flac` (three zones; the app's top zone repeats `vl3`) |
| `tom1-{soft,medium,hard,accent}.wav` | `mid/htom/mid_htom_center_vl{1,2,3,4}.flac` |
| `tom3-{soft,medium,hard,accent}.wav` | `mid/ltom/mid_ltom_center_vl{1,2,3,4}.flac` |
| `crash-{soft,medium,hard}.wav` | `mid/crash/mid_crash_crash_vl{1,2,3}_rr2.flac` (three zones; top zone repeats `vl3`) |
| `ride-{soft,medium,hard}.wav` | `mid/ride/mid_ride_ride_vl{1,2,3}_rr2.flac` (three zones; top zone repeats `vl3`) |

The kick uses the snare-on (`snon`) takes so kick hits carry the same snare
buzz the one-piece recording captured; ride and crash use round-robin take 2.
Offline preparation (in `scripts/prepare-virtuosity-samples.py`) decoded each
FLAC, downmixed stereo to mono, trimmed to the onset with 5 ms of pre-roll and
a 1 ms fade-in, removed the below‑−48 dB tail, capped length with a 60 ms
fade-out (kick 1.2 s, hi-hats 0.35 s, open hat and cymbals 2.5 s, high tom
1.1 s, floor tom 1.7 s), and applied **one scale factor per instrument** so
its loudest layer peaks near 0.8–0.85 — never per-layer normalisation, so
layer dynamics survive. Files are 16-bit mono PCM at the source's 48 kHz.
The bundled layers total about 4.7 MB (~9 MB decoded in memory).

Known limitations:

- **Mid tom (tom2) has no acoustic recording.** Virtuosity Drums is a kit
  with a high tom and a low tom only; no mid-tom recording exists in any mic
  perspective. `tom2.wav` therefore remains the synthesised generator output
  from `scripts/generate-drum-samples.mjs`, kept deliberately single-layer
  and never dressed up as an acoustic sound. Resolution: either source or
  record a genuine mid tom under the same CC0 terms, or map tom2 onto the
  high/low tom recordings once a decision exists. `tom1`/`tom3` already use
  the genuine high/low tom recordings.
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
