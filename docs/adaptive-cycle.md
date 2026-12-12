# Adaptive piece-based practice cycle (issue #208)

Engineering defaults implemented in `crates/core/src/adaptive.rs`. They are
inspired by modern structured practice and the slow–fast–slow principle;
they are not scientifically validated thresholds. All decision boundaries
are named constants in that module.

## Separate tempo concepts

- **Progression (mastery) tempo** (`target_bpm`): only a clean full-piece
  pass under the fixed standard advances it (+10 BPM, supported max). It is
  monotonic: a later clean attempt at a reduced practice tempo never lowers
  an already established target. Temporary challenges never grant mastery.
- **Current practice tempo** (`current_bpm`): what is being played now.
- **Challenge tempo**: a temporary tempo above the manageable tempo during
  Acceleration. It is never the progression target.
- **Last manageable tempo** (`manageable_bpm`): the most recent tempo where
  a whole-piece attempt reached at least 80% accuracy without genuinely
  absent notes or wrong-instrument hits. Recovery returns here.

## Phases and transitions

| Phase | Attempt | Outcome | Next |
| --- | --- | --- | --- |
| Assessment / Reassessment | whole piece at progression tempo | clean 100% | mastery: +10 BPM, new Assessment |
| | | 100% with extra/wrong-instrument hits | repeat at same tempo (not clean) |
| | | ≥80%, <100% | Consolidation at same tempo (bounded cycle) |
| | | 4th consecutive ≥80% attempt without progress | factual plateau indication, repeat at same tempo |
| | | <80% | existing % reduction table → Bar practice |
| Bar practice | one bar | pass | next bar; last bar → Consolidation (same tempo). Weak-bar focus starts at the most difficult bar and wraps the whole selection |
| | | fail (missed/wrong instrument) | repeat bar; every 3 failures −5 BPM; at the floor, two full failure groups → bounded recovery to whole-piece practice at the floor |
| Consolidation | whole piece at manageable tempo | bars with failed required hits (missed/unmatched) | bar remediation of only those bars, in original order, at the same tempo; mastering the last one → Consolidation again (issue 233) |
| | | ≥95% and no failed required bar and no wrong-instrument hit | repetition counts and advances toward the target; done at ≥30 s of whole repetitions (min 2 short / 1 long piece, max 6 reps) → Acceleration, or Reassessment after a failed challenge |
| | | ≥95% with a failed required bar | repetition not counted; a recurring weakness is remediated |
| | | 80–<95%, every bar matched (timing-only) | repetition counts (the approved repeat band has no perfection gate) |
| | | every bar met the mastery criteria, ≥80% with wrong-instrument hits (unattributable) | repeat (repetition not counted) |
| | | every bar met the mastery criteria, <80% | Deceleration (−5 BPM); at the supported floor the whole piece repeats — no bar is remediated |
| Acceleration | whole piece at manageable +5·n BPM | clean 100% | challenge steps forward (capped at 3) then Reassessment at the progression target; never mastery |
| | | ≥80%, no defects | another challenge step, capped at 3, then Reassessment at progression target |
| | | <80%, or ≥15-point decline vs previous full-piece attempt, or defects | severe → immediately Consolidation at manageable tempo + pending Reassessment; mild → Deceleration −5 BPM toward manageable |
| Deceleration | whole piece at reduced tempo | ≥80% | Consolidation (recovered) |
| | | <80% | another −5 BPM step; at the supported floor → bar remediation of only this attempt's failed bars (issue 233), or a whole-piece repeat when every bar met the criteria |

Comparable-accuracy comparisons are made only between full-piece attempts;
bar practice and tempo-changing entries clear the reference so unlike
scopes or tempos are never compared. Timing-only misses (Early/Late) lower
accuracy but are never attributed to absent notes; wrong-instrument hits
come from the scorer's explicit counter (no sticking attribution from
ordinary MIDI).

## Count-in / continuity contract

Decisions apply only at existing musical boundaries. Whole-sheet attempts
(Assessment, Consolidation, Acceleration, Deceleration, Reassessment) keep
the configured count-in; unchanged-tempo bar-practice loops stay seamless
(issues #131, #193, #194 preserved in `web/src/main.rs`
`adaptive_count_in_bars`). No idle gaps, clocks or second scheduler were
added.

## UI contract

`AdaptivePhase::label()` supplies the phase word shown by the existing
`.adaptive-status` line; `AdaptiveDecision.explanation` carries the
attempt accuracy, previous and upcoming tempo and improvement facts. No
praise, confetti or modals; transient feedback clears on reset/restart/
exit as before.

### Transition announcement (splash)

Whenever the next attempt keeps the configured count-in, a brief,
centrally positioned factual splash (`.adaptive-splash` over the score
card) shows the upcoming phase and tempo ("Consolidation · 72 BPM") and,
for whole-selection attempts, the completed attempt's accuracy at the
previous tempo plus a comparable improvement in percentage points
("94% accuracy at 72 BPM (+3 pp)"). Guided bar attempts keep the factual
explanation instead of an accuracy figure, so bar and full-piece scopes
stay distinguishable.

- The improvement delta is reported only when the previous full-piece
  attempt ran at the same tempo under the same fixed standard
  (`AdaptiveDecision.improvement_points`); unlike scopes or tempos are
  never compared, and a delta that rounds to zero is omitted.
- The splash exists only while the count-in precedes the upcoming attempt
  (`adaptive_count_in_bars` > 0). Unchanged-tempo repetitions without a
  count-in stay uninterrupted and rely on the status line. The splash
  clears the moment the transport starts running, is paused or the session
  stops, so it never obscures playing notes and never adds playback delay.
- It is non-interactive (`pointer-events: none`), announces through
  `role="status"`, uses restrained typography and shell accent tokens, and
  its opacity entrance is flattened by the global
  `prefers-reduced-motion` rule.
