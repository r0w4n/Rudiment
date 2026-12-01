//! Deterministic adaptive-training decision controller.
//!
//! This module deliberately contains no playback or browser concerns. It
//! consumes completed attempt summaries plus the current practice context and
//! returns the next tempo, bar selection and a human-readable explanation. The
//! web application remains responsible for transport orchestration.
//!
//! The training flow (issue #106) is modelled as explicit session states:
//!
//! 1. **Initial assessment** — one uninterrupted attempt at the whole
//!    selection at the original MIDI tempo. A clean pass raises the tempo and
//!    enters progressive whole-piece training; anything less falls back to the
//!    configured fallback tempo and starts guided bar-by-bar training.
//! 2. **Guided training** — bars are played in order, one bar per attempt. A
//!    failed bar repeats immediately; after the configured number of
//!    consecutive failures the tempo drops and the counter keeps counting
//!    until the bar passes. Passing a bar never raises the tempo.
//! 3. **Consolidation/progression** — after the last bar is passed the whole
//!    exercise restarts at the current tempo. Only a clean, uninterrupted
//!    whole-piece pass raises the tempo; any corrective repetition keeps the
//!    tempo and requires a fresh full pass.

use serde::{Deserialize, Serialize};

use crate::{Judgement, SessionSummary, performance_rating};

/// Default tempo a failed initial assessment falls back to.
pub const DEFAULT_FALLBACK_BPM: f64 = 30.0;
/// Default tempo increase after a clean whole-piece pass.
pub const DEFAULT_TEMPO_INCREASE_BPM: f64 = 10.0;
/// Default consecutive failures on one bar before the tempo drops.
pub const DEFAULT_FAILURES_BEFORE_SLOWDOWN: u32 = 3;
/// Default tempo reduction applied after each group of consecutive failures.
pub const DEFAULT_SLOWDOWN_BPM: f64 = 5.0;
/// Default supported minimum tempo for guided practice.
pub const DEFAULT_MIN_BPM: f64 = 30.0;
/// Default supported maximum tempo for progressive mastery.
pub const DEFAULT_MAX_BPM: f64 = 250.0;

/// User-configurable adaptive-training behaviour.
///
/// Values are clamped by [`AdaptiveSettings::normalized`] before the controller
/// uses them. Every field defaults when older persisted settings lack it, so
/// saved configurations from the previous algorithm keep loading.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AdaptiveSettings {
    /// Tempo a failed initial assessment falls back to.
    pub fallback_bpm: f64,
    /// Lowest tempo the session may reach through slowdowns.
    pub min_bpm: f64,
    /// Highest supported tempo; progression stops here without ending.
    pub max_bpm: f64,
    /// Tempo added after each clean whole-piece pass.
    pub tempo_increase_bpm: f64,
    /// Consecutive failures on one bar before the tempo drops.
    pub failures_before_slowdown: u32,
    /// Tempo removed after each group of consecutive failures.
    pub slowdown_bpm: f64,
}

impl Default for AdaptiveSettings {
    fn default() -> Self {
        Self {
            fallback_bpm: DEFAULT_FALLBACK_BPM,
            min_bpm: DEFAULT_MIN_BPM,
            max_bpm: DEFAULT_MAX_BPM,
            tempo_increase_bpm: DEFAULT_TEMPO_INCREASE_BPM,
            failures_before_slowdown: DEFAULT_FAILURES_BEFORE_SLOWDOWN,
            slowdown_bpm: DEFAULT_SLOWDOWN_BPM,
        }
    }
}

impl AdaptiveSettings {
    /// Clamp every field to its documented range.
    pub fn normalized(self) -> Self {
        Self {
            fallback_bpm: self.fallback_bpm.clamp(10.0, 200.0),
            min_bpm: self.min_bpm.clamp(10.0, 200.0),
            max_bpm: self.max_bpm.clamp(50.0, 300.0),
            tempo_increase_bpm: self.tempo_increase_bpm.clamp(1.0, 20.0),
            failures_before_slowdown: self.failures_before_slowdown.clamp(1, 10),
            slowdown_bpm: self.slowdown_bpm.clamp(1.0, 30.0),
        }
    }
}

/// High-level adaptive session state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AdaptivePhase {
    Inactive,
    InitialAssessment,
    GuidedTraining,
    Consolidation,
    /// Kept for integration compatibility; the training loop never completes
    /// automatically — it continues until the user stops or the supported
    /// maximum tempo is reached.
    Completed,
}

impl AdaptivePhase {
    pub fn label(self) -> &'static str {
        match self {
            Self::Inactive => "Inactive",
            Self::InitialAssessment => "Initial assessment",
            Self::GuidedTraining => "Guided bar training",
            Self::Consolidation => "Whole-piece consolidation",
            Self::Completed => "Completed",
        }
    }
}

/// The concrete action the playback layer should take at an attempt boundary.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AdaptiveAction {
    Start,
    /// Repeat the same bar at the same tempo.
    Repeat,
    /// Repeat the same bar at a reduced tempo.
    ReduceTempo,
    /// Continue with the next bar in guided training.
    AdvanceBar,
    /// Repeat one failed bar during whole-piece training.
    CorrectBar,
    /// Play the whole selection again after guided bars were passed.
    BeginConsolidation,
    /// Start a whole-piece attempt at a higher tempo.
    IncreaseTempo,
}

impl AdaptiveAction {
    pub fn label(self) -> &'static str {
        match self {
            Self::Start => "Start",
            Self::Repeat => "Repeat bar",
            Self::ReduceTempo => "Slow down",
            Self::AdvanceBar => "Next bar",
            Self::CorrectBar => "Correct bar",
            Self::BeginConsolidation => "Consolidate whole piece",
            Self::IncreaseTempo => "Speed up",
        }
    }
}

/// A completed attempt presented to the controller.
#[derive(Debug, Clone)]
pub struct AdaptiveAttempt {
    pub summary: SessionSummary,
    /// The concrete bars that were played for this attempt, in score order.
    pub performed_bars: Vec<usize>,
    /// Tempo used for this attempt. Normally equals the controller tempo, but
    /// the explicit value keeps the controller resilient to external changes.
    pub current_bpm: f64,
}

/// The next adaptive step. Playback applies this only at an attempt boundary.
#[derive(Debug, Clone, PartialEq)]
pub struct AdaptiveDecision {
    pub phase: AdaptivePhase,
    pub action: AdaptiveAction,
    pub bpm: f64,
    pub bars: Vec<usize>,
    pub target_bpm: f64,
    pub stars: u8,
    pub explanation: String,
    pub completed: bool,
}

/// Outcome of one attempt's per-bar evaluation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AttemptOutcome {
    /// Every performed bar was clean and no extra hits occurred.
    Clean,
    /// Extra hits invalidated the pass; no bar failed on its own notes.
    ExtraOnly,
    /// The named bar (first failure in performed order) failed its criteria.
    FailedBar(usize),
}

/// Deterministic adaptive-training state machine.
#[derive(Debug, Clone)]
pub struct AdaptiveController {
    settings: AdaptiveSettings,
    phase: AdaptivePhase,
    /// The original MIDI tempo the session started from.
    target_bpm: f64,
    /// Effective supported lower bound (never above the original tempo).
    min_bpm: f64,
    /// Effective supported upper bound (never below the original tempo).
    max_bpm: f64,
    current_bpm: f64,
    original_bars: Vec<usize>,
    total_bars: usize,
    expected_per_bar: Vec<usize>,
    bar_beats: f64,
    /// Index into `original_bars` of the bar guided training is practising.
    guided_index: usize,
    /// Consecutive failed attempts on the active bar. Reset on any bar pass.
    failed_streak: u32,
    last_stars: u8,
}

impl AdaptiveController {
    /// Build a controller for the original active exercise selection.
    ///
    /// `expected_per_bar` must be indexed by source bar and contain the number
    /// of expected notes in each bar. `original_bars` is the user's active bar
    /// selection (already expanded to concrete bar indices).
    pub fn new(
        settings: AdaptiveSettings,
        target_bpm: f64,
        original_bars: Vec<usize>,
        total_bars: usize,
        expected_per_bar: Vec<usize>,
        bar_beats: f64,
    ) -> Self {
        let settings = settings.normalized();
        let target_bpm = target_bpm.max(1.0);
        let total_bars = total_bars.max(1);
        let mut original_bars = original_bars
            .into_iter()
            .filter(|bar| *bar < total_bars)
            .collect::<Vec<_>>();
        original_bars.sort_unstable();
        original_bars.dedup();
        if original_bars.is_empty() {
            original_bars = (0..total_bars).collect();
        }
        let mut expected_per_bar = expected_per_bar;
        expected_per_bar.resize(total_bars, 0);
        Self {
            min_bpm: settings.min_bpm.min(target_bpm),
            max_bpm: settings.max_bpm.max(target_bpm),
            settings,
            phase: AdaptivePhase::Inactive,
            target_bpm,
            current_bpm: target_bpm,
            original_bars,
            total_bars,
            expected_per_bar,
            bar_beats: bar_beats.max(0.000_001),
            guided_index: 0,
            failed_streak: 0,
            last_stars: 0,
        }
    }

    pub fn phase(&self) -> AdaptivePhase {
        self.phase
    }

    pub fn current_bpm(&self) -> f64 {
        self.current_bpm
    }

    pub fn target_bpm(&self) -> f64 {
        self.target_bpm
    }

    pub fn original_bars(&self) -> &[usize] {
        &self.original_bars
    }

    pub fn settings(&self) -> AdaptiveSettings {
        self.settings
    }

    /// Begin a fresh adaptive session with the initial assessment at the
    /// original target tempo.
    pub fn start(&mut self) -> AdaptiveDecision {
        self.phase = AdaptivePhase::InitialAssessment;
        self.current_bpm = self.target_bpm;
        self.guided_index = 0;
        self.failed_streak = 0;
        self.decision(
            AdaptiveAction::Start,
            self.target_bpm,
            self.original_bars.clone(),
            format!(
                "Initial assessment: play the whole selection at the original {} BPM.",
                format_bpm(self.target_bpm)
            ),
        )
    }

    /// Reset to the inactive state. The next [`start`](Self::start) begins a
    /// fresh session with a new initial assessment.
    pub fn reset(&mut self) {
        self.phase = AdaptivePhase::Inactive;
        self.current_bpm = self.target_bpm;
        self.guided_index = 0;
        self.failed_streak = 0;
        self.last_stars = 0;
    }

    /// Consume one completed attempt and return the next adaptive step.
    pub fn observe(&mut self, attempt: &AdaptiveAttempt) -> AdaptiveDecision {
        let stars = performance_rating(&attempt.summary).stars;
        self.last_stars = stars;
        let performed = attempt.performed_bars.clone();
        // The tempo the attempt was actually played at; the controller keeps
        // its own tempo when the attempt reports something else.
        match self.phase {
            AdaptivePhase::Inactive => self.start(),
            AdaptivePhase::InitialAssessment => self.on_initial(&performed, &attempt.summary),
            AdaptivePhase::GuidedTraining => self.on_guided(&performed, &attempt.summary),
            AdaptivePhase::Consolidation => self.on_consolidation(&performed, &attempt.summary),
            AdaptivePhase::Completed => AdaptiveDecision {
                phase: self.phase,
                action: AdaptiveAction::Repeat,
                bpm: self.current_bpm,
                bars: self.original_bars.clone(),
                target_bpm: self.target_bpm,
                stars,
                explanation: "Adaptive training already ended; start a new session.".to_string(),
                completed: true,
            },
        }
    }

    fn on_initial(&mut self, performed: &[usize], summary: &SessionSummary) -> AdaptiveDecision {
        if self.evaluate(performed, summary) == AttemptOutcome::Clean {
            let next = self.increase(self.current_bpm);
            self.current_bpm = next;
            self.phase = AdaptivePhase::Consolidation;
            return self.decision(
                AdaptiveAction::IncreaseTempo,
                next,
                self.original_bars.clone(),
                format!(
                    "Clean assessment at {} BPM — increase to {} BPM.",
                    format_bpm(self.current_bpm),
                    format_bpm(next)
                ),
            );
        }
        self.fall_back_to_guided()
    }

    /// One-time assessment fallback: restart from the first bar at the
    /// fallback tempo (or the original tempo when it is already lower).
    fn fall_back_to_guided(&mut self) -> AdaptiveDecision {
        let bpm = self
            .settings
            .fallback_bpm
            .round()
            .clamp(self.min_bpm, self.target_bpm);
        self.current_bpm = bpm;
        self.phase = AdaptivePhase::GuidedTraining;
        self.guided_index = 0;
        self.failed_streak = 0;
        let bar = self.original_bars[0];
        self.decision(
            AdaptiveAction::ReduceTempo,
            bpm,
            vec![bar],
            format!(
                "Assessment failed — restart from bar {} at {} BPM and practise one bar at a time.",
                bar + 1,
                format_bpm(bpm)
            ),
        )
    }

    fn on_guided(&mut self, performed: &[usize], summary: &SessionSummary) -> AdaptiveDecision {
        if performed.len() != 1 {
            // A whole-selection run during guided training behaves like a
            // consolidation attempt so the controller stays consistent with
            // whatever the playback layer actually performed.
            return self.on_consolidation(performed, summary);
        }
        let played = performed[0];
        if let Some(position) = self.original_bars.iter().position(|bar| *bar == played) {
            self.guided_index = position.min(self.original_bars.len() - 1);
        }
        let bar = self.original_bars[self.guided_index];
        if self.evaluate(performed, summary) == AttemptOutcome::Clean {
            self.failed_streak = 0;
            self.guided_index += 1;
            if let Some(next) = self.original_bars.get(self.guided_index) {
                return self.decision(
                    AdaptiveAction::AdvanceBar,
                    self.current_bpm,
                    vec![*next],
                    format!(
                        "Bar {} passed — continue with bar {} at {} BPM.",
                        bar + 1,
                        next + 1,
                        format_bpm(self.current_bpm)
                    ),
                );
            }
            self.phase = AdaptivePhase::Consolidation;
            return self.decision(
                AdaptiveAction::BeginConsolidation,
                self.current_bpm,
                self.original_bars.clone(),
                format!(
                    "All bars passed — repeat the whole selection at {} BPM to confirm one clean pass.",
                    format_bpm(self.current_bpm)
                ),
            );
        }
        self.failed_streak += 1;
        let failures = self.settings.failures_before_slowdown;
        if self.failed_streak.is_multiple_of(failures) {
            let reduced = self.reduce(self.current_bpm);
            let action = if reduced < self.current_bpm - 0.000_001 {
                self.current_bpm = reduced;
                AdaptiveAction::ReduceTempo
            } else {
                AdaptiveAction::Repeat
            };
            return self.decision(
                action,
                self.current_bpm,
                vec![bar],
                format!(
                    "{} consecutive failures on bar {} — {} {} BPM.",
                    self.failed_streak,
                    bar + 1,
                    if action == AdaptiveAction::ReduceTempo {
                        "slow to"
                    } else {
                        "already at the supported minimum"
                    },
                    format_bpm(self.current_bpm)
                ),
            );
        }
        self.decision(
            AdaptiveAction::Repeat,
            self.current_bpm,
            vec![bar],
            format!(
                "Bar {} failed (attempt {} of {}) — repeat it at {} BPM.",
                bar + 1,
                self.failed_streak % failures,
                failures,
                format_bpm(self.current_bpm)
            ),
        )
    }

    fn on_consolidation(
        &mut self,
        performed: &[usize],
        summary: &SessionSummary,
    ) -> AdaptiveDecision {
        match self.evaluate(performed, summary) {
            AttemptOutcome::Clean => {
                let previous = self.current_bpm;
                let next = self.increase(previous);
                self.current_bpm = next;
                if next > previous + 0.000_001 {
                    self.decision(
                        AdaptiveAction::IncreaseTempo,
                        next,
                        self.original_bars.clone(),
                        format!(
                            "Clean whole-piece pass at {} BPM — increase to {} BPM.",
                            format_bpm(previous),
                            format_bpm(next)
                        ),
                    )
                } else {
                    self.decision(
                        AdaptiveAction::Repeat,
                        next,
                        self.original_bars.clone(),
                        format!(
                            "Clean pass at {} BPM — the supported maximum; keep practising without raising the tempo.",
                            format_bpm(next)
                        ),
                    )
                }
            }
            AttemptOutcome::ExtraOnly => self.decision(
                AdaptiveAction::Repeat,
                self.current_bpm,
                self.original_bars.clone(),
                format!(
                    "Extra hits invalidated the pass — repeat the whole selection at {} BPM.",
                    format_bpm(self.current_bpm)
                ),
            ),
            AttemptOutcome::FailedBar(bar) => {
                self.phase = AdaptivePhase::GuidedTraining;
                self.failed_streak = 0;
                if let Some(position) = self
                    .original_bars
                    .iter()
                    .position(|candidate| *candidate == bar)
                {
                    self.guided_index = position;
                } else {
                    self.guided_index = 0;
                }
                self.decision(
                    AdaptiveAction::CorrectBar,
                    self.current_bpm,
                    vec![bar],
                    format!(
                        "Bar {} failed during the full pass — repeat it at {} BPM before moving on.",
                        bar + 1,
                        format_bpm(self.current_bpm)
                    ),
                )
            }
        }
    }

    /// Evaluate one attempt against per-bar clean-pass criteria.
    ///
    /// A bar is clean when every expected note in it is matched with a
    /// Perfect or Good judgement (the same timing and instrument criteria the
    /// practice repeat flow uses) and no incorrect hit is attributed to it.
    /// Extra hits that cannot be attributed to a bar still invalidate a
    /// whole-piece pass.
    fn evaluate(&self, performed: &[usize], summary: &SessionSummary) -> AttemptOutcome {
        if performed.is_empty() {
            return AttemptOutcome::FailedBar(self.original_bars[0]);
        }
        let performed_set = performed.to_vec();
        let mut good = vec![0usize; self.total_bars];
        let mut bad = vec![0usize; self.total_bars];
        for result in &summary.results {
            // Extras without an expected note are unattributable; they are
            // handled below through the summary counters.
            let Some(beat) = result.expected_beat else {
                continue;
            };
            if result.expected_id.is_none() {
                continue;
            }
            let bar = (beat / self.bar_beats).floor() as usize;
            if bar >= self.total_bars || !performed_set.contains(&bar) {
                continue;
            }
            if matches!(result.judgement, Judgement::Perfect | Judgement::Good) {
                good[bar] += 1;
            } else {
                bad[bar] += 1;
            }
        }
        for bar in performed {
            let expected = self.expected_per_bar.get(*bar).copied().unwrap_or(0);
            if good[*bar] != expected || bad[*bar] > 0 {
                return AttemptOutcome::FailedBar(*bar);
            }
        }
        if summary.extras > 0 || summary.wrong_instrument > 0 {
            return AttemptOutcome::ExtraOnly;
        }
        AttemptOutcome::Clean
    }

    fn increase(&self, bpm: f64) -> f64 {
        round_bpm(bpm + self.settings.tempo_increase_bpm).min(self.max_bpm)
    }

    fn reduce(&self, bpm: f64) -> f64 {
        round_bpm(bpm - self.settings.slowdown_bpm).max(self.min_bpm)
    }

    fn decision(
        &self,
        action: AdaptiveAction,
        bpm: f64,
        bars: Vec<usize>,
        explanation: String,
    ) -> AdaptiveDecision {
        AdaptiveDecision {
            phase: self.phase,
            action,
            bpm,
            bars,
            target_bpm: self.target_bpm,
            stars: self.last_stars,
            explanation,
            completed: false,
        }
    }
}

fn round_bpm(value: f64) -> f64 {
    (value * 10.0).round() / 10.0
}

fn format_bpm(value: f64) -> String {
    if (value - value.round()).abs() < 0.05 {
        format!("{:.0}", value.round())
    } else {
        format!("{value:.1}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::HitResult;

    fn summary(results: Vec<HitResult>, extras: usize) -> SessionSummary {
        let matched = results
            .iter()
            .filter(|result| result.expected_id.is_some())
            .count();
        let wrong_instrument = results
            .iter()
            .filter(|result| result.judgement == Judgement::WrongInstrument)
            .count();
        SessionSummary {
            score: Some(100.0),
            matched,
            expected: matched,
            missed: 0,
            extras,
            wrong_instrument,
            mean_abs_error_ms: None,
            signed_mean_error_ms: None,
            timing_consistency_ms: None,
            scoring_version: "v4".to_string(),
            results,
        }
    }

    fn hit(bar: usize, index: usize, judgement: Judgement, bar_beats: f64) -> HitResult {
        HitResult {
            expected_id: Some(format!("bar-{bar}-note-{index}")),
            expected_beat: Some(bar as f64 * bar_beats + 0.5),
            expected_timestamp_ms: None,
            observed_ms: Some(0.0),
            actual_timestamp_ms: None,
            error_ms: None,
            window_ms: 100.0,
            instrument: crate::Instrument::Snare,
            midi_note: None,
            judgement,
            excellent: judgement == Judgement::Perfect,
            note_score: 100.0,
            missed: judgement == Judgement::Missed,
        }
    }

    fn extra(bar_beats: f64) -> HitResult {
        HitResult {
            expected_id: None,
            expected_beat: Some(bar_beats * 1.5),
            expected_timestamp_ms: None,
            observed_ms: Some(0.0),
            actual_timestamp_ms: None,
            error_ms: None,
            window_ms: 100.0,
            instrument: crate::Instrument::Snare,
            midi_note: None,
            judgement: Judgement::Extra,
            excellent: false,
            note_score: 0.0,
            missed: false,
        }
    }

    fn attempt(
        bars: &[usize],
        bpm: f64,
        results: Vec<HitResult>,
        extras: usize,
    ) -> AdaptiveAttempt {
        AdaptiveAttempt {
            summary: summary(results, extras),
            performed_bars: bars.to_vec(),
            current_bpm: bpm,
        }
    }

    /// A clean attempt over `bars`: every bar's expected notes Perfect.
    fn clean_attempt(
        bars: &[usize],
        bpm: f64,
        counts: &[usize],
        bar_beats: f64,
    ) -> AdaptiveAttempt {
        let results = bars
            .iter()
            .flat_map(|bar| {
                (0..counts[*bar]).map(move |index| hit(*bar, index, Judgement::Perfect, bar_beats))
            })
            .collect();
        attempt(bars, bpm, results, 0)
    }

    /// An attempt where `bar` misses its first note.
    fn failed_attempt(
        bars: &[usize],
        failed_bar: usize,
        bpm: f64,
        counts: &[usize],
        bar_beats: f64,
    ) -> AdaptiveAttempt {
        let results = bars
            .iter()
            .flat_map(|bar| {
                (0..counts[*bar]).map(move |index| {
                    let judgement = if *bar == failed_bar && index == 0 {
                        Judgement::Missed
                    } else {
                        Judgement::Perfect
                    };
                    hit(*bar, index, judgement, bar_beats)
                })
            })
            .collect();
        attempt(bars, bpm, results, 0)
    }

    fn make_controller() -> AdaptiveController {
        AdaptiveController::new(
            AdaptiveSettings::default(),
            80.0,
            vec![0, 1, 2, 3],
            4,
            vec![4, 4, 4, 4],
            4.0,
        )
    }

    fn counts4() -> Vec<usize> {
        vec![4, 4, 4, 4]
    }

    #[test]
    fn settings_defaults_match_specification() {
        let settings = AdaptiveSettings::default();
        assert_eq!(settings.fallback_bpm, 30.0);
        assert_eq!(settings.tempo_increase_bpm, 10.0);
        assert_eq!(settings.failures_before_slowdown, 3);
        assert_eq!(settings.slowdown_bpm, 5.0);
        let normalized = AdaptiveSettings {
            fallback_bpm: 500.0,
            min_bpm: 1.0,
            max_bpm: 1000.0,
            tempo_increase_bpm: 50.0,
            failures_before_slowdown: 0,
            slowdown_bpm: 90.0,
        }
        .normalized();
        assert_eq!(normalized.fallback_bpm, 200.0);
        assert_eq!(normalized.min_bpm, 10.0);
        assert_eq!(normalized.max_bpm, 300.0);
        assert_eq!(normalized.tempo_increase_bpm, 20.0);
        assert_eq!(normalized.failures_before_slowdown, 1);
        assert_eq!(normalized.slowdown_bpm, 30.0);
    }

    #[test]
    fn clean_initial_assessment_increases_bpm_by_ten() {
        let mut controller = make_controller();
        controller.start();
        let decision = controller.observe(&clean_attempt(&[0, 1, 2, 3], 80.0, &counts4(), 4.0));
        assert_eq!(decision.bpm, 90.0);
        assert_eq!(decision.phase, AdaptivePhase::Consolidation);
        assert_eq!(decision.action, AdaptiveAction::IncreaseTempo);
        assert_eq!(decision.bars, vec![0, 1, 2, 3]);
        assert!(!decision.completed);
    }

    #[test]
    fn failed_initial_assessment_falls_back_to_30_bpm() {
        let mut controller = make_controller();
        controller.start();
        let decision = controller.observe(&failed_attempt(&[0, 1, 2, 3], 2, 80.0, &counts4(), 4.0));
        assert_eq!(decision.bpm, 30.0);
        assert_eq!(decision.phase, AdaptivePhase::GuidedTraining);
        assert_eq!(decision.action, AdaptiveAction::ReduceTempo);
        assert_eq!(decision.bars, vec![0]);
        assert!(!decision.completed);
    }

    #[test]
    fn failed_assessment_uses_original_tempo_when_already_lower() {
        let mut controller = AdaptiveController::new(
            AdaptiveSettings {
                fallback_bpm: 30.0,
                ..AdaptiveSettings::default()
            },
            25.0,
            vec![0],
            1,
            vec![4],
            4.0,
        );
        controller.start();
        let decision = controller.observe(&failed_attempt(&[0], 0, 25.0, &[4], 4.0));
        assert_eq!(decision.bpm, 25.0);
    }

    #[test]
    fn failed_bar_repeats_and_blocks_subsequent_bars() {
        let mut controller = make_controller();
        controller.start();
        controller.observe(&failed_attempt(&[0, 1, 2, 3], 0, 80.0, &counts4(), 4.0));
        // Bar 0 fails: it repeats and bar 1 is never played.
        let decision = controller.observe(&failed_attempt(&[0], 0, 30.0, &counts4(), 4.0));
        assert_eq!(decision.bars, vec![0]);
        assert_eq!(decision.bpm, 30.0);
        assert_eq!(decision.action, AdaptiveAction::Repeat);
        // Bar 0 passes: only then does bar 1 arrive.
        let decision = controller.observe(&clean_attempt(&[0], 30.0, &counts4(), 4.0));
        assert_eq!(decision.bars, vec![1]);
        assert_eq!(decision.bpm, 30.0);
        assert_eq!(decision.action, AdaptiveAction::AdvanceBar);
    }

    #[test]
    fn three_consecutive_failures_reduce_tempo_then_again() {
        let mut controller = AdaptiveController::new(
            AdaptiveSettings {
                min_bpm: 20.0,
                ..AdaptiveSettings::default()
            },
            80.0,
            vec![0],
            1,
            vec![4],
            4.0,
        );
        controller.start();
        controller.observe(&failed_attempt(&[0], 0, 80.0, &[4], 4.0));
        let mut bpm = 30.0;
        for attempt_number in 1..=3 {
            let decision = controller.observe(&failed_attempt(&[0], 0, bpm, &[4], 4.0));
            if attempt_number < 3 {
                assert_eq!(
                    decision.action,
                    AdaptiveAction::Repeat,
                    "attempt {attempt_number}"
                );
                assert_eq!(decision.bpm, 30.0);
            } else {
                assert_eq!(decision.action, AdaptiveAction::ReduceTempo);
                assert_eq!(decision.bpm, 25.0);
            }
            bpm = decision.bpm;
        }
        // A further three failures reduce the tempo again.
        for attempt_number in 1..=3 {
            let decision = controller.observe(&failed_attempt(&[0], 0, bpm, &[4], 4.0));
            if attempt_number < 3 {
                assert_eq!(decision.bpm, 25.0);
            } else {
                assert_eq!(decision.bpm, 20.0);
            }
            bpm = decision.bpm;
        }
        // Passing the bar resets the counter: the next failures repeat
        // without reducing before the third.
        let pass = controller.observe(&clean_attempt(&[0], bpm, &[4], 4.0));
        assert_eq!(pass.action, AdaptiveAction::BeginConsolidation);
        let mut controller = AdaptiveController::new(
            AdaptiveSettings {
                min_bpm: 20.0,
                ..AdaptiveSettings::default()
            },
            80.0,
            vec![0, 1, 2, 3],
            4,
            counts4(),
            4.0,
        );
        controller.start();
        controller.observe(&failed_attempt(&[0, 1, 2, 3], 0, 80.0, &counts4(), 4.0));
        let decision = controller.observe(&failed_attempt(&[0], 0, 30.0, &counts4(), 4.0));
        assert_eq!(decision.bpm, 30.0, "fresh counter needs three failures");
        let decision = controller.observe(&failed_attempt(&[0], 0, 30.0, &counts4(), 4.0));
        assert_eq!(decision.bpm, 30.0);
        let decision = controller.observe(&failed_attempt(&[0], 0, 30.0, &counts4(), 4.0));
        assert_eq!(decision.bpm, 25.0);
    }

    #[test]
    fn failures_at_the_supported_minimum_do_not_reduce_further() {
        let mut controller = make_controller();
        controller.start();
        controller.observe(&failed_attempt(&[0, 1, 2, 3], 0, 80.0, &counts4(), 4.0));
        let mut bpm = 30.0;
        for _ in 0..9 {
            let decision = controller.observe(&failed_attempt(&[0], 0, bpm, &counts4(), 4.0));
            bpm = decision.bpm;
            assert!(bpm >= 30.0, "bpm {bpm} below supported minimum");
        }
        assert_eq!(bpm, 30.0);
    }

    #[test]
    fn passing_an_isolated_bar_does_not_increase_tempo() {
        let mut controller = make_controller();
        controller.start();
        controller.observe(&failed_attempt(&[0, 1, 2, 3], 0, 80.0, &counts4(), 4.0));
        controller.observe(&failed_attempt(&[0], 0, 30.0, &counts4(), 4.0));
        controller.observe(&failed_attempt(&[0], 0, 30.0, &counts4(), 4.0));
        let decision = controller.observe(&clean_attempt(&[0], 30.0, &counts4(), 4.0));
        assert_eq!(decision.bpm, 30.0, "counter reset on pass");
        assert_eq!(decision.bpm, 30.0);
        let decision = controller.observe(&clean_attempt(&[1], 30.0, &counts4(), 4.0));
        assert_eq!(decision.bpm, 30.0);
    }

    #[test]
    fn corrective_completion_requires_a_clean_whole_piece_pass() {
        let mut controller = make_controller();
        controller.start();
        controller.observe(&failed_attempt(&[0, 1, 2, 3], 0, 80.0, &counts4(), 4.0));
        // Bars pass with a corrective repetition in between.
        controller.observe(&failed_attempt(&[0], 0, 30.0, &counts4(), 4.0));
        controller.observe(&clean_attempt(&[0], 30.0, &counts4(), 4.0));
        controller.observe(&clean_attempt(&[1], 30.0, &counts4(), 4.0));
        controller.observe(&clean_attempt(&[2], 30.0, &counts4(), 4.0));
        let decision = controller.observe(&clean_attempt(&[3], 30.0, &counts4(), 4.0));
        // Reaching the last bar does not raise the tempo: a whole-piece
        // consolidation pass at the same tempo comes first.
        assert_eq!(decision.bpm, 30.0);
        assert_eq!(decision.action, AdaptiveAction::BeginConsolidation);
        assert_eq!(decision.bars, vec![0, 1, 2, 3]);
        // Only that clean pass increases the tempo.
        let decision = controller.observe(&clean_attempt(&[0, 1, 2, 3], 30.0, &counts4(), 4.0));
        assert_eq!(decision.bpm, 40.0);
        assert_eq!(decision.action, AdaptiveAction::IncreaseTempo);
    }

    #[test]
    fn clean_whole_piece_passes_progress_tempo_step_by_step() {
        let mut controller = make_controller();
        controller.start();
        let decision = controller.observe(&clean_attempt(&[0, 1, 2, 3], 80.0, &counts4(), 4.0));
        assert_eq!(decision.bpm, 90.0);
        let decision = controller.observe(&clean_attempt(&[0, 1, 2, 3], 90.0, &counts4(), 4.0));
        assert_eq!(decision.bpm, 100.0);
        assert!(!decision.completed);
    }

    #[test]
    fn consolidation_failure_corrects_the_bar_then_requires_a_fresh_pass() {
        let mut controller = make_controller();
        controller.start();
        controller.observe(&clean_attempt(&[0, 1, 2, 3], 80.0, &counts4(), 4.0));
        // A failure during the 90 BPM pass triggers immediate correction.
        let decision = controller.observe(&failed_attempt(&[0, 1, 2, 3], 2, 90.0, &counts4(), 4.0));
        assert_eq!(decision.phase, AdaptivePhase::GuidedTraining);
        assert_eq!(decision.action, AdaptiveAction::CorrectBar);
        assert_eq!(decision.bars, vec![2]);
        assert_eq!(decision.bpm, 90.0);
        // The correction and remaining bars do not raise the tempo.
        controller.observe(&failed_attempt(&[2], 2, 90.0, &counts4(), 4.0));
        let decision = controller.observe(&clean_attempt(&[2], 90.0, &counts4(), 4.0));
        assert_eq!(decision.bars, vec![3]);
        assert_eq!(decision.bpm, 90.0);
        let decision = controller.observe(&clean_attempt(&[3], 90.0, &counts4(), 4.0));
        assert_eq!(decision.action, AdaptiveAction::BeginConsolidation);
        assert_eq!(decision.bpm, 90.0);
        // A fresh uninterrupted pass is required before the next increase.
        let decision = controller.observe(&clean_attempt(&[0, 1, 2, 3], 90.0, &counts4(), 4.0));
        assert_eq!(decision.bpm, 100.0);
    }

    #[test]
    fn progression_exceeds_the_original_tempo_and_never_completes() {
        let mut controller = AdaptiveController::new(
            AdaptiveSettings {
                max_bpm: 110.0,
                ..AdaptiveSettings::default()
            },
            80.0,
            vec![0, 1],
            2,
            vec![4, 4],
            4.0,
        );
        controller.start();
        let mut bpm = 80.0;
        let decision = controller.observe(&clean_attempt(&[0, 1], bpm, &[4, 4], 4.0));
        bpm = decision.bpm;
        let mut rounds = 0;
        loop {
            let decision = controller.observe(&clean_attempt(&[0, 1], bpm, &[4, 4], 4.0));
            assert!(
                !decision.completed,
                "training must not complete automatically"
            );
            assert_eq!(decision.phase, AdaptivePhase::Consolidation);
            assert!(decision.bpm > bpm || decision.bpm == 110.0);
            bpm = decision.bpm;
            rounds += 1;
            if bpm >= 110.0 || rounds > 10 {
                break;
            }
        }
        assert_eq!(bpm, 110.0);
        // At the supported maximum the tempo stays put and practice continues.
        let decision = controller.observe(&clean_attempt(&[0, 1], bpm, &[4, 4], 4.0));
        assert_eq!(decision.bpm, 110.0);
        assert!(!decision.completed);
    }

    #[test]
    fn extra_hits_invalidate_a_whole_piece_pass() {
        let mut controller = make_controller();
        controller.start();
        controller.observe(&clean_attempt(&[0, 1, 2, 3], 80.0, &counts4(), 4.0));
        let results = (0..4usize)
            .flat_map(|bar| (0..4).map(move |index| hit(bar, index, Judgement::Perfect, 4.0)))
            .chain(std::iter::once(extra(4.0)))
            .collect();
        let decision = controller.observe(&attempt(&[0, 1, 2, 3], 90.0, results, 1));
        assert_eq!(decision.action, AdaptiveAction::Repeat);
        assert_eq!(decision.bpm, 90.0);
        assert_eq!(decision.phase, AdaptivePhase::Consolidation);
    }

    #[test]
    fn early_and_late_hits_fail_their_bar() {
        let mut controller = make_controller();
        controller.start();
        controller.observe(&clean_attempt(&[0, 1, 2, 3], 80.0, &counts4(), 4.0));
        let results = (0..4usize)
            .flat_map(|bar| {
                (0..4).map(move |index| {
                    let judgement = if bar == 1 && index == 2 {
                        Judgement::Late
                    } else {
                        Judgement::Perfect
                    };
                    hit(bar, index, judgement, 4.0)
                })
            })
            .collect();
        let decision = controller.observe(&attempt(&[0, 1, 2, 3], 90.0, results, 0));
        assert_eq!(decision.action, AdaptiveAction::CorrectBar);
        assert_eq!(decision.bars, vec![1]);
    }

    #[test]
    fn multi_instrument_and_simultaneous_hits_are_evaluated_per_bar() {
        let mut controller = make_controller();
        controller.start();
        controller.observe(&failed_attempt(&[0, 1, 2, 3], 0, 80.0, &counts4(), 4.0));
        // Two simultaneous hits on the same beat, different instruments.
        let mut results = vec![
            hit(0, 0, Judgement::Perfect, 4.0),
            hit(0, 1, Judgement::Perfect, 4.0),
        ];
        results[1].instrument = crate::Instrument::Kick;
        results[1].expected_beat = Some(0.5);
        for index in 2..4 {
            results.push(hit(0, index, Judgement::Perfect, 4.0));
        }
        let decision = controller.observe(&attempt(&[0], 30.0, results, 0));
        assert_eq!(decision.action, AdaptiveAction::AdvanceBar);
        // A wrong-instrument hit on the same bar fails it.
        let results = (0..4usize)
            .map(|index| {
                if index == 1 {
                    hit(0, index, Judgement::WrongInstrument, 4.0)
                } else {
                    hit(0, index, Judgement::Perfect, 4.0)
                }
            })
            .collect();
        let decision = controller.observe(&attempt(&[0], 30.0, results, 0));
        assert_eq!(decision.action, AdaptiveAction::Repeat);
        assert_eq!(decision.bars, vec![0]);
    }

    #[test]
    fn single_bar_exercise_trains_and_progresses() {
        let mut controller =
            AdaptiveController::new(AdaptiveSettings::default(), 60.0, vec![0], 1, vec![4], 4.0);
        controller.start();
        let decision = controller.observe(&failed_attempt(&[0], 0, 60.0, &[4], 4.0));
        assert_eq!(decision.bpm, 30.0);
        assert_eq!(decision.bars, vec![0]);
        let decision = controller.observe(&clean_attempt(&[0], 30.0, &[4], 4.0));
        assert_eq!(decision.action, AdaptiveAction::BeginConsolidation);
        let decision = controller.observe(&clean_attempt(&[0], 30.0, &[4], 4.0));
        assert_eq!(decision.bpm, 40.0);
        let decision = controller.observe(&clean_attempt(&[0], 40.0, &[4], 4.0));
        assert_eq!(decision.bpm, 50.0);
        assert!(!decision.completed);
    }

    #[test]
    fn reset_starts_a_new_assessment() {
        let mut controller = make_controller();
        controller.start();
        controller.observe(&clean_attempt(&[0, 1, 2, 3], 80.0, &counts4(), 4.0));
        assert_eq!(controller.phase(), AdaptivePhase::Consolidation);
        controller.reset();
        assert_eq!(controller.phase(), AdaptivePhase::Inactive);
        let decision = controller.start();
        assert_eq!(decision.phase, AdaptivePhase::InitialAssessment);
        assert_eq!(decision.bpm, 80.0);
        assert_eq!(decision.bars, vec![0, 1, 2, 3]);
    }

    #[test]
    fn empty_attempt_fails_safely() {
        let mut controller = make_controller();
        controller.start();
        let decision = controller.observe(&attempt(&[0, 1, 2, 3], 80.0, Vec::new(), 0));
        assert_eq!(decision.bpm, 30.0);
    }
}
