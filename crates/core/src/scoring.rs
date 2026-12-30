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
use serde::{Deserialize, Serialize};
use thiserror::Error;

pub const SCORING_VERSION: &str = "v4";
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
                if expected.instrument == observed.hit.instrument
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
            .chain(self.invalid_results.iter().cloned())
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
                self.invalid_results
                    .get(*entry - self.expected.len())
                    .cloned()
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
        let results = self
            .expected_results
            .iter()
            .flatten()
            .map(|result| (**result).clone())
            .chain(self.invalid_results.iter().cloned())
            .collect::<Vec<_>>();
        summary_from_results(self.expected.len(), results)
    }
}

pub fn summary_from_results(expected: usize, results: Vec<HitResult>) -> SessionSummary {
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
        .expect("offline scoring exceeded the explicit v4 local-work limit")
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
mod tests {
    use super::*;
    use crate::{Hand, paradiddle};

    fn obs(ms: f64, instrument: Instrument) -> ObservedHit {
        ObservedHit {
            timestamp_ms: ms,
            instrument,
            articulation: Articulation::Unspecified,
            velocity: 100,
            source: InputSource::Demo,
            raw_note: None,
            raw_channel: None,
        }
    }

    fn rhythm_hits(beats: &[f64]) -> Vec<ExpectedHit> {
        beats
            .iter()
            .enumerate()
            .map(|(index, beat)| ExpectedHit {
                id: format!("rhythm-{index}"),
                tick: (*beat * 480.0).round() as u64,
                beat: *beat,
                notation_beat: *beat,
                raw_duration_ticks: Some(20),
                notation_duration_beats: 0.25,
                instrument: Instrument::Snare,
                articulation: Articulation::Center,
                velocity: 100,
                accent: false,
                grace: false,
                hand: Hand::Unknown,
                channel: 9,
                note: 38,
            })
            .collect()
    }

    #[test]
    fn perfect_is_100_and_deterministic() {
        let e = paradiddle();
        let o: Vec<_> = e
            .hits
            .iter()
            .map(|h| obs(h.beat * 1000.0, Instrument::Snare))
            .collect();
        let a = score_session(&e.hits, &o, 60.0, 0.0, 0.0);
        let b = score_session(&e.hits, &o, 60.0, 0.0, 0.0);
        assert_eq!(a.score, Some(100.0));
        assert_eq!(a, b);
        assert_eq!(a.scoring_version, SCORING_VERSION);
    }
    #[test]
    fn early_late_and_missing_extra_classify() {
        let e = paradiddle();
        let mut o = vec![obs(-61.0, Instrument::Snare), obs(561.0, Instrument::Snare)];
        o.push(obs(9_999.0, Instrument::Snare));
        let s = score_session(&e.hits[..3], &o, 60.0, 0.0, 0.0);
        assert_eq!(s.results[0].judgement, Judgement::Early);
        assert_eq!(s.results[1].judgement, Judgement::Late);
        assert_eq!(s.missed, 1);
        assert_eq!(s.extras, 1);
        assert!(s.score.unwrap() < 100.0);
    }
    #[test]
    fn wrong_instrument_never_matches() {
        let e = paradiddle();
        let s = score_session(&e.hits[..1], &[obs(0.0, Instrument::Kick)], 60.0, 0.0, 0.0);
        assert_eq!(s.matched, 0);
        assert_eq!(s.wrong_instrument, 1);

        let mut closed_hat = e.hits[0].clone();
        closed_hat.instrument = Instrument::ClosedHat;
        closed_hat.articulation = Articulation::Closed;
        closed_hat.note = 42;
        let open = score_session(
            &[closed_hat],
            &[obs(0.0, Instrument::OpenHat)],
            60.0,
            0.0,
            0.0,
        );
        assert_eq!(open.matched, 0);
        assert_eq!(open.wrong_instrument, 1);
    }
    #[test]
    fn pedal_hi_hat_identities_match_without_matching_other_drums() {
        // GM44 parses as a closed-hat strike with pedal articulation.
        let mut expected = paradiddle().hits[0].clone();
        expected.instrument = Instrument::ClosedHat;
        expected.articulation = Articulation::Pedal;
        expected.note = 44;
        let mut pedal = obs(0.0, Instrument::PedalHat);
        pedal.articulation = Articulation::Pedal;
        let matched = score_session(&[expected.clone()], &[pedal.clone()], 60.0, 0.0, 0.0);
        assert_eq!(matched.matched, 1);
        assert_eq!(matched.wrong_instrument, 0);
        assert_eq!(matched.missed, 0);

        // The reverse identity is equivalent too: a stored `pedal_hat`
        // expected note accepts the GM44 closed-hat/pedal strike.
        let mut stored_pedal = expected.clone();
        stored_pedal.instrument = Instrument::PedalHat;
        let mut gm44 = obs(0.0, Instrument::ClosedHat);
        gm44.articulation = Articulation::Pedal;
        let reverse = score_session(&[stored_pedal], &[gm44], 60.0, 0.0, 0.0);
        assert_eq!(reverse.matched, 1);
        assert_eq!(reverse.wrong_instrument, 0);

        // A genuinely different cymbal remains a wrong instrument.
        let wrong = score_session(
            &[expected],
            &[obs(0.0, Instrument::OpenHat)],
            60.0,
            0.0,
            0.0,
        );
        assert_eq!(wrong.matched, 0);
        assert_eq!(wrong.wrong_instrument, 1);
        assert_eq!(wrong.missed, 1);
    }
    #[test]
    fn close_hits_are_not_double_matched() {
        let e = paradiddle();
        let s = score_session(&e.hits[..2], &[obs(0.0, Instrument::Snare)], 60.0, 0.0, 0.0);
        assert_eq!(s.matched, 1);
        assert_eq!(s.missed, 1);
    }
    #[test]
    fn final_hit_inside_window_is_not_missed() {
        let e = paradiddle();
        let last = e.hits.last().unwrap().clone();
        let target = last.beat * 1000.0;
        let s = score_session(
            &[last],
            &[obs(target + 89.0, Instrument::Snare)],
            60.0,
            0.0,
            0.0,
        );
        assert_eq!(s.matched, 1);
        assert_eq!(s.missed, 0);
        assert_eq!(s.results[0].judgement, Judgement::Late);
    }
    #[test]
    fn scoring_uses_tempo_map_times_without_changing_notation_beats() {
        let exercise = rhythm_hits(&[0.0, 1.0, 2.0]);
        let tempo_map = [
            TempoChange {
                tick: 0,
                beat: 0.0,
                bpm: 120.0,
            },
            TempoChange {
                tick: 480,
                beat: 1.0,
                bpm: 60.0,
            },
        ];
        let observed = [
            obs(0.0, Instrument::Snare),
            obs(500.0, Instrument::Snare),
            obs(1500.0, Instrument::Snare),
        ];
        let summary = score_session_with_tempo_map(
            &exercise,
            &observed,
            120.0,
            0.0,
            0.0,
            ScoringConfig::default(),
            &tempo_map,
        );
        assert_eq!(summary.matched, 3);
        assert_eq!(
            summary
                .results
                .iter()
                .map(|result| result.expected_beat.unwrap())
                .collect::<Vec<_>>(),
            vec![0.0, 1.0, 2.0]
        );
    }
    #[test]
    fn configurable_timing_boundaries_and_simultaneous_hits_are_deterministic() {
        let e = paradiddle();
        let mut simultaneous = vec![e.hits[0].clone(), e.hits[0].clone()];
        simultaneous[1].id = "second".into();
        let observed = vec![obs(10.0, Instrument::Snare), obs(35.0, Instrument::Snare)];
        let config = ScoringConfig {
            perfect_ms: 12.0,
            good_ms: 35.0,
            ..ScoringConfig::default()
        };
        let a = score_session_with_config(&simultaneous, &observed, 60.0, 0.0, 0.0, config);
        let b = score_session_with_config(&simultaneous, &observed, 60.0, 0.0, 0.0, config);
        assert_eq!(a, b);
        assert_eq!(a.matched, 2);
        assert!(a.results[0].excellent);
        assert!(!a.results[1].excellent);
        assert_eq!(a.results[1].judgement, Judgement::Good);
    }

    fn expected_sequence(count: usize, spacing_beats: f64) -> Vec<ExpectedHit> {
        let template = paradiddle().hits[0].clone();
        (0..count)
            .map(|index| ExpectedHit {
                id: format!("expected-{index}"),
                tick: (index as f64 * spacing_beats * 480.0).round() as u64,
                beat: index as f64 * spacing_beats,
                notation_beat: index as f64 * spacing_beats,
                ..template.clone()
            })
            .collect()
    }

    #[test]
    fn timing_boundaries_are_exact_and_have_no_gaps() {
        let config = ScoringConfig::default();
        for error in [-20.0, 0.0, 20.0] {
            assert_eq!(config.classify(error), Judgement::Perfect);
        }
        for error in [-60.0, -20.000_001, 20.000_001, 60.0] {
            assert_eq!(config.classify(error), Judgement::Good);
        }
        assert_eq!(config.classify(-60.000_001), Judgement::Early);
        assert_eq!(config.classify(-100.0), Judgement::Early);
        assert_eq!(config.classify(60.000_001), Judgement::Late);
        assert_eq!(config.classify(100.0), Judgement::Late);
        assert_eq!(config.classify(-100.000_001), Judgement::Missed);
        assert_eq!(config.classify(100.000_001), Judgement::Missed);
    }

    #[test]
    fn performance_timestamps_keep_subdivision_independent_precision_for_demo_and_midi() {
        let expected = expected_sequence(7, 1.0);
        let offsets = [0.0, 7.0, 20.0, 43.0, 80.0, -35.0, -101.0];
        let judgements = [
            Judgement::Perfect,
            Judgement::Perfect,
            Judgement::Perfect,
            Judgement::Good,
            Judgement::Late,
            Judgement::Good,
        ];
        let start_ms = 10_000.0;

        for source in [InputSource::Demo, InputSource::Midi] {
            let observed = expected
                .iter()
                .zip(offsets)
                .map(|(hit, offset)| ObservedHit {
                    timestamp_ms: start_ms + hit.beat * 1000.0 + offset,
                    instrument: hit.instrument,
                    articulation: hit.articulation,
                    velocity: 100,
                    source,
                    raw_note: (source == InputSource::Midi).then_some(38),
                    raw_channel: (source == InputSource::Midi).then_some(10),
                })
                .collect::<Vec<_>>();
            let summary = score_session(&expected, &observed, 60.0, start_ms, 0.0);

            assert_eq!(summary.matched, 6);
            assert_eq!(summary.missed, 1);
            assert_eq!(summary.extras, 1);
            for index in 0..6 {
                let result = &summary.results[index];
                assert_eq!(result.observed_ms, Some(observed[index].timestamp_ms));
                assert_eq!(
                    result.actual_timestamp_ms,
                    Some(observed[index].timestamp_ms)
                );
                assert_eq!(result.error_ms, Some(offsets[index]));
                assert_eq!(result.judgement, judgements[index]);
            }
            assert_eq!(summary.results[6].judgement, Judgement::Missed);
            let unmatched = summary.results.last().unwrap();
            assert_eq!(unmatched.judgement, Judgement::Extra);
            assert_eq!(unmatched.observed_ms, Some(observed[6].timestamp_ms));
            assert_eq!(
                unmatched.actual_timestamp_ms,
                Some(observed[6].timestamp_ms)
            );
        }
    }

    #[test]
    fn irregular_hits_and_bar_boundaries_retain_fractional_ms_at_different_tempos() {
        let template = paradiddle().hits[0].clone();
        for (bpm, beats, offsets) in [
            (60.0, [1.0, 1.137], [7.125, -35.375]),
            (120.0, [3.75, 4.25], [7.25, -35.5]),
        ] {
            let expected = beats
                .into_iter()
                .enumerate()
                .map(|(index, beat)| ExpectedHit {
                    id: format!("precision-{bpm}-{index}"),
                    beat,
                    notation_beat: beat,
                    ..template.clone()
                })
                .collect::<Vec<_>>();
            let observed = expected
                .iter()
                .zip(offsets)
                .map(|(hit, offset)| ObservedHit {
                    timestamp_ms: elapsed_ms_at_beat(hit.beat, bpm, &[]) + offset,
                    instrument: hit.instrument,
                    articulation: hit.articulation,
                    velocity: 100,
                    source: InputSource::Midi,
                    raw_note: Some(38),
                    raw_channel: Some(10),
                })
                .collect::<Vec<_>>();
            let summary = score_session(&expected, &observed, bpm, 0.0, 0.0);
            assert_eq!(summary.matched, 2);
            for index in 0..2 {
                assert_eq!(
                    summary.results[index].observed_ms,
                    Some(observed[index].timestamp_ms)
                );
                assert!(
                    (summary.results[index].error_ms.unwrap() - offsets[index]).abs() < 0.000_001
                );
            }
        }
    }

    #[test]
    fn note_scores_follow_the_documented_judgement_weights() {
        let config = ScoringConfig::default();
        for (error, expected_score) in [
            (0.0, 100.0),
            (20.0, 100.0),
            (20.000_001, 95.0),
            (60.0, 95.0),
            (60.000_001, 60.0),
            (100.0, 60.0),
            (100.000_001, 0.0),
        ] {
            assert!((config.note_score(error) - expected_score).abs() < 0.000_001);
            assert!((config.note_score(-error) - expected_score).abs() < 0.000_001);
        }
    }

    #[test]
    fn acceptance_perfect_and_single_good_scores() {
        let expected = expected_sequence(100, 0.25);
        let perfect_observed = expected
            .iter()
            .enumerate()
            .map(|(index, hit)| {
                obs(
                    hit.beat * 1000.0 + if index % 2 == 0 { -15.0 } else { 15.0 },
                    hit.instrument,
                )
            })
            .collect::<Vec<_>>();
        let perfect = score_session(&expected, &perfect_observed, 60.0, 0.0, 0.0);
        assert_eq!(perfect.score, Some(100.0));
        assert_eq!(
            perfect
                .results
                .iter()
                .filter(|result| result.judgement == Judgement::Perfect)
                .count(),
            100
        );

        let mut mostly_perfect = perfect_observed;
        mostly_perfect[99].timestamp_ms = expected[99].beat * 1000.0 + 22.5;
        let summary = score_session(&expected, &mostly_perfect, 60.0, 0.0, 0.0);
        assert_eq!(summary.score, Some(100.0));
        assert_eq!(
            summary
                .results
                .iter()
                .filter(|result| result.judgement == Judgement::Good)
                .count(),
            1
        );
    }

    #[test]
    fn documented_example_scores_86_and_awards_two_stars() {
        let expected = expected_sequence(4, 0.5);
        let observed = expected
            .iter()
            .enumerate()
            .map(|(index, hit)| {
                let offset = if index == 3 { -61.0 } else { 30.0 };
                obs(hit.beat * 1000.0 + offset, hit.instrument)
            })
            .collect::<Vec<_>>();
        let summary = score_session(&expected, &observed, 60.0, 0.0, 0.0);
        assert_eq!(summary.score, Some(86.3));
        assert_eq!(
            performance_rating(&summary),
            PerformanceRating {
                stars: 2,
                award: PerformanceAward::TwoStars,
            }
        );
    }

    #[test]
    fn completion_and_gold_mastery_remain_distinct() {
        let expected = expected_sequence(4, 0.5);
        let all_good = expected
            .iter()
            .map(|hit| obs(hit.beat * 1000.0 + 30.0, hit.instrument))
            .collect::<Vec<_>>();
        let completed = score_session(&expected, &all_good, 60.0, 0.0, 0.0);
        assert_eq!(completed.score, Some(95.0));
        assert_eq!(
            performance_rating(&completed).award,
            PerformanceAward::Completed
        );

        let all_perfect = expected
            .iter()
            .map(|hit| obs(hit.beat * 1000.0, hit.instrument))
            .collect::<Vec<_>>();
        let mastered = score_session(&expected, &all_perfect, 60.0, 0.0, 0.0);
        assert_eq!(
            performance_rating(&mastered).award,
            PerformanceAward::Mastered
        );
    }

    #[test]
    fn acceptance_late_missed_and_extra_scenarios() {
        let expected = expected_sequence(100, 0.5);
        let late_observed = expected
            .iter()
            .map(|hit| obs(hit.beat * 1000.0 + 61.0, hit.instrument))
            .collect::<Vec<_>>();
        let late = score_session(&expected, &late_observed, 60.0, 0.0, 0.0);
        assert_eq!(late.score, Some(60.0));
        assert_eq!(late.signed_mean_error_ms, Some(61.0));
        assert_eq!(late.timing_consistency_ms, Some(0.0));
        assert!(
            late.results
                .iter()
                .all(|result| result.judgement == Judgement::Late)
        );

        let first_ninety = expected
            .iter()
            .take(90)
            .map(|hit| obs(hit.beat * 1000.0, hit.instrument))
            .collect::<Vec<_>>();
        let missed = score_session(&expected, &first_ninety, 60.0, 0.0, 0.0);
        assert_eq!(missed.missed, 10);
        assert_eq!(missed.score, Some(90.0));

        let mut with_extras = expected
            .iter()
            .map(|hit| obs(hit.beat * 1000.0, hit.instrument))
            .collect::<Vec<_>>();
        with_extras.extend((0..5).map(|index| obs(100_000.0 + index as f64, Instrument::Snare)));
        let extra = score_session(&expected, &with_extras, 60.0, 0.0, 0.0);
        assert_eq!(extra.extras, 5);
        assert_eq!(extra.score, Some(97.5));
    }

    #[test]
    fn optimal_matching_handles_rapid_repeats_duplicates_and_simultaneous_drums() {
        let rapid = expected_sequence(2, 0.09);
        let rapid_observed = [obs(80.0, Instrument::Snare), obs(170.0, Instrument::Snare)];
        let rapid_summary = score_session(&rapid, &rapid_observed, 60.0, 0.0, 0.0);
        assert_eq!(rapid_summary.matched, 2);
        assert_eq!(rapid_summary.missed, 0);

        let duplicate = score_session(
            &rapid[..1],
            &[obs(0.0, Instrument::Snare), obs(1.0, Instrument::Snare)],
            60.0,
            0.0,
            0.0,
        );
        assert_eq!(duplicate.matched, 1);
        assert_eq!(duplicate.extras, 1);
        assert_eq!(duplicate.score, Some(50.0));

        let mut simultaneous = vec![rapid[0].clone(), rapid[0].clone()];
        simultaneous[1].id = "kick".into();
        simultaneous[1].instrument = Instrument::Kick;
        simultaneous[1].note = 36;
        simultaneous.push(ExpectedHit {
            id: "closed-hat".into(),
            instrument: Instrument::ClosedHat,
            articulation: Articulation::Closed,
            note: 42,
            ..rapid[0].clone()
        });
        let simultaneous_summary = score_session(
            &simultaneous,
            &[
                obs(5.0, Instrument::Kick),
                obs(-5.0, Instrument::Snare),
                obs(3.0, Instrument::ClosedHat),
            ],
            60.0,
            0.0,
            0.0,
        );
        assert_eq!(simultaneous_summary.matched, 3);
        assert_eq!(simultaneous_summary.score, Some(100.0));
    }

    #[test]
    fn limb_independent_patterns_score_simultaneous_and_alternating_hits_separately() {
        let template = paradiddle().hits[0].clone();
        let expected =
            |id: &str, beat: f64, instrument: Instrument, hand: Hand, note: u8| ExpectedHit {
                id: id.into(),
                tick: (beat * 480.0).round() as u64,
                beat,
                notation_beat: beat,
                instrument,
                hand,
                note,
                ..template.clone()
            };
        // An ostinato (kick + closed hat) under an alternating snare reading
        // line, exactly the shape a limb-independence pathway produces.
        let hits = vec![
            expected("snare-r-0", 0.0, Instrument::Snare, Hand::R, 38),
            expected("kick-0", 0.0, Instrument::Kick, Hand::Unknown, 36),
            expected("hat-0", 0.0, Instrument::ClosedHat, Hand::R, 42),
            expected("snare-l-1", 0.5, Instrument::Snare, Hand::L, 38),
            expected("snare-r-2", 1.0, Instrument::Snare, Hand::R, 38),
            expected("kick-2", 1.0, Instrument::Kick, Hand::Unknown, 36),
            expected("hat-2", 1.0, Instrument::ClosedHat, Hand::R, 42),
            expected("snare-l-3", 1.5, Instrument::Snare, Hand::L, 38),
        ];
        // Deliberately delivered out of order and slightly offset: matching is
        // by instrument and event time, not arrival order.
        let observed = vec![
            obs(502.0, Instrument::Snare),
            obs(4.0, Instrument::Kick),
            obs(-3.0, Instrument::Snare),
            obs(2.0, Instrument::ClosedHat),
            obs(1498.0, Instrument::Snare),
            obs(998.0, Instrument::Kick),
            obs(999.0, Instrument::Snare),
            obs(1003.0, Instrument::ClosedHat),
        ];
        let summary = score_session(&hits, &observed, 60.0, 0.0, 0.0);
        assert_eq!(summary.matched, hits.len());
        assert_eq!(summary.missed, 0);
        assert_eq!(summary.extras, 0);
        assert_eq!(summary.wrong_instrument, 0);
        for result in &summary.results {
            if let Some(id) = &result.expected_id {
                assert!(result.observed_ms.is_some(), "{id} was not matched");
            }
        }

        // Dropping one kick misses only the kick: the alternating snare and
        // the hat settle independently instead of losing their notes to it.
        let without_kick: Vec<_> = observed
            .iter()
            .filter(|hit| {
                !(hit.instrument == Instrument::Kick && (hit.timestamp_ms - 1000.0).abs() < 10.0)
            })
            .cloned()
            .collect();
        let summary = score_session(&hits, &without_kick, 60.0, 0.0, 0.0);
        assert_eq!(summary.matched, hits.len() - 1);
        assert_eq!(summary.missed, 1);
        let missed: Vec<_> = summary
            .results
            .iter()
            .filter(|result| result.missed)
            .collect();
        assert_eq!(missed.len(), 1);
        assert_eq!(missed[0].expected_id.as_deref(), Some("kick-2"));
        assert_eq!(missed[0].instrument, Instrument::Kick);
        assert!(
            summary
                .results
                .iter()
                .filter(|result| {
                    result
                        .expected_id
                        .as_deref()
                        .is_some_and(|id| id.starts_with("snare") || id.starts_with("hat"))
                })
                .all(|result| !result.missed)
        );

        // A single strike on one pad cannot satisfy two same-instrument notes
        // at the same instant. The generator therefore never encodes a
        // same-pad unison as two expected notes.
        let unison = vec![
            expected("pad-r", 0.0, Instrument::Snare, Hand::R, 38),
            expected("pad-l", 0.0, Instrument::Snare, Hand::L, 38),
        ];
        let summary = score_session(&unison, &[obs(0.0, Instrument::Snare)], 60.0, 0.0, 0.0);
        assert_eq!(summary.matched, 1);
        assert_eq!(summary.missed, 1);
    }

    #[test]
    fn offsets_statistics_empty_sessions_and_rounding_are_accurate() {
        let expected = expected_sequence(2, 1.0);
        let calibrated = score_session(
            &expected[..1],
            &[obs(50.0, Instrument::Snare)],
            60.0,
            0.0,
            50.0,
        );
        assert_eq!(calibrated.results[0].error_ms, Some(0.0));
        assert_eq!(calibrated.score, Some(100.0));

        let statistics = score_session(
            &expected,
            &[
                obs(-10.0, Instrument::Snare),
                obs(1020.0, Instrument::Snare),
            ],
            60.0,
            0.0,
            0.0,
        );
        assert_eq!(statistics.signed_mean_error_ms, Some(5.0));
        assert_eq!(statistics.mean_abs_error_ms, Some(15.0));
        assert_eq!(statistics.timing_consistency_ms, Some(15.0));

        let empty = score_session(&[], &[obs(0.0, Instrument::Snare)], 60.0, 0.0, 0.0);
        assert_eq!(empty.score, None);
        assert_eq!(empty.extras, 1);
        assert_eq!(empty.timing_consistency_ms, None);

        let hundred = expected_sequence(100, 0.5);
        let almost_perfect = hundred
            .iter()
            .enumerate()
            .map(|(index, hit)| {
                obs(
                    hit.beat * 1000.0 + if index == 0 { 20.000_001 } else { 0.0 },
                    hit.instrument,
                )
            })
            .collect::<Vec<_>>();
        let rounded = score_session(&hundred, &almost_perfect, 60.0, 0.0, 0.0);
        assert_eq!(rounded.score, Some(100.0));
        assert_ne!(rounded.results[0].judgement, Judgement::Perfect);
    }
    fn dense_expected(count: usize, spacing_ms: f64) -> Vec<ExpectedHit> {
        let template = paradiddle().hits[0].clone();
        (0..count)
            .map(|index| ExpectedHit {
                id: format!("dense-{index}"),
                beat: index as f64 * spacing_ms / 1000.0,
                notation_beat: index as f64 * spacing_ms / 1000.0,
                tick: index as u64,
                ..template.clone()
            })
            .collect()
    }

    #[derive(Clone, Default)]
    struct ReferencePlan {
        utility: i32,
        matches: usize,
        exact: usize,
        error_ns: i64,
        pairs: Vec<(usize, usize)>,
    }

    fn reference_preferred(candidate: &ReferencePlan, current: &ReferencePlan) -> bool {
        candidate.utility > current.utility
            || (candidate.utility == current.utility
                && (candidate.matches > current.matches
                    || (candidate.matches == current.matches
                        && (candidate.exact > current.exact
                            || (candidate.exact == current.exact
                                && (candidate.error_ns < current.error_ns
                                    || (candidate.error_ns == current.error_ns
                                        && candidate.pairs < current.pairs)))))))
    }

    fn reference_local_plan(
        expected: &[ExpectedHit],
        targets: &[f64],
        observed: &[ObservedHit],
        expected_indices: &[usize],
        observed_indices: &[usize],
        config: ScoringConfig,
    ) -> ReferencePlan {
        #[allow(clippy::too_many_arguments)]
        fn visit(
            expected: &[ExpectedHit],
            targets: &[f64],
            observed: &[ObservedHit],
            expected_indices: &[usize],
            observed_indices: &[usize],
            config: ScoringConfig,
            expected_cursor: usize,
            observed_cursor: usize,
            plan: &mut ReferencePlan,
            best: &mut ReferencePlan,
        ) {
            if expected_cursor == expected_indices.len() {
                if reference_preferred(plan, best) {
                    *best = plan.clone();
                }
                return;
            }
            visit(
                expected,
                targets,
                observed,
                expected_indices,
                observed_indices,
                config,
                expected_cursor + 1,
                observed_cursor,
                plan,
                best,
            );
            let expected_index = expected_indices[expected_cursor];
            for candidate in observed_cursor..observed_indices.len() {
                let observed_index = observed_indices[candidate];
                let error = observed[observed_index].timestamp_ms - targets[expected_index];
                if error.abs() > config.boundaries().2 {
                    continue;
                }
                let utility = config.note_score(error).round() as i32
                    + SCORING_INVALID_HIT_PENALTY.round() as i32;
                let exact = usize::from(
                    observed[observed_index].raw_note == Some(expected[expected_index].note),
                );
                plan.utility += utility;
                plan.matches += 1;
                plan.exact += exact;
                plan.error_ns += (error.abs() * 1_000_000.0).round() as i64;
                plan.pairs.push((expected_index, observed_index));
                visit(
                    expected,
                    targets,
                    observed,
                    expected_indices,
                    observed_indices,
                    config,
                    expected_cursor + 1,
                    candidate + 1,
                    plan,
                    best,
                );
                plan.pairs.pop();
                plan.error_ns -= (error.abs() * 1_000_000.0).round() as i64;
                plan.exact -= exact;
                plan.matches -= 1;
                plan.utility -= utility;
            }
        }
        let mut best = ReferencePlan::default();
        visit(
            expected,
            targets,
            observed,
            expected_indices,
            observed_indices,
            config,
            0,
            0,
            &mut ReferencePlan::default(),
            &mut best,
        );
        best
    }

    fn reference_v4_assignments(
        expected: &[ExpectedHit],
        observed: &[ObservedHit],
        config: ScoringConfig,
    ) -> Vec<Option<usize>> {
        let targets = expected
            .iter()
            .map(|hit| elapsed_ms_at_beat(hit.beat, 60.0, &[]))
            .collect::<Vec<_>>();
        let mut expected_order = (0..expected.len()).collect::<Vec<_>>();
        expected_order.sort_by(|left, right| {
            targets[*left]
                .total_cmp(&targets[*right])
                .then(left.cmp(right))
        });
        let mut confirmed = vec![false; expected.len()];
        let mut consumed = vec![false; observed.len()];
        let mut assignments = vec![None; expected.len()];
        for current in expected_order {
            let watermark = targets[current] + 2.0 * config.boundaries().2 + 0.001;
            let instrument = expected[current].instrument;
            let mut observed_indices = observed
                .iter()
                .enumerate()
                .filter(|(index, hit)| {
                    !consumed[*index]
                        && hit.instrument == instrument
                        && hit.timestamp_ms <= watermark
                })
                .map(|(index, _)| index)
                .collect::<Vec<_>>();
            observed_indices.sort_by(|left, right| {
                observed[*left]
                    .timestamp_ms
                    .total_cmp(&observed[*right].timestamp_ms)
                    .then(left.cmp(right))
            });
            let mut expected_indices = expected
                .iter()
                .enumerate()
                .filter(|(index, hit)| !confirmed[*index] && hit.instrument == instrument)
                .filter(|(index, _)| {
                    targets[*index] <= targets[current] + 2.0 * config.boundaries().2 + 0.000_001
                })
                .filter(|(index, _)| {
                    observed_indices.iter().any(|observed_index| {
                        (observed[*observed_index].timestamp_ms - targets[*index]).abs()
                            <= config.boundaries().2
                    })
                })
                .map(|(index, _)| index)
                .collect::<Vec<_>>();
            if !expected_indices.contains(&current) {
                expected_indices.push(current);
            }
            expected_indices.sort_by(|left, right| {
                targets[*left]
                    .total_cmp(&targets[*right])
                    .then(left.cmp(right))
            });
            let plan = reference_local_plan(
                expected,
                &targets,
                observed,
                &expected_indices,
                &observed_indices,
                config,
            );
            if let Some(observed_index) =
                plan.pairs
                    .iter()
                    .find_map(|(expected_index, observed_index)| {
                        (*expected_index == current).then_some(*observed_index)
                    })
            {
                assignments[current] = Some(observed_index);
                consumed[observed_index] = true;
            }
            confirmed[current] = true;
        }
        assignments
    }

    #[test]
    fn v4_incremental_engine_matches_independent_short_sequence_reference() {
        let expected = dense_expected(3, 62.5);
        let candidates = [-100.0, -50.0, 0.0, 50.0, 100.0, 150.0, 200.0, 250.0];
        for first in 0..candidates.len() {
            for second in first..candidates.len() {
                for third in second..candidates.len() {
                    let observed = [first, second, third]
                        .map(|index| obs(candidates[index], Instrument::Snare));
                    let reference =
                        reference_v4_assignments(&expected, &observed, ScoringConfig::default())
                            .into_iter()
                            .map(|assignment| assignment.map(|index| observed[index].timestamp_ms))
                            .collect::<Vec<_>>();
                    let summary = score_session(&expected, &observed, 60.0, 0.0, 0.0);
                    let actual = summary.results[..expected.len()]
                        .iter()
                        .map(|result| result.observed_ms)
                        .collect::<Vec<_>>();
                    assert_eq!(actual, reference, "case {first}/{second}/{third}");
                }
            }
        }
    }

    #[test]
    fn v4_engine_matches_independent_reference_across_spacings_and_configured_windows() {
        let configs = [
            ScoringConfig::default(),
            ScoringConfig {
                perfect_ms: 10.0,
                good_ms: 30.0,
                ..ScoringConfig::default()
            },
            ScoringConfig {
                perfect_ms: 40.0,
                good_ms: 60.0,
                ..ScoringConfig::default()
            },
        ];
        let candidates = [
            -120.0, -60.0, -20.0, 0.0, 20.0, 60.0, 120.0, 180.0, 240.0, 300.0, 420.0, 480.0,
        ];
        for spacing in [50.0, 100.0, 200.0] {
            let expected = dense_expected(3, spacing);
            for config in configs {
                for first in 0..candidates.len() {
                    for second in first..candidates.len() {
                        for third in second..candidates.len() {
                            let observed = [first, second, third]
                                .map(|index| obs(candidates[index], Instrument::Snare));
                            let reference = reference_v4_assignments(&expected, &observed, config)
                                .into_iter()
                                .map(|assignment| {
                                    assignment.map(|index| observed[index].timestamp_ms)
                                })
                                .collect::<Vec<_>>();
                            let summary = score_session_with_config(
                                &expected, &observed, 60.0, 0.0, 0.0, config,
                            );
                            let actual = summary.results[..expected.len()]
                                .iter()
                                .map(|result| result.observed_ms)
                                .collect::<Vec<_>>();
                            assert_eq!(
                                actual, reference,
                                "spacing {spacing} config {config:?} case {first}/{second}/{third}"
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn v4_grace_cluster_matches_independent_reference() {
        // A flam: the grace stroke is an ordinary scored candidate slightly
        // before its principal, so its overlapping window is resolved by the
        // same ordered score-first reference, with no grace-specific window.
        let mut expected = dense_expected(2, 30.0);
        expected[0].grace = true;
        expected[1].beat = 0.03;
        let mut later = dense_expected(1, 130.0).remove(0);
        later.beat = 0.13;
        later.id = "grace-principal-later".into();
        expected.push(later);
        let candidates = [-20.0, 0.0, 10.0, 30.0, 40.0, 60.0, 100.0, 130.0, 160.0];
        for first in 0..candidates.len() {
            for second in first..candidates.len() {
                for third in second..candidates.len() {
                    let observed = [first, second, third]
                        .map(|index| obs(candidates[index], Instrument::Snare));
                    let reference =
                        reference_v4_assignments(&expected, &observed, ScoringConfig::default())
                            .into_iter()
                            .map(|assignment| assignment.map(|index| observed[index].timestamp_ms))
                            .collect::<Vec<_>>();
                    let summary = score_session(&expected, &observed, 60.0, 0.0, 0.0);
                    let actual = summary.results[..expected.len()]
                        .iter()
                        .map(|result| result.observed_ms)
                        .collect::<Vec<_>>();
                    assert_eq!(actual, reference, "grace case {first}/{second}/{third}");
                }
            }
        }
    }

    #[test]
    fn v4_score_first_locality_prefers_nine_perfect_hits_over_a_shifted_chain() {
        let expected = dense_expected(10, 62.5);
        let mut observed = expected
            .iter()
            .enumerate()
            .filter(|(index, _)| *index != 3)
            .map(|(_, hit)| obs(hit.beat * 1000.0 + 5.0, Instrument::Snare))
            .collect::<Vec<_>>();
        observed.push(obs(
            expected.last().unwrap().beat * 1000.0 + 70.0,
            Instrument::Snare,
        ));
        let summary = score_session(&expected, &observed, 60.0, 0.0, 0.0);
        assert_eq!(summary.score, Some(85.0));
        assert_eq!(summary.matched, 9);
        assert_eq!(summary.missed, 1);
        assert_eq!(summary.extras, 1);
        assert_eq!(summary.results[3].judgement, Judgement::Missed);
        assert!(
            summary.results[4..10]
                .iter()
                .all(|result| result.judgement == Judgement::Perfect)
        );
    }

    #[test]
    fn v4_confirmed_updates_are_emitted_once_from_the_single_result_store() {
        let expected = dense_expected(2, 100.0);
        let mut scorer =
            IncrementalScorer::new(&expected, 60.0, 0.0, ScoringConfig::default(), &[]);
        for hit in &expected {
            scorer
                .observe(obs(hit.beat * 1000.0, Instrument::Snare), hit.beat * 1000.0)
                .unwrap();
        }
        scorer.advance_event_time(1_000.0).unwrap();
        let first = scorer.take_feedback_update().unwrap();
        assert_eq!(first.iter().filter(|item| item.confirmed).count(), 2);
        assert_eq!(scorer.confirmed_order.len(), 2);
        assert_eq!(
            scorer
                .expected_results
                .iter()
                .filter(|result| result.is_some())
                .count(),
            2
        );
        let second = scorer.take_feedback_update().unwrap();
        assert!(second.iter().all(|item| !item.confirmed));
    }

    #[test]
    fn v4_miss_confirms_only_after_the_inclusive_late_boundary() {
        let expected = dense_expected(1, 100.0);
        let mut scorer =
            IncrementalScorer::new(&expected, 60.0, 1_000.0, ScoringConfig::default(), &[]);
        scorer.advance_event_time(1_200.0).unwrap();
        assert!(scorer.feedback().unwrap().is_empty());
        scorer.advance_event_time(1_200.001).unwrap();
        let feedback = scorer.feedback().unwrap();
        assert_eq!(feedback.len(), 1);
        assert!(feedback[0].confirmed);
        assert_eq!(feedback[0].result.judgement, Judgement::Missed);
    }

    #[test]
    fn v4_confirmed_miss_cannot_be_reopened_by_late_delivery() {
        let expected = dense_expected(1, 100.0);
        let mut scorer =
            IncrementalScorer::new(&expected, 60.0, 0.0, ScoringConfig::default(), &[]);
        // Past the note's decision frontier, so the note is confirmed as a miss
        // and no unconfirmed note can reach the late delivery.
        scorer.advance_event_time(300.001).unwrap();
        let outcome = scorer
            .observe(obs(100.0, Instrument::Snare), 100.0)
            .unwrap();
        assert!(matches!(outcome, DeliveryOutcome::Quarantined { .. }));
        assert_eq!(scorer.quarantined(), 1);
        assert_eq!(scorer.recovered(), 0);
        assert_eq!(scorer.summary().missed, 1);
    }

    #[test]
    fn v4_delivery_contract_matrix_matches_the_documented_grace_and_calibration_bound() {
        // Issue 382 (T2 matrix, from #347 F2/§11): receipt delay is the gap
        // between an event's own time and the frame watermark at delivery.
        // main.rs advances that watermark at
        // `audible now - max(calibration, 0) - SCORING_DELIVERY_GRACE_MS`,
        // while an event reaches the scorer at `event time - calibration`.
        // The scorer itself only enforces `event >= watermark`, so this test
        // pins the resulting tolerated delay, `32 + max(C, 0) - C`, and the
        // integrity outcome on both sides of it for every calibration sign.
        // Issue 416 adds the bounded-attribution case: a delivery behind that
        // watermark is still recovered while an unconfirmed note's matching
        // window reaches it, and only becomes a quarantine once the note is
        // settled.
        const GRACE_MS: f64 = 32.0;
        const TARGET_MS: f64 = 1_000.0;
        const MATCH_MS: f64 = DEFAULT_MATCH_MS;
        for calibration in [-60.0_f64, 0.0, 45.0] {
            let tolerated = GRACE_MS + calibration.max(0.0) - calibration;
            for delay in [
                0.0,
                8.0,
                16.0,
                32.0,
                33.0,
                64.0,
                tolerated,
                tolerated + 1.0,
                150.0,
                350.0,
            ] {
                let expected = dense_expected(1, 1_000.0);
                let mut scorer = IncrementalScorer::new(
                    &expected,
                    60.0,
                    TARGET_MS,
                    ScoringConfig::default(),
                    &[],
                );
                let event_ms = TARGET_MS - calibration;
                let watermark = TARGET_MS + delay - calibration.max(0.0) - GRACE_MS;
                scorer.advance_event_time(watermark).unwrap();
                let accepted = delay <= tolerated + 0.000_001;
                // The single note stays unconfirmed until its decision
                // frontier, target + 2 * match, passes the watermark.
                let reachable = (TARGET_MS - event_ms).abs() <= MATCH_MS + 0.000_001
                    && watermark <= TARGET_MS + 2.0 * MATCH_MS + 0.000_001;
                let recovered = !accepted && reachable;
                let result = scorer.observe(obs(event_ms, Instrument::Snare), event_ms);
                let outcome = result.expect("finite event time is never a scoring failure");
                let scored = accepted || recovered;
                assert_eq!(
                    matches!(
                        outcome,
                        DeliveryOutcome::Accepted | DeliveryOutcome::Recovered { .. }
                    ),
                    scored,
                    "calibration {calibration} ms, receipt delay {delay} ms (tolerated {tolerated} ms)"
                );
                if accepted {
                    assert_eq!(outcome, DeliveryOutcome::Accepted);
                } else if recovered {
                    assert!(matches!(
                        outcome,
                        DeliveryOutcome::Recovered { event_ms: recorded, watermark_ms }
                            if recorded == event_ms && watermark_ms == watermark
                    ));
                    assert_eq!(scorer.recovered(), 1);
                    assert_eq!(scorer.quarantined(), 0);
                } else {
                    // Issue 376 quarantine policy: a delivery behind the
                    // frontier with no reachable open note is dropped, not an
                    // attempt-ending error.
                    assert!(matches!(outcome, DeliveryOutcome::Quarantined { .. }));
                    assert_eq!(scorer.quarantined(), 1);
                    assert_eq!(scorer.recovered(), 0);
                }
                // A delayed delivery never replaces a settled decision with a
                // second one: the note is either matched exactly once or
                // remains a single miss.
                let summary = scorer.finish().unwrap();
                assert_eq!(summary.matched, usize::from(scored));
                assert_eq!(summary.missed, 1 - usize::from(scored));
                assert_eq!(summary.extras, 0);
            }
        }
    }

    #[test]
    fn v4_late_attributable_delivery_is_recovered_and_scored_once() {
        // Issue 416: a late event behind the watermark is accepted when an
        // unconfirmed note of the correct instrument still reaches it. It is
        // scored against that note with its original timestamp, exactly once.
        let expected = dense_expected(2, 1_000.0);
        let mut scorer =
            IncrementalScorer::new(&expected, 60.0, 0.0, ScoringConfig::default(), &[]);
        // The first note is settled; the second is still open at 1 000 ms.
        scorer.advance_event_time(1_150.0).unwrap();
        // Attribution routing stays watermark-gated, while the delivery path
        // can still recover the hit for the open note.
        assert!(!scorer.can_attribute(1_000.0, Instrument::Snare));
        assert!(scorer.reaches_unconfirmed(1_000.0, Instrument::Snare));
        let outcome = scorer
            .observe(obs(1_000.0, Instrument::Snare), 1_000.0)
            .unwrap();
        assert!(matches!(
            outcome,
            DeliveryOutcome::Recovered { event_ms, watermark_ms }
                if event_ms == 1_000.0 && watermark_ms == 1_150.0
        ));
        assert_eq!(scorer.recovered(), 1);
        assert_eq!(scorer.quarantined(), 0);
        let summary = scorer.finish().unwrap();
        // One decision for the recovered event, one settled miss for the
        // first note: never a second decision for the same note.
        assert_eq!(summary.matched, 1);
        assert_eq!(summary.missed, 1);
        assert_eq!(summary.extras, 0);
        assert_eq!(summary.results[1].judgement, Judgement::Perfect);
        assert_eq!(summary.results[1].error_ms, Some(0.0));
    }

    #[test]
    fn v4_late_non_attributable_delivery_is_quarantined_without_changing_confirmed_results() {
        // Issue 416: attribution also requires the correct instrument. A late
        // event with no reachable unconfirmed note stays quarantined, and the
        // confirmed per-note results remain bit-identical to the run without
        // it.
        let expected = dense_expected(2, 1_000.0);
        let run = |late: bool| {
            let mut scorer =
                IncrementalScorer::new(&expected, 60.0, 0.0, ScoringConfig::default(), &[]);
            scorer.advance_event_time(1_150.0).unwrap();
            if late {
                // Same time as the open snare note, but the kick cannot be
                // attributed to it.
                let outcome = scorer
                    .observe(obs(1_000.0, Instrument::Kick), 1_000.0)
                    .unwrap();
                assert!(matches!(
                    outcome,
                    DeliveryOutcome::Quarantined { event_ms, watermark_ms }
                        if event_ms == 1_000.0 && watermark_ms == 1_150.0
                ));
            }
            let summary = scorer.finish().unwrap();
            (
                summary,
                scorer.quarantined(),
                scorer.recovered(),
                scorer.feedback().unwrap(),
            )
        };
        let (baseline, baseline_quarantined, baseline_recovered, baseline_results) = run(false);
        let (with_late, late_quarantined, late_recovered, late_results) = run(true);
        assert_eq!(baseline_quarantined, 0);
        assert_eq!(baseline_recovered, 0);
        assert_eq!(late_quarantined, 1);
        assert_eq!(late_recovered, 0);
        // Confirmed per-note results are bit-identical: the late delivery is
        // not a second decision for any settled note.
        assert_eq!(late_results, baseline_results);
        assert_eq!(with_late, baseline);
        assert_eq!(with_late.missed, 2);
        assert_eq!(with_late.extras, 0);
    }

    #[test]
    fn v4_unrecoverable_scoring_errors_still_stop_the_run() {
        // Quarantine only covers late delivery: a non-finite event time is
        // still a genuine error the attempt cannot continue through.
        let expected = dense_expected(1, 1_000.0);
        let mut scorer =
            IncrementalScorer::new(&expected, 60.0, 0.0, ScoringConfig::default(), &[]);
        assert_eq!(
            scorer.observe(obs(f64::NAN, Instrument::Snare), f64::NAN),
            Err(IncrementalScoringError::NonFiniteTime)
        );
        assert_eq!(scorer.quarantined(), 0);
    }

    #[test]
    fn v4_retained_ledger_attributes_a_boundary_hit_after_the_handoff() {
        // Issue 158: one 4/4 bar of 16 snare sixteenths at 60 BPM. A seamless
        // handoff fires 260 ms before the boundary - before the final note's
        // target - so the previous attempt's ledger must still attribute that
        // correctly timed hit after the handoff, and the handoff must not act
        // on results that are not complete yet.
        let expected = dense_expected(16, 250.0);
        let mut scorer =
            IncrementalScorer::new(&expected, 60.0, 0.0, ScoringConfig::default(), &[]);
        for hit in expected.iter().take(15) {
            scorer
                .observe(obs(hit.beat * 1000.0, Instrument::Snare), hit.beat * 1000.0)
                .unwrap();
        }
        // Handoff watermark: 260 ms before the boundary.
        scorer.advance_event_time(3_740.0).unwrap();
        assert_eq!(scorer.unsettled_expected(), 1);
        // The final hit arrives 0.9 ms after its target, after the handoff:
        // the retained ledger owns it by its covering matching window.
        assert!(scorer.can_attribute(3_750.9, Instrument::Snare));
        scorer
            .observe(obs(3_750.9, Instrument::Snare), 3_750.9)
            .unwrap();
        let summary = scorer.finish().unwrap();
        assert_eq!(summary.matched, 16);
        assert_eq!(summary.missed, 0);
        assert_eq!(summary.extras, 0);
        assert_eq!(summary.score, Some(100.0));
        // Once every expected note is settled, the retained ledger owns
        // nothing more: later hits route to the successor ledger.
        assert_eq!(scorer.unsettled_expected(), 0);
        assert!(!scorer.can_attribute(3_950.0, Instrument::Snare));
    }

    #[test]
    fn v4_retained_ledger_quarantines_late_delivery_after_its_note_settles() {
        // Issue 158 review, refined by issue 416: a boundary hit that arrives
        // within the matching window but behind the settled watermark routes
        // to the successor ledger. Once the retained note itself is settled,
        // the late hit can no longer be attributed and must not reopen or
        // double-count a decided note.
        let expected = dense_expected(16, 250.0);
        let mut scorer =
            IncrementalScorer::new(&expected, 60.0, 0.0, ScoringConfig::default(), &[]);
        for hit in expected.iter().take(15) {
            scorer
                .observe(obs(hit.beat * 1000.0, Instrument::Snare), hit.beat * 1000.0)
                .unwrap();
        }
        scorer.advance_event_time(3_740.0).unwrap();
        // Exactly at the watermark: still attributable (the inclusive
        // watermark boundary guards only deliveries strictly behind it).
        assert!(scorer.can_attribute(3_740.0, Instrument::Snare));
        // Past the final note's decision frontier: the note is settled, so a
        // hit at its target is a late delivery with no reachable open note.
        scorer.advance_event_time(3_951.0).unwrap();
        assert!(!scorer.can_attribute(3_750.9, Instrument::Snare));
        assert!(matches!(
            scorer
                .observe(obs(3_750.9, Instrument::Snare), 3_750.9)
                .unwrap(),
            DeliveryOutcome::Quarantined { .. }
        ));
        assert_eq!(scorer.quarantined(), 1);
        assert_eq!(scorer.recovered(), 0);
        // The unconfirmed note stays a single decision: missed at finish.
        let summary = scorer.finish().unwrap();
        assert_eq!(summary.matched, 15);
        assert_eq!(summary.missed, 1);
    }

    #[test]
    fn v4_retained_ledger_accepts_a_valid_late_boundary_hit() {
        // Issue 158 review: valid late delivery across the retained ledger.
        // The final hit arrives 40 ms after its target - within the matching
        // window, before the miss frontier - and must still be counted.
        let expected = dense_expected(16, 250.0);
        let mut scorer =
            IncrementalScorer::new(&expected, 60.0, 0.0, ScoringConfig::default(), &[]);
        for hit in expected.iter().take(15) {
            scorer
                .observe(obs(hit.beat * 1000.0, Instrument::Snare), hit.beat * 1000.0)
                .unwrap();
        }
        scorer.advance_event_time(3_740.0).unwrap();
        assert!(scorer.can_attribute(3_790.0, Instrument::Snare));
        scorer
            .observe(obs(3_790.0, Instrument::Snare), 3_790.0)
            .unwrap();
        let summary = scorer.finish().unwrap();
        assert_eq!(summary.matched, 16);
        assert_eq!(summary.missed, 0);
        assert_eq!(summary.extras, 0);
        assert_eq!(summary.results[15].judgement, Judgement::Good);
    }

    #[test]
    fn v4_retained_ledger_routes_boundary_hits_by_instrument_identity() {
        // Issue 158 review: attribution matches by expected identity, so a
        // foreign instrument at the boundary is not consumed by the retained
        // ledger even inside the window, while the expected instrument is.
        let mut expected = dense_expected(16, 250.0);
        expected[15].instrument = Instrument::Kick;
        let mut scorer =
            IncrementalScorer::new(&expected, 60.0, 0.0, ScoringConfig::default(), &[]);
        for hit in expected.iter().take(15) {
            scorer
                .observe(obs(hit.beat * 1000.0, Instrument::Snare), hit.beat * 1000.0)
                .unwrap();
        }
        scorer.advance_event_time(3_740.0).unwrap();
        // A snare strike at the final kick's target cannot match it and is
        // left for the successor ledger to classify as an extra.
        assert!(!scorer.can_attribute(3_750.9, Instrument::Snare));
        // The expected kick inside the same window is attributable.
        assert!(scorer.can_attribute(3_750.9, Instrument::Kick));
        scorer
            .observe(obs(3_750.9, Instrument::Kick), 3_750.9)
            .unwrap();
        let summary = scorer.finish().unwrap();
        assert_eq!(summary.matched, 16);
        assert_eq!(summary.missed, 0);
        assert_eq!(summary.extras, 0);
    }

    #[test]
    fn v4_retained_ledger_routes_latency_calibrated_boundary_hits() {
        // Issue 158 review: input latency calibration shifts every hit's
        // authoritative event time backwards, so the retained ledger's
        // matching window must be probed with the calibrated time - exactly
        // as the web hit turn does - and not with the raw arrival timestamp.
        // A boundary hit that arrives well after the handoff (and after the
        // target plus the full matching window in raw time) is still a
        // perfect on-time hit once calibrated, and it must be routed to the
        // retained ledger, counted exactly once, and never misattributed by
        // its raw time.
        let expected = dense_expected(16, 250.0);
        let mut scorer =
            IncrementalScorer::new(&expected, 60.0, 0.0, ScoringConfig::default(), &[]);
        for hit in expected.iter().take(15) {
            scorer
                .observe(obs(hit.beat * 1000.0, Instrument::Snare), hit.beat * 1000.0)
                .unwrap();
        }
        scorer.advance_event_time(3_740.0).unwrap();
        let latency_ms = 100.0;
        // The raw Web MIDI timestamp is late by the latency shift; the
        // calibrated event time is the hit's true time 0.9 ms after its
        // target.
        let raw_ms = 3_750.9 + latency_ms;
        let calibrated_ms = raw_ms - latency_ms;
        // Routing by the raw timestamp would miss the window entirely and
        // hand the hit to the successor ledger, where it is an unusable
        // early extra: the calibrated time is the only authoritative probe.
        assert!(!scorer.can_attribute(raw_ms, Instrument::Snare));
        assert!(scorer.can_attribute(calibrated_ms, Instrument::Snare));
        scorer
            .observe(obs(calibrated_ms, Instrument::Snare), calibrated_ms)
            .unwrap();
        let summary = scorer.finish().unwrap();
        assert_eq!(summary.matched, 16);
        assert_eq!(summary.missed, 0);
        assert_eq!(summary.extras, 0);
        assert_eq!(summary.results[15].judgement, Judgement::Perfect);
        assert!(
            (summary.results[15].error_ms.unwrap() - 0.9).abs() < 1e-6,
            "calibrated error, not the raw arrival shift"
        );
    }

    #[test]
    fn v4_retained_ledger_survives_a_tempo_change_retime_across_the_boundary() {
        // Issue 158 review: a tempo change while the previous attempt's
        // ledger is still draining retimes the unconfirmed notes' targets on
        // the new tempo. The retained ledger's boundary ownership must
        // follow the retimed target: the final hit at its new tempo's true
        // time stays attributable to the old ledger, is observed there
        // against the retimed target, and still yields a complete clean
        // summary.
        let expected = dense_expected(16, 250.0);
        let mut scorer =
            IncrementalScorer::new(&expected, 60.0, 0.0, ScoringConfig::default(), &[]);
        for hit in expected.iter().take(15) {
            scorer
                .observe(obs(hit.beat * 1000.0, Instrument::Snare), hit.beat * 1000.0)
                .unwrap();
        }
        scorer.advance_event_time(3_740.0).unwrap();
        // The tempo halves across the boundary: the unconfirmed final note's
        // target moves from 3 750 ms to 7 500 ms, past the settled
        // watermark.
        let retimed_map = [TempoChange {
            tick: 0,
            beat: 0.0,
            bpm: 30.0,
        }];
        // The web tempo change passes the new tempo together with a tempo
        // map starting at that tempo, so the effective event tempo halves.
        scorer.retime(30.0, &retimed_map);
        assert_eq!(scorer.unsettled_expected(), 1);
        // The retimed ledger still owns the boundary hit at the new target,
        // and it rejects nothing: the hit inside the retimed window is a
        // perfect on-time hit of the retained attempt.
        assert!(scorer.can_attribute(7_500.9, Instrument::Snare));
        assert!(!scorer.can_attribute(3_750.9, Instrument::Snare));
        scorer
            .observe(obs(7_500.9, Instrument::Snare), 7_500.9)
            .unwrap();
        let summary = scorer.finish().unwrap();
        assert_eq!(summary.matched, 16);
        assert_eq!(summary.missed, 0);
        assert_eq!(summary.extras, 0);
        assert_eq!(summary.results[15].judgement, Judgement::Perfect);
    }

    #[test]
    fn v4_retime_settles_every_unconfirmed_note_even_when_targets_reorder() {
        // A retime can move unconfirmed targets before already-confirmed ones.
        // The next-note cursor must follow the first unconfirmed note in the
        // retimed order, not a binary partition that assumes confirmed notes
        // form a prefix (they no longer do). Otherwise an unconfirmed note
        // between two confirmed ones is never finalized.
        let mut expected = dense_expected(7, 1_000.0);
        let mut last = dense_expected(1, 1_000.0).remove(0);
        last.beat = 20.0;
        last.id = "retime-last".into();
        expected.push(last);
        let mut scorer =
            IncrementalScorer::new(&expected, 60.0, 0.0, ScoringConfig::default(), &[]);
        scorer.advance_event_time(5_200.001).unwrap();
        assert_eq!(scorer.unsettled_expected(), 2);
        let retimed_map = [
            TempoChange {
                tick: 0,
                beat: 0.0,
                bpm: 720.0,
            },
            TempoChange {
                tick: 3_120,
                beat: 6.5,
                bpm: 30.0,
            },
        ];
        scorer.retime(720.0, &retimed_map);
        let summary = scorer.finish().unwrap();
        assert_eq!(summary.expected, expected.len());
        assert_eq!(summary.results.len(), expected.len());
        assert_eq!(scorer.unsettled_expected(), 0);
    }

    #[test]
    fn v4_retime_reordered_confirmed_note_cannot_make_a_late_event_attributable() {
        // A retime can move an unconfirmed target before already-confirmed
        // ones. Reachability must only consider unconfirmed notes: a hit
        // behind the watermark that falls inside a confirmed note's window is
        // not attributable and stays quarantined, exactly as without it.
        let mut expected = dense_expected(7, 1_000.0);
        let mut last = dense_expected(1, 1_000.0).remove(0);
        last.beat = 20.0;
        last.id = "retime-last".into();
        expected.push(last);
        let run = |late: bool| {
            let mut scorer =
                IncrementalScorer::new(&expected, 60.0, 0.0, ScoringConfig::default(), &[]);
            scorer.advance_event_time(5_200.001).unwrap();
            let retimed_map = [
                TempoChange {
                    tick: 0,
                    beat: 0.0,
                    bpm: 720.0,
                },
                TempoChange {
                    tick: 3_120,
                    beat: 6.5,
                    bpm: 30.0,
                },
            ];
            scorer.retime(720.0, &retimed_map);
            // The still-open note moved to 500 ms, between confirmed targets
            // at 0 and 1 000 ms. A hit at 1 000 ms is behind the watermark and
            // inside only the confirmed note's window.
            if late {
                assert!(!scorer.reaches_unconfirmed(1_000.0, Instrument::Snare));
                let outcome = scorer
                    .observe(obs(1_000.0, Instrument::Snare), 1_000.0)
                    .unwrap();
                assert!(matches!(
                    outcome,
                    DeliveryOutcome::Quarantined { event_ms, watermark_ms }
                        if event_ms == 1_000.0 && watermark_ms == 5_200.001
                ));
            }
            let summary = scorer.finish().unwrap();
            (
                summary,
                scorer.quarantined(),
                scorer.recovered(),
                scorer.feedback().unwrap(),
            )
        };
        let (baseline, baseline_quarantined, baseline_recovered, baseline_feedback) = run(false);
        let (with_late, late_quarantined, late_recovered, late_feedback) = run(true);
        assert_eq!(baseline_quarantined, 0);
        assert_eq!(baseline_recovered, 0);
        assert_eq!(late_quarantined, 1);
        assert_eq!(late_recovered, 0);
        assert_eq!(late_feedback, baseline_feedback);
        assert_eq!(with_late, baseline);
    }

    #[test]
    fn v4_rebase_origin_keeps_retimed_targets_aligned_with_a_negative_origin() {
        // Pause/resume rebases the scoring origin. The origin can be negative
        // (practice started at a later bar than the performance clock) and the
        // exercise can change tempo, so the unconfirmed notes must follow the
        // new origin through the tempo map - a shifted target either side of a
        // tempo change would otherwise turn a correct hit into a miss.
        let expected = dense_expected(2, 4_000.0);
        let tempo_map = [
            TempoChange {
                tick: 0,
                beat: 0.0,
                bpm: 60.0,
            },
            TempoChange {
                tick: 960,
                beat: 2.0,
                bpm: 120.0,
            },
        ];
        let mut scorer = IncrementalScorer::new(
            &expected,
            60.0,
            -5_000.0,
            ScoringConfig::default(),
            &tempo_map,
        );
        let first_target = -5_000.0 + elapsed_ms_at_beat(expected[0].beat, 60.0, &tempo_map);
        scorer
            .observe(obs(first_target, Instrument::Snare), first_target)
            .unwrap();
        scorer
            .advance_event_time(first_target + 2.0 * DEFAULT_MATCH_MS + 1.0)
            .unwrap();
        assert_eq!(scorer.unsettled_expected(), 1);

        let next_origin = -5_500.0;
        scorer.rebase_origin(next_origin);
        assert_eq!(scorer.origin_ms(), next_origin);

        let second_target = next_origin + elapsed_ms_at_beat(expected[1].beat, 60.0, &tempo_map);
        scorer
            .observe(obs(second_target, Instrument::Snare), second_target)
            .unwrap();
        let summary = scorer.finish().unwrap();
        assert_eq!(summary.expected, 2);
        assert_eq!(summary.matched, 2);
        assert_eq!(summary.missed, 0);
        assert_eq!(summary.extras, 0);
    }

    #[test]
    fn v4_per_hit_work_does_not_grow_with_the_expected_set() {
        // Issue #348 F1: the scorer used to scan every expected and observed
        // note per hit. The count is deterministic work, not wall time.
        let feed = |expected_count: usize| {
            let expected = dense_expected(expected_count, 125.0);
            let mut scorer =
                IncrementalScorer::new(&expected, 60.0, 0.0, ScoringConfig::default(), &[]);
            EXPECTED_SCAN_STEPS.with(|steps| steps.set(0));
            for index in 0..500 {
                let at = index as f64 * 125.0;
                scorer.advance_event_time(at).unwrap();
                scorer.observe(obs(at, Instrument::Snare), at).unwrap();
                scorer.take_feedback_update().unwrap();
            }
            EXPECTED_SCAN_STEPS.with(std::cell::Cell::get)
        };
        let small = feed(500);
        let large = feed(50_000);
        assert!(
            large <= small + 10_000,
            "expected-note scan work grew with the expected set: {small} -> {large}"
        );
    }

    #[test]
    fn v4_settled_observed_hits_are_compacted() {
        // Issue #348 F1: consumed and confirmed-invalid hits are dropped once
        // they outnumber the live ones, so per-tick scans stay proportional to
        // the live window rather than the whole session.
        let expected = dense_expected(4, 250.0);
        let mut scorer =
            IncrementalScorer::new(&expected, 60.0, 0.0, ScoringConfig::default(), &[]);
        for index in 0..200 {
            let at = index as f64 * 10.0;
            scorer.advance_event_time(at).unwrap();
            scorer.observe(obs(at, Instrument::Kick), at).unwrap();
            scorer.take_feedback_update().unwrap();
        }
        scorer.advance_event_time(10_000.0).unwrap();
        assert!(
            scorer.observed.len() < 16,
            "observed retained {} entries",
            scorer.observed.len()
        );
    }

    #[test]
    fn v4_projects_unmatched_hits_before_confirming_them() {
        let mut future = dense_expected(1, 100.0);
        future[0].beat = 1.0;
        let mut scorer = IncrementalScorer::new(&future, 60.0, 0.0, ScoringConfig::default(), &[]);
        scorer
            .observe(obs(150.0, Instrument::Snare), 150.0)
            .unwrap();
        let feedback = scorer.feedback().unwrap();
        assert_eq!(feedback.len(), 1);
        assert!(!feedback[0].confirmed);
        assert_eq!(feedback[0].result.judgement, Judgement::Extra);

        let expected = dense_expected(1, 100.0);
        let mut scorer =
            IncrementalScorer::new(&expected, 60.0, 0.0, ScoringConfig::default(), &[]);
        scorer.observe(obs(0.0, Instrument::Kick), 0.0).unwrap();
        let feedback = scorer.feedback().unwrap();
        assert_eq!(feedback.len(), 1);
        assert!(!feedback[0].confirmed);
        assert_eq!(feedback[0].result.judgement, Judgement::WrongInstrument);
    }

    #[test]
    fn v4_batching_does_not_change_admissible_results() {
        let expected = dense_expected(8, 62.5);
        let observed = expected
            .iter()
            .enumerate()
            .filter(|(index, _)| *index != 2)
            .map(|(_, hit)| obs(hit.beat * 1000.0 + 8.0, Instrument::Snare))
            .collect::<Vec<_>>();
        let mut batched =
            IncrementalScorer::new(&expected, 60.0, 0.0, ScoringConfig::default(), &[]);
        for hit in &observed {
            batched.observe(hit.clone(), hit.timestamp_ms).unwrap();
        }
        let batched = batched.finish().unwrap();

        let mut streamed =
            IncrementalScorer::new(&expected, 60.0, 0.0, ScoringConfig::default(), &[]);
        for hit in &observed {
            streamed.observe(hit.clone(), hit.timestamp_ms).unwrap();
            streamed
                .advance_event_time((hit.timestamp_ms - 1.0).max(0.0))
                .unwrap();
        }
        let streamed = streamed.finish().unwrap();
        assert_eq!(streamed, batched);
    }

    #[test]
    fn v4_pathological_simultaneous_cluster_fails_explicitly() {
        let expected = dense_expected(129, 0.0);
        let mut scorer =
            IncrementalScorer::new(&expected, 60.0, 0.0, ScoringConfig::default(), &[]);
        for index in 0..129 {
            let mut hit = obs(0.0, Instrument::Snare);
            hit.raw_note = Some((index % 128) as u8);
            scorer.observe(hit, 0.0).unwrap();
        }
        assert!(matches!(
            scorer.feedback(),
            Err(IncrementalScoringError::Overloaded {
                expected: 129,
                observed: 129
            })
        ));
        assert!(scorer.is_overloaded());
    }
}
