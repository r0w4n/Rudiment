//! Observation and diagnosis of persistent difficult sections (#361).
//!
//! This is the observation/diagnosis slice: it consumes settled, comparable
//! canonical results and reports which contiguous section keeps failing. It
//! never changes tempo, metronome support or precision, and it never interrupts
//! playback: a recommendation is plain data that the application may surface at
//! an attempt boundary. The legacy adaptive controller stays authoritative.
//!
//! The policy is deliberately separate from [`super::policy`]'s active learning
//! strategy. It has its own bounded evidence view, its own parameters and no
//! authority over practice execution.

use super::mechanisms::{PracticeAreaReason, identify_persistent_practice_areas};
use super::observation::{AttemptObservation, AttemptOutcome, BarRange, PracticeConditions};
use super::patterns::{LocalisationKind, aggregate_pattern_evidence, localise_practice_area};
use super::state::{AttemptRecord, LearningState};

/// Where the current run is happening. Diagnosis observes in practice and is
/// completely dormant in performance mode.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PracticeMode {
    #[default]
    Practice,
    Performance,
}

/// Learner-controlled opt-out for adaptive observation.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum DiagnosisPreference {
    /// Proposed default in ordinary practice.
    #[default]
    Enabled,
    Disabled,
}

/// The learner's response to a surfaced recommendation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiagnosisChoice {
    /// Hide this evidence until it changes.
    Dismiss,
    /// Opt out of adaptive observation for the session.
    Disable,
}

/// Parameters of the diagnosis policy. Kept local to this module so the policy
/// can be edited independently; they are engineering hypotheses, not validated
/// constants.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DiagnosisPolicyConfig {
    /// Comparable, settled, assessed attempts required before diagnosis.
    /// At least two; the initial default is three.
    pub min_comparable_attempts: u32,
    /// Attempts excluded as warm-up at the start of comparable evidence.
    pub warm_up_attempts: u32,
    /// A bar must fail in at least this many separate attempts to be
    /// persistent. Never one isolated error.
    pub weak_bar_failing_attempts: u32,
    /// Maximum length of one candidate section.
    pub max_section_bars: usize,
    /// Adjacent bars included around a weak span for musical context, within
    /// the performed selection.
    pub context_bars: usize,
}

impl Default for DiagnosisPolicyConfig {
    fn default() -> Self {
        Self {
            min_comparable_attempts: 3,
            warm_up_attempts: 1,
            weak_bar_failing_attempts: 2,
            max_section_bars: 4,
            context_bars: 1,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiagnosisConfigError {
    TooFewComparableAttempts,
    IsolatedBarThreshold,
    EmptySectionLimit,
}

impl DiagnosisPolicyConfig {
    pub fn validated(self) -> Result<Self, DiagnosisConfigError> {
        if self.min_comparable_attempts < 2 {
            return Err(DiagnosisConfigError::TooFewComparableAttempts);
        }
        if self.weak_bar_failing_attempts < 2 {
            return Err(DiagnosisConfigError::IsolatedBarThreshold);
        }
        if self.max_section_bars == 0 {
            return Err(DiagnosisConfigError::EmptySectionLimit);
        }
        Ok(self)
    }
}

/// Factual evidence behind a recommendation. It describes what was observed,
/// never an inferred cause.
#[derive(Debug, Clone, PartialEq)]
pub struct DiagnosisEvidence {
    pub exercise: String,
    pub range: BarRange,
    pub conditions: PracticeConditions,
    /// Comparable assessed attempts examined.
    pub comparable_attempts: u32,
    /// Attempts in which at least one bar of the range failed.
    pub failing_attempts: u32,
    pub failed_required: usize,
    pub wrong_instrument: usize,
    pub extra: usize,
    /// Bars that met the persistence criterion before context expansion.
    pub weak_bars: Vec<usize>,
    pub reason: PracticeAreaReason,
    /// Whether the evidence localises the problem inside a repeated pattern,
    /// around a transition, or only to a contiguous weak area.
    pub localisation: LocalisationKind,
    /// Equivalent source bars when one expected pattern repeats.
    pub equivalent_pattern_bars: Vec<usize>,
    pub entry_transition: bool,
    pub exit_transition: bool,
    /// The pattern failed materially more late in a repeated sequence.
    pub late_deterioration: bool,
}

/// A lightweight, dismissible diagnosis surfaced at an attempt boundary.
///
/// There is intentionally no "start adaptive learning" action: the automated
/// cycle arrives in a later slice. The range identifies the bars the learner
/// may practise with the existing manual selection.
#[derive(Debug, Clone, PartialEq)]
pub struct DiagnosisRecommendation {
    pub range: BarRange,
    pub explanation: String,
    /// Boxed so the outcome enum stays small; the evidence is read-only data.
    pub evidence: Box<DiagnosisEvidence>,
}

/// Stable identity of a recommendation for prompt de-duplication.
#[derive(Debug, Clone, PartialEq)]
struct DiagnosisPromptKey {
    exercise: String,
    range: BarRange,
    conditions: PracticeConditions,
    /// Digest of the observed evidence, so worsening counts resurface.
    failing_attempts: u32,
    failed_required: usize,
    wrong_instrument: usize,
    extra: usize,
    localisation: LocalisationKind,
    equivalent_pattern_bars: Vec<usize>,
    late_deterioration: bool,
}

impl DiagnosisPromptKey {
    fn from(recommendation: &DiagnosisRecommendation) -> Self {
        let evidence = &recommendation.evidence;
        Self {
            exercise: evidence.exercise.clone(),
            range: recommendation.range,
            conditions: evidence.conditions,
            failing_attempts: evidence.failing_attempts,
            failed_required: evidence.failed_required,
            wrong_instrument: evidence.wrong_instrument,
            extra: evidence.extra,
            localisation: evidence.localisation,
            equivalent_pattern_bars: evidence.equivalent_pattern_bars.clone(),
            late_deterioration: evidence.late_deterioration,
        }
    }
}

/// Why diagnosis did not produce a recommendation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiagnosisSuppression {
    PerformanceMode,
    ObservationDisabled,
    UnsettledAttempt,
}

/// Result of observing one attempt boundary.
#[derive(Debug, Clone, PartialEq)]
pub enum DiagnosisOutcome {
    Suppressed(DiagnosisSuppression),
    WarmingUp {
        remaining: u32,
    },
    InsufficientEvidence {
        comparable_attempts: u32,
        required: u32,
    },
    NoPersistentDifficulty,
    /// The same section and conditions were already surfaced; do not nag.
    AlreadyPresented,
    /// The learner dismissed this evidence.
    Dismissed,
    Recommendation(DiagnosisRecommendation),
}

/// Bounded, independent diagnosis policy.
///
/// It reads the recorded attempts of one [`LearningState`] but keeps no state
/// of its own beyond prompt suppression and the learner's preference.
#[derive(Debug, Clone, PartialEq)]
pub struct DiagnosisPolicy {
    config: DiagnosisPolicyConfig,
    preference: DiagnosisPreference,
    presented: Option<DiagnosisPromptKey>,
    dismissed: Option<DiagnosisPromptKey>,
}

impl DiagnosisPolicy {
    pub fn new(config: DiagnosisPolicyConfig) -> Result<Self, DiagnosisConfigError> {
        Ok(Self {
            config: config.validated()?,
            preference: DiagnosisPreference::default(),
            presented: None,
            dismissed: None,
        })
    }

    pub fn config(&self) -> DiagnosisPolicyConfig {
        self.config
    }

    pub fn preference(&self) -> DiagnosisPreference {
        self.preference
    }

    pub fn enable(&mut self) {
        self.preference = DiagnosisPreference::Enabled;
    }

    pub fn disable(&mut self) {
        self.preference = DiagnosisPreference::Disabled;
    }

    /// Apply the learner's choice to a surfaced recommendation.
    pub fn choose(&mut self, choice: DiagnosisChoice, recommendation: &DiagnosisRecommendation) {
        match choice {
            DiagnosisChoice::Dismiss => {
                self.dismissed = Some(DiagnosisPromptKey::from(recommendation));
            }
            DiagnosisChoice::Disable => self.disable(),
        }
    }

    /// Forget prompt suppression, for example after a full reset.
    pub fn reset(&mut self) {
        self.presented = None;
        self.dismissed = None;
    }

    /// Observe the attempt boundary after the attempt was recorded.
    ///
    /// Only settled attempts under the same exercise, performed range and
    /// comparable conditions participate. Familiarisation attempts and the
    /// configured warm-up are excluded before persistence is judged.
    pub fn observe(
        &mut self,
        state: &LearningState,
        observation: &AttemptObservation,
        mode: PracticeMode,
    ) -> DiagnosisOutcome {
        if mode == PracticeMode::Performance {
            return DiagnosisOutcome::Suppressed(DiagnosisSuppression::PerformanceMode);
        }
        if self.preference == DiagnosisPreference::Disabled {
            return DiagnosisOutcome::Suppressed(DiagnosisSuppression::ObservationDisabled);
        }
        if observation.outcome != AttemptOutcome::Completed {
            return DiagnosisOutcome::Suppressed(DiagnosisSuppression::UnsettledAttempt);
        }

        let comparable: Vec<AttemptRecord> = state
            .attempts()
            .iter()
            .filter(|record| {
                record.exercise == observation.exercise
                    && record.content_hash == observation.content_hash
                    && record.selected_track == observation.selected_track
                    && record.performed_bars == observation.performed_bars
                    && record.canonical.expected > 0
                    && record.outcome.is_settled()
                    && record.progression_eligible
                    && record.conditions.comparable_with(observation.conditions)
            })
            .cloned()
            .collect();

        if comparable.len() as u32 <= self.config.warm_up_attempts {
            return DiagnosisOutcome::WarmingUp {
                remaining: self.config.warm_up_attempts + 1 - comparable.len() as u32,
            };
        }
        let evidence = &comparable[self.config.warm_up_attempts as usize..];
        if (evidence.len() as u32) < self.config.min_comparable_attempts {
            return DiagnosisOutcome::InsufficientEvidence {
                comparable_attempts: evidence.len() as u32,
                required: self.config.min_comparable_attempts,
            };
        }

        let areas = identify_persistent_practice_areas(
            evidence,
            self.config.weak_bar_failing_attempts,
            self.config.max_section_bars,
        );
        let Some(area) = areas.first().copied() else {
            return DiagnosisOutcome::NoPersistentDifficulty;
        };

        // Pattern equivalence and transition localisation are conservative
        // mechanisms over the same settled evidence. They only refine which
        // contiguous bars to suggest; they never assert a cause.
        let pattern_groups = aggregate_pattern_evidence(evidence);
        let localisation = localise_practice_area(
            area,
            &observation.performed_bars,
            &observation.patterns,
            &pattern_groups,
            self.config.max_section_bars,
            self.config.context_bars,
        );
        let range = localisation.range;
        let evidence = DiagnosisEvidence {
            exercise: observation.exercise.clone(),
            range,
            conditions: observation.conditions,
            comparable_attempts: evidence.len() as u32,
            failing_attempts: area.failing_attempts,
            failed_required: area.failed_required,
            wrong_instrument: area.wrong_instrument,
            extra: area.extra,
            weak_bars: area.range.bars().collect(),
            reason: area.reason,
            localisation: localisation.kind,
            equivalent_pattern_bars: localisation.equivalent_bars,
            entry_transition: localisation.entry_transition,
            exit_transition: localisation.exit_transition,
            late_deterioration: localisation.late_deterioration,
        };
        let explanation = explain(&evidence);
        let recommendation = DiagnosisRecommendation {
            range,
            explanation,
            evidence: Box::new(evidence),
        };
        let key = DiagnosisPromptKey::from(&recommendation);
        if self.dismissed.as_ref() == Some(&key) {
            return DiagnosisOutcome::Dismissed;
        }
        if self.presented.as_ref() == Some(&key) {
            return DiagnosisOutcome::AlreadyPresented;
        }
        self.presented = Some(key);
        DiagnosisOutcome::Recommendation(recommendation)
    }
}

fn describe_bars(bars: &[usize]) -> String {
    match bars {
        [] => "No bars".into(),
        [bar] => format!("Bar {}", bar + 1),
        [first, .., last] => format!("Bars {}-{}", first + 1, last + 1),
    }
}

fn explain(evidence: &DiagnosisEvidence) -> String {
    let weak = describe_bars(&evidence.weak_bars);
    let detail = if evidence.failed_required > 0 {
        format!("{} required note(s) missed", evidence.failed_required)
    } else if evidence.wrong_instrument > 0 {
        format!("{} wrong-instrument hit(s)", evidence.wrong_instrument)
    } else {
        format!("{} extra hit(s)", evidence.extra)
    };
    let focus = match evidence.localisation {
        LocalisationKind::Transition => {
            let direction = match (evidence.entry_transition, evidence.exit_transition) {
                (true, false) => " at the entry into the selection",
                (false, true) => " at the exit from the selection",
                _ => "",
            };
            format!(
                " Both bars of the adjoining-bar transition{direction} show failures or timing\
                 errors, so bars {}-{} are suggested together rather than as separate one-bar\
                 drills.",
                evidence.range.start + 1,
                evidence.range.end + 1
            )
        }
        LocalisationKind::RepeatedPattern => {
            let equivalent = describe_bars(&evidence.equivalent_pattern_bars);
            let endurance = if evidence.late_deterioration {
                " The pattern deteriorated late in the repeated sequence, so one bar may not cover endurance; practise the suggested contiguous passage."
            } else {
                " These are identical repetitions, not independent evidence, so one representative section is suggested instead of each bar in succession."
            };
            format!(
                " {equivalent} share the same expected pattern.{endurance} Suggested practice section: bars {}-{}.",
                evidence.range.start + 1,
                evidence.range.end + 1
            )
        }
        LocalisationKind::Persistent => {
            if evidence
                .weak_bars
                .first()
                .zip(evidence.weak_bars.last())
                .is_some_and(|(first, last)| {
                    evidence.range.start < *first || evidence.range.end > *last
                })
            {
                format!(
                    " Suggested practice section: bars {}-{}.",
                    evidence.range.start + 1,
                    evidence.range.end + 1
                )
            } else {
                String::new()
            }
        }
    };
    format!(
        "{weak} failed repeatedly in {} of {} comparable attempts at {} BPM ({detail}).\
         {focus} This section is worth practising; the evidence does not establish why.",
        evidence.failing_attempts,
        evidence.comparable_attempts,
        evidence.conditions.bpm.round()
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::learning::observation::{
        BarObservation, BarPattern, CanonicalAttemptResult, MetronomeSupport,
    };

    fn conditions(bpm: f64) -> PracticeConditions {
        PracticeConditions::new(bpm, MetronomeSupport::Off, 60.0, 100.0)
    }

    fn observation(attempt: u64, scope: BarRange, bpm: f64) -> AttemptObservation {
        AttemptObservation::new(attempt, "exercise", scope.bars().collect(), conditions(bpm))
    }

    fn bar(bar: usize, expected: usize, missed: usize) -> BarObservation {
        BarObservation {
            bar,
            expected,
            perfect: expected - missed,
            good: 0,
            early: 0,
            late: 0,
            missed,
            extra: 0,
            wrong_instrument: 0,
            matched_errors_ms: vec![10.0; expected - missed],
        }
    }

    fn record(state: &mut LearningState, observation: &AttemptObservation) {
        state.record(observation, 0);
    }

    fn recorded(
        state: &mut LearningState,
        attempt: u64,
        scope: BarRange,
        bpm: f64,
        bars: Vec<BarObservation>,
    ) -> AttemptObservation {
        let mut observation = observation(attempt, scope, bpm);
        observation.canonical = CanonicalAttemptResult {
            expected: bars.iter().map(|bar| bar.expected).sum(),
            missed: bars.iter().map(|bar| bar.missed).sum(),
            perfect: bars.iter().map(|bar| bar.perfect).sum(),
            ..CanonicalAttemptResult::default()
        };
        observation.bars = bars;
        record(state, &observation);
        observation
    }

    fn policy() -> DiagnosisPolicy {
        DiagnosisPolicy::new(DiagnosisPolicyConfig::default()).unwrap()
    }

    fn recorded_with_patterns(
        state: &mut LearningState,
        attempt: u64,
        scope: BarRange,
        bpm: f64,
        bars: Vec<BarObservation>,
        patterns: Vec<BarPattern>,
    ) -> AttemptObservation {
        let mut observation = observation(attempt, scope, bpm);
        observation.canonical = CanonicalAttemptResult {
            expected: bars.iter().map(|bar| bar.expected).sum(),
            missed: bars.iter().map(|bar| bar.missed).sum(),
            perfect: bars.iter().map(|bar| bar.perfect).sum(),
            ..CanonicalAttemptResult::default()
        };
        observation.bars = bars;
        observation.patterns = patterns;
        record(state, &observation);
        observation
    }

    #[test]
    fn warm_up_noise_never_produces_a_diagnosis() {
        let mut state = LearningState::new(8);
        let mut policy = policy();
        let scope = BarRange::new(0, 3);
        // A terrible warm-up attempt is excluded before persistence is judged.
        let warm_up = recorded(&mut state, 1, scope, 60.0, vec![bar(1, 4, 4)]);
        assert!(matches!(
            policy.observe(&state, &warm_up, PracticeMode::Practice),
            DiagnosisOutcome::WarmingUp { remaining: 1 }
        ));
        // Two more clean attempts: no persistent weakness, so no prompt.
        for attempt in 2..=3 {
            let clean = recorded(&mut state, attempt, scope, 60.0, vec![bar(1, 4, 0)]);
            let outcome = policy.observe(&state, &clean, PracticeMode::Practice);
            assert!(!matches!(outcome, DiagnosisOutcome::Recommendation(_)));
        }
    }

    #[test]
    fn insufficient_and_incomparable_evidence_do_not_diagnose() {
        let mut state = LearningState::new(8);
        let mut policy = policy();
        let scope = BarRange::new(0, 3);
        recorded(&mut state, 1, scope, 60.0, vec![bar(0, 4, 2)]);
        recorded(&mut state, 2, scope, 60.0, vec![bar(0, 4, 2)]);
        let third = recorded(&mut state, 3, scope, 60.0, vec![bar(0, 4, 2)]);
        // Warm-up leaves two comparable attempts, one short of the default 3.
        assert!(matches!(
            policy.observe(&state, &third, PracticeMode::Practice),
            DiagnosisOutcome::InsufficientEvidence {
                comparable_attempts: 2,
                required: 3
            }
        ));
        // A tempo change makes the next attempt incomparable, so the previous
        // run cannot support a conclusion at the new tempo.
        let faster = recorded(&mut state, 4, scope, 75.0, vec![bar(0, 4, 2)]);
        assert_eq!(
            policy.observe(&state, &faster, PracticeMode::Practice),
            DiagnosisOutcome::WarmingUp { remaining: 1 }
        );
    }

    #[test]
    fn persistent_weakness_is_diagnosed_but_one_isolated_error_is_not() {
        let mut state = LearningState::new(8);
        let mut policy = policy();
        let scope = BarRange::new(0, 3);
        // Warm-up.
        recorded(&mut state, 1, scope, 60.0, vec![bar(0, 4, 0)]);
        // One isolated bad attempt for bar 2.
        recorded(&mut state, 2, scope, 60.0, vec![bar(2, 4, 2)]);
        let clean = recorded(&mut state, 3, scope, 60.0, vec![bar(2, 4, 0)]);
        assert!(matches!(
            policy.observe(&state, &clean, PracticeMode::Practice),
            DiagnosisOutcome::InsufficientEvidence { .. }
        ));
        let clean = recorded(&mut state, 4, scope, 60.0, vec![bar(2, 4, 0)]);
        assert_eq!(
            policy.observe(&state, &clean, PracticeMode::Practice),
            DiagnosisOutcome::NoPersistentDifficulty
        );
        // Two further failures make bar 2 persistent: it failed in three
        // separate attempts after warm-up.
        recorded(&mut state, 5, scope, 60.0, vec![bar(2, 4, 2)]);
        let persistent = recorded(&mut state, 6, scope, 60.0, vec![bar(2, 4, 2)]);
        let outcome = policy.observe(&state, &persistent, PracticeMode::Practice);
        let DiagnosisOutcome::Recommendation(recommendation) = outcome else {
            panic!("expected a recommendation, got {outcome:?}");
        };
        assert!(recommendation.range.contains(2));
        assert_eq!(recommendation.evidence.failing_attempts, 3);
        assert_eq!(recommendation.evidence.weak_bars, vec![2]);
        assert!(
            recommendation
                .explanation
                .contains("does not establish why")
        );
    }

    #[test]
    fn separated_weak_areas_stay_separate_and_only_one_is_surfaced() {
        let mut state = LearningState::new(8);
        let mut policy = policy();
        let scope = BarRange::new(0, 9);
        recorded(&mut state, 1, scope, 60.0, vec![bar(0, 4, 0)]);
        for attempt in 2..=4 {
            recorded(
                &mut state,
                attempt,
                scope,
                60.0,
                vec![bar(1, 4, 2), bar(7, 4, 3)],
            );
        }
        let last = recorded(&mut state, 5, scope, 60.0, vec![bar(1, 4, 2), bar(7, 4, 3)]);
        let outcome = policy.observe(&state, &last, PracticeMode::Practice);
        let DiagnosisOutcome::Recommendation(recommendation) = outcome else {
            panic!("expected a recommendation, got {outcome:?}");
        };
        // Bar 7 accumulated more misses, so it is the strongest area.
        assert!(recommendation.range.contains(7));
        assert!(!recommendation.range.contains(1));
        // The mechanism itself keeps the two areas apart.
        let comparable = state.attempts();
        let areas = identify_persistent_practice_areas(comparable, 2, 4);
        assert_eq!(areas.len(), 2);
        assert_eq!(areas[0].range, BarRange::new(7, 7));
        assert_eq!(areas[1].range, BarRange::new(1, 1));
    }

    #[test]
    fn opt_out_and_performance_mode_suppress_diagnosis() {
        let mut state = LearningState::new(8);
        let mut policy = policy();
        let scope = BarRange::new(0, 3);
        for attempt in 1..=5 {
            recorded(&mut state, attempt, scope, 60.0, vec![bar(0, 4, 2)]);
        }
        let last = observation(5, scope, 60.0);
        policy.disable();
        assert_eq!(
            policy.observe(&state, &last, PracticeMode::Practice),
            DiagnosisOutcome::Suppressed(DiagnosisSuppression::ObservationDisabled)
        );
        policy.enable();
        assert_eq!(
            policy.observe(&state, &last, PracticeMode::Performance),
            DiagnosisOutcome::Suppressed(DiagnosisSuppression::PerformanceMode)
        );
    }

    #[test]
    fn aborted_attempts_are_ignored() {
        let mut state = LearningState::new(8);
        let mut policy = policy();
        let scope = BarRange::new(0, 3);
        for attempt in 1..=4 {
            recorded(&mut state, attempt, scope, 60.0, vec![bar(0, 4, 2)]);
        }
        let mut aborted = observation(5, scope, 60.0);
        aborted.outcome = AttemptOutcome::Aborted;
        assert_eq!(
            policy.observe(&state, &aborted, PracticeMode::Practice),
            DiagnosisOutcome::Suppressed(DiagnosisSuppression::UnsettledAttempt)
        );
    }

    #[test]
    fn noncontiguous_performed_sequences_are_not_comparable() {
        let mut state = LearningState::new(8);
        let mut policy = policy();
        let mut full = observation(1, BarRange::new(1, 3), 60.0);
        full.canonical = CanonicalAttemptResult {
            expected: 4,
            missed: 2,
            ..CanonicalAttemptResult::default()
        };
        full.bars = vec![bar(1, 4, 2)];
        record(&mut state, &full);

        let mut sparse = observation(2, BarRange::new(1, 3), 60.0);
        sparse.performed_bars = vec![1, 3];
        sparse.canonical = full.canonical;
        sparse.bars = vec![bar(1, 4, 2)];
        record(&mut state, &sparse);
        assert_eq!(
            policy.observe(&state, &sparse, PracticeMode::Practice),
            DiagnosisOutcome::WarmingUp { remaining: 1 },
            "a flattened range is not the same performed sequence"
        );
    }

    #[test]
    fn a_track_change_with_the_same_exercise_id_starts_new_evidence() {
        let mut state = LearningState::new(8);
        let mut policy = policy();
        let scope = BarRange::new(0, 3);
        for attempt in 1..=4 {
            let mut obs = observation(attempt, scope, 60.0);
            obs.content_hash = "material".into();
            obs.selected_track = 0;
            obs.canonical = CanonicalAttemptResult {
                expected: 4,
                missed: 2,
                ..CanonicalAttemptResult::default()
            };
            obs.bars = vec![bar(0, 4, 2)];
            record(&mut state, &obs);
        }
        let mut changed = observation(5, scope, 60.0);
        changed.content_hash = "material".into();
        changed.selected_track = 1;
        changed.canonical = CanonicalAttemptResult {
            expected: 4,
            missed: 2,
            ..CanonicalAttemptResult::default()
        };
        changed.bars = vec![bar(0, 4, 2)];
        record(&mut state, &changed);
        assert_eq!(
            policy.observe(&state, &changed, PracticeMode::Practice),
            DiagnosisOutcome::WarmingUp { remaining: 1 },
            "another track is different material even with the same exercise id"
        );
    }

    #[test]
    fn zero_expected_attempts_are_not_comparable_evidence() {
        let mut state = LearningState::new(8);
        let mut policy = policy();
        let scope = BarRange::new(0, 3);
        for attempt in 1..=5 {
            let mut obs = observation(attempt, scope, 60.0);
            obs.canonical = CanonicalAttemptResult::default();
            record(&mut state, &obs);
        }
        let last = observation(5, scope, 60.0);
        assert!(
            matches!(
                policy.observe(&state, &last, PracticeMode::Practice),
                DiagnosisOutcome::WarmingUp { .. }
            ),
            "rest-only attempts carry no performance evidence"
        );
    }

    #[test]
    fn suggested_context_never_includes_unperformed_bars() {
        let mut state = LearningState::new(8);
        let mut policy = policy();
        for attempt in 1..=4 {
            let mut obs = observation(attempt, BarRange::new(1, 3), 60.0);
            obs.performed_bars = vec![1, 3];
            obs.canonical = CanonicalAttemptResult {
                expected: 4,
                missed: 2,
                ..CanonicalAttemptResult::default()
            };
            obs.bars = vec![bar(3, 4, 2)];
            record(&mut state, &obs);
        }
        let last = {
            let mut obs = observation(4, BarRange::new(1, 3), 60.0);
            obs.performed_bars = vec![1, 3];
            obs
        };
        let DiagnosisOutcome::Recommendation(recommendation) =
            policy.observe(&state, &last, PracticeMode::Practice)
        else {
            panic!("expected a recommendation");
        };
        assert_eq!(recommendation.range, BarRange::new(3, 3));
        assert!(
            recommendation.range.bars().all(|bar| [1, 3].contains(&bar)),
            "the suggested range contains only performed bars"
        );
    }

    #[test]
    fn worsening_evidence_resurfaces_after_dismissal() {
        let mut state = LearningState::new(8);
        let mut policy = policy();
        let scope = BarRange::new(0, 3);
        // Warm-up plus three failing attempts.
        for attempt in 1..=4 {
            recorded(&mut state, attempt, scope, 60.0, vec![bar(0, 4, 2)]);
        }
        let fourth = observation(4, scope, 60.0);
        let DiagnosisOutcome::Recommendation(first) =
            policy.observe(&state, &fourth, PracticeMode::Practice)
        else {
            panic!("expected a recommendation");
        };
        policy.choose(DiagnosisChoice::Dismiss, &first);
        assert_eq!(
            policy.observe(&state, &fourth, PracticeMode::Practice),
            DiagnosisOutcome::Dismissed
        );
        let fifth = recorded(&mut state, 5, scope, 60.0, vec![bar(0, 4, 2)]);
        let outcome = policy.observe(&state, &fifth, PracticeMode::Practice);
        let DiagnosisOutcome::Recommendation(second) = outcome else {
            panic!("worsening evidence should resurface, got {outcome:?}");
        };
        assert!(second.evidence.failing_attempts > first.evidence.failing_attempts);
    }

    #[test]
    fn unchanged_evidence_is_surfaced_once_and_can_be_dismissed() {
        let mut state = LearningState::new(8);
        let mut policy = policy();
        let scope = BarRange::new(0, 3);
        for attempt in 1..=5 {
            recorded(&mut state, attempt, scope, 60.0, vec![bar(0, 4, 2)]);
        }
        let last = observation(5, scope, 60.0);
        let DiagnosisOutcome::Recommendation(recommendation) =
            policy.observe(&state, &last, PracticeMode::Practice)
        else {
            panic!("expected a recommendation");
        };
        assert_eq!(
            policy.observe(&state, &last, PracticeMode::Practice),
            DiagnosisOutcome::AlreadyPresented
        );
        policy.choose(DiagnosisChoice::Dismiss, &recommendation);
        assert_eq!(
            policy.observe(&state, &last, PracticeMode::Practice),
            DiagnosisOutcome::Dismissed
        );
        // A new tempo is new evidence, so the prompt may appear again once
        // enough comparable attempts exist there.
        for attempt in 6..=8 {
            recorded(&mut state, attempt, scope, 65.0, vec![bar(0, 4, 2)]);
        }
        let faster = recorded(&mut state, 9, scope, 65.0, vec![bar(0, 4, 2)]);
        assert!(matches!(
            policy.observe(&state, &faster, PracticeMode::Practice),
            DiagnosisOutcome::Recommendation(_)
        ));
    }

    #[test]
    fn transition_errors_select_the_adjacent_pair_and_explain_it() {
        let mut state = LearningState::new(8);
        let mut policy = policy();
        let scope = BarRange::new(0, 4);
        // Bars 2 and 3 are different expected patterns that adjoin.
        let patterns = (0..=4)
            .map(|bar| BarPattern::new(bar, if bar <= 2 { 1 } else { 2 }))
            .collect::<Vec<_>>();
        recorded_with_patterns(
            &mut state,
            1,
            scope,
            60.0,
            vec![bar(0, 4, 0)],
            patterns.clone(),
        );
        // Failures on both sides of the boundary are what make it a transition.
        for attempt in 2..=4 {
            recorded_with_patterns(
                &mut state,
                attempt,
                scope,
                60.0,
                vec![bar(2, 4, 2), bar(3, 4, 2)],
                patterns.clone(),
            );
        }
        let last = recorded_with_patterns(
            &mut state,
            5,
            scope,
            60.0,
            vec![bar(2, 4, 2), bar(3, 4, 2)],
            patterns,
        );
        let DiagnosisOutcome::Recommendation(recommendation) =
            policy.observe(&state, &last, PracticeMode::Practice)
        else {
            panic!("expected a transition recommendation");
        };
        assert_eq!(
            recommendation.evidence.localisation,
            LocalisationKind::Transition
        );
        assert_eq!(
            recommendation.range,
            BarRange::new(2, 3),
            "a transition is the adjoining pair, not a spliced selection"
        );
        assert!(recommendation.explanation.contains("transition"));
        assert!(
            recommendation
                .explanation
                .contains("does not establish why")
        );
    }

    #[test]
    fn identical_repeated_bars_do_not_force_serial_remediation() {
        let mut state = LearningState::new(8);
        let mut policy = policy();
        let scope = BarRange::new(0, 3);
        // One expected pattern played in four different bars.
        let patterns = (0..4)
            .map(|bar| BarPattern::new(bar, 7))
            .collect::<Vec<_>>();
        recorded_with_patterns(
            &mut state,
            1,
            scope,
            60.0,
            vec![bar(0, 4, 0)],
            patterns.clone(),
        );
        for attempt in 2..=4 {
            recorded_with_patterns(
                &mut state,
                attempt,
                scope,
                60.0,
                vec![bar(0, 4, 2)],
                patterns.clone(),
            );
        }
        let last = recorded_with_patterns(&mut state, 5, scope, 60.0, vec![bar(0, 4, 2)], patterns);
        let DiagnosisOutcome::Recommendation(recommendation) =
            policy.observe(&state, &last, PracticeMode::Practice)
        else {
            panic!("expected a repeated-pattern recommendation");
        };
        assert_eq!(
            recommendation.evidence.localisation,
            LocalisationKind::RepeatedPattern
        );
        assert_eq!(
            recommendation.evidence.equivalent_pattern_bars,
            vec![0, 1, 2, 3]
        );
        assert!(
            recommendation.range.len() <= 2,
            "one representative section is suggested, not every identical bar"
        );
        assert!(recommendation.explanation.contains("same expected pattern"));
        assert!(!recommendation.evidence.late_deterioration);
    }

    #[test]
    fn separated_repeated_bars_are_not_forced_into_a_transition_drill() {
        let mut state = LearningState::new(8);
        let mut policy = policy();
        let scope = BarRange::new(0, 4);
        // Every performed bar has a pattern, as in production. Bars 0 and 4 are
        // the same expected pattern; only bar 0 keeps failing.
        let patterns = (0..=4)
            .map(|bar| {
                BarPattern::new(
                    bar,
                    if bar == 0 || bar == 4 {
                        7
                    } else {
                        bar as u64 + 10
                    },
                )
            })
            .collect::<Vec<_>>();
        recorded_with_patterns(
            &mut state,
            1,
            scope,
            60.0,
            vec![bar(0, 4, 0)],
            patterns.clone(),
        );
        for attempt in 2..=4 {
            recorded_with_patterns(
                &mut state,
                attempt,
                scope,
                60.0,
                vec![bar(0, 4, 2)],
                patterns.clone(),
            );
        }
        let last = recorded_with_patterns(&mut state, 5, scope, 60.0, vec![bar(0, 4, 2)], patterns);
        let DiagnosisOutcome::Recommendation(recommendation) =
            policy.observe(&state, &last, PracticeMode::Practice)
        else {
            panic!("expected a repeated-pattern recommendation");
        };
        assert_eq!(
            recommendation.evidence.localisation,
            LocalisationKind::RepeatedPattern,
            "a clean adjoining bar must not be sold as a transition"
        );
        assert_eq!(recommendation.evidence.equivalent_pattern_bars, vec![0, 4]);
        assert!(!recommendation.range.contains(1));
    }

    #[test]
    fn late_deterioration_in_a_repeated_sequence_is_not_averaged_away() {
        let mut state = LearningState::new(8);
        let mut policy = policy();
        let scope = BarRange::new(0, 3);
        let patterns = (0..4)
            .map(|bar| BarPattern::new(bar, 7))
            .collect::<Vec<_>>();
        recorded_with_patterns(
            &mut state,
            1,
            scope,
            60.0,
            vec![bar(0, 4, 0)],
            patterns.clone(),
        );
        for attempt in 2..=4 {
            recorded_with_patterns(
                &mut state,
                attempt,
                scope,
                60.0,
                vec![bar(3, 4, 3)],
                patterns.clone(),
            );
        }
        let last = recorded_with_patterns(&mut state, 5, scope, 60.0, vec![bar(3, 4, 3)], patterns);
        let DiagnosisOutcome::Recommendation(recommendation) =
            policy.observe(&state, &last, PracticeMode::Practice)
        else {
            panic!("expected a repeated-pattern recommendation");
        };
        assert!(recommendation.evidence.late_deterioration);
        assert!(
            recommendation.explanation.contains("deteriorated late"),
            "the recommendation must warn about endurance instead of assuming one bar is enough"
        );
        assert!(
            recommendation.range.len() > 1,
            "a late deterioration is not reduced to a single bar"
        );
    }

    #[test]
    fn invalid_configuration_is_rejected() {
        assert_eq!(
            DiagnosisPolicyConfig {
                min_comparable_attempts: 1,
                ..DiagnosisPolicyConfig::default()
            }
            .validated(),
            Err(DiagnosisConfigError::TooFewComparableAttempts)
        );
        assert_eq!(
            DiagnosisPolicyConfig {
                weak_bar_failing_attempts: 1,
                ..DiagnosisPolicyConfig::default()
            }
            .validated(),
            Err(DiagnosisConfigError::IsolatedBarThreshold)
        );
        assert_eq!(
            DiagnosisPolicyConfig {
                max_section_bars: 0,
                ..DiagnosisPolicyConfig::default()
            }
            .validated(),
            Err(DiagnosisConfigError::EmptySectionLimit)
        );
    }
}
