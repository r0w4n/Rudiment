//! Reusable learning mechanisms, independent of any progression policy.
//!
//! A mechanism answers an evidence question ("is there sustained success?",
//! "which bars keep failing?", "is this tolerance safe?") without deciding what
//! to practise next. Policies compose these operations; swapping a policy does
//! not require changing them.

use crate::Judgement;
use crate::precision::{
    PRECISION_MAX_TOLERANCE_MS, PRECISION_MIN_MATCHED_FRACTION, PRECISION_MIN_TOLERANCE_MS,
    project_judgement,
};

use super::observation::{CanonicalAttemptResult, CanonicalWindows, PracticeConditions};
use super::state::{AttemptRecord, EvidenceSummary, EvidenceWindow, LearningState};

const BPM_EPSILON: f64 = 1e-6;
const TOLERANCE_EPSILON_MS: f64 = 1e-9;

/// Configurable acceptance criteria for "this is demonstrated".
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AcceptanceCriteria {
    pub min_attempts: u32,
    pub min_accuracy_pct: f64,
    pub min_consistent_attempts: u32,
    pub require_clean: bool,
}

impl Default for AcceptanceCriteria {
    fn default() -> Self {
        Self {
            min_attempts: 3,
            min_accuracy_pct: 95.0,
            min_consistent_attempts: 2,
            require_clean: true,
        }
    }
}

impl AcceptanceCriteria {
    pub fn validate(&self) -> Result<(), MechanismError> {
        if self.min_attempts == 0 || self.min_consistent_attempts == 0 {
            return Err(MechanismError::ZeroAttemptThreshold);
        }
        if self.min_consistent_attempts > self.min_attempts {
            return Err(MechanismError::ConsistencyExceedsAttempts);
        }
        if !self.min_accuracy_pct.is_finite() || !(0.0..=100.0).contains(&self.min_accuracy_pct) {
            return Err(MechanismError::InvalidAccuracyThreshold);
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MechanismError {
    ZeroAttemptThreshold,
    ConsistencyExceedsAttempts,
    InvalidAccuracyThreshold,
    InvertedSustainThresholds,
}

/// Result of applying acceptance criteria to the evidence window.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Acceptance {
    InsufficientEvidence {
        attempts: u32,
    },
    Accepted {
        attempts: u32,
        mean_accuracy_pct: f64,
    },
    Rejected {
        reason: RejectionReason,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RejectionReason {
    LowAccuracy,
    NotClean,
    Inconsistent,
}

/// Trailing evidence pattern.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sustained {
    None,
    Success { attempts: u32 },
    Difficulty { attempts: u32 },
}

/// Why a section needs practice. A reason describes the evidence, not an
/// inferred cause: repeated identical bars may still be endurance or context.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PracticeAreaReason {
    RepeatedFailures,
    WrongInstrument,
    ExcessHits,
}

/// A contiguous, musically meaningful section identified from bar evidence.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PracticeArea {
    pub range: super::observation::BarRange,
    pub failed_required: usize,
    pub wrong_instrument: usize,
    pub extra: usize,
    pub reason: PracticeAreaReason,
}

/// Bars that share one conservative expected-content key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepeatedPattern {
    pub key: u64,
    pub bars: Vec<usize>,
    pub failed_required: usize,
    pub wrong_instrument: usize,
}

/// Group repeated musical patterns conservatively.
///
/// Only bars whose caller-supplied expected-content keys are equal are
/// equivalent; a bar without a key is never grouped. Groups are ordered by
/// accumulated failure evidence, then by key, so a policy can choose the most
/// demanding repeated pattern without inferring a cause. A pattern that merely
/// looks similar in performance is not merged.
pub fn repeated_pattern_groups(state: &LearningState) -> Vec<RepeatedPattern> {
    use std::collections::{BTreeMap, BTreeSet};

    let mut groups: BTreeMap<u64, (BTreeSet<usize>, usize, usize)> = BTreeMap::new();
    for attempt in state.attempts() {
        let keys: BTreeMap<usize, u64> = attempt
            .patterns
            .iter()
            .map(|pattern| (pattern.bar, pattern.key))
            .collect();
        for pattern in &attempt.patterns {
            groups.entry(pattern.key).or_default().0.insert(pattern.bar);
        }
        for failure in &attempt.bar_failures {
            if let Some(key) = keys.get(&failure.bar) {
                let entry = groups.entry(*key).or_default();
                entry.1 += failure.failed_required;
                entry.2 += failure.wrong_instrument;
            }
        }
    }

    let mut patterns: Vec<RepeatedPattern> = groups
        .into_iter()
        .filter(|(_, (bars, _, _))| bars.len() >= 2)
        .map(
            |(key, (bars, failed_required, wrong_instrument))| RepeatedPattern {
                key,
                bars: bars.into_iter().collect(),
                failed_required,
                wrong_instrument,
            },
        )
        .collect();
    patterns.sort_by(|a, b| {
        b.failed_required
            .cmp(&a.failed_required)
            .then_with(|| a.key.cmp(&b.key))
    });
    patterns
}

/// Where a practice area sits relative to the selected section boundaries.
///
/// This is descriptive: a failure near an entry or exit transition is
/// *consistent* with a transition problem, but the evidence cannot prove that
/// cause. The policy may therefore prefer the transition when choosing what to
/// isolate, without asserting why it failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TransitionDiagnosis {
    pub touches_entry: bool,
    pub touches_exit: bool,
    pub interior: bool,
}

/// Classify a practice area against the selection it was performed in.
pub fn diagnose_transition(
    area: PracticeArea,
    selection: super::observation::BarRange,
) -> TransitionDiagnosis {
    let touches_entry = area.range.start <= selection.start;
    let touches_exit = area.range.end >= selection.end;
    TransitionDiagnosis {
        touches_entry,
        touches_exit,
        interior: !touches_entry && !touches_exit,
    }
}

/// Familiarisation attempts still required before progression assessment.
pub fn familiarisation_remaining(completed: u32, required: u32) -> u32 {
    required.saturating_sub(completed)
}

/// Whether the attempt's tempo differs from the previous recorded conditions.
pub fn tempo_changed(previous: Option<PracticeConditions>, current: PracticeConditions) -> bool {
    previous.is_some_and(|previous| (previous.bpm - current.bpm).abs() > BPM_EPSILON)
}

/// Whether any difficulty dimension differs from the previous conditions.
///
/// Policies use this to hold after a tempo, metronome or practice-tolerance
/// change until enough comparable attempts exist; precision uses
/// [`tempo_changed`] because only tempo changes invalidate a timing estimate.
pub fn conditions_changed(
    previous: Option<PracticeConditions>,
    current: PracticeConditions,
) -> bool {
    previous.is_some_and(|previous| !previous.comparable_with(current))
}

/// Apply acceptance criteria to the comparable evidence at `current`
/// conditions.
///
/// Only the contiguous trailing run of attempts performed under the same
/// conditions counts; an attempt after a tempo, metronome or tolerance change
/// starts a fresh run and cannot inherit the previous run's evidence.
pub fn evaluate_acceptance(
    criteria: &AcceptanceCriteria,
    evidence: &EvidenceWindow,
    current: PracticeConditions,
) -> Acceptance {
    let comparable = evidence.comparable_tail(current);
    let summary = EvidenceSummary::from_samples(comparable);
    if summary.attempts < criteria.min_attempts {
        return Acceptance::InsufficientEvidence {
            attempts: summary.attempts,
        };
    }
    let mean = summary.mean_accuracy_pct.unwrap_or(0.0);
    if mean < criteria.min_accuracy_pct {
        return Acceptance::Rejected {
            reason: RejectionReason::LowAccuracy,
        };
    }
    if criteria.require_clean && summary.clean_attempts < criteria.min_consistent_attempts {
        return Acceptance::Rejected {
            reason: RejectionReason::NotClean,
        };
    }
    let consistent = comparable
        .iter()
        .rev()
        .take_while(|sample| {
            sample.accuracy_pct >= criteria.min_accuracy_pct
                && (!criteria.require_clean || sample.clean)
        })
        .count() as u32;
    if consistent < criteria.min_consistent_attempts {
        return Acceptance::Rejected {
            reason: RejectionReason::Inconsistent,
        };
    }
    Acceptance::Accepted {
        attempts: summary.attempts,
        mean_accuracy_pct: mean,
    }
}

/// Detect a trailing run of comparable success or difficulty at `current`
/// conditions.
pub fn detect_sustained(
    evidence: &EvidenceWindow,
    success_threshold_pct: f64,
    difficulty_threshold_pct: f64,
    min_attempts: u32,
    current: PracticeConditions,
) -> Result<Sustained, MechanismError> {
    if !success_threshold_pct.is_finite()
        || !difficulty_threshold_pct.is_finite()
        || success_threshold_pct <= difficulty_threshold_pct
    {
        return Err(MechanismError::InvertedSustainThresholds);
    }
    let min_attempts = min_attempts.max(1);
    let comparable = evidence.comparable_tail(current);
    let success = comparable
        .iter()
        .rev()
        .take_while(|sample| sample.accuracy_pct >= success_threshold_pct && sample.clean)
        .count() as u32;
    if success >= min_attempts {
        return Ok(Sustained::Success { attempts: success });
    }
    let difficulty = comparable
        .iter()
        .rev()
        .take_while(|sample| {
            sample.accuracy_pct < difficulty_threshold_pct || sample.bar_failures > 0
        })
        .count() as u32;
    if difficulty >= min_attempts {
        return Ok(Sustained::Difficulty {
            attempts: difficulty,
        });
    }
    Ok(Sustained::None)
}

/// Consecutive tempo reductions at the tail of the attempt history. Policies
/// use this to avoid repeatedly lowering tempo for the same difficulty.
pub fn consecutive_tempo_reductions(state: &LearningState) -> u32 {
    let attempts = state.attempts();
    let mut reductions = 0;
    for pair in attempts.windows(2).rev() {
        if pair[1].conditions.bpm + BPM_EPSILON < pair[0].conditions.bpm {
            reductions += 1;
        } else {
            break;
        }
    }
    reductions
}

/// Identify contiguous practice areas from recorded bar failures.
///
/// Adjacent failing bars merge into one musically meaningful range; ranges are
/// capped and ordered by strongest evidence first. A bar must fail at least
/// `min_failures` times to be considered recurring.
pub fn identify_practice_areas(
    state: &LearningState,
    min_failures: u32,
    max_bars: usize,
) -> Vec<PracticeArea> {
    use std::collections::BTreeMap;

    let mut per_bar: BTreeMap<usize, (usize, usize, usize)> = BTreeMap::new();
    for attempt in state.attempts() {
        for failure in &attempt.bar_failures {
            let entry = per_bar.entry(failure.bar).or_insert((0, 0, 0));
            entry.0 += failure.failed_required;
            entry.1 += failure.wrong_instrument;
            entry.2 += failure.extra;
        }
    }

    let failing = per_bar
        .into_iter()
        .filter(|(_, (failed, wrong, extra))| {
            (*failed as u32) >= min_failures
                || (*wrong as u32) >= min_failures
                || (*extra as u32) >= min_failures
        })
        .collect::<Vec<_>>();

    let mut areas: Vec<PracticeArea> = Vec::new();
    for (bar, (failed, wrong, extra)) in failing {
        let reason = if wrong > 0 {
            PracticeAreaReason::WrongInstrument
        } else if extra > 0 {
            PracticeAreaReason::ExcessHits
        } else {
            PracticeAreaReason::RepeatedFailures
        };
        if let Some(last) = areas.last_mut()
            && last.range.end + 1 == bar
        {
            last.range.end = bar;
            last.failed_required += failed;
            last.wrong_instrument += wrong;
            last.extra += extra;
            if reason == PracticeAreaReason::WrongInstrument {
                last.reason = reason;
            }
            continue;
        }
        areas.push(PracticeArea {
            range: super::observation::BarRange::new(bar, bar),
            failed_required: failed,
            wrong_instrument: wrong,
            extra,
            reason,
        });
    }

    for area in &mut areas {
        area.range = area.range.capped(max_bars);
    }
    areas.sort_by(|a, b| {
        b.failed_required
            .cmp(&a.failed_required)
            .then_with(|| a.range.start.cmp(&b.range.start))
    });
    areas
}

/// A contiguous section that failed in repeated comparable attempts.
///
/// Unlike [`PracticeArea`], persistence is measured by how many *attempts*
/// contained a failure, so one very bad attempt cannot make a bar look
/// persistent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PersistentPracticeArea {
    pub range: super::observation::BarRange,
    pub failing_attempts: u32,
    pub failed_required: usize,
    pub wrong_instrument: usize,
    pub extra: usize,
    pub reason: PracticeAreaReason,
}

/// Identify contiguous sections whose bars failed in at least
/// `min_failing_attempts` separate comparable attempts.
///
/// Adjacent persistent bars merge into one musically meaningful range; distant
/// bars stay separate. Ranges are capped and ordered by persistence first.
pub fn identify_persistent_practice_areas(
    attempts: &[AttemptRecord],
    min_failing_attempts: u32,
    max_bars: usize,
) -> Vec<PersistentPracticeArea> {
    use std::collections::BTreeMap;

    let min_failing_attempts = min_failing_attempts.max(2) as usize;
    let mut per_bar: BTreeMap<usize, (usize, usize, usize, usize)> = BTreeMap::new();
    for attempt in attempts {
        // One attempt contributes at most one failure count per bar.
        let mut seen = std::collections::BTreeSet::new();
        for failure in &attempt.bar_failures {
            if !seen.insert(failure.bar) {
                continue;
            }
            let entry = per_bar.entry(failure.bar).or_insert((0, 0, 0, 0));
            entry.0 += 1;
            entry.1 += failure.failed_required;
            entry.2 += failure.wrong_instrument;
            entry.3 += failure.extra;
        }
    }

    let mut areas: Vec<PersistentPracticeArea> = Vec::new();
    for (bar, (failing, failed, wrong, extra)) in per_bar {
        if failing < min_failing_attempts {
            continue;
        }
        let reason = if wrong > 0 {
            PracticeAreaReason::WrongInstrument
        } else if extra > 0 {
            PracticeAreaReason::ExcessHits
        } else {
            PracticeAreaReason::RepeatedFailures
        };
        if let Some(last) = areas.last_mut()
            && last.range.end + 1 == bar
        {
            last.range.end = bar;
            last.failing_attempts = last.failing_attempts.max(failing as u32);
            last.failed_required += failed;
            last.wrong_instrument += wrong;
            last.extra += extra;
            if reason == PracticeAreaReason::WrongInstrument {
                last.reason = reason;
            }
            continue;
        }
        areas.push(PersistentPracticeArea {
            range: super::observation::BarRange::new(bar, bar),
            failing_attempts: failing as u32,
            failed_required: failed,
            wrong_instrument: wrong,
            extra,
            reason,
        });
    }

    for area in &mut areas {
        area.range = area.range.capped(max_bars);
    }
    areas.sort_by(|a, b| {
        b.failing_attempts
            .cmp(&a.failing_attempts)
            .then_with(|| b.failed_required.cmp(&a.failed_required))
            .then_with(|| a.range.start.cmp(&b.range.start))
    });
    areas
}

/// Canonical attempt attribution, used before any tolerance widening.
///
/// Misses, wrong instruments and extra hits make a low in-window fraction
/// unattributable to timing skill. Widening the practice window on such an
/// attempt would mistake absent or wrong notes for imprecise timing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AttemptQuality {
    pub expected: usize,
    pub matched: usize,
    pub clean: bool,
}

impl AttemptQuality {
    pub fn new(expected: usize, matched: usize, clean: bool) -> Self {
        Self {
            expected,
            matched,
            clean,
        }
    }

    pub fn from_canonical(canonical: CanonicalAttemptResult) -> Self {
        Self {
            expected: canonical.expected,
            matched: canonical.matched(),
            clean: canonical.is_clean(),
        }
    }

    pub fn matched_fraction(&self) -> f64 {
        if self.expected == 0 {
            0.0
        } else {
            self.matched as f64 / self.expected as f64
        }
    }

    /// Whether timing evidence may widen the practice tolerance. The gate is a
    /// mechanism invariant, not a policy option: an attempt with no expected
    /// notes, unclean hits or a low matched fraction never widens the window.
    pub fn attributable(&self) -> bool {
        self.expected > 0 && self.clean && self.matched_fraction() >= PRECISION_MIN_MATCHED_FRACTION
    }
}

/// Safe bounds for the practice-only timing tolerance.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PrecisionBounds {
    pub min_ms: f64,
    pub max_ms: f64,
}

impl Default for PrecisionBounds {
    fn default() -> Self {
        Self {
            min_ms: PRECISION_MIN_TOLERANCE_MS,
            max_ms: PRECISION_MAX_TOLERANCE_MS,
        }
    }
}

impl PrecisionBounds {
    pub fn validate(&self) -> Result<(), PrecisionError> {
        if !self.min_ms.is_finite() || !self.max_ms.is_finite() {
            return Err(PrecisionError::NonFinite);
        }
        if self.min_ms <= 0.0 || self.max_ms <= 0.0 || self.min_ms >= self.max_ms {
            return Err(PrecisionError::InvertedBounds);
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PrecisionError {
    NonFinite,
    InvertedBounds,
    AboveContextCap { requested: f64, cap: f64 },
}

/// How the practice tolerance moved at one attempt boundary.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrecisionMovementKind {
    Held,
    Tightened,
    Loosened,
    Unchanged,
}

/// Result of applying one tolerance request through the safety mechanism.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PrecisionApplication {
    pub tolerance_ms: f64,
    pub movement: PrecisionMovementKind,
    /// True when a safety or ownership rule overrode the request.
    pub held: bool,
}

/// Validates, bounds and projects practice-only timing tolerance.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct PrecisionMechanism {
    bounds: PrecisionBounds,
}

impl PrecisionMechanism {
    pub fn new(bounds: PrecisionBounds) -> Result<Self, PrecisionError> {
        bounds.validate()?;
        Ok(Self { bounds })
    }

    pub fn bounds(&self) -> PrecisionBounds {
        self.bounds
    }

    pub fn context_cap(&self, context_cap_ms: f64) -> f64 {
        if context_cap_ms.is_finite() {
            context_cap_ms.clamp(self.bounds.min_ms, self.bounds.max_ms)
        } else {
            self.bounds.max_ms
        }
    }

    /// Strict validation for a policy request: it must be finite and inside
    /// both the global bounds and the material context cap.
    pub fn validate_request(
        &self,
        requested_ms: f64,
        context_cap_ms: f64,
    ) -> Result<f64, PrecisionError> {
        if !requested_ms.is_finite() {
            return Err(PrecisionError::NonFinite);
        }
        let cap = self.context_cap(context_cap_ms);
        if !(self.bounds.min_ms..=cap).contains(&requested_ms) {
            return Err(PrecisionError::AboveContextCap {
                requested: requested_ms,
                cap,
            });
        }
        Ok(requested_ms)
    }

    /// Apply a request (or hold) at an attempt boundary. A tempo change always
    /// holds the previous tolerance, subject to the context cap: no tolerance
    /// adaptation happens across an incomparable boundary. Widening is also
    /// refused unless the attempt is attributable to timing skill
    /// ([`AttemptQuality::attributable`]).
    pub fn apply(
        &self,
        requested_ms: Option<f64>,
        previous_ms: f64,
        tempo_changed: bool,
        context_cap_ms: f64,
        quality: AttemptQuality,
    ) -> PrecisionApplication {
        let cap = self.context_cap(context_cap_ms);
        let previous = previous_ms.clamp(self.bounds.min_ms, cap);
        if tempo_changed {
            return PrecisionApplication {
                tolerance_ms: previous,
                movement: PrecisionMovementKind::Held,
                held: true,
            };
        }
        let Some(requested) = requested_ms else {
            return PrecisionApplication {
                tolerance_ms: previous,
                movement: PrecisionMovementKind::Unchanged,
                held: false,
            };
        };
        let mut requested = requested.clamp(self.bounds.min_ms, cap);
        let mut held = false;
        if requested > previous + TOLERANCE_EPSILON_MS && !quality.attributable() {
            requested = previous;
            held = true;
        }
        let movement = if held {
            PrecisionMovementKind::Unchanged
        } else if requested < previous - TOLERANCE_EPSILON_MS {
            PrecisionMovementKind::Tightened
        } else if requested > previous + TOLERANCE_EPSILON_MS {
            PrecisionMovementKind::Loosened
        } else {
            PrecisionMovementKind::Unchanged
        };
        PrecisionApplication {
            tolerance_ms: requested,
            movement,
            held,
        }
    }

    /// Practice-only feedback projection; delegates to the existing precision
    /// mechanism instead of introducing a second scorer.
    ///
    /// `canonical` supplies the attempt's recorded canonical windows, so the
    /// projection can never widen beyond the match window actually in effect
    /// for that attempt (a non-default scoring configuration included).
    pub fn project(
        &self,
        canonical: Judgement,
        error_ms: f64,
        tolerance_ms: f64,
        windows: CanonicalWindows,
    ) -> Judgement {
        project_judgement(canonical, error_ms, tolerance_ms, windows.match_ms)
    }
}

/// Which component may change the practice tolerance.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrecisionAuthority {
    /// The existing autonomous [`crate::precision::PrecisionTracker`].
    LegacyAutonomous,
    /// The adaptive learning policy.
    PolicyOwned,
}

/// Mutually exclusive precision authority. Exactly one owner exists at a time;
/// cutover is explicit and one-way within a session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PrecisionOwnership {
    authority: PrecisionAuthority,
}

impl Default for PrecisionOwnership {
    fn default() -> Self {
        Self::legacy()
    }
}

impl PrecisionOwnership {
    pub fn legacy() -> Self {
        Self {
            authority: PrecisionAuthority::LegacyAutonomous,
        }
    }

    pub fn policy_owned() -> Self {
        Self {
            authority: PrecisionAuthority::PolicyOwned,
        }
    }

    pub fn authority(&self) -> PrecisionAuthority {
        self.authority
    }

    /// One-way cutover. Returns true when the authority changed, false when it
    /// was already policy-owned (idempotent, never two owners).
    pub fn cut_over_to_policy(&mut self) -> bool {
        let changed = self.authority == PrecisionAuthority::LegacyAutonomous;
        self.authority = PrecisionAuthority::PolicyOwned;
        changed
    }

    /// Resolve one tolerance request through the single owning authority.
    #[allow(clippy::too_many_arguments)]
    pub fn command(
        &self,
        mechanism: &PrecisionMechanism,
        requested_ms: Option<f64>,
        previous_ms: f64,
        tempo_changed: bool,
        context_cap_ms: f64,
        quality: AttemptQuality,
    ) -> PrecisionCommand {
        let application = mechanism.apply(
            requested_ms,
            previous_ms,
            tempo_changed,
            context_cap_ms,
            quality,
        );
        // A request is ignored whenever the boundary refused to apply it: a
        // tempo change always holds, and the legacy authority ignores policy
        // requests while it owns the tolerance.
        if tempo_changed {
            return PrecisionCommand {
                owner: self.authority,
                tolerance_ms: application.tolerance_ms,
                movement: application.movement,
                policy_request_ignored: requested_ms.is_some(),
            };
        }
        if self.authority == PrecisionAuthority::LegacyAutonomous {
            let held = mechanism.apply(None, previous_ms, false, context_cap_ms, quality);
            return PrecisionCommand {
                owner: self.authority,
                tolerance_ms: held.tolerance_ms,
                movement: PrecisionMovementKind::Unchanged,
                policy_request_ignored: requested_ms.is_some(),
            };
        }
        PrecisionCommand {
            owner: self.authority,
            tolerance_ms: application.tolerance_ms,
            movement: application.movement,
            policy_request_ignored: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PrecisionCommand {
    pub owner: PrecisionAuthority,
    pub tolerance_ms: f64,
    pub movement: PrecisionMovementKind,
    pub policy_request_ignored: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::learning::observation::{
        AttemptObservation, BarObservation, BarPattern, BarRange, CanonicalAttemptResult,
        CanonicalWindows, MetronomeSupport,
    };
    use crate::learning::state::{EvidenceSample, LearningState};

    fn conditions(bpm: f64) -> PracticeConditions {
        PracticeConditions::new(bpm, MetronomeSupport::Off, 60.0, 100.0)
    }

    fn attributable() -> AttemptQuality {
        AttemptQuality::new(8, 8, true)
    }

    fn observation(attempt: u64, bpm: f64, perfect: usize, expected: usize) -> AttemptObservation {
        let mut observation =
            AttemptObservation::new(attempt, "exercise", BarRange::new(0, 1), conditions(bpm));
        observation.canonical = CanonicalAttemptResult {
            expected,
            perfect,
            ..CanonicalAttemptResult::default()
        };
        observation.bars = vec![BarObservation {
            bar: 0,
            expected,
            perfect,
            good: 0,
            early: 0,
            late: 0,
            missed: expected - perfect,
            extra: 0,
            wrong_instrument: 0,
            matched_errors_ms: vec![10.0; perfect],
        }];
        observation
    }

    #[test]
    fn sustained_success_and_difficulty_use_the_same_window() {
        let mut evidence = EvidenceWindow::new(8);
        for attempt in 1..=3 {
            evidence.push(EvidenceSample {
                attempt,
                accuracy_pct: 100.0,
                clean: true,
                bar_failures: 0,
                conditions: conditions(60.0),
            });
        }
        assert_eq!(
            detect_sustained(&evidence, 95.0, 80.0, 3, conditions(60.0)),
            Ok(Sustained::Success { attempts: 3 })
        );
        for attempt in 4..=6 {
            evidence.push(EvidenceSample {
                attempt,
                accuracy_pct: 70.0,
                clean: false,
                bar_failures: 2,
                conditions: conditions(60.0),
            });
        }
        assert_eq!(
            detect_sustained(&evidence, 95.0, 80.0, 3, conditions(60.0)),
            Ok(Sustained::Difficulty { attempts: 3 })
        );
        assert_eq!(
            detect_sustained(&evidence, 80.0, 95.0, 3, conditions(60.0)),
            Err(MechanismError::InvertedSustainThresholds)
        );
    }

    #[test]
    fn acceptance_distinguishes_insufficient_from_rejected_evidence() {
        let criteria = AcceptanceCriteria::default();
        let mut evidence = EvidenceWindow::new(8);
        assert_eq!(
            evaluate_acceptance(&criteria, &evidence, conditions(60.0)),
            Acceptance::InsufficientEvidence { attempts: 0 }
        );
        for attempt in 1..=3 {
            evidence.push(EvidenceSample {
                attempt,
                accuracy_pct: 70.0,
                clean: true,
                bar_failures: 0,
                conditions: conditions(60.0),
            });
        }
        assert_eq!(
            evaluate_acceptance(&criteria, &evidence, conditions(60.0)),
            Acceptance::Rejected {
                reason: RejectionReason::LowAccuracy
            }
        );
    }

    #[test]
    fn mixed_conditions_are_not_counted_as_comparable_evidence() {
        let mut evidence = EvidenceWindow::new(8);
        for attempt in 1..=3 {
            evidence.push(EvidenceSample {
                attempt,
                accuracy_pct: 100.0,
                clean: true,
                bar_failures: 0,
                conditions: conditions(60.0),
            });
        }
        // The current attempt is at a new tempo: the old run cannot support a
        // success conclusion, and mastery must wait for comparable attempts.
        assert_eq!(
            detect_sustained(&evidence, 95.0, 80.0, 3, conditions(65.0)),
            Ok(Sustained::None)
        );
        assert_eq!(
            evaluate_acceptance(&AcceptanceCriteria::default(), &evidence, conditions(65.0)),
            Acceptance::InsufficientEvidence { attempts: 0 }
        );
        // One comparable attempt is still short of the configured three.
        evidence.push(EvidenceSample {
            attempt: 4,
            accuracy_pct: 100.0,
            clean: true,
            bar_failures: 0,
            conditions: conditions(65.0),
        });
        assert_eq!(
            detect_sustained(&evidence, 95.0, 80.0, 3, conditions(65.0)),
            Ok(Sustained::None)
        );
        assert_eq!(
            evaluate_acceptance(&AcceptanceCriteria::default(), &evidence, conditions(65.0)),
            Acceptance::InsufficientEvidence { attempts: 1 }
        );
    }

    #[test]
    fn repeated_patterns_group_only_equal_expected_content_keys() {
        let mut state = LearningState::new(8);
        let mut attempt = observation(1, 60.0, 2, 4);
        attempt.patterns = vec![
            BarPattern { bar: 0, key: 7 },
            BarPattern { bar: 4, key: 7 },
            BarPattern { bar: 2, key: 9 },
        ];
        attempt.bars = vec![
            BarObservation {
                bar: 0,
                expected: 2,
                perfect: 0,
                good: 0,
                early: 0,
                late: 0,
                missed: 2,
                extra: 0,
                wrong_instrument: 0,
                matched_errors_ms: vec![],
            },
            BarObservation {
                bar: 4,
                expected: 2,
                perfect: 1,
                good: 0,
                early: 0,
                late: 0,
                missed: 1,
                extra: 0,
                wrong_instrument: 0,
                matched_errors_ms: vec![10.0],
            },
        ];
        state.record(&attempt, 0);
        let groups = repeated_pattern_groups(&state);
        assert_eq!(
            groups.len(),
            1,
            "a key seen in one bar is not a repeated pattern"
        );
        assert_eq!(groups[0].key, 7);
        assert_eq!(groups[0].bars, vec![0, 4]);
        assert_eq!(groups[0].failed_required, 3);
        assert_eq!(groups[0].wrong_instrument, 0);
    }

    #[test]
    fn transition_diagnosis_is_descriptive_about_boundaries() {
        let selection = BarRange::new(2, 9);
        let area = |start, end| PracticeArea {
            range: BarRange::new(start, end),
            failed_required: 1,
            wrong_instrument: 0,
            extra: 0,
            reason: PracticeAreaReason::RepeatedFailures,
        };
        let entry = diagnose_transition(area(2, 3), selection);
        assert!(entry.touches_entry);
        assert!(!entry.touches_exit);
        assert!(!entry.interior);
        let exit = diagnose_transition(area(8, 9), selection);
        assert!(exit.touches_exit);
        assert!(!exit.touches_entry);
        let interior = diagnose_transition(area(4, 5), selection);
        assert!(interior.interior);
        assert!(!interior.touches_entry && !interior.touches_exit);
    }

    #[test]
    fn practice_areas_merge_adjacent_bars_and_rank_by_evidence() {
        let mut state = LearningState::new(8);
        for attempt in 1..=3 {
            let mut observation = observation(attempt, 60.0, 2, 4);
            observation.bars = vec![
                BarObservation {
                    bar: 2,
                    expected: 2,
                    perfect: 0,
                    good: 0,
                    early: 0,
                    late: 0,
                    missed: 2,
                    extra: 0,
                    wrong_instrument: 0,
                    matched_errors_ms: vec![],
                },
                BarObservation {
                    bar: 3,
                    expected: 2,
                    perfect: 1,
                    good: 0,
                    early: 0,
                    late: 0,
                    missed: 0,
                    extra: 0,
                    wrong_instrument: 1,
                    matched_errors_ms: vec![20.0],
                },
            ];
            state.record(&observation, 0);
        }
        let areas = identify_practice_areas(&state, 2, 4);
        assert_eq!(areas.len(), 1);
        assert_eq!(areas[0].range, BarRange::new(2, 3));
        assert_eq!(areas[0].failed_required, 9);
        assert_eq!(areas[0].wrong_instrument, 3);
        assert_eq!(areas[0].reason, PracticeAreaReason::WrongInstrument);
    }

    #[test]
    fn tolerance_holds_across_a_tempo_change_and_respects_the_context_cap() {
        let mechanism = PrecisionMechanism::default();
        let held = mechanism.apply(Some(90.0), 50.0, true, 100.0, attributable());
        assert!(held.held);
        assert_eq!(held.tolerance_ms, 50.0);
        assert_eq!(held.movement, PrecisionMovementKind::Held);
        let tightened = mechanism.apply(Some(40.0), 50.0, false, 100.0, attributable());
        assert_eq!(tightened.tolerance_ms, 40.0);
        assert_eq!(tightened.movement, PrecisionMovementKind::Tightened);
        let capped = mechanism.apply(Some(95.0), 50.0, false, 40.0, attributable());
        assert_eq!(capped.tolerance_ms, 40.0);
        assert_eq!(capped.movement, PrecisionMovementKind::Unchanged);
    }

    #[test]
    fn unattributable_attempts_never_widen_the_practice_window() {
        let mechanism = PrecisionMechanism::default();
        // Misses: only 4 of 16 expected notes matched.
        let missed = mechanism.apply(
            Some(90.0),
            50.0,
            false,
            100.0,
            AttemptQuality::new(16, 4, true),
        );
        assert_eq!(missed.tolerance_ms, 50.0);
        assert_eq!(missed.movement, PrecisionMovementKind::Unchanged);
        assert!(missed.held);
        // Wrong instruments make the attempt unclean even at a high fraction.
        let wrong = mechanism.apply(
            Some(90.0),
            50.0,
            false,
            100.0,
            AttemptQuality::new(8, 8, false),
        );
        assert_eq!(wrong.tolerance_ms, 50.0);
        assert!(wrong.held);
        // Tightening is always safe and stays available.
        let tighten = mechanism.apply(
            Some(30.0),
            50.0,
            false,
            100.0,
            AttemptQuality::new(16, 4, true),
        );
        assert_eq!(tighten.tolerance_ms, 30.0);
        assert_eq!(tighten.movement, PrecisionMovementKind::Tightened);
    }

    #[test]
    fn projection_uses_the_attempts_recorded_canonical_window_as_ceiling() {
        let mechanism = PrecisionMechanism::default();
        let strict = CanonicalWindows {
            perfect_ms: 10.0,
            good_ms: 25.0,
            match_ms: 40.0,
        };
        // 60 ms is outside the recorded 40 ms canonical window but inside the
        // default 100 ms one: practice feedback may not outlive the standard
        // under which the attempt was actually judged.
        assert_eq!(
            mechanism.project(Judgement::Perfect, 60.0, 70.0, strict),
            Judgement::Perfect
        );
        assert_eq!(
            mechanism.project(Judgement::Perfect, 60.0, 70.0, CanonicalWindows::default()),
            Judgement::Good
        );
    }

    #[test]
    fn only_one_precision_authority_may_act() {
        let mechanism = PrecisionMechanism::default();
        let mut ownership = PrecisionOwnership::legacy();
        let legacy = ownership.command(&mechanism, Some(90.0), 50.0, false, 100.0, attributable());
        assert_eq!(legacy.owner, PrecisionAuthority::LegacyAutonomous);
        assert!(legacy.policy_request_ignored);
        assert_eq!(legacy.tolerance_ms, 50.0);
        let legacy_hold = ownership.command(&mechanism, None, 50.0, false, 100.0, attributable());
        assert!(!legacy_hold.policy_request_ignored);
        assert!(ownership.cut_over_to_policy());
        assert!(!ownership.cut_over_to_policy(), "cutover is idempotent");
        let policy = ownership.command(&mechanism, Some(90.0), 50.0, false, 100.0, attributable());
        assert_eq!(policy.owner, PrecisionAuthority::PolicyOwned);
        assert!(!policy.policy_request_ignored);
        assert_eq!(policy.tolerance_ms, 90.0);
        assert_eq!(policy.movement, PrecisionMovementKind::Loosened);
        // Even the policy owner holds across a tempo change, and the discarded
        // request is reported rather than silently applied.
        let held = ownership.command(&mechanism, Some(30.0), 90.0, true, 100.0, attributable());
        assert_eq!(held.movement, PrecisionMovementKind::Held);
        assert_eq!(held.tolerance_ms, 90.0);
        assert!(held.policy_request_ignored);
        let held_without_request =
            ownership.command(&mechanism, None, 90.0, true, 100.0, attributable());
        assert!(!held_without_request.policy_request_ignored);
    }

    #[test]
    fn same_canonical_observations_support_different_tolerance_policies() {
        use crate::{
            Articulation, ExpectedHit, Hand, InputSource, Instrument, ObservedHit, score_session,
        };

        let expected = (0..2)
            .map(|index| ExpectedHit {
                id: format!("hit-{index}"),
                tick: (f64::from(index) * 480.0) as u64,
                beat: f64::from(index),
                notation_beat: f64::from(index),
                raw_duration_ticks: None,
                notation_duration_beats: 0.25,
                instrument: Instrument::Snare,
                articulation: Articulation::default(),
                velocity: 100,
                accent: false,
                grace: false,
                hand: Hand::Unknown,
                channel: 0,
                note: 38,
            })
            .collect::<Vec<_>>();
        let observed = (0..2)
            .map(|index| ObservedHit {
                timestamp_ms: f64::from(index) * 1000.0 + 45.0,
                instrument: Instrument::Snare,
                articulation: Articulation::default(),
                velocity: 100,
                source: InputSource::Demo,
                raw_note: Some(38),
                raw_channel: Some(0),
            })
            .collect::<Vec<_>>();
        let baseline = score_session(&expected, &observed, 60.0, 0.0, 0.0);

        let mechanism = PrecisionMechanism::default();
        // Two tolerance policies over identical evidence: tighten vs hold.
        let tighten = mechanism.apply(Some(30.0), 60.0, false, 100.0, attributable());
        let hold = mechanism.apply(None, 60.0, false, 100.0, attributable());
        assert_eq!(tighten.movement, PrecisionMovementKind::Tightened);
        assert_eq!(hold.movement, PrecisionMovementKind::Unchanged);
        assert_ne!(tighten.tolerance_ms, hold.tolerance_ms);

        // Safe bounds hold for both policies.
        for application in [tighten, hold] {
            assert!(
                (mechanism.bounds().min_ms..=mechanism.bounds().max_ms)
                    .contains(&application.tolerance_ms)
            );
        }

        // Practice feedback differs; canonical judgement and summary do not.
        let canonical = baseline.results[0].judgement;
        let error = baseline.results[0].error_ms.unwrap();
        let tight_projection = mechanism.project(
            canonical,
            error,
            tighten.tolerance_ms,
            CanonicalWindows::default(),
        );
        let wide_projection = mechanism.project(
            canonical,
            error,
            hold.tolerance_ms,
            CanonicalWindows::default(),
        );
        assert_ne!(tight_projection, wide_projection);
        assert_eq!(canonical, crate::ScoringConfig::default().classify(error));
        assert_eq!(
            score_session(&expected, &observed, 60.0, 0.0, 0.0),
            baseline
        );

        // Both policies explicitly hold across a tempo change.
        for requested in [Some(30.0), None] {
            let held = mechanism.apply(requested, 60.0, true, 100.0, attributable());
            assert_eq!(held.movement, PrecisionMovementKind::Held);
            assert_eq!(held.tolerance_ms, 60.0);
        }
    }

    #[test]
    fn consecutive_tempo_reductions_are_counted_at_the_tail_only() {
        let mut state = LearningState::new(8);
        state.record(&observation(1, 100.0, 4, 4), 0);
        state.record(&observation(2, 90.0, 4, 4), 0);
        state.record(&observation(3, 80.0, 4, 4), 0);
        assert_eq!(consecutive_tempo_reductions(&state), 2);
        state.record(&observation(4, 85.0, 4, 4), 0);
        assert_eq!(consecutive_tempo_reductions(&state), 0);
    }
}
