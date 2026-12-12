//! Deterministic adaptive-training decision controller.
//!
//! This module deliberately contains no playback or browser concerns. It
//! consumes completed attempt summaries plus the current practice context and
//! returns the next tempo, bar selection and a human-readable explanation. The
//! web application remains responsible for transport orchestration.
//!
//! The training flow (issue #208) is a piece-based practice cycle modelled
//! as explicit session states:
//!
//! 1. **Assessment / Reassessment** — one uninterrupted attempt at the whole
//!    selection at the progression (mastery) tempo. Accuracy is the share of
//!    expected notes judged Perfect or Good; Early, Late and Missed hits do
//!    not count towards it. Only a genuinely clean 100% pass (no erroneous
//!    extra or wrong-instrument hits) raises the progression tempo by the
//!    fixed increase; temporary challenges never grant mastery.
//! 2. **Bar practice** — when an attempt falls below the manageable 80%
//!    standard, the existing percentage reduction table slows the tempo and
//!    bars are practised in order. A bar passes when every expected note was
//!    matched with Perfect, Good, Early or Late; a missed or
//!    wrong-instrument hit fails the bar. Repeated problem bars become the
//!    focus when bar practice re-enters.
//! 3. **Consolidation** — after the bars pass, uninterrupted whole-piece
//!    repetitions at the manageable tempo accumulate roughly thirty seconds
//!    of musical practice (whole repetitions only, at least two for short
//!    pieces / one for long ones, bounded at six). Issue 240 separates
//!    progression readiness from perfect mastery: a completed attempt at
//!    95% accuracy or better with no failed required bar and no
//!    wrong-instrument hit advances the tempo by the fixed increase, capped
//!    at the progression target; 80% to <95% timing-only repeats at the same
//!    tempo; a failed required bar never counts and a recurring one is
//!    remediated; below 80% only genuinely weak bars are remediated. Bar
//!    evaluation still uses the existing mastery criteria (issue 233):
//!    remediation covers only the bars with failed required hits, in
//!    original exercise order, and a single isolated error in an otherwise
//!    intact attempt repeats the repetition instead of forcing bar practice.
//! 4. **Acceleration** — a bounded temporary challenge of up to three
//!    +5 BPM steps while performance stays manageable. Deterioration
//!    (**Deceleration**) returns toward the last manageable tempo in 5 BPM
//!    steps, or immediately after a severe failure, and consolidates again
//!    before retesting.
//! 5. **Reassessment** — retests the whole piece at the progression target
//!    with the updated evidence. The cycle is bounded: repeated attempts in
//!    the 80–<100% band without progress produce a factual plateau
//!    indication instead of looping silently.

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

/// Musical practice time (whole repetitions only) that consolidation normally
/// accumulates before challenging the tempo again.
pub const CONSOLIDATION_TARGET_SECONDS: f64 = 30.0;
/// Minimum whole-piece consolidation repetitions for a short piece.
pub const CONSOLIDATION_MIN_REPS_SHORT: u32 = 2;
/// Minimum whole-piece consolidation repetitions for a long piece.
pub const CONSOLIDATION_MIN_REPS_LONG: u32 = 1;
/// Whole-piece repetitions after which consolidation ends regardless of the
/// accumulated musical time, bounding the phase for fast tempo pieces.
pub const CONSOLIDATION_MAX_REPS: u32 = 6;
/// A piece with at least this many bars counts as long for consolidation.
pub const LONG_PIECE_MIN_BARS: usize = 8;
/// Temporary tempo added per acceleration challenge step.
pub const CHALLENGE_STEP_BPM: f64 = 5.0;
/// Maximum temporary challenge steps before the piece is retested at the
/// progression target instead of pushing higher.
pub const CHALLENGE_MAX_STEPS: u32 = 3;
/// Tempo removed per deceleration step back toward the manageable tempo.
pub const DECELERATION_STEP_BPM: f64 = 5.0;
/// Accuracy drop in percentage points versus the previous comparable
/// full-piece attempt that counts as a substantial decline.
pub const DECLINE_THRESHOLD_POINTS: f64 = 15.0;
/// Accuracy below which a full-piece attempt counts as a severe failure and
/// recovery jumps straight to the last manageable tempo.
pub const SEVERE_ACCURACY_PCT: f64 = 60.0;
/// Whole-piece attempts in the 80–<100% band at the progression tempo after
/// which the cycle stops restarting and assessment continues with a factual
/// plateau indication instead of looping silently.
pub const PLATEAU_MAX_ATTEMPTS: u32 = 3;
/// Qualifying whole-piece consolidation runs between periodic diagnostic
/// reassessments at the original tempo (issue 241). A tunable policy
/// constant of the adaptive engine, deliberately not a user-facing setting:
/// the interval trades evidence of progress against unnecessary repetition.
pub const DIAGNOSTIC_CADENCE_REPS: u32 = 3;
/// Accuracy at or above which a completed whole-piece consolidation
/// repetition demonstrates progression readiness and advances the tempo by
/// the configured increase, capped at the progression target (issue 240).
pub const CONSOLIDATION_ADVANCE_ACCURACY_PCT: f64 = 95.0;
/// Accuracy at or above which recent full-piece performance counts as
/// manageable; below it a consolidation attempt remediates genuinely weak
/// bars instead of accumulating repetitions.
pub const MANAGEABLE_ACCURACY_PCT: f64 = 80.0;
/// Recorded failures on one bar from which a further failure counts as a
/// genuine, recurring weakness rather than an isolated slip (issue 240).
pub const RECURRING_BAR_FAILURES: u32 = 2;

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
///
/// The piece-based practice cycle (issue #208): the session starts with a
/// full-piece assessment at the original tempo. Below the manageable standard
/// the session enters guided bar practice; after the bars pass, whole-piece
/// repetitions consolidate the material at a manageable tempo before a
/// bounded temporary challenge accelerates again. Deterioration decelerates
/// back toward the last manageable tempo. Reassessment retests the whole
/// piece at the progression target with the updated evidence. Only a clean
/// full-piece pass under the fixed standard ever raises the progression
/// tempo; temporary challenges never grant mastery.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AdaptivePhase {
    Inactive,
    /// Uninterrupted whole-piece attempt scored by accuracy.
    Assessment,
    /// Guided bar-by-bar practice.
    BarPractice,
    /// Uninterrupted whole-piece repetitions at a manageable tempo.
    Consolidation,
    /// Bounded temporary tempo challenges above the manageable tempo.
    Acceleration,
    /// Stepped return toward the last manageable tempo after deterioration.
    Deceleration,
    /// Whole-piece retest at the current progression target.
    Reassessment,
    /// Kept for integration compatibility; the training loop never completes
    /// automatically — it continues until the user stops or the supported
    /// maximum tempo is reached.
    Completed,
    /// Periodic diagnostic full-piece attempt at the original session tempo
    /// (issue 241). A measurement against the captured baseline only: it
    /// never gates progression, and a poor result resumes the earned
    /// training tempo unchanged.
    Diagnostic,
}

impl AdaptivePhase {
    pub fn label(self) -> &'static str {
        match self {
            Self::Inactive => "Inactive",
            Self::Assessment => "Assessment",
            Self::BarPractice => "Bar practice",
            Self::Consolidation => "Consolidation",
            Self::Acceleration => "Acceleration",
            Self::Deceleration => "Deceleration",
            Self::Reassessment => "Reassessment",
            Self::Completed => "Completed",
            Self::Diagnostic => "Progress check",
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
    /// Begin or continue whole-piece consolidation repetitions.
    BeginConsolidation,
    /// Retest the whole piece at the current progression target.
    BeginReassessment,
    /// Start a whole-piece attempt at a higher tempo.
    IncreaseTempo,
    /// Begin the periodic diagnostic full-piece attempt at the original
    /// tempo (issue 241).
    BeginDiagnostic,
}

impl AdaptiveAction {
    pub fn label(self) -> &'static str {
        match self {
            Self::Start => "Start",
            Self::Repeat => "Repeat",
            Self::ReduceTempo => "Slow down",
            Self::AdvanceBar => "Next bar",
            Self::BeginAssessment => "Full-piece assessment",
            Self::BeginConsolidation => "Consolidation",
            Self::BeginReassessment => "Reassessment",
            Self::IncreaseTempo => "Speed up",
            Self::BeginDiagnostic => "Progress check",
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
    /// Accuracy (0–100, Perfect/Good over expected notes) of the
    /// just-completed attempt, but only when the attempt covered the whole
    /// selection: guided single-bar attempts have no comparable full-piece
    /// accuracy and report `None`, keeping bar and full-piece figures apart.
    pub attempt_accuracy: Option<f64>,
    /// Tempo the just-completed attempt was performed at — the previous
    /// tempo a transition announcement shows next to the upcoming one.
    pub attempt_bpm: f64,
    /// Improvement of the attempt's accuracy in percentage points versus the
    /// previous full-piece attempt, but only when that reference is
    /// comparable — identical scope, tempo and the same fixed scoring
    /// standard — and the rounded delta is nonzero.
    pub improvement_points: Option<f64>,
    /// Accuracy of the diagnostic baseline when this decision concludes a
    /// diagnostic attempt (issue 241). The announcement pairs it with the
    /// attempt accuracy so both comparable original-tempo scores show;
    /// `None` for every other decision keeps bar, consolidation and
    /// diagnostic comparisons apart.
    pub baseline_accuracy: Option<f64>,
}

/// Accuracy-based decision for one completed full-piece attempt.
struct AssessmentVerdict {
    /// Expected notes judged Perfect or Good.
    good: usize,
    /// Total expected notes across the selection.
    total: usize,
    /// Erroneous extra hits (including wrong-instrument hits).
    extras: usize,
    /// Expected notes that were genuinely absent (Missed). Timing-only
    /// misses (Early/Late) do not count here: they lower accuracy but are
    /// remediated differently from genuinely absent notes.
    missed: usize,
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
    /// The progression (mastery) tempo: the tempo a clean full-piece pass
    /// under the fixed standard advances. Kept separate from the current
    /// practice tempo so temporary challenges never drift the target.
    target_bpm: f64,
    /// The tempo the session started from; reset returns the progression
    /// target here so a fresh session reassesses the original tempo.
    initial_bpm: f64,
    /// The last tempo at which recent full-piece performance was manageable
    /// (at least 80% accuracy without genuine omissions or wrong
    /// instruments). Recovery returns here.
    manageable_bpm: f64,
    /// Effective supported lower bound (never above the original tempo).
    min_bpm: f64,
    /// Effective supported upper bound (never below the original tempo).
    max_bpm: f64,
    current_bpm: f64,
    original_bars: Vec<usize>,
    total_bars: usize,
    expected_per_bar: Vec<usize>,
    bar_beats: f64,
    /// Index into `guided_bars` of the bar guided practice is working on.
    guided_index: usize,
    /// The bars guided practice is currently working through, in score
    /// order. Full guided practice walks the whole selection; targeted
    /// remediation after a failed consolidation attempt walks only the bars
    /// that failed that attempt's mastery criteria (issue 233).
    guided_bars: Vec<usize>,
    /// Consecutive failed attempts on the active bar. Reset on any bar pass.
    failed_streak: u32,
    /// Consecutive failed attempts at the supported minimum tempo. Bounds
    /// the guided loop at the floor instead of repeating one bar forever.
    floor_failed_attempts: u32,
    last_stars: u8,
    /// Whole-piece repetitions completed in the current consolidation.
    consolidation_reps: u32,
    /// Musical seconds accumulated by whole-piece consolidation repetitions.
    consolidation_seconds: f64,
    /// Temporary challenge steps taken in the current acceleration cycle.
    challenge_steps: u32,
    /// Set when the consolidation that just started should end in a
    /// reassessment at the progression target instead of another challenge
    /// (recovery after a failed challenge: consolidate, then retest).
    pending_reassessment: bool,
    /// Accuracy and tempo of the previous comparable full-piece attempt.
    /// Only full-piece attempts are compared with each other; bar practice
    /// and tempo-changing entries clear it so unlike scopes are never
    /// compared. The recorded tempo keeps improvement deltas between unlike
    /// tempos out of the announcement.
    recent_full_accuracy: Option<(f64, f64)>,
    /// Whole-piece attempts in the 80–<100% band at the progression tempo
    /// that produced no tempo progress; bounds the cycle.
    no_progress_attempts: u32,
    /// Failed attempts per source bar across the session; repeated problem
    /// bars become the focus when bar practice re-enters.
    bar_failures: Vec<u32>,
    /// Accuracy of the just-completed full-piece attempt for the transition
    /// announcement; single-bar attempts report `None`.
    last_attempt_accuracy: Option<f64>,
    /// Tempo the just-completed attempt was performed at.
    last_attempt_bpm: f64,
    /// Comparable improvement versus the previous full-piece attempt at the
    /// same tempo, for the transition announcement.
    last_improvement: Option<f64>,
    /// Accuracy of the initial completed full-piece assessment at the
    /// original session tempo (issue 241): the diagnostic baseline. Every
    /// later full-piece attempt happens at progressed tempos and never
    /// overwrites it, and a new session or explicit reset clears it.
    diagnostic_baseline: Option<f64>,
    /// Qualifying consolidation runs since the last diagnostic attempt;
    /// reaching [`DIAGNOSTIC_CADENCE_REPS`] triggers the next one.
    runs_since_diagnostic: u32,
    /// Training state saved before a diagnostic attempt: the earned tempo
    /// and the consolidation progress resume unchanged when the diagnostic
    /// does not justify moving to the original tempo.
    diagnostic_return_bpm: f64,
    diagnostic_return_reps: u32,
    diagnostic_return_seconds: f64,
    /// Baseline of the just-concluded diagnostic attempt, for the
    /// announcement; reset per attempt like the other announcement inputs.
    last_baseline: Option<f64>,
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
        let guided_bars = original_bars.clone();
        Self {
            min_bpm: settings.min_bpm.min(target_bpm),
            max_bpm: settings.max_bpm.max(target_bpm),
            settings,
            phase: AdaptivePhase::Inactive,
            target_bpm,
            initial_bpm: target_bpm,
            manageable_bpm: target_bpm,
            current_bpm: target_bpm,
            original_bars,
            total_bars,
            expected_per_bar,
            bar_beats: bar_beats.max(0.000_001),
            guided_index: 0,
            guided_bars,
            failed_streak: 0,
            floor_failed_attempts: 0,
            last_stars: 0,
            consolidation_reps: 0,
            consolidation_seconds: 0.0,
            challenge_steps: 0,
            pending_reassessment: false,
            recent_full_accuracy: None,
            no_progress_attempts: 0,
            bar_failures: vec![0; total_bars],
            last_attempt_accuracy: None,
            last_attempt_bpm: target_bpm,
            last_improvement: None,
            diagnostic_baseline: None,
            runs_since_diagnostic: 0,
            diagnostic_return_bpm: target_bpm,
            diagnostic_return_reps: 0,
            diagnostic_return_seconds: 0.0,
            last_baseline: None,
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

    /// The last tempo at which recent full-piece performance was manageable.
    pub fn manageable_bpm(&self) -> f64 {
        self.manageable_bpm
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
        self.manageable_bpm = self.target_bpm;
        self.guided_index = 0;
        self.guided_bars = self.original_bars.clone();
        self.failed_streak = 0;
        self.floor_failed_attempts = 0;
        self.bar_failures = vec![0; self.total_bars];
        self.reset_cycle_state();
        self.last_attempt_accuracy = None;
        self.last_improvement = None;
        self.last_attempt_bpm = self.target_bpm;
        // Issue 241: baseline and cadence are scoped to one adaptive
        // session; a fresh session reassesses and captures a new baseline.
        self.diagnostic_baseline = None;
        self.runs_since_diagnostic = 0;
        self.last_baseline = None;
        self.diagnostic_return_bpm = self.initial_bpm;
        self.diagnostic_return_reps = 0;
        self.diagnostic_return_seconds = 0.0;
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
        self.target_bpm = self.initial_bpm;
        self.current_bpm = self.initial_bpm;
        self.manageable_bpm = self.initial_bpm;
        self.guided_index = 0;
        self.guided_bars = self.original_bars.clone();
        self.failed_streak = 0;
        self.floor_failed_attempts = 0;
        self.last_stars = 0;
        self.bar_failures = vec![0; self.total_bars];
        self.last_attempt_accuracy = None;
        self.last_improvement = None;
        self.last_attempt_bpm = self.initial_bpm;
        self.last_baseline = None;
        self.diagnostic_baseline = None;
        self.runs_since_diagnostic = 0;
        self.diagnostic_return_bpm = self.initial_bpm;
        self.diagnostic_return_reps = 0;
        self.diagnostic_return_seconds = 0.0;
        self.reset_cycle_state();
    }

    /// Clear the transient cycle counters (consolidation, challenge,
    /// plateau and comparability bookkeeping).
    fn reset_cycle_state(&mut self) {
        self.consolidation_reps = 0;
        self.consolidation_seconds = 0.0;
        self.challenge_steps = 0;
        self.pending_reassessment = false;
        self.recent_full_accuracy = None;
        self.no_progress_attempts = 0;
    }

    /// Consume one completed attempt and return the next adaptive step.
    pub fn observe(&mut self, attempt: &AdaptiveAttempt) -> AdaptiveDecision {
        let stars = crate::performance_rating(&attempt.summary).stars;
        self.last_stars = stars;
        // Announcement inputs reset per attempt: a single-bar practice
        // attempt never reports a full-piece accuracy or an improvement
        // delta, so bar and full-piece figures are never conflated.
        self.last_attempt_bpm = attempt.current_bpm;
        self.last_attempt_accuracy = None;
        self.last_improvement = None;
        self.last_baseline = None;
        let performed = attempt.performed_bars.clone();
        match self.phase {
            AdaptivePhase::Inactive => self.start(),
            AdaptivePhase::Assessment
            | AdaptivePhase::Reassessment
            | AdaptivePhase::Consolidation
            | AdaptivePhase::Acceleration
            | AdaptivePhase::Deceleration => self.on_full_piece(&performed, &attempt.summary),
            AdaptivePhase::Diagnostic => self.on_diagnostic_result(&performed, &attempt.summary),
            AdaptivePhase::BarPractice => {
                if performed.len() == 1 {
                    self.on_bar_practice(&performed, &attempt.summary)
                } else {
                    // A whole-selection run during bar practice behaves like
                    // a full-piece attempt so the controller stays consistent
                    // with whatever the playback layer actually performed.
                    self.on_full_piece(&performed, &attempt.summary)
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
                attempt_accuracy: None,
                attempt_bpm: self.last_attempt_bpm,
                improvement_points: None,
                baseline_accuracy: None,
            },
        }
    }

    /// Apply the piece-based cycle to one completed full-piece attempt
    /// (assessment, reassessment, consolidation, acceleration or
    /// deceleration phases). Accuracy counts only Perfect and Good
    /// judgements; Early, Late and Missed hits lower it.
    ///
    /// A genuinely clean 100% pass (no erroneous extra or wrong-instrument
    /// hits) raises the progression target, by the fixed increase. A strong
    /// completed consolidation repetition (issue 240) advances the practice
    /// tempo toward that target without raising it. Every other outcome is
    /// handled by the phase it was performed in. The accuracy reduction
    /// table below the manageable standard is unchanged from the previous
    /// algorithm.
    fn on_full_piece(&mut self, performed: &[usize], summary: &SessionSummary) -> AdaptiveDecision {
        let verdict = self.assess(performed, summary);
        let accuracy = verdict.accuracy();
        let previous = self.current_bpm;
        // Only an attempt that covered the whole selection reports a
        // full-piece accuracy to the announcement; unlike scopes never
        // compare.
        let full_scope = performed.len() == self.original_bars.len()
            && self.original_bars.iter().all(|bar| performed.contains(bar));
        if full_scope {
            self.last_attempt_accuracy = Some(accuracy);
            // A comparable reference is the previous full-piece attempt at
            // the same tempo under the same fixed standard; only a delta
            // that rounds to at least a full percentage point is shown.
            self.last_improvement =
                self.recent_full_accuracy
                    .and_then(|(recent_accuracy, recent_bpm)| {
                        if (recent_bpm - previous).abs() <= 0.000_001 {
                            let delta = accuracy - recent_accuracy;
                            (delta.round().abs() >= 1.0).then_some(delta)
                        } else {
                            None
                        }
                    });
            // Issue 241: the first completed full-piece assessment at the
            // original session tempo is the diagnostic baseline. The initial
            // assessment always runs there; later full-piece attempts happen
            // at progressed tempos and are never comparable, so the baseline
            // is captured once and never overwritten.
            if self.diagnostic_baseline.is_none()
                && (previous - self.initial_bpm).abs() <= 0.000_001
            {
                self.diagnostic_baseline = Some(accuracy);
            }
        }
        // Timing-only misses (Early/Late) are not genuine defects: they lower
        // accuracy but are consolidated rather than attributed to absent
        // notes. Genuinely absent notes and wrong-instrument hits are.
        let genuine_defects = verdict.missed > 0 || summary.wrong_instrument > 0;
        // Decline is only compared between comparable full-piece attempts;
        // bar practice clears the reference so unlike scopes never compare.
        let decline = self
            .recent_full_accuracy
            .is_some_and(|(recent, _)| recent - accuracy >= DECLINE_THRESHOLD_POINTS);
        self.recent_full_accuracy = Some((accuracy, previous));

        if verdict.good == verdict.total {
            return self.on_clean_pass(verdict.extras == 0, previous);
        }

        match self.phase {
            AdaptivePhase::Assessment | AdaptivePhase::Reassessment => {
                self.on_standard_assessment(accuracy, previous, genuine_defects)
            }
            AdaptivePhase::Consolidation => {
                self.on_consolidation(accuracy, previous, performed, summary)
            }
            AdaptivePhase::Acceleration => {
                self.on_acceleration(accuracy, previous, decline, genuine_defects)
            }
            AdaptivePhase::Deceleration => {
                self.on_deceleration(accuracy, previous, performed, summary)
            }
            // Defensive fallback for unexpected phase/performance
            // combinations: treat the attempt like a standard assessment.
            AdaptivePhase::Inactive
            | AdaptivePhase::BarPractice
            | AdaptivePhase::Diagnostic
            | AdaptivePhase::Completed => {
                self.on_standard_assessment(accuracy, previous, genuine_defects)
            }
        }
    }

    /// A 100%-accuracy full-piece attempt. A clean pass (no extras and no
    /// wrong-instrument hits) is the only outcome that ever advances the
    /// progression tempo, by the fixed increase. 100% with extra hits
    /// repeats at the same tempo because the pass was not clean.
    fn on_clean_pass(&mut self, clean: bool, previous: f64) -> AdaptiveDecision {
        if !clean {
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
        // A temporary challenge is never mastery: a clean challenge attempt
        // continues the bounded challenge (or retests at the progression
        // target) without touching the progression target.
        if self.phase == AdaptivePhase::Acceleration {
            return self.on_acceleration(100.0, previous, false, false);
        }
        let next = self.increase(previous);
        let progressed = next > previous + 0.000_001;
        // The progression target only ever rises. A clean attempt below an
        // already established target (for example during consolidation at a
        // reduced tempo) advances the practice tempo but must never lower the
        // earned target.
        self.target_bpm = self.target_bpm.max(next);
        self.current_bpm = next;
        self.manageable_bpm = next;
        self.reset_cycle_state();
        self.phase = AdaptivePhase::Assessment;
        self.decision(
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
        )
    }

    /// A full-piece attempt in the assessment or reassessment phase: either
    /// the initial assessment, the periodic retest at the progression
    /// target, or an unexpected whole-selection run.
    fn on_standard_assessment(
        &mut self,
        accuracy: f64,
        previous: f64,
        _genuine_defects: bool,
    ) -> AdaptiveDecision {
        if accuracy < MANAGEABLE_ACCURACY_PCT {
            return self.enter_remediation(accuracy, previous);
        }
        self.no_progress_attempts += 1;
        if self.no_progress_attempts > PLATEAU_MAX_ATTEMPTS {
            // Bounded cycle: rather than looping silently, keep practising
            // the whole piece at the progression tempo with a factual
            // indication until the evidence changes (a clean pass or a drop
            // below the manageable standard).
            return self.decision(
                AdaptiveAction::Repeat,
                previous,
                self.original_bars.clone(),
                format!(
                    "{:.0}% accuracy at {} BPM across {} attempts — no tempo progress yet; continuing at {} BPM.",
                    accuracy,
                    format_bpm(previous),
                    self.no_progress_attempts,
                    format_bpm(previous)
                ),
            );
        }
        self.manageable_bpm = previous;
        self.pending_reassessment = false;
        self.begin_consolidation();
        self.decision(
            AdaptiveAction::BeginConsolidation,
            previous,
            self.original_bars.clone(),
            format!(
                "{:.0}% accuracy at {} BPM — consolidating with whole-piece repetitions.",
                accuracy,
                format_bpm(previous)
            ),
        )
    }

    /// One completed whole-piece consolidation repetition at a manageable
    /// tempo, under the issue 240 progression policy that separates
    /// progression readiness from perfect mastery:
    ///
    /// * accuracy ≥ [`CONSOLIDATION_ADVANCE_ACCURACY_PCT`] — the repetition
    ///   demonstrates readiness: the tempo advances by the configured
    ///   increase, capped at the progression target so the climb back never
    ///   overshoots it. The repetition counts as a completed consolidation
    ///   repetition at the tempo it was performed at; the decision uses the
    ///   unrounded accuracy over all expected notes, never a rounded display
    ///   percentage.
    /// * 80% to <95% — the repetition counts towards the consolidation
    ///   bounds at the same tempo; imperfect bars and erroneous extra hits
    ///   are tolerated (no perfection gate in the repeat path).
    /// * below the manageable standard — genuinely weak bars (failed
    ///   mastery criteria) are remediated with the existing targeted logic
    ///   (issue 233); a single isolated error — one bar, exactly one
    ///   unmatched note, first recorded failure of that bar — repeats the
    ///   repetition at the same tempo instead, so one mistake on a short
    ///   exercise is not punished with bar practice. An attempt without
    ///   attributable bar failures (timing-only misses) decelerates as
    ///   before, and at the supported floor only failed bars are remediated.
    ///
    /// Repeated errors in the same bar accumulate as recorded failures and
    /// identify the genuine difficulty across attempts.
    fn on_consolidation(
        &mut self,
        accuracy: f64,
        previous: f64,
        performed: &[usize],
        summary: &SessionSummary,
    ) -> AdaptiveDecision {
        let (matched, missed) = self.bar_attempt_counts(performed, summary);
        let failed_bars = self.failed_remediation_bars_from(&matched, &missed);
        // The readiness threshold is a pass rule, not an accuracy-only rule:
        // a failed required bar or a wrong-instrument hit is a genuine defect
        // and cannot demonstrate progression readiness, however high the
        // percentage. Timing-only imperfections stay acceptable.
        let defect_free = failed_bars.is_empty() && summary.wrong_instrument == 0;
        if accuracy >= CONSOLIDATION_ADVANCE_ACCURACY_PCT && defect_free {
            let next = round_bpm(previous + self.settings.tempo_increase_bpm).min(self.target_bpm);
            if next > previous + 0.000_001 {
                self.manageable_bpm = previous;
                self.current_bpm = next;
                self.consolidation_reps += 1;
                self.consolidation_seconds +=
                    self.original_bars.len() as f64 * self.bar_beats * 60.0 / previous;
                return self.decision(
                    AdaptiveAction::IncreaseTempo,
                    next,
                    self.original_bars.clone(),
                    format!(
                        "{:.0}% accuracy — increasing to {} BPM.",
                        accuracy,
                        format_bpm(next)
                    ),
                );
            }
            // Already at the progression target: reaching it is not
            // equivalent to earning perfect mastery, so the strong
            // repetition follows the standard consolidation flow below.
        }
        // A single isolated error: one failed bar whose deficit is exactly
        // one unmatched note and whose weakness has not recurred before.
        let isolated = match failed_bars.as_slice() {
            [bar] => {
                let expected = self.expected_per_bar.get(*bar).copied().unwrap_or(0);
                expected.saturating_sub(matched[*bar]) == 1
                    && self.bar_failures.get(*bar).copied().unwrap_or(0) + 1
                        < RECURRING_BAR_FAILURES
            }
            _ => false,
        };
        // Record every attributable bar failure so a repeated weakness in
        // the same bar is recognised as genuine rather than isolated, and
        // so later bar practice can focus the most difficult bar.
        for bar in &failed_bars {
            if let Some(count) = self.bar_failures.get_mut(*bar) {
                *count += 1;
            }
        }
        if accuracy < MANAGEABLE_ACCURACY_PCT {
            if failed_bars.is_empty() {
                let reduced = round_bpm(previous - DECELERATION_STEP_BPM).max(self.min_bpm);
                if reduced < previous - 0.000_001 {
                    self.phase = AdaptivePhase::Deceleration;
                    self.current_bpm = reduced;
                    self.recent_full_accuracy = None;
                    return self.decision(
                        AdaptiveAction::ReduceTempo,
                        reduced,
                        self.original_bars.clone(),
                        format!(
                            "{:.0}% accuracy at {} BPM — reducing to {} BPM.",
                            accuracy,
                            format_bpm(previous),
                            format_bpm(reduced)
                        ),
                    );
                }
                // Supported floor: evaluate this attempt's bars and remediate
                // only the failed ones (issue 233); when every bar already met
                // the criteria no bar is remediated and the whole piece repeats.
                return self
                    .bar_remediation_from_full_piece(performed, summary, accuracy, previous);
            }
            if isolated {
                let bar = failed_bars[0];
                return self.decision(
                    AdaptiveAction::Repeat,
                    previous,
                    self.original_bars.clone(),
                    format!(
                        "{:.0}% accuracy at {} BPM — isolated slip in bar {}; repeating the consolidation repetition.",
                        accuracy,
                        format_bpm(previous),
                        bar + 1
                    ),
                );
            }
            return self.begin_bar_remediation(failed_bars, previous, accuracy);
        }
        // At or above the manageable standard, genuine defects still block
        // progression: a repetition with a failed required bar never counts
        // as progress, so the documented 87.5% consolidation/reassessment
        // cycle cannot restart. A new weakness repeats the repetition; a
        // recurring one is remediated. An unattributable wrong-instrument
        // hit repeats without counting. Timing-only imperfections keep the
        // approved repeat band below.
        if !failed_bars.is_empty() {
            let recurring = failed_bars.iter().any(|bar| {
                self.bar_failures.get(*bar).copied().unwrap_or(0) >= RECURRING_BAR_FAILURES
            });
            if recurring {
                return self.begin_bar_remediation(failed_bars, previous, accuracy);
            }
            return self.decision(
                AdaptiveAction::Repeat,
                previous,
                self.original_bars.clone(),
                format!(
                    "{:.0}% accuracy at {} BPM with a failed required bar — repeating without counting the repetition.",
                    accuracy,
                    format_bpm(previous)
                ),
            );
        }
        if summary.wrong_instrument > 0 {
            return self.decision(
                AdaptiveAction::Repeat,
                previous,
                self.original_bars.clone(),
                format!(
                    "{:.0}% accuracy at {} BPM with a wrong-instrument hit — repeating without counting the repetition.",
                    accuracy,
                    format_bpm(previous)
                ),
            );
        }
        self.manageable_bpm = previous;
        self.consolidation_reps += 1;
        // Musical seconds of one whole-piece repetition at the practice
        // tempo: every performed bar at its length in beats.
        self.consolidation_seconds +=
            self.original_bars.len() as f64 * self.bar_beats * 60.0 / previous;
        // Issue 241: every [`DIAGNOSTIC_CADENCE_REPS`] qualifying
        // consolidation runs below the original tempo, the next attempt is a
        // diagnostic reassessment there instead of another repetition or
        // challenge. A completed diagnostic resets the cadence, and training
        // already at the original tempo never triggers one.
        self.runs_since_diagnostic += 1;
        if self.runs_since_diagnostic >= DIAGNOSTIC_CADENCE_REPS
            && self.diagnostic_baseline.is_some()
            && previous < self.initial_bpm - 0.000_001
        {
            self.runs_since_diagnostic = 0;
            return self.begin_diagnostic();
        }
        let min_reps = if self.total_bars >= LONG_PIECE_MIN_BARS {
            CONSOLIDATION_MIN_REPS_LONG
        } else {
            CONSOLIDATION_MIN_REPS_SHORT
        };
        let enough = self.consolidation_reps >= min_reps
            && (self.consolidation_seconds + 0.000_001 >= CONSOLIDATION_TARGET_SECONDS
                || self.consolidation_reps >= CONSOLIDATION_MAX_REPS);
        if !enough {
            return self.decision(
                AdaptiveAction::Repeat,
                previous,
                self.original_bars.clone(),
                format!(
                    "Consolidation: {} whole-piece repetitions at {} BPM.",
                    self.consolidation_reps,
                    format_bpm(previous)
                ),
            );
        }
        if self.pending_reassessment {
            self.pending_reassessment = false;
            return self.begin_reassessment(previous);
        }
        self.begin_challenge(previous)
    }

    /// A full-piece attempt inside the bounded acceleration challenge. The
    /// challenge continues only while performance stays manageable; any
    /// deterioration returns toward the last manageable tempo.
    fn on_acceleration(
        &mut self,
        accuracy: f64,
        previous: f64,
        decline: bool,
        genuine_defects: bool,
    ) -> AdaptiveDecision {
        let severe = decline || accuracy < SEVERE_ACCURACY_PCT;
        if accuracy < MANAGEABLE_ACCURACY_PCT || severe || genuine_defects {
            return self.recover_from_challenge(accuracy, previous, severe);
        }
        if self.challenge_steps >= CHALLENGE_MAX_STEPS {
            self.current_bpm = self.target_bpm;
            self.phase = AdaptivePhase::Reassessment;
            return self.decision(
                AdaptiveAction::BeginReassessment,
                self.target_bpm,
                self.original_bars.clone(),
                format!(
                    "Challenge cap of {} steps reached — retesting at the {} BPM progression target.",
                    CHALLENGE_MAX_STEPS,
                    format_bpm(self.target_bpm)
                ),
            );
        }
        self.manageable_bpm = previous;
        self.challenge_steps += 1;
        let next = round_bpm(previous + CHALLENGE_STEP_BPM).min(self.max_bpm);
        if next > previous + 0.000_001 {
            self.current_bpm = next;
            self.decision(
                AdaptiveAction::IncreaseTempo,
                next,
                self.original_bars.clone(),
                format!(
                    "{:.0}% accuracy at {} BPM — challenging with {} BPM.",
                    accuracy,
                    format_bpm(previous),
                    format_bpm(next)
                ),
            )
        } else {
            self.current_bpm = self.target_bpm;
            self.phase = AdaptivePhase::Reassessment;
            self.decision(
                AdaptiveAction::BeginReassessment,
                self.target_bpm,
                self.original_bars.clone(),
                format!(
                    "Maximum tempo reached — retesting at the {} BPM progression target.",
                    format_bpm(self.target_bpm)
                ),
            )
        }
    }

    /// A full-piece attempt during deceleration: recovery at or above the
    /// manageable standard returns to consolidation; continued failure steps
    /// down again.
    fn on_deceleration(
        &mut self,
        accuracy: f64,
        previous: f64,
        performed: &[usize],
        summary: &SessionSummary,
    ) -> AdaptiveDecision {
        if accuracy >= MANAGEABLE_ACCURACY_PCT {
            self.manageable_bpm = previous;
            self.begin_consolidation();
            return self.decision(
                AdaptiveAction::BeginConsolidation,
                previous,
                self.original_bars.clone(),
                format!(
                    "{:.0}% accuracy at {} BPM — manageable again; consolidating.",
                    accuracy,
                    format_bpm(previous)
                ),
            );
        }
        let reduced = round_bpm(previous - DECELERATION_STEP_BPM).max(self.min_bpm);
        if reduced < previous - 0.000_001 {
            self.current_bpm = reduced;
            self.decision(
                AdaptiveAction::ReduceTempo,
                reduced,
                self.original_bars.clone(),
                format!(
                    "{:.0}% accuracy at {} BPM — reducing to {} BPM.",
                    accuracy,
                    format_bpm(previous),
                    format_bpm(reduced)
                ),
            )
        } else {
            self.bar_remediation_from_full_piece(performed, summary, accuracy, previous)
        }
    }

    /// End a failed challenge: a severe deterioration returns immediately to
    /// the last manageable tempo to consolidate and then retest; a mild one
    /// steps back 5 BPM toward it.
    fn recover_from_challenge(
        &mut self,
        accuracy: f64,
        previous: f64,
        severe: bool,
    ) -> AdaptiveDecision {
        let manageable = self.manageable_bpm;
        if severe || previous - manageable <= CHALLENGE_STEP_BPM + 0.000_001 {
            self.current_bpm = manageable;
            self.begin_consolidation();
            self.pending_reassessment = true;
            return self.decision(
                AdaptiveAction::BeginConsolidation,
                manageable,
                self.original_bars.clone(),
                format!(
                    "{:.0}% accuracy at {} BPM — returning to the manageable {} BPM to consolidate.",
                    accuracy,
                    format_bpm(previous),
                    format_bpm(manageable)
                ),
            );
        }
        let reduced = round_bpm(previous - DECELERATION_STEP_BPM)
            .max(manageable)
            .max(self.min_bpm);
        self.phase = AdaptivePhase::Deceleration;
        self.current_bpm = reduced;
        self.decision(
            AdaptiveAction::ReduceTempo,
            reduced,
            self.original_bars.clone(),
            format!(
                "{:.0}% accuracy at {} BPM — reducing to {} BPM.",
                accuracy,
                format_bpm(previous),
                format_bpm(reduced)
            ),
        )
    }

    /// Start a temporary acceleration challenge one step above the tempo the
    /// player just consolidated.
    fn begin_challenge(&mut self, from: f64) -> AdaptiveDecision {
        let challenge = round_bpm(from + CHALLENGE_STEP_BPM).min(self.max_bpm);
        if challenge <= from + 0.000_001 {
            // The supported maximum is reached: keep consolidating there.
            self.consolidation_reps = CONSOLIDATION_MAX_REPS;
            return self.decision(
                AdaptiveAction::Repeat,
                from,
                self.original_bars.clone(),
                format!(
                    "Maximum tempo reached — continuing consolidation at {} BPM.",
                    format_bpm(from)
                ),
            );
        }
        self.challenge_steps = 1;
        self.current_bpm = challenge;
        self.phase = AdaptivePhase::Acceleration;
        self.decision(
            AdaptiveAction::IncreaseTempo,
            challenge,
            self.original_bars.clone(),
            format!(
                "Consolidation complete at {} BPM — challenging with {} BPM.",
                format_bpm(from),
                format_bpm(challenge)
            ),
        )
    }

    /// Retest the whole piece at the current progression target.
    fn begin_reassessment(&mut self, from: f64) -> AdaptiveDecision {
        self.current_bpm = self.target_bpm;
        self.phase = AdaptivePhase::Reassessment;
        self.decision(
            AdaptiveAction::BeginReassessment,
            self.target_bpm,
            self.original_bars.clone(),
            format!(
                "Consolidation complete at {} BPM — retesting at the {} BPM progression target.",
                format_bpm(from),
                format_bpm(self.target_bpm)
            ),
        )
    }

    /// Begin the periodic diagnostic full-piece attempt at the original
    /// session tempo (issue 241). The earned training tempo and the
    /// consolidation progress are saved first: the diagnostic is a
    /// measurement against the baseline, never a progression gate, and the
    /// saved state resumes automatically afterwards. No confirmation is
    /// required — the normal configured count-in precedes the attempt.
    fn begin_diagnostic(&mut self) -> AdaptiveDecision {
        self.diagnostic_return_bpm = self.current_bpm;
        self.diagnostic_return_reps = self.consolidation_reps;
        self.diagnostic_return_seconds = self.consolidation_seconds;
        self.phase = AdaptivePhase::Diagnostic;
        self.current_bpm = self.initial_bpm;
        self.decision(
            AdaptiveAction::BeginDiagnostic,
            self.initial_bpm,
            self.original_bars.clone(),
            format!(
                "Let's check your progress at the target tempo: {} BPM.",
                format_bpm(self.initial_bpm)
            ),
        )
    }

    /// One completed diagnostic full-piece attempt at the original tempo
    /// (issue 241). The result is reported against the captured baseline
    /// under the same scoring definition, then the saved training state
    /// resumes automatically: a worse result never reduces the tempo,
    /// remediates a bar, resets the session or loses the earned progress,
    /// and the cadence was already reset when the diagnostic triggered. Only
    /// a result meeting the existing readiness standard — the manageable
    /// 80% — moves training to the original tempo, and only a genuinely
    /// clean pass follows the existing progression policy there.
    fn on_diagnostic_result(
        &mut self,
        performed: &[usize],
        summary: &SessionSummary,
    ) -> AdaptiveDecision {
        let verdict = self.assess(performed, summary);
        let accuracy = verdict.accuracy();
        let diagnostic_bpm = self.initial_bpm;
        let full_scope = performed.len() == self.original_bars.len()
            && self.original_bars.iter().all(|bar| performed.contains(bar));
        if full_scope {
            self.last_attempt_accuracy = Some(accuracy);
            self.last_attempt_bpm = diagnostic_bpm;
            // The comparison baseline is the initial original-tempo
            // assessment: identical scope, tempo and fixed scoring standard.
            // The signed change is reported factually, including no change
            // and deterioration — nothing improvement-shaped is claimed.
            self.last_baseline = self.diagnostic_baseline;
            self.last_improvement = self.diagnostic_baseline.and_then(|baseline| {
                let delta = accuracy - baseline;
                (delta.round().abs() >= 1.0).then_some(delta)
            });
        }
        if full_scope && verdict.good == verdict.total {
            // A clean diagnostic pass at the original tempo follows the
            // existing progression policy; it is earned, never awarded.
            return self.on_clean_pass(verdict.extras == 0, diagnostic_bpm);
        }
        if full_scope && accuracy >= 80.0 {
            // Readiness at the original tempo: the existing manageable
            // standard justifies consolidating there from now on. A
            // non-clean pass never raises the progression tempo.
            self.current_bpm = diagnostic_bpm;
            self.manageable_bpm = diagnostic_bpm;
            self.begin_consolidation();
            return self.decision(
                AdaptiveAction::BeginConsolidation,
                diagnostic_bpm,
                self.original_bars.clone(),
                format!(
                    "{:.0}% accuracy at {} BPM — consolidating at the target tempo.",
                    accuracy,
                    format_bpm(diagnostic_bpm)
                ),
            );
        }
        // Resume the saved training state: the earned tempo and the
        // consolidation progress continue exactly where they left off.
        let return_bpm = self.diagnostic_return_bpm;
        self.current_bpm = return_bpm;
        self.consolidation_reps = self.diagnostic_return_reps;
        self.consolidation_seconds = self.diagnostic_return_seconds;
        self.phase = AdaptivePhase::Consolidation;
        self.decision(
            AdaptiveAction::BeginConsolidation,
            return_bpm,
            self.original_bars.clone(),
            match self.diagnostic_baseline {
                Some(baseline) => format!(
                    "{:.0}% at {} BPM against a {:.0}% baseline — resuming training at {} BPM.",
                    accuracy,
                    format_bpm(diagnostic_bpm),
                    baseline,
                    format_bpm(return_bpm)
                ),
                None => format!("Resuming training at {} BPM.", format_bpm(return_bpm)),
            },
        )
    }

    /// A full-piece attempt below the manageable standard in the assessment
    /// or reassessment phase: apply the existing percentage reduction table
    /// and enter guided bar practice.
    fn enter_remediation(&mut self, accuracy: f64, previous: f64) -> AdaptiveDecision {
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
        self.recent_full_accuracy = None;
        self.no_progress_attempts = 0;
        self.enter_bar_practice();
        // `enter_bar_practice` rotates the queue to start at the focus bar, so
        // the announced bar must come from the rotated queue rather than the
        // unrotated selection (which would always announce bar 0).
        let focus = self.guided_bars[self.guided_index];
        self.decision(
            if clamped {
                AdaptiveAction::Repeat
            } else {
                AdaptiveAction::ReduceTempo
            },
            reduced,
            vec![focus],
            if clamped {
                format!(
                    "{:.0}% accuracy — minimum tempo reached; starting bar practice from bar {} at {} BPM.",
                    accuracy,
                    focus + 1,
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

    /// The floor switch after a failing full-piece attempt that can no
    /// longer slow down (issue 233): build the remediation queue from only
    /// the bars of this attempt that failed the existing mastery criteria.
    /// When every bar already met the criteria — timing-only misses are
    /// consolidated rather than attributed to absent notes — remediation is
    /// skipped entirely and the whole piece repeats at the floor tempo.
    fn bar_remediation_from_full_piece(
        &mut self,
        performed: &[usize],
        summary: &SessionSummary,
        accuracy: f64,
        previous: f64,
    ) -> AdaptiveDecision {
        let failed_bars = self.failed_remediation_bars(performed, summary);
        if failed_bars.is_empty() {
            return self.decision(
                AdaptiveAction::Repeat,
                previous,
                self.original_bars.clone(),
                format!(
                    "Every bar met the practice criteria at the {} BPM minimum — repeating the whole piece.",
                    format_bpm(previous)
                ),
            );
        }
        self.begin_bar_remediation(failed_bars, previous, accuracy)
    }

    /// Begin targeted bar remediation after a completed whole-piece attempt
    /// (issue 233): the queue holds only the bars that failed the attempt's
    /// mastery criteria, in original exercise order, and each selected bar
    /// repeats until it meets the criteria before the next failed bar
    /// follows. Mastering the last queued bar returns to the whole-piece
    /// consolidation flow at the same tempo.
    fn begin_bar_remediation(
        &mut self,
        failed_bars: Vec<usize>,
        bpm: f64,
        accuracy: f64,
    ) -> AdaptiveDecision {
        self.phase = AdaptivePhase::BarPractice;
        self.guided_bars = failed_bars.clone();
        self.guided_index = 0;
        self.failed_streak = 0;
        self.floor_failed_attempts = 0;
        self.no_progress_attempts = 0;
        self.recent_full_accuracy = None;
        // A recovery consolidation after a failed challenge retests at the
        // progression target; bar remediation inside that consolidation must
        // not cancel the promised reassessment, so the flag survives the
        // cycle reset here and is consumed by the renewed consolidation.
        let pending_reassessment = self.pending_reassessment;
        self.reset_cycle_state();
        self.pending_reassessment = pending_reassessment;
        let first = failed_bars[0];
        let listed = failed_bars
            .iter()
            .map(|bar| (bar + 1).to_string())
            .collect::<Vec<_>>()
            .join(", ");
        self.decision(
            AdaptiveAction::Repeat,
            bpm,
            vec![first],
            format!(
                "{:.0}% accuracy at {} BPM — bars {} did not meet the practice criteria; practising them in order before consolidating again.",
                accuracy,
                format_bpm(bpm),
                listed
            ),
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
        if let Some(position) = self.guided_bars.iter().position(|bar| *bar == played) {
            self.guided_index = position.min(self.guided_bars.len() - 1);
        }
        let bar = self.guided_bars[self.guided_index];
        let (matched, missed, wrong_instrument) = self.bar_counts(bar, summary);
        let expected = self.expected_per_bar.get(bar).copied().unwrap_or(0);
        if missed == 0 && wrong_instrument == 0 && matched == expected {
            self.failed_streak = 0;
            self.floor_failed_attempts = 0;
            self.guided_index += 1;
            if let Some(next) = self.guided_bars.get(self.guided_index) {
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
            self.begin_consolidation();
            return self.decision(
                AdaptiveAction::BeginConsolidation,
                self.current_bpm,
                self.original_bars.clone(),
                format!(
                    "All bars passed — consolidating with whole-piece repetitions at {} BPM.",
                    format_bpm(self.current_bpm)
                ),
            );
        }
        let reason = if missed > 0 {
            "missed note"
        } else {
            "wrong instrument"
        };
        if let Some(count) = self.bar_failures.get_mut(bar) {
            *count += 1;
        }
        self.failed_streak += 1;
        if self.current_bpm <= self.min_bpm + 0.000_001 {
            self.floor_failed_attempts += 1;
        } else {
            self.floor_failed_attempts = 0;
        }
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
                self.floor_failed_attempts = 0;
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
            // Bounded recovery at the supported floor: after two full
            // failure groups on one bar there is nothing left to slow down,
            // so the session returns to whole-piece practice at the floor
            // instead of repeating the same bar forever. The learner can
            // still practise continuously; only the trapped loop ends.
            let floor_attempts = self.floor_failed_attempts;
            if floor_attempts >= failures.saturating_mul(2) {
                self.floor_failed_attempts = 0;
                self.begin_consolidation();
                return self.decision(
                    AdaptiveAction::BeginConsolidation,
                    self.current_bpm,
                    self.original_bars.clone(),
                    format!(
                        "Minimum tempo reached after {} failed attempts on bar {} — returning to whole-piece practice at {} BPM.",
                        floor_attempts,
                        bar + 1,
                        format_bpm(self.current_bpm)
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

    /// Enter guided bar practice from a full-piece phase with a fresh
    /// counter, walking the whole selection and focusing the bar with the
    /// most accumulated failures.
    fn enter_bar_practice(&mut self) {
        self.phase = AdaptivePhase::BarPractice;
        // Start at the most difficult bar but wrap around the whole
        // selection: a focus bar late in the piece must not skip the earlier
        // bars, so every selected bar is practised once per pass.
        let focus = self.focus_index();
        self.guided_bars = self.original_bars[focus..]
            .iter()
            .chain(self.original_bars[..focus].iter())
            .copied()
            .collect();
        self.guided_index = 0;
        self.failed_streak = 0;
        self.floor_failed_attempts = 0;
        self.no_progress_attempts = 0;
        self.recent_full_accuracy = None;
        self.reset_cycle_state();
    }

    /// Start a fresh consolidation sequence of whole-piece repetitions at
    /// the current tempo.
    fn begin_consolidation(&mut self) {
        self.phase = AdaptivePhase::Consolidation;
        self.consolidation_reps = 0;
        self.consolidation_seconds = 0.0;
        self.challenge_steps = 0;
    }

    /// Position within `original_bars` of the bar with the most recorded
    /// failures, or the first bar when no failures were recorded yet.
    fn focus_index(&self) -> usize {
        let mut focus = 0usize;
        let mut most_failures = 0u32;
        for (position, &bar) in self.original_bars.iter().enumerate() {
            let failures = self.bar_failures.get(bar).copied().unwrap_or(0);
            if failures > most_failures {
                most_failures = failures;
                focus = position;
            }
        }
        focus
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
        let mut missed = 0usize;
        let extras = summary.extras + summary.wrong_instrument;
        // The denominator is the notes expected in the bars actually played,
        // in performance order, so a subset attempt is never measured against
        // the whole original selection.
        let total: usize = performed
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
            let timeline_bar = (beat / self.bar_beats).floor() as usize;
            if self.performed_bar(performed, timeline_bar).is_none() {
                continue;
            }
            match result.judgement {
                Judgement::Perfect | Judgement::Good => good += 1,
                Judgement::Missed => missed += 1,
                _ => {}
            }
        }
        AssessmentVerdict {
            good,
            total,
            extras,
            missed,
        }
    }

    /// Map a result's timeline bar to the source bar actually performed.
    ///
    /// The playback layer expands the selection onto a contiguous timeline
    /// that starts at the first performed bar, so timeline bar `t` belongs to
    /// `performed[t - first]`. This is the one authoritative mapping for
    /// contiguous, noncontiguous and repeated selections.
    fn performed_bar(&self, performed: &[usize], timeline_bar: usize) -> Option<usize> {
        let first = performed.first().copied()?;
        timeline_bar
            .checked_sub(first)
            .and_then(|position| performed.get(position).copied())
            .filter(|bar| *bar < self.total_bars)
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

    /// Bars of a just-completed whole-piece attempt that did not meet the
    /// existing bar mastery criteria, in original exercise order (issue 233).
    ///
    /// The mastery rule is the guided-bar pass rule: every expected note of
    /// the bar matched with Perfect, Good, Early or Late and no genuinely
    /// missed note. Unattributed extra and wrong-instrument hits are an
    /// attempt-level clean-pass concern: the real scorer emits them without
    /// an expected id or beat, so they cannot belong to an individual bar
    /// here and the existing whole-piece handling (clean-pass block,
    /// repetition repeat, deceleration) covers them.
    ///
    /// The playback layer expands a multi-bar selection onto a contiguous
    /// timeline that starts at the first performed bar, so a result expected
    /// at timeline bar `t` belongs to `performed[t - first]`; the mapping is
    /// exact for contiguous selections and single-bar attempts.
    fn failed_remediation_bars(&self, performed: &[usize], summary: &SessionSummary) -> Vec<usize> {
        let (matched, missed) = self.bar_attempt_counts(performed, summary);
        self.failed_remediation_bars_from(&matched, &missed)
    }

    /// Filter the pre-computed per-bar counts down to the failed bars.
    fn failed_remediation_bars_from(&self, matched: &[usize], missed: &[usize]) -> Vec<usize> {
        self.original_bars
            .iter()
            .copied()
            .filter(|bar| {
                let expected = self.expected_per_bar.get(*bar).copied().unwrap_or(0);
                missed[*bar] > 0 || matched[*bar] < expected
            })
            .collect()
    }

    /// Per-source-bar (matched, missed) counts for a whole-piece attempt,
    /// attributed with the timeline mapping documented on
    /// [`Self::failed_remediation_bars`]: Perfect/Good/Early/Late match a
    /// bar's expected notes, Missed records a genuinely absent note.
    fn bar_attempt_counts(
        &self,
        performed: &[usize],
        summary: &SessionSummary,
    ) -> (Vec<usize>, Vec<usize>) {
        let mut matched = vec![0usize; self.total_bars];
        let mut missed = vec![0usize; self.total_bars];
        for result in &summary.results {
            let Some(beat) = result.expected_beat else {
                continue;
            };
            if result.expected_id.is_none() {
                continue;
            }
            let timeline_bar = (beat / self.bar_beats).floor() as usize;
            let Some(bar) = self.performed_bar(performed, timeline_bar) else {
                continue;
            };
            match result.judgement {
                Judgement::Perfect | Judgement::Good | Judgement::Early | Judgement::Late => {
                    matched[bar] += 1
                }
                Judgement::Missed => missed[bar] += 1,
                _ => {}
            }
        }
        (matched, missed)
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
            attempt_accuracy: self.last_attempt_accuracy,
            attempt_bpm: self.last_attempt_bpm,
            improvement_points: self.last_improvement,
            baseline_accuracy: self.last_baseline,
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

    /// The representative trajectory from the issue: 65% at 80 BPM enters
    /// bar practice at 72, the bars consolidate, a temporary challenge
    /// accelerates, a failing challenge recovers to the manageable tempo and
    /// finally retests at the progression target — never granting mastery.
    #[test]
    fn piece_cycle_trajectory_reduces_consolidates_challenges_recovers_retests() {
        let mut controller = make_controller();
        controller.start();
        // 13 of 16 notes Perfect/Good ≈ 81%? Use 10 of 16 ≈ 63%… keep exact:
        // 10 of 16 = 62.5% → 10% reduction: 80 → 72, bar practice.
        let decision = controller.observe(&assessment_attempt(
            &[0, 1, 2, 3],
            80.0,
            &counts4(),
            4.0,
            10,
            0,
            0,
        ));
        assert_eq!(decision.bpm, 72.0);
        assert_eq!(decision.phase, AdaptivePhase::BarPractice);
        // Passing every bar never raises the tempo and ends in consolidation.
        for bar in 0..3usize {
            let decision = controller.observe(&clean_attempt(&[bar], 72.0, &counts4(), 4.0));
            assert_eq!(decision.bpm, 72.0);
        }
        let decision = controller.observe(&clean_attempt(&[3], 72.0, &counts4(), 4.0));
        assert_eq!(decision.phase, AdaptivePhase::Consolidation);
        assert_eq!(decision.action, AdaptiveAction::BeginConsolidation);
        // Short piece: 16 beats at 72 BPM ≈ 13.3 s per repetition, so the
        // two minimum repetitions do not yet reach the 30-second target.
        let timing_only = |bpm: f64| {
            assessment_attempt(&[0, 1, 2, 3], bpm, &counts4(), 4.0, 15, 0, 1) // 93.75%
        };
        let decision = controller.observe(&timing_only(72.0));
        assert_eq!(decision.action, AdaptiveAction::Repeat, "repetition 1");
        let decision = controller.observe(&timing_only(72.0));
        assert_eq!(decision.action, AdaptiveAction::Repeat, "26.7 s < 30 s");
        // The third qualifying consolidation run triggers the periodic
        // diagnostic at the original tempo (issue 241). A diagnostic result
        // below the manageable standard resumes the saved training state.
        let decision = controller.observe(&timing_only(72.0));
        assert_eq!(decision.phase, AdaptivePhase::Diagnostic);
        assert_eq!(decision.action, AdaptiveAction::BeginDiagnostic);
        assert_eq!(decision.bpm, 80.0);
        let decision = controller.observe(&assessment_attempt(
            &[0, 1, 2, 3],
            80.0,
            &counts4(),
            4.0,
            12,
            0,
            0,
        )); // 75% — below the manageable standard
        assert_eq!(decision.phase, AdaptivePhase::Consolidation);
        assert_eq!(decision.bpm, 72.0, "resume the earned tempo");
        let decision = controller.observe(&timing_only(72.0));
        assert_eq!(decision.phase, AdaptivePhase::Acceleration);
        assert_eq!(decision.bpm, 77.0, "temporary +5 BPM challenge");
        // The challenge deteriorates (75%, a large decline): recover to the
        // last manageable tempo and consolidate, then retest at the target.
        let decision = controller.observe(&assessment_attempt(
            &[0, 1, 2, 3],
            77.0,
            &counts4(),
            4.0,
            12,
            0,
            0,
        ));
        assert_eq!(decision.phase, AdaptivePhase::Consolidation);
        assert_eq!(decision.bpm, 72.0, "recovery to the manageable tempo");
        let decision = controller.observe(&timing_only(72.0));
        assert_eq!(decision.action, AdaptiveAction::Repeat);
        // The second qualifying run of the recovery is the third since the
        // last diagnostic: the periodic diagnostic triggers there, and the
        // retest follows after the saved state resumes.
        let decision = controller.observe(&timing_only(72.0));
        assert_eq!(decision.phase, AdaptivePhase::Diagnostic);
        let decision = controller.observe(&assessment_attempt(
            &[0, 1, 2, 3],
            80.0,
            &counts4(),
            4.0,
            12,
            0,
            0,
        ));
        assert_eq!(decision.phase, AdaptivePhase::Consolidation);
        let decision = controller.observe(&timing_only(72.0));
        assert_eq!(decision.phase, AdaptivePhase::Reassessment);
        assert_eq!(decision.bpm, 80.0, "retest at the progression target");
        assert_eq!(decision.action, AdaptiveAction::BeginReassessment);
        // No spurious mastery happened anywhere in the cycle.
        assert_eq!(controller.target_bpm(), 80.0);
    }

    /// The cycle is bounded: repeated whole-piece attempts in the
    /// 80–<100% band at the progression tempo without a single clean pass
    /// eventually produce a factual plateau indication instead of looping
    /// silently, and never raise the tempo.
    #[test]
    fn bounded_cycle_ends_in_factual_plateau_indication() {
        let mut controller = make_controller();
        controller.start();
        let solid = |bpm: f64| {
            assessment_attempt(&[0, 1, 2, 3], bpm, &counts4(), 4.0, 13, 2, 1) // 93.75%
        };
        let mut plateau = None;
        for _ in 0..40 {
            let bpm = controller.current_bpm();
            let decision = controller.observe(&solid(bpm));
            let plateau_phase = decision.phase == AdaptivePhase::Assessment
                || decision.phase == AdaptivePhase::Reassessment;
            if plateau_phase && decision.explanation.contains("no tempo progress yet") {
                plateau = Some(decision);
                break;
            }
        }
        let decision = plateau.expect("the cycle must plateau with a factual indication");
        assert_eq!(decision.bpm, 80.0);
        assert_eq!(decision.action, AdaptiveAction::Repeat);
        assert_eq!(controller.target_bpm(), 80.0, "no spurious mastery");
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
                AdaptiveAction::BeginConsolidation,
                100.0,
                AdaptivePhase::Consolidation,
            ),
            (
                80,
                100.0,
                AdaptiveAction::BeginConsolidation,
                100.0,
                AdaptivePhase::Consolidation,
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
        // Passing the bar resets the counter and enters consolidation.
        let pass = controller.observe(&clean_attempt(&[0], bpm, &[4], 4.0));
        assert_eq!(pass.action, AdaptiveAction::BeginConsolidation);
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

    /// At the supported minimum tempo the tempo never drops below the floor,
    /// and the guided loop is bounded: after two full failure groups on one
    /// bar the session recovers to whole-piece practice instead of repeating
    /// the same bar forever. The learner can still practise continuously.
    #[test]
    fn minimum_tempo_is_bounded_and_recovers_to_whole_piece_practice() {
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
        let mut recovery = None;
        for _ in 0..40 {
            let decision = controller.observe(&failed_attempt(&[0], 0, bpm, &counts4(), 4.0));
            bpm = decision.bpm;
            assert!(bpm >= 30.0, "bpm {bpm} below supported minimum");
            if decision.action == AdaptiveAction::BeginConsolidation {
                recovery = Some(decision);
                break;
            }
        }
        let decision = recovery.expect("the floor loop must recover after a bound");
        assert_eq!(decision.bpm, 30.0);
        assert_eq!(decision.phase, AdaptivePhase::Consolidation);
        assert_eq!(decision.bars, vec![0, 1, 2, 3]);
        assert!(
            decision
                .explanation
                .contains("Minimum tempo reached after 6 failed attempts on bar 1"),
            "{}",
            decision.explanation
        );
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
        assert_eq!(decision.action, AdaptiveAction::BeginConsolidation);
        assert_eq!(decision.phase, AdaptivePhase::Consolidation);
        assert_eq!(decision.bars, vec![0, 1, 2, 3]);
        assert_eq!(
            decision.explanation,
            "All bars passed — consolidating with whole-piece repetitions at 76 BPM."
        );
        // A non-clean whole-piece repetition does not count as a completed
        // consolidation repetition and never raises the tempo.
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
        // Only a clean uninterrupted pass increases the progression tempo.
        let decision = controller.observe(&clean_attempt(&[0, 1, 2, 3], 76.0, &counts4(), 4.0));
        assert_eq!(decision.bpm, 86.0);
        assert_eq!(decision.action, AdaptiveAction::IncreaseTempo);
    }

    #[test]
    fn repeated_assessment_attempts_continue_until_manual_stop() {
        let mut controller = make_controller();
        controller.start();
        // Repeated 80–<100% attempts each start a bounded consolidation
        // cycle at the same tempo instead of repeating silently.
        for _ in 0..3 {
            let mut controller = make_controller();
            controller.start();
            let decision = controller.observe(&assessment_attempt(
                &[0, 1, 2, 3],
                80.0,
                &counts4(),
                4.0,
                13,
                2,
                1,
            ));
            assert_eq!(decision.phase, AdaptivePhase::Consolidation);
            assert_eq!(decision.bpm, 80.0);
            assert_eq!(decision.action, AdaptiveAction::BeginConsolidation);
            assert_eq!(
                decision.explanation,
                "94% accuracy at 80 BPM — consolidating with whole-piece repetitions."
            );
        }
        // 100% raises the tempo and training continues without completing.
        let mut controller = make_controller();
        controller.start();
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
        assert_eq!(decision.action, AdaptiveAction::BeginConsolidation);
        assert_eq!(decision.phase, AdaptivePhase::Consolidation);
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

    /// A long piece (at least [`LONG_PIECE_MIN_BARS`] bars) reaches the
    /// consolidation bounds with a single whole-piece repetition when that
    /// repetition already spans the musical-time target, and a repetition
    /// below the manageable standard does not count towards it: its weak
    /// bars are remediated first (issues 233 and 240).
    #[test]
    fn long_piece_consolidation_counts_one_clean_repetition() {
        let counts = vec![4; 12];
        let all_bars = (0..12usize).collect::<Vec<usize>>();
        let mut controller = AdaptiveController::new(
            AdaptiveSettings::default(),
            100.0,
            all_bars.clone(),
            12,
            counts.clone(),
            4.0,
        );
        controller.start();
        // 10 of 48 notes ≈ 21% → 30% reduction: 100 → 70, bar practice.
        let decision = controller.observe(&assessment_attempt(
            &all_bars, 100.0, &counts, 4.0, 10, 0, 0,
        ));
        assert_eq!(decision.phase, AdaptivePhase::BarPractice);
        assert_eq!(decision.bpm, 70.0);
        for bar in 0..11usize {
            let decision = controller.observe(&clean_attempt(&[bar], 70.0, &counts, 4.0));
            assert_eq!(decision.bpm, 70.0);
        }
        let decision = controller.observe(&clean_attempt(&[11], 70.0, &counts, 4.0));
        assert_eq!(decision.phase, AdaptivePhase::Consolidation);
        // A consolidation repetition below the manageable standard does not
        // count as a completed consolidation repetition: its genuinely weak
        // bars are remediated (issue 233) before consolidation resumes.
        let defective = assessment_attempt(&all_bars, 70.0, &counts, 4.0, 36, 0, 0); // 36/48 = 75%
        let decision = controller.observe(&defective);
        assert_eq!(decision.phase, AdaptivePhase::BarPractice);
        assert_eq!(decision.bars, vec![9], "the failed bars queue in order");
        assert_eq!(decision.bpm, 70.0);
        // Mastering the last queued bar returns to the whole-piece flow.
        let decision = controller.observe(&clean_attempt(&[11], 70.0, &counts, 4.0));
        assert_eq!(decision.action, AdaptiveAction::BeginConsolidation);
        // One repetition of the 12-bar piece at 70 BPM spans
        // 48 beats · 60/70 ≈ 41 s ≥ the 30-second target, so the single
        // long-piece minimum is enough and the challenge begins. The
        // timing-only repetition is imperfect yet counts (issue 240).
        let timing_only = |bpm: f64| assessment_attempt(&all_bars, bpm, &counts, 4.0, 45, 0, 3); // 93.75%
        let decision = controller.observe(&timing_only(70.0));
        assert_eq!(decision.phase, AdaptivePhase::Acceleration);
        assert_eq!(decision.bpm, 75.0, "one repetition is enough");
        assert_eq!(controller.target_bpm(), 100.0, "no spurious mastery");
    }

    /// A challenge attempt below the severe accuracy threshold is a severe
    /// failure: recovery jumps straight to the last manageable tempo to
    /// consolidate and then retest, without stepping down and without
    /// granting mastery.
    #[test]
    fn severe_challenge_failure_recovers_immediately_to_manageable_tempo() {
        let mut controller = make_controller();
        controller.start();
        // 62.5% at 80 → 72, bar practice; pass the bars and consolidate.
        let decision = controller.observe(&assessment_attempt(
            &[0, 1, 2, 3],
            80.0,
            &counts4(),
            4.0,
            10,
            0,
            0,
        ));
        assert_eq!(decision.bpm, 72.0);
        for bar in 0..3usize {
            controller.observe(&clean_attempt(&[bar], 72.0, &counts4(), 4.0));
        }
        let decision = controller.observe(&clean_attempt(&[3], 72.0, &counts4(), 4.0));
        assert_eq!(decision.phase, AdaptivePhase::Consolidation);
        let timing_only = |bpm: f64| {
            assessment_attempt(&[0, 1, 2, 3], bpm, &counts4(), 4.0, 15, 0, 1) // 93.75%
        };
        for _ in 0..2 {
            let decision = controller.observe(&timing_only(72.0));
            assert_eq!(decision.action, AdaptiveAction::Repeat, "repetition");
        }
        // The third qualifying consolidation run triggers the periodic
        // diagnostic (issue 241); a below-standard result resumes the saved
        // training state and the challenge follows.
        let decision = controller.observe(&timing_only(72.0));
        assert_eq!(decision.phase, AdaptivePhase::Diagnostic);
        assert_eq!(decision.bpm, 80.0);
        let decision = controller.observe(&assessment_attempt(
            &[0, 1, 2, 3],
            80.0,
            &counts4(),
            4.0,
            12,
            0,
            0,
        )); // 75% — below the manageable standard
        assert_eq!(decision.phase, AdaptivePhase::Consolidation);
        assert_eq!(decision.bpm, 72.0);
        let decision = controller.observe(&timing_only(72.0));
        assert_eq!(decision.phase, AdaptivePhase::Acceleration);
        assert_eq!(decision.bpm, 77.0);
        // 9 of 16 = 56.25% < 60: a severe failure — recovery returns
        // immediately to the last manageable tempo instead of stepping down.
        let decision = controller.observe(&assessment_attempt(
            &[0, 1, 2, 3],
            77.0,
            &counts4(),
            4.0,
            9,
            0,
            0,
        ));
        assert_eq!(decision.phase, AdaptivePhase::Consolidation);
        assert_eq!(decision.action, AdaptiveAction::BeginConsolidation);
        assert_eq!(decision.bpm, 72.0);
        assert_eq!(controller.manageable_bpm(), 72.0);
        assert_eq!(controller.target_bpm(), 80.0, "no spurious mastery");
        // The recovery consolidates and then retests at the target. The
        // second qualifying run is the third since the last diagnostic, so
        // the periodic diagnostic triggers there; the pending reassessment
        // survives it and follows afterwards.
        let decision = controller.observe(&timing_only(72.0));
        assert_eq!(decision.action, AdaptiveAction::Repeat, "repetition");
        let decision = controller.observe(&timing_only(72.0));
        assert_eq!(decision.phase, AdaptivePhase::Diagnostic);
        let decision = controller.observe(&assessment_attempt(
            &[0, 1, 2, 3],
            80.0,
            &counts4(),
            4.0,
            12,
            0,
            0,
        ));
        assert_eq!(decision.phase, AdaptivePhase::Consolidation);
        assert_eq!(decision.bpm, 72.0);
        let decision = controller.observe(&timing_only(72.0));
        assert_eq!(decision.phase, AdaptivePhase::Reassessment);
        assert_eq!(decision.bpm, 80.0);
    }

    /// After a severe challenge failure whose recovery consolidation attempt
    /// fails a bar, remediation practises only that bar and the recovery
    /// still ends in the promised reassessment at the progression target —
    /// bar remediation never cancels the pending reassessment.
    #[test]
    fn recovery_consolidation_bar_remediation_preserves_pending_reassessment() {
        let mut controller = make_controller();
        controller.start();
        // 62.5% at 80 → 72, bar practice; pass the bars and consolidate.
        let decision = controller.observe(&assessment_attempt(
            &[0, 1, 2, 3],
            80.0,
            &counts4(),
            4.0,
            10,
            0,
            0,
        ));
        assert_eq!(decision.bpm, 72.0);
        for bar in 0..3usize {
            controller.observe(&clean_attempt(&[bar], 72.0, &counts4(), 4.0));
        }
        let decision = controller.observe(&clean_attempt(&[3], 72.0, &counts4(), 4.0));
        assert_eq!(decision.phase, AdaptivePhase::Consolidation);
        let timing_only = |bpm: f64| {
            assessment_attempt(&[0, 1, 2, 3], bpm, &counts4(), 4.0, 15, 0, 1) // 93.75%
        };
        for _ in 0..2 {
            let decision = controller.observe(&timing_only(72.0));
            assert_eq!(decision.action, AdaptiveAction::Repeat, "repetition");
        }
        // The third qualifying consolidation run triggers the periodic
        // diagnostic (issue 241); a below-standard result resumes the saved
        // training state and the challenge follows.
        let decision = controller.observe(&timing_only(72.0));
        assert_eq!(decision.phase, AdaptivePhase::Diagnostic);
        let decision = controller.observe(&assessment_attempt(
            &[0, 1, 2, 3],
            80.0,
            &counts4(),
            4.0,
            12,
            0,
            0,
        ));
        assert_eq!(decision.phase, AdaptivePhase::Consolidation);
        assert_eq!(decision.bpm, 72.0);
        let decision = controller.observe(&timing_only(72.0));
        assert_eq!(decision.phase, AdaptivePhase::Acceleration);
        assert_eq!(decision.bpm, 77.0);
        // 9 of 16 = 56.25% < 60: a severe failure — recovery returns
        // immediately to the last manageable tempo with a pending
        // reassessment.
        let decision = controller.observe(&assessment_attempt(
            &[0, 1, 2, 3],
            77.0,
            &counts4(),
            4.0,
            9,
            0,
            0,
        ));
        assert_eq!(decision.phase, AdaptivePhase::Consolidation);
        assert_eq!(decision.bpm, 72.0);
        // The recovery consolidation attempt fails bar 3 below the
        // manageable standard (75%): only that bar is remediated, at the
        // same tempo, and the promised reassessment survives (issue 240).
        let results = (0..4usize)
            .flat_map(|bar| {
                (0..4).map(move |index| {
                    let judgement = if bar == 2 {
                        Judgement::Missed
                    } else {
                        Judgement::Perfect
                    };
                    hit(bar, index, judgement, 4.0)
                })
            })
            .collect();
        let decision = controller.observe(&attempt(&[0, 1, 2, 3], 72.0, results, 0));
        assert_eq!(decision.phase, AdaptivePhase::BarPractice);
        assert_eq!(decision.action, AdaptiveAction::Repeat);
        assert_eq!(decision.bars, vec![2]);
        assert_eq!(decision.bpm, 72.0);
        // Bar 3 repeats until it meets the criteria, then consolidation
        // resumes.
        let decision = controller.observe(&failed_attempt(&[2], 2, 72.0, &counts4(), 4.0));
        assert_eq!(decision.action, AdaptiveAction::Repeat);
        assert_eq!(decision.bars, vec![2]);
        let decision = controller.observe(&clean_attempt(&[2], 72.0, &counts4(), 4.0));
        assert_eq!(decision.phase, AdaptivePhase::Consolidation);
        assert_eq!(decision.action, AdaptiveAction::BeginConsolidation);
        // The renewed recovery consolidation still ends in the promised
        // reassessment at the progression target, not another challenge.
        // The second qualifying run is the third since the last diagnostic:
        // the periodic diagnostic triggers there, the pending reassessment
        // survives it and follows afterwards.
        let decision = controller.observe(&timing_only(72.0));
        assert_eq!(decision.action, AdaptiveAction::Repeat, "repetition");
        let decision = controller.observe(&timing_only(72.0));
        assert_eq!(decision.phase, AdaptivePhase::Diagnostic);
        let decision = controller.observe(&assessment_attempt(
            &[0, 1, 2, 3],
            80.0,
            &counts4(),
            4.0,
            12,
            0,
            0,
        ));
        assert_eq!(decision.phase, AdaptivePhase::Consolidation);
        assert_eq!(decision.bpm, 72.0);
        let decision = controller.observe(&timing_only(72.0));
        assert_eq!(decision.phase, AdaptivePhase::Reassessment);
        assert_eq!(decision.bpm, 80.0);
    }

    /// When full guided bar practice enters after a whole-piece assessment,
    /// the guided focus is the bar with the most recorded failures; a
    /// session with no recorded failures starts from the first bar. A
    /// failing consolidation repetition instead remediates only the bars
    /// that failed its own per-bar results (issue 233).
    #[test]
    fn bar_practice_focus_targets_the_most_failed_bar() {
        let mut controller = AdaptiveController::new(
            AdaptiveSettings {
                min_bpm: 51.0,
                ..AdaptiveSettings::default()
            },
            80.0,
            vec![0, 1, 2, 3],
            4,
            counts4(),
            4.0,
        );
        controller.start();
        // A fully missed assessment (0%) reduces by 30%: 80 → 56; with no
        // recorded failures yet the focus is the first bar.
        let decision = controller.observe(&assessment_attempt(
            &[0, 1, 2, 3],
            80.0,
            &counts4(),
            4.0,
            0,
            0,
            16,
        ));
        assert_eq!(decision.phase, AdaptivePhase::BarPractice);
        assert_eq!(decision.bars, vec![0]);
        assert_eq!(decision.bpm, 56.0);
        // Six failed attempts on bar 2 accumulate the most failures for it;
        // the first group of three also slows 56 → 51 (the configured floor).
        for attempt_number in 1..=6 {
            let decision = controller.observe(&failed_attempt(
                &[1],
                1,
                controller.current_bpm(),
                &counts4(),
                4.0,
            ));
            assert_eq!(decision.bars, vec![1]);
            if attempt_number == 3 {
                assert_eq!(decision.bpm, 51.0);
            }
        }
        // Passing every bar consolidates at the floor tempo.
        for bar in 0..3usize {
            controller.observe(&clean_attempt(&[bar], 51.0, &counts4(), 4.0));
        }
        let decision = controller.observe(&clean_attempt(&[3], 51.0, &counts4(), 4.0));
        assert_eq!(decision.phase, AdaptivePhase::Consolidation);
        // A whole-piece repetition below the manageable standard at the
        // floor tempo no longer re-enters bar practice over the whole
        // selection (issues 233 and 240): the bars of the attempt are
        // evaluated individually and only the genuinely weak ones are
        // remediated — here the most-failed bar, the only bar with failed
        // notes in this attempt.
        let results = (0..4usize)
            .flat_map(|bar| {
                (0..4).map(move |index| {
                    let judgement = if bar == 1 {
                        Judgement::Missed
                    } else {
                        Judgement::Perfect
                    };
                    hit(bar, index, judgement, 4.0)
                })
            })
            .collect();
        let decision = controller.observe(&attempt(&[0, 1, 2, 3], 51.0, results, 0)); // 12/16 = 75%
        assert_eq!(decision.phase, AdaptivePhase::BarPractice);
        assert_eq!(decision.bars, vec![1], "only the failed bar is remediated");
        assert_eq!(decision.bpm, 51.0);
        // When no bar of the attempt failed — every hit was timing-only Late
        // and therefore matched — remediation is skipped entirely and the
        // whole piece repeats at the floor tempo instead.
        let decision = controller.observe(&clean_attempt(&[1], 51.0, &counts4(), 4.0));
        assert_eq!(decision.action, AdaptiveAction::BeginConsolidation);
        let decision = controller.observe(&assessment_attempt(
            &[0, 1, 2, 3],
            51.0,
            &counts4(),
            4.0,
            0,
            0,
            16,
        ));
        assert_eq!(decision.phase, AdaptivePhase::Consolidation);
        assert_eq!(decision.action, AdaptiveAction::Repeat);
        assert_eq!(decision.bars, vec![0, 1, 2, 3]);
        assert_eq!(decision.bpm, 51.0);
    }

    /// Issue 233, the four-bar example: a mixed-result consolidation attempt
    /// queues only the bars that failed the existing mastery criteria —
    /// including non-consecutive ones — remediates them in original order
    /// until each meets the criteria, and returns to the whole-piece
    /// consolidation flow. A subsequent consolidation attempt rebuilds the
    /// queue from its own results.
    #[test]
    fn mixed_consolidation_remediates_only_failed_bars_in_order() {
        let mut controller = make_controller();
        controller.start();
        // 15 of 16 notes Perfect/Good reaches consolidation at 80 BPM.
        let decision = controller.observe(&assessment_attempt(
            &[0, 1, 2, 3],
            80.0,
            &counts4(),
            4.0,
            13,
            2,
            1,
        ));
        assert_eq!(decision.phase, AdaptivePhase::Consolidation);
        assert_eq!(decision.action, AdaptiveAction::BeginConsolidation);
        // The consolidation attempt misses two notes of bars 1 and 4 (75%,
        // below the manageable standard); bars 2 and 3 are entirely within
        // the criteria.
        let results = (0..4usize)
            .flat_map(|bar| {
                (0..4).map(move |index| {
                    let judgement = if index <= 1 && (bar == 0 || bar == 3) {
                        Judgement::Missed
                    } else {
                        Judgement::Perfect
                    };
                    hit(bar, index, judgement, 4.0)
                })
            })
            .collect();
        let decision = controller.observe(&attempt(&[0, 1, 2, 3], 80.0, results, 0));
        assert_eq!(decision.phase, AdaptivePhase::BarPractice);
        assert_eq!(decision.action, AdaptiveAction::Repeat);
        assert_eq!(
            decision.bpm, 80.0,
            "remediation keeps the consolidation tempo"
        );
        assert_eq!(
            decision.bars,
            vec![0],
            "only the first failed bar is queued"
        );
        assert_eq!(
            decision.explanation,
            "75% accuracy at 80 BPM — bars 1, 4 did not meet the practice criteria; practising them in order before consolidating again."
        );
        // Bar 1 passes: remediation advances directly to bar 4, skipping the
        // entirely-Good bars 2 and 3.
        let decision = controller.observe(&clean_attempt(&[0], 80.0, &counts4(), 4.0));
        assert_eq!(decision.action, AdaptiveAction::AdvanceBar);
        assert_eq!(decision.bars, vec![3]);
        // Bar 4 remains in remediation until it meets the mastery criteria.
        let decision = controller.observe(&failed_attempt(&[3], 3, 80.0, &counts4(), 4.0));
        assert_eq!(decision.action, AdaptiveAction::Repeat);
        assert_eq!(decision.bars, vec![3]);
        assert_eq!(decision.bpm, 80.0);
        // Mastering bar 4 returns to the whole-piece consolidation flow.
        let decision = controller.observe(&clean_attempt(&[3], 80.0, &counts4(), 4.0));
        assert_eq!(decision.phase, AdaptivePhase::Consolidation);
        assert_eq!(decision.action, AdaptiveAction::BeginConsolidation);
        assert_eq!(decision.bars, vec![0, 1, 2, 3]);
        // The next consolidation attempt rebuilds the queue from its own
        // results: now only bar 3 fails below the manageable standard, so
        // bar 1 — mastered a moment ago — is not permanently exempt but is
        // not re-practised either.
        let results = (0..4usize)
            .flat_map(|bar| {
                (0..4).map(move |index| {
                    let judgement = if bar == 2 {
                        Judgement::Missed
                    } else {
                        Judgement::Perfect
                    };
                    hit(bar, index, judgement, 4.0)
                })
            })
            .collect();
        let decision = controller.observe(&attempt(&[0, 1, 2, 3], 80.0, results, 0)); // 12/16 = 75%
        assert_eq!(decision.phase, AdaptivePhase::BarPractice);
        assert_eq!(decision.bars, vec![2]);
    }

    /// Issue 233: a consolidation attempt in which every bar fails queues
    /// every bar, remediated in original exercise order.
    #[test]
    fn consolidation_attempt_where_every_bar_fails_queues_every_bar_in_order() {
        let mut controller = make_controller();
        controller.start();
        controller.observe(&assessment_attempt(
            &[0, 1, 2, 3],
            80.0,
            &counts4(),
            4.0,
            13,
            2,
            1,
        ));
        let results = (0..4usize)
            .flat_map(|bar| {
                (0..4).map(move |index| {
                    let judgement = if index == 0 {
                        Judgement::Missed
                    } else {
                        Judgement::Perfect
                    };
                    hit(bar, index, judgement, 4.0)
                })
            })
            .collect();
        let decision = controller.observe(&attempt(&[0, 1, 2, 3], 80.0, results, 0));
        assert_eq!(decision.phase, AdaptivePhase::BarPractice);
        assert_eq!(decision.bars, vec![0]);
        for bar in 0..3usize {
            let decision = controller.observe(&clean_attempt(&[bar], 80.0, &counts4(), 4.0));
            assert_eq!(decision.action, AdaptiveAction::AdvanceBar, "bar {bar}");
            assert_eq!(decision.bars, vec![bar + 1]);
        }
        let decision = controller.observe(&clean_attempt(&[3], 80.0, &counts4(), 4.0));
        assert_eq!(decision.action, AdaptiveAction::BeginConsolidation);
        assert_eq!(decision.bars, vec![0, 1, 2, 3]);
    }

    /// Issue 233: consolidation attempts in which every bar meets the
    /// mastery criteria never queue a bar. A clean attempt progresses the
    /// tempo, a timing-only attempt counts as a completed repetition and an
    /// attempt with only unattributable wrong-instrument hits keeps the
    /// existing whole-piece repeat.
    #[test]
    fn consolidation_attempts_with_no_failed_bar_queue_no_bars() {
        let mut controller = make_controller();
        controller.start();
        controller.observe(&assessment_attempt(
            &[0, 1, 2, 3],
            80.0,
            &counts4(),
            4.0,
            13,
            2,
            1,
        ));
        // An entirely Good consolidation attempt is a clean pass: the tempo
        // progresses and no bar is practised individually.
        let decision = controller.observe(&clean_attempt(&[0, 1, 2, 3], 80.0, &counts4(), 4.0));
        assert_eq!(decision.phase, AdaptivePhase::Assessment);
        assert_eq!(decision.action, AdaptiveAction::IncreaseTempo);
        assert_eq!(decision.bpm, 90.0);
        // Back into consolidation: a timing-only repetition (every bar
        // matched, accuracy below 100%) counts as a completed repetition
        // without queueing any bar.
        let timing_only =
            |bpm: f64| assessment_attempt(&[0, 1, 2, 3], bpm, &counts4(), 4.0, 15, 0, 1);
        let decision = controller.observe(&timing_only(90.0));
        assert_eq!(decision.phase, AdaptivePhase::Consolidation);
        assert_eq!(decision.action, AdaptiveAction::BeginConsolidation);
        let decision = controller.observe(&timing_only(90.0));
        assert_eq!(decision.action, AdaptiveAction::Repeat, "repetition 1");
        assert_eq!(decision.phase, AdaptivePhase::Consolidation);
        // Wrong-instrument hits cannot be attributed to a bar: with no
        // attributable bar failure the existing whole-piece repeat applies.
        let results = (0..4usize)
            .flat_map(|bar| {
                (0..4).map(move |index| {
                    let judgement = if bar == 0 && index == 3 {
                        Judgement::Late
                    } else {
                        Judgement::Perfect
                    };
                    hit(bar, index, judgement, 4.0)
                })
            })
            .chain(std::iter::once(wrong_instrument_hit(0.5)))
            .collect();
        let decision = controller.observe(&attempt(&[0, 1, 2, 3], 90.0, results, 0));
        assert_eq!(decision.phase, AdaptivePhase::Consolidation);
        assert_eq!(decision.action, AdaptiveAction::Repeat);
        assert_eq!(decision.bpm, 90.0);
    }

    /// Issue 233: the queue is built from the attempt's own per-bar results
    /// even for a noncontiguous selection. The playback layer remaps the
    /// selected bars 1 and 3 onto timeline bars 1 and 2, so results are
    /// attributed through the performed-bar positions: the entirely-Good
    /// bar 3 is skipped and only the failed bar 1 is remediated.
    #[test]
    fn noncontiguous_consolidation_remediates_only_its_failed_bar() {
        let mut controller = AdaptiveController::new(
            AdaptiveSettings::default(),
            60.0,
            vec![1, 3],
            4,
            vec![4, 4, 4, 4],
            4.0,
        );
        controller.start();
        // A fully timed-out whole-selection assessment enters bar practice
        // over both selected bars at the reduced tempo.
        let results = [1usize, 2] // timeline bars of the remapped selection
            .iter()
            .flat_map(|timeline_bar| {
                (0..4).map(move |index| hit(*timeline_bar, index, Judgement::Late, 4.0))
            })
            .collect();
        let decision = controller.observe(&attempt(&[1, 3], 60.0, results, 0));
        assert_eq!(decision.phase, AdaptivePhase::BarPractice);
        assert_eq!(decision.bars, vec![1]);
        assert_eq!(decision.bpm, 42.0);
        // Passing both bars consolidates at the reduced tempo.
        controller.observe(&attempt(
            &[1],
            42.0,
            (0..4)
                .map(|index| hit(1, index, Judgement::Perfect, 4.0))
                .collect(),
            0,
        ));
        let decision = controller.observe(&attempt(
            &[3],
            42.0,
            (0..4)
                .map(|index| hit(3, index, Judgement::Perfect, 4.0))
                .collect(),
            0,
        ));
        assert_eq!(decision.action, AdaptiveAction::BeginConsolidation);
        // The consolidation attempt misses two notes of bar 1 (timeline bar
        // 1, 75% — below the manageable standard) while bar 3 is entirely
        // Good (remapped to timeline bar 2).
        let results = (0..4)
            .map(|index| {
                hit(
                    1,
                    index,
                    if index <= 1 {
                        Judgement::Missed
                    } else {
                        Judgement::Perfect
                    },
                    4.0,
                )
            })
            .chain((0..4).map(|index| hit(2, index, Judgement::Perfect, 4.0)))
            .collect();
        let decision = controller.observe(&attempt(&[1, 3], 42.0, results, 0));
        assert_eq!(decision.phase, AdaptivePhase::BarPractice);
        assert_eq!(decision.bars, vec![1], "only the failed bar is queued");
        // Mastering bar 1 goes straight back to consolidation: bar 3 was
        // entirely within the criteria and is not re-practised.
        let decision = controller.observe(&attempt(
            &[1],
            42.0,
            (0..4)
                .map(|index| hit(1, index, Judgement::Perfect, 4.0))
                .collect(),
            0,
        ));
        assert_eq!(decision.action, AdaptiveAction::BeginConsolidation);
        assert_eq!(decision.bars, vec![1, 3]);
    }

    /// Results laid out on the playback timeline: the selection starts at its
    /// first bar, so position `i` is timeline bar `first + i`. `judgement`
    /// receives the source bar and note index.
    fn timeline_attempt(
        performed: &[usize],
        bpm: f64,
        counts: &[usize],
        bar_beats: f64,
        judgement: impl Fn(usize, usize) -> Judgement,
    ) -> AdaptiveAttempt {
        let first = performed[0];
        let mut results = Vec::new();
        for (position, bar) in performed.iter().enumerate() {
            for index in 0..counts[*bar] {
                results.push(hit(
                    first + position,
                    index,
                    judgement(*bar, index),
                    bar_beats,
                ));
            }
        }
        attempt(performed, bpm, results, 0)
    }

    fn noncontiguous_controller() -> AdaptiveController {
        AdaptiveController::new(
            AdaptiveSettings::default(),
            60.0,
            vec![1, 3],
            4,
            counts4(),
            4.0,
        )
    }

    /// Issue 307: a perfect attempt over noncontiguous bars 1 and 3 reports
    /// 100% and must not reduce the tempo. The playback timeline remaps them
    /// onto timeline bars 1 and 2.
    #[test]
    fn noncontiguous_perfect_selection_scores_full_accuracy() {
        let mut controller = noncontiguous_controller();
        controller.start();
        let decision =
            controller.observe(&timeline_attempt(&[1, 3], 60.0, &counts4(), 4.0, |_, _| {
                Judgement::Perfect
            }));
        assert_eq!(decision.attempt_accuracy, Some(100.0));
        assert_eq!(decision.bpm, 70.0, "a perfect attempt must not slow down");
        assert_eq!(decision.action, AdaptiveAction::IncreaseTempo);
    }

    /// Issue 307: contiguous selections keep the same authoritative mapping.
    #[test]
    fn contiguous_perfect_selection_scores_full_accuracy() {
        let mut controller = AdaptiveController::new(
            AdaptiveSettings::default(),
            60.0,
            vec![1, 2],
            4,
            counts4(),
            4.0,
        );
        controller.start();
        let decision =
            controller.observe(&timeline_attempt(&[1, 2], 60.0, &counts4(), 4.0, |_, _| {
                Judgement::Perfect
            }));
        assert_eq!(decision.attempt_accuracy, Some(100.0));
        assert_eq!(decision.bpm, 70.0);
    }

    /// Issue 307: an imperfect noncontiguous attempt counts each selected
    /// bar once: one missed note out of eight is 87.5%, not 37.5%.
    #[test]
    fn noncontiguous_imperfect_selection_uses_the_performed_denominator() {
        let mut controller = noncontiguous_controller();
        controller.start();
        let decision = controller.observe(&timeline_attempt(
            &[1, 3],
            60.0,
            &counts4(),
            4.0,
            |bar, index| {
                if bar == 1 && index == 0 {
                    Judgement::Missed
                } else {
                    Judgement::Perfect
                }
            },
        ));
        assert_eq!(decision.attempt_accuracy, Some(87.5));
    }

    /// Issue 307: a subset attempt is measured against the bars it played,
    /// not the whole original selection. A perfect subset must not look like
    /// a 50% failure that triggers remediation.
    #[test]
    fn subset_attempt_is_scored_against_its_performed_bars() {
        let mut controller = make_controller();
        controller.start();
        let decision =
            controller.observe(&timeline_attempt(&[1, 3], 80.0, &counts4(), 4.0, |_, _| {
                Judgement::Perfect
            }));
        // Not the whole selection, so no full-piece accuracy is announced…
        assert_eq!(decision.attempt_accuracy, None);
        // …but the perfect subset still earns the tempo increase.
        assert_eq!(decision.bpm, 90.0);
        assert_eq!(decision.action, AdaptiveAction::IncreaseTempo);
    }

    /// Issue 307 through the production scorer: a perfect attempt on the
    /// noncontiguous selection [1, 3] is expanded onto timeline bars 1 and 2
    /// and must score 100% rather than 50%, so the tempo rises instead of
    /// falling.
    #[test]
    fn real_scorer_perfect_noncontiguous_selection_scores_full_accuracy() {
        let bar_beats = 4.0;
        let bpm = 60.0;
        let beat_ms = 60_000.0 / bpm;
        let first = 1usize;
        let mut expected = Vec::new();
        let mut observed = Vec::new();
        for (position, bar) in [1usize, 3].into_iter().enumerate() {
            let timeline_start = (first + position) as f64 * bar_beats;
            let shift = timeline_start - bar as f64 * bar_beats;
            for mut hit in snare_quarters(bar, bar_beats) {
                hit.beat += shift;
                hit.notation_beat += shift;
                observed.push(observed_kit(crate::Instrument::Snare, hit.beat * beat_ms));
                expected.push(hit);
            }
        }
        let summary = crate::score_session(&expected, &observed, bpm, 0.0, 0.0);
        assert_eq!(summary.matched, 8);
        assert_eq!(summary.missed, 0);
        assert_eq!(summary.extras, 0);
        assert_eq!(summary.wrong_instrument, 0);

        let mut controller = AdaptiveController::new(
            AdaptiveSettings::default(),
            bpm,
            vec![1, 3],
            4,
            vec![4, 4, 4, 4],
            bar_beats,
        );
        controller.start();
        let decision = controller.observe(&AdaptiveAttempt {
            summary,
            performed_bars: vec![1, 3],
            current_bpm: bpm,
        });
        assert_eq!(decision.attempt_accuracy, Some(100.0));
        assert_eq!(decision.bpm, 70.0, "a perfect attempt must not slow down");
        assert_eq!(decision.action, AdaptiveAction::IncreaseTempo);
    }

    // ------------------------------------------------------------------
    // Issue 241: periodic diagnostic reassessment at the original tempo.
    // ------------------------------------------------------------------

    /// A 100-note four-bar piece so the acceptance example's percentages are
    /// exact: 12 of 100 notes = 12%, 30 of 100 = 30%.
    fn diagnostic_controller() -> AdaptiveController {
        AdaptiveController::new(
            AdaptiveSettings::default(),
            100.0,
            vec![0, 1, 2, 3],
            4,
            vec![25, 25, 25, 25],
            4.0,
        )
    }

    /// `good` of the 100 expected notes judged Good, the rest timing-only
    /// Late: accuracy is exactly `good`% with no genuine misses, and the
    /// timing-only tail keeps a full-selection attempt from being a clean
    /// pass.
    fn percent_attempt(bpm: f64, good: usize) -> AdaptiveAttempt {
        let counts = [25usize, 25, 25, 25];
        let mut results = Vec::new();
        let mut good_left = good;
        for (bar, &count) in counts.iter().enumerate() {
            for index in 0..count {
                let judgement = if good_left > 0 {
                    good_left -= 1;
                    Judgement::Good
                } else {
                    Judgement::Late
                };
                results.push(hit(bar, index, judgement, 4.0));
            }
        }
        attempt(&[0, 1, 2, 3], bpm, results, 0)
    }

    /// A repeat-band consolidation repetition: 90 Good notes and ten
    /// timing-only Late notes — every bar meets the criteria, accuracy is
    /// 90% (below the issue 240 advance band, so the tempo is unchanged),
    /// and it is not a clean pass.
    fn timing_run(bpm: f64) -> AdaptiveAttempt {
        let counts = [25usize, 25, 25, 25];
        let results = counts
            .iter()
            .enumerate()
            .flat_map(|(bar, &count)| {
                (0..count).map(move |index| {
                    hit(
                        bar,
                        index,
                        if bar == 3 && index < 10 {
                            Judgement::Late
                        } else {
                            Judgement::Good
                        },
                        4.0,
                    )
                })
            })
            .collect();
        attempt(&[0, 1, 2, 3], bpm, results, 0)
    }

    /// The initial completed full-piece assessment at the original tempo is
    /// the baseline; later attempts at progressed tempos never overwrite it.
    #[test]
    fn diagnostic_baseline_is_the_initial_original_tempo_assessment() {
        let mut controller = diagnostic_controller();
        controller.start();
        // 12% at 100 BPM: 30% reduction to 70, bar practice.
        let decision = controller.observe(&percent_attempt(100.0, 12));
        assert_eq!(decision.phase, AdaptivePhase::BarPractice);
        assert_eq!(decision.bpm, 70.0);
        assert_eq!(controller.diagnostic_baseline, Some(12.0));
        assert_eq!(controller.runs_since_diagnostic, 0);
        // The first diagnostic decision announces the transition clearly.
        // (Covers the announcement text the acceptance scenario expects.)
        for bar in 0..3usize {
            controller.observe(&clean_attempt(&[bar], 70.0, &[25, 25, 25, 25], 4.0));
        }
        controller.observe(&clean_attempt(&[3], 70.0, &[25, 25, 25, 25], 4.0));
        controller.observe(&timing_run(70.0));
        controller.observe(&timing_run(70.0));
        let decision = controller.observe(&timing_run(70.0));
        assert_eq!(decision.phase, AdaptivePhase::Diagnostic);
        assert_eq!(decision.action, AdaptiveAction::BeginDiagnostic);
        assert_eq!(decision.bpm, 100.0);
        assert_eq!(decision.bars, vec![0, 1, 2, 3]);
        assert_eq!(
            decision.explanation,
            "Let's check your progress at the target tempo: 100 BPM."
        );
    }

    /// The acceptance scenario: 12% baseline, three qualifying below-target
    /// consolidation runs, a diagnostic at 100 BPM scoring 30% — reported as
    /// +18 percentage points beside the two comparable scores — and the
    /// earned training tempo resuming automatically afterwards.
    #[test]
    fn diagnostic_reports_signed_improvement_and_resumes_the_earned_tempo() {
        let mut controller = diagnostic_controller();
        controller.start();
        controller.observe(&percent_attempt(100.0, 12)); // 12% baseline
        for bar in 0..3usize {
            controller.observe(&clean_attempt(&[bar], 70.0, &[25, 25, 25, 25], 4.0));
        }
        controller.observe(&clean_attempt(&[3], 70.0, &[25, 25, 25, 25], 4.0));
        controller.observe(&timing_run(70.0));
        controller.observe(&timing_run(70.0));
        let diagnostic = controller.observe(&timing_run(70.0));
        assert_eq!(diagnostic.action, AdaptiveAction::BeginDiagnostic);
        // The diagnostic attempt itself: 30% at 100 BPM.
        let decision = controller.observe(&percent_attempt(100.0, 30));
        assert_eq!(decision.phase, AdaptivePhase::Consolidation);
        assert_eq!(decision.action, AdaptiveAction::BeginConsolidation);
        assert_eq!(decision.bpm, 70.0, "the earned tempo resumes");
        assert_eq!(decision.attempt_accuracy, Some(30.0));
        assert_eq!(decision.attempt_bpm, 100.0);
        assert_eq!(decision.improvement_points, Some(18.0));
        assert_eq!(decision.baseline_accuracy, Some(12.0));
        assert_eq!(
            decision.explanation,
            "30% at 100 BPM against a 12% baseline — resuming training at 70 BPM."
        );
        assert_eq!(controller.current_bpm(), 70.0);
        assert_eq!(controller.target_bpm(), 100.0, "no unearned mastery");
        assert_eq!(controller.manageable_bpm(), 70.0, "no progress lost");
        // The saved consolidation progress resumes: the accumulated reps and
        // musical seconds still satisfy the bounds, so the next qualifying
        // run continues into the existing challenge step.
        assert_eq!(controller.consolidation_reps, 3);
        let decision = controller.observe(&timing_run(70.0));
        assert_eq!(decision.phase, AdaptivePhase::Acceleration);
        assert_eq!(decision.bpm, 75.0);
    }

    /// A worse diagnostic result is reported factually — including the
    /// negative change — without tempo reduction, bar remediation, reset or
    /// loss of the earned training tempo.
    #[test]
    fn diagnostic_worse_result_is_factual_without_punishment() {
        let mut controller = diagnostic_controller();
        controller.start();
        controller.observe(&percent_attempt(100.0, 50)); // 50% baseline
        assert_eq!(controller.diagnostic_baseline, Some(50.0));
        for bar in 0..3usize {
            controller.observe(&clean_attempt(&[bar], 80.0, &[25, 25, 25, 25], 4.0));
        }
        controller.observe(&clean_attempt(&[3], 80.0, &[25, 25, 25, 25], 4.0));
        controller.observe(&timing_run(80.0));
        controller.observe(&timing_run(80.0));
        let diagnostic = controller.observe(&timing_run(80.0));
        assert_eq!(diagnostic.bpm, 100.0);
        // 40% now against a 50% baseline: -10 pp, reported accurately.
        let decision = controller.observe(&percent_attempt(100.0, 40));
        assert_eq!(decision.phase, AdaptivePhase::Consolidation);
        assert_eq!(decision.bpm, 80.0);
        assert_eq!(decision.attempt_accuracy, Some(40.0));
        assert_eq!(decision.improvement_points, Some(-10.0));
        assert_eq!(decision.baseline_accuracy, Some(50.0));
        assert_eq!(controller.current_bpm(), 80.0);
        assert_eq!(controller.target_bpm(), 100.0);
        assert_eq!(controller.manageable_bpm(), 80.0);
        assert!(
            !decision.explanation.contains("reduce"),
            "no punitive tempo language: {}",
            decision.explanation
        );
    }

    /// An unchanged diagnostic result claims no improvement: the signed
    /// delta of zero is omitted instead of dressing the equal score up.
    #[test]
    fn diagnostic_equal_result_claims_no_improvement() {
        let mut controller = diagnostic_controller();
        controller.start();
        controller.observe(&percent_attempt(100.0, 40)); // 40% baseline
        for bar in 0..3usize {
            controller.observe(&clean_attempt(&[bar], 80.0, &[25, 25, 25, 25], 4.0));
        }
        controller.observe(&clean_attempt(&[3], 80.0, &[25, 25, 25, 25], 4.0));
        controller.observe(&timing_run(80.0));
        controller.observe(&timing_run(80.0));
        controller.observe(&timing_run(80.0));
        let decision = controller.observe(&percent_attempt(100.0, 40));
        assert_eq!(decision.attempt_accuracy, Some(40.0));
        assert_eq!(decision.improvement_points, None);
        assert_eq!(decision.baseline_accuracy, Some(40.0));
        assert_eq!(decision.bpm, 80.0);
    }

    /// A diagnostic at or above the manageable standard moves training to
    /// the original tempo using the existing readiness policy — without
    /// awarding unearned mastery (the progression tempo stays put).
    #[test]
    fn diagnostic_readiness_moves_training_to_the_original_tempo() {
        let mut controller = diagnostic_controller();
        controller.start();
        controller.observe(&percent_attempt(100.0, 50)); // 50% baseline
        for bar in 0..3usize {
            controller.observe(&clean_attempt(&[bar], 80.0, &[25, 25, 25, 25], 4.0));
        }
        controller.observe(&clean_attempt(&[3], 80.0, &[25, 25, 25, 25], 4.0));
        controller.observe(&timing_run(80.0));
        controller.observe(&timing_run(80.0));
        controller.observe(&timing_run(80.0));
        // 85% at 100 BPM: ready for target-tempo training.
        let decision = controller.observe(&percent_attempt(100.0, 85));
        assert_eq!(decision.phase, AdaptivePhase::Consolidation);
        assert_eq!(decision.action, AdaptiveAction::BeginConsolidation);
        assert_eq!(decision.bpm, 100.0);
        assert_eq!(decision.attempt_accuracy, Some(85.0));
        assert_eq!(decision.improvement_points, Some(35.0));
        assert_eq!(decision.baseline_accuracy, Some(50.0));
        assert_eq!(controller.current_bpm(), 100.0);
        assert_eq!(controller.manageable_bpm(), 100.0);
        assert_eq!(controller.target_bpm(), 100.0, "no unearned mastery");
        // Training now runs at the original tempo: no further diagnostics.
        // 9.6 s per repetition, so the fourth qualifying run meets the
        // 30-second consolidation target and the existing challenge begins.
        controller.observe(&timing_run(100.0));
        controller.observe(&timing_run(100.0));
        controller.observe(&timing_run(100.0));
        let decision = controller.observe(&timing_run(100.0));
        assert_eq!(
            decision.phase,
            AdaptivePhase::Acceleration,
            "no duplicate assessment at target tempo"
        );
        assert_eq!(decision.bpm, 105.0);
    }

    /// A clean diagnostic pass at the original tempo follows the existing
    /// progression policy: it is earned, so the tempo advances.
    #[test]
    fn diagnostic_clean_pass_follows_the_existing_progression_policy() {
        let mut controller = diagnostic_controller();
        controller.start();
        controller.observe(&percent_attempt(100.0, 50)); // 50% baseline
        for bar in 0..3usize {
            controller.observe(&clean_attempt(&[bar], 80.0, &[25, 25, 25, 25], 4.0));
        }
        controller.observe(&clean_attempt(&[3], 80.0, &[25, 25, 25, 25], 4.0));
        controller.observe(&timing_run(80.0));
        controller.observe(&timing_run(80.0));
        controller.observe(&timing_run(80.0));
        let decision =
            controller.observe(&clean_attempt(&[0, 1, 2, 3], 100.0, &[25, 25, 25, 25], 4.0));
        assert_eq!(decision.phase, AdaptivePhase::Assessment);
        assert_eq!(decision.action, AdaptiveAction::IncreaseTempo);
        assert_eq!(decision.bpm, 110.0);
        assert_eq!(decision.baseline_accuracy, Some(50.0));
        assert_eq!(decision.improvement_points, Some(50.0));
        assert_eq!(controller.target_bpm(), 110.0);
    }

    /// The cadence resets when a diagnostic triggers and after a completed
    /// diagnostic attempt: the next three qualifying consolidation runs
    /// trigger the following diagnostic instead of recursing immediately.
    #[test]
    fn diagnostic_cadence_resets_and_repeats_without_recursion() {
        let mut controller = diagnostic_controller();
        controller.start();
        controller.observe(&percent_attempt(100.0, 50)); // 50% baseline
        for bar in 0..3usize {
            controller.observe(&clean_attempt(&[bar], 80.0, &[25, 25, 25, 25], 4.0));
        }
        controller.observe(&clean_attempt(&[3], 80.0, &[25, 25, 25, 25], 4.0));
        controller.observe(&timing_run(80.0));
        controller.observe(&timing_run(80.0));
        let diagnostic = controller.observe(&timing_run(80.0));
        assert_eq!(diagnostic.action, AdaptiveAction::BeginDiagnostic);
        assert_eq!(controller.runs_since_diagnostic, 0, "cadence reset");
        // The diagnostic attempt scores worse: training resumes at 80 BPM
        // with the saved consolidation progress.
        controller.observe(&percent_attempt(100.0, 40));
        // A materially weak consolidation run (all of bar 0 missed, 75%)
        // remediates its bar without disturbing the cadence, then the
        // resumed consolidation counts afresh.
        let results = (0..4usize)
            .flat_map(|bar| {
                (0..25).map(move |index| {
                    hit(
                        bar,
                        index,
                        if bar == 0 {
                            Judgement::Missed
                        } else {
                            Judgement::Good
                        },
                        4.0,
                    )
                })
            })
            .collect();
        let decision = controller.observe(&attempt(&[0, 1, 2, 3], 80.0, results, 0));
        assert_eq!(decision.phase, AdaptivePhase::BarPractice);
        assert_eq!(decision.bars, vec![0]);
        controller.observe(&clean_attempt(&[0], 80.0, &[25, 25, 25, 25], 4.0));
        assert_eq!(controller.runs_since_diagnostic, 0);
        controller.observe(&timing_run(80.0));
        controller.observe(&timing_run(80.0));
        let diagnostic = controller.observe(&timing_run(80.0));
        assert_eq!(diagnostic.action, AdaptiveAction::BeginDiagnostic);
        assert_eq!(diagnostic.bpm, 100.0);
    }

    /// Consolidation runs at the original tempo never trigger a diagnostic:
    /// no duplicate assessment when training already happens at target.
    #[test]
    fn no_diagnostic_when_consolidating_at_the_original_tempo() {
        let mut controller = diagnostic_controller();
        controller.start();
        // 90% at the original tempo consolidates there directly.
        let decision = controller.observe(&percent_attempt(100.0, 90));
        assert_eq!(decision.phase, AdaptivePhase::Consolidation);
        assert_eq!(decision.bpm, 100.0);
        assert_eq!(controller.diagnostic_baseline, Some(90.0));
        // 9.6 s per repetition: the fourth qualifying run meets the
        // consolidation target and the existing challenge begins instead.
        controller.observe(&timing_run(100.0));
        controller.observe(&timing_run(100.0));
        controller.observe(&timing_run(100.0));
        let decision = controller.observe(&timing_run(100.0));
        assert_eq!(decision.phase, AdaptivePhase::Acceleration);
        assert_eq!(decision.bpm, 105.0, "challenge instead of a diagnostic");
    }

    /// A diagnostic attempt that did not cover the whole selection is not
    /// compared with anything: training resumes at the earned tempo and no
    /// baseline or improvement is reported for an incomparable scope.
    #[test]
    fn partial_scope_diagnostic_attempt_is_not_compared() {
        let mut controller = diagnostic_controller();
        controller.start();
        controller.observe(&percent_attempt(100.0, 50));
        for bar in 0..3usize {
            controller.observe(&clean_attempt(&[bar], 80.0, &[25, 25, 25, 25], 4.0));
        }
        controller.observe(&clean_attempt(&[3], 80.0, &[25, 25, 25, 25], 4.0));
        controller.observe(&timing_run(80.0));
        controller.observe(&timing_run(80.0));
        controller.observe(&timing_run(80.0));
        // A single-bar diagnostic attempt (unexpected scope) still resumes
        // the saved state but never produces a comparison.
        let decision = controller.observe(&clean_attempt(&[0], 100.0, &[25, 25, 25, 25], 4.0));
        assert_eq!(decision.phase, AdaptivePhase::Consolidation);
        assert_eq!(decision.bpm, 80.0);
        assert_eq!(decision.attempt_accuracy, None);
        assert_eq!(decision.improvement_points, None);
        assert_eq!(decision.baseline_accuracy, None);
    }

    /// Baseline and cadence are scoped to the current adaptive session:
    /// `start` and `reset` clear them so a new session captures a fresh
    /// baseline instead of comparing across sessions.
    #[test]
    fn start_and_reset_clear_the_diagnostic_state() {
        let mut controller = diagnostic_controller();
        controller.start();
        controller.observe(&percent_attempt(100.0, 50));
        for bar in 0..3usize {
            controller.observe(&clean_attempt(&[bar], 80.0, &[25, 25, 25, 25], 4.0));
        }
        controller.observe(&clean_attempt(&[3], 80.0, &[25, 25, 25, 25], 4.0));
        controller.observe(&timing_run(80.0));
        controller.observe(&timing_run(80.0));
        controller.observe(&timing_run(80.0));
        assert_eq!(controller.diagnostic_baseline, Some(50.0));
        assert_eq!(controller.runs_since_diagnostic, 0);
        controller.reset();
        assert_eq!(controller.diagnostic_baseline, None);
        assert_eq!(controller.runs_since_diagnostic, 0);
        assert_eq!(controller.last_baseline, None);
        assert_eq!(controller.diagnostic_return_bpm, controller.initial_bpm);
        // A fresh session captures a new baseline and starts a new cycle.
        controller.start();
        let decision = controller.observe(&percent_attempt(100.0, 60));
        assert_eq!(decision.phase, AdaptivePhase::BarPractice);
        assert_eq!(decision.bpm, 90.0);
        assert_eq!(controller.diagnostic_baseline, Some(60.0));
    }

    /// Issue 240: the completed-consolidation accuracy bands. A 99/100
    /// attempt at the 30 BPM floor advances to 40 BPM instead of sending the
    /// learner back to bar practice over one imperfect bar; 95% advances,
    /// 94% and 80% repeat at the same tempo, and a materially weak attempt
    /// below the manageable standard remediates its genuinely weak bars.
    /// The decisions use the unrounded accuracy and never raise the
    /// progression target.
    #[test]
    fn consolidation_accuracy_bands_advance_repeat_or_remediate() {
        let counts = vec![25, 25, 25, 25];
        // Each band gets a fresh session that has already dropped to the
        // 30 BPM floor through the existing reduction table and passed the
        // guided bars, so the consolidation attempt under test is the first
        // completed repetition.
        let at_floor = |counts: &Vec<usize>| {
            let mut controller = AdaptiveController::new(
                AdaptiveSettings::default(),
                60.0,
                vec![0, 1, 2, 3],
                4,
                counts.clone(),
                4.0,
            );
            controller.start();
            let decision = controller.observe(&assessment_attempt(
                &[0, 1, 2, 3],
                60.0,
                counts,
                4.0,
                0,
                0,
                0,
            ));
            assert_eq!(decision.bpm, 42.0, "30% reduction from 60");
            let decision = controller.observe(&assessment_attempt(
                &[0, 1, 2, 3],
                42.0,
                counts,
                4.0,
                0,
                0,
                0,
            ));
            assert_eq!(decision.bpm, 30.0, "29.4 rounds up against the floor");
            for bar in 0..4usize {
                let decision = controller.observe(&clean_attempt(&[bar], 30.0, counts, 4.0));
                assert_eq!(decision.bpm, 30.0);
            }
            assert_eq!(controller.phase(), AdaptivePhase::Consolidation);
            controller
        };

        // 99 of 100 expected notes correct with a timing-only imperfection:
        // readiness to progress, not a reason to remediate a bar.
        let mut controller = at_floor(&counts);
        let decision = controller.observe(&assessment_attempt(
            &[0, 1, 2, 3],
            30.0,
            &counts,
            4.0,
            99,
            0,
            1,
        ));
        assert_eq!(decision.phase, AdaptivePhase::Consolidation);
        assert_eq!(decision.action, AdaptiveAction::IncreaseTempo);
        assert_eq!(decision.bpm, 40.0);
        assert_eq!(decision.explanation, "99% accuracy — increasing to 40 BPM.");
        assert_eq!(decision.attempt_accuracy, Some(99.0));
        assert_eq!(controller.target_bpm(), 60.0, "no mastery granted");
        // Exactly 95% timing-only advances as well.
        let mut controller = at_floor(&counts);
        let decision = controller.observe(&assessment_attempt(
            &[0, 1, 2, 3],
            30.0,
            &counts,
            4.0,
            95,
            0,
            5,
        ));
        assert_eq!(decision.action, AdaptiveAction::IncreaseTempo);
        assert_eq!(decision.bpm, 40.0);
        // 94% repeats the consolidation at the same tempo — the imperfect
        // bars of the attempt never force bar practice in this band.
        let mut controller = at_floor(&counts);
        let decision = controller.observe(&assessment_attempt(
            &[0, 1, 2, 3],
            30.0,
            &counts,
            4.0,
            94,
            0,
            0,
        ));
        assert_eq!(decision.phase, AdaptivePhase::Consolidation);
        assert_eq!(decision.action, AdaptiveAction::Repeat);
        assert_eq!(decision.bpm, 30.0);
        // Exactly 80% is still manageable: repeat at the same tempo.
        let mut controller = at_floor(&counts);
        let decision = controller.observe(&assessment_attempt(
            &[0, 1, 2, 3],
            30.0,
            &counts,
            4.0,
            80,
            0,
            0,
        ));
        assert_eq!(decision.action, AdaptiveAction::Repeat);
        assert_eq!(decision.bpm, 30.0);
        // Below the manageable standard the genuinely weak bar is
        // remediated with the existing targeted logic.
        let mut controller = at_floor(&counts);
        let decision = controller.observe(&assessment_attempt(
            &[0, 1, 2, 3],
            30.0,
            &counts,
            4.0,
            79,
            0,
            0,
        ));
        assert_eq!(decision.phase, AdaptivePhase::BarPractice);
        assert_eq!(decision.bars, vec![3], "the weak bar is remediated");
        assert_eq!(decision.bpm, 30.0, "remediation keeps the tempo");
        assert_eq!(controller.target_bpm(), 60.0, "still no mastery granted");
    }

    /// Issue 240: consolidation progression is capped at the progression
    /// target, and reaching the target is not equivalent to earning perfect
    /// mastery — the target only rises on a genuinely clean full-piece pass.
    #[test]
    fn consolidation_progression_is_capped_at_the_target_tempo() {
        let counts = vec![20, 20, 20, 20];
        let mut controller = AdaptiveController::new(
            AdaptiveSettings::default(),
            45.0,
            vec![0, 1, 2, 3],
            4,
            counts.clone(),
            4.0,
        );
        controller.start();
        // 0% assessment → 31 BPM bar practice; passing the bars consolidates.
        let decision = controller.observe(&assessment_attempt(
            &[0, 1, 2, 3],
            45.0,
            &counts,
            4.0,
            0,
            0,
            0,
        ));
        assert_eq!(decision.bpm, 31.0, "45 · 0.7 rounds to 31");
        assert_eq!(decision.phase, AdaptivePhase::BarPractice);
        for bar in 0..4usize {
            controller.observe(&clean_attempt(&[bar], 31.0, &counts, 4.0));
        }
        // Strong repetitions climb 10 BPM at a time towards the target…
        let decision = controller.observe(&assessment_attempt(
            &[0, 1, 2, 3],
            31.0,
            &counts,
            4.0,
            76,
            0,
            4,
        )); // 76/80 = 95% timing-only
        assert_eq!(decision.action, AdaptiveAction::IncreaseTempo);
        assert_eq!(decision.bpm, 41.0);
        // …and the climb stops exactly at the target without overshooting.
        let decision = controller.observe(&assessment_attempt(
            &[0, 1, 2, 3],
            41.0,
            &counts,
            4.0,
            77,
            0,
            3,
        )); // 77/80 = 96.25% timing-only
        assert_eq!(decision.action, AdaptiveAction::IncreaseTempo);
        assert_eq!(decision.bpm, 45.0, "capped at the progression target");
        assert_eq!(controller.target_bpm(), 45.0);
        // At the target a strong repetition can no longer advance: it
        // follows the standard consolidation flow, whose accumulated
        // repetitions now meet the bounds, so the bounded temporary
        // challenge begins — reaching the target never granted mastery and
        // the progression target is unchanged.
        let decision = controller.observe(&assessment_attempt(
            &[0, 1, 2, 3],
            45.0,
            &counts,
            4.0,
            76,
            0,
            4,
        )); // 95% timing-only: every bar matched
        assert_eq!(decision.phase, AdaptivePhase::Acceleration);
        assert_eq!(decision.bpm, 50.0, "temporary +5 BPM challenge");
        assert_eq!(controller.target_bpm(), 45.0, "no spurious mastery");
    }

    /// Issue 240: on a short exercise one error disproportionately lowers
    /// the percentage. An isolated mistake repeats the consolidation
    /// repetition at the same tempo instead of remediating the bar, while a
    /// repeated error in the same bar identifies the genuine weakness and
    /// remediation applies. A multi-note deficit is never treated as
    /// isolated.
    #[test]
    fn isolated_short_exercise_error_repeats_and_recurring_weakness_remediates() {
        let mut controller = AdaptiveController::new(
            AdaptiveSettings::default(),
            80.0,
            vec![0, 1],
            2,
            vec![2, 2],
            4.0,
        );
        controller.start();
        // 0% assessment → 56 BPM bar practice; passing both bars consolidates.
        controller.observe(&assessment_attempt(&[0, 1], 80.0, &[2, 2], 4.0, 0, 0, 0));
        for bar in 0..2usize {
            let decision = controller.observe(&clean_attempt(&[bar], 56.0, &[2, 2], 4.0));
            assert_eq!(decision.bpm, 56.0);
        }
        // One missed note out of four expected notes is 75% — below the
        // manageable standard only because the exercise is short.
        let one_miss = |bar: usize, bpm: f64| {
            let results = (0..2usize)
                .flat_map(|b| {
                    (0..2).map(move |index| {
                        let judgement = if b == bar && index == 0 {
                            Judgement::Missed
                        } else {
                            Judgement::Perfect
                        };
                        hit(b, index, judgement, 4.0)
                    })
                })
                .collect();
            attempt(&[0, 1], bpm, results, 0)
        };
        // The first isolated slip repeats the repetition at the same tempo.
        let decision = controller.observe(&one_miss(0, 56.0));
        assert_eq!(decision.phase, AdaptivePhase::Consolidation);
        assert_eq!(decision.action, AdaptiveAction::Repeat);
        assert_eq!(decision.bpm, 56.0, "no tempo change for an isolated slip");
        assert!(decision.explanation.contains("isolated slip in bar 1"));
        // An isolated slip in the other bar is equally a first occurrence.
        let decision = controller.observe(&one_miss(1, 56.0));
        assert_eq!(decision.action, AdaptiveAction::Repeat);
        assert_eq!(decision.bpm, 56.0);
        assert!(decision.explanation.contains("isolated slip in bar 2"));
        // A repeated error in the same bar is a genuine weakness: the bar
        // is remediated with the existing targeted logic.
        let decision = controller.observe(&one_miss(0, 56.0));
        assert_eq!(decision.phase, AdaptivePhase::BarPractice);
        assert_eq!(decision.bars, vec![0]);
        assert_eq!(decision.bpm, 56.0);
        assert!(
            decision
                .explanation
                .contains("bars 1 did not meet the practice criteria")
        );
        // The queued bar repeats until it meets the criteria, then
        // consolidation resumes.
        let decision = controller.observe(&failed_attempt(&[0], 0, 56.0, &[2, 2], 4.0));
        assert_eq!(decision.action, AdaptiveAction::Repeat);
        assert_eq!(decision.bars, vec![0]);
        let decision = controller.observe(&clean_attempt(&[0], 56.0, &[2, 2], 4.0));
        assert_eq!(decision.action, AdaptiveAction::BeginConsolidation);
        // A multi-note deficit in one bar is materially weak: remediation
        // applies immediately, without the isolated-slip alternative.
        let results = (0..2usize)
            .flat_map(|bar| {
                (0..2).map(move |index| {
                    let judgement = if bar == 0 {
                        Judgement::Missed
                    } else {
                        Judgement::Perfect
                    };
                    hit(bar, index, judgement, 4.0)
                })
            })
            .collect();
        let decision = controller.observe(&attempt(&[0, 1], 56.0, results, 0)); // 2/4 = 50%
        assert_eq!(decision.phase, AdaptivePhase::BarPractice);
        assert_eq!(decision.bars, vec![0]);
        assert_eq!(decision.bpm, 56.0);
    }

    /// Issue 240: the 80–<95% repeat band has no perfection gate. A
    /// repetition with failed bars still counts towards the consolidation
    /// bounds and the bounded challenge follows, without remediating bars
    /// and without raising the tempo. The third qualifying run below the
    /// original tempo meets the issue 241 diagnostic cadence, so the
    /// progress check at the original tempo preempts the challenge once;
    /// the resumed repetitions then continue into the challenge.
    #[test]
    fn repeat_band_counts_imperfect_repetitions_and_challenges() {
        let mut controller = make_controller();
        controller.start();
        // 62.5% assessment → 72 BPM bar practice; pass the bars.
        let decision = controller.observe(&assessment_attempt(
            &[0, 1, 2, 3],
            80.0,
            &counts4(),
            4.0,
            10,
            0,
            0,
        ));
        assert_eq!(decision.bpm, 72.0);
        for bar in 0..4usize {
            controller.observe(&clean_attempt(&[bar], 72.0, &counts4(), 4.0));
        }
        // Timing-only imperfections: every required note is matched, so the
        // approved repeat band has no perfection gate. A failed required bar
        // is handled separately below.
        let imperfect = |bpm: f64| {
            assessment_attempt(&[0, 1, 2, 3], bpm, &counts4(), 4.0, 14, 0, 2) // 87.5%
        };
        let decision = controller.observe(&imperfect(72.0));
        assert_eq!(
            decision.phase,
            AdaptivePhase::Consolidation,
            "no remediation"
        );
        assert_eq!(decision.action, AdaptiveAction::Repeat, "repetition 1");
        let decision = controller.observe(&imperfect(72.0));
        assert_eq!(decision.phase, AdaptivePhase::Consolidation);
        assert_eq!(decision.action, AdaptiveAction::Repeat, "26.7 s < 30 s");
        // The third qualifying run below the original tempo reaches the
        // issue 241 diagnostic cadence: the progress check at the original
        // tempo preempts the challenge (the baseline was captured there).
        let decision = controller.observe(&imperfect(72.0));
        assert_eq!(decision.phase, AdaptivePhase::Diagnostic);
        assert_eq!(decision.action, AdaptiveAction::BeginDiagnostic);
        assert_eq!(decision.bpm, 80.0);
        // A below-manageable diagnostic result resumes the earned tempo and
        // the counted repetitions, so the bounds are already met and the
        // bounded challenge follows on the next repetition — still without
        // remediating bars and without raising the tempo.
        let decision = controller.observe(&assessment_attempt(
            &[0, 1, 2, 3],
            80.0,
            &counts4(),
            4.0,
            12,
            0,
            0,
        )); // 75% at the original tempo
        assert_eq!(decision.phase, AdaptivePhase::Consolidation);
        assert_eq!(decision.bpm, 72.0, "the earned tempo resumes");
        let decision = controller.observe(&imperfect(72.0));
        assert_eq!(decision.phase, AdaptivePhase::Acceleration);
        assert_eq!(
            decision.bpm, 77.0,
            "challenge despite imperfect repetitions"
        );
        assert_eq!(controller.target_bpm(), 80.0, "no spurious mastery");
    }

    /// Decision property: the progression target is monotonic. A later clean
    /// attempt at a reduced practice tempo advances the practice tempo but
    /// never lowers the target already earned.
    #[test]
    fn progression_target_never_decreases_across_clean_attempts() {
        let mut controller = make_controller();
        controller.start();
        let decision = controller.observe(&clean_attempt(&[0, 1, 2, 3], 80.0, &counts4(), 4.0));
        assert_eq!(decision.bpm, 90.0);
        assert_eq!(controller.target_bpm(), 90.0);
        // A poor attempt at the earned tempo reduces to 63 and remediates.
        let decision = controller.observe(&assessment_attempt(
            &[0, 1, 2, 3],
            90.0,
            &counts4(),
            4.0,
            0,
            0,
            0,
        ));
        assert_eq!(decision.bpm, 63.0);
        for bar in 0..4usize {
            controller.observe(&clean_attempt(&[bar], 63.0, &counts4(), 4.0));
        }
        // The clean full-piece pass at 63 raises the practice tempo to 73,
        // but the established 90 BPM target must survive unchanged.
        let decision = controller.observe(&clean_attempt(&[0, 1, 2, 3], 63.0, &counts4(), 4.0));
        assert_eq!(decision.bpm, 73.0);
        assert_eq!(controller.target_bpm(), 90.0, "target is monotonic");
    }

    /// Decision property: a temporary challenge is never mastery. A clean
    /// challenge attempt steps the challenge forward without raising the
    /// progression target.
    #[test]
    fn clean_challenge_attempt_never_grants_mastery() {
        let mut controller = make_controller();
        controller.start();
        let timing_only =
            |bpm: f64| assessment_attempt(&[0, 1, 2, 3], bpm, &counts4(), 4.0, 14, 0, 2);
        let decision = controller.observe(&timing_only(80.0));
        assert_eq!(decision.phase, AdaptivePhase::Consolidation);
        controller.observe(&timing_only(80.0));
        controller.observe(&timing_only(80.0));
        let decision = controller.observe(&timing_only(80.0));
        assert_eq!(decision.phase, AdaptivePhase::Acceleration);
        assert_eq!(decision.bpm, 85.0);
        let decision = controller.observe(&clean_attempt(&[0, 1, 2, 3], 85.0, &counts4(), 4.0));
        assert_eq!(
            controller.target_bpm(),
            80.0,
            "challenge never grants mastery"
        );
        assert_eq!(decision.phase, AdaptivePhase::Acceleration);
        assert_eq!(decision.bpm, 90.0, "the challenge steps forward instead");
    }

    /// Decision property: the documented 87.5% consolidation cycle no longer
    /// restarts. A repetition with a failed required bar does not count, and
    /// a recurring weakness is remediated instead of challenging or
    /// reassessing.
    #[test]
    fn failed_required_bar_breaks_the_875_consolidation_cycle() {
        let mut controller = make_controller();
        controller.start();
        // 90% timing-only: consolidate at the original tempo.
        let decision = controller.observe(&assessment_attempt(
            &[0, 1, 2, 3],
            80.0,
            &counts4(),
            4.0,
            14,
            0,
            2,
        ));
        assert_eq!(decision.phase, AdaptivePhase::Consolidation);
        let imperfect = |bpm: f64| {
            assessment_attempt(&[0, 1, 2, 3], bpm, &counts4(), 4.0, 14, 0, 0) // 87.5%
        };
        let decision = controller.observe(&imperfect(80.0));
        assert_eq!(decision.phase, AdaptivePhase::Consolidation);
        assert_eq!(decision.action, AdaptiveAction::Repeat);
        assert_eq!(controller.consolidation_reps, 0, "no repetition counted");
        let decision = controller.observe(&imperfect(80.0));
        assert_eq!(decision.phase, AdaptivePhase::BarPractice);
        assert_eq!(decision.bars, vec![3], "the failed bar is remediated");
        assert_eq!(controller.target_bpm(), 80.0);
        assert_eq!(controller.challenge_steps, 0, "no challenge cycle");
    }

    /// Decision property: 95% with a failed required bar does not promote.
    #[test]
    fn ninety_five_percent_with_a_failed_required_bar_does_not_promote() {
        let counts = vec![20, 20, 20, 20];
        let mut controller = AdaptiveController::new(
            AdaptiveSettings::default(),
            80.0,
            vec![0, 1, 2, 3],
            4,
            counts.clone(),
            4.0,
        );
        controller.start();
        controller.observe(&assessment_attempt(
            &[0, 1, 2, 3],
            80.0,
            &counts,
            4.0,
            0,
            0,
            0,
        ));
        for bar in 0..4usize {
            controller.observe(&clean_attempt(&[bar], 56.0, &counts, 4.0));
        }
        assert_eq!(controller.phase(), AdaptivePhase::Consolidation);
        // 76 of 80 correct is exactly 95%, but four required notes are absent.
        let decision = controller.observe(&assessment_attempt(
            &[0, 1, 2, 3],
            56.0,
            &counts,
            4.0,
            76,
            0,
            0,
        ));
        assert_ne!(decision.action, AdaptiveAction::IncreaseTempo);
        assert_eq!(decision.bpm, 56.0);
        assert_eq!(controller.target_bpm(), 80.0, "no unearned mastery");
        assert!(
            decision.explanation.contains("failed required bar"),
            "{}",
            decision.explanation
        );
    }

    /// Decision property: 95% with a wrong-instrument hit does not promote
    /// and does not count the repetition.
    #[test]
    fn ninety_five_percent_with_a_wrong_instrument_hit_does_not_promote() {
        let counts = vec![20, 20, 20, 20];
        let mut controller = AdaptiveController::new(
            AdaptiveSettings::default(),
            80.0,
            vec![0, 1, 2, 3],
            4,
            counts.clone(),
            4.0,
        );
        controller.start();
        controller.observe(&assessment_attempt(
            &[0, 1, 2, 3],
            80.0,
            &counts,
            4.0,
            0,
            0,
            0,
        ));
        for bar in 0..4usize {
            controller.observe(&clean_attempt(&[bar], 56.0, &counts, 4.0));
        }
        let mut results = Vec::new();
        for bar in 0..4usize {
            for index in 0..20usize {
                let judgement = if bar * 20 + index < 76 {
                    Judgement::Perfect
                } else {
                    Judgement::Late
                };
                results.push(hit(bar, index, judgement, 4.0));
            }
        }
        results.push(wrong_instrument_hit(0.5));
        let decision = controller.observe(&attempt(&[0, 1, 2, 3], 56.0, results, 0));
        assert_ne!(decision.action, AdaptiveAction::IncreaseTempo);
        assert_eq!(decision.action, AdaptiveAction::Repeat);
        assert_eq!(decision.bpm, 56.0);
        assert_eq!(controller.consolidation_reps, 0, "repetition not counted");
        assert_eq!(controller.target_bpm(), 80.0);
        assert!(
            decision.explanation.contains("wrong-instrument"),
            "{}",
            decision.explanation
        );
    }

    /// Decision property: a rest-only bar is neither focused nor remediated,
    /// and it passes guided practice without any expected notes.
    #[test]
    fn rest_only_bar_is_never_remediated() {
        let counts = vec![4, 0];
        let mut controller = AdaptiveController::new(
            AdaptiveSettings::default(),
            80.0,
            vec![0, 1],
            2,
            counts.clone(),
            4.0,
        );
        controller.start();
        // 75% in bar 0 enters bar practice; bar 1 is a rest.
        let decision =
            controller.observe(&assessment_attempt(&[0, 1], 80.0, &counts, 4.0, 3, 0, 0));
        assert_eq!(decision.phase, AdaptivePhase::BarPractice);
        assert_eq!(decision.bars, vec![0], "the rest bar has no failures");
        let decision = controller.observe(&clean_attempt(&[0], 56.0, &counts, 4.0));
        assert_eq!(decision.action, AdaptiveAction::AdvanceBar);
        assert_eq!(
            decision.bars,
            vec![1],
            "the rest bar is the next guided bar"
        );
        let decision = controller.observe(&attempt(&[1], 56.0, Vec::new(), 0));
        assert_eq!(decision.action, AdaptiveAction::BeginConsolidation);
        assert_eq!(decision.phase, AdaptivePhase::Consolidation);
    }

    /// Decision property: weak-bar focus wraps the whole selection instead of
    /// skipping the bars before the most difficult one.
    #[test]
    fn weak_bar_focus_wraps_the_whole_selection() {
        let mut controller = make_controller();
        controller.bar_failures[2] = 5;
        controller.enter_bar_practice();
        assert_eq!(controller.guided_bars, vec![2, 3, 0, 1]);
        assert_eq!(controller.guided_index, 0);
        for (position, bar) in [2usize, 3, 0, 1].into_iter().enumerate() {
            let decision = controller.observe(&clean_attempt(&[bar], 80.0, &counts4(), 4.0));
            if position < 3 {
                assert_eq!(decision.action, AdaptiveAction::AdvanceBar, "bar {bar}");
            } else {
                assert_eq!(decision.action, AdaptiveAction::BeginConsolidation);
            }
        }
    }

    /// Decision property: entering remediation through the public observe path
    /// with a nonzero focus bar announces that bar first and then covers every
    /// selected bar exactly once instead of skipping the rotated tail.
    #[test]
    fn remediation_entry_announces_focus_bar_and_covers_every_bar() {
        let mut controller = make_controller();
        controller.start();
        controller.bar_failures[2] = 5;
        let decision = controller.observe(&assessment_attempt(
            &[0, 1, 2, 3],
            80.0,
            &counts4(),
            4.0,
            10,
            0,
            0,
        ));
        assert_eq!(decision.phase, AdaptivePhase::BarPractice);
        assert_eq!(
            decision.bars,
            vec![2],
            "the announced bar is the focused bar, not bar 0"
        );
        let mut visited = vec![decision.bars[0]];
        for _ in 0..3 {
            let decision = controller.observe(&clean_attempt(
                &[visited[visited.len() - 1]],
                72.0,
                &counts4(),
                4.0,
            ));
            assert_eq!(decision.action, AdaptiveAction::AdvanceBar);
            visited.push(decision.bars[0]);
        }
        assert_eq!(visited, vec![2, 3, 0, 1], "every bar is covered once");
    }
}
