//! Authoritative scoring engine for Rudiment.
//!
//! This module owns the scoring configuration, hit judgements, the incremental
//! event-time scorer, result aggregation and performance ratings. It is
//! independent of the browser, playback and adaptive-policy layers: callers
//! drive it with expected notes and observed hits in event time.
//!
//! The crate root re-exports the public interface so existing callers keep
//! using `rudiment_core::IncrementalScorer` and friends.
//!
//! # Public interface
//!
//! - Configuration: [`ScoringConfig`] with the default timing windows
//!   [`DEFAULT_PERFECT_MS`], [`DEFAULT_GOOD_MS`] and [`DEFAULT_MATCH_MS`].
//! - Scoring operations: [`IncrementalScorer`] for real-time, event-time
//!   scoring; [`score_session`] and its configured/tempo-map variants for
//!   complete offline sessions; and the retained [`score_session_v3_with_tempo_map`]
//!   compatibility path.
//! - Results: [`HitResult`], [`SessionSummary`], [`ScoringFeedback`],
//!   [`PerformanceRating`] and [`PerformanceAward`].
//!
//! The adaptive controller (#357) consumes a [`SessionSummary`] (its score,
//! counts, timing statistics and per-hit [`HitResult`]s) together with the
//! [`ScoringConfig`] that produced it; mastery and learning progression remain
//! outside this module.

use crate::practice::ScoringHit;
use crate::{Articulation, ExpectedHit, Instrument, TempoChange, elapsed_ms_at_beat};
mod ornaments;
use serde::{Deserialize, Serialize};
use thiserror::Error;

pub const SCORING_VERSION: &str = "v5";
pub const SCORING_INVALID_HIT_PENALTY: f64 = 50.0;
pub const SCORING_LOCAL_WORK_LIMIT: usize = 16_384;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ObservedHit {
    pub timestamp_ms: f64,
    pub instrument: Instrument,
    #[serde(default)]
    pub articulation: Articulation,
    pub velocity: u8,
    pub source: InputSource,
    pub raw_note: Option<u8>,
    pub raw_channel: Option<u8>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum InputSource {
    Demo,
    Midi,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Judgement {
    Perfect,
    Good,
    /// Read-only compatibility for sessions saved by scoring v1.
    OnTime,
    Early,
    Late,
    Missed,
    Extra,
    WrongInstrument,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct ScoringConfig {
    pub perfect_ms: f64,
    pub good_ms: f64,
    pub match_ms: f64,
    /// Retained for source compatibility with scoring v2. Scoring v3 uses
    /// fixed, judgement-level points rather than an interpolated curve.
    pub good_floor_score: f64,
    /// Retained for source compatibility with scoring v2. Scoring v3 uses
    /// fixed, judgement-level points rather than an interpolated curve.
    pub match_edge_score: f64,
}
pub const DEFAULT_PERFECT_MS: f64 = 20.0;
pub const DEFAULT_GOOD_MS: f64 = 60.0;
pub const DEFAULT_MATCH_MS: f64 = 100.0;

impl Default for ScoringConfig {
    fn default() -> Self {
        Self {
            perfect_ms: DEFAULT_PERFECT_MS,
            good_ms: DEFAULT_GOOD_MS,
            match_ms: DEFAULT_MATCH_MS,
            good_floor_score: 95.0,
            match_edge_score: 60.0,
        }
    }
}

impl ScoringConfig {
    pub(crate) fn boundaries(self) -> (f64, f64, f64) {
        let perfect = self.perfect_ms.max(0.0);
        let good = self.good_ms.max(perfect);
        let matched = self.match_ms.max(good);
        (perfect, good, matched)
    }

    pub fn classify(self, timing_error_ms: f64) -> Judgement {
        let (perfect, good, matched) = self.boundaries();
        let magnitude = timing_error_ms.abs();
        if magnitude <= perfect {
            Judgement::Perfect
        } else if magnitude <= good {
            Judgement::Good
        } else if magnitude <= matched && timing_error_ms < 0.0 {
            Judgement::Early
        } else if magnitude <= matched {
            Judgement::Late
        } else {
            Judgement::Missed
        }
    }

    pub fn note_score(self, timing_error_ms: f64) -> f64 {
        match self.classify(timing_error_ms) {
            Judgement::Perfect => 100.0,
            Judgement::Good => 95.0,
            Judgement::Early | Judgement::Late => 60.0,
            Judgement::OnTime => 95.0,
            Judgement::Missed | Judgement::Extra | Judgement::WrongInstrument => 0.0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct HitResult {
    pub expected_id: Option<String>,
    pub expected_beat: Option<f64>,
    #[serde(default)]
    pub expected_timestamp_ms: Option<f64>,
    pub observed_ms: Option<f64>,
    #[serde(default)]
    pub actual_timestamp_ms: Option<f64>,
    pub error_ms: Option<f64>,
    pub window_ms: f64,
    pub instrument: Instrument,
    #[serde(default)]
    pub midi_note: Option<u8>,
    pub judgement: Judgement,
    /// Read-only compatibility for the v1 "Excellent" flag.
    #[serde(default)]
    pub excellent: bool,
    #[serde(default)]
    pub note_score: f64,
    #[serde(default)]
    pub missed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SessionSummary {
    pub score: Option<f64>,
    pub matched: usize,
    pub expected: usize,
    pub missed: usize,
    pub extras: usize,
    pub wrong_instrument: usize,
    pub mean_abs_error_ms: Option<f64>,
    pub signed_mean_error_ms: Option<f64>,
    #[serde(default)]
    pub timing_consistency_ms: Option<f64>,
    /// Written ornament strokes are assessed separately from the principal
    /// pulse. Their timing is never scored or reported as precision.
    #[serde(default)]
    pub ornament_expected: usize,
    #[serde(default)]
    pub ornament_detected: usize,
    pub scoring_version: String,
    pub results: Vec<HitResult>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ScoringFeedback {
    pub result: HitResult,
    pub confirmed: bool,
}

#[derive(Debug, Clone, Error, PartialEq)]
pub enum IncrementalScoringError {
    #[error("scoring event time must be finite")]
    NonFiniteTime,
    #[error(
        "local scoring workload exceeded its safe limit ({expected} expected × {observed} observed events)"
    )]
    Overloaded { expected: usize, observed: usize },
}

/// What happened to one delivered hit.
///
/// A hit behind the confirmed scoring frontier can still be attributed to an
/// unconfirmed expected note of the correct instrument: the watermark
/// guarantees that every note with `target + 2 * match < watermark` is already
/// confirmed, so an unconfirmed note within `match` of the hit keeps the hit
/// within `3 * match` of the watermark. Accepting it cannot reopen a settled
/// decision, because `finalize_expected` runs once per note and
/// `local_candidates` excludes confirmed notes. A hit that cannot be
/// attributed that way is quarantined instead of scored: no result is
/// reopened, no new decision is created and the run continues. The recorded
/// event time and watermark make either incident measurable in diagnostics.
/// This is a delivery-policy outcome, not a scoring failure.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DeliveryOutcome {
    /// The hit was accepted into the live scoring ledger.
    Accepted,
    /// The hit arrived behind the settled watermark but was attributable to an
    /// unconfirmed expected note, so it was accepted with its original time.
    Recovered { event_ms: f64, watermark_ms: f64 },
    /// The hit arrived behind the settled watermark and was dropped.
    Quarantined { event_ms: f64, watermark_ms: f64 },
}

#[derive(Debug, Clone)]
struct IncrementalExpected {
    target_ms: f64,
    /// Matching identity for this note, normalized once like an observed hit.
    instrument: Instrument,
    confirmed: bool,
}

#[derive(Debug, Clone)]
struct IncrementalObserved {
    hit: ObservedHit,
    calibrated_ms: f64,
    arrival: usize,
    consumed: bool,
    confirmed_invalid: bool,
}

/// Per-instrument view of the unconfirmed expected notes, ordered by target.
///
/// Expected notes are confirmed in target order within one instrument (the
/// global frontier always settles the earliest remaining target), so `cursor`
/// is the first entry whose note is still unconfirmed. `indices` keeps every
/// note, including confirmed ones, because the wrong-instrument classification
/// deliberately considers the whole window, exactly as the previous full scan
/// did.
#[derive(Debug, Clone)]
struct ExpectedInstrumentIndex {
    instrument: Instrument,
    indices: Vec<usize>,
    cursor: usize,
}

#[cfg(test)]
thread_local! {
    /// Deterministic work counter for the expected-note scan in
    /// `local_candidates`, so a regression back to a full scan fails a test
    /// without relying on wall-clock timing.
    static EXPECTED_SCAN_STEPS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Expected ornament stroke kept outside the scored principal pulse.
#[derive(Debug, Clone)]
struct OrnamentTarget {
    beat: f64,
    target_ms: f64,
    instrument: Instrument,
    principal_target_ms: f64,
    principal_beat: f64,
}

#[derive(Debug, Clone, Default)]
struct LocalPlan {
    utility_points: i32,
    matches: usize,
    exact_notes: usize,
    total_error_ns: i64,
    pairs: Vec<(usize, usize)>,
}

fn prefer_local_plan(candidate: &LocalPlan, current: &LocalPlan) -> bool {
    candidate.utility_points > current.utility_points
        || (candidate.utility_points == current.utility_points
            && (candidate.matches > current.matches
                || (candidate.matches == current.matches
                    && (candidate.exact_notes > current.exact_notes
                        || (candidate.exact_notes == current.exact_notes
                            && (candidate.total_error_ns < current.total_error_ns
                                || (candidate.total_error_ns == current.total_error_ns
                                    && candidate.pairs < current.pairs)))))))
}

/// Authoritative, event-time scoring engine for scoring policy v4.
///
/// Expected notes are finalized in musical-time order once their inclusive
/// matching window has closed. At each frontier the engine optimizes the
/// actual score numerator over only the hits delivered by that frontier and
/// the expected notes those hits can reach. This prevents overlapping windows
/// from creating an unbounded reassignment chain.
#[derive(Debug, Clone)]
pub struct IncrementalScorer {
    /// The expanded expected notes, shared with the caller instead of copied.
    hits: std::sync::Arc<[ScoringHit]>,
    /// Per-note mutable scoring state, parallel to `hits`.
    expected: Vec<IncrementalExpected>,
    expected_order: Vec<usize>,
    expected_by_instrument: Vec<ExpectedInstrumentIndex>,
    observed: Vec<IncrementalObserved>,
    /// The single confirmed-result store for expected notes. Boxed and
    /// optional so a long infinite-loop run allocates only a pointer per note
    /// until it settles, rather than a full `HitResult` slot for every future
    /// note.
    expected_results: Vec<Option<Box<HitResult>>>,
    invalid_results: Vec<HitResult>,
    invalid_calibrated_ms: Vec<f64>,
    ornaments: Vec<OrnamentTarget>,
    /// Compact confirmation order: an expected index, or
    /// `expected.len() + invalid index`. It records ordering only; the results
    /// themselves live in `expected_results` / `invalid_results`.
    confirmed_order: Vec<usize>,
    feedback_cursor: usize,
    bpm: f64,
    origin_ms: f64,
    config: ScoringConfig,
    tempo_map: Vec<TempoChange>,
    watermark_ms: f64,
    next_expected: usize,
    next_arrival: usize,
    /// Delivery-policy count of hits dropped behind the watermark. Never a
    /// scoring result: quarantined hits are not matched, missed or counted as
    /// extras.
    quarantined: usize,
    /// Delivery-policy count of hits accepted behind the watermark because an
    /// unconfirmed expected note of the correct instrument could still own
    /// them. They are scored exactly once with their original event time.
    recovered: usize,
    unsettled: usize,
    dead_observed: usize,
    revision: u64,
    overloaded: bool,
}

impl IncrementalScorer {
    pub fn new(
        expected: &[ExpectedHit],
        bpm: f64,
        origin_ms: f64,
        config: ScoringConfig,
        tempo_map: &[TempoChange],
    ) -> Self {
        let compact = expected.iter().map(ScoringHit::from).collect::<Vec<_>>();
        Self::from_shared(
            std::sync::Arc::from(compact),
            bpm,
            origin_ms,
            config,
            tempo_map,
        )
    }

    /// Build a scorer that shares an already-expanded compact expected
    /// sequence.
    ///
    /// The caller keeps ownership of the notes (`Arc`), so a long run does not
    /// duplicate every expected note and its identity.
    pub fn from_shared(
        hits: std::sync::Arc<[ScoringHit]>,
        bpm: f64,
        origin_ms: f64,
        config: ScoringConfig,
        tempo_map: &[TempoChange],
    ) -> Self {
        let mut principal = Vec::with_capacity(hits.len());
        let mut raw_ornaments = Vec::new();
        for hit in hits.iter() {
            if hit.grace {
                raw_ornaments.push(hit.clone());
            } else {
                principal.push(hit.clone());
            }
        }
        let hits: std::sync::Arc<[ScoringHit]> = std::sync::Arc::from(principal);
        let ornaments = raw_ornaments
            .iter()
            .filter_map(|hit| {
                let target_ms = origin_ms + elapsed_ms_at_beat(hit.beat, bpm, tempo_map);
                let instrument = hit.instrument.matching_identity();
                let (principal_target_ms, principal_beat) = hits
                    .iter()
                    .filter(|candidate| candidate.instrument.matching_identity() == instrument)
                    .map(|candidate| {
                        (
                            origin_ms + elapsed_ms_at_beat(candidate.beat, bpm, tempo_map),
                            candidate.beat,
                        )
                    })
                    .filter(|(candidate, _)| *candidate > target_ms + 0.000_001)
                    .min_by(|(left, _), (right, _)| left.total_cmp(right))?;
                Some(OrnamentTarget {
                    beat: hit.beat,
                    target_ms,
                    instrument,
                    principal_target_ms,
                    principal_beat,
                })
            })
            .collect::<Vec<_>>();
        let expected = hits
            .iter()
            .map(|hit| IncrementalExpected {
                instrument: hit.instrument.matching_identity(),
                target_ms: origin_ms + elapsed_ms_at_beat(hit.beat, bpm, tempo_map),
                confirmed: false,
            })
            .collect::<Vec<_>>();
        let mut expected_order = (0..expected.len()).collect::<Vec<_>>();
        expected_order.sort_by(|left, right| {
            expected[*left]
                .target_ms
                .total_cmp(&expected[*right].target_ms)
                .then(left.cmp(right))
        });
        let expected_results = (0..expected.len()).map(|_| None).collect::<Vec<_>>();
        let mut scorer = Self {
            hits,
            expected,
            expected_order,
            expected_by_instrument: Vec::new(),
            observed: Vec::new(),
            expected_results,
            invalid_results: Vec::new(),
            invalid_calibrated_ms: Vec::new(),
            ornaments,
            confirmed_order: Vec::new(),
            feedback_cursor: 0,
            bpm,
            origin_ms,
            config,
            tempo_map: tempo_map.to_vec(),
            watermark_ms: f64::NEG_INFINITY,
            next_expected: 0,
            next_arrival: 0,
            quarantined: 0,
            recovered: 0,
            unsettled: 0,
            dead_observed: 0,
            revision: 0,
            overloaded: false,
        };
        scorer.rebuild_expected_index();
        scorer.unsettled = scorer.expected.len();
        scorer
    }

    /// Rebuild the per-instrument expected index after a target change.
    ///
    /// Only retiming moves targets, and it re-sorts the global order too, so a
    /// full rebuild keeps both views consistent.
    fn rebuild_expected_index(&mut self) {
        self.expected_by_instrument.clear();
        for index in 0..self.expected.len() {
            let instrument = self.expected[index].instrument;
            let slot = match self
                .expected_by_instrument
                .iter()
                .position(|slot| slot.instrument == instrument)
            {
                Some(slot) => slot,
                None => {
                    self.expected_by_instrument.push(ExpectedInstrumentIndex {
                        instrument,
                        indices: Vec::new(),
                        cursor: 0,
                    });
                    self.expected_by_instrument.len() - 1
                }
            };
            self.expected_by_instrument[slot].indices.push(index);
        }
        for slot in 0..self.expected_by_instrument.len() {
            let indices = &mut self.expected_by_instrument[slot].indices;
            indices.sort_by(|left, right| {
                self.expected[*left]
                    .target_ms
                    .total_cmp(&self.expected[*right].target_ms)
                    .then(left.cmp(right))
            });
            let cursor = self.expected_by_instrument[slot]
                .indices
                .iter()
                .position(|index| !self.expected[*index].confirmed)
                .unwrap_or(self.expected_by_instrument[slot].indices.len());
            self.expected_by_instrument[slot].cursor = cursor;
        }
    }

    fn advance_expected_cursor(&mut self, instrument: Instrument) {
        let Some(slot) = self
            .expected_by_instrument
            .iter_mut()
            .find(|slot| slot.instrument == instrument)
        else {
            return;
        };
        while let Some(index) = slot.indices.get(slot.cursor) {
            if !self.expected[*index].confirmed {
                break;
            }
            slot.cursor += 1;
        }
    }

    /// Whether some expected note of a *different* instrument lies within the
    /// matching window of a hit at `calibrated_ms`.
    fn window_holds_other_instrument(
        &self,
        calibrated_ms: f64,
        instrument: Instrument,
        only_unconfirmed: bool,
    ) -> bool {
        let match_ms = self.config.boundaries().2;
        self.expected_by_instrument
            .iter()
            .filter(|slot| slot.instrument != instrument)
            .any(|slot| {
                let start = if only_unconfirmed { slot.cursor } else { 0 };
                let indices = &slot.indices[start..];
                let first = indices.partition_point(|index| {
                    self.expected[*index].target_ms < calibrated_ms - match_ms
                });
                indices[first..]
                    .iter()
                    .take_while(|index| {
                        self.expected[**index].target_ms <= calibrated_ms + match_ms
                    })
                    .any(|index| !only_unconfirmed || !self.expected[*index].confirmed)
            })
    }

    /// Drop settled observed hits once they outnumber the live ones.
    ///
    /// Consumed hits and confirmed-invalid hits can never be read again: their
    /// results live in the confirmed log. Compacting amortises to O(1) per hit
    /// (the retain only runs when at least half the vector is dead) and keeps
    /// every per-tick scan proportional to the live window instead of the
    /// whole session.
    fn compact_observed(&mut self) {
        if self.dead_observed == 0 || self.dead_observed * 2 < self.observed.len() {
            return;
        }
        self.observed
            .retain(|item| !item.consumed && !item.confirmed_invalid);
        self.dead_observed = 0;
    }

    pub fn origin_ms(&self) -> f64 {
        self.origin_ms
    }

    pub fn watermark_ms(&self) -> f64 {
        self.watermark_ms
    }

    pub fn is_overloaded(&self) -> bool {
        self.overloaded
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Number of delivered hits quarantined behind the confirmed frontier.
    ///
    /// Quarantined hits are excluded from every scoring result; the count is
    /// diagnostic evidence that input was dropped without losing the attempt.
    pub fn quarantined(&self) -> usize {
        self.quarantined
    }

    /// Number of delivered hits accepted behind the confirmed frontier because
    /// an unconfirmed expected note of the correct instrument could still own
    /// them.
    ///
    /// Recovered hits are scored exactly once with their original calibrated
    /// time; the count is diagnostic evidence that late delivery was
    /// attributable rather than dropped.
    pub fn recovered(&self) -> usize {
        self.recovered
    }

    /// Number of expected notes whose decision frontier has not yet passed
    /// the settled watermark, so their results can still change.
    ///
    /// A seamless playback handoff (issue 158) must not finalize an attempt
    /// whose remaining notes have not been settled yet: it retains this
    /// ledger and only acts on its summary once this count reaches zero.
    pub fn unsettled_expected(&self) -> usize {
        self.unsettled
    }

    /// Whether an incoming hit at `calibrated_ms` can still be attributed to
    /// this attempt by event time: some unconfirmed expected note of the same
    /// instrument has a matching window covering the hit, and the time is not
    /// behind the settled watermark. Boundary hits are routed by this
    /// expected identity, so each hit is counted exactly once by the ledger
    /// that can actually match it.
    pub fn can_attribute(&self, calibrated_ms: f64, instrument: Instrument) -> bool {
        calibrated_ms.is_finite()
            && calibrated_ms + 0.000_001 >= self.watermark_ms
            && self.reaches_unconfirmed(calibrated_ms, instrument)
    }

    /// Distance from `calibrated_ms` to the nearest unconfirmed expected note
    /// of `instrument` whose matching window covers the hit.
    ///
    /// Two attempts can both claim a hit at a seamless boundary: the outgoing
    /// attempt's open tail note and the incoming attempt's first note may have
    /// overlapping same-instrument windows. Attribution needs to compare how
    /// well each attempt reaches the hit, not just whether it can, so an exact
    /// successor downbeat is not consumed by the outgoing tail (issue 773).
    /// Returns `None` when `can_attribute` is false.
    pub fn attribution_distance_ms(
        &self,
        calibrated_ms: f64,
        instrument: Instrument,
    ) -> Option<f64> {
        if !self.can_attribute(calibrated_ms, instrument) {
            return None;
        }
        let instrument = instrument.matching_identity();
        let match_ms = self.config.boundaries().2;
        let slot = self
            .expected_by_instrument
            .iter()
            .find(|slot| slot.instrument == instrument)?;
        let indices = &slot.indices[slot.cursor..];
        let first = indices.partition_point(|index| {
            self.expected[*index].target_ms < calibrated_ms - match_ms - 0.000_001
        });
        indices[first..]
            .iter()
            .take_while(|index| {
                self.expected[**index].target_ms <= calibrated_ms + match_ms + 0.000_001
            })
            .filter(|index| !self.expected[**index].confirmed)
            .map(|index| (self.expected[*index].target_ms - calibrated_ms).abs())
            .min_by(f64::total_cmp)
    }

    /// Whether an unconfirmed expected note of `instrument` has a matching
    /// window covering `calibrated_ms`.
    ///
    /// This is the matching-window half of attribution only; it deliberately
    /// ignores the watermark so a behind-watermark delivery can still be
    /// recovered when an open note reaches it.
    fn reaches_unconfirmed(&self, calibrated_ms: f64, instrument: Instrument) -> bool {
        let instrument = instrument.matching_identity();
        let match_ms = self.config.boundaries().2;
        let Some(slot) = self
            .expected_by_instrument
            .iter()
            .find(|slot| slot.instrument == instrument)
        else {
            return false;
        };
        let indices = &slot.indices[slot.cursor..];
        let first = indices.partition_point(|index| {
            self.expected[*index].target_ms < calibrated_ms - match_ms - 0.000_001
        });
        indices[first..]
            .iter()
            .take_while(|index| {
                self.expected[**index].target_ms <= calibrated_ms + match_ms + 0.000_001
            })
            .any(|index| !self.expected[*index].confirmed)
    }

    pub fn observe(
        &mut self,
        hit: ObservedHit,
        calibrated_ms: f64,
    ) -> Result<DeliveryOutcome, IncrementalScoringError> {
        let arrival = self.next_arrival;
        self.next_arrival += 1;
        self.observe_with_arrival(hit, calibrated_ms, arrival)
    }

    fn observe_with_arrival(
        &mut self,
        mut hit: ObservedHit,
        calibrated_ms: f64,
        arrival: usize,
    ) -> Result<DeliveryOutcome, IncrementalScoringError> {
        if !calibrated_ms.is_finite() {
            return Err(IncrementalScoringError::NonFiniteTime);
        }
        hit.instrument = hit.instrument.matching_identity();
        let outcome = if calibrated_ms + 0.000_001 < self.watermark_ms {
            // Bounded attribution (issue 416): the watermark guarantees that
            // every note with `target + 2 * match < watermark` is already
            // confirmed. An event behind the watermark that is within `match`
            // of an unconfirmed note therefore lies within `3 * match` of the
            // watermark, and accepting it cannot reopen a settled decision:
            // `finalize_expected` runs once per note and `local_candidates`
            // excludes confirmed notes. The event enters `observed` exactly
            // once and the matching plan consumes it at most once, so there is
            // no double counting. Keep its original calibrated time; never
            // re-time it to the watermark.
            if self.reaches_unconfirmed(calibrated_ms, hit.instrument) {
                self.recovered = self.recovered.saturating_add(1);
                DeliveryOutcome::Recovered {
                    event_ms: calibrated_ms,
                    watermark_ms: self.watermark_ms,
                }
            } else {
                // Quarantine policy (issue 376): with no reachable
                // unconfirmed note the hit cannot be attributed, so drop it,
                // keep every result bit-identical and continue the run. The
                // event time and watermark are returned for diagnostics.
                self.quarantined = self.quarantined.saturating_add(1);
                return Ok(DeliveryOutcome::Quarantined {
                    event_ms: calibrated_ms,
                    watermark_ms: self.watermark_ms,
                });
            }
        } else {
            DeliveryOutcome::Accepted
        };
        self.observed.push(IncrementalObserved {
            hit,
            calibrated_ms,
            arrival,
            consumed: false,
            confirmed_invalid: false,
        });
        self.revision = self.revision.wrapping_add(1);
        Ok(outcome)
    }

    pub fn advance_event_time(&mut self, watermark_ms: f64) -> Result<(), IncrementalScoringError> {
        if !watermark_ms.is_finite() {
            return Err(IncrementalScoringError::NonFiniteTime);
        }
        if watermark_ms <= self.watermark_ms {
            return Ok(());
        }
        self.watermark_ms = watermark_ms;
        let match_ms = self.config.boundaries().2;
        while let Some(&expected_index) = self.expected_order.get(self.next_expected) {
            let decision_frontier = self.expected[expected_index].target_ms + 2.0 * match_ms;
            if decision_frontier + 0.000_001 >= watermark_ms {
                break;
            }
            // Settle at this note's own event-time frontier even when a frame
            // advances across several notes. A delayed frame or final drain
            // must not give an old note access to future-timestamped hits.
            self.finalize_expected(expected_index, decision_frontier + 0.000_001)?;
            self.next_expected += 1;
        }
        self.finalize_invalid_hits(watermark_ms);
        self.compact_observed();
        Ok(())
    }

    pub fn retime(&mut self, bpm: f64, tempo_map: &[TempoChange]) {
        self.bpm = bpm;
        self.tempo_map = tempo_map.to_vec();
        for index in 0..self.expected.len() {
            if !self.expected[index].confirmed {
                self.expected[index].target_ms = self.origin_ms
                    + elapsed_ms_at_beat(self.hits[index].beat, self.bpm, &self.tempo_map);
            }
        }
        let previous_targets: Vec<(Instrument, f64, f64)> = self
            .ornaments
            .iter()
            .map(|ornament| {
                (
                    ornament.instrument,
                    ornament.target_ms,
                    ornament.principal_target_ms,
                )
            })
            .collect();
        for ornament in &mut self.ornaments {
            let principal_confirmed = self.expected_results.iter().flatten().any(|result| {
                result.instrument.matching_identity() == ornament.instrument
                    && result
                        .expected_beat
                        .is_some_and(|beat| (beat - ornament.principal_beat).abs() < 0.000_001)
            });
            if principal_confirmed {
                continue;
            }
            let target_ms =
                self.origin_ms + elapsed_ms_at_beat(ornament.beat, self.bpm, &self.tempo_map);
            let (principal_target_ms, principal_beat) = self
                .hits
                .iter()
                .filter(|candidate| candidate.instrument.matching_identity() == ornament.instrument)
                .map(|candidate| {
                    (
                        self.origin_ms
                            + elapsed_ms_at_beat(candidate.beat, self.bpm, &self.tempo_map),
                        candidate.beat,
                    )
                })
                .filter(|(candidate, _)| *candidate > target_ms + 0.000_001)
                .min_by(|(left, _), (right, _)| left.total_cmp(right))
                .unwrap_or((target_ms, ornament.principal_beat));
            ornament.target_ms = target_ms;
            ornament.principal_target_ms = principal_target_ms;
            ornament.principal_beat = principal_beat;
        }
        self.adjust_invalid_after_retime(&previous_targets);
        self.expected_order.sort_by(|left, right| {
            self.expected[*left]
                .target_ms
                .total_cmp(&self.expected[*right].target_ms)
                .then(left.cmp(right))
        });
        // A retime only moves unconfirmed targets, so a retimed note can sort
        // before an already-confirmed one. The cursor must point at the first
        // unconfirmed note in the new order: a binary partition would assume
        // the confirmed notes form a prefix and could skip an unconfirmed note
        // that now sits between two confirmed ones.
        self.next_expected = self
            .expected_order
            .iter()
            .position(|index| !self.expected[*index].confirmed)
            .unwrap_or(self.expected_order.len());
        self.rebuild_expected_index();
        self.revision = self.revision.wrapping_add(1);
    }

    pub fn rebase_origin(&mut self, next_origin_ms: f64) {
        let shift = next_origin_ms - self.origin_ms;
        if !shift.is_finite() || shift == 0.0 {
            return;
        }
        self.origin_ms = next_origin_ms;
        if self.watermark_ms.is_finite() {
            self.watermark_ms += shift;
        }
        for expected in &mut self.expected {
            expected.target_ms += shift;
        }
        for ornament in &mut self.ornaments {
            ornament.target_ms += shift;
            ornament.principal_target_ms += shift;
        }
        for calibrated in &mut self.invalid_calibrated_ms {
            *calibrated += shift;
        }
        for observed in &mut self.observed {
            observed.calibrated_ms += shift;
            observed.hit.timestamp_ms += shift;
        }
        for result in self.expected_results.iter_mut().flatten() {
            result.expected_timestamp_ms = result.expected_timestamp_ms.map(|value| value + shift);
            result.observed_ms = result.observed_ms.map(|value| value + shift);
            result.actual_timestamp_ms = result.actual_timestamp_ms.map(|value| value + shift);
        }
        for result in &mut self.invalid_results {
            result.observed_ms = result.observed_ms.map(|value| value + shift);
            result.actual_timestamp_ms = result.actual_timestamp_ms.map(|value| value + shift);
        }
        self.revision = self.revision.wrapping_add(1);
    }

    fn local_plan(
        &mut self,
        expected_indices: &[usize],
        observed_indices: &[usize],
    ) -> Result<LocalPlan, IncrementalScoringError> {
        let work = expected_indices
            .len()
            .saturating_mul(observed_indices.len());
        if work > SCORING_LOCAL_WORK_LIMIT {
            self.overloaded = true;
            return Err(IncrementalScoringError::Overloaded {
                expected: expected_indices.len(),
                observed: observed_indices.len(),
            });
        }
        let rows = expected_indices.len();
        let columns = observed_indices.len();
        let mut plans = vec![vec![LocalPlan::default(); columns + 1]; rows + 1];
        let match_ms = self.config.boundaries().2;
        for row in (0..rows).rev() {
            for column in (0..columns).rev() {
                let mut best = plans[row + 1][column].clone();
                let skip_observed = plans[row][column + 1].clone();
                if prefer_local_plan(&skip_observed, &best) {
                    best = skip_observed;
                }
                let expected_index = expected_indices[row];
                let observed_index = observed_indices[column];
                let expected = &self.expected[expected_index];
                let observed = &self.observed[observed_index];
                let error = observed.calibrated_ms - expected.target_ms;
                let ornament_near = !self.ornaments.is_empty()
                    && observed.calibrated_ms < expected.target_ms
                    && self.ornaments.iter().any(|ornament| {
                        ornament.instrument == expected.instrument
                            && (ornament.principal_target_ms - expected.target_ms).abs() < 0.000_001
                            && (observed.calibrated_ms - ornament.target_ms).abs() <= match_ms * 2.0
                    });
                let ornament_evidence =
                    self.ornament_role_evidence(expected, observed, ornament_near, error.abs());
                if expected.instrument == observed.hit.instrument
                    && !ornament_evidence
                    && error.is_finite()
                    && error.abs() <= match_ms
                {
                    let mut matched = plans[row + 1][column + 1].clone();
                    matched.utility_points += self.config.note_score(error).round() as i32
                        + SCORING_INVALID_HIT_PENALTY.round() as i32;
                    matched.matches += 1;
                    matched.exact_notes +=
                        usize::from(observed.hit.raw_note == Some(self.hits[expected_index].note));
                    matched.total_error_ns += (error.abs() * 1_000_000.0).round() as i64;
                    matched.pairs.insert(0, (expected_index, observed_index));
                    if prefer_local_plan(&matched, &best) {
                        best = matched;
                    }
                }
                plans[row][column] = best;
            }
        }
        Ok(plans[0][0].clone())
    }

    fn local_candidates(
        &self,
        instrument: Instrument,
        watermark_ms: f64,
        include_future_observed: bool,
        maximum_expected_ms: Option<f64>,
    ) -> (Vec<usize>, Vec<usize>) {
        let match_ms = self.config.boundaries().2;
        let mut observed = self
            .observed
            .iter()
            .enumerate()
            .filter(|(_, item)| {
                !item.consumed
                    && !item.confirmed_invalid
                    && item.hit.instrument == instrument
                    && (include_future_observed || item.calibrated_ms <= watermark_ms + 0.000_001)
            })
            .map(|(index, _)| index)
            .collect::<Vec<_>>();
        observed.sort_by(|left, right| {
            self.observed[*left]
                .calibrated_ms
                .total_cmp(&self.observed[*right].calibrated_ms)
                .then(
                    self.observed[*left]
                        .arrival
                        .cmp(&self.observed[*right].arrival),
                )
        });
        // The observed candidates are sorted by calibrated time, so an
        // expected note is within the matching window of one of them exactly
        // when the sorted times contain a value in [target - match, target +
        // match]. That replaces the former expected x observed nested scan.
        let mut expected = Vec::new();
        // Expected targets are sorted, so the scan stops at the last target
        // that could still lie inside some observed candidate's window. This
        // is exactly the filter the former full scan applied, but it makes
        // provisional feedback (no explicit maximum) proportional to the live
        // window instead of every future expected note.
        let upper_ms = maximum_expected_ms.unwrap_or_else(|| {
            observed
                .last()
                .map(|index| self.observed[*index].calibrated_ms + match_ms)
                .unwrap_or(f64::NEG_INFINITY)
        });
        if let Some(slot) = self
            .expected_by_instrument
            .iter()
            .find(|slot| slot.instrument == instrument)
        {
            for &index in &slot.indices[slot.cursor..] {
                #[cfg(test)]
                EXPECTED_SCAN_STEPS.with(|steps| steps.set(steps.get() + 1));
                // A retime can interleave confirmed notes after the cursor
                // (the cursor is the first unconfirmed, not a partition).
                if self.expected[index].confirmed {
                    continue;
                }
                let target_ms = self.expected[index].target_ms;
                if target_ms > upper_ms + 0.000_001 {
                    break;
                }
                let first = observed.partition_point(|observed_index| {
                    self.observed[*observed_index].calibrated_ms < target_ms - match_ms
                });
                if observed[first..]
                    .iter()
                    .take_while(|observed_index| {
                        self.observed[**observed_index].calibrated_ms <= target_ms + match_ms
                    })
                    .next()
                    .is_some()
                {
                    expected.push(index);
                }
            }
        }
        expected.sort_by(|left, right| {
            self.expected[*left]
                .target_ms
                .total_cmp(&self.expected[*right].target_ms)
                .then(left.cmp(right))
        });
        (expected, observed)
    }

    fn finalize_expected(
        &mut self,
        expected_index: usize,
        watermark_ms: f64,
    ) -> Result<(), IncrementalScoringError> {
        if self.expected[expected_index].confirmed {
            return Ok(());
        }
        let instrument = self.expected[expected_index].instrument;
        let maximum_expected_ms =
            self.expected[expected_index].target_ms + 2.0 * self.config.boundaries().2;
        let (mut expected_indices, observed_indices) =
            self.local_candidates(instrument, watermark_ms, false, Some(maximum_expected_ms));
        if !expected_indices.contains(&expected_index) {
            expected_indices.push(expected_index);
            expected_indices.sort_by(|left, right| {
                self.expected[*left]
                    .target_ms
                    .total_cmp(&self.expected[*right].target_ms)
                    .then(left.cmp(right))
            });
        }
        let plan = self.local_plan(&expected_indices, &observed_indices)?;
        let matched_observed = plan
            .pairs
            .iter()
            .find_map(|(candidate, observed)| (*candidate == expected_index).then_some(*observed));
        let expected = &self.expected[expected_index];
        let expected_hit = &self.hits[expected_index];
        let match_ms = self.config.boundaries().2;
        let result = if let Some(observed_index) = matched_observed {
            self.observed[observed_index].consumed = true;
            self.dead_observed += 1;
            let observed = &self.observed[observed_index];
            let error = observed.calibrated_ms - expected.target_ms;
            let judgement = self.config.classify(error);
            HitResult {
                expected_id: Some(expected_hit.id.presentation_id()),
                expected_beat: Some(expected_hit.beat),
                expected_timestamp_ms: Some(expected.target_ms),
                observed_ms: Some(observed.hit.timestamp_ms),
                actual_timestamp_ms: Some(observed.hit.timestamp_ms),
                error_ms: Some(error),
                window_ms: match_ms,
                instrument: expected.instrument,
                midi_note: Some(expected_hit.note),
                judgement,
                excellent: judgement == Judgement::Perfect,
                note_score: self.config.note_score(error),
                missed: false,
            }
        } else {
            HitResult {
                expected_id: Some(expected_hit.id.presentation_id()),
                expected_beat: Some(expected_hit.beat),
                expected_timestamp_ms: Some(expected.target_ms),
                observed_ms: None,
                actual_timestamp_ms: None,
                error_ms: None,
                window_ms: match_ms,
                instrument: expected.instrument,
                midi_note: Some(expected_hit.note),
                judgement: Judgement::Missed,
                excellent: false,
                note_score: 0.0,
                missed: true,
            }
        };
        self.expected[expected_index].confirmed = true;
        self.unsettled = self.unsettled.saturating_sub(1);
        self.advance_expected_cursor(instrument);
        self.expected_results[expected_index] = Some(Box::new(result));
        self.confirmed_order.push(expected_index);
        self.revision = self.revision.wrapping_add(1);
        Ok(())
    }

    fn finalize_invalid_hits(&mut self, watermark_ms: f64) {
        let match_ms = self.config.boundaries().2;
        for index in 0..self.observed.len() {
            let (calibrated_ms, instrument, skip) = {
                let observed = &self.observed[index];
                (
                    observed.calibrated_ms,
                    observed.hit.instrument,
                    observed.consumed
                        || observed.confirmed_invalid
                        || observed.calibrated_ms + 3.0 * match_ms + 0.000_001 >= watermark_ms,
                )
            };
            if skip {
                continue;
            }
            let wrong_instrument =
                self.window_holds_other_instrument(calibrated_ms, instrument, false);
            let observed = &mut self.observed[index];
            observed.confirmed_invalid = true;
            self.dead_observed += 1;
            let result = HitResult {
                expected_id: None,
                expected_beat: None,
                expected_timestamp_ms: None,
                observed_ms: Some(observed.hit.timestamp_ms),
                actual_timestamp_ms: Some(observed.hit.timestamp_ms),
                error_ms: None,
                window_ms: match_ms,
                instrument: observed.hit.instrument,
                midi_note: observed.hit.raw_note,
                judgement: if wrong_instrument {
                    Judgement::WrongInstrument
                } else {
                    Judgement::Extra
                },
                excellent: false,
                note_score: 0.0,
                missed: false,
            };
            self.invalid_results.push(result);
            self.invalid_calibrated_ms.push(calibrated_ms);
            self.confirmed_order
                .push(self.expected.len() + self.invalid_results.len() - 1);
            self.revision = self.revision.wrapping_add(1);
        }
    }

    fn provisional_feedback(&mut self) -> Result<Vec<ScoringFeedback>, IncrementalScoringError> {
        let mut feedback = Vec::new();
        let mut projected_observed = vec![false; self.observed.len()];
        let mut instruments = Vec::new();
        for observed in &self.observed {
            if !observed.consumed
                && !observed.confirmed_invalid
                && !instruments.contains(&observed.hit.instrument)
            {
                instruments.push(observed.hit.instrument);
            }
        }
        for instrument in instruments {
            let (expected_indices, observed_indices) =
                self.local_candidates(instrument, self.watermark_ms, true, None);
            let plan = self.local_plan(&expected_indices, &observed_indices)?;
            for (expected_index, observed_index) in plan.pairs {
                projected_observed[observed_index] = true;
                let expected = &self.expected[expected_index];
                let expected_hit = &self.hits[expected_index];
                let observed = &self.observed[observed_index];
                let error = observed.calibrated_ms - expected.target_ms;
                let judgement = self.config.classify(error);
                feedback.push(ScoringFeedback {
                    result: HitResult {
                        expected_id: Some(expected_hit.id.presentation_id()),
                        expected_beat: Some(expected_hit.beat),
                        expected_timestamp_ms: Some(expected.target_ms),
                        observed_ms: Some(observed.hit.timestamp_ms),
                        actual_timestamp_ms: Some(observed.hit.timestamp_ms),
                        error_ms: Some(error),
                        window_ms: self.config.boundaries().2,
                        instrument: expected.instrument,
                        midi_note: Some(expected_hit.note),
                        judgement,
                        excellent: judgement == Judgement::Perfect,
                        note_score: self.config.note_score(error),
                        missed: false,
                    },
                    confirmed: false,
                });
            }
        }
        let match_ms = self.config.boundaries().2;
        for (index, projected) in projected_observed.iter().enumerate() {
            if *projected {
                continue;
            }
            let (calibrated_ms, instrument, timestamp_ms, raw_note) = {
                let observed = &self.observed[index];
                if observed.consumed || observed.confirmed_invalid {
                    continue;
                }
                (
                    observed.calibrated_ms,
                    observed.hit.instrument,
                    observed.hit.timestamp_ms,
                    observed.hit.raw_note,
                )
            };
            if self.ornament_association(calibrated_ms, instrument.matching_identity()) {
                continue;
            }
            let wrong_instrument =
                self.window_holds_other_instrument(calibrated_ms, instrument, true);
            feedback.push(ScoringFeedback {
                result: HitResult {
                    expected_id: None,
                    expected_beat: None,
                    expected_timestamp_ms: None,
                    observed_ms: Some(timestamp_ms),
                    actual_timestamp_ms: Some(timestamp_ms),
                    error_ms: None,
                    window_ms: match_ms,
                    instrument,
                    midi_note: raw_note,
                    judgement: if wrong_instrument {
                        Judgement::WrongInstrument
                    } else {
                        Judgement::Extra
                    },
                    excellent: false,
                    note_score: 0.0,
                    missed: false,
                },
                confirmed: false,
            });
        }
        feedback.sort_by(|left, right| {
            left.result
                .expected_timestamp_ms
                .unwrap_or_else(|| left.result.actual_timestamp_ms.unwrap_or(f64::INFINITY))
                .total_cmp(
                    &right.result.expected_timestamp_ms.unwrap_or_else(|| {
                        right.result.actual_timestamp_ms.unwrap_or(f64::INFINITY)
                    }),
                )
                .then_with(|| left.confirmed.cmp(&right.confirmed).reverse())
        });
        Ok(feedback)
    }

    pub fn feedback(&mut self) -> Result<Vec<ScoringFeedback>, IncrementalScoringError> {
        let mut feedback = self
            .expected_results
            .iter()
            .flatten()
            .map(|result| (**result).clone())
            .chain(
                self.invalid_results
                    .iter()
                    .enumerate()
                    .filter(|(index, _)| !self.ornament_associated_invalid(*index))
                    .map(|(_, result)| result.clone()),
            )
            .map(|result| ScoringFeedback {
                result,
                confirmed: true,
            })
            .collect::<Vec<_>>();
        feedback.extend(self.provisional_feedback()?);
        Ok(feedback)
    }

    /// Returns newly confirmed results plus the complete current provisional
    /// projection. Confirmed results already returned by this method are not
    /// cloned again, keeping the real-time path independent of attempt length.
    pub fn take_feedback_update(
        &mut self,
    ) -> Result<Vec<ScoringFeedback>, IncrementalScoringError> {
        let mut feedback = Vec::new();
        for entry in &self.confirmed_order[self.feedback_cursor..] {
            let result = if *entry < self.expected.len() {
                self.expected_results[*entry].as_deref().cloned()
            } else {
                let invalid_index = *entry - self.expected.len();
                if self.ornament_associated_invalid(invalid_index) {
                    continue;
                }
                self.invalid_results.get(invalid_index).cloned()
            };
            if let Some(result) = result {
                feedback.push(ScoringFeedback {
                    result,
                    confirmed: true,
                });
            }
        }
        self.feedback_cursor = self.confirmed_order.len();
        feedback.extend(self.provisional_feedback()?);
        Ok(feedback)
    }

    pub fn finish(&mut self) -> Result<SessionSummary, IncrementalScoringError> {
        let match_ms = self.config.boundaries().2;
        let last_expected = self
            .expected
            .iter()
            .map(|item| item.target_ms)
            .max_by(f64::total_cmp)
            .unwrap_or(self.origin_ms);
        let last_observed = self
            .observed
            .iter()
            .map(|item| item.calibrated_ms)
            .max_by(f64::total_cmp)
            .unwrap_or(self.origin_ms);
        self.advance_event_time(last_expected + 2.0 * match_ms + 0.001)?;
        self.advance_event_time(last_observed + 3.0 * match_ms + 0.001)?;
        Ok(self.summary())
    }

    pub fn summary(&self) -> SessionSummary {
        let (invalid, detected) = self.ornament_filtered_invalid();
        let mut results = self
            .expected_results
            .iter()
            .flatten()
            .map(|result| (**result).clone())
            .collect::<Vec<_>>();
        results.extend(invalid);
        summary_from_parts(self.expected.len(), results, self.ornaments.len(), detected)
    }
}

pub fn summary_from_results(expected: usize, results: Vec<HitResult>) -> SessionSummary {
    summary_from_parts(expected, results, 0, 0)
}
fn summary_from_parts(
    expected: usize,
    results: Vec<HitResult>,
    ornament_expected: usize,
    ornament_detected: usize,
) -> SessionSummary {
    let matched_results = results
        .iter()
        .filter(|result| result.expected_id.is_some() && result.error_ms.is_some())
        .collect::<Vec<_>>();
    let matched = matched_results.len();
    let missed = expected.saturating_sub(matched);
    let extras = results
        .iter()
        .filter(|result| result.judgement == Judgement::Extra)
        .count();
    let wrong_instrument = results
        .iter()
        .filter(|result| result.judgement == Judgement::WrongInstrument)
        .count();
    let score_sum = matched_results
        .iter()
        .map(|result| result.note_score)
        .sum::<f64>();
    let invalid_penalty = SCORING_INVALID_HIT_PENALTY * (extras + wrong_instrument) as f64;
    let score = (expected > 0).then(|| {
        (((score_sum - invalid_penalty) / expected as f64).clamp(0.0, 100.0) * 10.0).round() / 10.0
    });
    let errors = matched_results
        .iter()
        .filter_map(|result| result.error_ms)
        .collect::<Vec<_>>();
    let mean_abs_error_ms = (!errors.is_empty())
        .then(|| errors.iter().map(|value| value.abs()).sum::<f64>() / errors.len() as f64);
    let signed_mean_error_ms =
        (!errors.is_empty()).then(|| errors.iter().sum::<f64>() / errors.len() as f64);
    let timing_consistency_ms = signed_mean_error_ms.map(|mean| {
        (errors
            .iter()
            .map(|error| (error - mean).powi(2))
            .sum::<f64>()
            / errors.len() as f64)
            .sqrt()
    });
    SessionSummary {
        score,
        matched,
        expected,
        missed,
        extras,
        wrong_instrument,
        mean_abs_error_ms,
        signed_mean_error_ms,
        timing_consistency_ms,
        ornament_expected,
        ornament_detected,
        scoring_version: SCORING_VERSION.into(),
        results,
    }
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PerformanceAward {
    None,
    OneStar,
    TwoStars,
    Completed,
    Mastered,
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub struct PerformanceRating {
    pub stars: u8,
    pub award: PerformanceAward,
}
/// Derives the visible achievement tier from a v3 session summary.
///
/// Completion is deliberately attainable without absolute perfection, while
/// gold mastery requires exceptional precision and a clean performance.
pub fn performance_rating(summary: &SessionSummary) -> PerformanceRating {
    let perfect = summary
        .results
        .iter()
        .filter(|result| result.expected_id.is_some())
        .filter(|result| result.judgement == Judgement::Perfect)
        .count();
    performance_rating_with_perfect(summary, perfect)
}
/// Like [`performance_rating`], for callers that fold per-hit detail into a
/// running aggregate and therefore already know the expected-note Perfect
/// count without retaining the results.
pub fn performance_rating_with_perfect(
    summary: &SessionSummary,
    perfect: usize,
) -> PerformanceRating {
    let score = summary.score.unwrap_or(0.0);
    let expected = summary.expected;
    let invalid = summary.extras + summary.wrong_instrument;
    let ratio = |count: usize| {
        if expected == 0 {
            0.0
        } else {
            count as f64 / expected as f64
        }
    };
    let short_exercise_mastery = expected < 20 && perfect == expected;
    let long_exercise_mastery = expected >= 20 && ratio(perfect) >= 0.95;
    let mastered = expected > 0
        && score >= 99.0
        && summary.missed == 0
        && invalid == 0
        && (short_exercise_mastery || long_exercise_mastery)
        && summary.mean_abs_error_ms.is_some_and(|value| value <= 25.0)
        && summary
            .timing_consistency_ms
            .is_some_and(|value| value <= 20.0);
    if mastered {
        return PerformanceRating {
            stars: 3,
            award: PerformanceAward::Mastered,
        };
    }
    let completed = expected > 0
        && score >= 95.0
        && ratio(summary.matched) >= 0.98
        && ratio(summary.missed) <= 0.02
        && ratio(invalid) <= 0.01;
    if completed {
        return PerformanceRating {
            stars: 3,
            award: PerformanceAward::Completed,
        };
    }
    if score >= 75.0 {
        PerformanceRating {
            stars: 2,
            award: PerformanceAward::TwoStars,
        }
    } else if score >= 50.0 {
        PerformanceRating {
            stars: 1,
            award: PerformanceAward::OneStar,
        }
    } else {
        PerformanceRating {
            stars: 0,
            award: PerformanceAward::None,
        }
    }
}
pub fn matching_window_ms(hits: &[ExpectedHit], idx: usize, bpm: f64) -> f64 {
    matching_window_ms_with_tempo_map(hits, idx, bpm, &[])
}
pub fn matching_window_ms_with_tempo_map(
    hits: &[ExpectedHit],
    idx: usize,
    bpm: f64,
    tempo_map: &[TempoChange],
) -> f64 {
    let current = hits[idx].beat;
    let distances = hits
        .iter()
        .enumerate()
        .filter(|(j, h)| *j != idx && h.beat != current)
        .map(|(_, h)| {
            (elapsed_ms_at_beat(h.beat, bpm, tempo_map)
                - elapsed_ms_at_beat(current, bpm, tempo_map))
            .abs()
        })
        .filter(|d| *d > 0.0);
    let nearest = distances.fold(f64::INFINITY, f64::min);
    if nearest.is_finite() {
        DEFAULT_MATCH_MS.min(0.4 * nearest).max(35.0)
    } else {
        DEFAULT_MATCH_MS
    }
}
/// Scores a complete session by replaying it through the authoritative v4
/// event-time engine. This deliberately is not a separate final matcher.
pub fn score_session(
    expected: &[ExpectedHit],
    observed: &[ObservedHit],
    bpm: f64,
    start_ms: f64,
    latency_ms: f64,
) -> SessionSummary {
    score_session_with_config(
        expected,
        observed,
        bpm,
        start_ms,
        latency_ms,
        ScoringConfig::default(),
    )
}
pub fn score_session_with_config(
    expected: &[ExpectedHit],
    observed: &[ObservedHit],
    bpm: f64,
    start_ms: f64,
    latency_ms: f64,
    config: ScoringConfig,
) -> SessionSummary {
    score_session_with_tempo_map(expected, observed, bpm, start_ms, latency_ms, config, &[])
}
pub fn score_session_with_tempo_map(
    expected: &[ExpectedHit],
    observed: &[ObservedHit],
    bpm: f64,
    start_ms: f64,
    latency_ms: f64,
    config: ScoringConfig,
    tempo_map: &[TempoChange],
) -> SessionSummary {
    let mut scorer = IncrementalScorer::new(expected, bpm, start_ms, config, tempo_map);
    let mut order = (0..observed.len()).collect::<Vec<_>>();
    order.sort_by(|left, right| {
        observed[*left]
            .timestamp_ms
            .total_cmp(&observed[*right].timestamp_ms)
            .then(left.cmp(right))
    });
    for observed_index in order {
        let hit = observed[observed_index].clone();
        let calibrated_ms = hit.timestamp_ms - latency_ms;
        // A finite, complete offline session cannot violate the delivery
        // watermark. Non-finite events remain observable as invalid hits by
        // excluding them from matching rather than panicking.
        if calibrated_ms.is_finite() {
            scorer
                .observe_with_arrival(hit, calibrated_ms, observed_index)
                .expect("offline scorer has not advanced its event-time frontier");
        }
    }
    scorer
        .finish()
        .expect("offline scoring exceeded the explicit v5 local-work limit")
}
// Retained only so the checked-in feasibility studies can compare their
// historical v3 baselines after production moves to v4. Application code must
// use IncrementalScorer or the unversioned score_session wrappers above.
#[doc(hidden)]
pub fn score_session_v3_with_tempo_map(
    expected: &[ExpectedHit],
    observed: &[ObservedHit],
    bpm: f64,
    start_ms: f64,
    latency_ms: f64,
    config: ScoringConfig,
    tempo_map: &[TempoChange],
) -> SessionSummary {
    #[derive(Clone, Copy, Default)]
    enum Action {
        #[default]
        Done,
        SkipExpected,
        SkipObserved,
        Match,
    }
    #[derive(Clone, Copy, Default)]
    struct Plan {
        matched: usize,
        exact: usize,
        error: f64,
        action: Action,
    }
    fn preferred(candidate: Plan, current: Plan) -> bool {
        candidate.matched > current.matched
            || (candidate.matched == current.matched
                && (candidate.exact > current.exact
                    || (candidate.exact == current.exact
                        && (candidate.error < current.error
                            || (candidate.error == current.error
                                && matches!(candidate.action, Action::Match)
                                && !matches!(current.action, Action::Match))))))
    }
    let match_ms = config.boundaries().2;
    let mut used = vec![false; observed.len()];
    let mut matches = vec![None; expected.len()];
    let mut instruments = Vec::new();
    for hit in expected {
        if !instruments.contains(&hit.instrument) {
            instruments.push(hit.instrument);
        }
    }
    for instrument in instruments {
        let mut expected_order = expected
            .iter()
            .enumerate()
            .filter_map(|(index, hit)| (hit.instrument == instrument).then_some(index))
            .collect::<Vec<_>>();
        expected_order.sort_by(|left, right| {
            expected[*left]
                .beat
                .total_cmp(&expected[*right].beat)
                .then(left.cmp(right))
        });
        let mut observed_order = observed
            .iter()
            .enumerate()
            .filter_map(|(index, hit)| (hit.instrument == instrument).then_some(index))
            .collect::<Vec<_>>();
        observed_order.sort_by(|left, right| {
            observed[*left]
                .timestamp_ms
                .total_cmp(&observed[*right].timestamp_ms)
                .then(left.cmp(right))
        });
        let rows = expected_order.len();
        let columns = observed_order.len();
        let mut plans = vec![vec![Plan::default(); columns + 1]; rows + 1];
        for row in (0..rows).rev() {
            for column in (0..columns).rev() {
                let mut best = Plan {
                    action: Action::SkipExpected,
                    ..plans[row + 1][column]
                };
                let skip = Plan {
                    action: Action::SkipObserved,
                    ..plans[row][column + 1]
                };
                if preferred(skip, best) {
                    best = skip;
                }
                let expected_index = expected_order[row];
                let observed_index = observed_order[column];
                let target =
                    start_ms + elapsed_ms_at_beat(expected[expected_index].beat, bpm, tempo_map);
                let error = observed[observed_index].timestamp_ms - latency_ms - target;
                if error.is_finite() && error.abs() <= match_ms {
                    let child = plans[row + 1][column + 1];
                    let matched = Plan {
                        matched: child.matched + 1,
                        exact: child.exact
                            + usize::from(
                                observed[observed_index].raw_note
                                    == Some(expected[expected_index].note),
                            ),
                        error: child.error + error.abs(),
                        action: Action::Match,
                    };
                    if preferred(matched, best) {
                        best = matched;
                    }
                }
                plans[row][column] = best;
            }
        }
        let (mut row, mut column) = (0, 0);
        while row < rows && column < columns {
            match plans[row][column].action {
                Action::SkipExpected => row += 1,
                Action::SkipObserved => column += 1,
                Action::Match => {
                    let expected_index = expected_order[row];
                    let observed_index = observed_order[column];
                    let target = start_ms
                        + elapsed_ms_at_beat(expected[expected_index].beat, bpm, tempo_map);
                    matches[expected_index] = Some((
                        observed_index,
                        observed[observed_index].timestamp_ms - latency_ms - target,
                    ));
                    used[observed_index] = true;
                    row += 1;
                    column += 1;
                }
                Action::Done => break,
            }
        }
    }
    let mut results = Vec::with_capacity(expected.len() + observed.len());
    for (index, hit) in expected.iter().enumerate() {
        let target = start_ms + elapsed_ms_at_beat(hit.beat, bpm, tempo_map);
        if let Some((observed_index, error)) = matches[index] {
            let judgement = config.classify(error);
            results.push(HitResult {
                expected_id: Some(hit.id.clone()),
                expected_beat: Some(hit.beat),
                expected_timestamp_ms: Some(target),
                observed_ms: Some(observed[observed_index].timestamp_ms),
                actual_timestamp_ms: Some(observed[observed_index].timestamp_ms),
                error_ms: Some(error),
                window_ms: match_ms,
                instrument: hit.instrument,
                midi_note: Some(hit.note),
                judgement,
                excellent: judgement == Judgement::Perfect,
                note_score: config.note_score(error),
                missed: false,
            });
        } else {
            results.push(HitResult {
                expected_id: Some(hit.id.clone()),
                expected_beat: Some(hit.beat),
                expected_timestamp_ms: Some(target),
                observed_ms: None,
                actual_timestamp_ms: None,
                error_ms: None,
                window_ms: match_ms,
                instrument: hit.instrument,
                midi_note: Some(hit.note),
                judgement: Judgement::Missed,
                excellent: false,
                note_score: 0.0,
                missed: true,
            });
        }
    }
    for (index, hit) in observed.iter().enumerate() {
        if used[index] {
            continue;
        }
        let wrong = expected.iter().any(|candidate| {
            candidate.instrument != hit.instrument
                && (hit.timestamp_ms
                    - latency_ms
                    - (start_ms + elapsed_ms_at_beat(candidate.beat, bpm, tempo_map)))
                .abs()
                    <= match_ms
        });
        results.push(HitResult {
            expected_id: None,
            expected_beat: None,
            expected_timestamp_ms: None,
            observed_ms: Some(hit.timestamp_ms),
            actual_timestamp_ms: Some(hit.timestamp_ms),
            error_ms: None,
            window_ms: 0.0,
            instrument: hit.instrument,
            midi_note: hit.raw_note,
            judgement: if wrong {
                Judgement::WrongInstrument
            } else {
                Judgement::Extra
            },
            excellent: false,
            note_score: 0.0,
            missed: false,
        });
    }
    let mut summary = summary_from_results(expected.len(), results);
    summary.scoring_version = "v3".into();
    summary
}
#[cfg(test)]
#[path = "scoring_tests.rs"]
mod tests;
