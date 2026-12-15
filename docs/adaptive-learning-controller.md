# Composable adaptive learning controller (design for #357)

Status: design/contract module in `crates/core/src/learning/`. It does **not**
replace `AdaptiveController` or `PrecisionTracker`, and nothing is wired into
the application in this ticket.

## 1. Current state after #316 / PR #337

### 1.1 Existing adaptive controller (`crates/core/src/adaptive.rs`)

`AdaptiveController` is a deterministic state machine consuming one
`AdaptiveAttempt` at a time and returning one `AdaptiveDecision`
(phase, action, tempo, bars, explanation, announcement facts). The web
application applies the decision at an attempt boundary; it owns transport and
count-in.

Retained capabilities (requirements, not merely legacy behaviour):

- whole-piece accuracy assessment and reassessment with fixed canonical bands;
- guided bar practice, weak-bar focus, noncontiguous selections and a
  performed-bars denominator;
- consolidation repetitions bounded by musical time and repetition count;
- bounded acceleration/deceleration challenge with a monotonic progression
  target;
- diagnostic baseline at the original tempo without punishment;
- plateau indication instead of an unbounded loop;
- one decision per completed attempt, at a musical boundary;
- tempo bounds and rounding;
- clear separation of progression tempo, current practice tempo and last
  manageable tempo.

State grouped by concern:

| Concern | Fields |
| --- | --- |
| Progression/current tempo | `target_bpm`, `initial_bpm`, `manageable_bpm`, `min_bpm`, `max_bpm`, `current_bpm` |
| Material | `original_bars`, `total_bars`, `expected_per_bar`, `bar_beats` |
| Guided practice | `guided_index`, `guided_bars`, `failed_streak`, `floor_failed_attempts`, `bar_failures` |
| Cycle bookkeeping | `consolidation_reps`, `consolidation_seconds`, `challenge_steps`, `pending_reassessment`, `no_progress_attempts` |
| Announcements/derived | `recent_full_accuracy`, `last_attempt_accuracy`, `last_attempt_bpm`, `last_improvement` |
| Diagnostic | `diagnostic_baseline`, `runs_since_diagnostic`, `diagnostic_return_bpm`, `diagnostic_return_reps`, `diagnostic_return_seconds`, `last_baseline` |
| Phase/settings | `phase`, `settings` |

Duplicated or overlapping state that a replacement should collapse:

- `target_bpm`, `current_bpm` and `manageable_bpm` encode three related tempo
  notions; `manageable_bpm` is partly recomputed from recent accuracy.
- `recent_full_accuracy` and `last_attempt_accuracy` both describe the last
  comparable full-piece accuracy.
- `consolidation_reps`/`consolidation_seconds` and the diagnostic
  `diagnostic_return_*` snapshot duplicate cycle progress.
- `bar_failures`, `guided_bars`/`guided_index` and the remediation queue all
  describe "where the problem is" in different shapes.
- `pending_reassessment` duplicates information already implied by phase and
  cycle state.

Policy-specific branches embedded in the controller (choices, not mechanisms):

- the percentage reduction table in assessment;
- clean 100% pass rule and the monotonic target rule;
- consolidation 95/80 bands and repetition accounting;
- challenge caps, decline threshold and severe-failure jump;
- diagnostic cadence and baseline comparison;
- plateau bound;
- timing-only versus genuine-defect attribution;
- bar pass criteria (matched versus missed/wrong instrument).

Hard constraints: decisions only at existing musical boundaries; no second
clock, scheduler or scorer; canonical scoring is fixed; count-in/continuity
behaviour must be preserved; noncontiguous selections must remain correct.

### 1.2 Existing precision controller (`crates/core/src/precision.rs`)

`precision.rs` already separates some reusable mechanisms from pedagogy:

| Reusable mechanism | Pedagogical policy hidden today |
| --- | --- |
| bounded rolling matched-error history (`PrecisionState`) | tighten/loosen success band (`0.90`/`0.80`) |
| percentile capability estimate and sample minimum | step size (`8 ms`) |
| context safety cap (`context_cap_ms`) | matched-fraction and attempt gates |
| tolerance bounds and normalisation | hold/adapt decision at a boundary |
| practice-only `project_judgement` | priority of precision versus tempo |

`PrecisionTracker::note_attempt` mutates the tolerance autonomously at an
attempt boundary from `web/src/main.rs`. That is a second difficulty
controller beside the adaptive decision. The canonical engine is never
modified, but the pedagogical choice of when to tighten, loosen or hold lives
in precision code rather than in a learning policy.

## 2. Proposed architecture

```
crates/core/src/learning/
  observation.rs   AttemptObservation, BarObservation, PracticeConditions,
                   CanonicalAttemptResult, BarRange, ObservationReplay
  state.rs         LearningState: attempts, familiarisation progress,
                   EvidenceWindow, MasteryEvidence, invalidation
  mechanisms.rs    familiarisation, acceptance, sustained detection,
                   practice-area diagnosis, PrecisionMechanism,
                   PrecisionOwnership (single authority)
  policy.rs        LearningPolicy trait, LearningPolicyConfig,
                   LearningDecision, AdaptiveLearningPolicy, FixedRepeatPolicy
  mod.rs           LearningSession<P> (record -> decide -> validate)
```

### 2.1 Ownership

| State/decision | Owner |
| --- | --- |
| Canonical judgements, scores, stars, history | existing scoring engine |
| Matched timing errors and canonical hit results | existing scoring engine |
| Raw observations and actual attempt conditions | `AttemptObservation` |
| Evidence window, familiarisation count, mastery conclusions | `LearningState` |
| Safety bounds, context cap, hold across tempo change, projection | `PrecisionMechanism` |
| Which component may change practice tolerance | `PrecisionOwnership` |
| Pedagogical progression choices and one-dimension-at-a-time rule | `LearningPolicy` |
| Tempo application, metronome scheduling, transport, count-in | existing practice execution (web) |

The controller never reimplements matching or scoring. `PracticeConditions`
records the canonical windows, the practice-only tolerance and the material
context cap together, so a conclusion cannot be detached from its conditions.

### 2.2 Decision model

`LearningDecision` is plain typed data:

```rust
LearningDecision {
    intent: PracticeIntent,          // Familiarise, Repeat, Consolidate, Advance,
                                     // AddSupport, RemoveSupport, Revisit, Hold, Complete
    scope: PracticeScope,            // FullSelection | Section(BarRange)
    tempo: TempoRequest,             // Hold | Set(bpm)
    metronome: MetronomeRequest,     // Hold | Set(MetronomeSupport)
    precision: PrecisionRequest,     // Hold | SetToleranceMs(ms)  (practice only)
    explanation: DecisionExplanation,// stable code + factual summary
    evidence: DecisionEvidence,      // auditable snapshot used by the decision
}
```

`LearningDecision::validate` rejects, before the execution layer applies
anything:

- non-finite or out-of-range tempo/tolerance requests;
- a tolerance above the material context cap;
- a precision request when the legacy authority still owns precision (the
  adaptive policy is authority-aware and does not request one, so validation is
  defence in depth rather than a fail-closed loop);
- a tempo change combined with a tolerance change (always rejected: the
  tolerance holds across tempo changes);
- more than one changed difficulty dimension unless the policy explicitly
  opts in;
- difficulty changes during familiarisation;
- an "advance" that reduces tempo.

`LearningPolicyConfig::validated` rejects inverted tempo/tolerance ranges,
zero steps, empty evidence windows, invalid acceptance criteria and invalid
metronome thresholds.

## 3. Learning mechanisms

- **Familiarisation**: designated attempts are stored with normal canonical
  feedback but excluded from the evidence window (`progression_eligible`).
- **Evidence**: bounded rolling window with mean/min accuracy, clean attempts
  and bar failures.
- **Comparable evidence**: `PracticeConditions::comparable_with` requires the
  same tempo, metronome support, practice tolerance, context cap and canonical
  window. Acceptance and sustained detection only ever aggregate the
  contiguous trailing run at the current conditions, and a policy holds after
  any difficulty-dimension change until that run is long enough. A tempo,
  metronome or tolerance change therefore cannot inherit the previous run's
  streak or average.
- **Acceptance**: configurable attempts, accuracy, clean and consistency
  criteria; returns `InsufficientEvidence`, `Accepted` or a specific
  `Rejected` reason.
- **Sustained detection**: trailing comparable success or difficulty.
- **Practice areas**: adjacent failing bars merge into a contiguous range,
  capped and ranked by evidence. The reason is descriptive
  (`RepeatedFailures`, `WrongInstrument`, `ExcessHits`); no cause is inferred
  beyond the evidence.
- **Transition diagnosis**: `diagnose_transition` reports whether a practice
  area touches the entry or exit boundary of the selection (`TransitionDiagnosis`).
  It is descriptive (a boundary failure is *consistent with* a transition
  problem) and lets a policy prefer boundary material without asserting a cause.
- **Repeated-pattern equivalence** (#363): `patterns::musical_pattern` derives
  an exact expected-content signature from the parsed `Exercise` (relative note
  offsets, instrument, articulation, sticking, accents and velocity), including
  the meter and preserving rests as gaps. Bars are equivalent only when every
  field is equal; missing metadata matches only the same missing value, and
  note count or exercise title is never used. The learning layer never derives
  a pattern from a performer's errors, and an opaque caller key remains
  available. `patterns::aggregate_pattern_evidence` counts one occurrence per
  bar per attempt (loop repetitions are not independent), keeps the original
  bar position and attempt identity, and flags deterioration late in a long
  repeated sequence. `patterns::localise_practice_area` selects a
  representative contiguous section for a repeated pattern, the adjoining pair
  for a transition, or the original weak area when there is no pattern
  evidence. A transition is only claimed when both adjoining bars show settled
  failures or timing errors; one weak bar beside a clean one stays a
  within-pattern or persistent problem. A repeated pattern that fails in
  several of its occurrences outranks a single boundary coincidence.
- **Tempo progression** (#364): `tempo::TempoProgression` is a monotonic plan
  for one focused cycle. It keeps `target_bpm` (the original tempo, never
  lowered) apart from `current_bpm`, starts no lower than
  `target * start_fraction` and only when the baseline is clearly below
  `slow_down_below_accuracy_pct` (adequate evidence keeps the target, because
  isolation alone is assumed sufficient), aggregates only the contiguous run
  at the current tempo, and advances one `step_bpm` after
  `sustained_success_attempts` qualifying attempts. Poor attempts reset the run
  without reducing tempo, so there is no oscillation; at the floor a bounded
  number of attempts produces `RecoveryOffered`, after which the learner can
  restart at the same tempo or exit. The cycle stops automatically at that
  offer instead of launching another pass, and cancellation restores the
  original target tempo along with the other pre-trial settings. A tempo step
  reports `CountInChoice::Configured` and is applied only at a settled
  boundary.
- **Support progression** (#365): `support::SupportProgression` treats the
  practice-only tolerance and metronome support as independent dimensions. It
  changes at most one per boundary: sustained difficulty adds metronome support
  first and widens the window only for attributable timing evidence and never
  beyond the material context cap; sustained clean success restores the
  intended precision before removing extra metronome support (order
  configurable), and reports `AtIntended` so tempo may resume. Familiarisation
  and comparable repetitions stay stable, every change resets both runs (no
  oscillation) and records the actual before/after conditions with an
  explanation. `TrialSession::with_support` integrates it into the existing
  focused cycle; cancellation and competence put the original support back.
- **Tempo-reduction count**: prevents repeatedly lowering tempo for the same
  difficulty.
- **Precision**: validate/bound/apply a practice tolerance, hold across tempo
  changes, refuse widening for unattributable attempts and delegate projection
  to `precision::project_judgement`. `AttemptQuality::attributable` is the
  always-on gate (matched fraction ≥ 90%, no extra or wrong-instrument hits,
  at least one expected note), so misses, wrong instruments and extras can
  never be mistaken for timing imprecision.

## 4. Example policy composition

`AdaptiveLearningPolicy` composes the mechanisms:

1. familiarise for the configured count;
2. hold at a tempo-change boundary until conditions are comparable again;
3. on sustained success, remove metronome support before advancing tempo;
   advance tempo with precision held; otherwise consolidate and optionally
   tighten the practice window;
4. on sustained difficulty, isolate the strongest practice area, add
   metronome support first, then widen the practice-only window, then reduce
   tempo at most the configured number of times, then hold;
5. complete only with demonstrated mastery under the current conditions at
   the supported maximum;
6. otherwise repeat unchanged.

`FixedRepeatPolicy` uses the same state, evidence and familiarisation
mechanisms but always repeats after familiarisation. Tests replay the same
deterministic observation sequence through both and assert identical evidence
with different decisions.

## 5. Precision ownership and migration

The design keeps one authority:

```rust
pub enum PrecisionAuthority { LegacyAutonomous, PolicyOwned }
pub struct PrecisionOwnership { authority: PrecisionAuthority }
```

- Default is `LegacyAutonomous`: policy precision requests are rejected
  (`PrecisionNotAuthorised`) and the existing tracker keeps ownership.
- `cut_over_to_policy()` is explicit and one-way; a second call is a no-op.
- After cutover the legacy tracker must not run. `PrecisionMechanism` still
  enforces bounds, the context cap and a hold across tempo changes.
- A relaxed practice window never changes canonical judgements, scores,
  stars or history; mastery evidence records the actual tolerance.
- `PrecisionState` schema v1 remains unchanged in this design. Persisting
  learning-policy state is a later decision requiring explicit migration
  approval.

The design tests demonstrate that identical canonical observations can
support different tolerance policies (tighten versus hold) while the canonical
session summary is unchanged, both policies stay in bounds and both hold
across a tempo change.

## 6. Replay testing

- `ObservationReplay` is a deterministic sequence of `AttemptObservation`.
- `LearningSession::observe` records, decides and validates at one boundary.
- `replay_decisions` runs a policy over a replay for offline analysis.
- Tests cover: shared mechanisms with divergent policies, familiarisation
  exclusion, section isolation, one-dimension changes, explicit condition-boundary
  holds, mixed-condition evidence exclusion, invalid configs, conflicting
  decisions, unauthorised precision requests, unattributable tolerance
  widening, mastery scoping/invalidation, bounded evidence, practice-area
  merging, repeated-pattern grouping, transition diagnosis and canonical-result
  preservation.

## 7. Incremental plan validation (#361-#365)

The individual slice contracts were supplied during revision review, so this
section validates the design against them instead of inferring their scope from
#357. **Confirmed** means the design already provides the interface or
invariant the slice needs. **Open** means the slice needs something this design
does not yet represent, or a decision that belongs to implementation or owner
review.

| Slice | Supplied contract | Interfaces consumed from this design | Status |
| --- | --- | --- | --- |
| #361 | Observation/diagnosis only; no support change; legacy adaptive controller stays authoritative; settled comparable evidence; contiguous musically meaningful range; dismissible recommendation | `AttemptObservation`, `LearningState`, `EvidenceWindow::comparable_tail`, `identify_practice_areas`, `diagnose_transition` | **Mostly confirmed.** Read-only observation, settled comparable evidence, contiguous ranges and no cutover are covered. **Open:** a dismissible recommendation has no type here, and "no support change" is a slice constraint (the adaptive policy can request support in later slices) that the #361 implementation must scope. |
| #362 | First usable trial; explicit opt-in; exactly one owner of execution/tolerance decisions; fixed practice conditions with the precision hold; reintegration and honest reassessment; cancellation restores settings | `PrecisionMechanism`, `PrecisionOwnership`, `PrecisionAuthority`, `AttemptQuality`, `LearningSession` | **Partially confirmed.** Single precision owner, explicit one-way cutover, the tempo-change hold and the context cap are covered. **Open:** opt-in, cancellation restoring settings, and reintegration/reassessment are runtime flow not modelled here; the design assigns tempo/metronome *application* to the execution layer, so the exact "execution/tolerance" ownership boundary needs integration agreement. |
| #363 | Conservative pattern equivalence and transition localisation, reusing the #362 cycle and policy; no new difficulty algorithm | `bar_patterns`, `aggregate_pattern_evidence`, `localise_practice_area`, `DiagnosisPolicy`, `TrialSession` | **Implemented.** Exact expected-content signatures come from the parsed exercise, evidence is aggregated per attempt with late deterioration, localisation distinguishes repeated-pattern from transition errors, and the existing diagnosis recommendation feeds the unchanged #362 trial (full-context reassessment and fixed-condition ownership are preserved). |
| #364 | Stable tempo progression with the #362 hold; original target kept separate; advance only on sustained evidence; no repeated tempo reductions or oscillation | `detect_sustained`, `evaluate_acceptance`, `consecutive_tempo_reductions`, `PrecisionMechanism::apply` | **Implemented.** `tempo::TempoProgression` keeps the original target separately from the current practice tempo, starts at a documented achievable tempo only when the baseline warrants it, aggregates only the run at the current tempo, advances one step after sustained success, and never lowers tempo after a poor attempt. At the floor it stops consuming attempts and offers restart or exit. `TrialSession` applies each step at a settled boundary with the configured count-in, keeps the precision hold and metronome fixed, and only reassesses the full context at the original target. |
| #365 | Independent practice-only tolerance and metronome support; reuse the hold boundary and precision mechanisms; cutover review against the legacy controller | `PrecisionRequest`, `MetronomeRequest`, `PrecisionMechanism::project`, `LearningDecision` | **Implemented for the focused cycle.** `support::SupportProgression` moves tolerance and metronome support one dimension at a time, gates tempo until support is back at the intended conditions, restores the original support on competence/cancel, and is integrated into `TrialSession` (`with_support`). The legacy `AdaptiveController`/`PrecisionTracker` remain authoritative outside the focused trial; retiring them is still an owner/process gate, not done here. The manual eighth-to-sixteenth trial is still pending; §7.2 records its protocol and the automated policy evidence. |

The hard constraints confirmed from #357 and the supplied contracts remain:

1. #362 is the precision migration/cutover boundary and the first usable trial.
2. `PrecisionOwnership` has exactly one authority.
3. Policy precision requests are rejected before cutover; the policy itself is
   authority-aware and does not request them under the legacy authority.
4. The legacy tracker is disabled after cutover (no competing authority).
5. The tempo-change hold and context cap are mechanism invariants.
6. Mastery evidence is tagged with the tolerance actually in effect.
7. No slice adds a second controller, scheduler or scorer.

### 7.1 First user trial gate

The supplied #362 contract makes that slice the first usable trial: explicit
opt-in, exactly one owner of execution/tolerance decisions, fixed practice
conditions with the precision hold, reintegration with honest reassessment, and
cancellation restoring settings. #361 supplies the observations and diagnosis
it consumes. #363 (pattern equivalence and transition localisation) and #364
(tempo progression) are progressive extensions and are not a gate for that
trial. #365 performs the cutover review against the legacy controller.

This ordering is confirmed against the supplied contracts. The concrete
opt-in, cancellation-restoration and reassessment flows remain open for the
implementation and owner review; no speculative future capability is a gate.

### 7.2 Manual trial record (#365)

The issue asks for a manual trial of a difficult eighth-to-sixteenth
transition. A manual trial needs a person with a MIDI instrument, headphones or
monitors, and a judgement of feel; it cannot be performed by an automated
implementation agent, and a passing CI step is not a substitute for it.

**Status: not performed.** Real-device audio behaviour therefore remains
unverified. This is an outstanding acceptance item, not a completed one.

**Protocol (for the reviewer performing it):**

1. Pick an exercise or section that moves from eighths to sixteenths, start a
   focused targeted-practice trial, and keep the original target tempo.
2. Play the section. On sustained difficulty record which support changes:
   metronome first (click, then subdivision), then a widened practice-only
   window only for attributable timing errors.
3. After clean repetitions record the reverse order: tighten the window back
   to the intended value, remove extra metronome support, and only then note
   any tempo advance.
4. Return to the full context and record the reassessment verdict under the
   original conditions.
5. Note what was heard and felt at each step: click/subdivision audibility,
   notation alignment, latency, and whether the transition became easier or
   merely slower.

**Automated policy evidence (not the manual trial):** the core test
`eighth_to_sixteenth_transition_runs_support_tempo_and_reassessment` drives
sixteenth-note-density material (60 BPM, 112.5 ms context cap) through the same
focused cycle from a 45 BPM start. It observes metronome support added,
practice window widened 60 → 68 ms, then tightened to 60 ms, extra metronome
removed, tempo advanced 45 → 50 → 55 → 60 BPM, and a full-context reassessment
reported as improved. This verifies the policy sequence; it does not establish
audio latency or how the transition feels to play.

## 8. Coordination with related workstreams

This design is self-contained and requests **no interface changes** from the
related workstreams. The expected boundary for each is:

| Workstream | Expected interface | Coordination status |
| --- | --- | --- |
| #356/#358/#359 (practice execution primitives) | Attempt boundary, tempo application, metronome scheduling, count-in | No change requested: the policy emits `LearningDecision` intent and the existing execution layer applies it |
| #360 (behaviour-preserving scoring extraction) | Canonical `HitResult`/`SessionSummary` values and per-bar evidence | No change requested: observations consume canonical results read-only |
| #347 (timing investigation) | Latency-corrected signed timing errors | No change requested: observations use the errors the canonical engine reports |

If any of those workstreams changes the shape of these interfaces, the mapping
must be reconciled before the relevant slice is implemented; this document does
not claim an agreement that is not recorded elsewhere.

## 9. Missing scoring interfaces

The learning observations are a read-only projection of canonical scoring. The
current engine exposes `HitResult` (`expected_id`, `expected_beat`,
`expected_timestamp_ms`, `observed_ms`, `error_ms`, `window_ms`, `instrument`,
`judgement`) and `SessionSummary` aggregates, which are sufficient for
attempt-level counts, matched timing errors and clean/attributable checks.
`AttemptObservation` and `BarObservation` are assembled by the integration
layer from those results.

The following are **not** exposed today and are proposed for a separate
scoring-engine ticket rather than being expanded into #357:

1. **Bar/measure index per result.** `HitResult` carries `expected_beat` but no
   bar number, so grouping into `BarObservation` requires the exercise meter
   and an integration-side mapping. A scored bar index (or per-bar summary)
   would make the grouping authoritative and shared.
2. **Expected-content signature per bar.** Conservative repeated-pattern
   equivalence needs expected-note identity (instrument, onset subdivision,
   articulation). `HitResult` exposes `expected_id` but not the note content,
   and `BarObservation` carries only counts. #363 closes this in the learning
   layer by deriving the signature from the parsed `Exercise` instead of from
   scoring results; a scored bar index would still be needed for an
   authoritative per-result bar mapping.
3. **Practice-condition metadata.** Tempo, metronome support, practice
   tolerance and context cap are not part of a scoring result; they are
   supplied by the practice execution layer (already represented in
   `PracticeConditions`).
4. **Section/transition boundaries.** Transition diagnosis needs the selected
   bar range and its boundaries; these come from the exercise selection, not
   from scoring.

None of these block the first slices: the integration layer can group by
expected beat, and a bar without a pattern key is conservatively treated as not
equivalent.

## 10. Non-goals in this ticket

- Replacing or deleting `AdaptiveController`.
- Wiring a policy into `web/src/main.rs` or changing user-visible behaviour.
- A DSL, scripting runtime, workflow engine or plugin registry.
- Changing canonical scoring, curriculum, learning paths or persistence.
- Implementing a second production policy.

## 11. Limitations

- Policy parameters are engineering hypotheses, not validated constants.
- The design prototype covers evidence and decisions, not transport timing or
  audio scheduling; those remain with the existing execution layer.
- Repeated-pattern equivalence is exact and conservative, so humanised
  velocities or missing sticking metadata can keep musically similar bars
  apart. Transition diagnosis is descriptive only: it localises an adjoining
  boundary but cannot establish the cause. Late-deterioration detection is a
  bounded heuristic over recorded occurrences, not an endurance measurement.
- Slice contracts #361-#365 were supplied during revision review and are
  recorded in §7; items marked open still need implementation or owner review.
- Headless tests cannot establish hardware latency or real-device behaviour.
