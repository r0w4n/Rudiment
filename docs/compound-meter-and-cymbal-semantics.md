# Cymbal voices and compound meter semantics (#722)

This note records the supported behaviour verified by the short non-catalogue
fixtures in `tests/fixtures/compound-cymbal/` and by
`web/tests/cymbal_compound_fixtures.rs` and
`tests/unit/cymbal-compound.test.mjs`. The fixtures do not enter the catalogue,
manifest or stage map. No new public exercise, fifth engine or clock is added.

## Cymbal voices

| GM note | Instrument | Articulation | Matching identity | Notation pitch | Highway lane |
| ------: | ---------- | ------------ | ----------------- | -------------- | ------------ |
|      42 | ClosedHat  | Closed       | ClosedHat         | g/5/x          | hi_hat       |
|      44 | ClosedHat  | Pedal        | ClosedHat         | d/4/x          | hi_hat       |
|      46 | OpenHat    | Open         | OpenHat           | g/5/x          | hi_hat       |
|      49 | Crash      | Unspecified  | Crash             | a/5/x          | crash        |
|      51 | Ride       | Unspecified  | Ride              | f/5/x          | ride         |

- Metadata and equipment may require hi-hat, hi-hat pedal, ride cymbal and
  crash cymbal. Unsupported hardware stays explicit: the equipment profile
  discloses a practice-pad fallback and its note states that the fallback
  gives no cymbal-kit evidence. It is never silently treated as a full kit.
- Current live input mapping keeps the default bindings for kick, snare and
  closed/open hi-hat. Other GM drum notes (pedal hi-hat, ride and crash) fall
  back to the canonical GM drum map (`classify_midi` -> `Instrument::classify_gm`).
  Keyboard demo shortcuts and custom MIDI bindings use the same classified
  voice identities.
- GM 44 is a closed-hi-hat strike with pedal articulation, so a ClosedHat
  observation matches it while OpenHat, Ride and Crash stay distinct. A crash
  expected and a ride struck at the same tick is `WrongInstrument`, not a
  match. Highway lanes share one hi-hat lane for closed, open and pedal hats
  and report unsupported voices explicitly (`Highway does not support: ...`).
- Pedal hi-hat (GM 44) engraves below the staff at `d/4/x` instead of the
  closed/open hi-hat `g/5/x` slot. A simultaneous RH closed hat and LF pedal
  closure therefore keep separate noteheads instead of collapsing into one.
- GM 46 is an open-hi-hat articulation and GM 44 is a pedal closure event.
  Rudiment does not infer acoustic sustain, decay time, choke timing or actual
  pedal motion from these note events.

## Compound meter (6/8 fixture)

- BPM unit is the quarter note per minute, matching the rest of the app.
  Tempo meta `60 BPM` means one quarter note = 1000 ms.
- At 480 PPQ one quarter note is 480 ticks and one eighth note is 240 ticks.
  A 6/8 bar has six eighths and lasts three quarter notes: 1440 ticks at
  60 BPM (1500 ms). The two-bar fixture ends at tick 2880 and beat 6.
- Its two dotted-quarter pulses fall on eighths 1 and 4, which are quarter
  offsets 0 and 1.5 (ticks 0 and 720 within a bar). Those two strokes carry
  the accent; the remaining eighths are taps.
- One-bar count-in is one 6/8 bar = 3 quarter beats = 3000 ms at 60 BPM; a
  two-bar count-in is 6 quarter beats. `CountIn` and `ExecutionStart` use the
  same `beats_per_bar` value (3 for 6/8).
- A one-pass two-bar loop has length 6 quarter beats and its second pass
  starts at the loop boundary beat 6 (tick 2880, 6000 ms at 60 BPM). The
  highway projection shows six notes in each bar and wraps at that boundary.
- The metronome's `meter` option is quarter-note bar length (3 for 6/8).
  Choosing an eighth-note subdivision gives six clicks per bar and wraps on
  the six-step bar period; one-bar count-in uses the same meter length. The
  visual strip groups clicks by quarter beat (three groups of two clicks).
  The two dotted-quarter accents are authored in the fixture's notes, not a
  separate compound-meter metronome accent mode.
- Authoring-profile offsets are fractions of the meter beat named by the
  denominator (eighth notes in 6/8). A profile may therefore place onsets on
  eighth-note units 0 through 5 in a 6/8 bar; the bar-end unit 6 is rejected.
  The validation geometry check uses the meter numerator in beat units rather
  than the quarter-note `beats_per_bar` length, so eighths 3-6 of a 6/8 bar
  validate correctly.

## Focused checks

```sh
cargo test -p rudiment-web --locked --test cymbal_compound_fixtures
node --test tests/unit/cymbal-compound.test.mjs
```

Expected: 2 Rust tests passed and 4 JS unit tests passed. The 4/4 stage-order and
catalogue fixtures are unchanged.
