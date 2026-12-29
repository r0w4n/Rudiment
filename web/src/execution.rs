//! Shared practice-execution helpers.
//!
//! These are the pure pieces of the execution lifecycle - origin rebasing,
//! handoff validation, attempt aggregation and test timing helpers. App still
//! owns the incremental scorer, run launch/finish, hit input, pause, reset and
//! the transport lifecycle, which share one ledger and generation across
//! practice modes.

use rudiment_core::learning::{
    AttemptObservation, BarObservation, CanonicalAttemptResult, NoteTimingOutcome,
    NoteTimingRecord, PracticeConditions,
};
use rudiment_core::practice::{
    BarSelection, BarSequence, CountIn, ExecutionStart, ScoringHit, SeamlessTransition, Tempo,
};
use rudiment_core::{
    DEFAULT_MATCH_MS, Exercise, IncrementalScorer, Instrument, Judgement, ObservedHit,
    SCORING_INVALID_HIT_PENALTY, SCORING_VERSION, ScoringFeedback, SessionSummary, TempoChange,
    elapsed_ms_at_beat, performance_rating_with_perfect,
};
#[cfg(test)]
use rudiment_core::{
    ExpectedHit, HitResult, ScoringConfig, beat_at_elapsed_ms, summary_from_results,
};
use std::collections::BTreeMap;
#[cfg(test)]
use std::collections::HashSet;

use crate::RepeatTolerance;
use crate::coach_observation::{DiagnosisBarMap, empty_bar_observation, record_bar_judgement};
#[cfg(test)]
use crate::live_feedback::{LiveJudgement, display_expected_id};
use crate::progress::is_white_mastery_from;
use crate::records::SessionAggregates;

pub(super) fn rebase_hits_for_resume(
    hits: &mut [ObservedHit],
    previous_start_ms: f64,
    next_start_ms: f64,
) {
    let shift = next_start_ms - previous_start_ms;
    for hit in hits {
        hit.timestamp_ms += shift;
    }
}

/// The scoring origin a pause must preserve, or `None` when no run has
/// established one yet.
///
/// Every finite origin is resumable, including a negative one: starting
/// practice at a later bar can place beat 0 before the page's performance
/// clock began. `run_start_ms` uses 0.0 as its "no run yet" sentinel, so its
/// sign cannot decide validity; the live scorer, created in the same transport
/// frame that records the origin, is the reliable indicator.
pub(super) fn resumable_origin(scorer_active: bool, run_start_ms: f64) -> Option<f64> {
    scorer_active.then_some(run_start_ms)
}

/// Whether a strike that arrives during count-in/starting may be scored.
///
/// The origin may legitimately be negative, so validity comes from the live
/// scorer rather than the origin's sign. The timing window still rejects a hit
/// that lands far ahead of the first practice beat.
pub(super) fn count_in_hit_is_scorable(
    scorer_active: bool,
    timestamp_ms: f64,
    first_hit_ms: f64,
) -> bool {
    scorer_active && timestamp_ms >= first_hit_ms - DEFAULT_MATCH_MS
}

/// Whether the retained (outgoing) attempt owns a boundary hit, or the active
/// successor does.
///
/// Both ledgers can reach the same hit at a seamless handoff. Handing it to
/// the retained attempt unconditionally made an exact successor downbeat an
/// extra on the outgoing pass and a miss on the incoming one (issue 773).
/// Attribute the hit to the attempt whose nearest open expected note is
/// closest; on an exact tie the retained attempt keeps it, so a true late hit
/// stays on the note it is late for.
pub(super) fn retained_owns_boundary_hit(
    retained: &IncrementalScorer,
    successor: Option<&IncrementalScorer>,
    calibrated_ms: f64,
    instrument: Instrument,
) -> bool {
    let Some(retained_distance) = retained.attribution_distance_ms(calibrated_ms, instrument)
    else {
        return false;
    };
    match successor.and_then(|scorer| scorer.attribution_distance_ms(calibrated_ms, instrument)) {
        Some(successor_distance) => retained_distance <= successor_distance,
        None => true,
    }
}

/// Whether one of this run's first two expected notes settled as a miss with
/// no drum strike of any instrument inside its scoring window.
pub(super) fn first_two_note_missed(
    feedback: &[ScoringFeedback],
    expected: &[ScoringHit],
    observed: &[ObservedHit],
    latency_ms: f64,
) -> bool {
    feedback.iter().any(|entry| {
        let result = &entry.result;
        if !entry.confirmed
            || !result.missed
            || !expected
                .iter()
                .take(2)
                .any(|hit| result.expected_id.as_deref() == Some(hit.id.presentation_id().as_str()))
        {
            return false;
        }
        let Some(target_ms) = result.expected_timestamp_ms else {
            return false;
        };
        !observed.iter().any(|hit| {
            let calibrated_ms = hit.timestamp_ms - latency_ms;
            calibrated_ms.is_finite() && (calibrated_ms - target_ms).abs() <= result.window_ms
        })
    })
}

/// Resolve the start of a deferred adaptive attempt at its handoff boundary.
///
/// A seamless request is revalidated through the practice engine's
/// [`SeamlessTransition`] against the sequence that just ran. Adopting the
/// transport off the bar grid would desynchronise notation from the clock, so
/// a rejected request falls back to a fresh clock with no preparation instead.
/// A restart keeps its configured count-in unchanged.
pub(super) fn validated_handoff_start(
    exercise: &Exercise,
    running: &BarSequence,
    boundary: f64,
    target_bars: &[usize],
    tempo: Tempo,
    requested: ExecutionStart,
) -> ExecutionStart {
    if !requested.continues_transport() {
        return requested;
    }
    SeamlessTransition::new(
        exercise,
        running,
        boundary,
        &BarSelection::Bars(target_bars.to_vec()),
        tempo,
    )
    .map(|transition| transition.execution_start())
    .unwrap_or_else(|_| ExecutionStart::restart(CountIn::Off))
}

pub(super) fn session_start_ms_at_beat(
    start_ms: f64,
    offset: f64,
    bpm: f64,
    tempo_map: &[TempoChange],
) -> f64 {
    start_ms - elapsed_ms_at_beat(offset, bpm, tempo_map)
}

/// Resolve the authoritative scoring origin for one transport frame.
///
/// The run has exactly one origin: the performance time of timeline beat 0.
/// It is pinned when the run's scorer is created and moves only at an explicit
/// rebase - resuming a paused run, the one-shot cold-start origin correction,
/// or a tempo change during the count-in (which re-projects the first practice
/// beat before any practice history exists). A mid-run tempo change retimes the
/// expected-note map but must not move the origin: the transport's beat axis is
/// already anchored to it, so re-deriving `run_start_ms` from the retimed map
/// would separate it from the scorer and score on-time hits late by the
/// difference. Keeping one origin is the contract;
/// [`IncrementalScorer::retime`] preserves the scorer's origin for the same
/// reason.
pub(super) fn frame_origin_ms(
    scorer_origin: Option<f64>,
    session_start_ms: f64,
    rebase: bool,
) -> f64 {
    match scorer_origin {
        Some(origin) if !rebase => origin,
        _ => session_start_ms,
    }
}

/// Resolve a count-in origin rebase.
///
/// A tempo change during the count-in legitimately moves the first practice
/// beat: the bridge re-projects it on the output clock and the remaining
/// count beats shrink or grow with the new tempo. Before practice begins
/// there is no elapsed practice history to preserve, so the transport anchor
/// is authoritative and the scorer must follow it. Once beat `offset` is
/// reached the origin is pinned again; a mid-run tempo change only retimes the
/// expected-note map. Returns the next origin only when a rebase is required.
pub(super) fn count_in_origin_shift(
    pre_practice: bool,
    scorer_origin: Option<f64>,
    session_start_ms: f64,
) -> Option<f64> {
    match scorer_origin {
        Some(origin) if pre_practice && origin != session_start_ms => Some(session_start_ms),
        _ => None,
    }
}

#[cfg(test)]
pub(super) fn bar_attempt_is_good(
    expected_count: usize,
    matched_expected_count: usize,
    judgements: &[LiveJudgement],
    tolerance: RepeatTolerance,
) -> bool {
    matched_expected_count == expected_count
        && judgements.len() == expected_count
        && judgements.iter().all(|result| {
            result.expected_beat.is_some()
                && match tolerance {
                    RepeatTolerance::Relaxed => matches!(
                        result.judgement,
                        Judgement::Perfect | Judgement::Good | Judgement::Early | Judgement::Late
                    ),
                    RepeatTolerance::Standard => {
                        matches!(result.judgement, Judgement::Perfect | Judgement::Good)
                    }
                    RepeatTolerance::Strict => result.judgement == Judgement::Perfect,
                }
        })
}

#[cfg(test)]
pub(super) fn include_failed_repeat_attempts(
    summary: &mut SessionSummary,
    attempts: &[(usize, Vec<LiveJudgement>)],
) {
    let mut score_sum = summary
        .results
        .iter()
        .filter(|result| result.expected_id.is_some())
        .map(|result| result.note_score)
        .sum::<f64>();
    let mut invalid_hits = summary.extras + summary.wrong_instrument;
    for (expected_count, judgements) in attempts {
        let matched = judgements
            .iter()
            .filter(|judgement| judgement.expected_id.is_some())
            .count();
        summary.expected += *expected_count;
        summary.matched += matched;
        summary.missed += expected_count.saturating_sub(matched);
        for judgement in judgements {
            score_sum += judgement.note_score;
            if judgement.expected_id.is_none() {
                invalid_hits += 1;
                if judgement.judgement == Judgement::WrongInstrument {
                    summary.wrong_instrument += 1;
                } else {
                    summary.extras += 1;
                }
            }
            summary.results.push(HitResult {
                expected_id: judgement.expected_id.clone(),
                expected_beat: judgement.expected_beat,
                expected_timestamp_ms: None,
                observed_ms: None,
                actual_timestamp_ms: None,
                error_ms: (judgement.expected_id.is_some()).then_some(judgement.error_ms),
                window_ms: DEFAULT_MATCH_MS,
                instrument: judgement.instrument,
                midi_note: None,
                judgement: judgement.judgement,
                excellent: judgement.excellent,
                note_score: judgement.note_score,
                missed: false,
            });
        }
        for _ in matched..*expected_count {
            summary.results.push(HitResult {
                expected_id: Some("failed-repeat-miss".into()),
                expected_beat: None,
                expected_timestamp_ms: None,
                observed_ms: None,
                actual_timestamp_ms: None,
                error_ms: None,
                window_ms: DEFAULT_MATCH_MS,
                instrument: Instrument::Unknown,
                midi_note: None,
                judgement: Judgement::Missed,
                excellent: false,
                note_score: 0.0,
                missed: true,
            });
        }
    }
    summary.score = (summary.expected > 0).then(|| {
        (((score_sum - 50.0 * invalid_hits as f64) / summary.expected as f64).clamp(0.0, 100.0)
            * 10.0)
            .round()
            / 10.0
    });
}

/// Running aggregate over the attempt summaries of one repeat-practice run.
///
/// Combining attempt summaries is a pure function, so each attempt is folded
/// into this accumulator instead of being retained. Per-hit results are not
/// kept: every view reads the aggregate fields (and the small counts derived
/// from them), so a run's memory stays constant in the number of attempts.
/// Diagnosis input is folded too: canonical counts plus one count record per
/// performed bar, which is bounded by the selection rather than by attempts.
#[derive(Debug, Clone, Default)]
pub(super) struct RepeatAttemptAggregate {
    pub(super) attempts: usize,
    expected: usize,
    matched: usize,
    extras: usize,
    wrong_instrument: usize,
    score_sum: f64,
    error_count: usize,
    error_sum: f64,
    error_abs_sum: f64,
    error_square_sum: f64,
    expected_results: usize,
    expected_perfect: usize,
    expected_unclean: bool,
    perfect: usize,
    good: usize,
    early: usize,
    late: usize,
    /// Canonical judgement counts over every attempt. `expected` is filled
    /// from the running total when an observation is built.
    canonical: CanonicalAttemptResult,
    /// Per-bar diagnosis counts keyed by source bar. The map is bounded by the
    /// performed selection. `matched_errors_ms` is deliberately not retained:
    /// it grows with attempts, `LearningState` stores only the counts, and the
    /// precision tracker receives the live attempt's errors separately.
    pub(super) bars: BTreeMap<usize, BarObservation>,
    /// Per-note matched timing outcomes keyed by expected note identity
    /// (#677). Bounded by the selection's note positions and outcomes, not by
    /// attempts: repeated notes aggregate their counts.
    note_timing: BTreeMap<(usize, i64, Instrument, NoteTimingOutcome), (u32, usize)>,
}

impl RepeatAttemptAggregate {
    pub(super) fn is_empty(&self) -> bool {
        self.attempts == 0
    }

    /// Folds one completed attempt into the running totals. The arithmetic
    /// mirrors `summary_from_results` so the combined aggregate matches the
    /// previous all-at-once combination.
    pub(super) fn push(
        &mut self,
        summary: &SessionSummary,
        bar_beats: f64,
        performed_bars: &[usize],
    ) {
        self.attempts += 1;
        self.expected += summary.expected;
        let bar_map = DiagnosisBarMap::new(bar_beats, performed_bars);
        // Per-note timing identity folds with the same bar mapping the bar
        // grouping uses, so a looped run's observation keeps the expected
        // note identity the single-attempt path records (#677).
        for record in crate::coach_observation::diagnosis_note_timing(
            &summary.results,
            bar_beats,
            performed_bars,
        ) {
            let entry = self
                .note_timing
                .entry((
                    record.bar,
                    record.offset_micro_beats,
                    record.instrument,
                    record.outcome,
                ))
                .or_insert((0, record.authored_order));
            entry.0 += record.count;
            entry.1 = entry.1.min(record.authored_order);
        }
        for result in &summary.results {
            self.canonical.record(result.judgement);
            if let Some(bar_map) = &bar_map
                && let Some(bar) = result
                    .expected_beat
                    .and_then(|beat| bar_map.source_bar(beat))
            {
                let entry = self
                    .bars
                    .entry(bar)
                    .or_insert_with(|| empty_bar_observation(bar));
                record_bar_judgement(entry, result.judgement);
            }
            if result.judgement == Judgement::Extra {
                self.extras += 1;
            }
            if result.judgement == Judgement::WrongInstrument {
                self.wrong_instrument += 1;
            }
            if result.excellent || result.judgement == Judgement::Perfect {
                self.perfect += 1;
            }
            if result.judgement == Judgement::Good
                || (result.judgement == Judgement::OnTime && !result.excellent)
            {
                self.good += 1;
            }
            if result.judgement == Judgement::Early {
                self.early += 1;
            }
            if result.judgement == Judgement::Late {
                self.late += 1;
            }
            if result.expected_id.is_some() {
                self.expected_results += 1;
                if result.judgement == Judgement::Perfect {
                    self.expected_perfect += 1;
                }
                if !matches!(
                    result.judgement,
                    Judgement::Perfect | Judgement::Good | Judgement::OnTime
                ) {
                    self.expected_unclean = true;
                }
            }
            if let (Some(_), Some(error)) = (&result.expected_id, result.error_ms) {
                self.matched += 1;
                self.score_sum += result.note_score;
                self.error_count += 1;
                self.error_sum += error;
                self.error_abs_sum += error.abs();
                self.error_square_sum += error * error;
            }
        }
    }

    pub(super) fn summary(&self) -> SessionSummary {
        let matched = self.matched;
        let missed = self.expected.saturating_sub(matched);
        let invalid_penalty =
            SCORING_INVALID_HIT_PENALTY * (self.extras + self.wrong_instrument) as f64;
        let score = (self.expected > 0).then(|| {
            (((self.score_sum - invalid_penalty) / self.expected as f64).clamp(0.0, 100.0) * 10.0)
                .round()
                / 10.0
        });
        let mean_abs_error_ms =
            (self.error_count > 0).then(|| self.error_abs_sum / self.error_count as f64);
        let signed_mean_error_ms =
            (self.error_count > 0).then(|| self.error_sum / self.error_count as f64);
        let timing_consistency_ms = signed_mean_error_ms.map(|mean| {
            (self.error_square_sum / self.error_count as f64 - mean * mean)
                .max(0.0)
                .sqrt()
        });
        SessionSummary {
            score,
            matched,
            expected: self.expected,
            missed,
            extras: self.extras,
            wrong_instrument: self.wrong_instrument,
            mean_abs_error_ms,
            signed_mean_error_ms,
            timing_consistency_ms,
            scoring_version: SCORING_VERSION.into(),
            results: Vec::new(),
        }
    }

    pub(super) fn aggregates(&self) -> SessionAggregates {
        let summary = self.summary();
        SessionAggregates {
            perfect: self.perfect,
            good: self.good,
            early: self.early,
            late: self.late,
            mastery: is_white_mastery_from(&summary, self.expected_results, !self.expected_unclean),
            stars: performance_rating_with_perfect(&summary, self.expected_perfect).stars,
        }
    }

    /// The diagnosis observation for the whole repeat run, folded from the
    /// per-attempt evidence exactly as the previous concatenated summary
    /// produced it (minus the unread per-hit error lists).
    pub(super) fn observation(
        &self,
        attempt: u64,
        exercise: &str,
        performed_bars: &[usize],
        conditions: PracticeConditions,
    ) -> AttemptObservation {
        let mut observation =
            AttemptObservation::new(attempt, exercise, performed_bars.to_vec(), conditions);
        let mut canonical = self.canonical;
        canonical.expected = self.expected;
        observation.canonical = canonical;
        observation.bars = self.bars.values().cloned().collect();
        observation.note_timing = self
            .note_timing
            .iter()
            .map(
                |((bar, offset_micro_beats, instrument, outcome), (count, authored_order))| {
                    NoteTimingRecord {
                        bar: *bar,
                        offset_micro_beats: *offset_micro_beats,
                        instrument: *instrument,
                        outcome: *outcome,
                        count: *count,
                        authored_order: *authored_order,
                    }
                },
            )
            .collect();
        observation
    }
}

#[cfg(test)]
pub(super) fn combined_summaries(summaries: &[SessionSummary]) -> SessionSummary {
    let expected = summaries.iter().map(|summary| summary.expected).sum();
    let results = summaries
        .iter()
        .flat_map(|summary| summary.results.iter().cloned())
        .collect();
    summary_from_results(expected, results)
}

pub(super) fn confirmed_attempt_is_good(
    summary: &SessionSummary,
    tolerance: RepeatTolerance,
) -> bool {
    // A rest-only bar expects no notes, so it is a valid attempt that passes
    // exactly when the player stayed silent: every expected note (none) was
    // matched and no extra or wrong-instrument hit occurred. Requiring an
    // expected note would trap such a bar in Repeat-until-Good forever. A
    // bar with notes still has to match all of them, and the per-note
    // tolerance check below applies to the confirmed results.
    summary.matched == summary.expected
        && summary.extras == 0
        && summary.wrong_instrument == 0
        && summary
            .results
            .iter()
            .filter(|result| result.expected_id.is_some())
            .all(|result| match tolerance {
                RepeatTolerance::Relaxed => matches!(
                    result.judgement,
                    Judgement::Perfect | Judgement::Good | Judgement::Early | Judgement::Late
                ),
                RepeatTolerance::Standard => {
                    matches!(result.judgement, Judgement::Perfect | Judgement::Good)
                }
                RepeatTolerance::Strict => result.judgement == Judgement::Perfect,
            })
}

#[cfg(test)]
pub(super) struct LiveTimingContext<'a> {
    pub(super) session_start_ms: f64,
    pub(super) bpm: f64,
    pub(super) tempo_map: &'a [TempoChange],
    pub(super) sequence: &'a BarSequence,
    pub(super) latency_ms: f64,
    pub(super) config: ScoringConfig,
}

#[cfg(test)]
pub(super) fn live_judgement_for_hit(
    expected: &[ExpectedHit],
    matched_expected_ids: &mut HashSet<String>,
    observed: &ObservedHit,
    context: &LiveTimingContext<'_>,
) -> LiveJudgement {
    let actual_beat = beat_at_elapsed_ms(
        observed.timestamp_ms - context.latency_ms - context.session_start_ms,
        context.bpm,
        context.tempo_map,
    );
    let match_ms = context
        .config
        .match_ms
        .max(context.config.good_ms)
        .max(context.config.perfect_ms);
    let timing_error = |hit: &ExpectedHit| {
        observed.timestamp_ms
            - context.latency_ms
            - (context.session_start_ms
                + elapsed_ms_at_beat(hit.beat, context.bpm, context.tempo_map))
    };
    let nearest = expected
        .iter()
        .filter(|hit| {
            hit.instrument == observed.instrument && !matched_expected_ids.contains(&hit.id)
        })
        .filter_map(|hit| {
            let error = timing_error(hit);
            (error.is_finite() && error.abs() <= match_ms).then_some((hit, error))
        })
        .min_by(|(left_hit, left_error), (right_hit, right_error)| {
            left_error
                .abs()
                .total_cmp(&right_error.abs())
                .then_with(|| left_hit.beat.total_cmp(&right_hit.beat))
        });

    if let Some((hit, error_ms)) = nearest {
        matched_expected_ids.insert(hit.id.clone());
        let judgement = context.config.classify(error_ms);
        return LiveJudgement {
            expected_id: Some(display_expected_id(&hit.id)),
            iteration: hit
                .id
                .rsplit_once("-loop")
                .and_then(|(_, suffix)| suffix.parse::<usize>().ok())
                .and_then(|value| value.checked_sub(1)),
            expected_beat: Some(context.sequence.display_beat(hit.beat)),
            actual_beat: Some(context.sequence.display_beat(actual_beat)),
            instrument: observed.instrument,
            judgement,
            error_ms,
            excellent: judgement == Judgement::Perfect,
            note_score: context.config.note_score(error_ms),
            event_id: Some(format!("{:.3}", observed.timestamp_ms)),
            confirmed: false,
            suppressed: false,
        };
    }

    let wrong_instrument = expected.iter().any(|hit| {
        hit.instrument != observed.instrument
            && !matched_expected_ids.contains(&hit.id)
            && timing_error(hit).abs() <= match_ms
    });
    LiveJudgement {
        expected_id: None,
        iteration: None,
        expected_beat: None,
        actual_beat: Some(
            context
                .sequence
                .display_beat(actual_beat.max(context.sequence.origin())),
        ),
        instrument: observed.instrument,
        judgement: if wrong_instrument {
            Judgement::WrongInstrument
        } else {
            Judgement::Extra
        },
        error_ms: 0.0,
        excellent: false,
        note_score: 0.0,
        event_id: Some(format!("{:.3}", observed.timestamp_ms)),
        confirmed: false,
        suppressed: false,
    }
}
