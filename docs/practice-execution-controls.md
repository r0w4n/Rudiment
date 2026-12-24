# Practice execution: shared engine interface and ownership

This note records the final state of the practice execution work
([#356](https://github.com/r0w4n/Rudiment/issues/356),
[#358](https://github.com/r0w4n/Rudiment/issues/358),
[#359](https://github.com/r0w4n/Rudiment/issues/359)). The engine lives in
`crates/core/src/practice.rs` and has no browser dependency.

## Interface and callers

| Capability | Core interface | Production callers |
| --- | --- | --- |
| Bar geometry | `beats_per_bar`, `exercise_beats`, `total_bars`, `source_bar`, `expected_notes_per_bar` | `web/src/main.rs` exercise load, bar picker, presentation mapping, adaptive controller context |
| Selection | `BarSelection`, `BarSequence`, `legacy_selected_bars` | `bar_sequence` memo, saved-settings migration, seamless target scope |
| Sequencing | `expanded_sequence_hits`, `expanded_sequence_tempo_map`, `hits_in_bar`, `repeat_bar_segment` | launch, repeat-until-good segments, scoring scope, presentation |
| Repetition | `Repetition`, `ExecutionCompletion`, `loop_label` | loop readout, transport chunking, boundary drain, done path |
| Tempo | `Tempo`, `TEMPO_MIN_BPM`, `TEMPO_MAX_BPM`, `scaled_tempo_map`, `scaled_sequence_tempo_map`, `retime_tempo_map` | tempo controls, exercise load, launch, live retiming, adaptive decisions |
| Subdivision | `Subdivision` | metronome settings and launch options |
| Count-in | `CountIn`, `ExecutionStart` | start, restart, keyboard/MIDI start, adaptive attempts, deferred handoff |
| Seamless handoff | `SeamlessTransition`, `TransitionError`, `BarSequence::is_musical_boundary` | deferred adaptive launch at its boundary handoff |

`BarSequence` is the authoritative derived view of the current selection:
normalised bars, bar length, timeline origin, pass length and repetition
mapping. `Repetition::completion` describes the musical end boundary only;
`ExecutionCompletion::decision_ready(scoring_settled)` is the single predicate
that also requires settled scoring. The adaptive controller therefore consumes
a settled summary, never a playback-completion event alone.

## State ownership

| Control | Authoritative state | Applied |
| --- | --- | --- |
| Tempo | `web/src/main.rs` `bpm` signal (persisted as the settings `bpm`) | immediately: the running scorer and Tone transport are retimed; a new run uses the value at launch |
| Subdivision | `subdivision` signal (persisted as `subdivision`) | next start or resume, passed to the bridge in the launch options |
| Click mix | `click_mix` signal (`rudiment_core::practice::ClickMix`, persisted as `clickMix`) | immediately for later clicks through the bridge's `setClickMix`; the launch options carry the current mix |
| Beat pattern | `beat_pattern` signal (`rudiment_core::practice::BeatPattern`, persisted as `beatPattern`) | immediately for later clicks through the bridge's `setBeatPattern`; the launch options carry the per-beat codes. Count-in clicks are exempt and always use the standard pattern text and levels |
| Gap cycle | `gap_cycle` signal (`rudiment_core::practice::GapCycle`, persisted as `gap`) | next start: the launch options freeze the cycle. The bridge counts executed bars from the session's first bar (`displayRangeStart`), so fresh starts and resets begin at the first bar, resumes and repeat relaunches continue from the bar they begin in (a mid-bar resume keeps the paused bar's phase), and a seamless continuation's own range begins at the adopted boundary, restarting its cycle there — the boundary click always sounds. Quiet bars scale the resolved click level, keep the click on the grid, exempt the count-in, and — with the hide-visual option — release the metronome light, rest the playhead at the quiet bar's first beat and withhold live timing feedback: Rust classifies each `LiveJudgement` at creation time (`suppressed`) with its owning attempt's cycle, so drained handoff feedback is never re-labelled by the successor |
| Count-in | `count_in` signal (persisted as `countInBars`) | next start: `ExecutionStart` decides whether preparation is scheduled |
| Selection | `selected_bars` plus the adaptive scope, projected through `bar_sequence` | exercise load, bar picker, launch, presentation |
| Repetition | `loops` signal, projected through `Repetition` | loop readout, transport chunking, completion/drain |
| Run lifecycle | `web/src/main.rs` phase, generation, scorer, drain and pending-launch slots | pause/resume, restart, seamless handoff, done path |

The persisted values stay primitive (`f64 BPM`, step counts, bar lists) because
they are the stored settings format. `web/src/main.rs` converts them at the
boundary through the typed constructors; the core engine remains the
authority for the rules, not for Leptos signal storage.

## Scoring origin across tempo changes

The run has exactly one origin: the performance time of timeline beat 0. It is
pinned when the run's scorer is created and moves only on an explicit rebase -
resuming a paused run, or the one-shot cold-start origin correction. A live
tempo change retimes the expected-note map (`retime_tempo_map`,
`IncrementalScorer::retime`) but keeps that origin, and `run_start_ms` follows
the scorer rather than being re-derived from the retimed map. Expected targets,
the scoring watermark and the feedback mapping therefore stay on one clock.
During a count-in tempo change the bridge projects the first practice beat
through the output clock instead of mixing `performance.now()` with musical
seconds. The pre-practice window is the transport's own progress
(`elapsed < countBeats`), not the clamped exercise beat, so a selection that
starts after bar 0 is re-projected too; an adopted continuation run is excluded
because its boundary origin is already authoritative.

## Supported boundaries and invalid requests

A seamless handoff is only safe on the running sequence's bar grid:
`BarSequence::is_musical_boundary(beat)` accepts a bar boundary inside a pass
or a repetition boundary. `SeamlessTransition::new` reports:

- `TransitionError::NotAMusicalBoundary` for an off-grid beat (it would cut a
  bar in half and desynchronise notation from the transport).
- `TransitionError::BeforeOrigin` for a beat before the running sequence.

`validated_handoff_start` in `web/src/main.rs` revalidates a deferred seamless
launch at the handoff boundary. A rejected request falls back to an explicit
`ExecutionStart::Restart` with `CountIn::Off`; a restart keeps its configured
count-in unchanged. A tempo or selection change never intrinsically requires a
count-in: the adaptive layer still decides pedagogically when to prepare the
player (`adaptive_count_in_bars`) and expresses that choice through
`ExecutionStart`.

## Before/after simplification

- #356 moved bar geometry, selection normalisation, sequencing, repetition and
  loop labelling out of `web/src/main.rs` into the core module.
- #358 moved the tempo range, subdivision and count-in rules into typed core
  values and replaced ad-hoc preparation arithmetic with `ExecutionStart`.
- #359 removed the remaining duplicate bar-count rule (the UI and load path now
  call `total_bars`), replaced the launch path's private tempo-map rescaling
  with `scaled_sequence_tempo_map`, removed a test-only `hits_in_bar` wrapper in
  favour of the production function, and routed the deferred handoff through
  `SeamlessTransition` instead of carrying an unvalidated start choice.

## Retained platform logic

`web/js/bridge.js` owns browser audio scheduling and Tone transport
integration. It still clamps a live tempo to 30-250 BPM and maps the
subdivision step count to a Tone interval (`4n`, `8n`, `16n`): it is JavaScript
and cannot import the Rust constants/types. The Rust side remains the
configuration authority and sends the validated tempo, subdivision steps and
count-in beats in the launch options. Adopting a running transport, mapping the
successor's beat axis to the adopted clock and scheduling count-in clicks are
bridge responsibilities, not a second scheduler.

## Validation

- `crates/core/src/practice.rs` unit tests: bar geometry, invalid and
  out-of-range selections, non-contiguous ordering, legacy range migration,
  fixed/continuous repetition, bounded transport chunking, completion versus
  settled scoring, timeline mapping, per-bar tempo rebasing, loop-tagged hit
  expansion, repeat segments, tempo/subdivision/count-in values, gap cycle
  validation/phase/scale/lenient storage (D5), shared tempo
  scaling and seamless transition boundaries.
- `web/js/gap-click.mjs` mirrors the gap phase, click scale and
  feedback-bar mapping for the browser (`tests/unit/gap-click.test.mjs`).
- `web/src/main.rs` tests: score ordering, repeated-bar feedback, selected-bar
  scoring time, tempo retiming, seamless transition preparation, restart versus
  continuation, deferred-handoff revalidation, loop identity and presentation
  bar membership.
- Browser/performance suites remain the PR CI gates for playback, feedback and
  rendering; they are not claimed as run by the core unit tests.

## Remaining evidence-backed gaps for #357

- Real-device timing (USB/MIDI input latency, driver and audio output) is not
  validated by unit or simulated browser tests.
- The bridge cannot share Rust constants or typed values, so its numeric clamp
  and Tone interval mapping stay documented platform duplicates.
- Adaptive pedagogy and the decision of when to repeat or count in remain in
  the Coach session in `web/src/main.rs` and the application policy; the practice engine
  only executes explicit requests.
