//! Practice support progression for the targeted trial (#365).
//!
//! Support is a policy over the shared precision and metronome mechanisms, not
//! a second controller: it decides *whether* to add or remove metronome support
//! and to widen or tighten the practice-only timing window. The existing
//! execution layer applies the change at a musical boundary and canonical
//! scoring is never involved: only practice feedback changes.
//!
//! Two rules keep the progression honest:
//!
//! * **one dimension at a time** - metronome support or practice tolerance,
//!   never both in one decision;
//! * **an easier condition is not competence** - the progression records the
//!   actual conditions, removes support only after sustained clean success and
//!   widens the window only for attempts attributable to timing skill (misses,
//!   wrong instruments and extra hits are never timing evidence).
//!
//! Settings stay stable during familiarisation and comparable repetitions:
//! the caller only feeds assessed, comparable attempts, and a change requires a
//! full sustained run in one direction. Any change resets both runs, so a
//! single poor attempt cannot reverse a just-completed decision.

use super::mechanisms::{AttemptQuality, PrecisionMechanism};
use super::observation::MetronomeSupport;

const TOLERANCE_EPSILON_MS: f64 = 1e-9;

/// Documented, configurable support choices.
///
/// The defaults are engineering hypotheses, not validated constants. The
/// tolerance bounds mirror [`super::mechanisms::PrecisionBounds`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SupportProgressionConfig {
    pub min_tolerance_ms: f64,
    pub max_tolerance_ms: f64,
    /// How much one tolerance change moves.
    pub tolerance_step_ms: f64,
    /// Consecutive qualifying attempts before support is reduced.
    pub sustained_success_attempts: u32,
    /// Consecutive difficult attempts before support is added.
    pub sustained_difficulty_attempts: u32,
    /// Accuracy (and cleanliness) that counts as success.
    pub success_accuracy_pct: f64,
    /// Accuracy below which an attempt counts as difficulty.
    pub difficulty_accuracy_pct: f64,
    /// On success, restore the intended timing precision before removing the
    /// extra metronome support. When false the extra metronome is removed
    /// first. Either way only one dimension changes per decision.
    pub prefer_precision_first: bool,
}

impl Default for SupportProgressionConfig {
    fn default() -> Self {
        Self {
            min_tolerance_ms: 20.0,
            max_tolerance_ms: 100.0,
            tolerance_step_ms: 8.0,
            sustained_success_attempts: 3,
            sustained_difficulty_attempts: 3,
            success_accuracy_pct: 95.0,
            difficulty_accuracy_pct: 80.0,
            prefer_precision_first: true,
        }
    }
}

impl SupportProgressionConfig {
    pub fn validate(self) -> Result<Self, SupportConfigError> {
        if !self.min_tolerance_ms.is_finite()
            || !self.max_tolerance_ms.is_finite()
            || !self.tolerance_step_ms.is_finite()
            || !self.success_accuracy_pct.is_finite()
            || !self.difficulty_accuracy_pct.is_finite()
        {
            return Err(SupportConfigError::NonFinite);
        }
        if self.min_tolerance_ms <= 0.0 || self.min_tolerance_ms >= self.max_tolerance_ms {
            return Err(SupportConfigError::InvertedToleranceRange);
        }
        if self.tolerance_step_ms <= 0.0 {
            return Err(SupportConfigError::NonPositiveToleranceStep);
        }
        if self.sustained_success_attempts == 0 || self.sustained_difficulty_attempts == 0 {
            return Err(SupportConfigError::ZeroSustainedAttempts);
        }
        if !(0.0..=100.0).contains(&self.difficulty_accuracy_pct)
            || !(0.0..=100.0).contains(&self.success_accuracy_pct)
            || self.difficulty_accuracy_pct >= self.success_accuracy_pct
        {
            return Err(SupportConfigError::InvalidAccuracyThresholds);
        }
        Ok(self)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SupportConfigError {
    NonFinite,
    InvertedToleranceRange,
    NonPositiveToleranceStep,
    ZeroSustainedAttempts,
    InvalidAccuracyThresholds,
}

/// The two independent practice-support dimensions in effect together.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SupportConditions {
    /// Practice-only feedback tolerance. Never the canonical match window.
    pub tolerance_ms: f64,
    pub metronome: MetronomeSupport,
}

impl SupportConditions {
    pub fn new(tolerance_ms: f64, metronome: MetronomeSupport) -> Self {
        Self {
            tolerance_ms,
            metronome,
        }
    }

    /// Same practice conditions, using the same floating-point tolerance as the
    /// observation comparability check.
    pub fn comparable_with(self, other: Self) -> bool {
        (self.tolerance_ms - other.tolerance_ms).abs() <= TOLERANCE_EPSILON_MS
            && self.metronome == other.metronome
    }
}

/// Which support dimension a change touched. Exactly one per change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SupportDimension {
    Metronome,
    PracticeTolerance,
}

/// Why support changed. Describes the evidence-driven reason, not a cause of
/// the performer's errors.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SupportChangeReason {
    TightenPrecision,
    RemoveMetronome,
    AddMetronome,
    WidenPrecision,
}

/// One applied support change with the actual before/after conditions.
#[derive(Debug, Clone, PartialEq)]
pub struct SupportChange {
    pub dimension: SupportDimension,
    pub from: SupportConditions,
    pub to: SupportConditions,
    pub reason: SupportChangeReason,
    pub explanation: String,
}

/// What one assessed, comparable attempt produced for the support plan.
#[derive(Debug, Clone, PartialEq)]
pub enum SupportEvent {
    /// No change yet: the sustained run is still forming.
    Holding {
        support: SupportConditions,
        success_streak: u32,
        difficulty_streak: u32,
    },
    /// Exactly one dimension changed at this boundary.
    Changed(SupportChange),
    /// Support is at the intended conditions: no further support change is
    /// justified, so tempo progression may resume.
    AtIntended { support: SupportConditions },
}

/// Monotonic-in-intent support plan for one focused trial.
///
/// `intended` is the condition to demonstrate competence under (the original
/// settings), `original` is what must be restored on exit, and `current` is
/// what the next attempt runs with. Extra support may sit above `intended`
/// (for example a subdivision click) but is always removed before the trial
/// concludes.
#[derive(Debug, Clone, PartialEq)]
pub struct SupportProgression {
    config: SupportProgressionConfig,
    intended: SupportConditions,
    original: SupportConditions,
    current: SupportConditions,
    success_streak: u32,
    difficulty_streak: u32,
    changes: u32,
}

impl SupportProgression {
    /// Start from the original conditions, aiming to demonstrate competence at
    /// `intended` and to restore `original` on exit.
    pub fn start(
        config: SupportProgressionConfig,
        intended: SupportConditions,
        original: SupportConditions,
    ) -> Result<Self, SupportConfigError> {
        let config = config.validate()?;
        if !intended.tolerance_ms.is_finite()
            || !original.tolerance_ms.is_finite()
            || intended.tolerance_ms <= 0.0
            || original.tolerance_ms <= 0.0
        {
            return Err(SupportConfigError::NonFinite);
        }
        Ok(Self {
            config,
            intended,
            original,
            current: original,
            success_streak: 0,
            difficulty_streak: 0,
            changes: 0,
        })
    }

    pub fn config(&self) -> SupportProgressionConfig {
        self.config
    }

    pub fn intended(&self) -> SupportConditions {
        self.intended
    }

    pub fn original(&self) -> SupportConditions {
        self.original
    }

    pub fn current(&self) -> SupportConditions {
        self.current
    }

    pub fn success_streak(&self) -> u32 {
        self.success_streak
    }

    pub fn difficulty_streak(&self) -> u32 {
        self.difficulty_streak
    }

    pub fn changes(&self) -> u32 {
        self.changes
    }

    /// True when no extra support remains above the intended conditions.
    pub fn at_intended(&self) -> bool {
        (self.current.tolerance_ms - self.intended.tolerance_ms).abs() <= TOLERANCE_EPSILON_MS
            && self.current.metronome == self.intended.metronome
    }

    /// Consume one assessed, comparable attempt.
    ///
    /// `quality` is the canonical attribution of the attempt; it gates widening
    /// so absent or wrong notes can never be mistaken for timing imprecision.
    /// `context_cap_ms` is the material safety cap at this tempo.
    pub fn observe(
        &mut self,
        accuracy_pct: f64,
        clean: bool,
        quality: AttemptQuality,
        context_cap_ms: f64,
    ) -> SupportEvent {
        if !accuracy_pct.is_finite() {
            return self.holding();
        }
        let success = clean && accuracy_pct >= self.config.success_accuracy_pct;
        let difficulty = accuracy_pct < self.config.difficulty_accuracy_pct;
        if success {
            self.success_streak = self.success_streak.saturating_add(1);
            self.difficulty_streak = 0;
            if self.success_streak >= self.config.sustained_success_attempts {
                if let Some(change) = self.reduce_support() {
                    return SupportEvent::Changed(change);
                }
                if self.at_intended() {
                    return SupportEvent::AtIntended {
                        support: self.current,
                    };
                }
            }
        } else if difficulty {
            self.difficulty_streak = self.difficulty_streak.saturating_add(1);
            self.success_streak = 0;
            if self.difficulty_streak >= self.config.sustained_difficulty_attempts
                && let Some(change) = self.add_support(quality, context_cap_ms)
            {
                return SupportEvent::Changed(change);
            }
        } else {
            // Neither clear success nor clear difficulty: no evidence for a
            // change in either direction, so both runs restart.
            self.success_streak = 0;
            self.difficulty_streak = 0;
        }
        self.holding()
    }

    /// Put the original conditions back on cancellation/exit.
    pub fn restore(&mut self) -> SupportConditions {
        self.current = self.original;
        self.success_streak = 0;
        self.difficulty_streak = 0;
        self.current
    }

    fn holding(&self) -> SupportEvent {
        SupportEvent::Holding {
            support: self.current,
            success_streak: self.success_streak,
            difficulty_streak: self.difficulty_streak,
        }
    }

    /// On sustained success, move one step back towards the intended
    /// conditions. Returns `None` when there is nothing left to restore.
    fn reduce_support(&mut self) -> Option<SupportChange> {
        // The next tolerance is clamped to the intended value and the
        // configured minimum, so it can equal the current one (for example
        // when a custom configuration sets an intended tolerance below the
        // minimum). Only report a change that actually moves the condition;
        // otherwise try the metronome dimension and finally hold.
        let tolerance_next = (self.current.tolerance_ms - self.config.tolerance_step_ms)
            .max(self.intended.tolerance_ms)
            .max(self.config.min_tolerance_ms);
        let can_tighten = tolerance_next < self.current.tolerance_ms - TOLERANCE_EPSILON_MS;
        let can_remove_metronome = self.current.metronome > self.intended.metronome;
        if !can_tighten && !can_remove_metronome {
            return None;
        }
        let tighten = if can_tighten && can_remove_metronome {
            self.config.prefer_precision_first
        } else {
            can_tighten
        };
        if tighten {
            let from = self.current;
            let next = tolerance_next;
            self.current.tolerance_ms = next;
            Some(self.record_change(
                SupportDimension::PracticeTolerance,
                from,
                SupportChangeReason::TightenPrecision,
                format!(
                    "Sustained clean success: tightening the practice-only window {:.0} → {:.0} ms before raising tempo.",
                    from.tolerance_ms, next
                ),
            ))
        } else {
            let from = self.current;
            let next = metronome_down(from.metronome)
                .filter(|next| *next >= self.intended.metronome)
                .unwrap_or(self.intended.metronome);
            self.current.metronome = next;
            Some(self.record_change(
                SupportDimension::Metronome,
                from,
                SupportChangeReason::RemoveMetronome,
                format!(
                    "Sustained clean success: reducing metronome support {} → {}.",
                    from.metronome.label(),
                    next.label()
                ),
            ))
        }
    }

    /// On sustained difficulty, add one step of support. Metronome support
    /// comes first; the practice window widens only for attributable timing
    /// evidence and never beyond the material context cap.
    fn add_support(
        &mut self,
        quality: AttemptQuality,
        context_cap_ms: f64,
    ) -> Option<SupportChange> {
        if let Some(next) = metronome_up(self.current.metronome) {
            let from = self.current;
            self.current.metronome = next;
            return Some(self.record_change(
                SupportDimension::Metronome,
                from,
                SupportChangeReason::AddMetronome,
                format!(
                    "Sustained difficulty: adding metronome support {} → {} before changing tempo.",
                    from.metronome.label(),
                    next.label()
                ),
            ));
        }
        let cap = PrecisionMechanism::default().context_cap(context_cap_ms);
        let ceiling = self.config.max_tolerance_ms.min(cap);
        if quality.attributable() && self.current.tolerance_ms < ceiling - TOLERANCE_EPSILON_MS {
            let from = self.current;
            let next = (from.tolerance_ms + self.config.tolerance_step_ms).min(ceiling);
            self.current.tolerance_ms = next;
            return Some(self.record_change(
                SupportDimension::PracticeTolerance,
                from,
                SupportChangeReason::WidenPrecision,
                format!(
                    "Sustained attributable timing difficulty: widening the practice-only window {:.0} → {:.0} ms (cap {:.0} ms).",
                    from.tolerance_ms, next, cap
                ),
            ));
        }
        None
    }

    fn record_change(
        &mut self,
        dimension: SupportDimension,
        from: SupportConditions,
        reason: SupportChangeReason,
        explanation: String,
    ) -> SupportChange {
        self.success_streak = 0;
        self.difficulty_streak = 0;
        self.changes = self.changes.saturating_add(1);
        SupportChange {
            dimension,
            from,
            to: self.current,
            reason,
            explanation,
        }
    }
}

fn metronome_up(support: MetronomeSupport) -> Option<MetronomeSupport> {
    match support {
        MetronomeSupport::Off => Some(MetronomeSupport::Click),
        MetronomeSupport::Click => Some(MetronomeSupport::Subdivision),
        MetronomeSupport::Subdivision => None,
    }
}

fn metronome_down(support: MetronomeSupport) -> Option<MetronomeSupport> {
    match support {
        MetronomeSupport::Subdivision => Some(MetronomeSupport::Click),
        MetronomeSupport::Click => Some(MetronomeSupport::Off),
        MetronomeSupport::Off => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config() -> SupportProgressionConfig {
        SupportProgressionConfig::default()
    }

    fn plan(intended: SupportConditions, original: SupportConditions) -> SupportProgression {
        SupportProgression::start(config(), intended, original).unwrap()
    }

    fn attributable() -> AttemptQuality {
        AttemptQuality::new(8, 8, true)
    }

    fn observe_success(plan: &mut SupportProgression) -> SupportEvent {
        let mut event = SupportEvent::Holding {
            support: plan.current(),
            success_streak: 0,
            difficulty_streak: 0,
        };
        for _ in 0..config().sustained_success_attempts {
            event = plan.observe(100.0, true, attributable(), 100.0);
        }
        event
    }

    fn observe_difficulty(plan: &mut SupportProgression, quality: AttemptQuality) -> SupportEvent {
        let mut event = SupportEvent::Holding {
            support: plan.current(),
            success_streak: 0,
            difficulty_streak: 0,
        };
        for _ in 0..config().sustained_difficulty_attempts {
            event = plan.observe(50.0, quality.clean, quality, 100.0);
            if matches!(event, SupportEvent::Changed(_)) {
                return event;
            }
        }
        event
    }

    const INTENDED: SupportConditions = SupportConditions {
        tolerance_ms: 40.0,
        metronome: MetronomeSupport::Off,
    };
    const ORIGINAL: SupportConditions = SupportConditions {
        tolerance_ms: 80.0,
        metronome: MetronomeSupport::Click,
    };

    #[test]
    fn sustained_difficulty_adds_metronome_before_touching_tolerance() {
        let mut plan = plan(INTENDED, ORIGINAL);
        let SupportEvent::Changed(change) = observe_difficulty(&mut plan, attributable()) else {
            panic!("expected a support change");
        };
        assert_eq!(change.dimension, SupportDimension::Metronome);
        assert_eq!(change.reason, SupportChangeReason::AddMetronome);
        assert_eq!(change.to.metronome, MetronomeSupport::Subdivision);
        assert_eq!(
            change.to.tolerance_ms, ORIGINAL.tolerance_ms,
            "only one dimension changes"
        );
        assert!(!change.explanation.is_empty());
    }

    #[test]
    fn sustained_difficulty_widens_only_for_attributable_timing() {
        // Metronome already at the maximum support level.
        let original = SupportConditions {
            tolerance_ms: 40.0,
            metronome: MetronomeSupport::Subdivision,
        };
        let mut plan = plan(INTENDED, original);
        let unattributable = AttemptQuality::new(16, 4, false);
        assert!(matches!(
            observe_difficulty(&mut plan, unattributable),
            SupportEvent::Holding { .. }
        ));
        assert_eq!(plan.current().tolerance_ms, 40.0);
        let SupportEvent::Changed(change) = observe_difficulty(&mut plan, attributable()) else {
            panic!("expected a tolerance change");
        };
        assert_eq!(change.dimension, SupportDimension::PracticeTolerance);
        assert_eq!(change.reason, SupportChangeReason::WidenPrecision);
        assert_eq!(change.to.tolerance_ms, 48.0);
    }

    #[test]
    fn widening_respects_the_context_cap() {
        let original = SupportConditions {
            tolerance_ms: 40.0,
            metronome: MetronomeSupport::Subdivision,
        };
        let mut plan = plan(INTENDED, original);
        let SupportEvent::Changed(change) = observe_difficulty(&mut plan, attributable()) else {
            panic!("expected a tolerance change");
        };
        assert_eq!(change.to.tolerance_ms, 48.0);
        // The material cap is below the configured maximum.
        let mut capped = plan.clone();
        for _ in 0..config().sustained_difficulty_attempts {
            capped.observe(50.0, true, attributable(), 50.0);
        }
        assert!(capped.current().tolerance_ms <= 50.0);
    }

    #[test]
    fn sustained_success_tightens_precision_before_removing_metronome() {
        let mut plan = plan(INTENDED, ORIGINAL);
        let SupportEvent::Changed(change) = observe_success(&mut plan) else {
            panic!("expected a support change");
        };
        assert_eq!(change.dimension, SupportDimension::PracticeTolerance);
        assert_eq!(change.reason, SupportChangeReason::TightenPrecision);
        assert_eq!(change.to.tolerance_ms, 72.0);
        assert_eq!(
            change.to.metronome,
            MetronomeSupport::Click,
            "metronome holds while precision is restored"
        );
    }

    #[test]
    fn metronome_can_be_preferred_first_and_is_still_one_dimension() {
        let config = SupportProgressionConfig {
            prefer_precision_first: false,
            ..config()
        };
        let mut plan = SupportProgression::start(config, INTENDED, ORIGINAL).unwrap();
        let SupportEvent::Changed(change) = observe_success(&mut plan) else {
            panic!("expected a support change");
        };
        assert_eq!(change.dimension, SupportDimension::Metronome);
        assert_eq!(change.reason, SupportChangeReason::RemoveMetronome);
        assert_eq!(change.to.metronome, MetronomeSupport::Off);
        assert_eq!(change.to.tolerance_ms, 80.0);
    }

    #[test]
    fn repeated_success_restores_every_extra_support_then_reports_intended() {
        let mut plan = plan(INTENDED, ORIGINAL);
        for _ in 0..12 {
            let _ = observe_success(&mut plan);
            if plan.at_intended() {
                break;
            }
        }
        assert!(plan.at_intended());
        assert_eq!(plan.current(), INTENDED);
        assert_eq!(
            observe_success(&mut plan),
            SupportEvent::AtIntended { support: INTENDED }
        );
        // Five tolerance steps (80 → 40 ms) plus one metronome step.
        assert_eq!(plan.changes(), 6);
    }

    #[test]
    fn isolated_failure_resets_the_success_run_without_a_change() {
        let mut plan = plan(INTENDED, ORIGINAL);
        plan.observe(100.0, true, attributable(), 100.0);
        plan.observe(100.0, true, attributable(), 100.0);
        assert!(matches!(
            plan.observe(40.0, true, attributable(), 100.0),
            SupportEvent::Holding { .. }
        ));
        assert_eq!(plan.success_streak(), 0);
        assert_eq!(plan.current(), ORIGINAL, "no change after one poor attempt");
    }

    #[test]
    fn one_change_resets_both_runs_to_avoid_oscillation() {
        let mut plan = plan(INTENDED, ORIGINAL);
        let _ = observe_difficulty(&mut plan, attributable());
        assert_eq!(plan.changes(), 1);
        assert_eq!(plan.success_streak(), 0);
        assert_eq!(plan.difficulty_streak(), 0);
        // A single success does not immediately undo the change.
        assert!(matches!(
            plan.observe(100.0, true, attributable(), 100.0),
            SupportEvent::Holding { .. }
        ));
        assert_eq!(plan.changes(), 1);
    }

    #[test]
    fn restore_returns_the_original_conditions() {
        let mut plan = plan(INTENDED, ORIGINAL);
        let _ = observe_difficulty(&mut plan, attributable());
        assert_ne!(plan.current(), ORIGINAL);
        assert_eq!(plan.restore(), ORIGINAL);
        assert_eq!(plan.current(), ORIGINAL);
        assert_eq!(plan.success_streak(), 0);
        assert_eq!(plan.difficulty_streak(), 0);
    }

    #[test]
    fn intended_below_the_minimum_stops_at_the_floor_without_no_op_changes() {
        let config = SupportProgressionConfig {
            min_tolerance_ms: 30.0,
            ..config()
        };
        let intended = SupportConditions {
            tolerance_ms: 10.0,
            metronome: MetronomeSupport::Off,
        };
        let original = SupportConditions {
            tolerance_ms: 60.0,
            metronome: MetronomeSupport::Off,
        };
        let mut plan = SupportProgression::start(config, intended, original).unwrap();
        let mut changes = Vec::new();
        for _ in 0..12 {
            for _ in 0..config.sustained_success_attempts {
                if let SupportEvent::Changed(change) =
                    plan.observe(100.0, true, attributable(), 100.0)
                {
                    changes.push(change);
                }
            }
        }
        assert_eq!(
            changes
                .iter()
                .map(|change| change.to.tolerance_ms)
                .collect::<Vec<_>>(),
            vec![52.0, 44.0, 36.0, 30.0],
            "the window tightens to the configured minimum and then stops"
        );
        assert!(
            changes
                .iter()
                .all(|change| change.from.tolerance_ms != change.to.tolerance_ms),
            "a reported change must move the condition"
        );
        assert_eq!(plan.current().tolerance_ms, 30.0);
    }

    #[test]
    fn metronome_still_reduces_when_the_tolerance_is_at_the_floor() {
        let config = SupportProgressionConfig {
            min_tolerance_ms: 30.0,
            ..config()
        };
        let intended = SupportConditions {
            tolerance_ms: 10.0,
            metronome: MetronomeSupport::Off,
        };
        let original = SupportConditions {
            tolerance_ms: 30.0,
            metronome: MetronomeSupport::Subdivision,
        };
        let mut plan = SupportProgression::start(config, intended, original).unwrap();
        let SupportEvent::Changed(first) = observe_success(&mut plan) else {
            panic!("expected a metronome change");
        };
        assert_eq!(first.dimension, SupportDimension::Metronome);
        assert_eq!(first.to.metronome, MetronomeSupport::Click);
        assert_eq!(first.to.tolerance_ms, 30.0);
        let SupportEvent::Changed(second) = observe_success(&mut plan) else {
            panic!("expected a second metronome change");
        };
        assert_eq!(second.to.metronome, MetronomeSupport::Off);
        assert!(matches!(
            observe_success(&mut plan),
            SupportEvent::Holding { .. }
        ));
    }

    #[test]
    fn invalid_configuration_is_rejected() {
        let invalid = SupportProgressionConfig {
            min_tolerance_ms: 100.0,
            ..config()
        };
        assert_eq!(
            SupportProgression::start(invalid, INTENDED, ORIGINAL),
            Err(SupportConfigError::InvertedToleranceRange)
        );
        let invalid = SupportProgressionConfig {
            sustained_success_attempts: 0,
            ..config()
        };
        assert_eq!(
            SupportProgression::start(invalid, INTENDED, ORIGINAL),
            Err(SupportConfigError::ZeroSustainedAttempts)
        );
        let invalid = SupportProgressionConfig {
            success_accuracy_pct: 70.0,
            ..config()
        };
        assert_eq!(
            SupportProgression::start(invalid, INTENDED, ORIGINAL),
            Err(SupportConfigError::InvalidAccuracyThresholds)
        );
    }
}
