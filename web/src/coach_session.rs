use crate::coach_observation::diagnosis_observation_with_order;
use crate::coach_status::splash_bpm;
use crate::coach_trend::CompletedTimingTrend;
use crate::{AdaptiveAction, AdaptiveAttempt, AdaptiveDecision, AdaptivePhase, AdaptiveSettings};
use rudiment_core::learning::{
    AttemptObservation, AttemptQuality, BarRange, ClickAudibility, CoachSpeedCheck,
    CoachSpeedControls, DecisionGuidance, LearningPolicyConfig, LearningSession, MetronomeRequest,
    MetronomeSupport, PracticeConditions, PracticeIntent, PracticeScope, PrecisionCommand,
    PrecisionMechanism, PrecisionRequest, SteadyCoachPolicy, TempoRequest,
};
use rudiment_core::{ExpectedHit, SessionSummary};
use std::collections::BTreeMap;

/// Count-in bars for an automatic adaptive attempt transition.
///
/// Every full-sheet assessment attempt begins with the configured count-in at
/// the upcoming attempt's tempo — the initial attempt, same-tempo repeats,
/// tempo changes and the return from single-bar practice (issue 131). A tempo
/// change decided during single-bar practice also starts the next remedial
/// bar with the configured count-in at the new tempo so the player can
/// establish it before the next notes arrive (issue 194); when such a change
/// coincides with entry into remediation or another transition that already
/// requires a count-in, that one count-in serves both (issue 193). Entering
/// remediation after a completed full-piece attempt at an unchanged BPM —
/// the reduction was clamped to the supported floor or the floor switch
/// replaced it, so the decision reports a plain repeat — still counts in once
/// before the first remedial bar (issue 230). Only
/// unchanged-tempo repetitions within remediation continue seamlessly without
/// a count-in so focused repetitions remain continuous.
///
/// `previous_phase` is the controller phase the completed attempt was
/// performed in, captured before the controller observed it: it distinguishes
/// a genuine entry into remediation from any full-piece phase from repeats
/// inside remediation.
pub(super) fn adaptive_count_in_bars(
    decision: &AdaptiveDecision,
    previous_phase: AdaptivePhase,
    configured_bars: u8,
) -> u8 {
    match decision.phase {
        AdaptivePhase::Assessment
        | AdaptivePhase::Reassessment
        | AdaptivePhase::Consolidation
        | AdaptivePhase::Acceleration
        | AdaptivePhase::Deceleration
        | AdaptivePhase::Diagnostic => configured_bars,
        AdaptivePhase::BarPractice => match decision.action {
            // Only these actions imply an actual tempo change: both the
            // clamped reductions and unchanged repeats use `Repeat`, and
            // passing a bar never raises the tempo.
            AdaptiveAction::IncreaseTempo | AdaptiveAction::ReduceTempo => configured_bars,
            // A genuine entry into remediation after a full-piece attempt
            // keeps the tempo but still prepares the player for the first
            // remedial bar with the one count-in (issues 193 and 230).
            AdaptiveAction::Repeat if previous_phase != AdaptivePhase::BarPractice => {
                configured_bars
            }
            // A one-bar section entered from a full-piece attempt is a scope
            // change, not a continuation of guided practice: it maps to
            // `AdvanceBar`, but it still prepares the first remedial bar with
            // the one count-in. Inside bar practice the same action is a
            // seamless handoff to the next bar.
            AdaptiveAction::AdvanceBar if previous_phase != AdaptivePhase::BarPractice => {
                configured_bars
            }
            AdaptiveAction::Start
            | AdaptiveAction::Repeat
            | AdaptiveAction::Finish
            | AdaptiveAction::AdvanceBar
            | AdaptiveAction::BeginConsolidation
            | AdaptiveAction::BeginReassessment
            | AdaptiveAction::BeginDiagnostic => 0,
        },
        AdaptivePhase::Inactive | AdaptivePhase::Finished => 0,
    }
}

/// Whether the running seamless placeholder already is the attempt a learning
/// decision asks for.
///
/// A run's bars, tempo and metronome click are fixed when it launches, so any
/// difference between the decision and the running attempt invalidates it.
/// A metronome-only decision is included deliberately: keeping the placeholder
/// would silently drop the support change the learner was supposed to hear.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct PlaceholderChanges {
    pub(super) metronome: bool,
    pub(super) precision: bool,
}

pub(super) fn placeholder_matches_decision(
    count_bars: u8,
    filler_active: bool,
    changes: PlaceholderChanges,
    decided_bpm: f64,
    running_bpm: f64,
    decided_bars: &[usize],
    running_bars: &[usize],
) -> bool {
    count_bars == 0
        && !filler_active
        && !changes.metronome
        && !changes.precision
        && (decided_bpm - running_bpm).abs() < 0.000_001
        && decided_bars == running_bars
}

/// The execution-relevant result of one learning decision. The adaptive
/// advance applies the scope and tempo through the existing practice
/// execution and the launch path applies the requested click conditions
/// without changing the player's saved click preferences.
pub(super) struct AdaptiveStep {
    pub(super) decision: AdaptiveDecision,
    pub(super) metronome: MetronomeRequest,
    pub(super) precision: PrecisionCommand,
}

/// Adaptive-mode integration of the composable learning policy.
///
/// This is the runtime boundary the architecture reserves for the
/// application: it assembles an [`AttemptObservation`] from authoritative
/// scoring evidence and the actual attempt conditions, feeds
/// [`LearningSession<SteadyCoachPolicy>`], and translates the returned
/// [`LearningDecision`] into the existing execution settings at the attempt
/// boundary. It never matches hits, scores, schedules audio or owns the
/// transport clock. The learning policy owns the practice-only tolerance:
/// `PrecisionMechanism` only applies its safety bounds, context cap and
/// tempo-change hold, and the legacy tracker is no longer consulted here.
pub(super) struct AdaptiveSession {
    pub(super) learning: LearningSession<SteadyCoachPolicy>,
    pub(super) precision: PrecisionMechanism,
    previous_attempt_bpm: Option<f64>,
    /// The user's active selection, in score order.
    selection: Vec<usize>,
    bar_beats: f64,
    exercise: String,
    content_hash: String,
    selected_track: usize,
    source_note_order: Option<BTreeMap<String, usize>>,
    patterns: Vec<rudiment_core::learning::BarPattern>,
    click_audibility: ClickAudibility,
    retry_with_eighth_click: bool,
    attempt: u64,
    phase: AdaptivePhase,
    current_bpm: f64,
    target_bpm: f64,
    scope: Vec<usize>,
    metronome: MetronomeSupport,
    last_attempt_accuracy: Option<f64>,
    last_attempt_bpm: f64,
    recent_full_accuracy: Option<(f64, f64)>,
    last_improvement: Option<f64>,
}

impl AdaptiveSession {
    #[cfg(test)]
    pub(super) fn new(
        settings: AdaptiveSettings,
        target_bpm: f64,
        original_bars: Vec<usize>,
        total_bars: usize,
        expected_per_bar: Vec<usize>,
        bar_beats: f64,
    ) -> Self {
        Self::new_with_speed_check(
            settings,
            target_bpm,
            original_bars,
            total_bars,
            expected_per_bar,
            bar_beats,
            None,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn new_with_speed_check(
        settings: AdaptiveSettings,
        target_bpm: f64,
        original_bars: Vec<usize>,
        total_bars: usize,
        _expected_per_bar: Vec<usize>,
        bar_beats: f64,
        speed_check: Option<CoachSpeedCheck>,
    ) -> Self {
        let settings = settings.normalized();
        let target_bpm = target_bpm.max(1.0);
        let total_bars = total_bars.max(1);
        let mut selection = original_bars
            .into_iter()
            .filter(|bar| *bar < total_bars)
            .collect::<Vec<_>>();
        selection.sort_unstable();
        selection.dedup();
        if selection.is_empty() {
            selection = (0..total_bars).collect();
        }
        let config = LearningPolicyConfig {
            familiarisation_attempts: 0,
            ..LearningPolicyConfig::default()
        };
        let policy = SteadyCoachPolicy {
            speed: CoachSpeedControls {
                min_bpm: settings.min_bpm,
                max_bpm: settings.max_bpm,
                increase_bpm: settings.tempo_increase_bpm,
                slowdown_bpm: settings.slowdown_bpm,
                failures_before_slowing: settings.failures_before_slowdown,
            },
            speed_check,
        };
        let mut learning =
            LearningSession::new(policy, config).expect("the default Coach configuration is valid");
        // Coach 2/4 (#514): the adaptive session always cuts precision over to
        // the learning policy. There is no opt-in switch and no second owner:
        // after this point the legacy tracker may not move the tolerance.
        let cut_over = learning.cut_over_precision();
        debug_assert!(
            cut_over,
            "a new learning session starts with the legacy precision authority"
        );
        Self {
            learning,
            precision: PrecisionMechanism::default(),
            previous_attempt_bpm: None,
            scope: selection.clone(),
            selection,
            bar_beats: bar_beats.max(0.000_001),
            exercise: String::new(),
            content_hash: String::new(),
            selected_track: 0,
            source_note_order: None,
            patterns: Vec::new(),
            click_audibility: ClickAudibility::default(),
            retry_with_eighth_click: false,
            attempt: 0,
            phase: AdaptivePhase::Inactive,
            current_bpm: target_bpm,
            target_bpm,
            metronome: MetronomeSupport::Off,
            last_attempt_accuracy: None,
            last_attempt_bpm: target_bpm,
            recent_full_accuracy: None,
            last_improvement: None,
        }
    }

    /// Attach the material identity the observation records, so a track or
    /// material change cannot reuse mastery evidence from another piece.
    pub(super) fn identify(&mut self, exercise: &str, content_hash: &str, selected_track: usize) {
        self.exercise = exercise.to_string();
        self.content_hash = content_hash.to_string();
        self.selected_track = selected_track;
    }

    pub(super) fn set_source_note_order(&mut self, hits: &[ExpectedHit]) {
        self.source_note_order = Some(
            hits.iter()
                .enumerate()
                .map(|(index, hit)| (hit.id.clone(), index))
                .collect(),
        );
    }

    pub(super) fn set_patterns(&mut self, exercise: &rudiment_core::Exercise) {
        self.patterns = rudiment_core::learning::bar_patterns(exercise, &self.selection);
    }

    pub(super) fn set_click_audibility(&mut self, audibility: ClickAudibility) {
        self.click_audibility = audibility;
    }

    /// Scope the assisted eighth-note click retry to this lesson until it
    /// completes or the session is cancelled.
    pub(super) fn set_retry_with_eighth_click(&mut self, enabled: bool) {
        self.retry_with_eighth_click = enabled;
    }

    /// Click conditions requested for the next attempt: the assisted retry
    /// click while that retry lesson owns the session, otherwise the latest
    /// learning decision's guidance. The Coach applies them to the run it
    /// launches without mutating the player's saved click preferences.
    pub(super) fn requested_click(&self) -> Option<(MetronomeSupport, u8)> {
        if self.retry_with_eighth_click {
            return Some((MetronomeSupport::Subdivision, 2));
        }
        let guidance = &self.learning.state().last_decision()?.guidance;
        Some((guidance.next.metronome, guidance.next.click_subdivision))
    }

    pub(super) fn phase(&self) -> AdaptivePhase {
        self.phase
    }

    pub(super) fn target_bpm(&self) -> f64 {
        self.target_bpm
    }

    pub(super) fn may_finish_at_next_boundary(&self) -> bool {
        self.attempt > 0 && !self.repeats_focus_at_next_boundary()
    }

    pub(super) fn repeats_focus_at_next_boundary(&self) -> bool {
        self.phase == AdaptivePhase::BarPractice
            && self
                .learning
                .state()
                .last_decision()
                .is_some_and(|decision| decision.guidance.success.remaining_attempts > 2)
    }

    /// Begin a fresh adaptive session with the full selection at the original
    /// tempo. The learning policy starts deciding from the first completed
    /// attempt; no decision is invented here beyond the launch itself.
    pub(super) fn start(&mut self) -> AdaptiveDecision {
        self.phase = AdaptivePhase::Assessment;
        self.current_bpm = self.target_bpm;
        self.scope = self.selection.clone();
        self.attempt = 0;
        self.previous_attempt_bpm = None;
        self.last_attempt_accuracy = None;
        self.last_attempt_bpm = self.target_bpm;
        self.recent_full_accuracy = None;
        self.last_improvement = None;
        let bars = self.selection.clone();
        self.decision(
            AdaptiveAction::Start,
            self.target_bpm,
            bars,
            format!(
                "Coach ready at {} BPM: listening from the first hit.",
                splash_bpm(self.target_bpm)
            ),
            None,
        )
    }

    /// Consume one completed attempt and apply the learning decision to the
    /// next attempt's scope, tempo and metronome support.
    #[cfg(test)]
    pub(super) fn observe(
        &mut self,
        attempt: &AdaptiveAttempt,
        conditions: PracticeConditions,
    ) -> AdaptiveStep {
        self.observe_with_timing(attempt, conditions, CompletedTimingTrend::default())
    }

    /// Consume one completed attempt and attach the captured live timing trend
    /// to its boundary guidance without creating another estimator.
    pub(super) fn observe_with_timing(
        &mut self,
        attempt: &AdaptiveAttempt,
        conditions: PracticeConditions,
        timing: CompletedTimingTrend,
    ) -> AdaptiveStep {
        self.attempt += 1;
        self.last_attempt_bpm = conditions.bpm;
        self.last_attempt_accuracy = None;
        self.last_improvement = None;
        let performed = attempt.performed_bars.clone();
        let full_scope = performed.len() == self.selection.len()
            && self.selection.iter().all(|bar| performed.contains(bar));
        let mut observation = self.observation(&attempt.summary, &performed, conditions);
        observation.sustained_drift = matches!(
            timing.cue,
            rudiment_core::timing_cue::TimingCue::Rushing
                | rudiment_core::timing_cue::TimingCue::Dragging
        );
        if full_scope {
            let accuracy = observation.canonical.accuracy_pct();
            self.last_attempt_accuracy = Some(accuracy);
            self.last_improvement =
                self.recent_full_accuracy
                    .and_then(|(recent_accuracy, recent_bpm)| {
                        if (recent_bpm - conditions.bpm).abs() <= 0.000_001 {
                            let delta = accuracy - recent_accuracy;
                            (delta.round().abs() >= 1.0).then_some(delta)
                        } else {
                            None
                        }
                    });
            self.recent_full_accuracy = Some((accuracy, conditions.bpm));
        }

        let previous_phase = self.phase;
        let previous_bpm = conditions.bpm;
        let previous_scope = self.scope.clone();
        // A boundary that follows a tempo change is not comparable timing
        // evidence: the precision mechanism holds the prior tolerance.
        let tempo_changed = self
            .previous_attempt_bpm
            .is_some_and(|previous| (previous - conditions.bpm).abs() > 0.000_001);
        self.previous_attempt_bpm = Some(conditions.bpm);
        let learning_result = self.learning.observe(&observation);
        let (
            intent,
            requested_scope,
            tempo_request,
            metronome_request,
            precision_request,
            explanation,
            guidance,
        ) = match learning_result {
            Ok(mut decision) => {
                decision.guidance = decision
                    .guidance
                    .with_timing_trend(timing.snapshot, timing.cue);
                (
                    decision.intent,
                    decision.scope,
                    decision.tempo,
                    decision.metronome,
                    decision.precision,
                    decision.explanation.summary,
                    Some(decision.guidance),
                )
            }
            Err(_) => {
                let guidance = self
                    .learning
                    .fallback_guidance(&observation)
                    .with_timing_trend(timing.snapshot, timing.cue);
                (
                    PracticeIntent::Hold,
                    PracticeScope::FullSelection,
                    TempoRequest::Hold,
                    MetronomeRequest::Hold,
                    PrecisionRequest::Hold,
                    "Holding the current practice conditions at this boundary.".to_string(),
                    Some(guidance),
                )
            }
        };
        // The policy is the only precision authority after cutover; the
        // mechanism applies its request within the safety bounds, the material
        // context cap and the tempo-change hold.
        let precision = self.learning.apply_precision(
            &self.precision,
            precision_request,
            conditions.practice_tolerance_ms,
            tempo_changed,
            conditions.context_cap_ms,
            AttemptQuality::from_canonical(observation.canonical),
        );

        let bpm = match tempo_request {
            TempoRequest::Hold => conditions.bpm,
            TempoRequest::Set(bpm) => bpm,
        };
        let bars = match requested_scope {
            PracticeScope::FullSelection => self.selection.clone(),
            PracticeScope::Section(range) => self.scoped_bars(range),
        };
        self.metronome = match metronome_request {
            MetronomeRequest::Hold => self.metronome,
            MetronomeRequest::Set(metronome) => metronome,
        };
        self.current_bpm = bpm;
        self.phase = phase_for_decision(intent, requested_scope, previous_phase, previous_bpm, bpm);
        self.scope = bars.clone();
        let action = action_for_decision(
            intent,
            requested_scope,
            previous_bpm,
            bpm,
            &bars,
            &previous_scope,
        );
        AdaptiveStep {
            decision: self.decision(action, bpm, bars, explanation, guidance),
            metronome: metronome_request,
            precision,
        }
    }

    fn observation(
        &self,
        summary: &SessionSummary,
        performed: &[usize],
        conditions: PracticeConditions,
    ) -> AttemptObservation {
        let mut observation = diagnosis_observation_with_order(
            self.attempt,
            &self.exercise,
            performed,
            conditions,
            self.bar_beats,
            summary,
            self.source_note_order.as_ref(),
        );
        observation.content_hash = self.content_hash.clone();
        observation.selected_track = self.selected_track;
        observation.patterns = self
            .patterns
            .iter()
            .filter(|pattern| performed.contains(&pattern.bar))
            .cloned()
            .collect();
        observation.click_audibility = Some(self.click_audibility.clone());
        observation
    }

    fn scoped_bars(&self, range: BarRange) -> Vec<usize> {
        let selected = self
            .selection
            .iter()
            .copied()
            .filter(|bar| range.contains(*bar))
            .collect::<Vec<_>>();
        if selected.is_empty() {
            self.selection.clone()
        } else {
            selected
        }
    }

    fn decision(
        &self,
        action: AdaptiveAction,
        bpm: f64,
        bars: Vec<usize>,
        explanation: String,
        guidance: Option<DecisionGuidance>,
    ) -> AdaptiveDecision {
        AdaptiveDecision {
            phase: self.phase,
            action,
            bpm,
            bars,
            explanation,
            guidance,
            attempt_accuracy: self.last_attempt_accuracy,
            attempt_bpm: self.last_attempt_bpm,
            improvement_points: self.last_improvement,
            baseline_accuracy: None,
        }
    }
}

/// Presentation phase for a learning decision. A section scope is the
/// established bar-practice presentation; full-selection intents keep the
/// existing phase vocabulary so count-in and announcement behaviour stay
/// unchanged.
pub(super) fn phase_for_decision(
    intent: PracticeIntent,
    scope: PracticeScope,
    previous_phase: AdaptivePhase,
    previous_bpm: f64,
    bpm: f64,
) -> AdaptivePhase {
    if matches!(scope, PracticeScope::Section(_)) {
        return AdaptivePhase::BarPractice;
    }
    match intent {
        PracticeIntent::Familiarise | PracticeIntent::Repeat | PracticeIntent::Hold => {
            AdaptivePhase::Assessment
        }
        PracticeIntent::Consolidate => AdaptivePhase::Consolidation,
        PracticeIntent::Advance => AdaptivePhase::Acceleration,
        PracticeIntent::Revisit => {
            if bpm < previous_bpm - 0.000_001 {
                AdaptivePhase::Deceleration
            } else {
                AdaptivePhase::Assessment
            }
        }
        PracticeIntent::AddSupport | PracticeIntent::RemoveSupport => previous_phase,
        PracticeIntent::Complete => AdaptivePhase::Finished,
    }
}

/// Execution action for a learning decision, preserving the existing
/// count-in/continuity rules (a scope or tempo change restarts; an unchanged
/// single-bar repeat continues seamlessly).
fn action_for_decision(
    intent: PracticeIntent,
    scope: PracticeScope,
    previous_bpm: f64,
    bpm: f64,
    bars: &[usize],
    previous_bars: &[usize],
) -> AdaptiveAction {
    if bpm > previous_bpm + 0.000_001 {
        return AdaptiveAction::IncreaseTempo;
    }
    if bpm < previous_bpm - 0.000_001 {
        return AdaptiveAction::ReduceTempo;
    }
    match intent {
        PracticeIntent::Consolidate => AdaptiveAction::BeginConsolidation,
        PracticeIntent::Complete => AdaptiveAction::Finish,
        _ if matches!(scope, PracticeScope::Section(_)) => {
            if bars != previous_bars && bars.len() == 1 {
                AdaptiveAction::AdvanceBar
            } else {
                AdaptiveAction::Repeat
            }
        }
        _ => AdaptiveAction::Repeat,
    }
}
