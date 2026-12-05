# Adaptive piece-based practice cycle (issue #208)

Engineering defaults implemented in `crates/core/src/adaptive.rs`. They are
inspired by modern structured practice and the slow–fast–slow principle;
they are not scientifically validated thresholds. All decision boundaries
are named constants in that module.

## Separate tempo concepts

- **Progression (mastery) tempo** (`target_bpm`): only a clean full-piece
  pass under the fixed standard advances it (+10 BPM, supported max).
  Temporary challenges never grant mastery.
- **Current practice tempo** (`current_bpm`): what is being played now.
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
| Bar practice | one bar | pass | next bar; last bar → Consolidation (same tempo) |
| | | fail (missed/wrong instrument) | repeat bar; every 3 failures −5 BPM |
| Consolidation | whole piece at manageable tempo | ≥80%, no genuine defects | repetition counts; done at ≥30 s of whole repetitions (min 2 short / 1 long piece, max 6 reps) → Acceleration, or Reassessment after a failed challenge |
| | | ≥80% with missed notes/wrong instruments | repeat (repetition not counted) |
| | | <80% | Deceleration (−5 BPM) |
| Acceleration | whole piece at manageable +5·n BPM | clean 100% | mastery: +10 BPM from the passed tempo |
| | | ≥80%, no defects | another challenge step, capped at 3, then Reassessment at progression target |
| | | <80%, or ≥15-point decline vs previous full-piece attempt, or defects | severe → immediately Consolidation at manageable tempo + pending Reassessment; mild → Deceleration −5 BPM toward manageable |
| Deceleration | whole piece at reduced tempo | ≥80% | Consolidation (recovered) |
| | | <80% | another −5 BPM step; at the supported floor → Bar practice |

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
