# Practice execution controls: tempo, subdivision and count-in

This note records the state ownership and the typed interface introduced by
issue #358 (practice execution 2/3) in `crates/core/src/practice.rs`. The
remaining transport integration belongs to #359.

## State ownership and callers

| Control | Authoritative state | Callers | Applied |
| --- | --- | --- | --- |
| Tempo | `web/src/main.rs` `bpm` signal (persisted as the settings `bpm`) | tempo number input, slider, +/- steps, exercise load, adaptive decisions, saved settings | immediately: the running scorer and Tone transport are retimed; a new run uses the value at launch |
| Subdivision | `subdivision` signal (persisted as `subdivision`) | metronome/settings selects, saved settings | next start or resume, passed to the bridge in the launch options |
| Count-in | `count_in` signal (persisted as `countInBars`) | metronome/settings selects, saved settings, start/restart/keyboard/MIDI-hit/adaptive launches | next start: `ExecutionStart` decides whether preparation is scheduled |

The JavaScript bridge (`web/js/bridge.js`) owns the audio scheduling. It
clamps a live tempo to the same 30-250 BPM range, converts the subdivision step
count into a Tone interval (`4n`, `8n`, `16n`) and schedules count-in clicks
only for a non-adopted run. It does not own the configuration.

## Typed interface

- `Tempo` - a validated tempo. `Tempo::new` is strict; `Tempo::clamped` is the
  single range rule used by absolute edits, relative `adjusted` steps, slider
  drags, exercise loads and adaptive decisions. Non-finite input never reaches
  the transport or scorer.
- `Subdivision` - `Quarter`, `Eighth` or `Sixteenth` with `steps()` (1, 2, 4),
  `tone_interval()` and a lenient `from_stored` migration.
- `CountIn` - configuration only: `Off`, `Bars(1)` or `Bars(2)`, with
  `beats(bar_beats)` for preparation length. It says nothing about whether an
  execution uses it.
- `ExecutionStart` - the explicit use decision:
  - `Seamless` continues the running transport with no preparation.
  - `Restart { count_in }` starts a fresh clock with preparation.
  - `resolve(count_in, continue_transport)` normalises the two independent
    inputs. A continuation wins: the bridge adopts the running clock and cannot
    also schedule a count-in grid.
- `SeamlessTransition` - a validated handoff to changed bars and/or tempo at a
  musical boundary, with `execution_start() == Seamless`. Its target selection
  is normalised through `BarSelection`.

## Supported boundaries and invalid requests

A seamless handoff is only safe on the running sequence's bar grid:
`BarSequence::is_musical_boundary(beat)` accepts a bar boundary inside a pass
or a repetition boundary. `SeamlessTransition::new` reports:

- `TransitionError::NotAMusicalBoundary` for an off-grid beat (it would cut a
  bar in half and desynchronise notation from the transport).
- `TransitionError::BeforeOrigin` for a beat before the running sequence.

Callers must fall back to an explicit `ExecutionStart::Restart` when the
request is rejected; they must not adopt the clock at an unsafe beat.

A tempo or selection change never intrinsically requires a count-in. The
adaptive layer still decides pedagogically when to prepare the player
(`adaptive_count_in_bars`), and expresses that choice through
`ExecutionStart`; the practice engine only executes it.

## Remaining integration gaps for part 3

- The live deferred-launch path still carries its choice as an
  `ExecutionStart` rather than constructing a `SeamlessTransition` at the
  handoff, because the exact boundary is known only inside the bridge handoff.
- `web/js/bridge.js` keeps its own numeric tempo clamp and interval mapping;
  it cannot import the Rust constants.
- Real-device timing (USB/MIDI latency, audio output) is not validated by the
  unit tests.
