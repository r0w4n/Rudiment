//! Adaptive timing-precision projection (issue 209).
//!
//! This module is a **practice-only projection** layered on top of the fixed,
//! canonical scoring engine. It never reassigns matches, never masks misses,
//! and never mutates the canonical [`crate::SessionSummary`] used by
//! progression, stars, high scores or historical comparison. It is a separate
//! projection of the same matched events and the same raw signed timing
//! errors (milliseconds) that the authoritative v4 engine already produced.
//!
//! ## Architecture limitation (documented, by design)
//!
//! Canonical matching is fixed: an expected note is only ever matched to an
//! observed hit within [`crate::DEFAULT_MATCH_MS`] of its (latency-corrected)
//! target. A practice projection of the *same* matched events therefore cannot
//! widen the visible Good window beyond that matched-event ceiling. The
//! adaptive tolerance is bounded by `PRECISION_MAX_TOLERANCE_MS` (the standard
//! match window). Anything beyond it is already a canonical Early/Late/Missed
//! and stays exactly that in the projection.
//!
//! ## Estimates and defaults (engineering hypotheses, not proven constants)
//!
//! * Capability estimate: 75th percentile of the most recent absolute
//!   (latency-corrected) timing errors from matched in-window hits, over a
//!   bounded rolling history. A high percentile is robust against sparse
//!   outliers; the bounded history keeps the estimate local.
//! * Success fraction: matched hits inside the current tolerance divided by
//!   **all expected notes** in the attempt, so true misses, wrong instruments
//!   and extra hits prevent the tolerance from widening (they can never
//!   "imply precision").
//! * Hysteresis: the tolerance only moves when the success fraction leaves the
//!   80–90% target band, and then by at most one bounded step per
//!   **whole-attempt boundary**. No change ever happens mid-attempt.
//! * Context bound: the tolerance is capped below half the nearest inter-onset
//!   interval between adjacent expected candidates on the same instrument
//!   (with margin), so dense sixteenth-note material keeps a safe, unambiguous
//!   window while slow sparse notes cannot overstate dense-note capability.
//! * Tempo-change boundaries hold the prior tolerance (subject to the safety
//!   context cap) and are reassessed on the next comparable attempt.
//!
//! ## Storage schema (v1)
//!
//! [`PrecisionState`] is a small, versioned, locally persisted JSON document.
//! Absent, invalid or legacy data falls back to the cold-start default; it is
//! never silently upgraded into a different schema.

use crate::{
    DEFAULT_GOOD_MS, DEFAULT_MATCH_MS, DEFAULT_PERFECT_MS, ExpectedHit, Instrument, Judgement,
    ScoringConfig, TempoChange, elapsed_ms_at_beat,
};
use serde::{Deserialize, Serialize};

/// Current storage schema version for [`PrecisionState`].
pub const PRECISION_SCHEMA_VERSION: u32 = 1;

/// Practice-only tolerance floor: the canonical Perfect window. The visible
/// combined Good category can never become stricter than Perfect itself.
pub const PRECISION_MIN_TOLERANCE_MS: f64 = DEFAULT_PERFECT_MS;

/// Practice-only tolerance ceiling: the canonical matched-event window. The
/// matching architecture projects only over already-matched events, so a
/// wider visible window is impossible without changing canonical matching.
pub const PRECISION_MAX_TOLERANCE_MS: f64 = DEFAULT_MATCH_MS;

/// Bounded per-attempt tolerance step (hysteresis, gradual adaptation).
pub const PRECISION_STEP_MS: f64 = 8.0;

/// Success fraction above which the practice window is too easy and may
/// tighten (towards the estimated capability).
pub const PRECISION_TIGHTEN_SUCCESS: f64 = 0.90;

/// Success fraction below which the practice window is frustrating and may
/// loosen (only when the attempt was otherwise cleanly matched).
pub const PRECISION_LOOSEN_SUCCESS: f64 = 0.80;

/// Canonical matched-hit fraction required before the tolerance may move in
/// either direction, so misses and wrong instruments never drive adaptation.
pub const PRECISION_MIN_MATCHED_FRACTION: f64 = 0.90;

/// Rolling percentile of recent absolute errors used as the capability estimate.
pub const PRECISION_PERCENTILE: f64 = 0.75;

/// Minimum matched-error samples before the estimate is trusted.
pub const PRECISION_MIN_SAMPLES: usize = 8;

/// Bounded rolling history length for the error distribution.
pub const PRECISION_SAMPLE_CAPACITY: usize = 32;

/// Minimum completed attempts before any tolerance movement.
pub const PRECISION_MIN_ATTEMPTS: u32 = 2;

/// Safety margin on the nearest same-instrument inter-onset interval: the
/// tolerance is capped at 45% of the nearest relevant interval ("less than
/// half, with margin").
pub const PRECISION_CONTEXT_MARGIN: f64 = 0.45;

/// Versioned, locally persisted adaptive-precision state (schema v1).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PrecisionState {
    pub schema_version: u32,
    /// Current practice-only Good tolerance in milliseconds.
    pub tolerance_ms: f64,
    /// Bounded rolling history of recent absolute errors (ms) from matched
    /// in-window hits, oldest first.
    #[serde(default)]
    pub recent_abs_errors_ms: Vec<f64>,
    /// Completed attempts observed since the state was (re)initialised.
    #[serde(default)]
    pub attempts_observed: u32,
}

impl Default for PrecisionState {
    fn default() -> Self {
        Self {
            schema_version: PRECISION_SCHEMA_VERSION,
            // Cold start: the current standard practice Good window.
            tolerance_ms: DEFAULT_GOOD_MS,
            recent_abs_errors_ms: Vec::new(),
            attempts_observed: 0,
        }
    }
}

impl PrecisionState {
    /// Validates and normalises loaded (possibly absent/invalid/legacy) state.
    /// Unknown or older schema versions reset to the cold-start default; a
    /// v1 payload with out-of-range numbers is clamped into the safe bounds.
    pub fn normalized(self) -> Self {
        if self.schema_version != PRECISION_SCHEMA_VERSION {
            return Self::default();
        }
        let mut normalized = self;
        if !normalized.tolerance_ms.is_finite() {
            normalized.tolerance_ms = DEFAULT_GOOD_MS;
        }
        normalized.tolerance_ms = normalized
            .tolerance_ms
            .clamp(PRECISION_MIN_TOLERANCE_MS, PRECISION_MAX_TOLERANCE_MS);
        normalized.recent_abs_errors_ms = normalized
            .recent_abs_errors_ms
            .into_iter()
            .filter(|value| value.is_finite() && *value >= 0.0)
            .collect::<Vec<_>>();
        // Keep insertion order: the history is oldest-first and the bounded
        // trim in `note_attempt` must evict the oldest samples, not the
        // smallest ones.
        if normalized.recent_abs_errors_ms.len() > PRECISION_SAMPLE_CAPACITY {
            let keep = normalized.recent_abs_errors_ms.len() - PRECISION_SAMPLE_CAPACITY;
            normalized.recent_abs_errors_ms.drain(0..keep);
        }
        normalized
    }
}

/// One completed attempt, evaluated only at its whole-attempt boundary.
#[derive(Debug, Clone, Copy)]
pub struct PrecisionAttempt<'a> {
    /// Signed, latency-corrected timing errors (ms) of the attempt's
    /// canonically matched, in-window hits (correct instrument only).
    pub matched_errors_ms: &'a [f64],
    /// Total expected notes in the attempt (the success-fraction denominator).
    pub expected: usize,
    /// True when the attempt crossed a tempo-change boundary.
    pub tempo_changed: bool,
    /// Pre-computed context cap for this attempt's material (see
    /// [`context_cap_ms`]); the caller decides whether the attempt's own
    /// tempo/subdivision data is comparable.
    pub context_cap_ms: f64,
}

/// The result of applying one completed attempt at its boundary.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PrecisionOutcome {
    pub tolerance_ms: f64,
    /// How the tolerance moved at this boundary.
    pub movement: PrecisionMovement,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrecisionMovement {
    Unchanged,
    Tightened,
    Loosened,
}

/// Maintains the persistent timing-capability estimate and the practice-only
/// tolerance. All mutation happens through [`PrecisionTracker::note_attempt`]
/// at whole-attempt boundaries; projection within an attempt is read-only.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PrecisionTracker {
    state: PrecisionState,
}

impl PrecisionTracker {
    /// Cold start: the standard practice window, empty history.
    pub fn new() -> Self {
        Self::default()
    }

    /// Restore from persisted (possibly absent/invalid/legacy) state.
    pub fn from_state(state: PrecisionState) -> Self {
        Self {
            state: state.normalized(),
        }
    }

    pub fn state(&self) -> &PrecisionState {
        &self.state
    }

    /// Current practice-only Good tolerance (ms).
    pub fn tolerance_ms(&self) -> f64 {
        self.state.tolerance_ms
    }

    /// Robust capability estimate from the bounded recent history, clamped
    /// into the safe bounds. `None` while the sample minimum is not met.
    pub fn capability_estimate_ms(&self) -> Option<f64> {
        let samples = &self.state.recent_abs_errors_ms;
        if samples.len() < PRECISION_MIN_SAMPLES {
            return None;
        }
        let mut sorted = samples.clone();
        sorted.sort_by(f64::total_cmp);
        let rank = (PRECISION_PERCENTILE * (sorted.len() as f64 - 1.0)).round() as usize;
        Some(sorted[rank].clamp(PRECISION_MIN_TOLERANCE_MS, PRECISION_MAX_TOLERANCE_MS))
    }

    /// Consume one completed attempt at its whole-attempt boundary.
    pub fn note_attempt(&mut self, attempt: PrecisionAttempt<'_>) -> PrecisionOutcome {
        let expected = attempt.expected.max(1);
        let matched = attempt.matched_errors_ms.len();
        let mut in_window = 0usize;
        for error in attempt.matched_errors_ms {
            if error.is_finite() {
                let magnitude = error.abs().min(PRECISION_MAX_TOLERANCE_MS);
                self.state.recent_abs_errors_ms.push(magnitude);
                if magnitude <= self.state.tolerance_ms {
                    in_window += 1;
                }
            }
        }
        while self.state.recent_abs_errors_ms.len() > PRECISION_SAMPLE_CAPACITY {
            self.state.recent_abs_errors_ms.remove(0);
        }
        self.state.attempts_observed = self.state.attempts_observed.saturating_add(1);

        let previous = self.state.tolerance_ms;
        let success = in_window as f64 / expected as f64;
        let matched_fraction = matched as f64 / expected as f64;

        // Safety cap first: dense material keeps an unambiguous window.
        let cap = attempt
            .context_cap_ms
            .clamp(PRECISION_MIN_TOLERANCE_MS, PRECISION_MAX_TOLERANCE_MS);
        let mut tolerance = self.state.tolerance_ms.min(cap);

        let capable = self.capability_estimate_ms();
        let adaptable = !attempt.tempo_changed
            && self.state.attempts_observed >= PRECISION_MIN_ATTEMPTS
            && self.capability_estimate_ms().is_some()
            && matched_fraction >= PRECISION_MIN_MATCHED_FRACTION;

        if adaptable && let Some(estimate) = capable {
            let suggested = estimate.min(cap);
            let mut movement = PrecisionMovement::Unchanged;
            if success >= PRECISION_TIGHTEN_SUCCESS && tolerance > suggested + f64::EPSILON {
                movement = PrecisionMovement::Tightened;
                tolerance = (tolerance - PRECISION_STEP_MS).max(suggested);
            } else if success < PRECISION_LOOSEN_SUCCESS && tolerance < suggested - f64::EPSILON {
                // Loosening is gated on cleanly matched attempts: true misses
                // or wrong instruments must never widen the window.
                movement = PrecisionMovement::Loosened;
                tolerance = (tolerance + PRECISION_STEP_MS).min(suggested).min(cap);
            }
            tolerance = tolerance.clamp(PRECISION_MIN_TOLERANCE_MS, cap);
            if movement != PrecisionMovement::Unchanged {
                self.state.tolerance_ms = tolerance;
                return PrecisionOutcome {
                    tolerance_ms: tolerance,
                    movement,
                };
            }
        }

        self.state.tolerance_ms = tolerance;
        PrecisionOutcome {
            tolerance_ms: tolerance,
            movement: if tolerance < previous {
                PrecisionMovement::Tightened
            } else if tolerance > previous {
                PrecisionMovement::Loosened
            } else {
                PrecisionMovement::Unchanged
            },
        }
    }

    /// Reset to the cold-start default (e.g. on invalid state or explicit reset).
    pub fn reset(&mut self) {
        self.state = PrecisionState::default();
    }
}

/// Practice-only projection of one canonical judgement.
///
/// Matched in-window hits (|error| <= the canonical match window) collapse
/// Perfect/Good (and OnTime, the v1 compatibility alias) into a **single
/// visible Good** whenever the error is inside the current adaptive
/// tolerance; matched errors beyond the tolerance become Early/Late by sign.
/// Early/Late semantics and unmatched/missed/extra/wrong-instrument results
/// are unchanged. Canonical judgements and scores are never modified.
pub fn project_judgement(
    canonical: Judgement,
    error_ms: f64,
    tolerance_ms: f64,
    match_ms: f64,
) -> Judgement {
    let matched_in_window = error_ms.is_finite() && error_ms.abs() <= match_ms;
    if !matched_in_window {
        return canonical;
    }
    match canonical {
        Judgement::Perfect
        | Judgement::Good
        | Judgement::OnTime
        | Judgement::Early
        | Judgement::Late => {
            if error_ms.abs() <= tolerance_ms {
                Judgement::Good
            } else if error_ms < 0.0 {
                Judgement::Early
            } else {
                Judgement::Late
            }
        }
        Judgement::Missed | Judgement::Extra | Judgement::WrongInstrument => canonical,
    }
}

/// Safe, context-aware tolerance cap for an exercise at a tempo.
///
/// Considers adjacent expected candidates on the **same instrument** (the
/// candidates the matcher must disambiguate), measured in musical time with
/// the tempo map so variable subdivisions and tempo changes are respected.
/// The cap is 45% of the nearest relevant interval with margin, clamped into
/// the global safe bounds. With no same-instrument neighbours it stays at the
/// matched-event ceiling. Simultaneous same-instrument candidates collapse
/// the cap to the floor, which keeps the practice window at its safest.
pub fn context_cap_ms(hits: &[ExpectedHit], bpm: f64, tempo_map: &[TempoChange]) -> f64 {
    let _ = Instrument::Snare;
    let mut intervals: Vec<f64> = Vec::new();
    for (idx, hit) in hits.iter().enumerate() {
        let current = elapsed_ms_at_beat(hit.beat, bpm, tempo_map);
        for (peer_idx, peer) in hits.iter().enumerate() {
            if peer_idx == idx || peer.instrument != hit.instrument {
                continue;
            }
            let peer_ms = elapsed_ms_at_beat(peer.beat, bpm, tempo_map);
            let distance = (peer_ms - current).abs();
            if distance.is_finite() {
                // Simultaneous same-instrument candidates (distance 0) are a
                // real ambiguity constraint and collapse the cap to the floor.
                intervals.push(distance);
            }
        }
    }
    let nearest = intervals.into_iter().fold(f64::INFINITY, f64::min);
    if nearest.is_finite() {
        (PRECISION_CONTEXT_MARGIN * nearest)
            .clamp(PRECISION_MIN_TOLERANCE_MS, PRECISION_MAX_TOLERANCE_MS)
    } else {
        PRECISION_MAX_TOLERANCE_MS
    }
}

/// Convenience: the canonical match window for projection callers.
pub fn canonical_match_ms(config: ScoringConfig) -> f64 {
    config.boundaries().2
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Hand, ScoringConfig};

    fn scoring() -> ScoringConfig {
        ScoringConfig::default()
    }

    fn attempt<'a>(errors: &'a [f64], expected: usize) -> PrecisionAttempt<'a> {
        PrecisionAttempt {
            matched_errors_ms: errors,
            expected,
            tempo_changed: false,
            context_cap_ms: PRECISION_MAX_TOLERANCE_MS,
        }
    }

    fn hits(beats: &[f64], instrument: Instrument) -> Vec<ExpectedHit> {
        beats
            .iter()
            .enumerate()
            .map(|(idx, beat)| ExpectedHit {
                id: format!("hit-{idx}"),
                tick: (*beat * 480.0) as u64,
                beat: *beat,
                notation_beat: *beat,
                raw_duration_ticks: None,
                notation_duration_beats: 0.25,
                instrument,
                articulation: crate::Articulation::default(),
                velocity: 100,
                accent: false,
                grace: false,
                hand: Hand::Unknown,
                channel: 0,
                note: 38,
            })
            .collect()
    }

    #[test]
    fn canonical_scoring_is_untouched_by_adaptive_state() {
        let config = scoring();
        let mut adaptive = PrecisionTracker::new();
        // Identical sessions classify identically whether or not an adaptive
        // tracker exists alongside them; canonical scoring is never consulted
        // against adaptive state.
        let expected = hits(&[0.0, 1.0], Instrument::Snare);
        let observed = vec![
            crate::ObservedHit {
                timestamp_ms: 45.0,
                instrument: Instrument::Snare,
                articulation: crate::Articulation::default(),
                velocity: 100,
                source: crate::InputSource::Demo,
                raw_note: Some(38),
                raw_channel: Some(0),
            },
            crate::ObservedHit {
                timestamp_ms: 1045.0,
                instrument: Instrument::Snare,
                articulation: crate::Articulation::default(),
                velocity: 100,
                source: crate::InputSource::Demo,
                raw_note: Some(38),
                raw_channel: Some(0),
            },
        ];
        let baseline = crate::score_session(&expected, &observed, 60.0, 0.0, 0.0);
        adaptive.note_attempt(attempt(&[45.0, 45.0], 2));
        adaptive.note_attempt(attempt(&[45.0, 45.0], 2));
        let with_adaptive = crate::score_session(&expected, &observed, 60.0, 0.0, 0.0);
        assert_eq!(baseline, with_adaptive);
        assert_eq!(baseline.results[0].judgement, config.classify(45.0));
        assert_eq!(baseline.results[0].note_score, config.note_score(45.0));
    }

    #[test]
    fn projection_combines_perfect_and_good_into_single_visible_good() {
        let match_ms = canonical_match_ms(scoring());
        // Combined Good inside the (standard 60 ms) tolerance:
        for error in [-20.0, 20.0, 45.0, -60.0, 60.0] {
            assert_eq!(
                project_judgement(config_judgement(error), error, 60.0, match_ms),
                Judgement::Good,
                "{error} ms must project to the combined Good"
            );
        }
        // Widened tolerance lifts canonical Early/Late (60-100 ms) into Good.
        assert_eq!(
            project_judgement(Judgement::Late, 80.0, 100.0, match_ms),
            Judgement::Good
        );
        assert_eq!(
            project_judgement(Judgement::Early, -80.0, 100.0, match_ms),
            Judgement::Good
        );
        // Narrowed tolerance pushes canonical Good beyond tolerance to Early/Late.
        assert_eq!(
            project_judgement(Judgement::Good, 50.0, 30.0, match_ms),
            Judgement::Late
        );
        assert_eq!(
            project_judgement(Judgement::Good, -50.0, 30.0, match_ms),
            Judgement::Early
        );
        // Unmatched / missed / extra / wrong stay canonical.
        assert_eq!(
            project_judgement(Judgement::Missed, 0.0, 60.0, match_ms),
            Judgement::Missed
        );
        assert_eq!(
            project_judgement(Judgement::Extra, 0.0, 60.0, match_ms),
            Judgement::Extra
        );
        assert_eq!(
            project_judgement(Judgement::WrongInstrument, 0.0, 60.0, match_ms),
            Judgement::WrongInstrument
        );
        // Beyond the matched window nothing is re-labelled.
        assert_eq!(
            project_judgement(Judgement::Missed, 130.0, 100.0, match_ms),
            Judgement::Missed
        );
    }

    fn config_judgement(error: f64) -> Judgement {
        scoring().classify(error)
    }

    #[test]
    fn cold_start_holds_standard_window_until_samples_accumulate() {
        let mut tracker = PrecisionTracker::new();
        let errors = [10.0f64; 3];
        // Fewer samples than the minimum: even a strong attempt holds.
        let outcome = tracker.note_attempt(attempt(&errors, 3));
        assert_eq!(outcome.tolerance_ms, DEFAULT_GOOD_MS);
        assert_eq!(outcome.movement, PrecisionMovement::Unchanged);
        // Two attempts is enough for the attempt gate but still short of the
        // 8-sample minimum (6 samples): the cold start still holds.
        let outcome = tracker.note_attempt(attempt(&errors, 3));
        assert_eq!(outcome.tolerance_ms, DEFAULT_GOOD_MS);
        assert_eq!(outcome.movement, PrecisionMovement::Unchanged);
        // From the third attempt the estimate exists and adaptation begins.
        let outcome = tracker.note_attempt(attempt(&errors, 3));
        assert_eq!(outcome.tolerance_ms, DEFAULT_GOOD_MS - PRECISION_STEP_MS);
        assert_eq!(outcome.movement, PrecisionMovement::Tightened);
    }

    #[test]
    fn sustained_success_tightens_gradually_one_step_per_attempt() {
        let mut tracker = PrecisionTracker::new();
        let errors = [25.0f64; 8];
        tracker.note_attempt(attempt(&errors, 8));
        // Estimate (75th pct = 25 ms) is well below the 60 ms window and every
        // hit is in-window: gradual tightening, at most one step per attempt,
        // beginning once the attempt and sample gates are both met.
        let first = tracker.note_attempt(attempt(&errors, 8));
        assert_eq!(first.tolerance_ms, DEFAULT_GOOD_MS - PRECISION_STEP_MS);
        assert_eq!(first.movement, PrecisionMovement::Tightened);
        let second = tracker.note_attempt(attempt(&errors, 8));
        assert_eq!(
            second.tolerance_ms,
            DEFAULT_GOOD_MS - 2.0 * PRECISION_STEP_MS
        );
        // It must never pass the capability estimate.
        assert!(tracker.tolerance_ms() >= 25.0 - f64::EPSILON);
    }

    #[test]
    fn struggling_player_loosens_only_when_attempts_were_cleanly_matched() {
        let mut tracker = PrecisionTracker::new();
        let clean_struggles = [70.0f64; 8];
        tracker.note_attempt(attempt(&clean_struggles, 8));
        // Both gates are met from the second attempt: loosening begins there.
        let outcome = tracker.note_attempt(attempt(&clean_struggles, 8));
        assert_eq!(outcome.movement, PrecisionMovement::Loosened);
        assert_eq!(outcome.tolerance_ms, DEFAULT_GOOD_MS + PRECISION_STEP_MS);
        assert!(outcome.tolerance_ms <= PRECISION_MAX_TOLERANCE_MS);
        // Loosening converges to the estimated capability, never beyond it.
        let later = tracker.note_attempt(attempt(&clean_struggles, 8));
        assert!(later.tolerance_ms <= 70.0 + f64::EPSILON);
    }

    #[test]
    fn missed_notes_and_wrong_instruments_never_widen_the_window() {
        let mut tracker = PrecisionTracker::new();
        // Only 4 of 16 expected notes matched: the attempt is not cleanly
        // matched, so a low in-window fraction must not loosen the window.
        let errors = [30.0f64; 4];
        tracker.note_attempt(attempt(&errors, 16));
        tracker.note_attempt(attempt(&errors, 16));
        let outcome = tracker.note_attempt(attempt(&errors, 16));
        assert_eq!(outcome.tolerance_ms, DEFAULT_GOOD_MS);
        assert_eq!(outcome.movement, PrecisionMovement::Unchanged);
    }

    #[test]
    fn tempo_change_boundary_holds_the_prior_tolerance() {
        let mut tracker = PrecisionTracker::new();
        let tight = [25.0f64; 8];
        tracker.note_attempt(attempt(&tight, 8));
        tracker.note_attempt(attempt(&tight, 8));
        tracker.note_attempt(attempt(&tight, 8));
        let tightened = tracker.tolerance_ms();
        let mut held = attempt(&tight, 8);
        held.tempo_changed = true;
        let outcome = tracker.note_attempt(held);
        assert_eq!(
            outcome.tolerance_ms, tightened,
            "tempo-change boundaries hold"
        );
        assert_eq!(outcome.movement, PrecisionMovement::Unchanged);
    }

    #[test]
    fn dense_context_caps_the_tolerance_below_half_nearest_interval() {
        // 80 BPM sixteenths: 187.5 ms apart -> cap 45% = 84.375 ms.
        let sixteenths = hits(
            &(0..16)
                .map(|step| f64::from(step) * 0.25)
                .collect::<Vec<_>>(),
            Instrument::Snare,
        );
        let cap = context_cap_ms(&sixteenths, 80.0, &[]);
        assert!((cap - 84.375).abs() < 1e-9);
        assert!(cap < 0.5 * 187.5);
        // A slower quarter-note groove keeps the full matched ceiling.
        let quarters = hits(
            &(0..4).map(f64::from).collect::<Vec<_>>(),
            Instrument::Snare,
        );
        assert_eq!(
            context_cap_ms(&quarters, 60.0, &[]),
            PRECISION_MAX_TOLERANCE_MS
        );
        // Simultaneous same-instrument candidates collapse to the safe floor.
        let simultaneous = hits(&[0.0, 0.0], Instrument::Snare);
        assert_eq!(
            context_cap_ms(&simultaneous, 60.0, &[]),
            PRECISION_MIN_TOLERANCE_MS
        );
        // Different instruments never constrain each other.
        let mixed = hits(&[0.0], Instrument::Snare);
        let mut kick = hits(&[0.0], Instrument::Kick);
        let mut together = mixed;
        together.append(&mut kick);
        assert_eq!(
            context_cap_ms(&together, 60.0, &[]),
            PRECISION_MAX_TOLERANCE_MS
        );
    }

    #[test]
    fn cap_is_respected_even_for_struggling_dense_material() {
        let sixteenths = hits(
            &(0..16)
                .map(|step| f64::from(step) * 0.25)
                .collect::<Vec<_>>(),
            Instrument::Snare,
        );
        let cap = context_cap_ms(&sixteenths, 80.0, &[]);
        let mut tracker = PrecisionTracker::new();
        let slow = [170.0f64; 8]; // would suggest the full window
        tracker.note_attempt(PrecisionAttempt {
            matched_errors_ms: &slow,
            expected: 8,
            tempo_changed: false,
            context_cap_ms: cap,
        });
        tracker.note_attempt(PrecisionAttempt {
            matched_errors_ms: &slow,
            expected: 8,
            tempo_changed: false,
            context_cap_ms: cap,
        });
        tracker.note_attempt(PrecisionAttempt {
            matched_errors_ms: &slow,
            expected: 8,
            tempo_changed: false,
            context_cap_ms: cap,
        });
        let outcome = tracker.note_attempt(PrecisionAttempt {
            matched_errors_ms: &slow,
            expected: 8,
            tempo_changed: false,
            context_cap_ms: cap,
        });
        assert!(
            outcome.tolerance_ms <= cap,
            "context cap must bound loosening"
        );
        assert_eq!(outcome.movement, PrecisionMovement::Loosened);
        // Gradual steps converge on the cap from below, never past it.
        assert!(outcome.tolerance_ms >= cap - PRECISION_STEP_MS);
    }

    #[test]
    fn no_tolerance_change_ever_happens_mid_attempt() {
        let mut tracker = PrecisionTracker::new();
        let errors = [25.0f64; 8];
        tracker.note_attempt(attempt(&errors, 8));
        tracker.note_attempt(attempt(&errors, 8));
        let frozen = tracker.tolerance_ms();
        // Projection during an attempt never mutates the tracker.
        let match_ms = canonical_match_ms(scoring());
        for error in [-25.0, 0.0, 25.0] {
            let _ = project_judgement(config_judgement(error), error, frozen, match_ms);
        }
        assert_eq!(tracker.tolerance_ms(), frozen);
    }

    #[test]
    fn persistence_round_trips_and_clamps_invalid_values() {
        let mut tracker = PrecisionTracker::new();
        let errors = [25.0f64; 8];
        tracker.note_attempt(attempt(&errors, 8));
        tracker.note_attempt(attempt(&errors, 8));
        tracker.note_attempt(attempt(&errors, 8));
        let saved = tracker.state().clone();
        let restored = PrecisionTracker::from_state(saved.clone());
        assert_eq!(restored, tracker);

        // Legacy/unknown schema resets to the cold start.
        let legacy = PrecisionState {
            schema_version: 99,
            ..saved.clone()
        };
        assert_eq!(
            PrecisionTracker::from_state(legacy),
            PrecisionTracker::new()
        );
        // Out-of-range tolerance is clamped back into the safe bounds.
        let extreme = PrecisionState {
            schema_version: PRECISION_SCHEMA_VERSION,
            tolerance_ms: 500.0,
            recent_abs_errors_ms: vec![f64::NAN, -3.0, 10.0],
            attempts_observed: 7,
        };
        let normalized = PrecisionTracker::from_state(extreme);
        assert_eq!(normalized.tolerance_ms(), PRECISION_MAX_TOLERANCE_MS);
        assert_eq!(normalized.state().recent_abs_errors_ms, vec![10.0]);
    }

    #[test]
    fn reset_returns_to_cold_start() {
        let mut tracker = PrecisionTracker::new();
        let errors = [25.0f64; 8];
        tracker.note_attempt(attempt(&errors, 8));
        tracker.note_attempt(attempt(&errors, 8));
        tracker.note_attempt(attempt(&errors, 8));
        assert_ne!(tracker.tolerance_ms(), DEFAULT_GOOD_MS);
        tracker.reset();
        assert_eq!(tracker, PrecisionTracker::new());
    }

    #[test]
    fn bounded_history_prevents_stale_precision_from_dominating() {
        let mut tracker = PrecisionTracker::new();
        // Initially sloppy playing fills the bounded history.
        let sloppy = [80.0f64; PRECISION_SAMPLE_CAPACITY];
        tracker.note_attempt(attempt(&sloppy, 32));
        tracker.note_attempt(attempt(&sloppy, 32));
        // Later tight playing: the old sloppy samples age out gradually, so
        // the estimate tightens only after the bounded window is refreshed.
        let tight = [25.0f64; 8];
        tracker.note_attempt(attempt(&tight, 8));
        assert!(tracker.state().recent_abs_errors_ms.len() <= PRECISION_SAMPLE_CAPACITY);
        let estimate = tracker.capability_estimate_ms().unwrap();
        assert!(
            (25.0..=80.0).contains(&estimate),
            "estimate must blend bounded history, got {estimate}"
        );
        // After the history is fully refreshed the estimate is tight again.
        for _ in 0..3 {
            tracker.note_attempt(attempt(&tight, 8));
        }
        assert_eq!(tracker.capability_estimate_ms().unwrap(), 25.0);
    }

    #[test]
    fn grace_cluster_keeps_the_conservative_context_floor() {
        // Grace strokes are ordinary scored candidates in the audible
        // timeline, so a flam's grace-to-principal spacing is a real
        // disambiguation constraint. The documented policy is deliberately
        // conservative: the cap collapses to the Perfect-window floor.
        let mut flam = hits(&[0.0, 0.03], Instrument::Snare);
        flam[0].grace = true;
        assert_eq!(context_cap_ms(&flam, 60.0, &[]), PRECISION_MIN_TOLERANCE_MS);
        // The same onsets on different instruments never constrain each
        // other; grace membership does not change that identity rule.
        let mut mixed = flam;
        mixed[1].instrument = Instrument::Kick;
        assert_eq!(
            context_cap_ms(&mixed, 60.0, &[]),
            PRECISION_MAX_TOLERANCE_MS
        );
    }

    #[test]
    fn projection_stays_inside_the_configured_canonical_match_window() {
        let match_ms = 100.0;
        // Exactly on the inclusive canonical boundary, a matched hit can be
        // projected into the practice Good category.
        assert_eq!(
            project_judgement(Judgement::Late, match_ms, match_ms, match_ms),
            Judgement::Good
        );
        assert_eq!(
            project_judgement(Judgement::Early, -match_ms, match_ms, match_ms),
            Judgement::Good
        );
        // Beyond it the canonical result is untouched, even with a tolerance
        // that would otherwise cover the error.
        assert_eq!(
            project_judgement(Judgement::Missed, match_ms + 0.001, match_ms, match_ms),
            Judgement::Missed
        );
        // A narrower configured matching window is likewise respected.
        assert_eq!(
            project_judgement(Judgement::Late, 80.0, 100.0, 50.0),
            Judgement::Late
        );
    }

    #[test]
    fn sparse_hits_do_not_overstate_dense_capability() {
        // Capability built on a slow, sparse groove is capped for dense
        // sixteenth-note material through the context cap.
        let quarters = hits(
            &(0..8).map(f64::from).collect::<Vec<_>>(),
            Instrument::Snare,
        );
        assert_eq!(
            context_cap_ms(&quarters, 60.0, &[]),
            PRECISION_MAX_TOLERANCE_MS
        );
        let sixteenths = hits(
            &(0..16)
                .map(|step| f64::from(step) * 0.25)
                .collect::<Vec<_>>(),
            Instrument::Snare,
        );
        let dense_cap = context_cap_ms(&sixteenths, 160.0, &[]);
        assert!(dense_cap < PRECISION_MAX_TOLERANCE_MS);
        // 160 BPM sixteenths are 93.75 ms apart; the cap is 45% of that.
        assert!((dense_cap - 42.1875).abs() < 1e-9);
    }
}
