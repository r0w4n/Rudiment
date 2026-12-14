# Focused repetition trial (#362)

The first user-trial slice of adaptive learning: accept an evidence-backed
diagnosis, practise the weak contiguous section under frozen conditions,
demonstrate sustained competence, return to the full context and reassess.

## Practical user-trial scenario

Exercise: a four-bar rudiment with a persistent weak middle bar (bars 2-3).
Tempo 60 BPM, metronome click, practice tolerance 60 ms.

1. After a settled full-exercise attempt, the diagnosis prompt recommends bars
   2-3 (one surrounding context bar on each side).
2. The learner presses **Start focused practice**. The trial remembers the
   original selection (all bars), loops and tolerance, sets the selection to the
   recommended range, holds the practice tolerance and starts the first pass
   through the shared execution start (honouring the configured count-in).
3. The first settled pass is familiarisation. Each later settled pass updates
   the clean streak: three consecutive comparable clean passes at >= 95% show
   competence. Misses, extra or wrong-instrument hits reset the streak; only
   attempts that actually performed the focused range count.
4. At each settled boundary the next trial pass starts automatically. With
   count-in off the next pass is adopted by the still-running transport at the
   musical boundary (the same pre-boundary handoff adaptive practice uses, with
   the outgoing attempt's scoring ledger draining on the successor), so repeats
   are gapless and no boundary-tail note is lost. With count-in on it is the
   configured explicit count-in. There is no manual Start between repetitions.
5. On competence the original selection, loops and tolerance are restored, the
   hold is released, and the full exercise is started again for reassessment.
6. Reassessment only consumes a comparable attempt that performed the original
   context under the original conditions. It reports improved, similar or still
   difficult against the pre-trial baseline. The learner can then retry the
   focused section, reassess again or exit. There is no automatic loop back into
   focused practice.
7. Exiting (or enabling adaptive mode) restores the original selection, loops
   and tolerance and clears the trial. Only one controller owns execution or
   tolerance at a time.

## Remaining limitations

- With count-in off the transport is continuous; a configured count-in is an
  explicit stop-and-count between passes, not a gapless transition.
- After competence is detected from a drained attempt, the seamless placeholder
  that already started the next focused pass plays one more focused pass before
  the reassessment adopts its boundary. This is intentional (the decision
  cannot rewrite a pass already scheduled) but costs one pass.
- The trial is an opt-in prompt-driven cycle in ordinary practice, not a
  replacement adaptive mode. The existing adaptive controller remains
  authoritative for adaptive sessions.
- Reassessment is one attempt; it is not repeated automatically.
- Acceptance criteria (one familiarisation pass, three clean passes, 95%) are
  engineering defaults, not validated constants.
- No real-device MIDI/audio validation is recorded here. Browser, accessibility
  and performance suites run in PR CI.
