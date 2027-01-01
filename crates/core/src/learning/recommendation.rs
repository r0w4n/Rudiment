//! Single evidence-based next-practice recommendation policy (#849).
//!
//! The policy is the one owner of ranking, tunable thresholds, ignore and
//! retirement state, accepted-intervention finishing and recovery recognition.
//! It consumes settled, comparable canonical observations and returns at most
//! one typed [`Recommendation`] at an attempt boundary; often it returns none.
//!
//! Ranking order:
//! validity/intent gate -> finishing an accepted intervention -> recognising
//! recovery -> recurring specific obstacle -> broad difficulty reduction ->
//! building independence -> tempo -> silence. The execution layer reads only
//! typed actions and evidence, never presentation strings.

use std::collections::{BTreeMap, BTreeSet};

use crate::Instrument;
use crate::practice::{TEMPO_MAX_BPM, TEMPO_MIN_BPM, Tempo};

use super::observation::{AttemptObservation, CanonicalAttemptResult, NoteTimingOutcome};
use super::recurrence::{
    MIN_REPEATED_TIMING_PASSES, RepeatedTimingTarget, select_repeated_timing_target,
};
use super::state::LearningState;

/// Slower/faster tempo direction for a typed tempo action.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TempoDirection {
    Faster,
    Slower,
}

/// Explicit player intent changes that cancel a pending recommendation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ManualPracticeChange {
    Tempo,
    Click,
    Exercise,
}

/// Whether an observation came from ordinary scored practice or free/unscored
/// technique practice.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RecommendationIntent {
    #[default]
    ScoredPractice,
    FreePractice,
}

/// Named, tunable hypotheses for the recommendation policy.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RecommendationPolicyConfig {
    /// Comparable settled passes required before a recurring obstacle may be
    /// selected. Reuses the recurrence owner's two-pass minimum.
    pub min_comparable_passes: u32,
    /// Broad difficulty is visible inside one settled performance when enough
    /// notes show the same pattern; one pass is the starting hypothesis.
    pub broad_difficulty_min_passes: u32,
    /// Accuracy below this percentage counts as low accuracy.
    pub broad_difficulty_accuracy_pct: f64,
    /// Minimum expected notes before distribution evidence may describe broad
    /// difficulty. Short exercises do not qualify.
    pub broad_timing_min_notes: usize,
    /// Share of canonically matched notes outside the Perfect bucket that
    /// counts as a broad distribution issue rather than a local blip.
    pub broad_timing_outside_perfect_share: f64,
    /// Fraction of current BPM for one tempo offer; bounded to 3–5%.
    pub tempo_step_fraction: f64,
    /// Lowest tempo a tempo offer may target.
    pub tempo_min_bpm: f64,
    /// Highest tempo a tempo offer may target.
    pub tempo_max_bpm: f64,
    /// Consecutive clean comparable passes at or above the accuracy threshold
    /// required before offering a faster tempo.
    pub sustained_control_min_passes: u32,
    /// Minimum accuracy for a pass to count as sustained control.
    pub sustained_control_min_accuracy_pct: f64,
    /// Consecutive clean control passes required for the independence action,
    /// which is disabled by default for Delivery A.
    pub independence_min_clean_passes: u32,
    /// Explicit opt-in for the later independence follow-up. Defaults to false.
    pub independence_enabled: bool,
    /// Ignore count that retires one recommendation family for the session.
    pub ignore_retire_after: u32,
    /// Failed unassisted verification count that retires one intervention.
    pub failed_verification_retire_after: u32,
    /// Bounded evidence window for acceptance-style summaries.
    pub evidence_capacity: usize,
    /// Bounded tracked obstacles.
    pub max_tracked_obstacles: usize,
    /// Bounded suppressed evidence keys.
    pub max_suppressed_offers: usize,
    /// Bounded retired recommendation families.
    pub max_retired_families: usize,
}

impl Default for RecommendationPolicyConfig {
    fn default() -> Self {
        Self {
            min_comparable_passes: MIN_REPEATED_TIMING_PASSES,
            broad_difficulty_min_passes: 1,
            broad_difficulty_accuracy_pct: 80.0,
            broad_timing_min_notes: 16,
            broad_timing_outside_perfect_share: 0.60,
            tempo_step_fraction: 0.04,
            tempo_min_bpm: TEMPO_MIN_BPM,
            tempo_max_bpm: TEMPO_MAX_BPM,
            sustained_control_min_passes: 3,
            sustained_control_min_accuracy_pct: 95.0,
            independence_min_clean_passes: 3,
            independence_enabled: false,
            ignore_retire_after: 2,
            failed_verification_retire_after: 2,
            evidence_capacity: 8,
            max_tracked_obstacles: 8,
            max_suppressed_offers: 16,
            max_retired_families: 16,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum RecommendationConfigError {
    #[error("recommendation thresholds must be finite")]
    NonFiniteThreshold,
    #[error("recommendation accuracy thresholds must be between 0 and 100")]
    InvalidAccuracyThreshold,
    #[error("recommendation share thresholds must be between 0 and 1")]
    InvalidShareThreshold,
    #[error("recommendation tempo step fraction must be between 0.03 and 0.05")]
    InvalidTempoStepFraction,
    #[error("recommendation tempo bounds must be finite, ordered and within practice limits")]
    InvalidTempoBounds,
    #[error("recommendation pass, note or capacity thresholds must be positive")]
    NonPositiveThreshold,
}

impl RecommendationPolicyConfig {
    pub fn validated(self) -> Result<Self, RecommendationConfigError> {
        let finite = [
            self.broad_difficulty_accuracy_pct,
            self.broad_timing_outside_perfect_share,
            self.tempo_step_fraction,
            self.tempo_min_bpm,
            self.tempo_max_bpm,
            self.sustained_control_min_accuracy_pct,
        ];
        if finite.iter().any(|value| !value.is_finite()) {
            return Err(RecommendationConfigError::NonFiniteThreshold);
        }
        for accuracy in [
            self.broad_difficulty_accuracy_pct,
            self.sustained_control_min_accuracy_pct,
        ] {
            if !(0.0..=100.0).contains(&accuracy) {
                return Err(RecommendationConfigError::InvalidAccuracyThreshold);
            }
        }
        if !(0.0..=1.0).contains(&self.broad_timing_outside_perfect_share) {
            return Err(RecommendationConfigError::InvalidShareThreshold);
        }
        if !(0.03..=0.05).contains(&self.tempo_step_fraction) {
            return Err(RecommendationConfigError::InvalidTempoStepFraction);
        }
        if self.tempo_min_bpm < TEMPO_MIN_BPM
            || self.tempo_max_bpm > TEMPO_MAX_BPM
            || self.tempo_min_bpm >= self.tempo_max_bpm
        {
            return Err(RecommendationConfigError::InvalidTempoBounds);
        }
        if [
            self.min_comparable_passes,
            self.broad_difficulty_min_passes,
            self.sustained_control_min_passes,
            self.independence_min_clean_passes,
            self.ignore_retire_after,
            self.failed_verification_retire_after,
        ]
        .contains(&0)
            || self.broad_timing_min_notes == 0
            || self.evidence_capacity == 0
            || self.max_tracked_obstacles == 0
            || self.max_suppressed_offers == 0
            || self.max_retired_families == 0
        {
            return Err(RecommendationConfigError::NonPositiveThreshold);
        }
        Ok(self)
    }
}

/// Timing distribution of one settled performance, preserving shape rather
/// than collapsing it to a mean. `outside_perfect_share` and the canonical
/// counts distinguish one late outlier from uniformly late Good notes even
/// when their mean signed error is identical.
#[derive(Debug, Clone, PartialEq)]
pub struct TimingDistribution {
    pub expected: usize,
    pub perfect: usize,
    pub good: usize,
    pub early: usize,
    pub late: usize,
    pub missed: usize,
    pub extra: usize,
    pub wrong_instrument: usize,
    pub on_time: usize,
    pub matched: usize,
    pub outside_perfect: usize,
    pub outside_perfect_share: f64,
    pub mean_error_ms: Option<f64>,
    pub median_error_ms: Option<f64>,
    pub late_error_share: f64,
}

impl TimingDistribution {
    pub fn from_observation(observation: &AttemptObservation) -> Self {
        let canonical = observation.canonical;
        Self::from_parts(
            canonical,
            observation
                .bars
                .iter()
                .flat_map(|bar| bar.matched_errors_ms.iter().copied()),
        )
    }

    fn from_parts(canonical: CanonicalAttemptResult, errors: impl Iterator<Item = f64>) -> Self {
        let mut errors: Vec<f64> = errors.filter(|error| error.is_finite()).collect();
        let matched = canonical.matched();
        let on_time = canonical.perfect + canonical.good;
        let outside_perfect = canonical.good + canonical.early + canonical.late;
        let outside_perfect_share = if matched == 0 {
            0.0
        } else {
            outside_perfect as f64 / matched as f64
        };
        let mean_error_ms =
            (!errors.is_empty()).then(|| errors.iter().sum::<f64>() / errors.len() as f64);
        let median_error_ms = {
            errors.sort_by(f64::total_cmp);
            let len = errors.len();
            if len == 0 {
                None
            } else if len % 2 == 1 {
                Some(errors[len / 2])
            } else {
                Some((errors[len / 2 - 1] + errors[len / 2]) / 2.0)
            }
        };
        let late_error_share = if errors.is_empty() {
            0.0
        } else {
            errors.iter().filter(|error| **error > 0.0).count() as f64 / errors.len() as f64
        };
        Self {
            expected: canonical.expected,
            perfect: canonical.perfect,
            good: canonical.good,
            early: canonical.early,
            late: canonical.late,
            missed: canonical.missed,
            extra: canonical.extra,
            wrong_instrument: canonical.wrong_instrument,
            on_time,
            matched,
            outside_perfect,
            outside_perfect_share,
            mean_error_ms,
            median_error_ms,
            late_error_share,
        }
    }

    pub fn broad_imperfection(&self, min_notes: usize, min_share: f64) -> bool {
        self.matched > 0 && self.expected >= min_notes && self.outside_perfect_share >= min_share
    }
}

/// Why broad difficulty was selected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BroadDifficultyReason {
    LowAccuracy,
    BroadTimingDistribution,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecommendationPriority {
    FinishIntervention,
    RecogniseRecovery,
    RecurringObstacle,
    BroadDifficulty,
    Independence,
    Tempo,
}

impl RecommendationPriority {
    /// Higher priority sorts first. Documented here so tests and callers read
    /// one ordering.
    pub fn rank(self) -> u8 {
        match self {
            Self::FinishIntervention => 0,
            Self::RecogniseRecovery => 1,
            Self::RecurringObstacle => 2,
            Self::BroadDifficulty => 3,
            Self::Independence => 4,
            Self::Tempo => 5,
        }
    }
}

/// Concrete typed action; acceptance executes the existing practice primitive
/// that matches this variant. No English text is parsed by execution.
#[derive(Debug, Clone, PartialEq)]
pub enum RecommendationAction {
    VerifyWithoutHelp {
        intervention_id: u64,
        target: Option<RepeatedTimingTarget>,
    },
    ReportRecovery {
        target: RepeatedTimingTarget,
    },
    TargetedHelp {
        target: RepeatedTimingTarget,
    },
    ReduceDifficulty {
        bpm: f64,
    },
    BuildIndependence,
    AdjustTempo {
        direction: TempoDirection,
        bpm: f64,
    },
}

impl RecommendationAction {
    pub fn target(&self) -> Option<RepeatedTimingTarget> {
        match self {
            Self::VerifyWithoutHelp { target, .. } => *target,
            Self::ReportRecovery { target } | Self::TargetedHelp { target } => Some(*target),
            Self::ReduceDifficulty { .. } | Self::BuildIndependence | Self::AdjustTempo { .. } => {
                None
            }
        }
    }

    pub fn bpm(&self) -> Option<f64> {
        match self {
            Self::ReduceDifficulty { bpm } | Self::AdjustTempo { bpm, .. } => Some(*bpm),
            _ => None,
        }
    }
}

/// Typed facts behind one recommendation.
#[derive(Debug, Clone, PartialEq)]
pub enum RecommendationEvidence {
    FinishIntervention {
        intervention_id: u64,
        accepted: Box<RecommendationAction>,
        comparable_passes: u32,
        timing: TimingDistribution,
    },
    Recovery {
        target: RepeatedTimingTarget,
        comparable_passes: u32,
        timing: TimingDistribution,
    },
    RecurringObstacle {
        target: RepeatedTimingTarget,
        comparable_passes: u32,
        timing: TimingDistribution,
    },
    BroadDifficulty {
        reason: BroadDifficultyReason,
        accuracy_pct: f64,
        comparable_passes: u32,
        timing: TimingDistribution,
    },
    Independence {
        clean_control_passes: u32,
        comparable_passes: u32,
        accuracy_pct: f64,
        timing: TimingDistribution,
    },
    Tempo {
        direction: TempoDirection,
        current_bpm: f64,
        next_bpm: f64,
        accuracy_pct: f64,
        comparable_passes: u32,
        timing: TimingDistribution,
    },
}

impl RecommendationEvidence {
    pub fn timing(&self) -> &TimingDistribution {
        match self {
            Self::FinishIntervention { timing, .. }
            | Self::Recovery { timing, .. }
            | Self::RecurringObstacle { timing, .. }
            | Self::BroadDifficulty { timing, .. }
            | Self::Independence { timing, .. }
            | Self::Tempo { timing, .. } => timing,
        }
    }
}

/// At most one typed recommendation per settled observation set.
#[derive(Debug, Clone, PartialEq)]
pub struct Recommendation {
    pub priority: RecommendationPriority,
    pub action: RecommendationAction,
    pub evidence: RecommendationEvidence,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum OfferFamily {
    RecurringObstacle {
        scope: u64,
        bar: usize,
        offset_micro_beats: i64,
        instrument: Instrument,
        direction: NoteTimingOutcome,
        authored_order: usize,
    },
    BroadDifficulty {
        scope: u64,
    },
    Independence {
        scope: u64,
    },
    TempoFaster {
        scope: u64,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct OfferEvidenceKey {
    family: OfferFamily,
    comparable_passes: u32,
    expected: usize,
    perfect: usize,
    good: usize,
    early: usize,
    late: usize,
    missed: usize,
    affected_passes: u32,
    observed_count: u32,
    clean_control_passes: u32,
}

#[derive(Debug, Clone)]
struct TrackedObstacle {
    family: OfferFamily,
    target: RepeatedTimingTarget,
    scope: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum InterventionStage {
    AwaitingAcceptedRun,
    AwaitingVerification,
}

#[derive(Debug, Clone)]
struct AcceptedIntervention {
    id: u64,
    family: OfferFamily,
    action: RecommendationAction,
    target: Option<RepeatedTimingTarget>,
    stage: InterventionStage,
}

/// Bounded deterministic recommendation state and policy.
#[derive(Debug, Clone)]
pub struct RecommendationPolicy {
    config: RecommendationPolicyConfig,
    state: LearningState,
    pending: Option<Recommendation>,
    pending_family: Option<OfferFamily>,
    suppressed: BTreeSet<OfferEvidenceKey>,
    retired: BTreeSet<OfferFamily>,
    ignore_counts: BTreeMap<OfferFamily, u32>,
    failure_counts: BTreeMap<OfferFamily, u32>,
    tracked: Vec<TrackedObstacle>,
    accepted: Option<AcceptedIntervention>,
    next_intervention_id: u64,
}

impl RecommendationPolicy {
    pub fn new(config: RecommendationPolicyConfig) -> Result<Self, RecommendationConfigError> {
        let config = config.validated()?;
        Ok(Self {
            state: LearningState::new(config.evidence_capacity),
            config,
            pending: None,
            pending_family: None,
            suppressed: BTreeSet::new(),
            retired: BTreeSet::new(),
            ignore_counts: BTreeMap::new(),
            failure_counts: BTreeMap::new(),
            tracked: Vec::new(),
            accepted: None,
            next_intervention_id: 1,
        })
    }

    pub fn config(&self) -> RecommendationPolicyConfig {
        self.config
    }

    pub fn pending_recommendation(&self) -> Option<&Recommendation> {
        self.pending.as_ref()
    }

    /// Observe one settled performance in ordinary scored practice.
    pub fn observe(&mut self, observation: &AttemptObservation) -> Option<Recommendation> {
        self.observe_with_intent(observation, RecommendationIntent::ScoredPractice)
    }

    /// Observe one attempt boundary with explicit intent. Free/unscored
    /// practice never records evidence and never returns a recommendation.
    pub fn observe_with_intent(
        &mut self,
        observation: &AttemptObservation,
        intent: RecommendationIntent,
    ) -> Option<Recommendation> {
        // A re-delivered attempt boundary is idempotent: it mutates no pending,
        // accepted or tracked state and never re-emits an offer.
        let duplicate = self.state.attempts().iter().any(|record| {
            record.attempt == observation.attempt
                && record.exercise == observation.exercise
                && record.content_hash == observation.content_hash
                && record.selected_track == observation.selected_track
        });
        if duplicate {
            return None;
        }
        self.pending = None;
        self.pending_family = None;
        if intent == RecommendationIntent::FreePractice {
            return None;
        }
        if !observation.outcome.is_settled()
            || observation.canonical.expected == 0
            || observation.canonical.matched() == 0
        {
            return None;
        }
        self.state.record(observation, 0);
        let comparable_passes = self.comparable_passes(observation);
        let timing = TimingDistribution::from_observation(observation);
        let accuracy_pct = observation.canonical.accuracy_pct();
        let scope = scope_key(observation);

        // 1. Finish an accepted intervention before offering anything new.
        if let Some(mut accepted) = self.accepted.take() {
            match accepted.stage {
                InterventionStage::AwaitingAcceptedRun => {
                    accepted.stage = InterventionStage::AwaitingVerification;
                    let recommendation = Recommendation {
                        priority: RecommendationPriority::FinishIntervention,
                        action: RecommendationAction::VerifyWithoutHelp {
                            intervention_id: accepted.id,
                            target: accepted.target,
                        },
                        evidence: RecommendationEvidence::FinishIntervention {
                            intervention_id: accepted.id,
                            accepted: Box::new(accepted.action.clone()),
                            comparable_passes,
                            timing,
                        },
                    };
                    let family = accepted.family;
                    self.accepted = Some(accepted);
                    self.pending = Some(recommendation.clone());
                    self.pending_family = Some(family);
                    return Some(recommendation);
                }
                InterventionStage::AwaitingVerification => {
                    // A tempo/independence intervention has no target to verify;
                    // finishing it returns no stacked offer.
                    let target = accepted.target?;
                    match target_outcome(observation, &target) {
                        Some(NoteTimingOutcome::OnTime) => {
                            self.retire(accepted.family);
                            self.remove_tracked(accepted.family);
                            return Some(self.recovery_recommendation(
                                target,
                                comparable_passes,
                                timing,
                            ));
                        }
                        Some(_) => {
                            self.note_failed_verification(accepted.family);
                            if self.is_retired(accepted.family) {
                                self.remove_tracked(accepted.family);
                                return None;
                            }
                            // Bounded retry may offer the aid again below.
                        }
                        None => {
                            // Not enough evidence to verify yet; keep waiting.
                            self.accepted = Some(accepted);
                            return None;
                        }
                    }
                }
            }
        }

        // 2. Recognise recovery of a tracked recurring obstacle immediately.
        if let Some(index) = self.tracked.iter().position(|tracked| {
            tracked.scope == scope
                && target_outcome(observation, &tracked.target) == Some(NoteTimingOutcome::OnTime)
        }) {
            let tracked = self.tracked.remove(index);
            self.retire(tracked.family);
            self.remove_tracked(tracked.family);
            return Some(self.recovery_recommendation(tracked.target, comparable_passes, timing));
        }

        // 3. Recurring specific obstacle, reusing the recurrence owner.
        if comparable_passes >= self.config.min_comparable_passes
            && let Some(target) = select_repeated_timing_target(self.state.attempts(), observation)
        {
            let family = OfferFamily::RecurringObstacle {
                scope,
                bar: target.bar,
                offset_micro_beats: target.offset_micro_beats,
                instrument: target.instrument,
                direction: target.direction,
                authored_order: target.authored_order,
            };
            if !self.is_retired(family) {
                self.track_obstacle(TrackedObstacle {
                    family,
                    target,
                    scope,
                });
                let key = OfferEvidenceKey {
                    family,
                    comparable_passes,
                    expected: timing.expected,
                    perfect: timing.perfect,
                    good: timing.good,
                    early: timing.early,
                    late: timing.late,
                    missed: timing.missed,
                    affected_passes: target.affected_passes,
                    observed_count: target.observed_count,
                    clean_control_passes: 0,
                };
                if self.suppressed.contains(&key) {
                    return None;
                }
                return self.offer(
                    Recommendation {
                        priority: RecommendationPriority::RecurringObstacle,
                        action: RecommendationAction::TargetedHelp { target },
                        evidence: RecommendationEvidence::RecurringObstacle {
                            target,
                            comparable_passes,
                            timing,
                        },
                    },
                    key,
                );
            }
        }

        // 4. Broad difficulty reduction.
        let broad_reason = if accuracy_pct < self.config.broad_difficulty_accuracy_pct {
            Some(BroadDifficultyReason::LowAccuracy)
        } else if timing.broad_imperfection(
            self.config.broad_timing_min_notes,
            self.config.broad_timing_outside_perfect_share,
        ) {
            Some(BroadDifficultyReason::BroadTimingDistribution)
        } else {
            None
        };
        if let Some(reason) = broad_reason
            && comparable_passes >= self.config.broad_difficulty_min_passes
            && let Some(bpm) = bounded_tempo_step(
                observation.conditions.bpm,
                TempoDirection::Slower,
                &self.config,
            )
        {
            let family = OfferFamily::BroadDifficulty { scope };
            if !self.is_retired(family) {
                let key = OfferEvidenceKey {
                    family,
                    comparable_passes,
                    expected: timing.expected,
                    perfect: timing.perfect,
                    good: timing.good,
                    early: timing.early,
                    late: timing.late,
                    missed: timing.missed,
                    affected_passes: 0,
                    observed_count: 0,
                    clean_control_passes: 0,
                };
                if self.suppressed.contains(&key) {
                    return None;
                }
                return self.offer(
                    Recommendation {
                        priority: RecommendationPriority::BroadDifficulty,
                        action: RecommendationAction::ReduceDifficulty { bpm },
                        evidence: RecommendationEvidence::BroadDifficulty {
                            reason,
                            accuracy_pct,
                            comparable_passes,
                            timing,
                        },
                    },
                    key,
                );
            }
        }

        // 5. Independence, only when the later follow-up explicitly enables it.
        let clean_control_passes = self.clean_control_passes(observation);
        if self.config.independence_enabled
            && clean_control_passes >= self.config.independence_min_clean_passes
        {
            let family = OfferFamily::Independence { scope };
            if !self.is_retired(family) {
                let key = OfferEvidenceKey {
                    family,
                    comparable_passes,
                    expected: timing.expected,
                    perfect: timing.perfect,
                    good: timing.good,
                    early: timing.early,
                    late: timing.late,
                    missed: timing.missed,
                    affected_passes: 0,
                    observed_count: 0,
                    clean_control_passes,
                };
                if self.suppressed.contains(&key) {
                    return None;
                }
                return self.offer(
                    Recommendation {
                        priority: RecommendationPriority::Independence,
                        action: RecommendationAction::BuildIndependence,
                        evidence: RecommendationEvidence::Independence {
                            clean_control_passes,
                            comparable_passes,
                            accuracy_pct,
                            timing,
                        },
                    },
                    key,
                );
            }
        }

        // 6. Tempo after sustained control.
        if clean_control_passes >= self.config.sustained_control_min_passes
            && observation.canonical.accuracy_pct()
                >= self.config.sustained_control_min_accuracy_pct
            && let Some(bpm) = bounded_tempo_step(
                observation.conditions.bpm,
                TempoDirection::Faster,
                &self.config,
            )
        {
            let family = OfferFamily::TempoFaster { scope };
            if !self.is_retired(family) {
                let key = OfferEvidenceKey {
                    family,
                    comparable_passes,
                    expected: timing.expected,
                    perfect: timing.perfect,
                    good: timing.good,
                    early: timing.early,
                    late: timing.late,
                    missed: timing.missed,
                    affected_passes: 0,
                    observed_count: 0,
                    clean_control_passes,
                };
                if self.suppressed.contains(&key) {
                    return None;
                }
                let current_bpm = observation.conditions.bpm;
                return self.offer(
                    Recommendation {
                        priority: RecommendationPriority::Tempo,
                        action: RecommendationAction::AdjustTempo {
                            direction: TempoDirection::Faster,
                            bpm,
                        },
                        evidence: RecommendationEvidence::Tempo {
                            direction: TempoDirection::Faster,
                            current_bpm,
                            next_bpm: bpm,
                            accuracy_pct,
                            comparable_passes,
                            timing,
                        },
                    },
                    key,
                );
            }
        }

        // 7. Silence.
        None
    }

    /// Record the player's choice on the current offer.
    pub fn ignore(&mut self) {
        let Some(recommendation) = self.pending.take() else {
            return;
        };
        let Some(family) = self.pending_family.take() else {
            return;
        };
        let count = self.ignore_counts.entry(family).or_insert(0);
        *count = count.saturating_add(1);
        let retired = *count >= self.config.ignore_retire_after;
        Self::bound_map(&mut self.ignore_counts, self.config.max_retired_families);
        if retired {
            self.retire(family);
            self.remove_tracked(family);
            return;
        }
        if let Some(key) = self.evidence_key_for(&recommendation, family) {
            self.suppressed.insert(key);
            while self.suppressed.len() > self.config.max_suppressed_offers {
                let first = self.suppressed.iter().next().copied();
                if let Some(first) = first {
                    self.suppressed.remove(&first);
                }
            }
        }
    }

    /// Accept the current actionable offer. Returns the accepted recommendation
    /// so the caller can execute the typed action once.
    pub fn accept(&mut self) -> Option<Recommendation> {
        let recommendation = self.pending.take()?;
        let family = self.pending_family.take();
        match &recommendation.action {
            RecommendationAction::VerifyWithoutHelp { .. }
            | RecommendationAction::ReportRecovery { .. } => Some(recommendation),
            _ => {
                let family = family?;
                let id = self.next_intervention_id;
                self.next_intervention_id = self.next_intervention_id.saturating_add(1);
                self.accepted = Some(AcceptedIntervention {
                    id,
                    family,
                    action: recommendation.action.clone(),
                    target: recommendation.action.target(),
                    stage: InterventionStage::AwaitingAcceptedRun,
                });
                Some(recommendation)
            }
        }
    }

    /// Manual tempo/click/exercise changes cancel a pending recommendation and
    /// discard earlier evidence, so old evidence cannot override the choice.
    pub fn note_manual_change(&mut self, _change: ManualPracticeChange) {
        self.pending = None;
        self.pending_family = None;
        self.accepted = None;
        self.tracked.clear();
        self.suppressed.clear();
        self.state = LearningState::new(self.config.evidence_capacity);
    }

    fn offer(
        &mut self,
        recommendation: Recommendation,
        key: OfferEvidenceKey,
    ) -> Option<Recommendation> {
        if self.is_retired(key.family) || self.suppressed.contains(&key) {
            return None;
        }
        self.pending = Some(recommendation.clone());
        self.pending_family = Some(key.family);
        Some(recommendation)
    }

    fn recovery_recommendation(
        &mut self,
        target: RepeatedTimingTarget,
        comparable_passes: u32,
        timing: TimingDistribution,
    ) -> Recommendation {
        Recommendation {
            priority: RecommendationPriority::RecogniseRecovery,
            action: RecommendationAction::ReportRecovery { target },
            evidence: RecommendationEvidence::Recovery {
                target,
                comparable_passes,
                timing,
            },
        }
    }

    fn comparable_passes(&self, observation: &AttemptObservation) -> u32 {
        self.state
            .attempts()
            .iter()
            .filter(|record| {
                record.matches_comparison(observation)
                    && record.canonical.expected > 0
                    && record.canonical.matched() > 0
                    && record.outcome.is_settled()
            })
            .map(|record| record.attempt)
            .collect::<BTreeSet<_>>()
            .len() as u32
    }

    fn clean_control_passes(&self, observation: &AttemptObservation) -> u32 {
        let mut seen = BTreeSet::new();
        let mut count = 0_u32;
        for record in self.state.attempts().iter().rev() {
            if !record.matches_comparison(observation) {
                continue;
            }
            if !seen.insert(record.attempt) {
                continue;
            }
            let clean = record.outcome.is_settled()
                && record.canonical.expected > 0
                && record.canonical.matched() > 0
                && record.canonical.is_clean()
                && !record.sustained_drift
                && record.canonical.accuracy_pct()
                    >= self.config.sustained_control_min_accuracy_pct;
            if !clean {
                break;
            }
            count = count.saturating_add(1);
        }
        count
    }

    fn track_obstacle(&mut self, obstacle: TrackedObstacle) {
        if let Some(existing) = self
            .tracked
            .iter_mut()
            .find(|tracked| tracked.family == obstacle.family)
        {
            *existing = obstacle;
        } else {
            self.tracked.push(obstacle);
            while self.tracked.len() > self.config.max_tracked_obstacles {
                self.tracked.remove(0);
            }
        }
    }

    fn remove_tracked(&mut self, family: OfferFamily) {
        self.tracked.retain(|tracked| tracked.family != family);
    }

    fn is_retired(&self, family: OfferFamily) -> bool {
        self.retired.contains(&family)
    }

    fn retire(&mut self, family: OfferFamily) {
        self.retired.insert(family);
        while self.retired.len() > self.config.max_retired_families {
            let first = self.retired.iter().next().copied();
            if let Some(first) = first {
                self.retired.remove(&first);
            }
        }
    }

    fn note_failed_verification(&mut self, family: OfferFamily) {
        let count = self.failure_counts.entry(family).or_insert(0);
        *count = count.saturating_add(1);
        let retire = *count >= self.config.failed_verification_retire_after;
        Self::bound_map(&mut self.failure_counts, self.config.max_retired_families);
        if retire {
            self.retire(family);
        }
    }

    fn bound_map(map: &mut BTreeMap<OfferFamily, u32>, limit: usize) {
        while map.len() > limit {
            let first = map.keys().next().copied();
            if let Some(first) = first {
                map.remove(&first);
            }
        }
    }

    fn evidence_key_for(
        &self,
        recommendation: &Recommendation,
        family: OfferFamily,
    ) -> Option<OfferEvidenceKey> {
        let timing = recommendation.evidence.timing();
        let comparable_passes = match &recommendation.evidence {
            RecommendationEvidence::FinishIntervention {
                comparable_passes, ..
            }
            | RecommendationEvidence::Recovery {
                comparable_passes, ..
            }
            | RecommendationEvidence::RecurringObstacle {
                comparable_passes, ..
            }
            | RecommendationEvidence::BroadDifficulty {
                comparable_passes, ..
            }
            | RecommendationEvidence::Independence {
                comparable_passes, ..
            }
            | RecommendationEvidence::Tempo {
                comparable_passes, ..
            } => *comparable_passes,
        };
        let (affected_passes, observed_count) = match &recommendation.evidence {
            RecommendationEvidence::RecurringObstacle { target, .. } => {
                (target.affected_passes, target.observed_count)
            }
            _ => (0, 0),
        };
        let clean_control_passes = match &recommendation.evidence {
            RecommendationEvidence::Independence {
                clean_control_passes,
                ..
            } => *clean_control_passes,
            _ => 0,
        };
        Some(OfferEvidenceKey {
            family,
            comparable_passes,
            expected: timing.expected,
            perfect: timing.perfect,
            good: timing.good,
            early: timing.early,
            late: timing.late,
            missed: timing.missed,
            affected_passes,
            observed_count,
            clean_control_passes,
        })
    }
}

fn target_outcome(
    observation: &AttemptObservation,
    target: &RepeatedTimingTarget,
) -> Option<NoteTimingOutcome> {
    let mut on_time = false;
    for record in &observation.note_timing {
        if record.bar != target.bar
            || record.offset_micro_beats != target.offset_micro_beats
            || record.instrument != target.instrument
            || record.authored_order != target.authored_order
        {
            continue;
        }
        if record.outcome == NoteTimingOutcome::OnTime {
            on_time = true;
        } else {
            return Some(record.outcome);
        }
    }
    on_time.then_some(NoteTimingOutcome::OnTime)
}

fn bounded_tempo_step(
    current_bpm: f64,
    direction: TempoDirection,
    config: &RecommendationPolicyConfig,
) -> Option<f64> {
    if !current_bpm.is_finite()
        || !(config.tempo_min_bpm..=config.tempo_max_bpm).contains(&current_bpm)
    {
        return None;
    }
    let raw_delta = current_bpm * config.tempo_step_fraction;
    let lower = (current_bpm * 0.03).ceil().max(1.0);
    let upper = (current_bpm * 0.05).floor().max(lower);
    let delta = raw_delta.round().clamp(lower, upper);
    let target = match direction {
        TempoDirection::Faster => current_bpm + delta,
        TempoDirection::Slower => current_bpm - delta,
    };
    let target = Tempo::clamped(target).bpm();
    let target_for_bounds = target.clamp(config.tempo_min_bpm, config.tempo_max_bpm);
    if (target - target_for_bounds).abs() > 1e-9 {
        return None;
    }
    let actual_delta = (target - current_bpm).abs();
    let percent = actual_delta / current_bpm;
    let moved_right_way = match direction {
        TempoDirection::Faster => target > current_bpm,
        TempoDirection::Slower => target < current_bpm,
    };
    (moved_right_way && (0.03 - 1e-9..=0.05 + 1e-9).contains(&percent)).then_some(target)
}

fn scope_key(observation: &AttemptObservation) -> u64 {
    let conditions = observation.conditions;
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    let mut feed = |bytes: &[u8]| {
        for byte in bytes {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
    };
    feed(observation.exercise.as_bytes());
    feed(observation.content_hash.as_bytes());
    feed(&(observation.selected_track as u64).to_le_bytes());
    feed(&(observation.performed_bars.len() as u64).to_le_bytes());
    for bar in &observation.performed_bars {
        feed(&(*bar as u64).to_le_bytes());
    }
    feed(&conditions.bpm.to_bits().to_le_bytes());
    feed(&[conditions.metronome as u8]);
    feed(&conditions.click_subdivision.to_le_bytes());
    feed(&conditions.tempo_map_hash.to_le_bytes());
    feed(&conditions.practice_tolerance_ms.to_bits().to_le_bytes());
    feed(&conditions.context_cap_ms.to_bits().to_le_bytes());
    feed(&conditions.canonical.perfect_ms.to_bits().to_le_bytes());
    feed(&conditions.canonical.good_ms.to_bits().to_le_bytes());
    feed(&conditions.canonical.match_ms.to_bits().to_le_bytes());
    feed(conditions.scoring_version.as_bytes());
    feed(&conditions.input_revision.unwrap_or(u64::MAX).to_le_bytes());
    hash
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::learning::observation::{
        AttemptOutcome, BarObservation, MetronomeSupport, PracticeConditions,
    };

    fn conditions(bpm: f64) -> PracticeConditions {
        PracticeConditions::new(bpm, MetronomeSupport::Click, 60.0, 100.0)
    }

    fn canonical(
        expected: usize,
        perfect: usize,
        good: usize,
        late: usize,
        missed: usize,
    ) -> CanonicalAttemptResult {
        CanonicalAttemptResult {
            expected,
            perfect,
            good,
            early: 0,
            late,
            missed,
            extra: 0,
            wrong_instrument: 0,
        }
    }

    fn observation_with(
        attempt: u64,
        counts: CanonicalAttemptResult,
        errors: Vec<f64>,
        note_timing: Vec<super::super::observation::NoteTimingRecord>,
    ) -> AttemptObservation {
        let mut observation =
            AttemptObservation::new(attempt, "exercise", vec![0], conditions(100.0));
        observation.content_hash = "hash".into();
        observation.canonical = counts;
        observation.bars = vec![BarObservation {
            bar: 0,
            expected: counts.expected,
            perfect: counts.perfect,
            good: counts.good,
            early: counts.early,
            late: counts.late,
            missed: counts.missed,
            extra: counts.extra,
            wrong_instrument: counts.wrong_instrument,
            matched_errors_ms: errors,
        }];
        observation.note_timing = note_timing;
        observation
    }

    fn late_offbeat_pass(attempt: u64, late: bool) -> AttemptObservation {
        let mut timing = Vec::new();
        for slot in 0..8 {
            timing.push(super::super::observation::NoteTimingRecord {
                bar: 0,
                offset_micro_beats: slot * 500_000,
                instrument: Instrument::Snare,
                outcome: if late && slot == 1 {
                    NoteTimingOutcome::Late
                } else {
                    NoteTimingOutcome::OnTime
                },
                count: 1,
                authored_order: slot as usize,
            });
        }
        let mut errors = vec![0.0; 8];
        if late {
            errors[1] = 30.0;
        }
        observation_with(
            attempt,
            canonical(8, if late { 7 } else { 8 }, 0, if late { 1 } else { 0 }, 0),
            errors,
            timing,
        )
    }

    fn clean_pass(attempt: u64) -> AttemptObservation {
        observation_with(attempt, canonical(8, 8, 0, 0, 0), vec![0.0; 8], Vec::new())
    }

    fn policy_with(config: RecommendationPolicyConfig) -> RecommendationPolicy {
        RecommendationPolicy::new(config).expect("valid config")
    }

    #[test]
    fn sixty_four_note_fixtures_distinguish_one_outlier_from_uniform_good() {
        let outlier = observation_with(
            1,
            canonical(64, 63, 0, 1, 0),
            {
                let mut errors = vec![0.0; 63];
                errors.push(1024.0);
                errors
            },
            Vec::new(),
        );
        let uniform_good =
            observation_with(2, canonical(64, 0, 64, 0, 0), vec![16.0; 64], Vec::new());
        let outlier_timing = TimingDistribution::from_observation(&outlier);
        let good_timing = TimingDistribution::from_observation(&uniform_good);

        // Same mean signed error (+16 ms), completely different distribution.
        assert!((outlier_timing.mean_error_ms.unwrap() - 16.0).abs() < 1e-9);
        assert!((good_timing.mean_error_ms.unwrap() - 16.0).abs() < 1e-9);
        assert!(outlier_timing.outside_perfect_share < 0.02);
        assert!((good_timing.outside_perfect_share - 1.0).abs() < 1e-9);
        assert!(outlier_timing.late_error_share < 0.02);
        assert!((good_timing.late_error_share - 1.0).abs() < 1e-9);

        let mut outlier_policy = policy_with(RecommendationPolicyConfig::default());
        assert!(outlier_policy.observe(&outlier).is_none());
        let mut good_policy = policy_with(RecommendationPolicyConfig::default());
        let recommendation = good_policy.observe(&uniform_good).expect("slowdown offer");
        assert_eq!(
            recommendation.priority,
            RecommendationPriority::BroadDifficulty
        );
        assert_eq!(
            recommendation.action,
            RecommendationAction::ReduceDifficulty { bpm: 96.0 }
        );
        match recommendation.evidence {
            RecommendationEvidence::BroadDifficulty { reason, timing, .. } => {
                assert_eq!(reason, BroadDifficultyReason::BroadTimingDistribution);
                assert!((timing.outside_perfect_share - 1.0).abs() < 1e-9);
            }
            other => panic!("unexpected evidence: {other:?}"),
        }
    }

    #[test]
    fn insufficient_and_invalid_evidence_returns_none() {
        let mut policy = policy_with(RecommendationPolicyConfig::default());
        assert!(policy.observe(&clean_pass(1)).is_none());

        let mut aborted = late_offbeat_pass(2, true);
        aborted.outcome = AttemptOutcome::Aborted;
        assert!(policy.observe(&aborted).is_none());

        let mut invalid = late_offbeat_pass(3, true);
        invalid.outcome = AttemptOutcome::Invalid;
        assert!(policy.observe(&invalid).is_none());

        let mut empty = observation_with(4, canonical(0, 0, 0, 0, 0), Vec::new(), Vec::new());
        assert!(policy.observe(&empty).is_none());
        empty.outcome = AttemptOutcome::Completed;
        assert!(policy.observe(&empty).is_none());

        let no_matches = observation_with(5, canonical(8, 0, 0, 0, 8), Vec::new(), Vec::new());
        assert!(policy.observe(&no_matches).is_none());
    }

    #[test]
    fn free_unscored_practice_produces_no_recommendation() {
        let broad = observation_with(1, canonical(64, 0, 64, 0, 0), vec![16.0; 64], Vec::new());
        let mut policy = policy_with(RecommendationPolicyConfig::default());
        assert!(
            policy
                .observe_with_intent(&broad, RecommendationIntent::FreePractice)
                .is_none()
        );
        // It did not record evidence for a later ordinary pass either.
        assert!(policy.observe(&clean_pass(2)).is_none());
    }

    #[test]
    fn manual_tempo_click_or_exercise_change_cancels_pending_offer() {
        for change in [
            ManualPracticeChange::Tempo,
            ManualPracticeChange::Click,
            ManualPracticeChange::Exercise,
        ] {
            let mut policy = policy_with(RecommendationPolicyConfig::default());
            assert!(policy.observe(&late_offbeat_pass(1, true)).is_none());
            assert!(policy.observe(&late_offbeat_pass(2, true)).is_some());
            assert!(policy.pending_recommendation().is_some());
            policy.note_manual_change(change);
            assert!(policy.pending_recommendation().is_none());
            // Old evidence is gone: one fresh pass is insufficient again.
            assert!(policy.observe(&late_offbeat_pass(3, true)).is_none());
        }
    }

    #[test]
    fn recurring_offbeat_outranks_broad_difficulty_and_reuses_recurrence() {
        let mut policy = policy_with(RecommendationPolicyConfig::default());
        assert!(policy.observe(&late_offbeat_pass(1, true)).is_none());
        let recommendation = policy
            .observe(&late_offbeat_pass(2, true))
            .expect("rotation obstacle");
        assert_eq!(
            recommendation.priority,
            RecommendationPriority::RecurringObstacle
        );
        match recommendation.action {
            RecommendationAction::TargetedHelp { target } => {
                assert_eq!(target.bar, 0);
                assert_eq!(target.offset_micro_beats, 500_000);
                assert_eq!(target.direction, NoteTimingOutcome::Late);
                assert_eq!(target.affected_passes, 2);
                assert_eq!(target.comparable_passes, 2);
            }
            other => panic!("unexpected action: {other:?}"),
        }
        // One clean pass on its own is silent.
        let mut clean = policy_with(RecommendationPolicyConfig::default());
        assert!(clean.observe(&clean_pass(1)).is_none());
    }

    #[test]
    fn ignore_once_suppresses_same_evidence_and_repeated_ignores_retire() {
        let mut policy = policy_with(RecommendationPolicyConfig::default());
        assert!(policy.observe(&late_offbeat_pass(1, true)).is_none());
        assert!(policy.observe(&late_offbeat_pass(2, true)).is_some());
        policy.ignore();
        // Duplicate delivery of the same attempt/evidence is suppressed.
        assert!(policy.observe(&late_offbeat_pass(2, true)).is_none());
        // New evidence (a third affected pass) may offer once more.
        let fresh = policy
            .observe(&late_offbeat_pass(3, true))
            .expect("fresh offer");
        assert_eq!(fresh.priority, RecommendationPriority::RecurringObstacle);
        policy.ignore();
        // Repeated ignores retired the family; further evidence stays silent.
        assert!(policy.observe(&late_offbeat_pass(4, true)).is_none());
        assert!(policy.observe(&late_offbeat_pass(5, true)).is_none());
    }

    #[test]
    fn finishing_an_accepted_intervention_precedes_recurring_and_broad_offers() {
        let mut policy = policy_with(RecommendationPolicyConfig::default());
        assert!(policy.observe(&late_offbeat_pass(1, true)).is_none());
        assert!(policy.observe(&late_offbeat_pass(2, true)).is_some());
        assert!(policy.accept().is_some());
        let finished = policy
            .observe(&late_offbeat_pass(3, true))
            .expect("finish accepted run");
        assert_eq!(
            finished.priority,
            RecommendationPriority::FinishIntervention
        );
        match finished.action {
            RecommendationAction::VerifyWithoutHelp {
                target: Some(target),
                ..
            } => {
                assert_eq!(target.offset_micro_beats, 500_000);
            }
            other => panic!("unexpected action: {other:?}"),
        }
        // The following unassisted pass verifies recovery.
        let recovery = policy
            .observe(&late_offbeat_pass(4, false))
            .expect("recovery fact");
        assert_eq!(recovery.priority, RecommendationPriority::RecogniseRecovery);
        match recovery.action {
            RecommendationAction::ReportRecovery { target } => {
                assert_eq!(target.bar, 0);
                assert_eq!(target.offset_micro_beats, 500_000);
            }
            other => panic!("unexpected action: {other:?}"),
        }
    }

    #[test]
    fn recovery_is_recognised_and_retires_recurring_obstacle_before_broad_difficulty() {
        let mut policy = policy_with(RecommendationPolicyConfig::default());
        assert!(policy.observe(&late_offbeat_pass(1, true)).is_none());
        assert!(policy.observe(&late_offbeat_pass(2, true)).is_some());
        // Target is now on time, while another broad problem coexists.
        let mut recovered_but_broad = late_offbeat_pass(3, false);
        recovered_but_broad.canonical = canonical(8, 1, 0, 0, 7);
        recovered_but_broad.bars[0].perfect = 1;
        recovered_but_broad.bars[0].missed = 7;
        recovered_but_broad.bars[0].matched_errors_ms = vec![0.0];
        for record in &mut recovered_but_broad.note_timing {
            record.outcome = if record.offset_micro_beats == 500_000 {
                NoteTimingOutcome::OnTime
            } else {
                NoteTimingOutcome::Missed
            };
        }
        let recovery = policy
            .observe(&recovered_but_broad)
            .expect("recovery outranks broad");
        assert_eq!(recovery.priority, RecommendationPriority::RecogniseRecovery);
        // Retired obstacle does not return on later late evidence.
        assert!(policy.observe(&late_offbeat_pass(4, true)).is_none());
    }

    #[test]
    fn broad_low_accuracy_offers_bounded_slowdown_and_boundaries_round_clamp() {
        let mut policy = policy_with(RecommendationPolicyConfig::default());
        let difficult = observation_with(1, canonical(64, 10, 0, 0, 54), vec![0.0; 10], Vec::new());
        let recommendation = policy.observe(&difficult).expect("slowdown");
        assert_eq!(
            recommendation.priority,
            RecommendationPriority::BroadDifficulty
        );
        assert_eq!(
            recommendation.action,
            RecommendationAction::ReduceDifficulty { bpm: 96.0 }
        );

        let config = RecommendationPolicyConfig::default();
        assert_eq!(
            bounded_tempo_step(100.0, TempoDirection::Faster, &config),
            Some(104.0)
        );
        assert_eq!(
            bounded_tempo_step(100.0, TempoDirection::Slower, &config),
            Some(96.0)
        );
        let three = RecommendationPolicyConfig {
            tempo_step_fraction: 0.03,
            ..config
        };
        let five = RecommendationPolicyConfig {
            tempo_step_fraction: 0.05,
            ..config
        };
        assert_eq!(
            bounded_tempo_step(100.0, TempoDirection::Faster, &three),
            Some(103.0)
        );
        assert_eq!(
            bounded_tempo_step(100.0, TempoDirection::Slower, &five),
            Some(95.0)
        );
        let rounded = bounded_tempo_step(61.0, TempoDirection::Slower, &config).expect("rounded");
        let percent = (61.0 - rounded) / 61.0;
        assert!((0.03 - 1e-9..=0.05 + 1e-9).contains(&percent));
        assert_eq!(
            bounded_tempo_step(250.0, TempoDirection::Faster, &config),
            None
        );
        assert_eq!(
            bounded_tempo_step(30.0, TempoDirection::Slower, &config),
            None
        );
        assert_eq!(
            bounded_tempo_step(249.0, TempoDirection::Faster, &config),
            None
        );
        assert_eq!(
            bounded_tempo_step(31.0, TempoDirection::Slower, &config),
            Some(30.0)
        );
        assert_eq!(
            bounded_tempo_step(34.0, TempoDirection::Slower, &config),
            None
        );
        let narrow = RecommendationPolicyConfig {
            tempo_min_bpm: 40.0,
            ..config
        };
        assert_eq!(
            bounded_tempo_step(41.0, TempoDirection::Slower, &narrow),
            None
        );
        assert_eq!(
            bounded_tempo_step(42.0, TempoDirection::Slower, &narrow),
            Some(40.0)
        );
    }

    #[test]
    fn sustained_control_offers_faster_tempo_and_independence_ranks_ahead_when_enabled() {
        let mut policy = policy_with(RecommendationPolicyConfig::default());
        assert!(policy.observe(&clean_pass(1)).is_none());
        assert!(policy.observe(&clean_pass(2)).is_none());
        let tempo = policy.observe(&clean_pass(3)).expect("faster offer");
        assert_eq!(tempo.priority, RecommendationPriority::Tempo);
        match tempo.action {
            RecommendationAction::AdjustTempo { direction, bpm } => {
                assert_eq!(direction, TempoDirection::Faster);
                assert_eq!(bpm, 104.0);
            }
            other => panic!("unexpected action: {other:?}"),
        }
        let mut independence = policy_with(RecommendationPolicyConfig {
            independence_enabled: true,
            ..RecommendationPolicyConfig::default()
        });
        assert!(independence.observe(&clean_pass(1)).is_none());
        assert!(independence.observe(&clean_pass(2)).is_none());
        let offer = independence
            .observe(&clean_pass(3))
            .expect("independence offer");
        assert_eq!(offer.priority, RecommendationPriority::Independence);
        assert_eq!(offer.action, RecommendationAction::BuildIndependence);
    }

    #[test]
    fn duplicate_observation_is_idempotent_after_accept_and_verification() {
        let mut policy = policy_with(RecommendationPolicyConfig::default());
        assert!(policy.observe(&late_offbeat_pass(1, true)).is_none());
        assert!(policy.observe(&late_offbeat_pass(2, true)).is_some());
        assert!(policy.accept().is_some());
        // Re-delivering the accepted boundary must not advance the stage.
        assert!(policy.observe(&late_offbeat_pass(2, true)).is_none());
        let finished = policy
            .observe(&late_offbeat_pass(3, true))
            .expect("finish accepted run");
        assert_eq!(
            finished.priority,
            RecommendationPriority::FinishIntervention
        );
        // Re-delivering the accepted run again must not count as a failed
        // unassisted verification or retire the intervention.
        assert!(policy.observe(&late_offbeat_pass(3, true)).is_none());
        let recovery = policy
            .observe(&late_offbeat_pass(4, false))
            .expect("recovery fact");
        assert_eq!(recovery.priority, RecommendationPriority::RecogniseRecovery);
    }

    #[test]
    fn clean_control_streak_breaks_on_a_dirty_or_unsuccessful_pass() {
        let mut policy = policy_with(RecommendationPolicyConfig::default());
        // Clean, clean, then a failed pass, then clean again: only two
        // consecutive clean control passes exist, not three.
        let mut failed = clean_pass(3);
        failed.canonical.extra = 1;
        assert!(policy.observe(&clean_pass(1)).is_none());
        assert!(policy.observe(&clean_pass(2)).is_none());
        assert!(policy.observe(&failed).is_none());
        assert!(policy.observe(&clean_pass(4)).is_none());
        assert!(policy.observe(&clean_pass(5)).is_none());
        // Continued clean passes now form a streak and offer faster tempo.
        let offer = policy
            .observe(&clean_pass(6))
            .expect("tempo offer after streak");
        assert_eq!(offer.priority, RecommendationPriority::Tempo);
        // A dirty current pass cannot borrow older clean passes.
        let mut dirty_policy = policy_with(RecommendationPolicyConfig::default());
        assert!(dirty_policy.observe(&clean_pass(1)).is_none());
        assert!(dirty_policy.observe(&clean_pass(2)).is_none());
        let mut dirty = clean_pass(3);
        dirty.canonical.extra = 1;
        assert!(dirty_policy.observe(&dirty).is_none());
    }

    #[test]
    fn ranking_priorities_are_declared_in_order() {
        let expected = [
            RecommendationPriority::FinishIntervention,
            RecommendationPriority::RecogniseRecovery,
            RecommendationPriority::RecurringObstacle,
            RecommendationPriority::BroadDifficulty,
            RecommendationPriority::Independence,
            RecommendationPriority::Tempo,
        ];
        for (index, priority) in expected.iter().enumerate() {
            assert_eq!(priority.rank() as usize, index);
        }
    }

    #[test]
    fn config_validation_rejects_invalid_boundaries() {
        let defaults = RecommendationPolicyConfig::default();
        assert!(defaults.validated().is_ok());
        assert_eq!(
            RecommendationPolicyConfig {
                tempo_step_fraction: 0.029,
                ..defaults
            }
            .validated(),
            Err(RecommendationConfigError::InvalidTempoStepFraction)
        );
        assert_eq!(
            RecommendationPolicyConfig {
                tempo_step_fraction: 0.051,
                ..defaults
            }
            .validated(),
            Err(RecommendationConfigError::InvalidTempoStepFraction)
        );
        assert_eq!(
            RecommendationPolicyConfig {
                sustained_control_min_passes: 0,
                ..defaults
            }
            .validated(),
            Err(RecommendationConfigError::NonPositiveThreshold)
        );
        assert_eq!(
            RecommendationPolicyConfig {
                tempo_min_bpm: 20.0,
                ..defaults
            }
            .validated(),
            Err(RecommendationConfigError::InvalidTempoBounds)
        );
    }
}
