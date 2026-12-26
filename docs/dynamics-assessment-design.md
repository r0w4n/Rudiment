# Dynamics assessment design note (issue #115)

Assess drum dynamics: MIDI velocity feedback for accents, taps and ghost
notes. This is a separate engine feature (`crates/core/src/dynamics.rs`), not
a catalogue redesign. Issue #565 wires conservative, feedback-only attempt
comparisons into the performance summary; exercises without authored dynamic
intent and ordinary MIDI imports keep their previous behaviour exactly.

## 1. Competitor comparison (public documentation only)

Sources reviewed; behaviour marked **verified** where the public
documentation states it, **inferred** where it does not.

| Product | Verified (public docs) | Inferred / not verified |
| --- | --- | --- |
| [Clone Hero gameplay](https://wiki.clonehero.net/books/clone-hero-manual/page/how-to-play) | Accent and ghost notes earn bonus points when played harder/softer; a timing-correct stroke otherwise remains a hit. Dynamic markings can be disabled (optional feedback, not strict grading). | Exact bonus amounts and internal velocity thresholds are not documented. |
| [Clone Hero modifiers](https://wiki.clonehero.net/books/clone-hero-manual/page/song-modifiers) | "Deadly Dynamics" requires correct velocity to preserve combo (strict mode exists alongside optional bonus scoring). | Threshold values undocumented. |
| [StickWork](https://stickwork.app/) | Advertises per-hit MIDI timing **and** dynamics feedback, including accent/ghost velocity recognition. | Algorithm, calibration and thresholds not published. |
| [EarDrum](https://apps.apple.com/gb/app/ear-drum-practice-rudiments/id6755543411) | Advertises velocity feedback for accents, taps, ghost notes and session velocity charts. | Algorithm unpublished. |
| [Groove Coach](https://groovecoach.app/) | Advertises timing and loudness feedback including accents/ghosts. | Microphone loudness ≠ MIDI velocity; treated as a different input domain. |
| [Melodics support](https://support.melodics.com/en/articles/6777110-using-your-own-electronic-drum-sounds-with-melodics) | Acknowledges velocity/threshold differences may affect scoring. | Individual accent assessment is not confirmed. |
| [Community discussion](https://www.reddit.com/r/CloneHero/comments/10cn0lk) | Corroborates the optional-bonus vs strict-dynamics distinction. | Informal; official documentation above takes precedence. |

No commercial algorithm or threshold is replicated or reverse engineered; no
third-party code was copied. Community thresholds circulating online were not
used as data.

## 2. Verified behaviour vs our inference

- **Verified (documents):** the optional-feedback vs strict-mastery split
  (Clone Hero), and that dynamics feedback is a recognised, shippable feature
  category on real MIDI kits.
- **Our inference (documented here, validated synthetically):** contrast-based
  per-pad assessment with calibrated ranges, generous initial thresholds, and
  an explicit `Unavailable` state. No invented competitor numbers are used.

## 3. Selected algorithm

**Per-pad calibrated contrast (hybrid of calibration and relative contrast).**

1. Raw incoming Note On velocity (1–127) is preserved per matched stroke.
   Velocity 0 is a Note Off and is never a graded stroke.
2. Semantic intent is explicit for built-in exercises via the #113 authoring
   convention: `AUTHORED_ACCENT_VELOCITY` = 110, `AUTHORED_TAP_VELOCITY` = 80,
   `AUTHORED_GHOST_VELOCITY` = 45 (`intent_from_authored_velocity`: ≥ 105
   accent, ≤ 45 ghost, otherwise tap). These are authoring targets, not
   required live input values. Hand sticking, grace notes, articulations and
   playback velocity are never conflated with accent intent.
3. Calibration (per instrument pad, optional sensitivity step): the player
   plays a few soft and loud strokes; `CalibrationBuilder` collects them and
   derives a robust usable range using the 10th/90th percentiles, so stray
   outliers cannot widen a saturated range. Requirements: ≥ 6 samples and a
   spread ≥ 12 velocity units; otherwise the pad is **unavailable**.
4. Each stroke is normalised into its pad's range (0 = softest usable stroke,
   1 = loudest) and compared with documented initial tolerances
   (`DynamicsThresholds::default()`): accent ≥ 0.75, ghost ≤ 0.3, tap band
   0.3–0.9. Outcomes: `Pass`, `AccentTooSoft`, `GhostTooLoud`, `TapTooLoud`,
   `TapTooSoft`, `NotAssessed`, `Unavailable`.
5. Fallbacks: no calibration / too few samples / collapsed range / saturation
   → `Unavailable` (never penalised). No normal (tap) strokes in an exercise
   is not required for accent/ghost assessment because bands are absolute
   within the calibrated range, not relative to a live moving baseline. No
   future strokes are used; there is no moving baseline to reward consistently
   incorrect playing.

### Issue #565 attempt-summary integration

The original `assess` API above remains available for callers that own a
`PadCalibration`. The product's attempt-summary path uses the newer
`assess_attempt` API and does not ask for a separate calibration step:

1. Only catalogue-authored expected `accent` and `grace` flags are eligible.
   Parsed MIDI velocity-derived flags are not treated as authored intent.
2. Each scorer result is joined to its expected hit and one observed MIDI
   event by exact event time and instrument. If either side is ambiguous, the
   velocity is not used. Array order is never an association.
3. A pad is identified by observed instrument, MIDI channel and raw note.
   Each marked group is compared only with matched tap strokes on that same
   pad. Missed and extra hits never supply velocity evidence.
4. A comparison needs at least two matched marked strokes, two matched taps,
   and six total matched pad strokes. The attempt's robust 10th-to-90th
   percentile range must span at least 12 velocity units. Otherwise its result
   is `Unavailable`, not a flat-playing verdict.
5. With usable evidence, the median marked-to-tap difference is normalised to
   that pad's observed range. A difference of at least 0.15 is clear contrast
   in the intended direction; a value inside ±0.15 is reported as close. These
   are relative contrast thresholds, not absolute MIDI velocity targets.
6. Feedback is automatic but informational only: it is shown in the completed
   performance summary, never changes timing judgements, score, stars,
   progression or Coach decisions. Demo input, unsupported evidence, and
   unmarked imports produce no line.

## 4. Alternatives considered and rejected

- **Fixed absolute thresholds** (e.g. "accent ≥ 105"): breaks on pads or
  players with compressed input curves; punishes players who cannot reach
  high velocities. Rejected as the primary path; the authored velocity
  convention remains only for intent, not grading.
- **Live relative contrast against recent strokes**: rewards contrast but a
  moving baseline lets uniformly hard (or soft) playing redefine "correct",
  and needs future buffering or lookahead for real-time feedback. Rejected.
- **Per-instrument fixed bands**: better than global fixed thresholds but
  still ignores individual pad sensitivity curves. Superseded by calibration,
  which is per-instrument *and* per-player.

## 5. Scoring semantics (weighting, denominator, disabled/unavailable)

- Timing/instrument scoring (`scoring v4`) is untouched. A timing-correct
  wrong-dynamic stroke is **not** a timing miss; a missed/wrong-instrument
  stroke never receives a dynamics pass.
- Dynamics denominator: only strokes with a graded intent whose pad is
  calibrated. `Unspecified` and `NotAssessed` are excluded, so unmarked
  exercises and imports score exactly as before (`accuracy = None`).
- `Unavailable` is explicit, never folded into accuracy, and never blocks
  timing practice; it can also be disabled entirely (opt-in only).
- **Strict mastery** (`DynamicsSessionResult::meets_strict_mastery`): every
  graded stroke passed and at least one was graded. Timing-perfect but
  dynamically incorrect performances therefore do not earn full mastery while
  strict dynamics are active; accuracy is also available for weighted
  reporting (passed / (passed + failed)).
- **Adaptive integration (not wired in this change):** when wired into
  `AdaptiveAttempt`, a strict dynamics failure must count as a repeat reason
  that is *explained* ("dynamics: accents too soft"), and a dynamics-only
  failure must not trigger endless tempo reductions — slower tempo does not
  fix contrast. Historical high scores are not silently mixed: dynamics
  results carry `dynamics-v1` and sessions without dynamics data keep the
  previous semantics.

## 6. Notation and feedback mapping

- Accents engrave `>` above/below the notehead; ghost notes engrave
  parenthesised noteheads (VexFlow supports both). Highway shows an
  equivalent non-colour marking (outline/size/shape plus text symbol) so the
  feedback does not rely on colour alone. Notation/highway rendering is a
  follow-up integration into the existing presentation boundary.
- Per-hit feedback names the failure ("accent too soft", "ghost too loud")
  and the session summary reports dynamics accuracy and optionally velocity
  distribution, on the existing readable tablet layout.

## 7. Validation

- Unit tests (16) in `crates/core/src/dynamics.rs` cover: clear accents,
  taps and ghosts pass; flattened velocities and swapped intent fail;
  uniform full-force playing cannot pass a mixed accent/ghost exercise;
  lower overall force with equivalent calibrated contrast passes; outlier
  trimming; constant velocity, insufficient samples, saturation and
  note-on-zero handling; uncalibrated pads → `Unavailable`; unmarked strokes
  excluded from the denominator; multiple/simultaneous pads calibrate
  independently.
- These are synthetic unit tests. **No real hardware testing was performed
  in this change** — see §8.

## 8. Manual real-kit validation instructions (not yet performed)

On an Alesis Turbo (and a second supported kit, e.g. a Roland TD-series, if
available) once the UI integration lands:

1. **Calibration:** play ~8 gentle taps then ~8 firm strokes on the snare;
   confirm the calibration completes and can be reset, persists across a
   reload, and is separate from latency calibration.
2. **Soft taps:** play a tap exercise deliberately quietly; expect taps to
   pass after calibration at that force level.
3. **Deliberate accents:** accent every group head; expect accents to pass
   and too-soft accents to report "accent too soft" without timing misses.
4. **Ghost notes:** ghost between taps; expect "ghost too loud" for full
   strokes on ghost positions only.
5. **Sensitivity settings:** raise and lower the kit's pad sensitivity and
   re-run calibration; dynamics must remain usable or explicitly report
   unavailable — never silently penalise.
6. **Rapid patterns:** play the accent/ghost control exercise at speed and
   confirm feedback latency stays imperceptible and does not disturb timing
   scoring.
7. Compare a calibration pass against a deliberately flattened-velocity pass
   on the same exercise; only the calibrated contrast pass should achieve
   strict mastery.
