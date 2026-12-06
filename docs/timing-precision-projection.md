# Adaptive timing precision — practice-only projection (issue 209)

Status: implemented behind the existing Adaptive Learning toggle. This is an
independent difficulty dimension layered **on top of** the fixed canonical
scoring engine (`crates/core/src/lib.rs`, scoring version v4). It never
modifies canonical judgements, `SessionSummary`, stars, high scores, mastery,
note association or historical comparisons.

## What it is

A persistent, robust estimate of the player's timing capability that adjusts a
**practice-only Good tolerance** so an improving drummer is progressively
challenged with tighter timing, while beginners are not overwhelmed. It is a
separate projection of the same matched events and the same raw signed timing
errors (milliseconds) the canonical engine already produced.

## Architecture limitation (documented by design)

Canonical matching is fixed: an expected note only ever matches an observed
hit within `DEFAULT_MATCH_MS` (100 ms) of its latency-corrected target. A
projection of the *same* matched events therefore cannot widen the visible
Good window beyond that matched-event ceiling — anything beyond it is already
a canonical Early/Late/Missed and stays exactly that. The adaptive tolerance
is bounded by this ceiling; a truly wider window would require changing
canonical matching, which this issue deliberately does not do (documented
rather than weakened matching).

## Exact calculation

- **Capability estimate**: 75th percentile (`PRECISION_PERCENTILE`) of the
  most recent absolute (latency-corrected) errors from matched in-window hits
  over a bounded rolling history of 32 samples (`PRECISION_SAMPLE_CAPACITY`),
  oldest-first eviction. Trusted only from 8 samples
  (`PRECISION_MIN_SAMPLES`). High percentile + sample minimum keep sparse,
  outlier, missed, wrong and extra events from falsely implying precision.
- **Success fraction**: matched hits inside the current tolerance divided by
  **all expected notes** in the attempt, so true misses, wrong instruments and
  extra hits can never drive widening.
- **Attempt-quality gate**: tolerance movement additionally requires a
  matched-hit fraction ≥ 0.90 (`PRECISION_MIN_MATCHED_FRACTION`), ≥ 2 observed
  attempts (`PRECISION_MIN_ATTEMPTS`) and no tempo change at the boundary.
- **Hysteresis**: the tolerance only moves when the success fraction leaves
  the 80–90 % target band (`PRECISION_LOOSEN_SUCCESS` /
  `PRECISION_TIGHTEN_SUCCESS`), at most one bounded step of 8 ms
  (`PRECISION_STEP_MS`) per **whole-attempt boundary** — never mid-attempt.
- **Context bound**: the tolerance is capped at 45 %
  (`PRECISION_CONTEXT_MARGIN`) of the nearest inter-onset interval between
  adjacent expected candidates on the same instrument, measured in musical
  time with the tempo map (`context_cap_ms`), so 80 BPM sixteenths (187.5 ms
  apart) cap at ≈ 84 ms and denser material tighter; simultaneous
  same-instrument candidates collapse the cap to the floor. Slow sparse
  material never overstates dense-note capability.
- **Tempo-change boundaries**: hold the prior tolerance (subject to the
  safety cap) and reassess on the next comparable attempt.
- **Bounds**: tolerance is clamped to
  `[DEFAULT_PERFECT_MS (20), DEFAULT_MATCH_MS (100)]` ms at all times.

## Storage schema (v1)

`PrecisionState` (in `rudiment_core::precision`), persisted locally inside the
app's versioned settings snapshot:

```json
{
  "schema_version": 1,
  "tolerance_ms": 60.0,
  "recent_abs_errors_ms": [ /* bounded, oldest-first */ ],
  "attempts_observed": 2
}
```

Absent, invalid or legacy data (unknown schema version, non-finite or
out-of-range values) falls back to the cold-start default (the standard 60 ms
practice window) or is clamped into the safe bounds; it is never silently
upgraded into a different schema. Reset returns to the cold start.

## Practice feedback vs fixed assessment

| Aspect | Adaptive practice projection | Canonical scoring (always) |
|---|---|---|
| Judgements of matched in-window hits | Perfect/Good collapse into one visible **Good** within the adaptive tolerance; beyond it, Early/Late by sign | Perfect / Good / Early / Late |
| Missed / extra / wrong instrument | unchanged | unchanged |
| Scores, stars, high scores, mastery | never affected | fixed thresholds, always comparable |
| Tolerance | adapts at attempt boundaries | fixed (`on_time_ms`/`excellent_ms` settings) |

Any future comparison that uses the variable practice tolerance must be
identified as such; canonical accuracy remains fixed and comparable.

Initial thresholds are engineering hypotheses, not evidence-proven constants.
