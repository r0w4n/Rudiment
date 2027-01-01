//! App-facing Coach recommendation state and result offer copy (#850).
//!
//! The Rust policy owns all decisions, ranking, suppression and retirement.
//! This module only adapts settled attempt data into policy observations and
//! converts typed recommendations into short, factual result copy.

use std::cell::RefCell;
use std::rc::Rc;

use rudiment_core::SessionSummary;
use rudiment_core::learning::{
    AttemptOutcome, BroadDifficultyReason, ManualPracticeChange, MetronomeSupport, Recommendation,
    RecommendationAction, RecommendationConfigError, RecommendationEvidence, RecommendationIntent,
    RecommendationPolicy, RecommendationPolicyConfig, TempoDirection, instrument_label,
    placement_word, times_word,
};

use crate::coach_observation::diagnosis_observation_with_order;

pub(super) struct CoachSession {
    policy: RecommendationPolicy,
    next_attempt: u64,
}

impl CoachSession {
    pub(super) fn new() -> Result<Self, RecommendationConfigError> {
        Ok(Self {
            policy: RecommendationPolicy::new(RecommendationPolicyConfig::default())?,
            next_attempt: 0,
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn observe(
        &mut self,
        exercise_id: &str,
        content_hash: &str,
        performed_bars: &[usize],
        bar_beats: f64,
        summary: &SessionSummary,
        bpm: f64,
        metronome: MetronomeSupport,
        tolerance_ms: f64,
        context_cap_ms: f64,
    ) -> Option<Recommendation> {
        self.next_attempt = self.next_attempt.saturating_add(1);
        let conditions = rudiment_core::learning::PracticeConditions::new(
            bpm,
            metronome,
            tolerance_ms,
            context_cap_ms,
        );
        let mut observation = diagnosis_observation_with_order(
            self.next_attempt,
            exercise_id,
            performed_bars,
            conditions,
            bar_beats,
            summary,
            None,
        );
        observation.content_hash = content_hash.to_string();
        observation.outcome = AttemptOutcome::Completed;
        self.policy
            .observe_with_intent(&observation, RecommendationIntent::ScoredPractice)
    }

    // Acceptance is executed by the app using the typed RecommendationAction.
    pub(super) fn accept(&mut self) -> Option<Recommendation> {
        self.policy.accept()
    }

    pub(super) fn ignore(&mut self) {
        self.policy.ignore();
    }

    pub(super) fn note_manual_change(&mut self, change: ManualPracticeChange) {
        self.policy.note_manual_change(change);
    }
}

pub(super) type SharedCoachSession = Rc<RefCell<CoachSession>>;

pub(super) fn shared_coach_session() -> SharedCoachSession {
    Rc::new(RefCell::new(CoachSession::new().unwrap_or_else(|_| {
        CoachSession {
            policy: RecommendationPolicy::new(RecommendationPolicyConfig::default())
                .expect("default Coach policy configuration is valid"),
            next_attempt: 0,
        }
    })))
}

/// Short factual result copy for one typed recommendation.
pub(super) struct OfferCopy {
    pub(super) title: String,
    pub(super) detail: String,
    pub(super) action_label: Option<&'static str>,
    pub(super) recovery: bool,
}

pub(super) fn offer_copy(recommendation: &Recommendation) -> OfferCopy {
    match &recommendation.evidence {
        RecommendationEvidence::Tempo {
            direction,
            current_bpm,
            next_bpm,
            comparable_passes,
            ..
        } => {
            let (title, detail) = match direction {
                TempoDirection::Faster => (
                    format!("Try {next_bpm:.0} BPM next"),
                    format!(
                        "You stayed accurate across {comparable_passes} comparable passes at {current_bpm:.0} BPM."
                    ),
                ),
                TempoDirection::Slower => (
                    format!("Try {next_bpm:.0} BPM next"),
                    format!(
                        "Timing was difficult across {comparable_passes} comparable passes at {current_bpm:.0} BPM."
                    ),
                ),
            };
            OfferCopy {
                title,
                detail,
                action_label: Some("Use this tempo"),
                recovery: false,
            }
        }
        RecommendationEvidence::BroadDifficulty {
            reason,
            accuracy_pct,
            comparable_passes,
            ..
        } => {
            let detail = match reason {
                BroadDifficultyReason::LowAccuracy => format!(
                    "Accuracy was {accuracy_pct:.0}% across {comparable_passes} comparable passes at this tempo."
                ),
                BroadDifficultyReason::BroadTimingDistribution => format!(
                    "Timing was spread across the passage across {comparable_passes} comparable passes at this tempo."
                ),
            };
            let bpm = recommendation.action.bpm().unwrap_or(60.0);
            OfferCopy {
                title: format!("Try {bpm:.0} BPM next"),
                detail,
                action_label: Some("Use this tempo"),
                recovery: false,
            }
        }
        RecommendationEvidence::RecurringObstacle {
            target,
            comparable_passes,
            ..
        } => OfferCopy {
            title: format!(
                "Practise bar {} beat {} with help",
                target.bar + 1,
                target.beat_label()
            ),
            detail: format!(
                "{} {} on {} {} across {comparable_passes} comparable passes.",
                match target.direction {
                    rudiment_core::learning::NoteTimingOutcome::Early => "Early",
                    rudiment_core::learning::NoteTimingOutcome::Late => "Late",
                    rudiment_core::learning::NoteTimingOutcome::Missed => "Missed",
                    rudiment_core::learning::NoteTimingOutcome::OnTime => "On time",
                },
                times_word(target.observed_count),
                instrument_label(target.instrument),
                placement_word(MetronomeSupport::Off),
            ),
            action_label: Some("Start targeted help"),
            recovery: false,
        },
        RecommendationEvidence::Recovery {
            target,
            comparable_passes,
            ..
        } => OfferCopy {
            title: format!(
                "Recovered bar {} beat {}",
                target.bar + 1,
                target.beat_label()
            ),
            detail: format!(
                "On time on the next unassisted attempt across {comparable_passes} comparable passes."
            ),
            action_label: None,
            recovery: true,
        },
        RecommendationEvidence::FinishIntervention {
            accepted,
            comparable_passes,
            ..
        } => {
            let title = match accepted.as_ref() {
                RecommendationAction::TargetedHelp { .. } => "Play once without help",
                RecommendationAction::AdjustTempo { .. }
                | RecommendationAction::ReduceDifficulty { .. } => "Play once at the new tempo",
                _ => "Finish the practice step",
            };
            OfferCopy {
                title: title.to_string(),
                detail: format!(
                    "Verify the accepted step with one unassisted attempt ({comparable_passes} comparable passes)."
                ),
                action_label: Some("Start unassisted run"),
                recovery: false,
            }
        }
        RecommendationEvidence::Independence {
            clean_control_passes,
            ..
        } => OfferCopy {
            title: "Play without support".to_string(),
            detail: format!(
                "Clean control across {clean_control_passes} consecutive comparable passes."
            ),
            action_label: Some("Start run"),
            recovery: false,
        },
    }
}
