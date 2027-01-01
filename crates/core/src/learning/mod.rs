//! Composable adaptive learning controller.
//!
//! The controller separates four concerns:
//!
//! * [`observation`] - what the practice/scoring engines report, including the
//!   actual conditions of an attempt.
//! * [`state`] - recorded observations plus explicitly scoped conclusions
//!   (mastery evidence), which can be invalidated.
//! * [`mechanisms`] - reusable operations over evidence (familiarisation,
//!   acceptance, sustained detection, practice areas, precision safety).
//! * [`policy`] - the independently editable strategy that composes mechanisms
//!   into an explicit [`policy::LearningDecision`].
//!
//! [`LearningSession`] is the runtime integration point: it records one
//! completed attempt at a boundary, asks the policy for a decision, validates
//! it and returns it. It never applies tempo, schedules a metronome, matches
//! hits or scores. The existing practice execution and canonical scoring
//! engines remain authoritative.
//!
//! The application wires [`LearningSession`] into the Coach practice flow;
//! it never matches hits, scores or schedules audio itself.
//!
//! [`diagnosis::DiagnosisPolicy`] is the observation/diagnosis slice: it reads
//! settled comparable attempts and reports a persistent difficult section
//! without changing any practice setting.

mod coach_retest;
pub use coach_retest::{CoachRetest, CoachRetestResult};
mod coach_speed;
pub mod diagnosis;
pub mod guidance;
pub mod mechanisms;
pub mod observation;
pub mod patterns;
pub mod policy;
pub mod recommendation;
pub mod recurrence;
pub mod state;
pub mod support;
pub mod tempo;
pub mod trial;

pub use coach_speed::{
    CoachSpeedCheck, CoachSpeedControls, CoachSpeedOffer, CoachSpeedOfferKind,
    SPEED_CHECK_CLEAN_PASSES, SPEED_CHECK_MAX_ATTEMPTS,
};
pub use diagnosis::{
    DiagnosisChoice, DiagnosisConfigError, DiagnosisEvidence, DiagnosisOutcome, DiagnosisPolicy,
    DiagnosisPolicyConfig, DiagnosisPreference, DiagnosisRecommendation, DiagnosisSuppression,
    PracticeMode,
};
pub use guidance::{
    BarHitCount, ConditionChange, DecisionGuidance, GuidanceAction, GuidanceOutcome,
    MissingPrerequisite, NextConditions, ObservedCounts, SuccessMeasure, TimingBoundaryAdvice,
};
pub use mechanisms::{
    Acceptance, AcceptanceCriteria, AttemptQuality, MechanismError, PersistentPracticeArea,
    PracticeArea, PracticeAreaReason, PrecisionApplication, PrecisionAuthority, PrecisionBounds,
    PrecisionCommand, PrecisionError, PrecisionMechanism, PrecisionMovementKind,
    PrecisionOwnership, RepeatedPattern, Sustained, TransitionDiagnosis, conditions_changed,
    diagnose_transition, identify_persistent_practice_areas, repeated_pattern_groups,
};
pub use observation::{
    AttemptObservation, AttemptOutcome, BarObservation, BarPattern, BarRange,
    CanonicalAttemptResult, CanonicalWindows, ClickAudibility, MetronomeSupport, MusicalPattern,
    NoteTimingOutcome, NoteTimingRecord, ObservationReplay, PatternNote, PatternSignature,
    PracticeConditions,
};
pub use patterns::{
    AreaLocalisation, LocalisationKind, PatternEvidenceGroup, PatternOccurrence,
    aggregate_pattern_evidence, bar_patterns, localise_practice_area, musical_pattern, pattern_map,
};
pub use policy::{
    AdaptiveLearningPolicy, ConfigError, DecisionError, DecisionEvidence, DecisionExplanation,
    DifficultyDimension, ExplanationCode, FixedRepeatPolicy, LearningDecision, LearningPolicy,
    LearningPolicyConfig, MetronomePolicyConfig, MetronomeRequest, PracticeIntent, PracticeScope,
    PrecisionPolicyConfig, PrecisionRequest, SteadyCoachPolicy, TempoPolicyConfig, TempoRequest,
};
pub use recommendation::{
    BroadDifficultyReason, ManualPracticeChange, Recommendation, RecommendationAction,
    RecommendationConfigError, RecommendationEvidence, RecommendationIntent, RecommendationPolicy,
    RecommendationPolicyConfig, RecommendationPriority, TempoDirection, TimingDistribution,
};
pub use recurrence::{
    MIN_REPEATED_TIMING_PASSES, RepeatedTimingTarget, instrument_label, placement_word,
    select_repeated_timing_target, times_word,
};
pub use state::{
    AttemptRecord, BarFailureRecord, BarTimingRecord, EvidenceSample, EvidenceSummary,
    EvidenceWindow, InvalidationReason, LearningState, MasteryEvidence, RecordedAttempt,
};
pub use support::{
    SupportChange, SupportChangeReason, SupportConditions, SupportConfigError, SupportDimension,
    SupportEvent, SupportProgression, SupportProgressionConfig,
};
pub use tempo::{
    CountInChoice, TempoConfigError, TempoEvent, TempoPhase, TempoProgression,
    TempoProgressionConfig, achievable_start_bpm,
};
pub use trial::{
    PrecisionHold, PrecisionHoldState, REASSESSMENT_IMPROVEMENT_PCT, ReassessmentVerdict,
    TrialAcceptanceCriteria, TrialAttempt, TrialConfigError, TrialEvent, TrialReassessment,
    TrialRestoration, TrialSession, TrialStage, baseline_accuracy_pct,
};

/// Runtime integration of one policy with learning state and a single
/// precision authority.
#[derive(Debug, Clone)]
pub struct LearningSession<P: LearningPolicy> {
    config: LearningPolicyConfig,
    state: LearningState,
    policy: P,
    precision: PrecisionOwnership,
}

impl<P: LearningPolicy> LearningSession<P> {
    /// Build a session with validated configuration and the legacy precision
    /// authority. Cutover to policy-owned tolerance is explicit.
    pub fn new(policy: P, config: LearningPolicyConfig) -> Result<Self, ConfigError> {
        let config = config.validated()?;
        Ok(Self {
            state: LearningState::new(config.evidence_capacity),
            config,
            policy,
            precision: PrecisionOwnership::legacy(),
        })
    }

    pub fn policy_id(&self) -> &'static str {
        self.policy.id()
    }

    pub fn config(&self) -> &LearningPolicyConfig {
        &self.config
    }

    pub fn state(&self) -> &LearningState {
        &self.state
    }

    pub fn precision_authority(&self) -> PrecisionAuthority {
        self.precision.authority()
    }

    /// One-way cutover to policy-owned precision. Returns true on the first
    /// call, false afterwards; there is never a second owner.
    pub fn cut_over_precision(&mut self) -> bool {
        self.precision.cut_over_to_policy()
    }

    /// Resolve one policy tolerance request through the single owning
    /// authority. Before cutover the legacy authority ignores the request;
    /// after cutover the policy owns the tolerance and the mechanism only
    /// applies its safety bounds, context cap and tempo-change hold.
    pub fn apply_precision(
        &self,
        mechanism: &PrecisionMechanism,
        request: PrecisionRequest,
        previous_ms: f64,
        tempo_changed: bool,
        context_cap_ms: f64,
        quality: AttemptQuality,
    ) -> PrecisionCommand {
        self.precision.command(
            mechanism,
            policy::requested_tolerance(request),
            previous_ms,
            tempo_changed,
            context_cap_ms,
            quality,
        )
    }

    /// Consume one completed attempt at its boundary.
    ///
    /// The observation is recorded first (it is a fact), then the policy
    /// decides, then the decision is validated against the configuration,
    /// current conditions and the single precision authority. An accepted
    /// mastery conclusion is recorded only for decisions that demonstrate it.
    pub fn observe(
        &mut self,
        observation: &AttemptObservation,
    ) -> Result<LearningDecision, DecisionError> {
        self.state
            .record(observation, self.config.familiarisation_attempts);
        let decision = self.policy.decide(
            &self.state,
            observation,
            &self.config,
            self.precision.authority(),
        );
        decision.validate(
            &self.config,
            observation.conditions,
            self.precision.authority(),
        )?;
        self.state.record_decision(&decision);
        if observation.outcome.is_settled()
            && matches!(
                decision.explanation.code,
                ExplanationCode::TempoAdvanced
                    | ExplanationCode::MasteryUnderConditions
                    | ExplanationCode::Complete
            )
        {
            self.state.record_mastery(
                observation.conditions,
                observation.canonical.accuracy_pct(),
                observation.attempt,
            );
        }
        Ok(decision)
    }

    /// Typed guidance for a boundary where the policy's decision could not be
    /// validated. It keeps what actually happened and the current conditions,
    /// and asks for no difficulty movement, so the presentation layer never
    /// has to invent prose or leave the player without a next action.
    pub fn fallback_guidance(&self, observation: &AttemptObservation) -> DecisionGuidance {
        DecisionGuidance::from_attempt(
            &self.state,
            observation,
            &self.config,
            policy::PracticeIntent::Hold,
            policy::PracticeScope::FullSelection,
            policy::TempoRequest::Hold,
            policy::MetronomeRequest::Hold,
            policy::PrecisionRequest::Hold,
        )
    }

    /// Explicitly invalidate conclusions without discarding observation history.
    pub fn invalidate_mastery(&mut self, reason: InvalidationReason) {
        self.state.invalidate_mastery(reason);
    }

    /// Observe the attempt boundary for persistent-difficulty diagnosis.
    ///
    /// The attempt must already have been consumed by [`Self::observe`]. This
    /// only reads recorded evidence and returns a recommendation; it never
    /// changes tempo, metronome support or precision, so the active learning
    /// policy and the legacy adaptive controller stay authoritative.
    pub fn diagnose(
        &self,
        diagnosis: &mut DiagnosisPolicy,
        observation: &AttemptObservation,
        mode: PracticeMode,
    ) -> DiagnosisOutcome {
        diagnosis.observe(&self.state, observation, mode)
    }

    /// Full cold reset.
    pub fn reset(&mut self) {
        self.state.reset();
        self.precision = PrecisionOwnership::legacy();
    }
}

/// Error from a policy replay: invalid configuration or a rejected decision.
#[derive(Debug, Clone, PartialEq)]
pub enum ReplayError {
    Config(ConfigError),
    Decision(DecisionError),
}

impl From<ConfigError> for ReplayError {
    fn from(error: ConfigError) -> Self {
        Self::Config(error)
    }
}

impl From<DecisionError> for ReplayError {
    fn from(error: DecisionError) -> Self {
        Self::Decision(error)
    }
}

/// Convenience: replay a deterministic observation sequence through a policy,
/// returning each decision. Used by design tests and offline analysis.
pub fn replay_decisions<P: LearningPolicy>(
    policy: P,
    config: LearningPolicyConfig,
    replay: &ObservationReplay,
) -> Result<Vec<LearningDecision>, ReplayError> {
    let mut session = LearningSession::new(policy, config)?;
    replay
        .iter()
        .map(|observation| session.observe(observation).map_err(ReplayError::from))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::learning::observation::{
        BarObservation, BarRange, CanonicalAttemptResult, MetronomeSupport, PracticeConditions,
    };

    fn config() -> LearningPolicyConfig {
        LearningPolicyConfig::default()
    }

    fn observation(attempt: u64, perfect: usize) -> AttemptObservation {
        let mut observation = AttemptObservation::new(
            attempt,
            "exercise",
            vec![0],
            PracticeConditions::new(60.0, MetronomeSupport::Off, 60.0, 100.0),
        );
        observation.canonical = CanonicalAttemptResult {
            expected: 4,
            perfect,
            ..CanonicalAttemptResult::default()
        };
        observation.bars = vec![BarObservation {
            bar: 0,
            expected: 4,
            perfect,
            good: 0,
            early: 0,
            late: 0,
            missed: 4 - perfect,
            extra: 0,
            wrong_instrument: 0,
            matched_errors_ms: vec![10.0; perfect],
        }];
        observation
    }

    #[test]
    fn session_records_familiarisation_then_assesses() {
        let mut session = LearningSession::new(FixedRepeatPolicy, config()).unwrap();
        for attempt in 1..=4 {
            let decision = session.observe(&observation(attempt, 4)).unwrap();
            if attempt <= 2 {
                // Three familiarisation attempts are observed silently; the
                // decision after the third is already the assessed repeat.
                assert_eq!(decision.intent, PracticeIntent::Familiarise);
            } else {
                assert_eq!(decision.intent, PracticeIntent::Repeat);
            }
        }
        assert_eq!(session.state().evidence().samples().len(), 1);
    }

    /// Cold start is the first decision from an empty `LearningState`: every
    /// decision carries a reason and never changes more than one difficulty
    /// dimension, and the first substantive decision changes exactly one.
    #[test]
    fn cold_start_decisions_explain_and_change_at_most_one_dimension() {
        let config = LearningPolicyConfig {
            familiarisation_attempts: 0,
            ..config()
        };
        let mut session = LearningSession::new(AdaptiveLearningPolicy, config).unwrap();
        let conditions = PracticeConditions::new(60.0, MetronomeSupport::Off, 60.0, 100.0);
        let mut substantive = Vec::new();
        for attempt in 1..=6 {
            let decision = session.observe(&observation(attempt, 4)).unwrap();
            assert!(
                !decision.explanation.summary.trim().is_empty(),
                "every cold-start decision explains itself"
            );
            let changed = decision.changed_dimensions(conditions);
            assert!(
                changed.len() <= 1,
                "one difficulty dimension at a time, got {changed:?}"
            );
            if !changed.is_empty() {
                substantive.push((decision.explanation.code, changed));
            }
        }
        let (_, first_changed) = substantive.first().expect("a substantive decision");
        assert_eq!(first_changed.len(), 1);
    }

    struct PrecisionRequestingPolicy;

    impl LearningPolicy for PrecisionRequestingPolicy {
        fn id(&self) -> &'static str {
            "precision-request"
        }

        fn decide(
            &self,
            state: &LearningState,
            observation: &AttemptObservation,
            config: &LearningPolicyConfig,
            _precision_authority: PrecisionAuthority,
        ) -> LearningDecision {
            let _ = (state, config);
            LearningDecision {
                intent: PracticeIntent::Consolidate,
                scope: PracticeScope::FullSelection,
                tempo: TempoRequest::Hold,
                metronome: MetronomeRequest::Hold,
                precision: PrecisionRequest::SetToleranceMs(52.0),
                explanation: DecisionExplanation {
                    code: ExplanationCode::PrecisionAdjusted,
                    summary: "request a tighter practice window".into(),
                },
                evidence: DecisionEvidence {
                    assessed_attempts: 1,
                    mean_accuracy_pct: Some(observation.canonical.accuracy_pct()),
                    success_streak: 1,
                    difficulty_streak: 0,
                    familiarisation_remaining: 0,
                    mastery_under_conditions: false,
                },
                guidance: crate::learning::guidance::DecisionGuidance::from_attempt(
                    state,
                    observation,
                    config,
                    PracticeIntent::Consolidate,
                    PracticeScope::FullSelection,
                    TempoRequest::Hold,
                    MetronomeRequest::Hold,
                    PrecisionRequest::SetToleranceMs(52.0),
                ),
                coach_retest: None,
            }
        }
    }

    #[test]
    fn precision_requests_fail_until_explicit_cutover() {
        let mut session = LearningSession::new(PrecisionRequestingPolicy, config()).unwrap();
        assert_eq!(
            session.observe(&observation(1, 4)),
            Err(DecisionError::PrecisionNotAuthorised)
        );
        assert!(session.cut_over_precision());
        assert!(!session.cut_over_precision());
        let decision = session.observe(&observation(2, 4)).unwrap();
        assert_eq!(decision.precision, PrecisionRequest::SetToleranceMs(52.0));
    }

    #[test]
    fn only_the_policy_authority_mutates_tolerance_after_cutover() {
        let mechanism = PrecisionMechanism::default();
        let quality = AttemptQuality::new(4, 4, true);
        let mut session = LearningSession::new(PrecisionRequestingPolicy, config()).unwrap();

        // While the legacy tracker owns the tolerance, a policy request is
        // reported as ignored and never changes the value.
        let legacy = session.apply_precision(
            &mechanism,
            PrecisionRequest::SetToleranceMs(52.0),
            60.0,
            false,
            100.0,
            quality,
        );
        assert_eq!(legacy.owner, PrecisionAuthority::LegacyAutonomous);
        assert!(legacy.policy_request_ignored);
        assert_eq!(legacy.tolerance_ms, 60.0);

        assert!(session.cut_over_precision());
        assert_eq!(
            session.precision_authority(),
            PrecisionAuthority::PolicyOwned
        );
        let policy = session.apply_precision(
            &mechanism,
            PrecisionRequest::SetToleranceMs(52.0),
            60.0,
            false,
            100.0,
            quality,
        );
        assert_eq!(policy.owner, PrecisionAuthority::PolicyOwned);
        assert!(!policy.policy_request_ignored);
        assert_eq!(policy.tolerance_ms, 52.0);

        // Even the policy owner holds across a tempo change.
        let held = session.apply_precision(
            &mechanism,
            PrecisionRequest::SetToleranceMs(40.0),
            52.0,
            true,
            100.0,
            quality,
        );
        assert_eq!(held.tolerance_ms, 52.0);
        assert!(held.policy_request_ignored);
    }

    fn difficulty_observation(attempt: u64) -> AttemptObservation {
        // Attributable timing evidence (all expected notes matched) with low
        // accuracy, so sustained difficulty reaches the precision branch.
        let mut observation = AttemptObservation::new(
            attempt,
            "exercise",
            vec![0, 1, 2, 3],
            PracticeConditions::new(60.0, MetronomeSupport::Click, 60.0, 100.0),
        );
        observation.canonical = CanonicalAttemptResult {
            expected: 4,
            early: 4,
            ..CanonicalAttemptResult::default()
        };
        observation.bars = vec![BarObservation {
            bar: 0,
            expected: 4,
            perfect: 0,
            good: 0,
            early: 4,
            late: 0,
            missed: 0,
            extra: 0,
            wrong_instrument: 0,
            matched_errors_ms: vec![10.0; 4],
        }];
        observation
    }

    #[test]
    fn legacy_precision_authority_does_not_fail_the_adaptive_policy_replay() {
        let mut session = LearningSession::new(AdaptiveLearningPolicy, config()).unwrap();
        assert_eq!(
            session.precision_authority(),
            PrecisionAuthority::LegacyAutonomous
        );
        let mut last = None;
        for attempt in 1..=6 {
            last = Some(
                session
                    .observe(&difficulty_observation(attempt))
                    .expect("the default legacy authority must not reject the policy"),
            );
        }
        let legacy = last.unwrap();
        assert_eq!(legacy.explanation.code, ExplanationCode::TempoReduced);
        assert_eq!(legacy.precision, PrecisionRequest::Hold);
        assert_eq!(legacy.tempo, TempoRequest::Set(55.0));

        // After explicit cutover the same evidence lets the policy own the
        // precision decision instead of falling through to a tempo change.
        assert!(session.cut_over_precision());
        let policy = session
            .observe(&difficulty_observation(7))
            .expect("policy-owned precision request is authorised");
        assert_eq!(policy.explanation.code, ExplanationCode::PrecisionAdjusted);
        assert_eq!(policy.precision, PrecisionRequest::SetToleranceMs(68.0));
        assert_eq!(policy.tempo, TempoRequest::Hold);
    }

    #[test]
    fn advancing_decision_records_scoped_mastery() {
        let config = LearningPolicyConfig {
            familiarisation_attempts: 0,
            ..config()
        };
        let mut session = LearningSession::new(AdaptiveLearningPolicy, config).unwrap();
        for attempt in 1..=3 {
            session.observe(&observation(attempt, 4)).unwrap();
        }
        let conditions = PracticeConditions::new(60.0, MetronomeSupport::Off, 60.0, 100.0);
        assert!(session.state().mastery_under(conditions).is_some());
        session.invalidate_mastery(InvalidationReason::ExplicitReset);
        assert!(session.state().mastery_under(conditions).is_none());
    }

    #[test]
    fn aborted_attempts_do_not_record_mastery() {
        let config = LearningPolicyConfig {
            familiarisation_attempts: 0,
            ..config()
        };
        let mut session = LearningSession::new(AdaptiveLearningPolicy, config).unwrap();
        let mut aborted = observation(1, 4);
        aborted.outcome = AttemptOutcome::Aborted;
        session.observe(&aborted).unwrap();
        let conditions = PracticeConditions::new(60.0, MetronomeSupport::Off, 60.0, 100.0);
        assert!(session.state().mastery_under(conditions).is_none());
    }

    #[test]
    fn session_diagnoses_without_changing_learning_state() {
        let config = LearningPolicyConfig {
            familiarisation_attempts: 0,
            ..config()
        };
        let mut session = LearningSession::new(AdaptiveLearningPolicy, config).unwrap();
        let mut diagnosis = DiagnosisPolicy::new(DiagnosisPolicyConfig::default()).unwrap();
        let mut last = None;
        for attempt in 1..=4 {
            let observation = observation(attempt, 0);
            session.observe(&observation).unwrap();
            last = Some(observation);
        }
        let observation = last.unwrap();
        let attempts = session.state().attempts().len();
        let outcome = session.diagnose(&mut diagnosis, &observation, PracticeMode::Practice);
        let DiagnosisOutcome::Recommendation(recommendation) = outcome else {
            panic!("expected a diagnosis, got {outcome:?}");
        };
        assert_eq!(recommendation.range, BarRange::new(0, 0));
        assert_eq!(
            session.state().attempts().len(),
            attempts,
            "diagnosis only reads recorded evidence"
        );
        assert_eq!(
            session.diagnose(&mut diagnosis, &observation, PracticeMode::Performance),
            DiagnosisOutcome::Suppressed(DiagnosisSuppression::PerformanceMode)
        );
    }
}
