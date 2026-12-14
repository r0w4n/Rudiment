//! Deliberate tempo progression for the targeted practice cycle (#364).
//!
//! This is a policy over the shared practice operations, not another
//! controller: it decides *which tempo* the next focused repetition should use
//! while the existing execution layer applies it at a musical boundary. It
//! composes two operations:
//!
//! * **repetition at a stable tempo** - evidence is only aggregated for the
//!   contiguous run at the current tempo, so a tempo change can never inherit
//!   the previous run's streak; and
//! * **tempo progression** - climb from an achievable starting tempo back to the
//!   original target in configured steps, only after sustained success.
//!
//! The original target is kept separately from the current practice tempo and
//! is never lowered by this policy. A difficult attempt resets the success
//! streak; it does not oscillate the tempo down again. If sustained difficulty
//! at the floor prevents progression, the policy stops consuming attempts and
//! offers a bounded choice (user-controlled restart or exit) instead of an
//! endless loop.
//!
//! Familiarisation is owned by the surrounding trial: the policy is only
//! consulted for assessed, comparable repetitions. Metronome support and the
//! practice-only tolerance are not fields here; they stay fixed by the trial's
//! hold and the existing context safety cap.

use std::fmt;

const BPM_EPSILON: f64 = 1e-6;

/// Documented, configurable tempo-progression choices.
///
/// The defaults are engineering hypotheses inspired by slow-fast-slow
/// practice, not validated constants.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TempoProgressionConfig {
    /// Fraction of the target used as the starting tempo when evidence says
    /// the target is currently too hard. Always clamped to the target.
    pub start_fraction: f64,
    /// Hard floor for the starting tempo.
    pub min_bpm: f64,
    /// Step used to climb back to the target.
    pub step_bpm: f64,
    /// Consecutive qualifying attempts required before a tempo advance.
    pub sustained_success_attempts: u32,
    /// Minimum canonical accuracy (and cleanliness) that counts as success.
    pub min_accuracy_pct: f64,
    /// A baseline at or above this accuracy keeps the target: isolating the
    /// section is assumed to be enough, so the tempo is not slowed down too.
    pub slow_down_below_accuracy_pct: f64,
    /// Attempts allowed at the floor before recovery or exit is offered.
    pub max_attempts_at_floor: u32,
}

impl Default for TempoProgressionConfig {
    fn default() -> Self {
        Self {
            start_fraction: 0.8,
            min_bpm: 30.0,
            step_bpm: 5.0,
            sustained_success_attempts: 3,
            min_accuracy_pct: 95.0,
            slow_down_below_accuracy_pct: 70.0,
            max_attempts_at_floor: 6,
        }
    }
}

impl TempoProgressionConfig {
    pub fn validate(self) -> Result<Self, TempoConfigError> {
        if !self.start_fraction.is_finite()
            || !(0.0..=1.0).contains(&self.start_fraction)
            || self.start_fraction <= 0.0
        {
            return Err(TempoConfigError::InvalidStartFraction);
        }
        if !self.min_bpm.is_finite() || self.min_bpm <= 0.0 {
            return Err(TempoConfigError::InvalidMinTempo);
        }
        if !self.step_bpm.is_finite() || self.step_bpm <= 0.0 {
            return Err(TempoConfigError::NonPositiveStep);
        }
        if self.sustained_success_attempts == 0 {
            return Err(TempoConfigError::ZeroSustainedAttempts);
        }
        if !self.min_accuracy_pct.is_finite() || !(0.0..=100.0).contains(&self.min_accuracy_pct) {
            return Err(TempoConfigError::InvalidAccuracyThreshold);
        }
        if !self.slow_down_below_accuracy_pct.is_finite()
            || !(0.0..=100.0).contains(&self.slow_down_below_accuracy_pct)
        {
            return Err(TempoConfigError::InvalidAccuracyThreshold);
        }
        if self.max_attempts_at_floor == 0 {
            return Err(TempoConfigError::ZeroFloorAttempts);
        }
        Ok(self)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TempoConfigError {
    InvalidStartFraction,
    InvalidMinTempo,
    NonPositiveStep,
    ZeroSustainedAttempts,
    InvalidAccuracyThreshold,
    ZeroFloorAttempts,
    InvalidTargetTempo,
}

impl fmt::Display for TempoConfigError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "invalid tempo progression configuration: {self:?}"
        )
    }
}

impl std::error::Error for TempoConfigError {}

/// Where the practice tempo is relative to the original target.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TempoPhase {
    /// Climbing from the achievable starting tempo towards the target.
    Building,
    /// The original target tempo has been reached.
    AtTarget,
    /// Sustained difficulty at the floor: the learner must choose.
    RecoveryOffered,
}

/// Count-in choice attached to a tempo transition.
///
/// A tempo change starts a new attempt under new conditions, so the learner's
/// configured count-in governs it (which may itself be off); an unchanged
/// repetition stays seamless. The actual count-in length remains the execution
/// layer's decision.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CountInChoice {
    Seamless,
    Configured,
}

/// What one assessed repetition produced for the tempo plan.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TempoEvent {
    Holding {
        current_bpm: f64,
        target_bpm: f64,
        success_streak: u32,
        required: u32,
    },
    /// A tempo change decided at a musical boundary.
    Advanced {
        from_bpm: f64,
        to_bpm: f64,
        count_in: CountInChoice,
        target_reached: bool,
    },
    /// The attempt was performed at a different tempo, so it is not evidence
    /// for the current run (no mixing across changed conditions).
    Incomparable {
        expected_bpm: f64,
        observed_bpm: f64,
    },
    /// Sustained difficulty at the floor: offer recovery, restart or exit.
    RecoveryOffered { at_bpm: f64, attempts: u32 },
}

/// Monotonic tempo plan for one focused cycle.
///
/// The target is the original tempo and never changes. `current_bpm` only
/// moves towards it (or stays), so repeated poor attempts cannot oscillate the
/// tempo. A new trial is the only way to start lower again.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TempoProgression {
    config: TempoProgressionConfig,
    target_bpm: f64,
    current_bpm: f64,
    floor_bpm: f64,
    success_streak: u32,
    attempts_at_floor: u32,
    phase: TempoPhase,
    advances: u32,
}

impl TempoProgression {
    /// A plan that never changes tempo. Used when tempo progression is not
    /// requested, preserving the earlier fixed-condition trial.
    pub fn fixed(target_bpm: f64) -> Self {
        Self {
            // No bounded-recovery prompt when tempo progression is not in use:
            // the earlier fixed-condition trial keeps repeating as before.
            config: TempoProgressionConfig {
                max_attempts_at_floor: u32::MAX,
                ..TempoProgressionConfig::default()
            },
            target_bpm,
            current_bpm: target_bpm,
            floor_bpm: target_bpm,
            success_streak: 0,
            attempts_at_floor: 0,
            phase: TempoPhase::AtTarget,
            advances: 0,
        }
    }

    /// Start a plan at an achievable tempo derived from the baseline.
    ///
    /// With no baseline, or an adequate one, the target is kept: isolation
    /// alone is assumed to be sufficient and no automatic slow-down happens.
    pub fn start(
        config: TempoProgressionConfig,
        target_bpm: f64,
        baseline_accuracy_pct: Option<f64>,
    ) -> Result<Self, TempoConfigError> {
        let config = config.validate()?;
        if !target_bpm.is_finite() || target_bpm <= 0.0 {
            return Err(TempoConfigError::InvalidTargetTempo);
        }
        let floor_bpm = achievable_start_bpm(&config, target_bpm, baseline_accuracy_pct);
        let phase = if (floor_bpm - target_bpm).abs() <= BPM_EPSILON {
            TempoPhase::AtTarget
        } else {
            TempoPhase::Building
        };
        Ok(Self {
            config,
            target_bpm,
            current_bpm: floor_bpm,
            floor_bpm,
            success_streak: 0,
            attempts_at_floor: 0,
            phase,
            advances: 0,
        })
    }

    pub fn target_bpm(&self) -> f64 {
        self.target_bpm
    }

    pub fn current_bpm(&self) -> f64 {
        self.current_bpm
    }

    pub fn floor_bpm(&self) -> f64 {
        self.floor_bpm
    }

    pub fn phase(&self) -> TempoPhase {
        self.phase
    }

    pub fn success_streak(&self) -> u32 {
        self.success_streak
    }

    pub fn advances(&self) -> u32 {
        self.advances
    }

    pub fn at_target(&self) -> bool {
        self.phase == TempoPhase::AtTarget
    }

    pub fn awaiting_choice(&self) -> bool {
        self.phase == TempoPhase::RecoveryOffered
    }

    /// Consume one assessed, comparable repetition.
    ///
    /// The caller must not call this during familiarisation. A successful
    /// attempt extends the streak; a poor one resets it without lowering the
    /// tempo. Crossing the sustained-success criterion advances one step and
    /// reports the count-in choice for the new attempt.
    pub fn observe(&mut self, bpm: f64, accuracy_pct: f64, clean: bool) -> TempoEvent {
        if self.phase == TempoPhase::RecoveryOffered {
            return TempoEvent::RecoveryOffered {
                at_bpm: self.current_bpm,
                attempts: self.attempts_at_floor,
            };
        }
        if (bpm - self.current_bpm).abs() > BPM_EPSILON {
            return TempoEvent::Incomparable {
                expected_bpm: self.current_bpm,
                observed_bpm: bpm,
            };
        }
        let qualifies = clean && accuracy_pct >= self.config.min_accuracy_pct;
        if !qualifies {
            self.success_streak = 0;
            if self.current_bpm <= self.floor_bpm + BPM_EPSILON {
                self.attempts_at_floor = self.attempts_at_floor.saturating_add(1);
                if self.attempts_at_floor >= self.config.max_attempts_at_floor {
                    self.phase = TempoPhase::RecoveryOffered;
                    return TempoEvent::RecoveryOffered {
                        at_bpm: self.current_bpm,
                        attempts: self.attempts_at_floor,
                    };
                }
            }
            return TempoEvent::Holding {
                current_bpm: self.current_bpm,
                target_bpm: self.target_bpm,
                success_streak: self.success_streak,
                required: self.config.sustained_success_attempts,
            };
        }

        self.success_streak = self.success_streak.saturating_add(1);
        if self.success_streak < self.config.sustained_success_attempts {
            return TempoEvent::Holding {
                current_bpm: self.current_bpm,
                target_bpm: self.target_bpm,
                success_streak: self.success_streak,
                required: self.config.sustained_success_attempts,
            };
        }

        let from_bpm = self.current_bpm;
        let to_bpm = (from_bpm + self.config.step_bpm).min(self.target_bpm);
        self.success_streak = 0;
        self.attempts_at_floor = 0;
        self.advances = self.advances.saturating_add(1);
        if to_bpm > from_bpm + BPM_EPSILON {
            self.current_bpm = to_bpm;
            self.phase = if self.at_target_bpm() {
                TempoPhase::AtTarget
            } else {
                TempoPhase::Building
            };
            TempoEvent::Advanced {
                from_bpm,
                to_bpm,
                count_in: CountInChoice::Configured,
                target_reached: self.at_target_bpm(),
            }
        } else {
            // Already at the target: sustained success is reported as a hold
            // so the repetition policy can conclude competence.
            self.phase = TempoPhase::AtTarget;
            TempoEvent::Holding {
                current_bpm: self.current_bpm,
                target_bpm: self.target_bpm,
                success_streak: self.success_streak,
                required: self.config.sustained_success_attempts,
            }
        }
    }

    /// User-controlled restart after a recovery offer. Keeps the current
    /// tempo (never oscillates) and clears the bounded attempt count.
    pub fn restart(&mut self) -> f64 {
        self.success_streak = 0;
        self.attempts_at_floor = 0;
        self.phase = if self.at_target_bpm() {
            TempoPhase::AtTarget
        } else {
            TempoPhase::Building
        };
        self.current_bpm
    }

    /// Restore the original target tempo on exit/cancellation.
    pub fn restore(&mut self) -> f64 {
        self.current_bpm = self.target_bpm;
        self.success_streak = 0;
        self.attempts_at_floor = 0;
        self.phase = TempoPhase::AtTarget;
        self.target_bpm
    }

    fn at_target_bpm(&self) -> bool {
        self.current_bpm >= self.target_bpm - BPM_EPSILON
    }
}

/// Starting tempo for a focused cycle.
///
/// Documented choice: keep the target unless a recorded baseline is clearly
/// below [`TempoProgressionConfig::slow_down_below_accuracy_pct`]. The
/// starting tempo is then `target * start_fraction`, rounded down to the step,
/// bounded by the floor and never above the target.
pub fn achievable_start_bpm(
    config: &TempoProgressionConfig,
    target_bpm: f64,
    baseline_accuracy_pct: Option<f64>,
) -> f64 {
    let Some(accuracy) = baseline_accuracy_pct else {
        return target_bpm;
    };
    if !accuracy.is_finite() || accuracy >= config.slow_down_below_accuracy_pct {
        return target_bpm;
    }
    let raw = (target_bpm * config.start_fraction).max(config.min_bpm);
    let stepped = (raw / config.step_bpm).floor() * config.step_bpm;
    stepped.clamp(config.min_bpm, target_bpm)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config() -> TempoProgressionConfig {
        TempoProgressionConfig::default()
    }

    fn plan(target: f64, baseline: Option<f64>) -> TempoProgression {
        TempoProgression::start(config(), target, baseline).unwrap()
    }

    #[test]
    fn no_baseline_keeps_the_target_and_does_not_slow_down() {
        let plan = plan(120.0, None);
        assert_eq!(plan.current_bpm(), 120.0);
        assert_eq!(plan.target_bpm(), 120.0);
        assert_eq!(plan.phase(), TempoPhase::AtTarget);
        assert!(plan.at_target());
    }

    #[test]
    fn adequate_baseline_keeps_the_target_because_isolation_is_sufficient() {
        // 70% is the configured slow-down threshold: at or above it, keep the
        // target rather than adding a tempo reduction to the isolation.
        let plan = plan(120.0, Some(70.0));
        assert_eq!(plan.current_bpm(), 120.0);
        assert_eq!(plan.phase(), TempoPhase::AtTarget);
    }

    #[test]
    fn poor_baseline_starts_at_an_achievable_stepped_tempo() {
        let plan = plan(120.0, Some(40.0));
        assert_eq!(plan.floor_bpm(), 95.0);
        assert_eq!(plan.current_bpm(), 95.0);
        assert_eq!(plan.target_bpm(), 120.0);
        assert_eq!(plan.phase(), TempoPhase::Building);
    }

    #[test]
    fn starting_tempo_respects_the_floor_and_target() {
        let config = TempoProgressionConfig {
            min_bpm: 50.0,
            ..config()
        };
        assert_eq!(achievable_start_bpm(&config, 60.0, Some(10.0)), 50.0);
        assert_eq!(achievable_start_bpm(&config, 120.0, Some(0.0)), 95.0);
    }

    #[test]
    fn stable_repetitions_hold_then_sustained_success_advances() {
        let mut plan = plan(120.0, Some(40.0));
        for expected_streak in 1..=2 {
            assert_eq!(
                plan.observe(95.0, 100.0, true),
                TempoEvent::Holding {
                    current_bpm: 95.0,
                    target_bpm: 120.0,
                    success_streak: expected_streak,
                    required: 3,
                }
            );
            assert_eq!(plan.current_bpm(), 95.0);
        }
        assert_eq!(
            plan.observe(95.0, 100.0, true),
            TempoEvent::Advanced {
                from_bpm: 95.0,
                to_bpm: 100.0,
                count_in: CountInChoice::Configured,
                target_reached: false,
            }
        );
        assert_eq!(plan.current_bpm(), 100.0);
        assert_eq!(plan.advances(), 1);
    }

    #[test]
    fn isolated_failure_resets_the_streak_but_never_lowers_tempo() {
        let mut plan = plan(120.0, Some(40.0));
        plan.observe(95.0, 100.0, true);
        plan.observe(95.0, 100.0, true);
        plan.observe(95.0, 60.0, true);
        assert_eq!(plan.success_streak(), 0);
        assert_eq!(
            plan.current_bpm(),
            95.0,
            "one poor attempt does not slow down"
        );
        // The next successes start a fresh run.
        assert!(matches!(
            plan.observe(95.0, 100.0, true),
            TempoEvent::Holding {
                success_streak: 1,
                ..
            }
        ));
    }

    #[test]
    fn persistent_failure_at_the_floor_offers_recovery_instead_of_looping() {
        let mut plan = plan(120.0, Some(40.0));
        let mut offered = None;
        for attempt in 1..=config().max_attempts_at_floor {
            let event = plan.observe(95.0, 50.0, true);
            if attempt < config().max_attempts_at_floor {
                assert!(matches!(event, TempoEvent::Holding { .. }));
            } else {
                offered = Some(event);
            }
        }
        assert_eq!(
            offered.unwrap(),
            TempoEvent::RecoveryOffered {
                at_bpm: 95.0,
                attempts: 6,
            }
        );
        assert!(plan.awaiting_choice());
        // The plan stops consuming attempts until the user chooses.
        assert!(matches!(
            plan.observe(95.0, 100.0, true),
            TempoEvent::RecoveryOffered { .. }
        ));
        assert_eq!(plan.current_bpm(), 95.0);
    }

    #[test]
    fn user_restart_keeps_the_current_tempo_and_reopens_progression() {
        let mut plan = plan(120.0, Some(40.0));
        for _ in 0..config().max_attempts_at_floor {
            plan.observe(95.0, 50.0, true);
        }
        assert!(plan.awaiting_choice());
        assert_eq!(plan.restart(), 95.0);
        assert_eq!(plan.phase(), TempoPhase::Building);
        assert_eq!(plan.success_streak(), 0);
    }

    #[test]
    fn tempo_is_monotonic_and_the_target_never_regresses() {
        let mut plan = plan(120.0, Some(30.0));
        let mut seen = vec![plan.current_bpm()];
        for attempt in 0..200 {
            // Alternate success runs and failures.
            let accuracy = if attempt % 7 == 0 { 50.0 } else { 100.0 };
            let event = plan.observe(plan.current_bpm(), accuracy, true);
            if let TempoEvent::Advanced { to_bpm, .. } = event {
                seen.push(to_bpm);
            }
            assert!(plan.current_bpm() >= *seen.last().unwrap());
            assert_eq!(plan.target_bpm(), 120.0);
        }
        assert!(seen.windows(2).all(|pair| pair[1] > pair[0]));
        assert_eq!(plan.current_bpm(), 120.0);
        assert_eq!(plan.phase(), TempoPhase::AtTarget);
    }

    #[test]
    fn attempts_at_another_tempo_are_not_mixed_into_the_run() {
        let mut plan = plan(120.0, Some(40.0));
        assert_eq!(
            plan.observe(100.0, 100.0, true),
            TempoEvent::Incomparable {
                expected_bpm: 95.0,
                observed_bpm: 100.0,
            }
        );
        assert_eq!(plan.success_streak(), 0);
        assert_eq!(plan.current_bpm(), 95.0);
    }

    #[test]
    fn a_fixed_plan_never_offers_recovery() {
        let mut plan = TempoProgression::fixed(60.0);
        for _ in 0..100 {
            assert!(matches!(
                plan.observe(60.0, 40.0, true),
                TempoEvent::Holding { .. }
            ));
        }
        assert_eq!(plan.current_bpm(), 60.0);
        assert!(!plan.awaiting_choice());
    }

    #[test]
    fn exit_restores_the_original_target() {
        let mut plan = plan(120.0, Some(40.0));
        plan.observe(95.0, 100.0, true);
        assert_eq!(plan.restore(), 120.0);
        assert_eq!(plan.current_bpm(), 120.0);
        assert_eq!(plan.phase(), TempoPhase::AtTarget);
    }

    #[test]
    fn invalid_configuration_is_rejected() {
        let invalid = TempoProgressionConfig {
            start_fraction: 0.0,
            ..config()
        };
        assert_eq!(
            TempoProgression::start(invalid, 120.0, None),
            Err(TempoConfigError::InvalidStartFraction)
        );
        let invalid = TempoProgressionConfig {
            sustained_success_attempts: 0,
            ..config()
        };
        assert_eq!(
            TempoProgression::start(invalid, 120.0, None),
            Err(TempoConfigError::ZeroSustainedAttempts)
        );
        assert_eq!(
            TempoProgression::start(config(), 0.0, None),
            Err(TempoConfigError::InvalidTargetTempo)
        );
    }
}
