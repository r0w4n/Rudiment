//! Typed Coach guidance for one completed attempt.
//!
//! The policy already explains *why* it decided something. This module adds the
//! facts a player needs *next*: what the attempt actually contained, what was
//! missing, the single action that follows, the conditions the successor will
//! run under and the measure that will be re-checked.
//!
//! Everything here is structured. The presentation layer renders these fields;
//! it never parses the policy's English summary, and no field promises that a
//! further pass will be accepted.

use super::observation::{AttemptObservation, AttemptOutcome, MetronomeSupport, NoteTimingOutcome};
use super::policy::{
    LearningPolicyConfig, MetronomeRequest, PracticeIntent, PracticeScope, PrecisionRequest,
    TempoRequest,
};
use super::recurrence::RepeatedTimingTarget;
use super::state::LearningState;
use crate::timing_cue::TimingCue;
use crate::timing_trend::{
    TIMING_TREND_MIN_VOICE_SAMPLES, TIMING_TREND_VOICE_CONFLICT_MS, TimingTrendSnapshot,
    TimingVoice,
};

/// Boundary-only timing advice. It is selected from the already-running
/// confirmed-hit trend after higher-priority repeated-note evidence.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimingBoundaryAdvice {
    /// One supported instrument family has a stable signed placement offset.
    VoicePlacement {
        voice: TimingVoice,
        direction: NoteTimingOutcome,
    },
    /// The existing global live cue is eligible and voices are aligned.
    Global(TimingCue),
}

/// Hits of one timing direction concentrated in one source bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BarHitCount {
    pub bar: usize,
    pub hits: usize,
}

/// Canonical counts of the completed attempt, in the same terms the scorer
/// reports them. `on_time` is Perfect plus Good, never Early or Late.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ObservedCounts {
    pub expected: usize,
    pub on_time: usize,
    pub early: usize,
    pub late: usize,
    pub missed: usize,
    pub extra: usize,
    pub wrong_instrument: usize,
}

impl ObservedCounts {
    pub fn from_canonical(canonical: super::observation::CanonicalAttemptResult) -> Self {
        Self {
            expected: canonical.expected,
            on_time: canonical.perfect + canonical.good,
            early: canonical.early,
            late: canonical.late,
            missed: canonical.missed,
            extra: canonical.extra,
            wrong_instrument: canonical.wrong_instrument,
        }
    }

    /// Required notes that produced any canonical hit result.
    pub fn matched(&self) -> usize {
        self.on_time + self.early + self.late
    }

    /// Hits the scorer received that were not usable matches.
    pub fn unaddressed_hits(&self) -> usize {
        self.extra + self.wrong_instrument
    }
}

/// Why an attempt cannot support a musical conclusion yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MissingPrerequisite {
    /// The selection (or performed bars) contains no required notes.
    NoRequiredNotes,
    /// Required notes exist but no input arrived.
    NoHits,
    /// Input arrived but none of it matched a required note.
    NoAttributableMatches,
    /// Some notes matched, but not enough to describe a trend.
    TooFewMatchedNotes { matched: usize },
}

impl MissingPrerequisite {
    /// Whether this makes the attempt unusable for any difficulty movement.
    ///
    /// The first three cases describe an attempt that produced no attributable
    /// performance at all, so it must never add support, lower tempo or claim
    /// success. A short exercise with one matched note still has a real result
    /// and keeps the ordinary policy; its guidance only asks to check the
    /// note count.
    pub fn blocks_progression(self) -> bool {
        matches!(
            self,
            Self::NoRequiredNotes | Self::NoHits | Self::NoAttributableMatches
        )
    }

    /// The typed recovery action for this missing prerequisite.
    pub fn recovery_action(self) -> GuidanceAction {
        match self {
            Self::NoRequiredNotes => GuidanceAction::ChoosePlayableSelection,
            Self::NoHits => GuidanceAction::RetryAfterInputCheck,
            Self::NoAttributableMatches => GuidanceAction::CheckInstrumentMapping,
            Self::TooFewMatchedNotes { .. } => GuidanceAction::CheckNoteCount,
        }
    }

    /// One factual sentence for the status line.
    pub fn summary(self) -> String {
        match self {
            Self::NoRequiredNotes => {
                "No required notes in this selection: choose a playable bar.".into()
            }
            Self::NoHits => "No hits received: check the kit before retrying.".into(),
            Self::NoAttributableMatches => {
                "Hits received but none matched: check the instrument mapping.".into()
            }
            Self::TooFewMatchedNotes { matched } => {
                format!("{matched} matched note(s): check this bar's note count.")
            }
        }
    }
}

/// Whether the player continues, retests, finishes or must recover first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GuidanceOutcome {
    Continue,
    Retest,
    Finish,
    Recover,
}

/// The single action that follows this attempt.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum GuidanceAction {
    RepeatSame,
    RetryAfterInputCheck,
    ChoosePlayableSelection,
    CheckInstrumentMapping,
    CheckNoteCount,
    AddClick,
    RemoveClick,
    RaiseTempo {
        bpm: f64,
    },
    LowerTempo {
        bpm: f64,
    },
    /// The unassisted check repeated the marked error after the eighth-click
    /// focus; retry the full selection with that click held for the lesson.
    RetryWithEighthClick,
    HoldConditions,
    Finish,
}

/// Conditions the queued successor will run under.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NextConditions {
    pub bpm: f64,
    pub metronome: MetronomeSupport,
    /// Exact click subdivision requested for the queued successor. The coarse
    /// support level cannot distinguish an eighth-note click from sixteenths.
    pub click_subdivision: u8,
    pub scope: PracticeScope,
    pub tolerance_ms: f64,
}

/// A specifically classified audible aid for the next focused pass.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetedClick {
    StraightEighthOffbeats,
}

/// What will be re-checked, and how much evidence is still outstanding.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SuccessMeasure {
    pub min_accuracy_pct: f64,
    pub min_consistent_attempts: u32,
    pub remaining_attempts: u32,
    /// Attempt id at which the next decision is due; `None` when no further
    /// comparable pass is needed for a decision.
    pub next_checkpoint_attempt: Option<u64>,
}

/// A difficulty dimension that changed at this boundary.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConditionChange {
    Tempo,
    Metronome,
    Tolerance,
    MaterialCap,
}

/// The complete, typed guidance for one attempt boundary.
#[derive(Debug, Clone, PartialEq)]
pub struct DecisionGuidance {
    pub outcome: GuidanceOutcome,
    /// False for an aborted or invalid run, which never fabricates a result.
    pub settled: bool,
    pub counts: ObservedCounts,
    pub late_bars: Vec<BarHitCount>,
    pub early_bars: Vec<BarHitCount>,
    pub missing: Option<MissingPrerequisite>,
    pub action: GuidanceAction,
    pub next: NextConditions,
    /// Practice window of the attempt that just completed, so the successor's
    /// window is announced only when it actually differs from this one.
    pub current_tolerance_ms: f64,
    pub success: SuccessMeasure,
    /// Scope to return to after a focused section.
    pub return_scope: PracticeScope,
    pub changed: Vec<ConditionChange>,
    /// The one repeated matched timing error selected across comparable
    /// passes (#677), if any. Presentation renders it; it never parses it.
    pub repeated_timing: Option<RepeatedTimingTarget>,
    /// Lower-priority trend advice. Suppressed whenever a repeated note is
    /// available, and instrument-localised when the live trend has one
    /// defensible voice or conflicting voices.
    pub timing_advice: Option<TimingBoundaryAdvice>,
    /// Optional new lesson; never an instruction to change the current run.
    pub speed_offer: Option<super::CoachSpeedOffer>,
    /// Specific click task selected from settled musical evidence, if any.
    pub targeted_click: Option<TargetedClick>,
    /// The settled result of returning to the original selection after focus.
    pub coach_retest_result: Option<super::CoachRetestResult>,
    /// Coach-specific confidence line. Evidence raises confidence; it never
    /// gates the first useful instruction.
    pub success_note: Option<String>,
}

impl DecisionGuidance {
    /// Assemble the typed guidance from one observation and the decision the
    /// policy made for it. Safety bounds have already been applied to the
    /// requested conditions.
    #[allow(clippy::too_many_arguments)]
    pub fn from_attempt(
        state: &LearningState,
        observation: &AttemptObservation,
        config: &LearningPolicyConfig,
        intent: PracticeIntent,
        scope: PracticeScope,
        tempo: TempoRequest,
        metronome: MetronomeRequest,
        precision: PrecisionRequest,
    ) -> Self {
        let current = observation.conditions;
        let counts = ObservedCounts::from_canonical(observation.canonical);
        let late_bars = observation
            .bars
            .iter()
            .filter(|bar| bar.late > 0)
            .map(|bar| BarHitCount {
                bar: bar.bar,
                hits: bar.late,
            })
            .collect::<Vec<_>>();
        let early_bars = observation
            .bars
            .iter()
            .filter(|bar| bar.early > 0)
            .map(|bar| BarHitCount {
                bar: bar.bar,
                hits: bar.early,
            })
            .collect::<Vec<_>>();
        let settled = observation.outcome == AttemptOutcome::Completed;
        let missing = if settled {
            missing_prerequisite(&counts)
        } else {
            None
        };

        let next = NextConditions {
            bpm: match tempo {
                TempoRequest::Hold => current.bpm,
                TempoRequest::Set(bpm) => bpm,
            },
            metronome: match metronome {
                MetronomeRequest::Hold => current.metronome,
                MetronomeRequest::Set(metronome) => metronome,
            },
            click_subdivision: match metronome {
                MetronomeRequest::Hold => current.click_subdivision,
                MetronomeRequest::Set(MetronomeSupport::Off) => current.click_subdivision,
                MetronomeRequest::Set(MetronomeSupport::Click) => 1,
                MetronomeRequest::Set(MetronomeSupport::Subdivision) => {
                    current.click_subdivision.max(2)
                }
            },
            scope,
            tolerance_ms: match precision {
                PrecisionRequest::Hold => current.practice_tolerance_ms,
                PrecisionRequest::SetToleranceMs(tolerance) => tolerance,
            },
        };

        let mut action = action_for(intent, current.bpm, tempo);
        let mut outcome = outcome_for(intent);
        if !settled {
            action = GuidanceAction::RepeatSame;
            outcome = GuidanceOutcome::Retest;
        } else if let Some(missing) = missing {
            action = action_for_missing(missing);
            outcome = if missing.blocks_progression() {
                GuidanceOutcome::Recover
            } else {
                GuidanceOutcome::Continue
            };
        }

        let summary = state.evidence().comparable_summary(current);
        let remaining_attempts = config
            .acceptance
            .min_attempts
            .saturating_sub(summary.attempts);
        let next_checkpoint_attempt =
            (remaining_attempts > 0).then(|| observation.attempt + u64::from(remaining_attempts));

        Self {
            outcome,
            settled,
            counts,
            late_bars,
            early_bars,
            missing,
            action,
            next,
            current_tolerance_ms: current.practice_tolerance_ms,
            success: SuccessMeasure {
                min_accuracy_pct: config.acceptance.min_accuracy_pct,
                min_consistent_attempts: config.acceptance.min_consistent_attempts,
                remaining_attempts,
                next_checkpoint_attempt,
            },
            return_scope: PracticeScope::FullSelection,
            changed: changed_conditions(state.previous_conditions(), current),
            repeated_timing: super::recurrence::select_repeated_timing_target(
                state.attempts(),
                observation,
            ),
            timing_advice: None,
            speed_offer: None,
            targeted_click: None,
            coach_retest_result: None,
            success_note: None,
        }
    }

    /// Add the current live trend to this settled boundary. The trend is the
    /// same confirmed-hit estimator used by the live cue; no second estimator
    /// or retained per-hit evidence is created here.
    pub fn with_timing_trend(mut self, snapshot: TimingTrendSnapshot, live_cue: TimingCue) -> Self {
        self.timing_advice =
            select_boundary_timing_advice(self.repeated_timing, snapshot, live_cue);
        self
    }

    /// What the attempt actually contained: real counts and the bar where a
    /// timing problem was observed. Never a cause it cannot prove.
    pub fn observation_text(&self) -> String {
        if !self.settled {
            return "This pass was not completed. The last result is unchanged.".into();
        }
        if let Some(missing) = self.missing {
            return match missing {
                MissingPrerequisite::NoRequiredNotes => {
                    "No required notes in this selection.".into()
                }
                MissingPrerequisite::NoHits => format!(
                    "No hits received for {} required notes.",
                    self.counts.expected
                ),
                MissingPrerequisite::NoAttributableMatches => {
                    "Hits received, but none matched the required notes.".into()
                }
                MissingPrerequisite::TooFewMatchedNotes { matched } => format!(
                    "{matched} of {} matched; too few matched notes for a trend.",
                    self.counts.expected
                ),
            };
        }
        let mut text = format!(
            "{} of {} on time.",
            self.counts.on_time, self.counts.expected
        );
        if !self.late_bars.is_empty() {
            text.push(' ');
            text.push_str(&hit_bar_sentence(&self.late_bars, "late"));
        } else if self.counts.late > 0 {
            text.push_str(&format!(" {} late.", count_word(self.counts.late)));
        }
        if !self.early_bars.is_empty() {
            text.push(' ');
            text.push_str(&hit_bar_sentence(&self.early_bars, "early"));
        } else if self.counts.early > 0 {
            text.push_str(&format!(" {} early.", count_word(self.counts.early)));
        }
        if self.counts.missed > 0 {
            text.push_str(&format!(" {} missed.", count_word(self.counts.missed)));
        }
        if self.counts.extra > 0 {
            text.push_str(&format!(
                " {} extra hit{}.",
                count_word(self.counts.extra),
                plural(self.counts.extra)
            ));
        }
        if self.counts.wrong_instrument > 0 {
            text.push_str(&format!(
                " {} on the wrong instrument.",
                count_word(self.counts.wrong_instrument)
            ));
        }
        if let Some(target) = &self.repeated_timing {
            text.push(' ');
            text.push_str(&repeated_timing_sentence(target, self.next.metronome));
        } else if let Some(advice) = self.timing_advice {
            text.push(' ');
            text.push_str(&timing_boundary_sentence(advice, self.next.metronome));
        }
        if !self.changed.is_empty() {
            text.push(' ');
            text.push_str(&changed_sentence(&self.changed, self.next.bpm));
        }
        text
    }

    /// The one action that follows, with the actual scope and tempo. Queued
    /// successors are labelled "Next" so they are never confused with what is
    /// playing now.
    pub fn next_text(&self) -> String {
        if self.targeted_click == Some(TargetedClick::StraightEighthOffbeats) {
            return format!(
                "Next: Count 1 and 2 and. I’ll play the offbeats this time. Play {} at {} with the eighth-note click.",
                scope_text(self.next.scope),
                tempo_word(self.next.bpm),
            );
        }
        match self.action {
            GuidanceAction::RepeatSame => {
                if self.next.metronome == MetronomeSupport::Off {
                    "Try the same run.".into()
                } else if self.counts.late > 0 {
                    "Try the same run and place them with the click.".into()
                } else {
                    "Try the same run with the click.".into()
                }
            }
            GuidanceAction::RetryAfterInputCheck => "Check the kit, then retry.".into(),
            GuidanceAction::ChoosePlayableSelection => {
                "Choose a bar with notes, or edit the selection.".into()
            }
            GuidanceAction::CheckInstrumentMapping => {
                "Check the detected instrument and mapping, then retry.".into()
            }
            GuidanceAction::CheckNoteCount => {
                "Check the note count for this bar, then retry.".into()
            }
            GuidanceAction::AddClick => "Next: play it again with the click.".into(),
            GuidanceAction::RemoveClick => "Next: play it again without the click.".into(),
            GuidanceAction::RaiseTempo { bpm } | GuidanceAction::LowerTempo { bpm } => {
                format!("Next: {} BPM.", tempo_word(bpm))
            }
            GuidanceAction::RetryWithEighthClick => {
                "Next: retry the full selection with an eighth-note click, then check whether the marked note stays on time.".into()
            }
            GuidanceAction::HoldConditions => {
                format!("Next: play it again at {}.", tempo_word(self.next.bpm))
            }
            GuidanceAction::Finish => "This run is finished.".into(),
        }
    }

    /// The concrete conditions of the queued successor: scope, tempo and
    /// whether the click will be audible. It is stated separately from the
    /// action so "Next" can never be mistaken for what was just played.
    ///
    /// A finished lesson queues nothing. A recovery attempt names its target
    /// and the conditions that stay held, rather than pretending a difficulty
    /// successor is waiting.
    pub fn conditions_text(&self) -> String {
        match self.outcome {
            GuidanceOutcome::Finish => String::new(),
            GuidanceOutcome::Recover => {
                let target = match self.missing {
                    Some(MissingPrerequisite::NoRequiredNotes) => "choose a bar with notes",
                    Some(MissingPrerequisite::NoHits) => "check the kit input",
                    Some(MissingPrerequisite::NoAttributableMatches) => {
                        "check the detected instrument and mapping"
                    }
                    _ => "resolve the missing input",
                };
                format!(
                    "Recovery: {target}. The next attempt stays on {} at {} {}.",
                    scope_text(self.next.scope),
                    tempo_word(self.next.bpm),
                    click_phrase(self.next.metronome),
                )
            }
            GuidanceOutcome::Continue | GuidanceOutcome::Retest => {
                let mut text = format!(
                    "Next attempt: {} at {} {}.",
                    scope_text(self.next.scope),
                    tempo_word(self.next.bpm),
                    click_phrase(self.next.metronome),
                );
                if self.next.metronome == MetronomeSupport::Subdivision
                    && self.next.click_subdivision > 2
                {
                    text.push_str(&format!(
                        " Click subdivision: {} notes per beat.",
                        self.next.click_subdivision
                    ));
                }
                // Compare with the attempt just played, not with an earlier
                // pass: only a successor whose window actually differs is worth
                // announcing.
                if (self.next.tolerance_ms - self.current_tolerance_ms).abs() > 1e-9 {
                    text.push_str(&format!(
                        " Practice window: {:.0} ms.",
                        self.next.tolerance_ms
                    ));
                }
                text
            }
        }
    }

    /// What will be re-checked. It states the measure, never a promise that
    /// the next pass will be promoted.
    pub fn success_text(&self) -> String {
        if !self.settled {
            return "No progress is recorded for an incomplete pass.".into();
        }
        if self
            .missing
            .is_some_and(MissingPrerequisite::blocks_progression)
        {
            return "No progress is recorded until this is resolved.".into();
        }
        if let Some(note) = &self.success_note {
            return note.clone();
        }
        match self.outcome {
            GuidanceOutcome::Finish => "Lesson complete.".into(),
            _ if self.success.remaining_attempts == 0 => {
                "Enough comparable evidence is gathered; this pass decides the next step.".into()
            }
            _ => {
                let checkpoint = self
                    .success
                    .next_checkpoint_attempt
                    .map(|attempt| format!(" Next checkpoint: attempt {attempt}."))
                    .unwrap_or_default();
                format!(
                    "{} more comparable pass{} before the next decision; {:.0}% or better is the target.{checkpoint}",
                    self.success.remaining_attempts,
                    plural(self.success.remaining_attempts as usize),
                    self.success.min_accuracy_pct
                )
            }
        }
    }

    /// The compact line the status renderer shows: what happened and what is
    /// next. The success measure stays a separate, quieter line.
    pub fn summary_text(&self) -> String {
        format!("{} {}", self.observation_text(), self.next_text())
    }
}

pub(crate) fn missing_prerequisite(counts: &ObservedCounts) -> Option<MissingPrerequisite> {
    if counts.expected == 0 {
        return Some(MissingPrerequisite::NoRequiredNotes);
    }
    if counts.matched() == 0 {
        return if counts.unaddressed_hits() > 0 {
            Some(MissingPrerequisite::NoAttributableMatches)
        } else {
            Some(MissingPrerequisite::NoHits)
        };
    }
    // One matched note cannot describe a trend, but a fully matched short
    // exercise (for example a single note) is a real result and must not be
    // misclassified as missing input. Only an incomplete match is too few.
    if counts.matched() < 2 && counts.matched() < counts.expected {
        return Some(MissingPrerequisite::TooFewMatchedNotes {
            matched: counts.matched(),
        });
    }
    None
}

fn action_for(intent: PracticeIntent, current_bpm: f64, tempo: TempoRequest) -> GuidanceAction {
    match intent {
        PracticeIntent::Familiarise | PracticeIntent::Repeat | PracticeIntent::Hold => {
            GuidanceAction::RepeatSame
        }
        PracticeIntent::Consolidate => GuidanceAction::HoldConditions,
        PracticeIntent::Advance => match tempo {
            TempoRequest::Set(bpm) => GuidanceAction::RaiseTempo { bpm },
            TempoRequest::Hold => GuidanceAction::HoldConditions,
        },
        PracticeIntent::AddSupport => GuidanceAction::AddClick,
        PracticeIntent::RemoveSupport => GuidanceAction::RemoveClick,
        PracticeIntent::Revisit => match tempo {
            TempoRequest::Set(bpm) if bpm < current_bpm => GuidanceAction::LowerTempo { bpm },
            _ => GuidanceAction::HoldConditions,
        },
        PracticeIntent::Complete => GuidanceAction::Finish,
    }
}

fn outcome_for(intent: PracticeIntent) -> GuidanceOutcome {
    match intent {
        PracticeIntent::Complete => GuidanceOutcome::Finish,
        PracticeIntent::Revisit => GuidanceOutcome::Retest,
        _ => GuidanceOutcome::Continue,
    }
}

fn action_for_missing(missing: MissingPrerequisite) -> GuidanceAction {
    missing.recovery_action()
}

fn changed_conditions(
    previous: Option<super::observation::PracticeConditions>,
    current: super::observation::PracticeConditions,
) -> Vec<ConditionChange> {
    let Some(previous) = previous else {
        return Vec::new();
    };
    let mut changed = Vec::new();
    if (previous.bpm - current.bpm).abs() > 1e-6 {
        changed.push(ConditionChange::Tempo);
    }
    if previous.metronome != current.metronome {
        changed.push(ConditionChange::Metronome);
    }
    if (previous.practice_tolerance_ms - current.practice_tolerance_ms).abs() > 1e-9 {
        changed.push(ConditionChange::Tolerance);
    }
    if (previous.context_cap_ms - current.context_cap_ms).abs() > 1e-9 {
        changed.push(ConditionChange::MaterialCap);
    }
    changed
}

fn changed_sentence(changed: &[ConditionChange], bpm: f64) -> String {
    let labels = changed
        .iter()
        .map(|change| match change {
            ConditionChange::Tempo => format!("tempo is now {}", tempo_word(bpm)),
            ConditionChange::Metronome => "the click changed".to_string(),
            ConditionChange::Tolerance => "the practice window changed".to_string(),
            ConditionChange::MaterialCap => "the material changed".to_string(),
        })
        .collect::<Vec<_>>();
    format!("Conditions changed: {}.", labels.join(", "))
}

fn scope_text(scope: PracticeScope) -> String {
    match scope {
        PracticeScope::FullSelection => "the full selection".to_string(),
        PracticeScope::Section(range) => {
            if range.start == range.end {
                format!("bar {}", range.start + 1)
            } else {
                format!("bars {}\u{2013}{}", range.start + 1, range.end + 1)
            }
        }
    }
}

fn select_boundary_timing_advice(
    repeated_timing: Option<RepeatedTimingTarget>,
    snapshot: TimingTrendSnapshot,
    live_cue: TimingCue,
) -> Option<TimingBoundaryAdvice> {
    if repeated_timing.is_some() {
        return None;
    }

    let supported = TimingVoice::ALL
        .into_iter()
        .filter_map(|voice| {
            let samples = snapshot.voice_sample_count(voice);
            let bias = snapshot.voice_bias(voice);
            (samples >= TIMING_TREND_MIN_VOICE_SAMPLES
                && bias.abs() >= TIMING_TREND_VOICE_CONFLICT_MS)
                .then_some((voice, samples, bias))
        })
        .collect::<Vec<_>>();
    let has_early = supported.iter().any(|(_, _, bias)| *bias < 0.0);
    let has_late = supported.iter().any(|(_, _, bias)| *bias > 0.0);
    let voice_conflict = snapshot.conflicting_voices || (has_early && has_late);

    if !supported.is_empty() {
        if !voice_conflict
            && supported.len() > 1
            && matches!(live_cue, TimingCue::Rushing | TimingCue::Dragging)
        {
            return Some(TimingBoundaryAdvice::Global(live_cue));
        }

        // Resolve a conflicting or single-voice trend by strongest confirmed
        // support, then absolute offset, then stable core instrument order.
        let (voice, _, bias) = supported.into_iter().max_by(|a, b| {
            a.1.cmp(&b.1)
                .then_with(|| a.2.abs().total_cmp(&b.2.abs()))
                .then_with(|| b.0.cmp(&a.0))
        })?;
        return Some(TimingBoundaryAdvice::VoicePlacement {
            voice,
            direction: if bias < 0.0 {
                NoteTimingOutcome::Early
            } else {
                NoteTimingOutcome::Late
            },
        });
    }

    if !voice_conflict && live_cue != TimingCue::Neutral {
        return Some(TimingBoundaryAdvice::Global(live_cue));
    }
    None
}

fn timing_boundary_sentence(advice: TimingBoundaryAdvice, metronome: MetronomeSupport) -> String {
    let placement = super::recurrence::placement_word(metronome);
    match advice {
        TimingBoundaryAdvice::VoicePlacement { voice, direction } => format!(
            "The {} is landing {}. Place it with the {}.",
            voice.label(),
            direction.direction_word(),
            placement,
        ),
        TimingBoundaryAdvice::Global(TimingCue::Rushing) => {
            format!("Overall timing is early. Ease back with the {placement}.")
        }
        TimingBoundaryAdvice::Global(TimingCue::Dragging) => {
            format!("Overall timing is late. Pick up with the {placement}.")
        }
        TimingBoundaryAdvice::Global(TimingCue::Placement) => {
            format!("Overall placement is offset. Match the {placement}.")
        }
        TimingBoundaryAdvice::Global(TimingCue::Neutral) => String::new(),
    }
}

fn click_phrase(metronome: MetronomeSupport) -> &'static str {
    if metronome == MetronomeSupport::Off {
        "without the click"
    } else {
        "with the click"
    }
}

/// The playable instruction for the one repeated matched timing error
/// (#677): the source bar, the expected note, its direction, how often it
/// happened and where to place it. With no audible click it refers to the
/// pulse instead of claiming a click.
fn repeated_timing_sentence(target: &RepeatedTimingTarget, metronome: MetronomeSupport) -> String {
    if target.direction == NoteTimingOutcome::Missed {
        format!(
            "Bar {}: The {} on beat {} was missed {}. Play it on beat {}.",
            target.bar + 1,
            super::recurrence::instrument_label(target.instrument),
            target.beat_label(),
            super::recurrence::times_word(target.observed_count),
            target.beat_label(),
        )
    } else {
        format!(
            "Bar {}: The {} on beat {} landed {} {}. Place it with the {}.",
            target.bar + 1,
            super::recurrence::instrument_label(target.instrument),
            target.beat_label(),
            target.direction.direction_word(),
            super::recurrence::times_word(target.observed_count),
            super::recurrence::placement_word(metronome),
        )
    }
}

fn hit_bar_sentence(bars: &[BarHitCount], direction: &str) -> String {
    let parts = bars
        .iter()
        .map(|entry| {
            format!(
                "{} {direction} in bar {}",
                count_word(entry.hits),
                entry.bar + 1
            )
        })
        .collect::<Vec<_>>();
    let mut sentence = parts.join(" and ");
    if let Some(first) = sentence.get_mut(0..1) {
        first.make_ascii_uppercase();
    }
    sentence.push('.');
    sentence
}

pub(crate) fn count_word(count: usize) -> String {
    match count {
        0 => "no".into(),
        1 => "one".into(),
        2 => "two".into(),
        3 => "three".into(),
        4 => "four".into(),
        5 => "five".into(),
        6 => "six".into(),
        7 => "seven".into(),
        8 => "eight".into(),
        9 => "nine".into(),
        10 => "ten".into(),
        other => other.to_string(),
    }
}

fn plural(count: usize) -> &'static str {
    if count == 1 { "" } else { "s" }
}

fn tempo_word(bpm: f64) -> String {
    if (bpm - bpm.round()).abs() < 0.05 {
        format!("{:.0} BPM", bpm.round())
    } else {
        format!("{bpm:.1} BPM")
    }
}

#[cfg(test)]
mod repeated_timing_tests {
    use super::*;
    use crate::learning::observation::{
        CanonicalAttemptResult, MetronomeSupport, NoteTimingOutcome, NoteTimingRecord,
        PracticeConditions,
    };
    use crate::learning::state::LearningState;

    fn conditions(bpm: f64, metronome: MetronomeSupport) -> PracticeConditions {
        PracticeConditions::new(bpm, metronome, 60.0, 100.0)
    }

    /// A full 16-note pass over bars 0..4 with the given late positions
    /// ((bar, 1-based beat)) and everything else on time.
    fn pass(
        attempt: u64,
        metronome: MetronomeSupport,
        late: &[(usize, f64)],
        early: &[(usize, f64)],
    ) -> AttemptObservation {
        let mut observation = AttemptObservation::new(
            attempt,
            "exercise",
            (0..4).collect(),
            conditions(80.0, metronome),
        );
        let mut records = Vec::new();
        let mut perfect = 0usize;
        let mut late_count = 0usize;
        let mut early_count = 0usize;
        for bar in 0..4 {
            for beat in 1..=4u32 {
                let position = (bar, f64::from(beat));
                let outcome = if late.contains(&position) {
                    late_count += 1;
                    NoteTimingOutcome::Late
                } else if early.contains(&position) {
                    early_count += 1;
                    NoteTimingOutcome::Early
                } else {
                    perfect += 1;
                    NoteTimingOutcome::OnTime
                };
                records.push(NoteTimingRecord {
                    bar,
                    offset_micro_beats: (beat - 1) as i64 * 1_000_000,
                    instrument: crate::Instrument::Snare,
                    outcome,
                    count: 1,
                    authored_order: bar * 4 + beat as usize - 1,
                });
            }
        }
        observation.canonical = CanonicalAttemptResult {
            expected: 16,
            perfect,
            early: early_count,
            late: late_count,
            ..CanonicalAttemptResult::default()
        };
        observation.note_timing = records;
        observation
    }

    fn guidance_for(
        state: &LearningState,
        observation: &AttemptObservation,
        metronome: MetronomeRequest,
    ) -> DecisionGuidance {
        DecisionGuidance::from_attempt(
            state,
            observation,
            &LearningPolicyConfig::default(),
            PracticeIntent::Repeat,
            PracticeScope::FullSelection,
            TempoRequest::Hold,
            metronome,
            PrecisionRequest::Hold,
        )
    }

    #[test]
    fn two_comparable_passes_name_one_repeated_late_snare() {
        let mut state = LearningState::new(8);
        let first = pass(1, MetronomeSupport::Click, &[(2, 3.0), (3, 2.0)], &[]);
        state.record(&first, 0);
        let single = guidance_for(&LearningState::new(8), &first, MetronomeRequest::Hold);
        let second = pass(2, MetronomeSupport::Click, &[(2, 3.0), (3, 2.0)], &[]);
        state.record(&second, 0);
        let guidance = guidance_for(&state, &second, MetronomeRequest::Hold);
        let target = guidance.repeated_timing.expect("a repeated timing target");
        assert_eq!(target.bar, 2);
        assert_eq!(target.direction, NoteTimingOutcome::Late);
        assert_eq!(target.affected_passes, 2);
        // The instruction is text-only downstream of the policy: selecting a
        // target must not change the decision's scope, tempo or metronome.
        assert_eq!(guidance.next, single.next);
        assert_eq!(guidance.action, single.action);
        assert_eq!(guidance.return_scope, single.return_scope);
        assert!(
            guidance
                .observation_text()
                .contains("Bar 3: The snare on beat 3 landed late twice. Place it with the click.")
        );
        // Just one target, even though a second position also recurred.
        assert_eq!(
            guidance.observation_text().matches("landed late").count(),
            1
        );
    }

    #[test]
    fn with_the_click_off_the_instruction_refers_to_the_pulse() {
        let mut state = LearningState::new(8);
        let first = pass(1, MetronomeSupport::Off, &[(2, 3.0)], &[]);
        state.record(&first, 0);
        let second = pass(2, MetronomeSupport::Off, &[(2, 3.0)], &[]);
        state.record(&second, 0);
        let guidance = guidance_for(&state, &second, MetronomeRequest::Hold);
        assert!(
            guidance
                .observation_text()
                .contains("landed late twice. Place it with the pulse.")
        );
        assert!(!guidance.observation_text().contains("click"));
    }

    #[test]
    fn one_pass_is_a_fact_and_names_no_recurrence() {
        let mut state = LearningState::new(8);
        let only = pass(1, MetronomeSupport::Click, &[(2, 3.0)], &[]);
        state.record(&only, 0);
        let guidance = guidance_for(&state, &only, MetronomeRequest::Hold);
        assert!(guidance.repeated_timing.is_none());
        assert!(!guidance.observation_text().contains("landed late twice"));
    }

    #[test]
    fn unusable_input_keeps_the_c04_recovery_and_names_no_recurrence() {
        let mut state = LearningState::new(8);
        let first = pass(1, MetronomeSupport::Click, &[(2, 3.0)], &[]);
        state.record(&first, 0);
        let second = pass(2, MetronomeSupport::Click, &[(2, 3.0)], &[]);
        state.record(&second, 0);
        // A third completed pass under the same conditions that received no
        // hits at all: recovery, not a placement instruction.
        let mut silent = pass(3, MetronomeSupport::Click, &[], &[]);
        silent.canonical = CanonicalAttemptResult {
            expected: 16,
            missed: 16,
            ..CanonicalAttemptResult::default()
        };
        silent.note_timing = Vec::new();
        state.record(&silent, 0);
        let guidance = guidance_for(&state, &silent, MetronomeRequest::Hold);
        assert!(guidance.observation_text().contains("No hits received"));
        assert!(!guidance.observation_text().contains("landed late twice"));
    }

    #[test]
    fn an_unsettled_pass_never_fabricates_a_result() {
        let mut state = LearningState::new(8);
        let first = pass(1, MetronomeSupport::Click, &[(2, 3.0)], &[]);
        state.record(&first, 0);
        let second = pass(2, MetronomeSupport::Click, &[(2, 3.0)], &[]);
        state.record(&second, 0);
        let mut aborted = pass(3, MetronomeSupport::Click, &[(2, 3.0)], &[]);
        aborted.outcome = AttemptOutcome::Aborted;
        let guidance = guidance_for(&state, &aborted, MetronomeRequest::Hold);
        assert_eq!(
            guidance.observation_text(),
            "This pass was not completed. The last result is unchanged."
        );
    }

    fn voice_trend(voices: &[(TimingVoice, u16, f32)], conflict: bool) -> TimingTrendSnapshot {
        let mut snapshot = TimingTrendSnapshot {
            conflicting_voices: conflict,
            ..TimingTrendSnapshot::default()
        };
        for (voice, samples, bias) in voices {
            let index = TimingVoice::ALL
                .iter()
                .position(|candidate| candidate == voice)
                .unwrap();
            snapshot.voice_samples[index] = *samples;
            snapshot.voice_bias_ms[index] = *bias;
        }
        snapshot
    }

    #[test]
    fn isolated_kick_early_trend_is_localised_as_pulse_placement() {
        let snapshot = voice_trend(
            &[(TimingVoice::Kick, 8, -24.0), (TimingVoice::HiHat, 8, 1.0)],
            false,
        );
        let advice = select_boundary_timing_advice(None, snapshot, TimingCue::Rushing).unwrap();
        assert_eq!(
            advice,
            TimingBoundaryAdvice::VoicePlacement {
                voice: TimingVoice::Kick,
                direction: NoteTimingOutcome::Early,
            }
        );
        assert_eq!(
            timing_boundary_sentence(advice, MetronomeSupport::Off),
            "The kick is landing early. Place it with the pulse."
        );
        assert_eq!(
            timing_boundary_sentence(advice, MetronomeSupport::Click),
            "The kick is landing early. Place it with the click."
        );
    }

    #[test]
    fn opposing_supported_voices_suppress_global_speed_and_choose_deterministically() {
        let snapshot = voice_trend(
            &[(TimingVoice::Snare, 6, 22.0), (TimingVoice::Kick, 6, -22.0)],
            true,
        );
        let first = select_boundary_timing_advice(None, snapshot, TimingCue::Neutral);
        let second = select_boundary_timing_advice(None, snapshot, TimingCue::Dragging);
        assert_eq!(first, second);
        assert_eq!(
            first,
            Some(TimingBoundaryAdvice::VoicePlacement {
                voice: TimingVoice::Snare,
                direction: NoteTimingOutcome::Late,
            })
        );
        let sentence = timing_boundary_sentence(first.unwrap(), MetronomeSupport::Click);
        assert!(sentence.contains("snare"));
        assert!(sentence.contains("Place it with the click"));
        assert!(!sentence.contains("Pick up"));
        assert!(!sentence.contains("beat"));
    }

    #[test]
    fn aligned_supported_drift_keeps_the_global_speed_correction() {
        let snapshot = voice_trend(
            &[(TimingVoice::Snare, 6, 24.0), (TimingVoice::Kick, 6, 18.0)],
            false,
        );
        assert_eq!(
            select_boundary_timing_advice(None, snapshot, TimingCue::Dragging),
            Some(TimingBoundaryAdvice::Global(TimingCue::Dragging))
        );
    }

    #[test]
    fn sparse_or_unconfirmed_voice_evidence_does_not_invent_drift() {
        let snapshot = voice_trend(
            &[(TimingVoice::Kick, 2, -40.0), (TimingVoice::HiHat, 8, -4.0)],
            false,
        );
        assert_eq!(
            select_boundary_timing_advice(None, snapshot, TimingCue::Neutral),
            None
        );
    }

    #[test]
    fn repeated_misses_and_late_notes_both_outrank_a_confirmed_global_trend() {
        let snapshot = voice_trend(&[(TimingVoice::Kick, 8, -24.0)], false);
        for direction in [NoteTimingOutcome::Missed, NoteTimingOutcome::Late] {
            let repeated = RepeatedTimingTarget {
                bar: 3,
                offset_micro_beats: 0,
                instrument: crate::Instrument::Kick,
                authored_order: 12,
                direction,
                affected_passes: 2,
                observed_count: 2,
                opportunities: 2,
                comparable_passes: 2,
            };
            assert_eq!(
                select_boundary_timing_advice(Some(repeated), snapshot, TimingCue::Rushing),
                None,
                "{direction:?} recurrence must outrank a confirmed live trend"
            );
        }
    }
}
