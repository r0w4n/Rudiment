//! Targeted repetition trial cycle (#362).
//!
//! This is the first end-to-end adaptive experience: the learner accepts an
//! evidence-backed recommendation, practises the selected contiguous section
//! under frozen conditions, demonstrates competence, returns to the original
//! context and is reassessed. It is a policy over the shared mechanisms, never
//! a second scorer, transport or scheduler:
//!
//! * the app isolates the range with the existing bar selection and repeats it
//!   through the shared practice execution primitives;
//! * [`PrecisionHold`] freezes the practice-only tolerance for the session, so
//!   the existing autonomous precision tracker cannot adjust it while the trial
//!   runs (safety caps still apply);
//! * [`TrialSession`] records each settled attempt with its *effective*
//!   tolerance and decides familiarisation, sustained clean repetitions,
//!   competence, reassessment and cancellation.
//!
//! No tempo, metronome or timing tolerance is changed automatically by this
//! module. If a safety cap alters the frozen tolerance, comparability is
//! invalidated instead of pretending the attempts are equal.

use super::mechanisms::{AttemptQuality, PrecisionBounds, PrecisionMechanism};
use super::observation::{AttemptObservation, BarRange, MetronomeSupport, PracticeConditions};
use super::state::LearningState;
use super::support::{
    SupportChange, SupportConditions, SupportConfigError, SupportEvent, SupportProgression,
    SupportProgressionConfig,
};
use super::tempo::{
    CountInChoice, TempoConfigError, TempoEvent, TempoPhase, TempoProgression,
    TempoProgressionConfig,
};

const BPM_EPSILON: f64 = 1e-6;
const TOLERANCE_EPSILON_MS: f64 = 1e-9;
/// Accuracy gain over the pre-trial baseline that counts as improvement.
pub const REASSESSMENT_IMPROVEMENT_PCT: f64 = 5.0;

/// Sorted, de-duplicated bars: loops repeat bars and selections arrive in
/// source order, but comparability is about the set actually performed.
fn normalised_bars(bars: &[usize]) -> Vec<usize> {
    let mut bars = bars.to_vec();
    bars.sort_unstable();
    bars.dedup();
    bars
}

/// Explicit, configurable acceptance criteria for one trial.
///
/// The initial defaults are engineering hypotheses, not validated constants:
/// one familiarisation attempt, then three consecutive comparable clean
/// attempts at 95% accuracy.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TrialAcceptanceCriteria {
    /// Attempts observed before acceptance is assessed.
    pub familiarisation_attempts: u32,
    /// Consecutive comparable qualifying attempts that demonstrate competence.
    pub required_clean_attempts: u32,
    /// Minimum canonical accuracy (Perfect + Good share) for an attempt to count.
    pub min_accuracy_pct: f64,
    /// Reject attempts with extra or wrong-instrument hits.
    pub require_clean: bool,
}

impl Default for TrialAcceptanceCriteria {
    fn default() -> Self {
        Self {
            familiarisation_attempts: 1,
            required_clean_attempts: 3,
            min_accuracy_pct: 95.0,
            require_clean: true,
        }
    }
}

impl TrialAcceptanceCriteria {
    pub fn validate(self) -> Result<Self, TrialConfigError> {
        if self.required_clean_attempts == 0 {
            return Err(TrialConfigError::ZeroRequiredAttempts);
        }
        if !self.min_accuracy_pct.is_finite() || !(0.0..=100.0).contains(&self.min_accuracy_pct) {
            return Err(TrialConfigError::InvalidAccuracyThreshold);
        }
        Ok(self)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrialConfigError {
    ZeroRequiredAttempts,
    InvalidAccuracyThreshold,
    Tempo(TempoConfigError),
    Support(SupportConfigError),
}

/// Everything the trial must restore when it ends.
#[derive(Debug, Clone, PartialEq)]
pub struct TrialRestoration {
    /// Original bar selection (empty means the whole exercise).
    pub selection: Vec<usize>,
    pub loops: u8,
    /// Whether repeat-until-good was enabled before the trial.
    pub repeat_until_good: bool,
    /// Practice-only tolerance that was in effect before the trial.
    pub tolerance_ms: f64,
    /// Original target tempo that was in effect before the trial.
    pub bpm: f64,
    /// Metronome support that was in effect before the trial. Support changes
    /// inside the trial are practice-only and are undone on exit.
    pub metronome: MetronomeSupport,
    /// Exact metronome subdivision steps in effect before the trial. The
    /// support level only says "subdivision"; this preserves whether it was
    /// eighth or sixteenth notes so exit restores the original setting.
    pub subdivision: u8,
}

/// Where the trial currently is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrialStage {
    /// Practising the isolated section under frozen conditions.
    Focus,
    /// Back in the original context, awaiting one reassessment attempt.
    Reassess,
    /// No further attempts are consumed.
    Finished,
}

/// One recorded trial attempt with the tolerance actually in effect.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TrialAttempt {
    pub attempt: u64,
    pub accuracy_pct: f64,
    pub clean: bool,
    /// False when conditions, tolerance or a safety cap broke comparability.
    pub comparable: bool,
    pub effective_tolerance_ms: f64,
}

/// Effective tolerance after safety bounds and the material context cap.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PrecisionHoldState {
    pub tolerance_ms: f64,
    /// True when a safety cap lowered the frozen tolerance.
    pub capped: bool,
}

/// Explicit ownership of the practice-only tolerance for one trial.
///
/// While held, requests from the autonomous precision tracker are ignored.
/// Safety bounds and the material context cap are still applied: the hold can
/// never exceed what the current material and tempo allow.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PrecisionHold {
    requested_ms: f64,
    bounds: PrecisionBounds,
}

impl PrecisionHold {
    pub fn new(requested_ms: f64) -> Self {
        Self {
            requested_ms,
            bounds: PrecisionBounds::default(),
        }
    }

    pub fn requested_ms(&self) -> f64 {
        self.requested_ms
    }

    /// The tolerance to use, clamped by safety bounds and the context cap.
    pub fn effective(&self, context_cap_ms: f64) -> PrecisionHoldState {
        let mechanism =
            PrecisionMechanism::new(self.bounds).expect("the default precision bounds are valid");
        let cap = mechanism.context_cap(context_cap_ms);
        let tolerance_ms = self.requested_ms.clamp(self.bounds.min_ms, cap);
        PrecisionHoldState {
            tolerance_ms,
            capped: tolerance_ms < self.requested_ms - TOLERANCE_EPSILON_MS,
        }
    }

    /// A held tolerance never accepts an autonomous request. Returning `None`
    /// is the whole mechanism: the caller keeps the frozen value.
    pub fn request(&self, _requested_ms: Option<f64>) -> Option<f64> {
        None
    }
}

/// Honest reassessment verdict against the pre-trial baseline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReassessmentVerdict {
    /// Clear accuracy gain, or a clean attempt at the acceptance standard.
    Improved,
    /// Similar accuracy to the baseline: neither improvement nor regression.
    Comparable,
    /// Still below the acceptance standard with no gain.
    StillDifficult,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TrialReassessment {
    pub accuracy_pct: f64,
    pub baseline_accuracy_pct: Option<f64>,
    pub verdict: ReassessmentVerdict,
    pub explanation: String,
}

/// What one observed attempt produced.
#[derive(Debug, Clone, PartialEq)]
pub enum TrialEvent {
    Familiarising {
        remaining: u32,
    },
    Practising {
        clean_streak: u32,
        required: u32,
        effective_tolerance_ms: f64,
    },
    /// The attempt cannot be compared with the frozen conditions.
    NotComparable {
        effective_tolerance_ms: f64,
        requested_tolerance_ms: f64,
    },
    /// Competence demonstrated: return to the original context.
    Competent {
        clean_attempts: u32,
        mean_accuracy_pct: f64,
        restoration: TrialRestoration,
    },
    /// Sustained success advanced the focused tempo one step towards the
    /// original target. The caller applies it at this musical boundary; a
    /// changed tempo uses the configured count-in.
    TempoAdvanced {
        from_bpm: f64,
        to_bpm: f64,
        count_in: CountInChoice,
        target_reached: bool,
    },
    /// Sustained difficulty at the floor: offer recovery, restart or exit
    /// instead of oscillating or looping forever.
    RecoveryOffered {
        at_bpm: f64,
        attempts: u32,
    },
    /// The reassessment attempt was consumed.
    Reassessed(TrialReassessment),
    /// Exactly one practice-support dimension changed at this boundary. The
    /// caller applies it to the next attempt; canonical scoring is unchanged.
    SupportChanged {
        change: SupportChange,
    },
    Finished,
}

/// One bounded trial: focused repetition, competence, return and reassessment.
#[derive(Debug, Clone, PartialEq)]
pub struct TrialSession {
    config: TrialAcceptanceCriteria,
    stage: TrialStage,
    focus: BarRange,
    conditions: PracticeConditions,
    hold: PrecisionHold,
    restoration: TrialRestoration,
    /// Deliberate tempo progression. Defaults to a fixed plan so the earlier
    /// fixed-condition trial is unchanged unless it is explicitly enabled.
    tempo: TempoProgression,
    attempts: Vec<TrialAttempt>,
    familiarisation_completed: u32,
    clean_streak: u32,
    baseline_accuracy_pct: Option<f64>,
    reassessment: Option<TrialReassessment>,
    /// Exercise identity of the material the trial was started on. Empty in
    /// unit tests that do not supply material identity.
    material_exercise: String,
    /// Content hash of that material; a track or content change invalidates
    /// comparability even when the exercise id is unchanged.
    material_content_hash: String,
    /// The original selection normalised for comparison. An empty original
    /// selection means "all bars"; the integration layer expands it to the
    /// actual bar list so reassessment can require the full context.
    original_context: Vec<usize>,
    /// Optional practice-support progression (#365). When absent, metronome
    /// and tolerance stay fixed exactly as before.
    support: Option<SupportProgression>,
    /// Metronome support in effect for the next focused attempt. Kept separate
    /// from `conditions` (the original reference) so support changes are
    /// comparable and restored cleanly.
    current_metronome: MetronomeSupport,
}

impl TrialSession {
    /// Start a trial for `focus` while remembering what to restore.
    pub fn start(
        config: TrialAcceptanceCriteria,
        focus: BarRange,
        conditions: PracticeConditions,
        restoration: TrialRestoration,
        baseline_accuracy_pct: Option<f64>,
    ) -> Result<Self, TrialConfigError> {
        let original_context = normalised_bars(&restoration.selection);
        Ok(Self {
            config: config.validate()?,
            stage: TrialStage::Focus,
            focus,
            conditions,
            hold: PrecisionHold::new(restoration.tolerance_ms),
            restoration,
            tempo: TempoProgression::fixed(conditions.bpm),
            attempts: Vec::new(),
            familiarisation_completed: 0,
            clean_streak: 0,
            baseline_accuracy_pct,
            reassessment: None,
            material_exercise: String::new(),
            material_content_hash: String::new(),
            original_context,
            support: None,
            current_metronome: conditions.metronome,
        })
    }

    /// Attach the material identity so attempts on another exercise or a
    /// changed content hash can never count towards this trial.
    pub fn with_material(
        mut self,
        exercise: impl Into<String>,
        content_hash: impl Into<String>,
    ) -> Self {
        self.material_exercise = exercise.into();
        self.material_content_hash = content_hash.into();
        self
    }

    /// Supply the normalised original context when the original selection was
    /// empty ("all bars"). Reassessment and the baseline then compare against
    /// the actual bars instead of the empty sentinel.
    pub fn with_original_context(mut self, bars: Vec<usize>) -> Self {
        let bars = normalised_bars(&bars);
        if !bars.is_empty() {
            self.original_context = bars;
        }
        self
    }

    /// Enable deliberate tempo progression for this trial.
    ///
    /// The starting tempo is derived from the pre-trial baseline by
    /// [`TempoProgression::start`]; the original target is preserved
    /// separately and reassessment still requires it. Metronome support and
    /// the precision hold are untouched.
    pub fn with_tempo_progression(
        mut self,
        config: TempoProgressionConfig,
    ) -> Result<Self, TrialConfigError> {
        self.tempo =
            TempoProgression::start(config, self.conditions.bpm, self.baseline_accuracy_pct)
                .map_err(TrialConfigError::Tempo)?;
        Ok(self)
    }

    pub fn tempo(&self) -> TempoProgression {
        self.tempo
    }

    /// Enable the independent practice-support progression (#365).
    ///
    /// Tolerance and metronome support then move one dimension at a time on
    /// sustained evidence, and the tempo plan waits until support is back at
    /// the intended conditions. Without this call both stay fixed.
    pub fn with_support(
        mut self,
        config: SupportProgressionConfig,
    ) -> Result<Self, TrialConfigError> {
        let intended = SupportConditions::new(
            self.conditions.practice_tolerance_ms,
            self.conditions.metronome,
        );
        // Start from the conditions actually in effect for this attempt; the
        // separate restoration record keeps the true pre-trial metronome for
        // exit even if the caller's effective conditions differ.
        let original = SupportConditions::new(self.hold.requested_ms(), self.conditions.metronome);
        let plan = SupportProgression::start(config, intended, original)
            .map_err(TrialConfigError::Support)?;
        self.support = Some(plan);
        self.current_metronome = original.metronome;
        Ok(self)
    }

    pub fn support(&self) -> Option<&SupportProgression> {
        self.support.as_ref()
    }

    pub fn current_metronome(&self) -> MetronomeSupport {
        self.current_metronome
    }

    pub fn current_bpm(&self) -> f64 {
        self.tempo.current_bpm()
    }

    pub fn target_bpm(&self) -> f64 {
        self.tempo.target_bpm()
    }

    pub fn stage(&self) -> TrialStage {
        self.stage
    }

    pub fn focus(&self) -> BarRange {
        self.focus
    }

    pub fn acceptance(&self) -> TrialAcceptanceCriteria {
        self.config
    }

    pub fn hold(&self) -> PrecisionHold {
        self.hold
    }

    pub fn restoration(&self) -> &TrialRestoration {
        &self.restoration
    }

    /// Transport loops one trial pass runs with.
    ///
    /// A trial compares settled attempts, so every pass is single-pass:
    /// continuous looping (0) and repeat-until-good never settle one
    /// comparable attempt. The original loop setting stays in
    /// [`Self::restoration`] and is restored when the trial ends.
    pub fn single_pass_loops(&self) -> u8 {
        1
    }

    pub fn attempts(&self) -> &[TrialAttempt] {
        &self.attempts
    }

    pub fn clean_streak(&self) -> u32 {
        self.clean_streak
    }

    pub fn reassessment(&self) -> Option<&TrialReassessment> {
        self.reassessment.as_ref()
    }

    /// The focused section as a bar selection (contiguous, source order).
    pub fn focus_selection(&self) -> Vec<usize> {
        self.focus.bars().collect()
    }

    /// Effective tolerance for the current material, recorded with attempts.
    pub fn effective_tolerance(&self, context_cap_ms: f64) -> PrecisionHoldState {
        self.hold.effective(context_cap_ms)
    }

    /// Consume one settled attempt boundary.
    pub fn observe(&mut self, observation: &AttemptObservation) -> TrialEvent {
        if self.stage == TrialStage::Finished {
            return TrialEvent::Finished;
        }
        let hold = self.hold.effective(observation.conditions.context_cap_ms);
        let comparable = self.comparable(observation, hold);
        let accuracy_pct = observation.canonical.accuracy_pct();
        let clean = observation.canonical.is_clean();
        self.attempts.push(TrialAttempt {
            attempt: observation.attempt,
            accuracy_pct,
            clean,
            comparable,
            effective_tolerance_ms: hold.tolerance_ms,
        });

        if self.stage == TrialStage::Reassess {
            // Only a comparable attempt that performed the original context
            // under the original conditions can reassess the trial. A focused
            // replay, a changed tempo/exercise or a zero-expected attempt is
            // reported and the trial keeps waiting instead of producing a
            // misleading verdict.
            if !comparable {
                self.clean_streak = 0;
                return TrialEvent::NotComparable {
                    effective_tolerance_ms: hold.tolerance_ms,
                    requested_tolerance_ms: self.hold.requested_ms(),
                };
            }
            let reassessment = self.reassess(accuracy_pct, clean);
            self.reassessment = Some(reassessment.clone());
            self.stage = TrialStage::Finished;
            return TrialEvent::Reassessed(reassessment);
        }

        if !comparable {
            self.clean_streak = 0;
            return TrialEvent::NotComparable {
                effective_tolerance_ms: hold.tolerance_ms,
                requested_tolerance_ms: self.hold.requested_ms(),
            };
        }
        if self.familiarisation_completed < self.config.familiarisation_attempts {
            self.familiarisation_completed = self.familiarisation_completed.saturating_add(1);
            return TrialEvent::Familiarising {
                remaining: self
                    .config
                    .familiarisation_attempts
                    .saturating_sub(self.familiarisation_completed),
            };
        }

        let qualifies = observation.canonical.expected > 0
            && accuracy_pct >= self.config.min_accuracy_pct
            && (!self.config.require_clean || clean);
        if qualifies {
            self.clean_streak = self.clean_streak.saturating_add(1);
        } else {
            // A miss, extra or wrong hit is never a lucky step towards mastery.
            self.clean_streak = 0;
        }

        // #365: support moves one dimension at a time on sustained evidence.
        // It is decided before tempo so an easier window or an extra click is
        // never mistaken for competence at the intended conditions.
        if let Some(support) = self.support.as_mut()
            && let SupportEvent::Changed(change) = support.observe(
                accuracy_pct,
                clean,
                AttemptQuality::from_canonical(observation.canonical),
                observation.conditions.context_cap_ms,
            )
        {
            self.hold = PrecisionHold::new(change.to.tolerance_ms);
            self.current_metronome = change.to.metronome;
            // A changed condition starts a fresh repetition run.
            self.clean_streak = 0;
            return TrialEvent::SupportChanged { change };
        }
        let support_ready = self
            .support
            .as_ref()
            .is_none_or(|support| support.at_intended());

        // Deliberate tempo progression: only assessed comparable repetitions
        // feed the plan (familiarisation returned above). A tempo advance is a
        // new condition, so the repetition streak restarts; the tempo plan
        // itself only aggregates the run at the new tempo. While support is
        // still elevated, a qualifying attempt must not advance tempo; a poor
        // one may still reach the bounded recovery offer.
        if support_ready || !qualifies {
            match self
                .tempo
                .observe(observation.conditions.bpm, accuracy_pct, qualifies)
            {
                TempoEvent::Advanced {
                    from_bpm,
                    to_bpm,
                    count_in,
                    target_reached,
                } => {
                    self.clean_streak = 0;
                    return TrialEvent::TempoAdvanced {
                        from_bpm,
                        to_bpm,
                        count_in,
                        target_reached,
                    };
                }
                TempoEvent::RecoveryOffered { at_bpm, attempts } => {
                    self.clean_streak = 0;
                    return TrialEvent::RecoveryOffered { at_bpm, attempts };
                }
                TempoEvent::Holding { .. } | TempoEvent::Incomparable { .. } => {}
            }
        }

        // Extra support is useful practice but never target competence: while
        // it is still elevated the trial keeps practising instead of
        // concluding mastery under easier conditions.
        if !support_ready {
            return TrialEvent::Practising {
                clean_streak: self.clean_streak,
                required: self.config.required_clean_attempts,
                effective_tolerance_ms: self
                    .hold
                    .effective(observation.conditions.context_cap_ms)
                    .tolerance_ms,
            };
        }

        if self.clean_streak >= self.config.required_clean_attempts {
            // Slower attempts are useful practice but never target competence:
            // reassessment waits until the original tempo is reached.
            if self.tempo.phase() != TempoPhase::AtTarget {
                return TrialEvent::Practising {
                    clean_streak: self.clean_streak,
                    required: self.config.required_clean_attempts,
                    effective_tolerance_ms: hold.tolerance_ms,
                };
            }
            self.stage = TrialStage::Reassess;
            // Competence was demonstrated at the intended conditions, so any
            // extra support is put back before the reassessment pass.
            if let Some(support) = self.support.as_mut() {
                let restored = support.restore();
                self.hold = PrecisionHold::new(restored.tolerance_ms);
                self.current_metronome = restored.metronome;
            }
            // Report only the final qualifying streak: earlier poor attempts
            // are not part of the evidence that demonstrated competence.
            let required = self.config.required_clean_attempts as usize;
            let streak = self
                .attempts
                .iter()
                .rev()
                .filter(|attempt| attempt.comparable)
                .take_while(|attempt| self.qualifies(attempt))
                .take(required)
                .map(|attempt| attempt.accuracy_pct)
                .collect::<Vec<_>>();
            let mean = if streak.is_empty() {
                0.0
            } else {
                streak.iter().sum::<f64>() / streak.len() as f64
            };
            return TrialEvent::Competent {
                clean_attempts: self.clean_streak,
                mean_accuracy_pct: mean,
                restoration: self.restoration.clone(),
            };
        }

        TrialEvent::Practising {
            clean_streak: self.clean_streak,
            required: self.config.required_clean_attempts,
            effective_tolerance_ms: hold.tolerance_ms,
        }
    }

    /// Begin another focused round after a reassessment, keeping the baseline.
    pub fn retry_focus(&mut self) -> BarRange {
        self.stage = TrialStage::Focus;
        self.clean_streak = 0;
        self.familiarisation_completed = 0;
        self.reassessment = None;
        // A user-controlled restart keeps the current tempo (never
        // oscillates) and clears a bounded recovery offer.
        self.tempo.restart();
        self.focus
    }

    /// Cancel or end the trial, reporting exactly what to restore.
    pub fn cancel(&mut self) -> TrialRestoration {
        self.stage = TrialStage::Finished;
        self.tempo.restore();
        if let Some(support) = self.support.as_mut() {
            let restored = support.restore();
            self.hold = PrecisionHold::new(restored.tolerance_ms);
            self.current_metronome = restored.metronome;
        }
        self.restoration.clone()
    }

    /// Whether a recorded comparable attempt meets the acceptance standard.
    fn qualifies(&self, attempt: &TrialAttempt) -> bool {
        attempt.accuracy_pct >= self.config.min_accuracy_pct
            && (!self.config.require_clean || attempt.clean)
    }

    fn comparable(&self, observation: &AttemptObservation, hold: PrecisionHoldState) -> bool {
        if !observation.outcome.is_settled() || observation.canonical.expected == 0 {
            return false;
        }
        // A safety cap that lowered the frozen tolerance changes the practice
        // condition, so attempts before and after it are not comparable.
        if hold.capped {
            return false;
        }
        // Material identity: another exercise or changed content is never
        // evidence for this section. Empty values mean "not supplied" (unit
        // tests), not "anything matches".
        if !self.material_exercise.is_empty()
            && !observation.exercise.is_empty()
            && observation.exercise != self.material_exercise
        {
            return false;
        }
        if !self.material_content_hash.is_empty()
            && !observation.content_hash.is_empty()
            && observation.content_hash != self.material_content_hash
        {
            return false;
        }
        // The performed bars must be the bars this stage is about: the focused
        // section while practising it, and the original context while
        // reassessing. Loops may repeat bars, so compare the normalised set.
        let performed = normalised_bars(&observation.performed_bars);
        if performed.is_empty() {
            return false;
        }
        let expected = match self.stage {
            TrialStage::Focus => self.focus_selection(),
            TrialStage::Reassess if !self.original_context.is_empty() => {
                self.original_context.clone()
            }
            // No expanded context was supplied: the whole exercise is unknown,
            // so any non-empty performance is the best available context.
            TrialStage::Reassess => performed.clone(),
            TrialStage::Finished => return false,
        };
        if performed != normalised_bars(&expected) {
            return false;
        }
        let conditions = observation.conditions;
        // Focus evidence belongs to the current practice tempo; reassessment
        // is only comparable at the original target tempo. Slower attempts can
        // therefore never establish target competence.
        let expected_bpm = match self.stage {
            TrialStage::Focus => self.tempo.current_bpm(),
            TrialStage::Reassess => self.tempo.target_bpm(),
            TrialStage::Finished => return false,
        };
        let cap_matches = match self.stage {
            // The context cap is derived from tempo and material, so it
            // legitimately changes with a focused tempo step. The hold's
            // effective (capped) tolerance still guards safety.
            TrialStage::Focus => true,
            TrialStage::Reassess => {
                (conditions.context_cap_ms - self.conditions.context_cap_ms).abs()
                    <= TOLERANCE_EPSILON_MS
            }
            TrialStage::Finished => false,
        };
        // Focus compares against the support currently in effect; reassessment
        // must be at the original conditions that were restored on competence.
        let expected_metronome = match self.stage {
            TrialStage::Reassess => self.restoration.metronome,
            _ => self.current_metronome,
        };
        (conditions.bpm - expected_bpm).abs() <= BPM_EPSILON
            && conditions.metronome == expected_metronome
            && conditions.canonical == self.conditions.canonical
            && (conditions.practice_tolerance_ms - hold.tolerance_ms).abs() <= TOLERANCE_EPSILON_MS
            && cap_matches
    }

    fn reassess(&self, accuracy_pct: f64, clean: bool) -> TrialReassessment {
        let baseline = self.baseline_accuracy_pct;
        let threshold = self.config.min_accuracy_pct;
        let (verdict, explanation) = match baseline {
            Some(baseline) if accuracy_pct >= baseline + REASSESSMENT_IMPROVEMENT_PCT => (
                ReassessmentVerdict::Improved,
                format!(
                    "Improved: {:.0}% versus {:.0}% before focused practice.",
                    accuracy_pct, baseline
                ),
            ),
            // A clean absolute pass is only an improvement when there is no
            // baseline or it actually beats the baseline. With a 100% baseline
            // a clean 96% attempt is comparable, not improved.
            _ if clean
                && accuracy_pct >= threshold
                && baseline.is_none_or(|baseline| accuracy_pct > baseline) =>
            {
                (
                    ReassessmentVerdict::Improved,
                    format!(
                        "Clean {:.0}% pass in the full context: the section no longer limits the exercise.",
                        accuracy_pct
                    ),
                )
            }
            Some(baseline) if accuracy_pct + REASSESSMENT_IMPROVEMENT_PCT >= baseline => (
                ReassessmentVerdict::Comparable,
                format!(
                    "Similar to before ({:.0}% versus {:.0}%): the difficulty is not resolved yet.",
                    accuracy_pct, baseline
                ),
            ),
            _ => (
                ReassessmentVerdict::StillDifficult,
                format!(
                    "Still difficult: {:.0}% in the full context{}. Keep the focused section available if you want another round.",
                    accuracy_pct,
                    baseline
                        .map(|baseline| format!(" versus {:.0}% before", baseline))
                        .unwrap_or_default()
                ),
            ),
        };
        TrialReassessment {
            accuracy_pct,
            baseline_accuracy_pct: baseline,
            verdict,
            explanation,
        }
    }
}

/// Mean accuracy of the latest settled attempts that performed exactly
/// `selection`, used as the reassessment baseline.
pub fn baseline_accuracy_pct(state: &LearningState, selection: &[usize]) -> Option<f64> {
    // An empty selection is the UI's "all bars": it has no performed-bar list
    // to match, so any settled attempt is part of the whole-exercise baseline.
    // The integration layer may pass the expanded context instead.
    let sorted = normalised_bars(selection);
    let whole_exercise = sorted.is_empty();
    let matching = state
        .attempts()
        .iter()
        .rev()
        .filter(|attempt| {
            attempt.outcome.is_settled()
                && attempt.canonical.expected > 0
                && (whole_exercise || normalised_bars(&attempt.performed_bars) == sorted)
        })
        .take(3)
        .map(|attempt| attempt.accuracy_pct())
        .collect::<Vec<_>>();
    if matching.is_empty() {
        None
    } else {
        Some(matching.iter().sum::<f64>() / matching.len() as f64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::learning::observation::{
        BarObservation, CanonicalAttemptResult, CanonicalWindows, MetronomeSupport,
    };
    use crate::learning::support::SupportDimension;

    fn conditions() -> PracticeConditions {
        PracticeConditions::new(60.0, MetronomeSupport::Click, 60.0, 100.0)
    }

    fn restoration() -> TrialRestoration {
        TrialRestoration {
            selection: vec![0, 1, 2, 3],
            loops: 2,
            repeat_until_good: false,
            tolerance_ms: 60.0,
            bpm: 60.0,
            metronome: MetronomeSupport::Click,
            subdivision: 1,
        }
    }

    fn session() -> TrialSession {
        TrialSession::start(
            TrialAcceptanceCriteria::default(),
            BarRange::new(2, 3),
            conditions(),
            restoration(),
            Some(70.0),
        )
        .unwrap()
    }

    fn observation(attempt: u64, accuracy: usize, expected: usize) -> AttemptObservation {
        let mut observation =
            AttemptObservation::new(attempt, "exercise", vec![2, 3], conditions());
        observation.canonical = CanonicalAttemptResult {
            expected,
            perfect: accuracy,
            ..CanonicalAttemptResult::default()
        };
        observation.bars = vec![BarObservation {
            bar: 2,
            expected,
            perfect: accuracy,
            good: 0,
            early: 0,
            late: 0,
            missed: expected - accuracy,
            extra: 0,
            wrong_instrument: 0,
            matched_errors_ms: vec![10.0; accuracy],
        }];
        observation
    }

    fn clean(attempt: u64) -> AttemptObservation {
        observation(attempt, 4, 4)
    }

    /// A reassessment attempt performs the whole original context.
    fn full_observation(attempt: u64, accuracy: usize, expected: usize) -> AttemptObservation {
        let mut observation = observation(attempt, accuracy, expected);
        observation.performed_bars = vec![0, 1, 2, 3];
        observation
    }

    #[test]
    fn fixed_conditions_ignore_autonomous_precision_requests() {
        let hold = PrecisionHold::new(60.0);
        assert_eq!(hold.request(Some(30.0)), None);
        assert_eq!(hold.request(Some(90.0)), None);
        assert_eq!(hold.request(None), None);
        let effective = hold.effective(100.0);
        assert_eq!(effective.tolerance_ms, 60.0);
        assert!(!effective.capped);

        let session = session();
        assert_eq!(session.hold().requested_ms(), 60.0);
        assert_eq!(session.hold().request(Some(20.0)), None);
        assert_eq!(session.hold().effective(100.0).tolerance_ms, 60.0);
    }

    #[test]
    fn a_safety_cap_invalidates_comparability_and_resets_the_streak() {
        let mut session = session();
        // Familiarisation.
        session.observe(&clean(1));
        let mut capped = clean(2);
        capped.conditions.context_cap_ms = 40.0;
        capped.conditions.practice_tolerance_ms = 40.0;
        let event = session.observe(&capped);
        assert_eq!(
            event,
            TrialEvent::NotComparable {
                effective_tolerance_ms: 40.0,
                requested_tolerance_ms: 60.0,
            }
        );
        assert_eq!(session.clean_streak(), 0);
        assert!(!session.attempts().last().unwrap().comparable);
        assert_eq!(
            session.attempts().last().unwrap().effective_tolerance_ms,
            40.0,
            "the effective tolerance is recorded with the attempt"
        );
    }

    #[test]
    fn three_comparable_clean_repetitions_demonstrate_competence() {
        let mut session = session();
        assert_eq!(
            session.observe(&clean(1)),
            TrialEvent::Familiarising { remaining: 0 }
        );
        assert_eq!(
            session.observe(&clean(2)),
            TrialEvent::Practising {
                clean_streak: 1,
                required: 3,
                effective_tolerance_ms: 60.0,
            }
        );
        session.observe(&clean(3));
        let event = session.observe(&clean(4));
        let TrialEvent::Competent {
            clean_attempts,
            restoration: returned,
            ..
        } = event
        else {
            panic!("expected competence, got {event:?}");
        };
        assert_eq!(clean_attempts, 3);
        assert_eq!(returned, restoration());
        assert_eq!(session.stage(), TrialStage::Reassess);
        assert_eq!(session.focus_selection(), vec![2, 3]);
    }

    #[test]
    fn misses_extra_and_wrong_hits_never_count_as_mastery() {
        let mut session = session();
        session.observe(&clean(1));
        session.observe(&observation(2, 3, 4)); // a miss
        assert_eq!(session.clean_streak(), 0);
        let mut extra = clean(3);
        extra.canonical.extra = 1;
        session.observe(&extra);
        assert_eq!(session.clean_streak(), 0, "extra hits are not clean");
        let mut wrong = clean(4);
        wrong.canonical.wrong_instrument = 1;
        session.observe(&wrong);
        assert_eq!(session.clean_streak(), 0, "wrong instruments are not clean");
        // Two clean attempts are not three: no lucky mastery.
        session.observe(&clean(5));
        session.observe(&clean(6));
        assert_eq!(session.stage(), TrialStage::Focus);
    }

    #[test]
    fn first_attempt_failure_then_stable_success() {
        let mut session = session();
        session.observe(&observation(1, 0, 4));
        for attempt in 2..=4 {
            session.observe(&clean(attempt));
        }
        assert_eq!(session.stage(), TrialStage::Reassess);
        assert_eq!(session.clean_streak(), 3);
    }

    #[test]
    fn a_tempo_change_breaks_comparability() {
        let mut session = session();
        session.observe(&clean(1));
        session.observe(&clean(2));
        let mut faster = clean(3);
        faster.conditions.bpm = 65.0;
        assert!(matches!(
            session.observe(&faster),
            TrialEvent::NotComparable { .. }
        ));
        assert_eq!(session.clean_streak(), 0);
    }

    #[test]
    fn cancellation_restores_the_original_selection_loops_and_tolerance() {
        let mut session = session();
        session.observe(&clean(1));
        let restored = session.cancel();
        assert_eq!(restored, restoration());
        assert_eq!(session.stage(), TrialStage::Finished);
        assert_eq!(session.observe(&clean(2)), TrialEvent::Finished);
    }

    #[test]
    fn reassessment_reports_improvement_honestly() {
        let mut session = session();
        for attempt in 1..=4 {
            session.observe(&clean(attempt));
        }
        assert_eq!(session.stage(), TrialStage::Reassess);
        let event = session.observe(&full_observation(5, 3, 4));
        let TrialEvent::Reassessed(reassessment) = event else {
            panic!("expected reassessment, got {event:?}");
        };
        assert_eq!(reassessment.accuracy_pct, 75.0);
        assert_eq!(reassessment.baseline_accuracy_pct, Some(70.0));
        assert_eq!(reassessment.verdict, ReassessmentVerdict::Improved);
        assert!(reassessment.explanation.contains("75"));
    }

    #[test]
    fn reassessment_reports_remaining_difficulty_without_looping() {
        let mut session = TrialSession::start(
            TrialAcceptanceCriteria::default(),
            BarRange::new(2, 3),
            conditions(),
            restoration(),
            Some(90.0),
        )
        .unwrap();
        for attempt in 1..=4 {
            session.observe(&clean(attempt));
        }
        let event = session.observe(&full_observation(5, 2, 4));
        let TrialEvent::Reassessed(reassessment) = event else {
            panic!("expected reassessment, got {event:?}");
        };
        assert_eq!(reassessment.verdict, ReassessmentVerdict::StillDifficult);
        assert_eq!(session.stage(), TrialStage::Finished);
        assert_eq!(session.observe(&clean(6)), TrialEvent::Finished);
    }

    #[test]
    fn retry_restarts_focus_but_keeps_the_baseline() {
        let mut session = session();
        for attempt in 1..=4 {
            session.observe(&clean(attempt));
        }
        session.observe(&full_observation(5, 2, 4));
        assert_eq!(session.focus(), session.retry_focus());
        assert_eq!(session.stage(), TrialStage::Focus);
        assert_eq!(session.clean_streak(), 0);
        assert_eq!(
            session.reassessment(),
            None,
            "a retry does not keep a stale verdict"
        );
    }

    #[test]
    fn baseline_uses_exactly_matching_performed_selections() {
        let mut state = LearningState::new(8);
        let mut full = observation(1, 3, 4);
        full.performed_bars = vec![0, 1, 2, 3];
        state.record(&full, 0);
        let mut focused = observation(2, 1, 4);
        focused.performed_bars = vec![2, 3];
        state.record(&focused, 0);
        assert_eq!(baseline_accuracy_pct(&state, &[0, 1, 2, 3]), Some(75.0));
        assert_eq!(baseline_accuracy_pct(&state, &[2, 3]), Some(25.0));
        assert_eq!(baseline_accuracy_pct(&state, &[1]), None);
    }

    #[test]
    fn attempts_on_other_bars_do_not_count_towards_the_focused_section() {
        let mut session = session();
        let mut elsewhere = clean(1);
        elsewhere.performed_bars = vec![0, 1];
        assert!(matches!(
            session.observe(&elsewhere),
            TrialEvent::NotComparable { .. }
        ));
        assert_eq!(session.clean_streak(), 0);
        // The same attempt on the focused bars is the familiarisation attempt.
        assert_eq!(
            session.observe(&clean(2)),
            TrialEvent::Familiarising { remaining: 0 }
        );
        // And a second elsewhere attempt still cannot start the streak.
        let mut elsewhere = clean(3);
        elsewhere.performed_bars = vec![4, 5];
        session.observe(&elsewhere);
        assert_eq!(session.clean_streak(), 0);
    }

    #[test]
    fn a_changed_exercise_or_content_is_not_comparable() {
        let mut session = session().with_material("exercise-a", "hash-a");
        let mut other_exercise = clean(1);
        other_exercise.exercise = "exercise-b".into();
        assert!(matches!(
            session.observe(&other_exercise),
            TrialEvent::NotComparable { .. }
        ));
        let mut other_content = clean(2);
        other_content.content_hash = "hash-b".into();
        assert!(matches!(
            session.observe(&other_content),
            TrialEvent::NotComparable { .. }
        ));
        let mut same = clean(3);
        same.exercise = "exercise-a".into();
        same.content_hash = "hash-a".into();
        assert_eq!(
            session.observe(&same),
            TrialEvent::Familiarising { remaining: 0 }
        );
    }

    #[test]
    fn reassessment_waits_for_a_comparable_full_context_attempt() {
        let mut session = session().with_original_context(vec![0, 1, 2, 3]);
        for attempt in 1..=4 {
            session.observe(&clean(attempt));
        }
        assert_eq!(session.stage(), TrialStage::Reassess);
        // A focused replay is reported but does not consume the reassessment.
        assert!(matches!(
            session.observe(&observation(5, 4, 4)),
            TrialEvent::NotComparable { .. }
        ));
        assert_eq!(session.stage(), TrialStage::Reassess);
        assert_eq!(session.reassessment(), None);
        // A changed tempo in the full context is also not comparable.
        let mut faster = full_observation(6, 4, 4);
        faster.conditions.bpm = 90.0;
        assert!(matches!(
            session.observe(&faster),
            TrialEvent::NotComparable { .. }
        ));
        assert_eq!(session.stage(), TrialStage::Reassess);
        // Finally a comparable full-context attempt produces the verdict.
        let event = session.observe(&full_observation(7, 3, 4));
        assert!(matches!(event, TrialEvent::Reassessed(_)));
        assert_eq!(session.stage(), TrialStage::Finished);
    }

    #[test]
    fn an_empty_selection_baseline_uses_the_whole_exercise_history() {
        let mut state = LearningState::new(8);
        let mut full = observation(1, 3, 4);
        full.performed_bars = vec![0, 1, 2, 3];
        state.record(&full, 0);
        let mut focused = observation(2, 1, 4);
        focused.performed_bars = vec![2, 3];
        state.record(&focused, 0);
        // Empty means "all bars": the latest settled attempts are the baseline.
        assert_eq!(baseline_accuracy_pct(&state, &[]), Some(50.0));
    }

    #[test]
    fn a_clean_pass_below_a_perfect_baseline_is_not_called_improved() {
        let mut session = TrialSession::start(
            TrialAcceptanceCriteria::default(),
            BarRange::new(2, 3),
            conditions(),
            restoration(),
            Some(100.0),
        )
        .unwrap();
        for attempt in 1..=4 {
            session.observe(&clean(attempt));
        }
        // 96% clean is below a 100% baseline: comparable, not improved.
        let mut almost = full_observation(5, 0, 0);
        almost.canonical = CanonicalAttemptResult {
            expected: 100,
            perfect: 96,
            ..CanonicalAttemptResult::default()
        };
        let event = session.observe(&almost);
        let TrialEvent::Reassessed(reassessment) = event else {
            panic!("expected reassessment, got {event:?}");
        };
        assert_eq!(reassessment.accuracy_pct, 96.0);
        assert_eq!(reassessment.verdict, ReassessmentVerdict::Comparable);
    }

    #[test]
    fn reassessment_keeps_the_canonical_windows_comparable() {
        let mut session = session();
        session.observe(&clean(1));
        let mut different_windows = clean(2);
        different_windows.conditions.canonical = CanonicalWindows {
            perfect_ms: 10.0,
            good_ms: 20.0,
            match_ms: 40.0,
        };
        assert!(matches!(
            session.observe(&different_windows),
            TrialEvent::NotComparable { .. }
        ));
    }

    #[test]
    fn competence_mean_uses_only_the_final_qualifying_streak() {
        let mut session = session();
        // Familiarisation, then a poor comparable attempt, then three clean ones.
        session.observe(&observation(1, 1, 4));
        session.observe(&observation(2, 2, 4));
        session.observe(&clean(3));
        session.observe(&clean(4));
        let event = session.observe(&clean(5));
        let TrialEvent::Competent {
            mean_accuracy_pct, ..
        } = event
        else {
            panic!("expected competence, got {event:?}");
        };
        assert_eq!(
            mean_accuracy_pct, 100.0,
            "earlier poor attempts must not lower the reported streak mean"
        );
    }

    #[test]
    fn a_continuous_loop_restoration_still_runs_single_pass_trial_passes() {
        let mut session = TrialSession::start(
            TrialAcceptanceCriteria::default(),
            BarRange::new(2, 3),
            conditions(),
            TrialRestoration {
                selection: vec![0, 1, 2, 3],
                loops: 0,
                repeat_until_good: true,
                tolerance_ms: 60.0,
                bpm: 60.0,
                metronome: MetronomeSupport::Click,
                subdivision: 1,
            },
            Some(70.0),
        )
        .unwrap();
        // Continuous loops (0) would never settle one comparable attempt.
        assert_eq!(session.single_pass_loops(), 1);
        // The original setting is retained for restoration, not applied to
        // the trial pass itself.
        assert_eq!(session.restoration().loops, 0);
        assert!(session.restoration().repeat_until_good);
        assert_eq!(
            session.cancel(),
            TrialRestoration {
                selection: vec![0, 1, 2, 3],
                loops: 0,
                repeat_until_good: true,
                tolerance_ms: 60.0,
                bpm: 60.0,
                metronome: MetronomeSupport::Click,
                subdivision: 1,
            }
        );
    }

    fn observation_at(
        attempt: u64,
        bpm: f64,
        accuracy: usize,
        expected: usize,
    ) -> AttemptObservation {
        let mut observation = observation(attempt, accuracy, expected);
        observation.conditions.bpm = bpm;
        observation
    }

    fn clean_at(attempt: u64, bpm: f64) -> AttemptObservation {
        observation_at(attempt, bpm, 4, 4)
    }

    /// A trial whose baseline (40%) warrants starting below the 60 BPM target:
    /// 45 BPM floor, 5 BPM steps.
    fn tempo_session() -> TrialSession {
        TrialSession::start(
            TrialAcceptanceCriteria::default(),
            BarRange::new(2, 3),
            conditions(),
            restoration(),
            Some(40.0),
        )
        .unwrap()
        .with_tempo_progression(TempoProgressionConfig::default())
        .unwrap()
    }

    /// Advance one tempo step after familiarisation: the three qualifying
    /// repetitions at `bpm`.
    fn advance_once(session: &mut TrialSession, attempt: &mut u64, bpm: f64) -> TrialEvent {
        let mut event = TrialEvent::Finished;
        for _ in 0..3 {
            *attempt += 1;
            event = session.observe(&clean_at(*attempt, bpm));
        }
        event
    }

    #[test]
    fn tempo_progression_holds_then_advances_and_reassesses_only_at_target() {
        let mut session = tempo_session();
        assert_eq!(session.current_bpm(), 45.0);
        assert_eq!(session.target_bpm(), 60.0);

        // Familiarisation holds the starting tempo.
        let mut attempt = 1;
        assert_eq!(
            session.observe(&clean_at(attempt, 45.0)),
            TrialEvent::Familiarising { remaining: 0 }
        );

        // Sustained success advances one safe step with a configured count-in.
        let event = advance_once(&mut session, &mut attempt, 45.0);
        assert_eq!(
            event,
            TrialEvent::TempoAdvanced {
                from_bpm: 45.0,
                to_bpm: 50.0,
                count_in: CountInChoice::Configured,
                target_reached: false,
            }
        );
        assert_eq!(session.current_bpm(), 50.0);
        assert_eq!(
            session.target_bpm(),
            60.0,
            "the target is preserved separately"
        );

        advance_once(&mut session, &mut attempt, 50.0);
        let event = advance_once(&mut session, &mut attempt, 55.0);
        assert_eq!(
            event,
            TrialEvent::TempoAdvanced {
                from_bpm: 55.0,
                to_bpm: 60.0,
                count_in: CountInChoice::Configured,
                target_reached: true,
            }
        );

        // Competence is only concluded at the original target.
        let mut competent = None;
        for _ in 0..3 {
            attempt += 1;
            if let TrialEvent::Competent { restoration, .. } =
                session.observe(&clean_at(attempt, 60.0))
            {
                competent = Some(restoration);
            }
        }
        assert_eq!(competent.expect("target competence").bpm, 60.0);
        assert_eq!(session.stage(), TrialStage::Reassess);

        // A slower replay is honest practice but not target reassessment.
        assert!(matches!(
            session.observe(&{
                let mut slower = full_observation(attempt + 1, 4, 4);
                slower.conditions.bpm = 45.0;
                slower
            }),
            TrialEvent::NotComparable { .. }
        ));
        assert_eq!(session.stage(), TrialStage::Reassess);
        let event = session.observe(&full_observation(attempt + 2, 4, 4));
        assert!(matches!(event, TrialEvent::Reassessed(_)));
        assert_eq!(session.stage(), TrialStage::Finished);
    }

    #[test]
    fn isolated_failure_resets_the_streak_without_lowering_tempo() {
        let mut session = tempo_session();
        let mut attempt = 1;
        session.observe(&clean_at(attempt, 45.0));
        for _ in 0..2 {
            attempt += 1;
            session.observe(&clean_at(attempt, 45.0));
        }
        attempt += 1;
        let event = session.observe(&observation_at(attempt, 45.0, 2, 4));
        assert!(matches!(
            event,
            TrialEvent::Practising {
                clean_streak: 0,
                ..
            }
        ));
        assert_eq!(
            session.current_bpm(),
            45.0,
            "one poor attempt does not slow down"
        );
        assert_eq!(session.tempo().success_streak(), 0);
        // Two more clean attempts are not enough: a fresh sustained run starts.
        for _ in 0..2 {
            attempt += 1;
            assert!(!matches!(
                session.observe(&clean_at(attempt, 45.0)),
                TrialEvent::TempoAdvanced { .. }
            ));
        }
        assert_eq!(session.current_bpm(), 45.0);
    }

    #[test]
    fn persistent_failure_offers_bounded_recovery_and_restart_keeps_tempo() {
        let mut session = tempo_session();
        let mut attempt = 1;
        session.observe(&clean_at(attempt, 45.0));
        let mut offered = None;
        for _ in 0..TempoProgressionConfig::default().max_attempts_at_floor {
            attempt += 1;
            offered = Some(session.observe(&observation_at(attempt, 45.0, 2, 4)));
        }
        assert_eq!(
            offered.unwrap(),
            TrialEvent::RecoveryOffered {
                at_bpm: 45.0,
                attempts: 6,
            }
        );
        assert!(session.tempo().awaiting_choice());
        // The user restarts at the same tempo; the plan never oscillates down.
        session.retry_focus();
        assert_eq!(session.current_bpm(), 45.0);
        assert!(!session.tempo().awaiting_choice());
        // A restarted round familiarises once more before it is assessed.
        attempt += 1;
        assert_eq!(
            session.observe(&clean_at(attempt, 45.0)),
            TrialEvent::Familiarising { remaining: 0 }
        );
        let event = advance_once(&mut session, &mut attempt, 45.0);
        assert!(matches!(event, TrialEvent::TempoAdvanced { .. }));
    }

    #[test]
    fn metronome_and_tolerance_stay_fixed_through_tempo_progression() {
        let mut session = tempo_session();
        let mut attempt = 1;
        session.observe(&clean_at(attempt, 45.0));
        advance_once(&mut session, &mut attempt, 45.0);
        assert_eq!(session.hold().requested_ms(), 60.0);
        // A changed metronome state is a changed condition, not mixed evidence.
        attempt += 1;
        let mut changed = clean_at(attempt, 50.0);
        changed.conditions.metronome = MetronomeSupport::Off;
        assert!(matches!(
            session.observe(&changed),
            TrialEvent::NotComparable { .. }
        ));
        assert_eq!(session.current_bpm(), 50.0);
    }

    #[test]
    fn user_trial_scenario_progresses_without_target_regression() {
        let mut session = tempo_session();
        let mut attempt = 1;
        let mut seen = vec![session.current_bpm()];
        session.observe(&clean_at(attempt, 45.0));
        for _ in 0..40 {
            attempt += 1;
            // Alternate a success run with an occasional poor attempt.
            let accuracy = if attempt % 5 == 0 { 2 } else { 4 };
            let bpm = session.current_bpm();
            if let TrialEvent::TempoAdvanced { to_bpm, .. } =
                session.observe(&observation_at(attempt, bpm, accuracy, 4))
            {
                seen.push(to_bpm);
            }
            assert!(session.current_bpm() >= *seen.last().unwrap());
            assert_eq!(session.target_bpm(), 60.0);
            if session.stage() == TrialStage::Reassess {
                break;
            }
        }
        assert_eq!(session.stage(), TrialStage::Reassess);
        assert_eq!(session.current_bpm(), 60.0);
        assert!(seen.windows(2).all(|pair| pair[1] > pair[0]));
    }

    fn support_session() -> TrialSession {
        session()
            .with_support(SupportProgressionConfig {
                sustained_difficulty_attempts: 1,
                ..SupportProgressionConfig::default()
            })
            .unwrap()
    }

    fn observation_with_metronome(
        attempt: u64,
        metronome: MetronomeSupport,
        accuracy: usize,
        expected: usize,
    ) -> AttemptObservation {
        let mut observation = observation(attempt, accuracy, expected);
        observation.conditions.metronome = metronome;
        observation
    }

    #[test]
    fn support_adds_one_dimension_on_sustained_difficulty() {
        let mut session = support_session();
        assert_eq!(
            session.observe(&clean(1)),
            TrialEvent::Familiarising { remaining: 0 }
        );
        let TrialEvent::SupportChanged { change } = session.observe(&observation(2, 2, 4)) else {
            panic!("expected a support change");
        };
        assert_eq!(change.dimension, SupportDimension::Metronome);
        assert_eq!(change.from.metronome, MetronomeSupport::Click);
        assert_eq!(change.to.metronome, MetronomeSupport::Subdivision);
        assert_eq!(
            change.from.tolerance_ms, change.to.tolerance_ms,
            "one dimension at a time"
        );
        assert_eq!(session.current_metronome(), MetronomeSupport::Subdivision);
        assert!(!change.explanation.is_empty());
    }

    #[test]
    fn elevated_support_holds_tempo_until_it_is_restored() {
        let mut session = support_session();
        session.observe(&clean(1));
        let TrialEvent::SupportChanged { .. } = session.observe(&observation(2, 2, 4)) else {
            panic!("expected a support change");
        };
        // A qualifying attempt at the elevated support must not advance tempo.
        for attempt in 3..=6 {
            let event = session.observe(&observation_with_metronome(
                attempt,
                MetronomeSupport::Subdivision,
                4,
                4,
            ));
            assert!(
                !matches!(event, TrialEvent::TempoAdvanced { .. }),
                "tempo advanced while support was elevated: {event:?}"
            );
        }
    }

    #[test]
    fn an_attempt_at_stale_support_is_recorded_but_not_counted() {
        let mut session = support_session();
        session.observe(&clean(1));
        let TrialEvent::SupportChanged { change } = session.observe(&observation(2, 2, 4)) else {
            panic!("expected a support change");
        };
        assert_eq!(change.to.metronome, MetronomeSupport::Subdivision);
        // A successor already in flight can still have run with the old click.
        // Its observation records those actual conditions, and the changed
        // support makes it incomparable instead of counting it as mastery at
        // the easier conditions.
        let event = session.observe(&observation_with_metronome(
            3,
            MetronomeSupport::Click,
            4,
            4,
        ));
        assert!(matches!(event, TrialEvent::NotComparable { .. }));
        assert!(!session.attempts().last().unwrap().comparable);
        // At the support now in effect the attempt is assessed normally.
        let event = session.observe(&observation_with_metronome(
            4,
            MetronomeSupport::Subdivision,
            4,
            4,
        ));
        assert!(!matches!(event, TrialEvent::NotComparable { .. }));
        assert!(session.attempts().last().unwrap().comparable);
    }

    #[test]
    fn cancellation_restores_the_original_support() {
        let mut session = support_session();
        session.observe(&clean(1));
        session.observe(&observation(2, 2, 4));
        assert_eq!(session.current_metronome(), MetronomeSupport::Subdivision);
        let restored = session.cancel();
        assert_eq!(restored.metronome, MetronomeSupport::Click);
        assert_eq!(session.current_metronome(), MetronomeSupport::Click);
        assert_eq!(session.hold().requested_ms(), 60.0);
    }

    #[test]
    fn competence_restores_support_before_reassessment() {
        let mut session = support_session();
        session.observe(&clean(1));
        session.observe(&observation(2, 2, 4));
        let mut event = TrialEvent::Finished;
        for attempt in 3..=20 {
            let metronome = session.current_metronome();
            event = session.observe(&observation_with_metronome(attempt, metronome, 4, 4));
            if matches!(event, TrialEvent::Competent { .. }) {
                break;
            }
        }
        assert!(
            matches!(event, TrialEvent::Competent { .. }),
            "expected competence, got {event:?}"
        );
        assert_eq!(session.stage(), TrialStage::Reassess);
        assert_eq!(session.current_metronome(), MetronomeSupport::Click);
    }

    /// Automated counterpart of the manual eighth-to-sixteenth trial: drives
    /// sixteenth-note-density material through the whole focused cycle.
    ///
    /// This is policy evidence, not the manual real-device trial recorded in
    /// `docs/adaptive-learning-controller.md`. It cannot establish audio
    /// latency or how the transition feels to play.
    #[test]
    fn eighth_to_sixteenth_transition_runs_support_tempo_and_reassessment() {
        // 60 BPM sixteenths are 250 ms apart; 45% of that is 112.5 ms.
        const CAP_MS: f64 = 112.5;
        let conditions = PracticeConditions::new(60.0, MetronomeSupport::Click, 60.0, CAP_MS);
        let mut session = TrialSession::start(
            TrialAcceptanceCriteria::default(),
            BarRange::new(2, 3),
            conditions,
            restoration(),
            Some(50.0),
        )
        .unwrap()
        .with_tempo_progression(TempoProgressionConfig::default())
        .unwrap()
        .with_support(SupportProgressionConfig {
            sustained_difficulty_attempts: 1,
            ..SupportProgressionConfig::default()
        })
        .unwrap();
        assert_eq!(
            session.current_bpm(),
            45.0,
            "a low baseline starts below the original target"
        );

        let observation_at = |attempt: u64,
                              bpm: f64,
                              metronome: MetronomeSupport,
                              tolerance_ms: f64,
                              perfect: usize,
                              early: usize,
                              missed: usize| {
            let expected = perfect + early + missed;
            let mut observation = AttemptObservation::new(
                attempt,
                "exercise",
                vec![2, 3],
                PracticeConditions::new(bpm, metronome, tolerance_ms, CAP_MS),
            );
            observation.canonical = CanonicalAttemptResult {
                expected,
                perfect,
                early,
                missed,
                ..CanonicalAttemptResult::default()
            };
            observation.bars = vec![BarObservation {
                bar: 2,
                expected,
                perfect,
                good: 0,
                early,
                late: 0,
                missed,
                extra: 0,
                wrong_instrument: 0,
                matched_errors_ms: vec![10.0; perfect + early],
            }];
            observation
        };

        assert!(matches!(
            session.observe(&observation_at(
                1,
                45.0,
                MetronomeSupport::Click,
                60.0,
                4,
                0,
                0
            )),
            TrialEvent::Familiarising { .. }
        ));

        // Sustained sixteenth-note difficulty adds the metronome first.
        let TrialEvent::SupportChanged { change } = session.observe(&observation_at(
            2,
            45.0,
            MetronomeSupport::Click,
            60.0,
            7,
            2,
            1,
        )) else {
            panic!("expected metronome support to be added");
        };
        assert_eq!(change.dimension, SupportDimension::Metronome);
        assert_eq!(change.to.metronome, MetronomeSupport::Subdivision);

        // Then attributable timing evidence widens the practice-only window.
        let TrialEvent::SupportChanged { change } = session.observe(&observation_at(
            3,
            45.0,
            MetronomeSupport::Subdivision,
            60.0,
            7,
            2,
            1,
        )) else {
            panic!("expected the practice window to widen");
        };
        assert_eq!(change.dimension, SupportDimension::PracticeTolerance);
        assert_eq!(change.to.tolerance_ms, 68.0);

        let mut attempt = 4;
        let mut tempo_steps = Vec::new();
        let mut tightened = false;
        let mut metronome_removed = false;
        loop {
            let metronome = session.current_metronome();
            let tolerance = session.hold().requested_ms();
            let bpm = session.current_bpm();
            let event = session.observe(&observation_at(
                attempt, bpm, metronome, tolerance, 10, 0, 0,
            ));
            attempt += 1;
            match event {
                TrialEvent::SupportChanged { change } => match change.dimension {
                    SupportDimension::PracticeTolerance => {
                        tightened = true;
                        assert_eq!(change.to.tolerance_ms, 60.0);
                    }
                    SupportDimension::Metronome => {
                        metronome_removed = true;
                        assert_eq!(change.to.metronome, MetronomeSupport::Click);
                    }
                },
                TrialEvent::TempoAdvanced {
                    from_bpm, to_bpm, ..
                } => {
                    tempo_steps.push((from_bpm, to_bpm));
                }
                TrialEvent::Competent { .. } => break,
                _ => {}
            }
            assert!(attempt < 40, "trial did not reach competence");
        }
        assert!(tightened, "the intended precision was restored");
        assert!(metronome_removed, "extra metronome support was removed");
        assert_eq!(
            tempo_steps,
            vec![(45.0, 50.0), (50.0, 55.0), (55.0, 60.0)],
            "tempo only advanced after support was back at the intended conditions"
        );
        assert_eq!(session.stage(), TrialStage::Reassess);
        assert_eq!(session.current_bpm(), 60.0);

        let mut reassessment =
            observation_at(attempt, 60.0, MetronomeSupport::Click, 60.0, 9, 0, 1);
        reassessment.performed_bars = vec![0, 1, 2, 3];
        let TrialEvent::Reassessed(result) = session.observe(&reassessment) else {
            panic!("expected the full-context reassessment");
        };
        assert_eq!(result.verdict, ReassessmentVerdict::Improved);
    }
}
