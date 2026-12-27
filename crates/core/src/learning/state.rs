//! Learning state: recorded observations and explicitly scoped conclusions.
//!
//! [`AttemptRecord`] and [`EvidenceSample`] are observations. [`MasteryEvidence`]
//! is a conclusion, always tagged with the conditions under which it was
//! demonstrated, and can be invalidated explicitly. Nothing in this module
//! decides what to practise next; that belongs to a policy.

use super::observation::{
    AttemptObservation, AttemptOutcome, BarPattern, CanonicalAttemptResult, PracticeConditions,
};
use super::policy::LearningDecision;

/// Maximum attempts retained for practice-area diagnosis. Older attempts are
/// evicted first; evidence and mastery have their own bounded storage.
pub const ATTEMPT_HISTORY_CAPACITY: usize = 128;

/// A required-note failure recorded for one bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BarFailureRecord {
    pub bar: usize,
    pub failed_required: usize,
    pub wrong_instrument: usize,
    pub extra: usize,
}

/// Bounded timing summary recorded for one bar.
///
/// The individual matched errors are not retained (they would grow with the
/// attempt history); the counts and mean absolute error are enough to tell a
/// timing-concentrated problem from a note-accuracy one.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BarTimingRecord {
    pub bar: usize,
    pub matched: usize,
    pub early: usize,
    pub late: usize,
    pub mean_abs_error_ms: f64,
}

impl BarTimingRecord {
    /// Hits outside the Perfect/Good band or with a large signed error. This is
    /// evidence of timing difficulty, never of a missing note.
    pub fn timing_errors(&self) -> usize {
        self.early + self.late
    }
}

/// One recorded attempt. Kept even during familiarisation so normal feedback
/// and later diagnosis still see it; [`AttemptRecord::progression_eligible`]
/// controls whether it counted as evidence.
#[derive(Debug, Clone, PartialEq)]
pub struct AttemptRecord {
    pub attempt: u64,
    pub exercise: String,
    pub content_hash: String,
    pub selected_track: usize,
    /// Exact performed bar sequence, in performance order.
    pub performed_bars: Vec<usize>,
    pub conditions: PracticeConditions,
    pub canonical: CanonicalAttemptResult,
    pub sustained_drift: bool,
    pub familiarisation: bool,
    pub progression_eligible: bool,
    pub bar_failures: Vec<BarFailureRecord>,
    /// Per-bar timing summary for bars that produced matched timing evidence.
    pub bar_timing: Vec<BarTimingRecord>,
    /// Per-note matched timing outcomes with expected note identity (#677).
    pub note_timing: Vec<super::observation::NoteTimingRecord>,
    pub patterns: Vec<BarPattern>,
    pub outcome: AttemptOutcome,
}

impl AttemptRecord {
    pub(super) fn matches_comparison(&self, current: &AttemptObservation) -> bool {
        self.exercise == current.exercise
            && self.content_hash == current.content_hash
            && self.selected_track == current.selected_track
            && self.performed_bars == current.performed_bars
            && self.conditions.comparable_with(current.conditions)
    }

    pub fn accuracy_pct(&self) -> f64 {
        self.canonical.accuracy_pct()
    }

    pub fn total_bar_failures(&self) -> usize {
        self.bar_failures
            .iter()
            .map(|failure| failure.failed_required)
            .sum()
    }
}

/// What recording one observation produced.
#[derive(Debug, Clone, PartialEq)]
pub struct RecordedAttempt {
    pub record: AttemptRecord,
    /// True when this attempt was designated familiarisation and therefore
    /// excluded from progression evidence (feedback was still normal).
    pub familiarisation: bool,
    pub familiarisation_completed: u32,
}

/// One assessed attempt in the bounded evidence window.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EvidenceSample {
    pub attempt: u64,
    pub accuracy_pct: f64,
    pub clean: bool,
    pub bar_failures: usize,
    pub conditions: PracticeConditions,
}

/// Read-only aggregate of the evidence window.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EvidenceSummary {
    pub attempts: u32,
    pub mean_accuracy_pct: Option<f64>,
    pub min_accuracy_pct: Option<f64>,
    pub clean_attempts: u32,
    pub total_bar_failures: usize,
}

impl EvidenceSummary {
    pub const EMPTY: Self = Self {
        attempts: 0,
        mean_accuracy_pct: None,
        min_accuracy_pct: None,
        clean_attempts: 0,
        total_bar_failures: 0,
    };

    /// Aggregate a slice of samples. Empty slices return [`Self::EMPTY`].
    pub fn from_samples(samples: &[EvidenceSample]) -> Self {
        if samples.is_empty() {
            return Self::EMPTY;
        }
        let count = samples.len() as f64;
        let mean = samples
            .iter()
            .map(|sample| sample.accuracy_pct)
            .sum::<f64>()
            / count;
        let min = samples
            .iter()
            .map(|sample| sample.accuracy_pct)
            .fold(f64::INFINITY, f64::min);
        Self {
            attempts: samples.len() as u32,
            mean_accuracy_pct: Some(mean),
            min_accuracy_pct: Some(min),
            clean_attempts: samples.iter().filter(|sample| sample.clean).count() as u32,
            total_bar_failures: samples.iter().map(|sample| sample.bar_failures).sum(),
        }
    }
}

/// Bounded rolling window of assessed attempts, oldest first.
#[derive(Debug, Clone, PartialEq)]
pub struct EvidenceWindow {
    capacity: usize,
    samples: Vec<EvidenceSample>,
}

impl EvidenceWindow {
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity: capacity.max(1),
            samples: Vec::new(),
        }
    }

    pub fn capacity(&self) -> usize {
        self.capacity
    }

    pub fn samples(&self) -> &[EvidenceSample] {
        &self.samples
    }

    pub fn push(&mut self, sample: EvidenceSample) {
        self.samples.push(sample);
        while self.samples.len() > self.capacity {
            self.samples.remove(0);
        }
    }

    pub fn clear(&mut self) {
        self.samples.clear();
    }

    pub fn is_empty(&self) -> bool {
        self.samples.is_empty()
    }

    pub fn summary(&self) -> EvidenceSummary {
        EvidenceSummary::from_samples(&self.samples)
    }

    /// Contiguous trailing samples performed under `conditions`.
    ///
    /// Evidence is comparable only within one run of identical conditions: a
    /// tempo, metronome or practice-tolerance change starts a new run, so
    /// earlier samples can never be averaged into the current attempt's
    /// conclusion.
    pub fn comparable_tail(&self, conditions: PracticeConditions) -> &[EvidenceSample] {
        let mut start = self.samples.len();
        while start > 0
            && self.samples[start - 1]
                .conditions
                .comparable_with(conditions)
        {
            start -= 1;
        }
        &self.samples[start..]
    }

    /// Aggregate of the comparable trailing run only.
    pub fn comparable_summary(&self, conditions: PracticeConditions) -> EvidenceSummary {
        EvidenceSummary::from_samples(self.comparable_tail(conditions))
    }

    /// Trailing samples, newest first.
    pub fn newest_first(&self) -> impl Iterator<Item = &EvidenceSample> {
        self.samples.iter().rev()
    }
}

/// A conclusion that competence was demonstrated under specific conditions.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MasteryEvidence {
    pub conditions: PracticeConditions,
    pub accepted_attempts: u32,
    pub best_accuracy_pct: f64,
    pub last_attempt: u64,
}

/// Why previously demonstrated mastery no longer applies.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InvalidationReason {
    MaterialChanged,
    ExplicitReset,
    ConditionsInvalid,
}

/// Observations plus explicitly scoped conclusions for one learning session.
#[derive(Debug, Clone, PartialEq)]
pub struct LearningState {
    attempts: Vec<AttemptRecord>,
    last_decision: Option<LearningDecision>,
    familiarisation_completed: u32,
    evidence: EvidenceWindow,
    mastery: Vec<MasteryEvidence>,
    last_conditions: Option<PracticeConditions>,
    last_exercise: Option<String>,
    invalidation_generation: u64,
    invalidation_reason: Option<InvalidationReason>,
}

impl LearningState {
    pub fn new(evidence_capacity: usize) -> Self {
        Self {
            attempts: Vec::new(),
            last_decision: None,
            familiarisation_completed: 0,
            evidence: EvidenceWindow::new(evidence_capacity),
            mastery: Vec::new(),
            last_conditions: None,
            last_exercise: None,
            invalidation_generation: 0,
            invalidation_reason: None,
        }
    }

    /// Record one observation. Familiarisation attempts are stored and keep
    /// their canonical feedback, but are excluded from progression evidence.
    pub fn record(
        &mut self,
        observation: &AttemptObservation,
        familiarisation_attempts: u32,
    ) -> RecordedAttempt {
        if let Some(exercise) = &self.last_exercise
            && exercise != &observation.exercise
        {
            // New material makes both conclusions and accumulated evidence
            // inapplicable: accuracy from another exercise cannot support
            // acceptance, sustained detection or a mastery claim here. The
            // familiarisation count restarts so the new material is observed
            // silently before it is assessed.
            self.invalidate_mastery(InvalidationReason::MaterialChanged);
            self.evidence.clear();
            self.familiarisation_completed = 0;
        }
        self.last_exercise = Some(observation.exercise.clone());

        let familiarisation = self.familiarisation_completed < familiarisation_attempts;
        if familiarisation {
            self.familiarisation_completed = self.familiarisation_completed.saturating_add(1);
        }

        let bar_failures = observation
            .bars
            .iter()
            .filter(|bar| bar.failed_required() > 0 || bar.extra > 0)
            .map(|bar| BarFailureRecord {
                bar: bar.bar,
                failed_required: bar.failed_required(),
                wrong_instrument: bar.wrong_instrument,
                extra: bar.extra,
            })
            .collect::<Vec<_>>();

        let bar_timing = observation
            .bars
            .iter()
            .filter(|bar| !bar.matched_errors_ms.is_empty() || bar.early > 0 || bar.late > 0)
            .map(|bar| {
                let mean_abs_error_ms = if bar.matched_errors_ms.is_empty() {
                    0.0
                } else {
                    bar.matched_errors_ms
                        .iter()
                        .map(|error| error.abs())
                        .sum::<f64>()
                        / bar.matched_errors_ms.len() as f64
                };
                BarTimingRecord {
                    bar: bar.bar,
                    matched: bar.matched(),
                    early: bar.early,
                    late: bar.late,
                    mean_abs_error_ms,
                }
            })
            .collect::<Vec<_>>();

        let record = AttemptRecord {
            attempt: observation.attempt,
            exercise: observation.exercise.clone(),
            content_hash: observation.content_hash.clone(),
            selected_track: observation.selected_track,
            performed_bars: observation.performed_bars.clone(),
            conditions: observation.conditions,
            canonical: observation.canonical,
            sustained_drift: observation.sustained_drift,
            familiarisation,
            progression_eligible: !familiarisation,
            bar_failures,
            bar_timing,
            note_timing: observation.note_timing.clone(),
            patterns: observation.patterns.clone(),
            outcome: observation.outcome,
        };

        if !familiarisation
            && observation.outcome.is_settled()
            && observation.canonical.expected > 0
            && observation.canonical.matched() > 0
        {
            // An attempt with no required notes (a rest-only or empty
            // selection) carries no performance evidence. An attempt with
            // required notes but no attributable match at all (no input, or
            // only extra/wrong-instrument hits) is never success or acceptance
            // evidence either: its nominal 100% or 0% accuracy must not claim
            // progress, and repeating the absence must never become difficulty
            // evidence for a later usable pass.
            self.evidence.push(EvidenceSample {
                attempt: observation.attempt,
                accuracy_pct: observation.canonical.accuracy_pct(),
                clean: observation.canonical.is_clean(),
                bar_failures: record.total_bar_failures(),
                conditions: observation.conditions,
            });
        }

        self.attempts.push(record.clone());
        while self.attempts.len() > ATTEMPT_HISTORY_CAPACITY {
            self.attempts.remove(0);
        }
        self.last_conditions = Some(observation.conditions);

        RecordedAttempt {
            record,
            familiarisation,
            familiarisation_completed: self.familiarisation_completed,
        }
    }

    pub fn attempts(&self) -> &[AttemptRecord] {
        &self.attempts
    }

    pub fn last_decision(&self) -> Option<&LearningDecision> {
        self.last_decision.as_ref()
    }

    pub(super) fn record_decision(&mut self, decision: &LearningDecision) {
        self.last_decision = Some(decision.clone());
    }

    pub fn latest_attempt(&self) -> Option<&AttemptRecord> {
        self.attempts.last()
    }

    pub fn evidence(&self) -> &EvidenceWindow {
        &self.evidence
    }

    pub fn evidence_mut(&mut self) -> &mut EvidenceWindow {
        &mut self.evidence
    }

    pub fn mastery(&self) -> &[MasteryEvidence] {
        &self.mastery
    }

    pub fn mastery_under(&self, conditions: PracticeConditions) -> Option<&MasteryEvidence> {
        self.mastery
            .iter()
            .find(|evidence| evidence.conditions == conditions)
    }

    pub fn familiarisation_completed(&self) -> u32 {
        self.familiarisation_completed
    }

    pub fn last_conditions(&self) -> Option<PracticeConditions> {
        self.last_conditions
    }

    /// Conditions of the attempt before the most recent one. Used to detect a
    /// tempo change at the boundary just observed.
    pub fn previous_conditions(&self) -> Option<PracticeConditions> {
        let len = self.attempts.len();
        (len >= 2).then(|| self.attempts[len - 2].conditions)
    }

    pub fn invalidation_generation(&self) -> u64 {
        self.invalidation_generation
    }

    pub fn invalidation_reason(&self) -> Option<InvalidationReason> {
        self.invalidation_reason
    }

    /// Record an accepted mastery conclusion for exactly these conditions.
    pub fn record_mastery(
        &mut self,
        conditions: PracticeConditions,
        accuracy_pct: f64,
        attempt: u64,
    ) {
        if let Some(evidence) = self
            .mastery
            .iter_mut()
            .find(|evidence| evidence.conditions == conditions)
        {
            evidence.accepted_attempts = evidence.accepted_attempts.saturating_add(1);
            evidence.best_accuracy_pct = evidence.best_accuracy_pct.max(accuracy_pct);
            evidence.last_attempt = attempt;
            return;
        }
        self.mastery.push(MasteryEvidence {
            conditions,
            accepted_attempts: 1,
            best_accuracy_pct: accuracy_pct,
            last_attempt: attempt,
        });
    }

    /// Drop all mastery conclusions. The evidence window is retained unless the
    /// caller clears it explicitly; invalidation is about conclusions, not
    /// history.
    pub fn invalidate_mastery(&mut self, reason: InvalidationReason) {
        self.mastery.clear();
        if reason == InvalidationReason::MaterialChanged {
            self.last_decision = None;
        }
        self.invalidation_generation = self.invalidation_generation.saturating_add(1);
        self.invalidation_reason = Some(reason);
    }

    /// Full reset to a cold session.
    pub fn reset(&mut self) {
        *self = Self::new(self.evidence.capacity());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::learning::observation::{
        BarObservation, CanonicalAttemptResult, MetronomeSupport, PracticeConditions,
    };

    fn conditions(bpm: f64, tolerance: f64) -> PracticeConditions {
        PracticeConditions::new(bpm, MetronomeSupport::Off, tolerance, 100.0)
    }

    fn observation(attempt: u64, accuracy: usize, expected: usize) -> AttemptObservation {
        let mut observation =
            AttemptObservation::new(attempt, "exercise", vec![0], conditions(60.0, 60.0));
        observation.canonical = CanonicalAttemptResult {
            expected,
            perfect: accuracy,
            ..CanonicalAttemptResult::default()
        };
        observation.bars.push(BarObservation {
            bar: 0,
            expected,
            perfect: accuracy,
            good: 0,
            early: 0,
            late: 0,
            missed: expected - accuracy,
            extra: 0,
            wrong_instrument: 0,
            matched_errors_ms: vec![10.0; accuracy],
        });
        observation
    }

    #[test]
    fn familiarisation_attempts_are_recorded_but_not_assessed() {
        let mut state = LearningState::new(8);
        let first = state.record(&observation(1, 2, 4), 3);
        assert!(first.familiarisation);
        assert!(!first.record.progression_eligible);
        assert!(state.evidence().is_empty());
        assert_eq!(state.attempts().len(), 1, "feedback history is retained");
        state.record(&observation(2, 3, 4), 3);
        state.record(&observation(3, 4, 4), 3);
        let assessed = state.record(&observation(4, 4, 4), 3);
        assert!(!assessed.familiarisation);
        assert!(assessed.record.progression_eligible);
        assert_eq!(state.evidence().samples().len(), 1);
    }

    #[test]
    fn evidence_window_is_bounded_and_summarised() {
        let mut state = LearningState::new(2);
        for attempt in 1..=4 {
            state.record(&observation(attempt, 3, 4), 0);
        }
        assert_eq!(state.evidence().samples().len(), 2);
        let summary = state.evidence().summary();
        assert_eq!(summary.attempts, 2);
        assert_eq!(summary.mean_accuracy_pct, Some(75.0));
        assert_eq!(summary.min_accuracy_pct, Some(75.0));
        assert_eq!(summary.clean_attempts, 2);
    }

    #[test]
    fn mastery_is_scoped_to_conditions_and_invalidated_explicitly() {
        let mut state = LearningState::new(8);
        let performed = conditions(60.0, 60.0);
        state.record_mastery(performed, 100.0, 1);
        assert!(state.mastery_under(performed).is_some());
        assert!(
            state.mastery_under(conditions(70.0, 60.0)).is_none(),
            "a different tempo is not the same demonstrated condition"
        );
        assert!(
            state.mastery_under(conditions(60.0, 40.0)).is_none(),
            "a relaxed practice tolerance is not equivalent mastery evidence"
        );
        state.invalidate_mastery(InvalidationReason::ExplicitReset);
        assert!(state.mastery().is_empty());
        assert_eq!(state.invalidation_generation(), 1);
        assert_eq!(
            state.invalidation_reason(),
            Some(InvalidationReason::ExplicitReset)
        );
    }

    #[test]
    fn changing_exercise_invalidates_mastery() {
        let mut state = LearningState::new(8);
        state.record(&observation(1, 4, 4), 0);
        let performed = conditions(60.0, 60.0);
        state.record_mastery(performed, 100.0, 1);
        let mut next = observation(2, 4, 4);
        next.exercise = "another exercise".into();
        state.record(&next, 0);
        assert!(state.mastery().is_empty());
        assert_eq!(
            state.invalidation_reason(),
            Some(InvalidationReason::MaterialChanged)
        );
    }

    #[test]
    fn changing_exercise_clears_evidence_and_restarts_familiarisation() {
        let mut state = LearningState::new(8);
        state.record(&observation(1, 4, 4), 0);
        state.record(&observation(2, 4, 4), 0);
        assert_eq!(state.evidence().samples().len(), 2);
        state.record_mastery(conditions(60.0, 60.0), 100.0, 2);
        let mut next = observation(3, 4, 4);
        next.exercise = "another exercise".into();
        state.record(&next, 2);
        assert!(state.mastery().is_empty());
        assert!(
            state.evidence().is_empty(),
            "evidence from the previous exercise cannot support the new one"
        );
        assert_eq!(
            state.familiarisation_completed(),
            1,
            "familiarisation restarts for the new material"
        );
        assert_eq!(
            state.invalidation_reason(),
            Some(InvalidationReason::MaterialChanged)
        );
    }

    #[test]
    fn repeated_no_match_attempts_never_enter_the_evidence_window() {
        let mut state = LearningState::new(8);
        for attempt in 1..=4 {
            state.record(&observation(attempt, 0, 4), 0);
        }
        assert!(
            state.evidence().is_empty(),
            "repeated missing input is not difficulty evidence"
        );
        state.record(&observation(5, 4, 4), 0);
        assert_eq!(state.evidence().samples().len(), 1);
    }

    #[test]
    fn zero_expected_attempts_do_not_enter_the_evidence_window() {
        let mut state = LearningState::new(8);
        state.record(&observation(1, 0, 0), 0);
        assert!(
            state.evidence().is_empty(),
            "a rest-only attempt is not success evidence"
        );
        assert_eq!(state.evidence().summary().attempts, 0);
        state.record(&observation(2, 4, 4), 0);
        assert_eq!(state.evidence().samples().len(), 1);
    }

    #[test]
    fn aborted_attempts_do_not_enter_the_evidence_window() {
        let mut state = LearningState::new(8);
        let mut aborted = observation(1, 4, 4);
        aborted.outcome = AttemptOutcome::Aborted;
        state.record(&aborted, 0);
        assert!(
            state.evidence().is_empty(),
            "an aborted run is not performance evidence"
        );
        assert_eq!(
            state.attempts().len(),
            1,
            "feedback history is still retained"
        );
    }

    #[test]
    fn reset_returns_to_a_cold_session() {
        let mut state = LearningState::new(4);
        state.record(&observation(1, 2, 4), 0);
        state.record_mastery(conditions(60.0, 60.0), 100.0, 1);
        state.reset();
        assert!(state.attempts().is_empty());
        assert!(state.evidence().is_empty());
        assert!(state.mastery().is_empty());
        assert_eq!(state.familiarisation_completed(), 0);
    }
}
