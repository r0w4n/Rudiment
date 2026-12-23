use crate::AdaptivePhase;
use crate::coach_session::phase_for_decision;
use crate::coach_status::AdaptiveStatus;
use rudiment_core::learning::{
    AdaptiveLearningPolicy, AttemptObservation, CanonicalAttemptResult, EvidenceSample,
    ExplanationCode, LearningDecision, LearningPolicy, LearningPolicyConfig, LearningSession,
    LearningState, MetronomeSupport, PracticeConditions, PracticeScope, PrecisionAuthority,
    PrecisionPolicyConfig, TempoRequest,
};

/// URL-gated Coach explanation preview (`?coach-preview=<Code>`).
///
/// Diagnostic only, in the spirit of the existing `?playhead-debug=1`
/// channel: the requested code is fed through the real learning policy and
/// the resulting decision is rendered by the ordinary status/splash views. It
/// never mutates practice state or saved settings, and is dormant without the
/// parameter.
///
/// `?coach-preview=Fallback` renders the typed guidance the session produces
/// when a policy decision is rejected, so that recovery path is previewable
/// too instead of being reachable only through an unexpected decision.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum CoachPreviewRequest {
    Code(ExplanationCode),
    Fallback,
}

pub(super) fn coach_preview_request() -> Option<CoachPreviewRequest> {
    let search = web_sys::window()?.location().search().ok()?;
    let query = search.strip_prefix('?').unwrap_or(&search);
    query.split('&').find_map(|pair| {
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        if key != "coach-preview" {
            return None;
        }
        if value.eq_ignore_ascii_case("fallback") {
            return Some(CoachPreviewRequest::Fallback);
        }
        ExplanationCode::from_name(value).map(CoachPreviewRequest::Code)
    })
}

/// The previewable names, in catalogue order: every explanation code followed
/// by the rejected-decision fallback.
pub(super) fn coach_preview_names() -> Vec<&'static str> {
    ExplanationCode::ALL
        .iter()
        .map(|code| code.as_str())
        .chain(std::iter::once("Fallback"))
        .collect()
}

fn preview_conditions(
    bpm: f64,
    metronome: MetronomeSupport,
    tolerance_ms: f64,
) -> PracticeConditions {
    PracticeConditions::new(bpm, metronome, tolerance_ms, 100.0)
}

fn preview_observation(
    attempt: u64,
    conditions: PracticeConditions,
    perfect: usize,
    expected: usize,
) -> AttemptObservation {
    let mut observation = AttemptObservation::new(attempt, "coach-preview", vec![0], conditions);
    observation.canonical = CanonicalAttemptResult {
        expected,
        perfect,
        ..CanonicalAttemptResult::default()
    };
    observation
}

/// A state whose evidence window is exactly the supplied samples, so each
/// preview scenario is deterministic and independent of scoring replay.
fn preview_state(conditions: PracticeConditions, samples: &[(f64, bool, usize)]) -> LearningState {
    let mut state = LearningState::new(8);
    for (index, (accuracy_pct, clean, bar_failures)) in samples.iter().enumerate() {
        state.evidence_mut().push(EvidenceSample {
            attempt: index as u64 + 1,
            accuracy_pct: *accuracy_pct,
            clean: *clean,
            bar_failures: *bar_failures,
            conditions,
        });
    }
    state
}

/// Run one deterministic scenario through the real adaptive policy. The
/// match is exhaustive: a new [`ExplanationCode`] variant fails compilation
/// until it has a scenario here.
pub(super) fn coach_preview_decision(code: ExplanationCode) -> Option<LearningDecision> {
    // Scenarios other than Familiarising start after familiarisation so they
    // reach the assessed branches; their evidence is supplied directly.
    let config = LearningPolicyConfig {
        familiarisation_attempts: 0,
        ..LearningPolicyConfig::default()
    }
    .validated()
    .ok()?;
    let off = preview_conditions(60.0, MetronomeSupport::Off, 60.0);
    let click = preview_conditions(60.0, MetronomeSupport::Click, 60.0);
    let observation = preview_observation(1, off, 4, 4);
    let decide = |state: &LearningState, observation: &AttemptObservation, config| {
        AdaptiveLearningPolicy.decide(state, observation, config, PrecisionAuthority::PolicyOwned)
    };
    let decision = match code {
        ExplanationCode::Familiarising => {
            let config = LearningPolicyConfig {
                familiarisation_attempts: 3,
                ..config
            };
            decide(
                &LearningState::new(config.evidence_capacity),
                &observation,
                &config,
            )
        }
        ExplanationCode::InputMissing => decide(
            &LearningState::new(config.evidence_capacity),
            &preview_observation(1, off, 0, 4),
            &config,
        ),
        ExplanationCode::ConditionBoundaryHold => {
            let mut state = LearningState::new(config.evidence_capacity);
            let changed = preview_observation(
                2,
                preview_conditions(65.0, MetronomeSupport::Off, 60.0),
                4,
                4,
            );
            state.record(&observation, 0);
            state.record(&changed, 0);
            decide(&state, &changed, &config)
        }
        ExplanationCode::EvidenceInsufficient => {
            let config = LearningPolicyConfig {
                familiarisation_attempts: 0,
                ..config
            };
            decide(
                &LearningState::new(config.evidence_capacity),
                &observation,
                &config,
            )
        }
        ExplanationCode::SupportRemoved => {
            let state = preview_state(click, &[(100.0, true, 0); 3]);
            decide(&state, &preview_observation(4, click, 4, 4), &config)
        }
        ExplanationCode::TempoAdvanced => {
            let state = preview_state(off, &[(100.0, true, 0); 3]);
            decide(&state, &observation, &config)
        }
        ExplanationCode::MasteryUnderConditions | ExplanationCode::Complete => {
            let top = preview_conditions(200.0, MetronomeSupport::Off, 60.0);
            let mut state = preview_state(top, &[(100.0, true, 0); 3]);
            if code == ExplanationCode::Complete {
                state.record_mastery(top, 100.0, 4);
            }
            decide(&state, &preview_observation(4, top, 4, 4), &config)
        }
        ExplanationCode::SustainedSuccess | ExplanationCode::PrecisionAdjusted => {
            // Two sustained successes are not yet enough for acceptance, so
            // the decision reaches the precision branch. With adaptation off
            // it holds (SustainedSuccess); with it on it tightens the window.
            let config = LearningPolicyConfig {
                sustained_attempts: 2,
                precision: PrecisionPolicyConfig {
                    adapt_on_success: code == ExplanationCode::PrecisionAdjusted,
                    ..config.precision
                },
                ..config
            };
            let state = preview_state(off, &[(100.0, true, 0); 2]);
            decide(&state, &observation, &config)
        }
        ExplanationCode::SupportAdded => {
            let state = preview_state(off, &[(50.0, true, 1); 3]);
            decide(&state, &observation, &config)
        }
        ExplanationCode::TempoReduced | ExplanationCode::PolicyHold => {
            let bpm = if code == ExplanationCode::PolicyHold {
                config.tempo.min_bpm
            } else {
                60.0
            };
            let conditions = preview_conditions(bpm, MetronomeSupport::Click, 60.0);
            let config = LearningPolicyConfig {
                precision: PrecisionPolicyConfig {
                    adapt_on_difficulty: false,
                    ..config.precision
                },
                ..config
            };
            let state = preview_state(conditions, &[(50.0, true, 1); 3]);
            decide(&state, &preview_observation(4, conditions, 4, 4), &config)
        }
    };
    (decision.explanation.code == code).then_some(decision)
}

/// Preview status built from the real decision, using the same presentation
/// mapping as a live Coach session.
pub(super) fn coach_preview_status(code: ExplanationCode) -> Option<AdaptiveStatus> {
    let decision = coach_preview_decision(code)?;
    // Never substitute a different decision: PrecisionAdjusted and
    // SustainedSuccess share reason text, so a silent code drift would be
    // invisible to the rendered-text browser assertions.
    if decision.explanation.code != code {
        return None;
    }
    let bpm = match decision.tempo {
        TempoRequest::Set(bpm) => bpm,
        TempoRequest::Hold => 60.0,
    };
    let phase = phase_for_decision(
        decision.intent,
        decision.scope,
        AdaptivePhase::Assessment,
        60.0,
        bpm,
    );
    let bars = match decision.scope {
        PracticeScope::Section(range) => range.bars().collect(),
        PracticeScope::FullSelection => Vec::new(),
    };
    Some(AdaptiveStatus {
        phase,
        bpm,
        bars,
        explanation: decision.explanation.summary.clone(),
        guidance: Some(decision.guidance.clone()),
        attempt_accuracy: None,
        attempt_bpm: 60.0,
        improvement_points: None,
        baseline_accuracy: None,
    })
}

/// Preview of the typed guidance the Coach session shows when a policy
/// decision cannot be validated. It is built by the same
/// [`LearningSession::fallback_guidance`] the runtime uses, from a settled
/// attempt with required notes but no input, so the rendered action, scope and
/// tempo are the real fallback's rather than hand-written prose.
pub(super) fn coach_preview_fallback_status() -> AdaptiveStatus {
    let config = LearningPolicyConfig::default();
    let conditions = preview_conditions(60.0, MetronomeSupport::Click, 60.0);
    let observation = preview_observation(1, conditions, 0, 4);
    let session = LearningSession::new(AdaptiveLearningPolicy, config)
        .expect("the default learning configuration is valid");
    AdaptiveStatus {
        phase: AdaptivePhase::Assessment,
        bpm: conditions.bpm,
        bars: Vec::new(),
        explanation: "Holding the current practice conditions at this boundary.".into(),
        guidance: Some(session.fallback_guidance(&observation)),
        attempt_accuracy: None,
        attempt_bpm: conditions.bpm,
        improvement_points: None,
        baseline_accuracy: None,
    }
}
