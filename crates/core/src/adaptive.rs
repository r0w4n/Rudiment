//! Deterministic adaptive-training decision controller.
//!
//! This module deliberately contains no playback or browser concerns. It
//! consumes completed attempt summaries plus the current practice context and
//! returns the next tempo, bar selection and a human-readable explanation. The
//! web application remains responsible for transport orchestration.
//!
//! The training flow (issue #108) is modelled as explicit session states:
//!
//! 1. **Full-piece assessment** — one uninterrupted attempt at the whole
//!    selection. Accuracy is the share of expected notes judged Perfect or
//!    Good; Early, Late and Missed hits do not count towards it. The accuracy
//!    decides the next tempo and mode via a fixed decision table. Only a
//!    genuinely clean 100% pass (no erroneous extra hits) raises the tempo;
//!    assessments repeat indefinitely and can exceed the original MIDI tempo
//!    until the supported maximum.
//! 2. **Bar practice** — bars are played in order, one bar per attempt. A bar
//!    passes when every expected note was matched with Perfect, Good, Early or
//!    Late (timing perfection is not required; a missed or wrong-instrument
//!    hit fails the bar, while unattributed extra hits do not). A failed bar
//!    repeats immediately; after three consecutive failures the tempo drops by
//!    five BPM and the counter resets. Passing a bar never raises the tempo.
//! 3. After the last bar is passed the session returns to full-piece
//!    assessment at the current tempo. Count-in, transport and metronome
//!    orchestration stay with the playback layer; decisions are applied at
//!    musical boundaries without extra count-ins.

use serde::{Deserialize, Serialize};

use crate::{Judgement, SessionSummary};

/// Default supported minimum tempo for adaptive training.
pub const DEFAULT_MIN_BPM: f64 = 30.0;
/// Default supported maximum tempo for adaptive training.
pub const DEFAULT_MAX_BPM: f64 = 250.0;
/// Default tempo increase after a clean whole-piece pass.
pub const DEFAULT_TEMPO_INCREASE_BPM: f64 = 10.0;
/// Default consecutive failures on one bar before the tempo drops.
pub const DEFAULT_FAILURES_BEFORE_SLOWDOWN: u32 = 3;
/// Default tempo reduction applied after each group of consecutive failures.
pub const DEFAULT_SLOWDOWN_BPM: f64 = 5.0;

/// User-configurable adaptive-training behaviour.
///
/// Values are clamped by [`AdaptiveSettings::normalized`] before the controller
/// uses them. Every field defaults when older persisted settings lack it, so
/// saved configurations from the previous algorithm keep loading.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AdaptiveSettings {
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
    /// Uninterrupted whole-piece attempt scored by accuracy.
    Assessment,
    /// Guided bar-by-bar practice.
    BarPractice,
    /// Kept for integration compatibility; the training loop never completes
    /// automatically — it continues until the user stops or the supported
    /// maximum tempo is reached.
    Completed,
}

impl AdaptivePhase {
    pub fn label(self) -> &'static str {
        match self {
            Self::Inactive => "Inactive",
            Self::Assessment => "Full-piece assessment",
            Self::BarPractice => "Bar practice",
            Self::Completed => "Completed",
        }
    }
}

/// The concrete action the playback layer should take at an attempt boundary.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AdaptiveAction {
    Start,
    /// Repeat the current selection at the same tempo.
    Repeat,
    /// Repeat with a reduced tempo.
    ReduceTempo,
    /// Continue with the next bar in bar practice.
    AdvanceBar,
    /// Return to whole-piece assessment after the guided bars were passed.
    BeginAssessment,
    /// Start a whole-piece attempt at a higher tempo.
    IncreaseTempo,
}

impl AdaptiveAction {
    pub fn label(self) -> &'static str {
        match self {
            Self::Start => "Start",
            Self::Repeat => "Repeat",
            Self::ReduceTempo => "Slow down",
            Self::AdvanceBar => "Next bar",
            Self::BeginAssessment => "Full-piece assessment",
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

/// Accuracy-based decision for one completed full-piece assessment.
struct AssessmentVerdict {
    /// Expected notes judged Perfect or Good.
    good: usize,
    /// Total expected notes across the selection.
    total: usize,
    /// Erroneous extra hits (including wrong-instrument hits).
    extras: usize,
}

impl AssessmentVerdict {
    /// Unrounded accuracy percentage; `100.0` only when every expected note
    /// was judged Perfect or Good.
    fn accuracy(&self) -> f64 {
        if self.total == 0 {
            return 100.0;
        }
        100.0 * self.good as f64 / self.total as f64
    }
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
    /// Index into `original_bars` of the bar guided practice is working on.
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
        self.phase = AdaptivePhase::Assessment;
        self.current_bpm = self.target_bpm;
        self.guided_index = 0;
        self.failed_streak = 0;
        self.decision(
            AdaptiveAction::Start,
            self.target_bpm,
            self.original_bars.clone(),
            format!(
                "Full-piece assessment: play the whole selection at the original {} BPM.",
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
        let stars = crate::performance_rating(&attempt.summary).stars;
        self.last_stars = stars;
        let performed = attempt.performed_bars.clone();
        match self.phase {
            AdaptivePhase::Inactive => self.start(),
            AdaptivePhase::Assessment => self.on_assessment(&performed, &attempt.summary),
            AdaptivePhase::BarPractice => {
                if performed.len() == 1 {
                    self.on_bar_practice(&performed, &attempt.summary)
                } else {
                    // A whole-selection run during bar practice behaves like
                    // an assessment so the controller stays consistent with
                    // whatever the playback layer actually performed.
                    self.on_assessment(&performed, &attempt.summary)
                }
            }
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

    /// Apply the accuracy decision table to one full-piece assessment.
    ///
    /// Accuracy counts only Perfect and Good judgements; Early, Late and
    /// Missed hits lower it. Exactly 100% with no erroneous extra hits raises
    /// the tempo; 100% with extra hits repeats at the same tempo because the
    /// pass was not clean. Every band below 80% enters bar practice from bar 1
    /// with a percentage reduction of the current session tempo.
    fn on_assessment(&mut self, performed: &[usize], summary: &SessionSummary) -> AdaptiveDecision {
        let verdict = self.assess(performed, summary);
        let accuracy = verdict.accuracy();
        let previous = self.current_bpm;
        if verdict.good == verdict.total {
            if verdict.extras == 0 {
                let next = self.increase(previous);
                self.current_bpm = next;
                let progressed = next > previous + 0.000_001;
                return self.decision(
                    if progressed {
                        AdaptiveAction::IncreaseTempo
                    } else {
                        AdaptiveAction::Repeat
                    },
                    next,
                    self.original_bars.clone(),
                    if progressed {
                        format!("100% accuracy — increasing to {} BPM.", format_bpm(next))
                    } else {
                        format!(
                            "Maximum tempo reached — repeating full piece at {} BPM.",
                            format_bpm(next)
                        )
                    },
                );
            }
            return self.decision(
                AdaptiveAction::Repeat,
                previous,
                self.original_bars.clone(),
                format!(
                    "100% accuracy but extra hits — repeating at {} BPM.",
                    format_bpm(previous)
                ),
            );
        }
        if accuracy >= 80.0 {
            return self.decision(
                AdaptiveAction::Repeat,
                previous,
                self.original_bars.clone(),
                format!(
                    "{:.0}% accuracy — repeating at {} BPM.",
                    accuracy,
                    format_bpm(previous)
                ),
            );
        }
        let percent = if accuracy >= 70.0 {
            5.0
        } else if accuracy >= 60.0 {
            10.0
        } else if accuracy >= 40.0 {
            20.0
        } else {
            30.0
        };
        let (reduced, clamped) = self.reduce_percent(previous, percent);
        self.current_bpm = reduced;
        self.enter_bar_practice();
        self.decision(
            if clamped {
                AdaptiveAction::Repeat
            } else {
                AdaptiveAction::ReduceTempo
            },
            reduced,
            vec![self.original_bars[0]],
            if clamped {
                format!(
                    "{:.0}% accuracy — minimum tempo reached; starting bar practice from bar {} at {} BPM.",
                    accuracy,
                    self.original_bars[0] + 1,
                    format_bpm(reduced)
                )
            } else {
                format!(
                    "{:.0}% accuracy — reducing tempo by {:.0}% to {} BPM; starting bar practice.",
                    accuracy,
                    percent,
                    format_bpm(reduced)
                )
            },
        )
    }

    /// Evaluate one guided bar attempt against the bar-practice pass rule.
    ///
    /// A bar passes when every expected note in it was matched with Perfect,
    /// Good, Early or Late — timing perfection is not required. A missed or
    /// wrong-instrument hit fails the bar. Unattributed extra hits are a
    /// clean-pass concern of full-piece assessment only and never fail a
    /// guided bar.
    fn on_bar_practice(
        &mut self,
        performed: &[usize],
        summary: &SessionSummary,
    ) -> AdaptiveDecision {
        let played = performed[0];
        if let Some(position) = self.original_bars.iter().position(|bar| *bar == played) {
            self.guided_index = position.min(self.original_bars.len() - 1);
        }
        let bar = self.original_bars[self.guided_index];
        let (matched, missed, wrong_instrument) = self.bar_counts(bar, summary);
        let expected = self.expected_per_bar.get(bar).copied().unwrap_or(0);
        if missed == 0 && wrong_instrument == 0 && matched == expected {
            self.failed_streak = 0;
            self.guided_index += 1;
            if let Some(next) = self.original_bars.get(self.guided_index) {
                return self.decision(
                    AdaptiveAction::AdvanceBar,
                    self.current_bpm,
                    vec![*next],
                    format!(
                        "Bar {} passed — moving to bar {} at {} BPM.",
                        bar + 1,
                        next + 1,
                        format_bpm(self.current_bpm)
                    ),
                );
            }
            self.phase = AdaptivePhase::Assessment;
            return self.decision(
                AdaptiveAction::BeginAssessment,
                self.current_bpm,
                self.original_bars.clone(),
                format!(
                    "All bars passed — returning to full-piece assessment at {} BPM.",
                    format_bpm(self.current_bpm)
                ),
            );
        }
        let reason = if missed > 0 {
            "missed note"
        } else {
            "wrong instrument"
        };
        self.failed_streak += 1;
        let failures = self.settings.failures_before_slowdown;
        if self.failed_streak.is_multiple_of(failures) {
            let group = self.failed_streak;
            let reduced = round_bpm(self.current_bpm - self.settings.slowdown_bpm)
                .max(self.min_bpm)
                .min(self.current_bpm);
            // The counter resets after every reduction so the next group of
            // failures needs its own three attempts.
            self.failed_streak = 0;
            if reduced < self.current_bpm - 0.000_001 {
                self.current_bpm = reduced;
                return self.decision(
                    AdaptiveAction::ReduceTempo,
                    reduced,
                    vec![bar],
                    format!(
                        "Bar {}: {} failed attempts — reducing to {} BPM.",
                        bar + 1,
                        group,
                        format_bpm(reduced)
                    ),
                );
            }
            return self.decision(
                AdaptiveAction::Repeat,
                self.current_bpm,
                vec![bar],
                format!(
                    "Minimum tempo reached — repeating bar {} at {} BPM.",
                    bar + 1,
                    format_bpm(self.current_bpm)
                ),
            );
        }
        self.decision(
            AdaptiveAction::Repeat,
            self.current_bpm,
            vec![bar],
            format!(
                "Bar {}: {} — repeating at {} BPM.",
                bar + 1,
                reason,
                format_bpm(self.current_bpm)
            ),
        )
    }

    /// Enter guided bar practice from the first bar with a fresh counter.
    fn enter_bar_practice(&mut self) {
        self.phase = AdaptivePhase::BarPractice;
        self.guided_index = 0;
        self.failed_streak = 0;
    }

    /// Accuracy counts for a whole-piece attempt: Perfect/Good matches,
    /// expected-note misses and erroneous extra hits. Results belonging to
    /// bars outside the performed selection do not count.
    ///
    /// The real scorer emits wrong-instrument hits without an expected id or
    /// beat and records them in the summary's `wrong_instrument` counter.
    /// Like the unattributed extras counter, they occurred inside the
    /// performed attempt, so they count globally and block a clean pass.
    fn assess(&self, performed: &[usize], summary: &SessionSummary) -> AssessmentVerdict {
        let mut good = 0usize;
        let extras = summary.extras + summary.wrong_instrument;
        let total: usize = self
            .original_bars
            .iter()
            .map(|bar| self.expected_per_bar.get(*bar).copied().unwrap_or(0))
            .sum();
        for result in &summary.results {
            let Some(beat) = result.expected_beat else {
                continue;
            };
            if result.expected_id.is_none() {
                continue;
            }
            let bar = (beat / self.bar_beats).floor() as usize;
            if bar >= self.total_bars || !performed.contains(&bar) {
                continue;
            }
            match result.judgement {
                Judgement::Perfect | Judgement::Good => good += 1,
                Judgement::Missed => {}
                _ => {}
            }
        }
        AssessmentVerdict {
            good,
            total,
            extras,
        }
    }

    /// Per-bar (matched, missed, wrong-instrument) counts for bar practice.
    ///
    /// The real scorer emits wrong-instrument hits without an expected id or
    /// beat. A bar-practice attempt covers exactly one bar and its summary
    /// contains only that attempt's events, so every wrong-instrument event
    /// in the summary belongs to the performed bar. The summary's
    /// `wrong_instrument` counter is the authoritative count.
    fn bar_counts(&self, bar: usize, summary: &SessionSummary) -> (usize, usize, usize) {
        let mut matched = 0usize;
        let mut missed = 0usize;
        for result in &summary.results {
            let Some(beat) = result.expected_beat else {
                continue;
            };
            if result.expected_id.is_none() {
                continue;
            }
            if (beat / self.bar_beats).floor() as usize != bar {
                continue;
            }
            match result.judgement {
                Judgement::Perfect | Judgement::Good | Judgement::Early | Judgement::Late => {
                    matched += 1
                }
                Judgement::Missed => missed += 1,
                _ => {}
            }
        }
        (matched, missed, summary.wrong_instrument)
    }

    fn increase(&self, bpm: f64) -> f64 {
        round_bpm(bpm + self.settings.tempo_increase_bpm).min(self.max_bpm)
    }

    /// Reduce `bpm` by `percent`, rounded to the nearest whole BPM step and
    /// clamped to the supported floor. Returns the new tempo plus whether the
    /// reduction was clamped so no actual change was possible.
    fn reduce_percent(&self, bpm: f64, percent: f64) -> (f64, bool) {
        let reduced = (bpm * (1.0 - percent / 100.0)).round().max(self.min_bpm);
        if reduced < bpm - 0.000_001 {
            (reduced, false)
        } else if bpm > self.min_bpm + 0.000_001 {
            // Rounding must never leave the tempo unchanged while a lower
            // supported tempo exists.
            ((bpm - 1.0).max(self.min_bpm), false)
        } else {
            (bpm, true)
        }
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

    /// A wrong-instrument hit exactly as the production scorer emits it: no
    /// expected id or beat, the raw observed timestamps and the offending
    /// instrument. Bar `bar_beats` positions the raw timestamp for ownership
    /// scenarios.
    fn wrong_instrument_hit(bar_beats: f64) -> HitResult {
        HitResult {
            expected_id: None,
            expected_beat: None,
            expected_timestamp_ms: None,
            observed_ms: Some(bar_beats * 1_000.0),
            actual_timestamp_ms: Some(bar_beats * 1_000.0),
            error_ms: None,
            window_ms: 100.0,
            instrument: crate::Instrument::Kick,
            midi_note: Some(36),
            judgement: Judgement::WrongInstrument,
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

    /// A full-piece attempt with `perfect` Perfect notes, `good` Good notes
    /// and `timed` Early/Late notes spread over `counts` expected notes per
    /// bar (bars beyond the data keep their zero notes).
    fn assessment_attempt(
        bars: &[usize],
        bpm: f64,
        counts: &[usize],
        bar_beats: f64,
        perfect: usize,
        good: usize,
        timed: usize,
    ) -> AdaptiveAttempt {
        let mut results = Vec::new();
        let mut perfect_left = perfect;
        let mut good_left = good;
        let mut timed_left = timed;
        for bar in bars {
            for index in 0..counts[*bar] {
                let judgement = if perfect_left > 0 {
                    perfect_left -= 1;
                    Judgement::Perfect
                } else if good_left > 0 {
                    good_left -= 1;
                    Judgement::Good
                } else if timed_left > 0 {
                    timed_left -= 1;
                    Judgement::Late
                } else {
                    Judgement::Missed
                };
                results.push(hit(*bar, index, judgement, bar_beats));
            }
        }
        attempt(bars, bpm, results, 0)
    }

    fn clean_attempt(
        bars: &[usize],
        bpm: f64,
        counts: &[usize],
        bar_beats: f64,
    ) -> AdaptiveAttempt {
        let total: usize = bars.iter().map(|bar| counts[*bar]).sum();
        assessment_attempt(bars, bpm, counts, bar_beats, total, 0, 0)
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
        assert_eq!(settings.min_bpm, 30.0);
        assert_eq!(settings.max_bpm, 250.0);
        assert_eq!(settings.tempo_increase_bpm, 10.0);
        assert_eq!(settings.failures_before_slowdown, 3);
        assert_eq!(settings.slowdown_bpm, 5.0);
        let normalized = AdaptiveSettings {
            min_bpm: 1.0,
            max_bpm: 1000.0,
            tempo_increase_bpm: 50.0,
            failures_before_slowdown: 0,
            slowdown_bpm: 90.0,
        }
        .normalized();
        assert_eq!(normalized.min_bpm, 10.0);
        assert_eq!(normalized.max_bpm, 300.0);
        assert_eq!(normalized.tempo_increase_bpm, 20.0);
        assert_eq!(normalized.failures_before_slowdown, 1);
        assert_eq!(normalized.slowdown_bpm, 30.0);
    }

    #[test]
    fn clean_assessment_increases_bpm_by_ten() {
        let mut controller = make_controller();
        controller.start();
        let decision = controller.observe(&clean_attempt(&[0, 1, 2, 3], 80.0, &counts4(), 4.0));
        assert_eq!(decision.bpm, 90.0);
        assert_eq!(decision.phase, AdaptivePhase::Assessment);
        assert_eq!(decision.action, AdaptiveAction::IncreaseTempo);
        assert_eq!(decision.bars, vec![0, 1, 2, 3]);
        assert_eq!(
            decision.explanation,
            "100% accuracy — increasing to 90 BPM."
        );
        assert!(!decision.completed);
    }

    /// Accuracy boundaries from the decision table at a 100 BPM session:
    /// 39% → 70, 40% → 80, 59% → 80, 60% → 90, 69% → 90, 70% → 95,
    /// 79% → 95, 80% → 100 (repeat), 92% → 100 (repeat), 100% → 110.
    #[test]
    fn accuracy_bands_and_exact_boundaries() {
        // 100 expected notes spread over the four bars.
        let counts = vec![25, 25, 25, 25];
        let cases: &[(usize, f64, AdaptiveAction, f64, AdaptivePhase)] = &[
            (
                100,
                110.0,
                AdaptiveAction::IncreaseTempo,
                110.0,
                AdaptivePhase::Assessment,
            ),
            (
                92,
                100.0,
                AdaptiveAction::Repeat,
                100.0,
                AdaptivePhase::Assessment,
            ),
            (
                80,
                100.0,
                AdaptiveAction::Repeat,
                100.0,
                AdaptivePhase::Assessment,
            ),
            (
                79,
                95.0,
                AdaptiveAction::ReduceTempo,
                95.0,
                AdaptivePhase::BarPractice,
            ),
            (
                70,
                95.0,
                AdaptiveAction::ReduceTempo,
                95.0,
                AdaptivePhase::BarPractice,
            ),
            (
                69,
                90.0,
                AdaptiveAction::ReduceTempo,
                90.0,
                AdaptivePhase::BarPractice,
            ),
            (
                60,
                90.0,
                AdaptiveAction::ReduceTempo,
                90.0,
                AdaptivePhase::BarPractice,
            ),
            (
                59,
                80.0,
                AdaptiveAction::ReduceTempo,
                80.0,
                AdaptivePhase::BarPractice,
            ),
            (
                40,
                80.0,
                AdaptiveAction::ReduceTempo,
                80.0,
                AdaptivePhase::BarPractice,
            ),
            (
                39,
                70.0,
                AdaptiveAction::ReduceTempo,
                70.0,
                AdaptivePhase::BarPractice,
            ),
        ];
        for &(good, _start, action, bpm, phase) in cases {
            let mut controller = AdaptiveController::new(
                AdaptiveSettings::default(),
                100.0,
                vec![0, 1, 2, 3],
                4,
                counts.clone(),
                4.0,
            );
            controller.start();
            let attempt = if good == 100 {
                clean_attempt(&[0, 1, 2, 3], 100.0, &counts, 4.0)
            } else {
                assessment_attempt(&[0, 1, 2, 3], 100.0, &counts, 4.0, good, 0, 0)
            };
            let decision = controller.observe(&attempt);
            assert_eq!(decision.action, action, "good = {good}");
            assert_eq!(decision.bpm, bpm, "good = {good}");
            assert_eq!(decision.phase, phase, "good = {good}");
        }
    }

    #[test]
    fn fractional_accuracy_uses_unrounded_bands() {
        // 2 of 3 notes Perfect = 66.666…% → 10% reduction.
        let mut controller =
            AdaptiveController::new(AdaptiveSettings::default(), 100.0, vec![0], 1, vec![3], 4.0);
        controller.start();
        let decision = controller.observe(&assessment_attempt(&[0], 100.0, &[3], 4.0, 2, 0, 0));
        assert_eq!(decision.bpm, 90.0);
        assert_eq!(decision.phase, AdaptivePhase::BarPractice);
        // 75% = 3 of 4 → 5% reduction, bar practice.
        let mut controller =
            AdaptiveController::new(AdaptiveSettings::default(), 100.0, vec![0], 1, vec![4], 4.0);
        controller.start();
        let decision = controller.observe(&assessment_attempt(&[0], 100.0, &[4], 4.0, 3, 0, 0));
        assert_eq!(decision.bpm, 95.0);
        assert_eq!(
            decision.explanation,
            "75% accuracy — reducing tempo by 5% to 95 BPM; starting bar practice."
        );
    }

    #[test]
    fn early_and_late_do_not_count_towards_accuracy_but_guide_practice_passes_them() {
        // 75% Good/Perfect + 25% Early/Late, no misses: bar practice.
        let mut controller = make_controller();
        controller.start();
        let decision = controller.observe(&assessment_attempt(
            &[0, 1, 2, 3],
            80.0,
            &counts4(),
            4.0,
            12,
            0,
            4,
        ));
        assert_eq!(decision.phase, AdaptivePhase::BarPractice);
        assert_eq!(decision.bpm, 76.0, "5% of 80 = 76");
        // The same hit mix passes a guided bar without a tempo change.
        let decision =
            controller.observe(&assessment_attempt(&[0], 76.0, &counts4(), 4.0, 3, 0, 1));
        assert_eq!(decision.action, AdaptiveAction::AdvanceBar);
        assert_eq!(decision.bpm, 76.0);
        assert_eq!(
            decision.explanation,
            "Bar 1 passed — moving to bar 2 at 76 BPM."
        );
    }

    #[test]
    fn extra_hits_repeat_a_full_assessment_at_the_same_tempo() {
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
        assert_eq!(decision.phase, AdaptivePhase::Assessment);
        assert_eq!(
            decision.explanation,
            "100% accuracy but extra hits — repeating at 90 BPM."
        );
        // A real scorer wrong-instrument hit — no expected id or beat — also
        // blocks the clean pass.
        let results: Vec<HitResult> = (0..4usize)
            .flat_map(|bar| (0..4).map(move |index| hit(bar, index, Judgement::Perfect, 4.0)))
            .chain(std::iter::once(wrong_instrument_hit(0.5)))
            .collect();
        let decision = controller.observe(&attempt(&[0, 1, 2, 3], 90.0, results, 0));
        assert_eq!(decision.action, AdaptiveAction::Repeat);
        assert_eq!(decision.bpm, 90.0);
        assert_eq!(
            decision.explanation,
            "100% accuracy but extra hits — repeating at 90 BPM."
        );
    }

    #[test]
    fn extra_hits_do_not_fail_a_guided_bar() {
        let mut controller = make_controller();
        controller.start();
        controller.observe(&assessment_attempt(
            &[0, 1, 2, 3],
            80.0,
            &counts4(),
            4.0,
            12,
            0,
            4,
        ));
        let results = (0..4)
            .map(|index| hit(0, index, Judgement::Perfect, 4.0))
            .chain(std::iter::once(extra(4.0)))
            .collect();
        let decision = controller.observe(&attempt(&[0], 76.0, results, 1));
        assert_eq!(decision.action, AdaptiveAction::AdvanceBar);
    }

    #[test]
    fn missed_note_fails_a_guided_bar_and_repeats_immediately() {
        let mut controller = make_controller();
        controller.start();
        controller.observe(&assessment_attempt(
            &[0, 1, 2, 3],
            80.0,
            &counts4(),
            4.0,
            12,
            0,
            4,
        ));
        let decision = controller.observe(&failed_attempt(&[0], 0, 76.0, &counts4(), 4.0));
        assert_eq!(decision.action, AdaptiveAction::Repeat);
        assert_eq!(decision.bpm, 76.0);
        assert_eq!(decision.bars, vec![0]);
        assert_eq!(
            decision.explanation,
            "Bar 1: missed note — repeating at 76 BPM."
        );
        // A real scorer wrong-instrument hit during a guided bar attempt does
        // not satisfy expected notes either; the expected snare still matches,
        // but the invalid kick strike fails the bar.
        let results = (0..4usize)
            .map(|index| hit(0, index, Judgement::Perfect, 4.0))
            .chain(std::iter::once(wrong_instrument_hit(0.5)))
            .collect();
        let decision = controller.observe(&attempt(&[0], 76.0, results, 0));
        assert_eq!(decision.action, AdaptiveAction::Repeat);
        assert_eq!(decision.bars, vec![0]);
        assert_eq!(
            decision.explanation,
            "Bar 1: wrong instrument — repeating at 76 BPM."
        );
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
        controller.observe(&assessment_attempt(&[0], 80.0, &[4], 4.0, 0, 0, 4));
        let mut bpm = 56.0; // 30% reduction from 80
        for attempt_number in 1..=3 {
            let decision = controller.observe(&failed_attempt(&[0], 0, bpm, &[4], 4.0));
            if attempt_number < 3 {
                assert_eq!(
                    decision.action,
                    AdaptiveAction::Repeat,
                    "attempt {attempt_number}"
                );
                assert_eq!(decision.bpm, bpm);
            } else {
                assert_eq!(decision.action, AdaptiveAction::ReduceTempo);
                assert_eq!(decision.bpm, bpm - 5.0);
                assert_eq!(
                    decision.explanation,
                    format!(
                        "Bar 1: 3 failed attempts — reducing to {} BPM.",
                        format_bpm(bpm - 5.0)
                    )
                );
            }
            bpm = decision.bpm;
        }
        // A further three failures reduce the tempo again.
        for attempt_number in 1..=3 {
            let decision = controller.observe(&failed_attempt(&[0], 0, bpm, &[4], 4.0));
            if attempt_number < 3 {
                assert_eq!(decision.bpm, bpm);
            } else {
                assert_eq!(decision.bpm, bpm - 5.0);
            }
            bpm = decision.bpm;
        }
        // Passing the bar resets the counter and returns to assessment.
        let pass = controller.observe(&clean_attempt(&[0], bpm, &[4], 4.0));
        assert_eq!(pass.action, AdaptiveAction::BeginAssessment);
        // Fresh session: the counter needs three failures again.
        let mut controller = make_controller();
        controller.start();
        controller.observe(&assessment_attempt(
            &[0, 1, 2, 3],
            80.0,
            &counts4(),
            4.0,
            0,
            0,
            16,
        ));
        let decision = controller.observe(&failed_attempt(&[0], 0, 56.0, &counts4(), 4.0));
        assert_eq!(decision.bpm, 56.0, "fresh counter needs three failures");
        let decision = controller.observe(&failed_attempt(&[0], 0, 56.0, &counts4(), 4.0));
        assert_eq!(decision.bpm, 56.0);
        let decision = controller.observe(&failed_attempt(&[0], 0, 56.0, &counts4(), 4.0));
        assert_eq!(decision.bpm, 51.0);
    }

    #[test]
    fn failures_at_the_supported_minimum_do_not_reduce_further() {
        let mut controller = make_controller();
        controller.start();
        controller.observe(&assessment_attempt(
            &[0, 1, 2, 3],
            80.0,
            &counts4(),
            4.0,
            0,
            0,
            16,
        ));
        let mut bpm = 56.0;
        let mut last = None;
        for _ in 0..21 {
            let decision = controller.observe(&failed_attempt(&[0], 0, bpm, &counts4(), 4.0));
            bpm = decision.bpm;
            assert!(bpm >= 30.0, "bpm {bpm} below supported minimum");
            last = Some(decision);
        }
        assert_eq!(bpm, 30.0);
        // The final reduction attempt was clamped at the floor.
        let decision = last.expect("at least one failure observed");
        assert_eq!(decision.bpm, 30.0);
        assert_eq!(decision.action, AdaptiveAction::Repeat);
        assert_eq!(
            decision.explanation,
            "Minimum tempo reached — repeating bar 1 at 30 BPM."
        );
        // Further failures keep repeating the bar at the floor.
        let decision = controller.observe(&failed_attempt(&[0], 0, bpm, &counts4(), 4.0));
        assert_eq!(decision.bpm, 30.0);
        assert_eq!(decision.action, AdaptiveAction::Repeat);
    }

    #[test]
    fn reductions_carry_forward_and_round_to_whole_bpm() {
        // 69% of 100 notes Perfect → 10% of the current 100 BPM = 90.
        let mut controller = AdaptiveController::new(
            AdaptiveSettings::default(),
            100.0,
            vec![0],
            1,
            vec![100],
            4.0,
        );
        controller.start();
        let decision = controller.observe(&assessment_attempt(&[0], 100.0, &[100], 4.0, 69, 0, 0));
        assert_eq!(decision.bpm, 90.0);
        // Guided failures from 90: three failures → 85, three more → 80.
        let decision = controller.observe(&failed_attempt(&[0], 0, 90.0, &[100], 4.0));
        assert_eq!(decision.bpm, 90.0);
        controller.observe(&failed_attempt(&[0], 0, 90.0, &[100], 4.0));
        let decision = controller.observe(&failed_attempt(&[0], 0, 90.0, &[100], 4.0));
        assert_eq!(decision.bpm, 85.0);
        // Streak reset: three further failures reduce again to 80.
        let decision = controller.observe(&failed_attempt(&[0], 0, 85.0, &[100], 4.0));
        assert_eq!(decision.bpm, 85.0);
        controller.observe(&failed_attempt(&[0], 0, 85.0, &[100], 4.0));
        let decision = controller.observe(&failed_attempt(&[0], 0, 85.0, &[100], 4.0));
        assert_eq!(decision.bpm, 80.0);
    }

    #[test]
    fn percentage_reductions_use_the_current_session_tempo() {
        // 30% of 87 = 60.9 → 61, not 70 (30% of the original 100).
        let mut controller =
            AdaptiveController::new(AdaptiveSettings::default(), 87.0, vec![0], 1, vec![4], 4.0);
        controller.start();
        let decision = controller.observe(&assessment_attempt(&[0], 87.0, &[4], 4.0, 0, 0, 4));
        assert_eq!(decision.bpm, 61.0);
        // Reductions always lower the tempo while above the floor.
        let mut controller =
            AdaptiveController::new(AdaptiveSettings::default(), 31.0, vec![0], 1, vec![4], 4.0);
        controller.start();
        let decision = controller.observe(&assessment_attempt(&[0], 31.0, &[4], 4.0, 0, 0, 4));
        assert_eq!(decision.bpm, 30.0);
        // Already at the floor: no increase on a failure.
        let mut controller =
            AdaptiveController::new(AdaptiveSettings::default(), 30.0, vec![0], 1, vec![4], 4.0);
        controller.start();
        let decision = controller.observe(&assessment_attempt(&[0], 30.0, &[4], 4.0, 0, 0, 4));
        assert_eq!(decision.bpm, 30.0);
        assert_eq!(decision.action, AdaptiveAction::Repeat);
    }

    #[test]
    fn passing_guided_bars_never_increases_tempo() {
        let mut controller = make_controller();
        controller.start();
        controller.observe(&assessment_attempt(
            &[0, 1, 2, 3],
            80.0,
            &counts4(),
            4.0,
            12,
            0,
            4,
        ));
        let decision = controller.observe(&clean_attempt(&[0], 76.0, &counts4(), 4.0));
        assert_eq!(decision.bpm, 76.0, "counter reset on pass");
        let decision = controller.observe(&clean_attempt(&[1], 76.0, &counts4(), 4.0));
        assert_eq!(decision.bpm, 76.0);
        assert_eq!(
            decision.explanation,
            "Bar 2 passed — moving to bar 3 at 76 BPM."
        );
    }

    #[test]
    fn completing_all_bars_returns_to_assessment_and_only_a_clean_pass_speeds_up() {
        let mut controller = make_controller();
        controller.start();
        controller.observe(&assessment_attempt(
            &[0, 1, 2, 3],
            80.0,
            &counts4(),
            4.0,
            12,
            0,
            4,
        ));
        for bar in 0..3usize {
            let decision = controller.observe(&clean_attempt(&[bar], 76.0, &counts4(), 4.0));
            assert_eq!(decision.bpm, 76.0);
        }
        let decision = controller.observe(&clean_attempt(&[3], 76.0, &counts4(), 4.0));
        assert_eq!(decision.action, AdaptiveAction::BeginAssessment);
        assert_eq!(decision.phase, AdaptivePhase::Assessment);
        assert_eq!(decision.bars, vec![0, 1, 2, 3]);
        assert_eq!(
            decision.explanation,
            "All bars passed — returning to full-piece assessment at 76 BPM."
        );
        // A non-clean whole-piece pass does not raise the tempo.
        let decision = controller.observe(&assessment_attempt(
            &[0, 1, 2, 3],
            76.0,
            &counts4(),
            4.0,
            15,
            0,
            1,
        ));
        assert_eq!(decision.bpm, 76.0);
        assert_eq!(decision.action, AdaptiveAction::Repeat);
        // Only a clean uninterrupted pass increases the tempo.
        let decision = controller.observe(&clean_attempt(&[0, 1, 2, 3], 76.0, &counts4(), 4.0));
        assert_eq!(decision.bpm, 86.0);
        assert_eq!(decision.action, AdaptiveAction::IncreaseTempo);
    }

    #[test]
    fn repeated_assessment_attempts_continue_until_manual_stop() {
        let mut controller = make_controller();
        controller.start();
        // Repeated 80–<100% attempts stay in assessment at the same tempo.
        for _ in 0..3 {
            let decision = controller.observe(&assessment_attempt(
                &[0, 1, 2, 3],
                80.0,
                &counts4(),
                4.0,
                13,
                2,
                1,
            ));
            assert_eq!(decision.phase, AdaptivePhase::Assessment);
            assert_eq!(decision.bpm, 80.0);
            assert_eq!(decision.action, AdaptiveAction::Repeat);
            assert_eq!(decision.explanation, "94% accuracy — repeating at 80 BPM.");
        }
        // 100% raises the tempo and training continues without completing.
        let mut bpm = 80.0;
        loop {
            let decision = controller.observe(&clean_attempt(&[0, 1, 2, 3], bpm, &counts4(), 4.0));
            assert!(
                !decision.completed,
                "training must not complete automatically"
            );
            assert_eq!(decision.phase, AdaptivePhase::Assessment);
            bpm = decision.bpm;
            if bpm >= 110.0 {
                break;
            }
        }
        assert_eq!(bpm, 110.0, "training exceeds the original MIDI tempo");
        // At the supported maximum the tempo stays put.
        let mut controller = AdaptiveController::new(
            AdaptiveSettings {
                max_bpm: 110.0,
                ..AdaptiveSettings::default()
            },
            100.0,
            vec![0, 1, 2, 3],
            4,
            counts4(),
            4.0,
        );
        controller.start();
        let decision = controller.observe(&clean_attempt(&[0, 1, 2, 3], 100.0, &counts4(), 4.0));
        assert_eq!(decision.bpm, 110.0);
        let decision = controller.observe(&clean_attempt(&[0, 1, 2, 3], 110.0, &counts4(), 4.0));
        assert_eq!(decision.bpm, 110.0);
        assert_eq!(decision.action, AdaptiveAction::Repeat);
        assert_eq!(
            decision.explanation,
            "Maximum tempo reached — repeating full piece at 110 BPM."
        );
        assert!(!decision.completed);
    }

    #[test]
    fn multi_instrument_and_simultaneous_hits_count_individually() {
        let mut controller = make_controller();
        controller.start();
        controller.observe(&assessment_attempt(
            &[0, 1, 2, 3],
            80.0,
            &counts4(),
            4.0,
            12,
            0,
            4,
        ));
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
        let decision = controller.observe(&attempt(&[0], 76.0, results, 0));
        assert_eq!(decision.action, AdaptiveAction::AdvanceBar);
    }

    #[test]
    fn single_bar_exercise_trains_and_progresses() {
        let mut controller =
            AdaptiveController::new(AdaptiveSettings::default(), 60.0, vec![0], 1, vec![4], 4.0);
        controller.start();
        let decision = controller.observe(&assessment_attempt(&[0], 60.0, &[4], 4.0, 0, 0, 4));
        assert_eq!(decision.bpm, 42.0, "30% of 60 = 42");
        assert_eq!(decision.bars, vec![0]);
        let decision = controller.observe(&clean_attempt(&[0], 42.0, &[4], 4.0));
        assert_eq!(decision.action, AdaptiveAction::BeginAssessment);
        let decision = controller.observe(&clean_attempt(&[0], 42.0, &[4], 4.0));
        assert_eq!(decision.bpm, 52.0);
        let decision = controller.observe(&clean_attempt(&[0], 52.0, &[4], 4.0));
        assert_eq!(decision.bpm, 62.0);
        assert!(!decision.completed);
    }

    #[test]
    fn reset_starts_a_new_assessment() {
        let mut controller = make_controller();
        controller.start();
        controller.observe(&clean_attempt(&[0, 1, 2, 3], 80.0, &counts4(), 4.0));
        assert_eq!(controller.phase(), AdaptivePhase::Assessment);
        controller.reset();
        assert_eq!(controller.phase(), AdaptivePhase::Inactive);
        let decision = controller.start();
        assert_eq!(decision.phase, AdaptivePhase::Assessment);
        assert_eq!(decision.bpm, 80.0);
        assert_eq!(decision.bars, vec![0, 1, 2, 3]);
    }

    #[test]
    fn empty_attempt_starts_bar_practice_safely() {
        let mut controller = make_controller();
        controller.start();
        let decision = controller.observe(&attempt(&[0, 1, 2, 3], 80.0, Vec::new(), 0));
        assert_eq!(decision.phase, AdaptivePhase::BarPractice);
        assert_eq!(decision.bpm, 56.0);
    }

    /// Snare quarter notes in one 4/4 bar at the bar's original piece
    /// position, exactly as the playback layer expands an attempt.
    fn snare_quarters(bar: usize, bar_beats: f64) -> Vec<crate::ExpectedHit> {
        (0..4usize)
            .map(|index| crate::ExpectedHit {
                id: format!("bar-{bar}-note-{index}"),
                tick: 0,
                beat: bar as f64 * bar_beats + index as f64,
                notation_beat: bar as f64 * bar_beats + index as f64,
                raw_duration_ticks: Some(120),
                notation_duration_beats: 1.0,
                instrument: crate::Instrument::Snare,
                articulation: crate::Articulation::Center,
                velocity: 100,
                accent: false,
                grace: false,
                hand: crate::Hand::Unknown,
                channel: 9,
                note: 38,
            })
            .collect()
    }

    fn observed_kit(instrument: crate::Instrument, timestamp_ms: f64) -> crate::ObservedHit {
        crate::ObservedHit {
            timestamp_ms,
            instrument,
            articulation: crate::Articulation::Center,
            velocity: 100,
            source: crate::InputSource::Midi,
            raw_note: None,
            raw_channel: Some(9),
        }
    }

    /// The production scorer summary for one bar attempt where every
    /// expected snare was hit perfectly and an additional wrong kick pad
    /// struck simultaneously with each onset.
    fn wrong_kick_attempt_summary(bar: usize, bar_beats: f64, bpm: f64) -> SessionSummary {
        let expected = snare_quarters(bar, bar_beats);
        let beat_ms = 60_000.0 / bpm;
        let mut observed = Vec::new();
        for index in 0..4usize {
            let onset = (bar as f64 * bar_beats + index as f64) * beat_ms;
            observed.push(observed_kit(crate::Instrument::Snare, onset + 25.0));
            observed.push(observed_kit(crate::Instrument::Kick, onset + 25.0));
        }
        // The playback latency shifts raw timestamps; the scorer calibrates
        // them before classification.
        crate::score_session(&expected, &observed, bpm, 0.0, 25.0)
    }

    #[test]
    fn real_scorer_wrong_instrument_hits_block_a_clean_full_piece_pass() {
        let summary = wrong_kick_attempt_summary(0, 4.0, 60.0);
        assert_eq!(summary.matched, 4, "every expected snare matched");
        assert_eq!(summary.wrong_instrument, 4, "every kick strike was invalid");
        assert_eq!(summary.extras, 0);
        assert_eq!(summary.score, Some(50.0));

        let mut controller =
            AdaptiveController::new(AdaptiveSettings::default(), 60.0, vec![0], 1, vec![4], 4.0);
        controller.start();
        let decision = controller.observe(&AdaptiveAttempt {
            summary,
            performed_bars: vec![0],
            current_bpm: 60.0,
        });
        assert_eq!(decision.phase, AdaptivePhase::Assessment);
        assert_eq!(decision.action, AdaptiveAction::Repeat);
        assert_eq!(decision.bpm, 60.0);
        assert_eq!(
            decision.explanation,
            "100% accuracy but extra hits — repeating at 60 BPM."
        );

        // The identical attempt without the wrong kicks is a genuine clean
        // pass and raises the tempo, so the block above is caused by them.
        let expected = snare_quarters(0, 4.0);
        let observed: Vec<crate::ObservedHit> = (0..4usize)
            .map(|index| observed_kit(crate::Instrument::Snare, index as f64 * 1_000.0))
            .collect();
        let clean = crate::score_session(&expected, &observed, 60.0, 0.0, 0.0);
        assert_eq!(clean.wrong_instrument, 0);
        let decision = controller.observe(&AdaptiveAttempt {
            summary: clean,
            performed_bars: vec![0],
            current_bpm: 60.0,
        });
        assert_eq!(decision.action, AdaptiveAction::IncreaseTempo);
        assert_eq!(decision.bpm, 70.0);
    }

    #[test]
    fn real_scorer_boundary_wrong_instrument_event_still_counts() {
        let expected = snare_quarters(0, 4.0);
        let mut observed = Vec::new();
        for index in 0..4usize {
            let onset = index as f64 * 1_000.0;
            observed.push(observed_kit(crate::Instrument::Snare, onset));
            // Exactly at the match-window edge the scorer still classifies
            // the kick as a wrong-instrument hit.
            observed.push(observed_kit(crate::Instrument::Kick, onset + 100.0));
        }
        let summary = crate::score_session(&expected, &observed, 60.0, 0.0, 0.0);
        assert_eq!(summary.matched, 4);
        assert_eq!(summary.wrong_instrument, 4);

        let mut controller =
            AdaptiveController::new(AdaptiveSettings::default(), 60.0, vec![0], 1, vec![4], 4.0);
        controller.start();
        let decision = controller.observe(&AdaptiveAttempt {
            summary,
            performed_bars: vec![0],
            current_bpm: 60.0,
        });
        assert_eq!(decision.action, AdaptiveAction::Repeat);
    }

    #[test]
    fn real_scorer_wrong_instrument_hits_fail_guided_bars_and_slow_down() {
        // Noncontiguous selection of bars 1 and 3 of a four-bar piece.
        let mut controller = AdaptiveController::new(
            AdaptiveSettings::default(),
            60.0,
            vec![1, 3],
            4,
            vec![4, 4, 4, 4],
            4.0,
        );
        controller.start();
        // A failing whole-selection assessment enters bar practice on the
        // first selected bar.
        let decision =
            controller.observe(&assessment_attempt(&[1, 3], 60.0, &counts4(), 4.0, 0, 0, 8));
        assert_eq!(decision.phase, AdaptivePhase::BarPractice);
        assert_eq!(decision.bars, vec![1]);
        assert_eq!(decision.bpm, 42.0);

        // Real scorer summaries for the guided bar-1 attempt: every expected
        // snare matched, plus four simultaneous wrong kick strikes. Ordinary
        // unattributed extras would not fail a guided bar; wrong-instrument
        // hits always do.
        let summary = wrong_kick_attempt_summary(1, 4.0, 60.0);
        assert_eq!(summary.matched, 4);
        assert_eq!(summary.wrong_instrument, 4);
        let decision = controller.observe(&AdaptiveAttempt {
            summary,
            performed_bars: vec![1],
            current_bpm: 42.0,
        });
        assert_eq!(decision.action, AdaptiveAction::Repeat);
        assert_eq!(decision.bars, vec![1]);
        assert_eq!(decision.bpm, 42.0);
        assert_eq!(
            decision.explanation,
            "Bar 2: wrong instrument — repeating at 42 BPM."
        );

        // Consecutive wrong-instrument failures still trigger the configured
        // slowdown after three attempts.
        for attempt_number in 1..=3usize {
            let decision = controller.observe(&AdaptiveAttempt {
                summary: wrong_kick_attempt_summary(1, 4.0, 60.0),
                performed_bars: vec![1],
                current_bpm: controller.current_bpm(),
            });
            match attempt_number {
                1 => {
                    assert_eq!(decision.action, AdaptiveAction::Repeat);
                    assert_eq!(decision.bpm, 42.0);
                }
                2 => {
                    assert_eq!(decision.action, AdaptiveAction::ReduceTempo);
                    assert_eq!(decision.bpm, 37.0);
                    assert_eq!(
                        decision.explanation,
                        "Bar 2: 3 failed attempts — reducing to 37 BPM."
                    );
                }
                // The counter reset after the reduction, so the next group of
                // failures needs its own three attempts.
                _ => {
                    assert_eq!(decision.action, AdaptiveAction::Repeat);
                    assert_eq!(decision.bpm, 37.0);
                }
            }
        }
    }
}
