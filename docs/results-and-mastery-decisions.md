# Results and mastery semantics

This note records the presentation rules changed for issue 313 and the product
questions that deliberately remain open. It does not redefine scoring, stars or
path eligibility.

## What the result view shows now

- **This run** shows the stars and score of the attempt that was just played
  (white for a clean mastery, gold otherwise).
- **Best at N BPM** shows the best saved stars and personal-best score for the
  same exercise *at the same tempo*. Runs at other tempos stay in the saved
  history and in the progress chart, but they are not presented as comparable
  achievements. The "New high score" badge uses the same tempo scope.
- **Timing diagnostics** expose values the scoring engine already records for
  matched hits: the signed average timing error (negative = early, positive =
  late) and the timing spread (standard deviation). They are hidden when no
  matched hit has a timing error. Values are rounded to whole milliseconds and
  are descriptive, not a new score or mastery signal.

Learning-path progress is unchanged: it still uses the best-ever saved result
across history, as documented in [learning-paths.md](learning-paths.md).

## Product decision: conflicting mastery definitions

The application currently uses several distinct ideas that are all called
"mastery" in different places:

1. **Three gold stars** from `performance_rating` (completion) is the learning
   path completion threshold.
2. **White mastery** is a separate clean-performance display flag on top of the
   star level.
3. **Mastery tempo** in the adaptive cycle means a tempo progression decision,
   not an award.
4. The **Mastered** performance award has its own precision thresholds.

These definitions are intentionally left as they are. Reconciling them,
renaming them, or changing gold/white stars, learning-path completion or
eligibility requires an explicit product-owner decision and is out of scope for
this presentation correction.

## Product decision: tempo and input-source qualification

- Stars and scores earned at different tempos are not equivalent evidence of
  difficulty. The result view therefore compares personal bests only at the
  same tempo. This is a presentation scope, not a change to the stored history.
- Learning-path completion continues to use best-ever history across tempos;
  whether it should also be tempo-qualified is a separate product decision.
- Timing diagnostics come from matched hits after latency calibration. They are
  comparable only when the input source and calibration are comparable; a MIDI
  run, a demo/keyboard run and an uncalibrated run should not be read as a
  precise like-for-like measurement. Cross-tempo and cross-input-source
  comparisons are not claims of equivalent difficulty.
- Simulated MIDI or keyboard input does not establish physical hardware latency.
