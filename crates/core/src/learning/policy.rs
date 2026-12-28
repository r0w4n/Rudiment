//! Learning policy: the independently editable progression strategy.
//!
//! A policy composes the mechanisms in [`super::mechanisms`] into an explicit
//! [`LearningDecision`]. It owns pedagogical choices (when to repeat,
//! consolidate, advance, add or remove support, revisit material or complete)
//! but never transport, metronome scheduling, tempo application, hit matching
//! or scoring. The decision is applied by the existing practice execution
//! capabilities at an attempt boundary.
//!
//! Policies share the same observation and decision contracts. There is no
//! policy registry or plugin framework.

use std::fmt;

use super::coach_retest::{
    CoachRetest, CoachRetestBaseline, CoachRetestResult, straight_eighth_offbeat,
};
use super::coach_speed::{
    CoachSpeedCheck, CoachSpeedControls, CoachSpeedOfferKind, SPEED_CHECK_CLEAN_PASSES,
    SPEED_CHECK_MAX_ATTEMPTS,
};
use super::guidance::{
    DecisionGuidance, GuidanceAction, GuidanceOutcome, ObservedCounts, missing_prerequisite,
};
use super::mechanisms::{
    Acceptance, AcceptanceCriteria, AttemptQuality, MechanismError, PracticeArea,
    PrecisionAuthority, PrecisionError, Sustained, conditions_changed,
    consecutive_tempo_reductions, detect_sustained, evaluate_acceptance, familiarisation_remaining,
    identify_practice_areas,
};
use super::observation::{AttemptObservation, BarRange, MetronomeSupport, PracticeConditions};
use super::state::LearningState;

const BPM_EPSILON: f64 = 1e-6;
const TOLERANCE_EPSILON_MS: f64 = 1e-9;

/// Tempo parameters of a learning policy.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TempoPolicyConfig {
    pub start_bpm: f64,
    pub min_bpm: f64,
    pub max_bpm: f64,
    pub step_bpm: f64,
}

impl Default for TempoPolicyConfig {
    fn default() -> Self {
        Self {
            start_bpm: 60.0,
            min_bpm: 30.0,
            max_bpm: 200.0,
            step_bpm: 5.0,
        }
    }
}

/// Practice-tolerance parameters of a learning policy. Safety bounds live in
/// [`super::mechanisms::PrecisionMechanism`], not here.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PrecisionPolicyConfig {
    pub initial_tolerance_ms: f64,
    pub step_ms: f64,
    pub min_tolerance_ms: f64,
    pub max_tolerance_ms: f64,
    /// Pedagogical choice: tighten the practice window after consistent
    /// success. Never changes canonical scoring.
    pub adapt_on_success: bool,
    /// Pedagogical choice: loosen the practice window before lowering tempo.
    pub adapt_on_difficulty: bool,
}

impl Default for PrecisionPolicyConfig {
    fn default() -> Self {
        Self {
            initial_tolerance_ms: 60.0,
            step_ms: 8.0,
            min_tolerance_ms: 20.0,
            max_tolerance_ms: 100.0,
            adapt_on_success: true,
            adapt_on_difficulty: true,
        }
    }
}

/// Metronome-support parameters of a learning policy.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MetronomePolicyConfig {
    pub enable_below_accuracy_pct: f64,
    pub disable_above_accuracy_pct: f64,
}

impl Default for MetronomePolicyConfig {
    fn default() -> Self {
        Self {
            enable_below_accuracy_pct: 80.0,
            disable_above_accuracy_pct: 95.0,
        }
    }
}

/// Explicit, inspectable parameters for one learning policy.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LearningPolicyConfig {
    pub familiarisation_attempts: u32,
    pub evidence_capacity: usize,
    pub acceptance: AcceptanceCriteria,
    pub difficulty_accuracy_pct: f64,
    pub sustained_attempts: u32,
    pub recurring_bar_failures: u32,
    pub max_section_bars: usize,
    pub max_consecutive_reductions: u32,
    pub tempo: TempoPolicyConfig,
    pub precision: PrecisionPolicyConfig,
    pub metronome: MetronomePolicyConfig,
    /// Deliberately opt in to changing more than one difficulty dimension in
    /// one decision. Defaults to false ("one dimension at a time").
    pub allow_combined_difficulty_change: bool,
}

impl Default for LearningPolicyConfig {
    fn default() -> Self {
        Self {
            familiarisation_attempts: 3,
            evidence_capacity: 8,
            acceptance: AcceptanceCriteria::default(),
            difficulty_accuracy_pct: 80.0,
            sustained_attempts: 3,
            recurring_bar_failures: 2,
            max_section_bars: 4,
            max_consecutive_reductions: 2,
            tempo: TempoPolicyConfig::default(),
            precision: PrecisionPolicyConfig::default(),
            metronome: MetronomePolicyConfig::default(),
            allow_combined_difficulty_change: false,
        }
    }
}

impl LearningPolicyConfig {
    /// Reject settings that would make decisions ambiguous or unsafe.
    pub fn validated(self) -> Result<Self, ConfigError> {
        let tempo = self.tempo;
        if !tempo.start_bpm.is_finite() || !tempo.min_bpm.is_finite() || !tempo.max_bpm.is_finite()
        {
            return Err(ConfigError::NonFiniteTempo);
        }
        if tempo.min_bpm >= tempo.max_bpm {
            return Err(ConfigError::InvertedTempoRange);
        }
        if !(tempo.min_bpm..=tempo.max_bpm).contains(&tempo.start_bpm) {
            return Err(ConfigError::StartTempoOutOfRange);
        }
        if !tempo.step_bpm.is_finite() || tempo.step_bpm <= 0.0 {
            return Err(ConfigError::NonPositiveTempoStep);
        }

        let precision = self.precision;
        if !precision.initial_tolerance_ms.is_finite()
            || !precision.step_ms.is_finite()
            || !precision.min_tolerance_ms.is_finite()
            || !precision.max_tolerance_ms.is_finite()
        {
            return Err(ConfigError::NonFinitePrecision);
        }
        if precision.min_tolerance_ms >= precision.max_tolerance_ms {
            return Err(ConfigError::InvertedToleranceRange);
        }
        if !(precision.min_tolerance_ms..=precision.max_tolerance_ms)
            .contains(&precision.initial_tolerance_ms)
        {
            return Err(ConfigError::InitialToleranceOutOfRange);
        }
        if precision.step_ms <= 0.0 {
            return Err(ConfigError::NonPositiveToleranceStep);
        }

        if self.evidence_capacity == 0 {
            return Err(ConfigError::EmptyEvidenceWindow);
        }
        if self.sustained_attempts == 0 {
            return Err(ConfigError::ZeroSustainedAttempts);
        }
        if self.recurring_bar_failures == 0 {
            return Err(ConfigError::ZeroRecurringFailures);
        }
        if self.max_section_bars == 0 {
            return Err(ConfigError::EmptySectionLimit);
        }
        if !self.difficulty_accuracy_pct.is_finite()
            || !(0.0..=100.0).contains(&self.difficulty_accuracy_pct)
            || self.difficulty_accuracy_pct >= self.acceptance.min_accuracy_pct
        {
            return Err(ConfigError::InvalidDifficultyThreshold);
        }
        if !self.metronome.enable_below_accuracy_pct.is_finite()
            || !self.metronome.disable_above_accuracy_pct.is_finite()
            || self.metronome.enable_below_accuracy_pct >= self.metronome.disable_above_accuracy_pct
        {
            return Err(ConfigError::InvalidMetronomeThresholds);
        }
        self.acceptance
            .validate()
            .map_err(ConfigError::Acceptance)?;
        Ok(self)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfigError {
    NonFiniteTempo,
    InvertedTempoRange,
    StartTempoOutOfRange,
    NonPositiveTempoStep,
    NonFinitePrecision,
    InvertedToleranceRange,
    InitialToleranceOutOfRange,
    NonPositiveToleranceStep,
    EmptyEvidenceWindow,
    ZeroSustainedAttempts,
    ZeroRecurringFailures,
    EmptySectionLimit,
    InvalidDifficultyThreshold,
    InvalidMetronomeThresholds,
    Acceptance(MechanismError),
}

impl fmt::Display for ConfigError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "invalid learning policy configuration: {self:?}")
    }
}

impl std::error::Error for ConfigError {}

/// The explicit next step a policy requests.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PracticeIntent {
    Familiarise,
    Repeat,
    Consolidate,
    Advance,
    AddSupport,
    RemoveSupport,
    Revisit,
    Hold,
    Complete,
}

impl PracticeIntent {
    pub fn label(self) -> &'static str {
        match self {
            Self::Familiarise => "familiarise",
            Self::Repeat => "repeat",
            Self::Consolidate => "consolidate",
            Self::Advance => "advance",
            Self::AddSupport => "add support",
            Self::RemoveSupport => "remove support",
            Self::Revisit => "revisit",
            Self::Hold => "hold",
            Self::Complete => "complete",
        }
    }
}

/// Requested tempo, always absolute so applying it is unambiguous.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TempoRequest {
    Hold,
    Set(f64),
}

/// Requested metronome support.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MetronomeRequest {
    Hold,
    Set(MetronomeSupport),
}

/// Requested practice-only tolerance. Never a canonical scoring change.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PrecisionRequest {
    Hold,
    SetToleranceMs(f64),
}

/// Which material the next attempt should cover.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PracticeScope {
    FullSelection,
    Section(BarRange),
}

/// One difficulty dimension a decision changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DifficultyDimension {
    Tempo,
    Metronome,
    Precision,
}

/// Structured explanation: a stable code plus a human-readable summary.
#[derive(Debug, Clone, PartialEq)]
pub struct DecisionExplanation {
    pub code: ExplanationCode,
    pub summary: String,
}

/// Every explanation code, defined once so the full set can never drift from
/// the enum: adding a variant to the invocation below also adds it to
/// [`ExplanationCode::ALL`] and the exhaustive [`ExplanationCode::as_str`]
/// match.
macro_rules! explanation_codes {
    ($($variant:ident),* $(,)?) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum ExplanationCode {
            $($variant),*
        }

        impl ExplanationCode {
            /// Every constructible explanation code, in declaration order.
            pub const ALL: &'static [Self] = &[$(Self::$variant),*];

            /// Stable diagnostic name, also used by the URL-gated preview.
            pub fn as_str(self) -> &'static str {
                match self {
                    $(Self::$variant => stringify!($variant)),*
                }
            }

            /// Resolve a diagnostic name back to its code.
            pub fn from_name(name: &str) -> Option<Self> {
                Self::ALL
                    .iter()
                    .copied()
                    .find(|code| code.as_str() == name)
            }
        }
    };
}

explanation_codes! {
    Familiarising,
    InputMissing,
    EvidenceInsufficient,
    SustainedSuccess,
    MasteryUnderConditions,
    ConditionBoundaryHold,
    SupportAdded,
    SupportRemoved,
    TempoAdvanced,
    TempoReduced,
    PrecisionAdjusted,
    PolicyHold,
    Complete,
}

/// Evidence snapshot used by a decision, so an explanation is auditable.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DecisionEvidence {
    pub assessed_attempts: u32,
    pub mean_accuracy_pct: Option<f64>,
    pub success_streak: u32,
    pub difficulty_streak: u32,
    pub familiarisation_remaining: u32,
    pub mastery_under_conditions: bool,
}

impl DecisionEvidence {
    fn gather(
        state: &LearningState,
        observation: &AttemptObservation,
        config: &LearningPolicyConfig,
    ) -> Self {
        let summary = state.evidence().comparable_summary(observation.conditions);
        let sustained = detect_sustained(
            state.evidence(),
            config.acceptance.min_accuracy_pct,
            config.difficulty_accuracy_pct,
            config.sustained_attempts,
            observation.conditions,
        )
        .unwrap_or(Sustained::None);
        let (success_streak, difficulty_streak) = match sustained {
            Sustained::Success { attempts } => (attempts, 0),
            Sustained::Difficulty { attempts } => (0, attempts),
            Sustained::None => (0, 0),
        };
        Self {
            assessed_attempts: summary.attempts,
            mean_accuracy_pct: summary.mean_accuracy_pct,
            success_streak,
            difficulty_streak,
            familiarisation_remaining: familiarisation_remaining(
                state.familiarisation_completed(),
                config.familiarisation_attempts,
            ),
            mastery_under_conditions: state.mastery_under(observation.conditions).is_some(),
        }
    }
}

/// The explicit intent produced at one attempt boundary.
#[derive(Debug, Clone, PartialEq)]
pub struct LearningDecision {
    pub intent: PracticeIntent,
    pub scope: PracticeScope,
    pub tempo: TempoRequest,
    pub metronome: MetronomeRequest,
    pub precision: PrecisionRequest,
    pub explanation: DecisionExplanation,
    pub evidence: DecisionEvidence,
    /// Structured facts for the player: observed counts, missing input, the
    /// single next action, the successor's conditions and the success measure.
    pub guidance: DecisionGuidance,
    pub(super) coach_retest: Option<CoachRetestBaseline>,
}

impl LearningDecision {
    /// Difficulty dimensions this decision would actually change.
    pub fn changed_dimensions(&self, current: PracticeConditions) -> Vec<DifficultyDimension> {
        let mut changed = Vec::new();
        if let TempoRequest::Set(bpm) = self.tempo
            && (bpm - current.bpm).abs() > BPM_EPSILON
        {
            changed.push(DifficultyDimension::Tempo);
        }
        if let MetronomeRequest::Set(metronome) = self.metronome
            && (metronome != current.metronome
                || self.guidance.next.click_subdivision != current.click_subdivision)
        {
            changed.push(DifficultyDimension::Metronome);
        }
        if let PrecisionRequest::SetToleranceMs(tolerance) = self.precision
            && (tolerance - current.practice_tolerance_ms).abs() > TOLERANCE_EPSILON_MS
        {
            changed.push(DifficultyDimension::Precision);
        }
        changed
    }

    /// Reject ambiguous, unsafe or unauthorised decisions before the execution
    /// layer applies them.
    pub fn validate(
        &self,
        config: &LearningPolicyConfig,
        current: PracticeConditions,
        precision_authority: PrecisionAuthority,
    ) -> Result<(), DecisionError> {
        match self.tempo {
            TempoRequest::Hold => {}
            TempoRequest::Set(bpm) => {
                if !bpm.is_finite() {
                    return Err(DecisionError::NonFiniteTempo);
                }
                if !(config.tempo.min_bpm..=config.tempo.max_bpm).contains(&bpm) {
                    return Err(DecisionError::TempoOutOfBounds { bpm });
                }
            }
        }
        match self.precision {
            PrecisionRequest::Hold => {}
            PrecisionRequest::SetToleranceMs(tolerance) => {
                if !tolerance.is_finite() {
                    return Err(DecisionError::NonFiniteTolerance);
                }
                if !(config.precision.min_tolerance_ms..=config.precision.max_tolerance_ms)
                    .contains(&tolerance)
                {
                    return Err(DecisionError::ToleranceOutOfBounds { tolerance });
                }
                if tolerance > current.context_cap_ms + TOLERANCE_EPSILON_MS {
                    return Err(DecisionError::ToleranceAboveContextCap {
                        tolerance,
                        cap: current.context_cap_ms,
                    });
                }
                if precision_authority == PrecisionAuthority::LegacyAutonomous {
                    return Err(DecisionError::PrecisionNotAuthorised);
                }
            }
        }

        let changed = self.changed_dimensions(current);
        if changed.contains(&DifficultyDimension::Tempo)
            && changed.contains(&DifficultyDimension::Precision)
        {
            return Err(DecisionError::PrecisionMustHoldAcrossTempoChange);
        }
        if !config.allow_combined_difficulty_change && changed.len() > 1 {
            return Err(DecisionError::MultipleDifficultyChanges { changed });
        }
        if self.intent == PracticeIntent::Familiarise && !changed.is_empty() {
            return Err(DecisionError::FamiliarisationChangedDifficulty);
        }
        if self.intent == PracticeIntent::Advance
            && let TempoRequest::Set(bpm) = self.tempo
            && bpm < current.bpm - BPM_EPSILON
        {
            return Err(DecisionError::AdvanceReducedTempo);
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum DecisionError {
    NonFiniteTempo,
    NonFiniteTolerance,
    TempoOutOfBounds { bpm: f64 },
    ToleranceOutOfBounds { tolerance: f64 },
    ToleranceAboveContextCap { tolerance: f64, cap: f64 },
    PrecisionNotAuthorised,
    PrecisionMustHoldAcrossTempoChange,
    MultipleDifficultyChanges { changed: Vec<DifficultyDimension> },
    FamiliarisationChangedDifficulty,
    AdvanceReducedTempo,
}

impl fmt::Display for DecisionError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "rejected learning decision: {self:?}")
    }
}

impl std::error::Error for DecisionError {}

/// A learning strategy that composes the shared mechanisms.
///
/// The trait is deliberately small: two concrete policies justify it, and it
/// carries no registry, lifecycle or plugin machinery.
pub trait LearningPolicy {
    fn id(&self) -> &'static str;

    fn decide(
        &self,
        state: &LearningState,
        observation: &AttemptObservation,
        config: &LearningPolicyConfig,
        precision_authority: PrecisionAuthority,
    ) -> LearningDecision;
}

/// The agreed learning cycle: observe silently, familiarise, assess repeated
/// comparable attempts, then change one difficulty dimension at a time.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AdaptiveLearningPolicy;

impl LearningPolicy for AdaptiveLearningPolicy {
    fn id(&self) -> &'static str {
        "adaptive"
    }

    fn decide(
        &self,
        state: &LearningState,
        observation: &AttemptObservation,
        config: &LearningPolicyConfig,
        precision_authority: PrecisionAuthority,
    ) -> LearningDecision {
        let current = observation.conditions;
        let remaining = familiarisation_remaining(
            state.familiarisation_completed(),
            config.familiarisation_attempts,
        );
        if remaining > 0 {
            return decision(
                state,
                observation,
                config,
                PracticeIntent::Familiarise,
                PracticeScope::FullSelection,
                TempoRequest::Hold,
                MetronomeRequest::Hold,
                PrecisionRequest::Hold,
                ExplanationCode::Familiarising,
                format!(
                    "Familiarisation: {remaining} attempt(s) before progression is assessed; feedback stays normal."
                ),
            );
        }

        // An aborted or invalid pass is feedback history, not comparable
        // performance. Even when earlier attempts already showed sustained
        // success or difficulty, an incomplete run must not move tempo,
        // support or precision: hold everything and retest the same material.
        if !observation.outcome.is_settled() {
            return decision(
                state,
                observation,
                config,
                PracticeIntent::Hold,
                PracticeScope::FullSelection,
                TempoRequest::Hold,
                MetronomeRequest::Hold,
                PrecisionRequest::Hold,
                ExplanationCode::PolicyHold,
                "Incomplete pass: holding every condition and retesting the same material.".into(),
            );
        }

        // A settled attempt with no attributable performance cannot justify any
        // difficulty movement. Recover first: hold tempo, support and
        // precision, and never claim success from an unusable attempt.
        //
        // The first unusable attempt in a run owns the recovery guidance. If the
        // next attempt also arrives with no usable performance, the player has
        // not recovered: without audible support there is no established pulse
        // to adapt, so the run stays held and the recovery action remains the
        // single instruction. Missing input never adds metronome support.
        let missing = missing_prerequisite(&ObservedCounts::from_canonical(observation.canonical))
            .filter(|missing| missing.blocks_progression());
        if let Some(missing) = missing {
            let previous_attempt_unusable =
                state
                    .attempts()
                    .iter()
                    .rev()
                    .nth(1)
                    .is_some_and(|previous| {
                        previous.exercise == observation.exercise
                            && previous.outcome.is_settled()
                            && previous.canonical.expected > 0
                            && previous.canonical.matched() == 0
                    });
            if !previous_attempt_unusable {
                return decision(
                    state,
                    observation,
                    config,
                    PracticeIntent::Repeat,
                    PracticeScope::FullSelection,
                    TempoRequest::Hold,
                    MetronomeRequest::Hold,
                    PrecisionRequest::Hold,
                    ExplanationCode::InputMissing,
                    missing.summary(),
                );
            }
            // Still no usable performance: the player has not recovered.
            // Hold every dimension regardless of click support, so missing
            // input can never add support, lower tempo or claim success. The
            // guidance keeps the recovery action as the single instruction.
            return decision(
                state,
                observation,
                config,
                PracticeIntent::Hold,
                PracticeScope::FullSelection,
                TempoRequest::Hold,
                MetronomeRequest::Hold,
                PrecisionRequest::Hold,
                ExplanationCode::PolicyHold,
                format!(
                    "{} Conditions are held until this is resolved.",
                    missing.summary()
                ),
            );
        }

        if conditions_changed(state.previous_conditions(), current) {
            return decision(
                state,
                observation,
                config,
                PracticeIntent::Repeat,
                PracticeScope::FullSelection,
                TempoRequest::Hold,
                MetronomeRequest::Hold,
                PrecisionRequest::Hold,
                ExplanationCode::ConditionBoundaryHold,
                "Practice conditions changed at this boundary: repeating at stable conditions until comparable evidence exists."
                    .into(),
            );
        }

        let sustained = detect_sustained(
            state.evidence(),
            config.acceptance.min_accuracy_pct,
            config.difficulty_accuracy_pct,
            config.sustained_attempts,
            current,
        )
        .unwrap_or(Sustained::None);
        let acceptance = evaluate_acceptance(&config.acceptance, state.evidence(), current);
        let summary = state.evidence().comparable_summary(observation.conditions);

        match sustained {
            Sustained::Success { attempts } => {
                if current.metronome != MetronomeSupport::Off
                    && summary.mean_accuracy_pct.unwrap_or(0.0)
                        >= config.metronome.disable_above_accuracy_pct
                {
                    return decision(
                        state,
                        observation,
                        config,
                        PracticeIntent::RemoveSupport,
                        PracticeScope::FullSelection,
                        TempoRequest::Hold,
                        MetronomeRequest::Set(MetronomeSupport::Off),
                        PrecisionRequest::Hold,
                        ExplanationCode::SupportRemoved,
                        format!(
                            "{attempts} consistent attempts: removing metronome support at the same tempo."
                        ),
                    );
                }
                if matches!(acceptance, Acceptance::Accepted { .. }) {
                    let mastery = state.mastery_under(current).is_some();
                    let next = (current.bpm + config.tempo.step_bpm).min(config.tempo.max_bpm);
                    if mastery
                        && current.metronome == MetronomeSupport::Off
                        && next <= current.bpm + BPM_EPSILON
                    {
                        return decision(
                            state,
                            observation,
                            config,
                            PracticeIntent::Complete,
                            PracticeScope::FullSelection,
                            TempoRequest::Hold,
                            MetronomeRequest::Hold,
                            PrecisionRequest::Hold,
                            ExplanationCode::Complete,
                            "Competence demonstrated under the current conditions at the supported maximum."
                                .into(),
                        );
                    }
                    if next > current.bpm + BPM_EPSILON {
                        return decision(
                            state,
                            observation,
                            config,
                            PracticeIntent::Advance,
                            PracticeScope::FullSelection,
                            TempoRequest::Set(next),
                            MetronomeRequest::Hold,
                            PrecisionRequest::Hold,
                            ExplanationCode::TempoAdvanced,
                            format!(
                                "Accepted evidence at {}% mean accuracy: advancing to {} BPM; practice tolerance holds across the tempo change.",
                                summary.mean_accuracy_pct.unwrap_or(0.0).round(),
                                next.round()
                            ),
                        );
                    }
                    return decision(
                        state,
                        observation,
                        config,
                        PracticeIntent::Consolidate,
                        PracticeScope::FullSelection,
                        TempoRequest::Hold,
                        MetronomeRequest::Hold,
                        PrecisionRequest::Hold,
                        ExplanationCode::MasteryUnderConditions,
                        "Competence demonstrated at the supported maximum; consolidating."
                            .into(),
                    );
                }
                let precision = if precision_authority == PrecisionAuthority::PolicyOwned
                    && config.precision.adapt_on_success
                    && current.practice_tolerance_ms
                        > config.precision.min_tolerance_ms + TOLERANCE_EPSILON_MS
                {
                    PrecisionRequest::SetToleranceMs(
                        (current.practice_tolerance_ms - config.precision.step_ms)
                            .max(config.precision.min_tolerance_ms),
                    )
                } else {
                    PrecisionRequest::Hold
                };
                let code = if precision == PrecisionRequest::Hold {
                    ExplanationCode::SustainedSuccess
                } else {
                    ExplanationCode::PrecisionAdjusted
                };
                decision(
                    state,
                    observation,
                    config,
                    PracticeIntent::Consolidate,
                    PracticeScope::FullSelection,
                    TempoRequest::Hold,
                    MetronomeRequest::Hold,
                    precision,
                    code,
                    "Consistent success: consolidating; at most one difficulty dimension changes."
                        .into(),
                )
            }
            Sustained::Difficulty { attempts } => {
                let areas = identify_practice_areas(
                    state,
                    config.recurring_bar_failures,
                    config.max_section_bars,
                );
                let scope = areas
                    .first()
                    .map(|area: &PracticeArea| PracticeScope::Section(area.range))
                    .unwrap_or(PracticeScope::FullSelection);
                if current.metronome == MetronomeSupport::Off {
                    return decision(
                        state,
                        observation,
                        config,
                        PracticeIntent::AddSupport,
                        scope,
                        TempoRequest::Hold,
                        MetronomeRequest::Set(MetronomeSupport::Click),
                        PrecisionRequest::Hold,
                        ExplanationCode::SupportAdded,
                        format!(
                            "{attempts} difficult attempts: adding metronome support before changing tempo."
                        ),
                    );
                }
                // The material context cap is a safety bound, not a policy
                // option: never request a width the attempt could not use.
                let precision_cap = config
                    .precision
                    .max_tolerance_ms
                    .min(current.context_cap_ms);
                if precision_authority == PrecisionAuthority::PolicyOwned
                    && config.precision.adapt_on_difficulty
                    && AttemptQuality::from_canonical(observation.canonical).attributable()
                    && current.practice_tolerance_ms < precision_cap - TOLERANCE_EPSILON_MS
                {
                    return decision(
                        state,
                        observation,
                        config,
                        PracticeIntent::Revisit,
                        scope,
                        TempoRequest::Hold,
                        MetronomeRequest::Hold,
                        PrecisionRequest::SetToleranceMs(
                            (current.practice_tolerance_ms + config.precision.step_ms)
                                .min(precision_cap),
                        ),
                        ExplanationCode::PrecisionAdjusted,
                        "Difficult attempts: widening the practice-only window before lowering tempo."
                            .into(),
                    );
                }
                let reductions = consecutive_tempo_reductions(state);
                if reductions < config.max_consecutive_reductions {
                    let next = (current.bpm - config.tempo.step_bpm).max(config.tempo.min_bpm);
                    if next < current.bpm - BPM_EPSILON {
                        return decision(
                            state,
                            observation,
                            config,
                            PracticeIntent::Revisit,
                            scope,
                            TempoRequest::Set(next),
                            MetronomeRequest::Hold,
                            PrecisionRequest::Hold,
                            ExplanationCode::TempoReduced,
                            format!(
                                "Difficult attempts: reducing tempo to {} BPM after exhausting support and precision options.",
                                next.round()
                            ),
                        );
                    }
                }
                decision(
                    state,
                    observation,
                    config,
                    PracticeIntent::Revisit,
                    scope,
                    TempoRequest::Hold,
                    MetronomeRequest::Hold,
                    PrecisionRequest::Hold,
                    ExplanationCode::PolicyHold,
                    "Difficult attempts: holding at stable conditions instead of repeating a tempo reduction."
                        .into(),
                )
            }
            Sustained::None => decision(
                state,
                observation,
                config,
                PracticeIntent::Repeat,
                PracticeScope::FullSelection,
                TempoRequest::Hold,
                MetronomeRequest::Hold,
                PrecisionRequest::Hold,
                ExplanationCode::EvidenceInsufficient,
                "Not enough comparable settled evidence yet: repeating without changing difficulty."
                    .into(),
            ),
        }
    }
}

/// A contrasting strategy: familiarise, then repeat unchanged forever.
///
/// It uses the same state, evidence window and familiarisation mechanism as
/// [`AdaptiveLearningPolicy`]; only the policy composition differs.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FixedRepeatPolicy;

impl LearningPolicy for FixedRepeatPolicy {
    fn id(&self) -> &'static str {
        "fixed-repeat"
    }

    fn decide(
        &self,
        state: &LearningState,
        observation: &AttemptObservation,
        config: &LearningPolicyConfig,
        _precision_authority: PrecisionAuthority,
    ) -> LearningDecision {
        let remaining = familiarisation_remaining(
            state.familiarisation_completed(),
            config.familiarisation_attempts,
        );
        if remaining > 0 {
            return decision(
                state,
                observation,
                config,
                PracticeIntent::Familiarise,
                PracticeScope::FullSelection,
                TempoRequest::Hold,
                MetronomeRequest::Hold,
                PrecisionRequest::Hold,
                ExplanationCode::Familiarising,
                format!("Familiarisation: {remaining} attempt(s) remaining."),
            );
        }
        decision(
            state,
            observation,
            config,
            PracticeIntent::Repeat,
            PracticeScope::FullSelection,
            TempoRequest::Hold,
            MetronomeRequest::Hold,
            PrecisionRequest::Hold,
            ExplanationCode::PolicyHold,
            "Fixed policy: repeating the same material at the same conditions.".into(),
        )
    }
}

#[allow(clippy::too_many_arguments)]
fn decision(
    state: &LearningState,
    observation: &AttemptObservation,
    config: &LearningPolicyConfig,
    intent: PracticeIntent,
    scope: PracticeScope,
    tempo: TempoRequest,
    metronome: MetronomeRequest,
    precision: PrecisionRequest,
    code: ExplanationCode,
    summary: String,
) -> LearningDecision {
    LearningDecision {
        intent,
        scope,
        tempo,
        metronome,
        precision,
        explanation: DecisionExplanation { code, summary },
        evidence: DecisionEvidence::gather(state, observation, config),
        guidance: DecisionGuidance::from_attempt(
            state,
            observation,
            config,
            intent,
            scope,
            tempo,
            metronome,
            precision,
        ),
        coach_retest: None,
    }
}

/// Coach's finite check at the player's chosen tempo. A recurring issue
/// earns a short focused block and one check back in the original selection.
/// Only scope changes; the player's tempo and support stay fixed.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct SteadyCoachPolicy {
    pub speed: CoachSpeedControls,
    /// C09 finite speed check accepted from a successful check, if any.
    pub speed_check: Option<CoachSpeedCheck>,
    /// True while the current lesson is an assisted eighth-click retry.
    pub assisted_retry: bool,
}

impl LearningPolicy for SteadyCoachPolicy {
    fn id(&self) -> &'static str {
        "steady-coach"
    }

    fn decide(
        &self,
        state: &LearningState,
        observation: &AttemptObservation,
        config: &LearningPolicyConfig,
        _: PrecisionAuthority,
    ) -> LearningDecision {
        const INITIAL_PASSES: usize = 2;
        const MAX_BLOCK_PASSES: usize = 5;
        const MAX_FOCUSED_PASSES: usize = 2;
        let previous = state.last_decision();
        if let Some(previous) = previous
            && (previous.intent == PracticeIntent::Complete
                || state
                    .attempts()
                    .iter()
                    .rev()
                    .nth(1)
                    .is_some_and(|pass| pass.attempt == observation.attempt))
        {
            return previous.clone();
        }
        let mut seen = std::collections::BTreeSet::new();
        let mut passes = state
            .attempts()
            .iter()
            .rev()
            .take_while(|pass| pass.matches_comparison(observation))
            .filter(|pass| {
                pass.outcome.is_settled()
                    && pass.canonical.expected > 0
                    && pass.canonical.matched() > 0
                    && seen.insert(pass.attempt)
            });
        let latest = passes.next();
        let prior = passes.next();
        let clean = |pass: &super::state::AttemptRecord| {
            pass.canonical.accuracy_pct() >= config.acceptance.min_accuracy_pct
                && pass.canonical.is_clean()
                && pass.canonical.missed == 0
                && !pass.sustained_drift
        };
        let all_on_time = |pass: &super::state::AttemptRecord| {
            clean(pass)
                && pass.canonical.expected > 0
                && pass.canonical.perfect + pass.canonical.good == pass.canonical.expected
        };
        let usable = observation.outcome.is_settled()
            && observation.canonical.matched() > 0
            && latest.is_some_and(|pass| pass.attempt == observation.attempt);
        let steady = usable && latest.is_some_and(clean) && prior.is_some_and(clean);
        let passes_done = usize::from(latest.is_some()) + usize::from(prior.is_some());
        let mut next = decision(
            state,
            observation,
            config,
            PracticeIntent::Repeat,
            PracticeScope::FullSelection,
            TempoRequest::Hold,
            MetronomeRequest::Hold,
            PrecisionRequest::Hold,
            ExplanationCode::PolicyHold,
            String::new(),
        );
        // C09: a speed check is a fresh finite check at one target tempo. It
        // keeps the same full selection, click and tolerance, never opens a
        // focused bar block, and holds only after two consecutive clean full
        // passes. Three attempts without that end with the prior demonstrated
        // tempo, unless the configured slowdown threshold ends it earlier.
        if let Some(check) = self.speed_check
            && (observation.conditions.bpm - check.target_bpm).abs() <= BPM_EPSILON
        {
            next.guidance.repeated_timing = None;
            next.guidance.success.min_accuracy_pct = 100.0;
            next.guidance.success.min_consistent_attempts = SPEED_CHECK_CLEAN_PASSES as u32;
            let target_l = format!("{}", check.target_bpm.round() as i64);
            let prior_l = format!("{}", check.prior_bpm.round() as i64);
            let mut attempts = std::collections::BTreeSet::new();
            for pass in state.attempts() {
                attempts.insert(pass.attempt);
            }
            let attempts = attempts.len();
            // Consecutive clean full passes, latest first. Every comparable
            // attempt counts in the streak, including an inconclusive or
            // zero-match pass: those break the streak instead of being skipped.
            let mut streak_seen = std::collections::BTreeSet::new();
            let clean_streak = state
                .attempts()
                .iter()
                .rev()
                .filter(|pass| pass.matches_comparison(observation))
                .filter(|pass| streak_seen.insert(pass.attempt))
                .take_while(|pass| {
                    pass.outcome.is_settled() && pass.canonical.matched() > 0 && all_on_time(pass)
                })
                .count();
            // C09 ends a speed check on a configured earlier slowdown even
            // with the click off; the check itself stays comparable and never
            // changes the player's click setup to make the offer possible.
            let early_slowdown = self
                .speed
                .earlier_slowdown(state, observation, config.difficulty_accuracy_pct, false)
                .filter(|_| attempts < SPEED_CHECK_MAX_ATTEMPTS);
            if usable && clean_streak >= SPEED_CHECK_CLEAN_PASSES {
                next.explanation.code = ExplanationCode::Complete;
                next.explanation.summary = format!(
                    "{target_l} held twice: two consecutive clean full passes with the same selection, click and tolerance. You can finish here."
                );
                next.intent = PracticeIntent::Complete;
                next.guidance.action = GuidanceAction::Finish;
                next.guidance.outcome = GuidanceOutcome::Finish;
                next.guidance.speed_offer = None;
                next.guidance.success.remaining_attempts = 0;
                next.guidance.success.next_checkpoint_attempt = None;
                next.guidance.next.scope = PracticeScope::FullSelection;
                return next;
            }
            let failed_or_inconclusive = !(usable && latest.is_some_and(all_on_time));
            if failed_or_inconclusive && let Some(offer) = early_slowdown {
                next.explanation.code = ExplanationCode::PolicyHold;
                next.explanation.summary = format!(
                    "Speed check at {target_l} BPM ended at attempt {attempts}. Try slower at {} BPM with the same selection, click and tolerance; that is a separate check.",
                    offer.bpm.round() as i64
                );
                next.intent = PracticeIntent::Complete;
                next.guidance.action = GuidanceAction::Finish;
                next.guidance.outcome = GuidanceOutcome::Finish;
                next.guidance.speed_offer = Some(offer);
                next.guidance.success.remaining_attempts = 0;
                next.guidance.success.next_checkpoint_attempt = None;
                next.guidance.next.scope = PracticeScope::FullSelection;
                return next;
            }
            if attempts >= SPEED_CHECK_MAX_ATTEMPTS {
                next.explanation.code = ExplanationCode::PolicyHold;
                next.explanation.summary = format!(
                    "Speed check ended at {target_l} BPM after {attempts} attempts. Last demonstrated tempo: {prior_l} BPM. Go back to {prior_l} BPM when you are ready."
                );
                next.intent = PracticeIntent::Complete;
                next.guidance.action = GuidanceAction::Finish;
                next.guidance.outcome = GuidanceOutcome::Finish;
                next.guidance.speed_offer = Some(CoachSpeedControls::revisit(check.prior_bpm));
                next.guidance.success.remaining_attempts = 0;
                next.guidance.success.next_checkpoint_attempt = None;
                next.guidance.next.scope = PracticeScope::FullSelection;
                return next;
            }
            next.intent = PracticeIntent::Repeat;
            next.scope = PracticeScope::FullSelection;
            next.guidance.action = GuidanceAction::RepeatSame;
            next.guidance.outcome = GuidanceOutcome::Retest;
            next.guidance.speed_offer = None;
            next.explanation.summary = if usable && clean_streak == 1 {
                format!(
                    "1 of 2 clean full passes at {target_l} BPM. One more clean full pass holds {target_l} BPM."
                )
            } else if !usable {
                format!(
                    "Attempt {attempts} of 3 at {target_l} BPM did not count. Keep the full selection; two clean full passes in a row hold it."
                )
            } else {
                format!(
                    "Attempt {attempts} of 3 at {target_l} BPM. Keep the full selection and the same click; two clean full passes in a row hold {target_l} BPM."
                )
            };
            next.guidance.next.scope = PracticeScope::FullSelection;
            next.guidance.success.remaining_attempts = (SPEED_CHECK_MAX_ATTEMPTS - attempts) as u32;
            next.guidance.success.next_checkpoint_attempt =
                Some(observation.attempt + (SPEED_CHECK_MAX_ATTEMPTS - attempts) as u64);
            next.guidance.success_note = Some(
                "A speed check counts only clean full passes with the same selection, click and tolerance."
                    .into(),
            );
            return next;
        }
        let mut finished = usable && steady;
        let mut retry_with_eighth_click = false;
        let remaining = if previous.is_some_and(|step| step.intent == PracticeIntent::Consolidate) {
            let baseline = previous.and_then(|step| step.coach_retest);
            let original = baseline.and_then(|baseline| {
                state
                    .attempts()
                    .iter()
                    .find(|pass| pass.attempt == baseline.attempt)
            });
            let verdict = baseline
                .zip(original)
                .map_or(CoachRetest::Inconclusive, |(baseline, original)| {
                    baseline.compare(original, observation)
                });
            next.guidance.coach_retest_result = baseline.map(|baseline| CoachRetestResult {
                target: baseline.target,
                baseline: original.map(|original| original.canonical),
                verdict,
                eighth_click_assisted: baseline.eighth_click_assisted,
                original_metronome: baseline.original_metronome,
                original_subdivision: baseline.original_subdivision,
            });
            let takeaway = match verdict {
                CoachRetest::Held => "Held. You can finish or play the full selection again.",
                CoachRetest::TargetUnresolved
                    if baseline.is_some_and(|baseline| baseline.assisted_target_on_time) =>
                {
                    "Still difficult. Retry the full selection with an eighth-note click and check whether the marked note stays on time."
                }
                CoachRetest::TargetUnresolved => {
                    "Still difficult. Retry the selection and place the marked note on its beat."
                }
                CoachRetest::OtherErrors => {
                    "Still difficult. Retry the full selection and keep every required note."
                }
                CoachRetest::Inconclusive => {
                    "Inconclusive. Retry the original selection with the same setup."
                }
            };
            next.guidance.repeated_timing = (verdict != CoachRetest::Held)
                .then(|| baseline.map(|baseline| baseline.target))
                .flatten();
            next.explanation.summary = if let Some(original) =
                original.filter(|_| verdict != CoachRetest::Inconclusive)
            {
                let before = original.canonical.perfect + original.canonical.good;
                let after = observation.canonical.perfect + observation.canonical.good;
                format!(
                    "Original-selection check complete: {after} of {} on time (was {before}). {takeaway}",
                    observation.canonical.expected
                )
            } else {
                format!("Original-selection check complete. {takeaway}")
            };
            if baseline.is_some_and(|baseline| baseline.assisted_target_on_time) {
                next.explanation.summary.push_str(match verdict {
                    CoachRetest::Held => " The marked note was also on time with the added click.",
                    CoachRetest::TargetUnresolved => {
                        " The marked note improved with the added click only (assisted)."
                    }
                    _ => " The marked note was on time with the added click (assisted).",
                });
                retry_with_eighth_click = verdict == CoachRetest::TargetUnresolved;
            }
            finished = true;
            0
        } else if let Some(previous) = previous
            && let PracticeScope::Section(range) = previous.scope
        {
            next.coach_retest = previous.coach_retest;
            if let Some(baseline) = &mut next.coach_retest
                && baseline.eighth_click_assisted
                && usable
                && observation.conditions.metronome == MetronomeSupport::Subdivision
                && observation.conditions.click_subdivision == 2
                && baseline.target_on_time(observation) == Some(true)
            {
                baseline.assisted_target_on_time = true;
            }
            if previous.guidance.success.remaining_attempts > 2 {
                next.scope = PracticeScope::Section(range);
                next.guidance.repeated_timing = previous.guidance.repeated_timing;
                next.guidance.targeted_click = previous.guidance.targeted_click;
                next.explanation.summary = if usable {
                    "Focused pass 2 of 2. Play the same bars once more.".into()
                } else {
                    "The first focused pass did not count. Play the final focused pass (2 of 2)."
                        .into()
                };
                finished = false;
                2
            } else {
                next.intent = PracticeIntent::Consolidate;
                next.guidance.repeated_timing = None;
                next.guidance.action = GuidanceAction::HoldConditions;
                next.guidance.outcome = GuidanceOutcome::Retest;
                if let Some(baseline) = previous.coach_retest
                    && baseline.eighth_click_assisted
                {
                    set_metronome_request(
                        &mut next,
                        baseline.original_metronome,
                        baseline.original_subdivision,
                    );
                }
                next.explanation.summary = if usable {
                    let mut summary =
                        "Focused block complete. Play the original selection once at the same tempo."
                            .to_string();
                    if previous
                        .coach_retest
                        .is_some_and(|baseline| baseline.eighth_click_assisted)
                    {
                        summary.push_str(
                            " Your original click is restored for this unassisted check.",
                        );
                    }
                    summary
                } else {
                    "The last focused pass did not count. Check the original selection once.".into()
                };
                finished = false;
                1
            }
        } else if let Some(target) = next.guidance.repeated_timing
            && usable
            && prior.is_some()
            && !steady
        {
            let preceding = target.bar.checked_sub(1).filter(|bar| {
                target.offset_micro_beats < 1_000_000 && observation.performed_bars.contains(bar)
            });
            let range = BarRange::new(preceding.unwrap_or(target.bar), target.bar);
            let focused_passes = MAX_FOCUSED_PASSES.min(MAX_BLOCK_PASSES - passes_done - 1);
            let bars = if range.start == range.end {
                format!("bar {}", range.end + 1)
            } else {
                format!("bars {} into {}", range.start + 1, range.end + 1)
            };
            next.scope = PracticeScope::Section(range);
            let eighth_click_assisted = !straight_eighth_click_active(observation.conditions)
                && prior.is_some_and(|prior| {
                    straight_eighth_offbeat(observation, &prior.note_timing, target, range)
                });
            next.coach_retest = Some(CoachRetestBaseline {
                attempt: observation.attempt,
                target,
                original_metronome: observation.conditions.metronome,
                original_subdivision: observation.conditions.click_subdivision,
                eighth_click_assisted,
                assisted_target_on_time: false,
            });
            if eighth_click_assisted {
                set_metronome_request(&mut next, MetronomeSupport::Subdivision, 2);
                next.guidance.targeted_click =
                    Some(super::guidance::TargetedClick::StraightEighthOffbeats);
            }
            next.guidance.action = GuidanceAction::HoldConditions;
            next.explanation.summary = format!(
                "Focused pass 1 of {focused_passes}. Play {bars}. This is offered; reset to leave."
            );
            finished = false;
            focused_passes + 1
        } else if !usable {
            next.explanation.summary = next
                .guidance
                .missing
                .filter(|missing| missing.blocks_progression())
                .map(|missing| missing.summary())
                .unwrap_or_else(|| {
                    "This pass did not count toward the Coach check. Retry at the same tempo."
                        .into()
                });
            INITIAL_PASSES.saturating_sub(passes_done)
        } else if steady {
            next.explanation.code = ExplanationCode::Complete;
            next.explanation.summary =
                "Two steady passes at your chosen tempo. You can finish here.".into();
            0
        } else if prior.is_some() {
            next.explanation.summary =
                "Two passes heard at your chosen tempo. Finish here or retry the same selection."
                    .into();
            finished = true;
            0
        } else {
            // Recovery C: the first boundary already names what was observed
            // (counts and the bar where timing slipped) instead of a generic
            // acknowledgement. Recurring-issue focus still needs comparable
            // evidence before it is claimed as repeated.
            let observed = next.guidance.observation_text();
            next.explanation.summary = if latest.is_some_and(clean) {
                format!("First pass clean: {observed} Play again to finish the check.")
            } else {
                format!(
                    "First pass heard; Coach is listening: {observed} Play again to finish the check."
                )
            };
            INITIAL_PASSES - passes_done
        };
        next.guidance.next.scope = next.scope;
        next.guidance.success.remaining_attempts = remaining as u32;
        next.guidance.success.next_checkpoint_attempt =
            (remaining > 0).then_some(observation.attempt + remaining as u64);
        next.guidance.success_note = (remaining > 0).then(|| {
            "Coach listens from the first pass. A second pass finishes the check.".to_string()
        });
        if finished {
            next.intent = PracticeIntent::Complete;
            next.guidance.action = if retry_with_eighth_click {
                GuidanceAction::RetryWithEighthClick
            } else {
                GuidanceAction::Finish
            };
            next.guidance.outcome = GuidanceOutcome::Finish;
            if let Some(correction) = self.speed.correction(observation.conditions.bpm) {
                next.explanation.summary.push(' ');
                next.explanation.summary.push_str(&correction);
            } else {
                let bpm = observation.conditions.bpm;
                let speed_clean =
                    steady && latest.is_some_and(all_on_time) && prior.is_some_and(all_on_time);
                next.guidance.speed_offer = if next.explanation.code == ExplanationCode::Complete {
                    (speed_clean && !self.assisted_retry)
                        .then(|| self.speed.faster(bpm))
                        .flatten()
                } else {
                    self.speed
                        .slower(state, observation, config.difficulty_accuracy_pct, true)
                };
                if let Some(offer) = next.guidance.speed_offer {
                    match offer.kind {
                        CoachSpeedOfferKind::BuildSpeed => {
                            next.explanation.summary.push_str(&format!(
                                " Build speed to {} BPM? Two consecutive clean full passes at {} BPM with the same selection, click and tolerance confirm it.",
                                offer.bpm.round() as i64,
                                offer.bpm.round() as i64
                            ));
                        }
                        CoachSpeedOfferKind::SlowDown if offer.before_failure_threshold => {
                            next.explanation.summary.push_str(&format!(
                                " This check is finished before the slowdown threshold. You can choose a new block at {} BPM.",
                                offer.bpm
                            ));
                        }
                        _ => {}
                    }
                }
            }
        }
        next
    }
}

/// Convenience for callers that only need the tolerance part of a decision.
pub fn requested_tolerance(request: PrecisionRequest) -> Option<f64> {
    match request {
        PrecisionRequest::Hold => None,
        PrecisionRequest::SetToleranceMs(tolerance) => Some(tolerance),
    }
}

/// Whether the active click grid already supplies the marked half-beat click.
/// Triplet grids (`Subdivision/3`) sound at thirds of a beat, not at the
/// straight eighth, so they do not count as already supporting it.
fn straight_eighth_click_active(conditions: PracticeConditions) -> bool {
    conditions.metronome == MetronomeSupport::Subdivision
        && conditions.click_subdivision > 1
        && conditions.click_subdivision.is_multiple_of(2)
}

fn set_metronome_request(
    decision: &mut LearningDecision,
    support: MetronomeSupport,
    subdivision: u8,
) {
    let subdivision = subdivision.max(1);
    let changed = decision.guidance.next.metronome != support
        || decision.guidance.next.click_subdivision != subdivision;
    decision.metronome = MetronomeRequest::Set(support);
    decision.guidance.next.metronome = support;
    decision.guidance.next.click_subdivision = subdivision;
    if changed
        && !decision
            .guidance
            .changed
            .contains(&super::guidance::ConditionChange::Metronome)
    {
        decision
            .guidance
            .changed
            .push(super::guidance::ConditionChange::Metronome);
    }
}

/// Map a strict precision error into a decision error.
impl From<PrecisionError> for DecisionError {
    fn from(error: PrecisionError) -> Self {
        match error {
            PrecisionError::NonFinite => Self::NonFiniteTolerance,
            PrecisionError::InvertedBounds => Self::ToleranceOutOfBounds { tolerance: 0.0 },
            PrecisionError::AboveContextCap { requested, cap } => Self::ToleranceAboveContextCap {
                tolerance: requested,
                cap,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::learning::guidance::{
        BarHitCount, ConditionChange, GuidanceAction, GuidanceOutcome, MissingPrerequisite,
    };
    use crate::learning::mechanisms::{PrecisionMechanism, PrecisionOwnership};
    use crate::learning::observation::{
        AttemptOutcome, BarObservation, CanonicalAttemptResult, ObservationReplay,
    };
    use crate::learning::state::LearningState;

    #[test]
    fn steady_coach_finishes_two_clean_short_passes_without_changing_conditions() {
        let mut session =
            crate::learning::LearningSession::new(SteadyCoachPolicy::default(), config()).unwrap();
        let first = session
            .observe(&observation(1, 80.0, MetronomeSupport::Click, 4, 4))
            .unwrap();
        assert_eq!(first.intent, PracticeIntent::Repeat);
        assert_eq!(first.guidance.success.remaining_attempts, 1);
        let second = session
            .observe(&observation(2, 80.0, MetronomeSupport::Click, 4, 4))
            .unwrap();
        assert_eq!(second.intent, PracticeIntent::Complete);
        assert_eq!(second.guidance.action, GuidanceAction::Finish);
        assert_eq!(second.explanation.code, ExplanationCode::Complete);
        assert_eq!(second.guidance.next.bpm, 80.0);
        assert_eq!(second.guidance.next.metronome, MetronomeSupport::Click);
        assert_eq!(second.tempo, TempoRequest::Hold);
        assert_eq!(second.precision, PrecisionRequest::Hold);
    }

    #[test]
    fn steady_coach_finishes_mixed_after_two_passes_and_ignores_interruptions() {
        let mut session =
            crate::learning::LearningSession::new(SteadyCoachPolicy::default(), config()).unwrap();
        let mut interrupted = observation(2, 80.0, MetronomeSupport::Off, 16, 16);
        interrupted.outcome = AttemptOutcome::Aborted;
        let mut difficult = observation(3, 80.0, MetronomeSupport::Off, 14, 16);
        difficult.canonical.late = 2;
        let first = observation(1, 80.0, MetronomeSupport::Off, 16, 16);
        assert_eq!(
            session.observe(&first).unwrap().intent,
            PracticeIntent::Repeat
        );
        let interruption = session.observe(&interrupted).unwrap();
        assert_eq!(interruption.intent, PracticeIntent::Repeat);
        assert_eq!(interruption.guidance.success.remaining_attempts, 1);
        // Recovery A: two mixed passes finish with useful feedback. No forced
        // third "final check" gates the player before they can act.
        let second = session.observe(&difficult).unwrap();
        assert_eq!(second.intent, PracticeIntent::Complete);
        assert_eq!(second.guidance.success.remaining_attempts, 0);
        assert_ne!(second.explanation.code, ExplanationCode::Complete);
        assert!(!second.explanation.summary.contains("final check"));
        let third = observation(4, 80.0, MetronomeSupport::Off, 16, 16);
        assert_eq!(
            session.observe(&third).unwrap().intent,
            PracticeIntent::Complete,
            "a completed check is not relaunched automatically"
        );
        assert!(session.state().mastery().is_empty());
    }

    #[test]
    fn steady_coach_first_pass_speaks_immediately_without_gate_wording() {
        let mut session =
            crate::learning::LearningSession::new(SteadyCoachPolicy::default(), config()).unwrap();
        let first = session
            .observe(&observation(1, 80.0, MetronomeSupport::Click, 14, 16))
            .unwrap();
        assert!(!first.explanation.summary.contains("Pass 1 of 2"));
        assert!(!first.explanation.summary.contains("two-pass"));
        assert!(first.explanation.summary.contains("listening"));
        // Recovery C: the very first boundary names the observed result, not a
        // generic hold, while still not claiming a repeated issue from one pass.
        assert!(
            first.explanation.summary.contains("14 of 16 on time."),
            "first boundary carries the observed counts: {}",
            first.explanation.summary
        );
        assert!(first.guidance.repeated_timing.is_none());
        assert!(
            first
                .guidance
                .success_text()
                .contains("listens from the first pass"),
            "confidence language replaces a comparable-pass gate: {}",
            first.guidance.success_text()
        );
        assert_eq!(first.guidance.observation_text(), "14 of 16 on time.");
        assert_eq!(first.guidance.action, GuidanceAction::RepeatSame);
        // Recovery A copy: the first pass cannot finish without a Finish
        // control, so it must not promise finishing here.
        assert!(
            !first.explanation.summary.contains("finish here"),
            "first pass must not promise an unavailable finish: {}",
            first.explanation.summary
        );
        assert!(
            first
                .guidance
                .success_text()
                .contains("A second pass finishes the check."),
            "first pass states what the next pass does: {}",
            first.guidance.success_text()
        );
        assert!(!first.guidance.success_text().contains("whenever you want"));
    }

    #[test]
    fn steady_coach_requires_comparable_conditions_and_counts_drift_as_mixed() {
        let mut session =
            crate::learning::LearningSession::new(SteadyCoachPolicy::default(), config()).unwrap();
        session
            .observe(&observation(1, 80.0, MetronomeSupport::Click, 4, 4))
            .unwrap();
        let mut drift = observation(2, 90.0, MetronomeSupport::Click, 4, 4);
        drift.sustained_drift = true;
        let mixed = session.observe(&drift).unwrap();
        assert_eq!(mixed.intent, PracticeIntent::Repeat);
        assert_eq!(mixed.guidance.success.remaining_attempts, 1);
        assert!(
            mixed.explanation.summary.contains("listening"),
            "a new tempo restarts confidence but never silences first feedback: {}",
            mixed.explanation.summary
        );
        assert_eq!(
            mixed.guidance.observation_text(),
            "4 of 4 on time. Conditions changed: tempo is now 90 BPM."
        );
        let next = session
            .observe(&observation(3, 90.0, MetronomeSupport::Click, 4, 4))
            .unwrap();
        assert_eq!(next.intent, PracticeIntent::Complete);
        assert_eq!(next.guidance.success.remaining_attempts, 0);
    }

    #[test]
    fn steady_coach_offers_build_speed_with_target_and_criterion_only_after_a_clean_check() {
        let policy = SteadyCoachPolicy {
            speed: CoachSpeedControls {
                increase_bpm: 5.0,
                max_bpm: 250.0,
                ..Default::default()
            },
            speed_check: None,
            ..Default::default()
        };
        let mut session = crate::learning::LearningSession::new(policy, config()).unwrap();
        session
            .observe(&observation(1, 70.0, MetronomeSupport::Click, 16, 16))
            .unwrap();
        let held = session
            .observe(&observation(2, 70.0, MetronomeSupport::Click, 16, 16))
            .unwrap();
        assert_eq!(held.intent, PracticeIntent::Complete);
        let offer = held.guidance.speed_offer.expect("a build-speed offer");
        assert_eq!(offer.kind, CoachSpeedOfferKind::BuildSpeed);
        assert_eq!(offer.bpm, 75.0);
        assert_eq!(offer.prior_bpm, 70.0);
        assert!(held.explanation.summary.contains("Build speed to 75 BPM"));
        assert!(
            held.explanation
                .summary
                .contains("Two consecutive clean full passes at 75 BPM")
        );

        // Mixed evidence never earns a Build speed step.
        let mut mixed = crate::learning::LearningSession::new(policy, config()).unwrap();
        mixed
            .observe(&observation(1, 70.0, MetronomeSupport::Click, 14, 16))
            .unwrap();
        let mixed_done = mixed
            .observe(&observation(2, 70.0, MetronomeSupport::Click, 14, 16))
            .unwrap();
        assert!(
            mixed_done
                .guidance
                .speed_offer
                .is_none_or(|offer| offer.kind != CoachSpeedOfferKind::BuildSpeed),
            "mixed or lost-note passes cannot earn the speed step"
        );

        // At the ceiling there is no identical launch.
        let ceiling = SteadyCoachPolicy {
            speed: CoachSpeedControls {
                increase_bpm: 5.0,
                max_bpm: 70.0,
                ..Default::default()
            },
            speed_check: None,
            ..Default::default()
        };
        let mut top = crate::learning::LearningSession::new(ceiling, config()).unwrap();
        top.observe(&observation(1, 70.0, MetronomeSupport::Click, 16, 16))
            .unwrap();
        let top_done = top
            .observe(&observation(2, 70.0, MetronomeSupport::Click, 16, 16))
            .unwrap();
        assert_eq!(top_done.intent, PracticeIntent::Complete);
        assert!(top_done.guidance.speed_offer.is_none());
        assert!(!top_done.explanation.summary.contains("Build speed"));
    }

    #[test]
    fn build_speed_requires_unassisted_on_time_canonical_evidence_and_clamps_the_offer() {
        let policy = SteadyCoachPolicy {
            speed: CoachSpeedControls {
                min_bpm: 60.0,
                max_bpm: 80.0,
                ..CoachSpeedControls::default()
            },
            ..SteadyCoachPolicy::default()
        };
        for (bpm, click, assisted_retry, late, offered) in [
            (75.0, MetronomeSupport::Off, false, false, Some(80.0)),
            (80.0, MetronomeSupport::Click, false, false, None),
            (75.0, MetronomeSupport::Subdivision, true, false, None),
            (75.0, MetronomeSupport::Click, false, true, None),
        ] {
            let mut session = crate::learning::LearningSession::new(
                SteadyCoachPolicy {
                    assisted_retry,
                    ..policy
                },
                config(),
            )
            .unwrap();
            let mut pass = observation(1, bpm, click, 100 - usize::from(late), 100);
            pass.canonical.missed = 0;
            pass.canonical.late = usize::from(late);
            pass.conditions.practice_tolerance_ms = 95.0;
            session.observe(&pass).unwrap();
            pass.attempt = 2;
            let end = session.observe(&pass).unwrap();
            assert_eq!(end.intent, PracticeIntent::Complete);
            assert_eq!(end.guidance.speed_offer.map(|offer| offer.bpm), offered);
            assert_eq!(end.guidance.next.metronome, click);
        }
    }

    #[test]
    fn steady_coach_speed_check_holds_after_two_clean_passes_and_never_offers_again() {
        let policy = SteadyCoachPolicy {
            speed: CoachSpeedControls {
                increase_bpm: 5.0,
                ..Default::default()
            },
            speed_check: Some(CoachSpeedCheck {
                target_bpm: 75.0,
                prior_bpm: 70.0,
            }),
            ..Default::default()
        };
        let mut session = crate::learning::LearningSession::new(policy, config()).unwrap();
        let first = session
            .observe(&observation(1, 75.0, MetronomeSupport::Click, 16, 16))
            .unwrap();
        assert_eq!(first.intent, PracticeIntent::Repeat);
        assert!(
            first
                .explanation
                .summary
                .contains("1 of 2 clean full passes at 75 BPM")
        );
        let second = session
            .observe(&observation(2, 75.0, MetronomeSupport::Click, 16, 16))
            .unwrap();
        assert_eq!(second.intent, PracticeIntent::Complete);
        assert_eq!(second.guidance.action, GuidanceAction::Finish);
        assert!(second.explanation.summary.starts_with("75 held twice"));
        assert!(second.guidance.speed_offer.is_none());
        assert_eq!(second.tempo, TempoRequest::Hold);
        assert_eq!(second.metronome, MetronomeRequest::Hold);
        assert_eq!(second.precision, PrecisionRequest::Hold);

        // A failed attempt in a fresh speed check does not inherit the prior
        // check's clean streak: it needs two fresh clean passes.
        let mut failed = crate::learning::LearningSession::new(policy, config()).unwrap();
        let miss = failed
            .observe(&observation(1, 75.0, MetronomeSupport::Click, 14, 16))
            .unwrap();
        assert_eq!(miss.intent, PracticeIntent::Repeat);
        assert_eq!(miss.scope, PracticeScope::FullSelection);
        assert!(!miss.explanation.summary.contains("held twice"));
    }

    #[test]
    fn steady_coach_speed_check_breaks_the_clean_streak_on_an_uncounted_attempt() {
        let policy = SteadyCoachPolicy {
            speed: CoachSpeedControls {
                failures_before_slowing: 3,
                slowdown_bpm: 10.0,
                ..Default::default()
            },
            speed_check: Some(CoachSpeedCheck {
                target_bpm: 75.0,
                prior_bpm: 70.0,
            }),
            ..Default::default()
        };
        let mut session = crate::learning::LearningSession::new(policy, config()).unwrap();
        let clean = session
            .observe(&observation(1, 75.0, MetronomeSupport::Click, 16, 16))
            .unwrap();
        assert_eq!(clean.intent, PracticeIntent::Repeat);
        // A zero-match pass between two clean passes must not be skipped. It
        // breaks the streak, so the third attempt cannot claim "held twice".
        let zero = session
            .observe(&observation(2, 75.0, MetronomeSupport::Click, 0, 16))
            .unwrap();
        assert_eq!(zero.intent, PracticeIntent::Repeat);
        let third = session
            .observe(&observation(3, 75.0, MetronomeSupport::Click, 16, 16))
            .unwrap();
        assert_eq!(third.intent, PracticeIntent::Complete);
        assert!(!third.explanation.summary.contains("held twice"));
        assert!(
            third
                .explanation
                .summary
                .contains("Last demonstrated tempo: 70 BPM")
        );
        assert_eq!(
            third.guidance.speed_offer.map(|offer| offer.kind),
            Some(CoachSpeedOfferKind::Revisit)
        );

        // An incomplete/aborted attempt also breaks a clean streak.
        let mut aborted_session = crate::learning::LearningSession::new(policy, config()).unwrap();
        aborted_session
            .observe(&observation(1, 75.0, MetronomeSupport::Click, 16, 16))
            .unwrap();
        let mut aborted = observation(2, 75.0, MetronomeSupport::Click, 16, 16);
        aborted.outcome = AttemptOutcome::Aborted;
        aborted_session.observe(&aborted).unwrap();
        let third = aborted_session
            .observe(&observation(3, 75.0, MetronomeSupport::Click, 16, 16))
            .unwrap();
        assert_eq!(third.intent, PracticeIntent::Complete);
        assert!(!third.explanation.summary.contains("held twice"));
    }

    #[test]
    fn steady_coach_speed_check_ends_after_three_attempts_with_a_revisit_option() {
        let policy = SteadyCoachPolicy {
            speed: CoachSpeedControls {
                failures_before_slowing: 3,
                slowdown_bpm: 10.0,
                ..Default::default()
            },
            speed_check: Some(CoachSpeedCheck {
                target_bpm: 75.0,
                prior_bpm: 70.0,
            }),
            ..Default::default()
        };
        let mut session = crate::learning::LearningSession::new(policy, config()).unwrap();
        for attempt in 1..=2 {
            let step = session
                .observe(&observation(attempt, 75.0, MetronomeSupport::Click, 14, 16))
                .unwrap();
            assert_eq!(step.intent, PracticeIntent::Repeat);
            assert_eq!(step.scope, PracticeScope::FullSelection);
            assert!(step.guidance.speed_offer.is_none());
        }
        let ended = session
            .observe(&observation(3, 75.0, MetronomeSupport::Click, 14, 16))
            .unwrap();
        assert_eq!(ended.intent, PracticeIntent::Complete);
        assert!(
            ended
                .explanation
                .summary
                .contains("Last demonstrated tempo: 70 BPM")
        );
        let revisit = ended.guidance.speed_offer.expect("a revisit offer");
        assert_eq!(revisit.kind, CoachSpeedOfferKind::Revisit);
        assert_eq!(revisit.bpm, 70.0);
        assert!(revisit.prior_bpm == 70.0);
    }

    #[test]
    fn steady_coach_speed_check_ends_early_for_a_configured_slowdown() {
        for support in [MetronomeSupport::Click, MetronomeSupport::Off] {
            let policy = SteadyCoachPolicy {
                speed: CoachSpeedControls {
                    failures_before_slowing: 1,
                    slowdown_bpm: 10.0,
                    ..Default::default()
                },
                speed_check: Some(CoachSpeedCheck {
                    target_bpm: 75.0,
                    prior_bpm: 70.0,
                }),
                ..Default::default()
            };
            let mut session = crate::learning::LearningSession::new(policy, config()).unwrap();
            let ended = session
                .observe(&observation(1, 75.0, support, 14, 16))
                .unwrap();
            assert_eq!(ended.intent, PracticeIntent::Complete);
            assert!(ended.explanation.summary.contains("Try slower at 65 BPM"));
            let slower = ended.guidance.speed_offer.expect("a separate slower offer");
            assert_eq!(slower.kind, CoachSpeedOfferKind::SlowDown);
            assert_eq!(slower.bpm, 65.0);
            assert_eq!(ended.guidance.next.metronome, support);
        }
    }

    #[test]
    fn steady_coach_focuses_a_recurring_late_note_before_one_original_check() {
        use crate::learning::{NoteTimingOutcome, NoteTimingRecord};
        let mut session =
            crate::learning::LearningSession::new(SteadyCoachPolicy::default(), config()).unwrap();
        let mut first = observation(1, 80.0, MetronomeSupport::Click, 14, 16);
        first.canonical.late = 2;
        first.note_timing = vec![NoteTimingRecord {
            bar: 2,
            offset_micro_beats: 2_000_000,
            instrument: crate::Instrument::Snare,
            outcome: NoteTimingOutcome::Late,
            count: 1,
            authored_order: 10,
        }];
        let mut second = first.clone();
        second.attempt = 2;
        assert_eq!(
            session.observe(&first).unwrap().intent,
            PracticeIntent::Repeat
        );
        let decision = session.observe(&second).unwrap();
        assert_eq!(decision.intent, PracticeIntent::Repeat);
        assert_eq!(decision.scope, PracticeScope::Section(BarRange::new(2, 2)));
        assert_eq!(decision.guidance.success.remaining_attempts, 3);
        let target = decision.guidance.repeated_timing.unwrap();
        assert_eq!(
            (target.bar, target.authored_order, target.observed_count),
            (2, 10, 2)
        );
        let mut focus = observation(3, 80.0, MetronomeSupport::Click, 4, 4);
        focus.performed_bars = vec![2];
        let focused_repeat = session.observe(&focus).unwrap();
        assert_eq!(focused_repeat.scope, decision.scope);
        assert_eq!(focused_repeat.guidance.success.remaining_attempts, 2);
        assert_eq!(session.observe(&focus).unwrap(), focused_repeat);
        focus.attempt = 4;
        focus.outcome = AttemptOutcome::Aborted;
        let restore = session.observe(&focus).unwrap();
        assert_eq!(restore.intent, PracticeIntent::Consolidate);
        assert_eq!(restore.scope, PracticeScope::FullSelection);
        assert_eq!(restore.guidance.success.remaining_attempts, 1);
        assert!(restore.guidance.repeated_timing.is_none());

        let check = observation(5, 80.0, MetronomeSupport::Click, 16, 16);
        let finish = session.observe(&check).unwrap();
        assert_eq!(finish.intent, PracticeIntent::Complete);
        assert_eq!(finish.guidance.success.remaining_attempts, 0);
        assert_eq!(finish.guidance.counts.on_time, 16);
        assert!(session.state().mastery().is_empty());
    }

    #[test]
    fn steady_coach_uses_a_preceding_bar_only_when_it_was_selected() {
        use crate::learning::{NoteTimingOutcome, NoteTimingRecord};
        for (selected, expected_scope) in [
            (vec![1, 3, 4], BarRange::new(3, 4)),
            (vec![1, 4], BarRange::new(4, 4)),
            (vec![4], BarRange::new(4, 4)),
        ] {
            let mut session =
                crate::learning::LearningSession::new(SteadyCoachPolicy::default(), config())
                    .unwrap();
            let mut pass = observation(1, 80.0, MetronomeSupport::Click, 3, 4);
            pass.performed_bars = selected.clone();
            pass.canonical.late = 1;
            pass.note_timing = vec![NoteTimingRecord {
                bar: 4,
                offset_micro_beats: 0,
                instrument: crate::Instrument::Snare,
                outcome: NoteTimingOutcome::Late,
                count: 1,
                authored_order: 16,
            }];
            session.observe(&pass).unwrap();
            pass.attempt = 2;
            let focus = session.observe(&pass).unwrap();
            assert_eq!(focus.scope, PracticeScope::Section(expected_scope));

            session.reset();
            let fresh = session.observe(&pass).unwrap();
            assert_eq!(fresh.scope, PracticeScope::FullSelection);
            assert_eq!(fresh.guidance.success.remaining_attempts, 1);
        }
    }

    #[test]
    fn steady_coach_finishes_a_mixed_second_pass_without_a_third_check() {
        use crate::learning::{NoteTimingOutcome, NoteTimingRecord};
        let mut session =
            crate::learning::LearningSession::new(SteadyCoachPolicy::default(), config()).unwrap();
        let mut difficult = observation(1, 80.0, MetronomeSupport::Click, 14, 16);
        difficult.canonical.late = 2;
        difficult.note_timing = vec![NoteTimingRecord {
            bar: 2,
            offset_micro_beats: 2_000_000,
            instrument: crate::Instrument::Snare,
            outcome: NoteTimingOutcome::Late,
            count: 1,
            authored_order: 10,
        }];
        session.observe(&difficult).unwrap();
        let clean = observation(2, 80.0, MetronomeSupport::Click, 16, 16);
        let mixed = session.observe(&clean).unwrap();
        assert_eq!(mixed.intent, PracticeIntent::Complete);
        assert_eq!(mixed.scope, PracticeScope::FullSelection);
        assert_eq!(mixed.guidance.success.remaining_attempts, 0);
        // The mixed second pass finishes instead of forcing a third full pass
        // or an automatic focus loop.
        assert_eq!(
            session
                .observe(&observation(3, 80.0, MetronomeSupport::Click, 16, 16))
                .unwrap()
                .intent,
            PracticeIntent::Complete
        );
    }

    #[test]
    fn steady_coach_adds_eighth_click_only_when_needed_and_restores_exact_support() {
        use crate::learning::{NoteTimingOutcome, NoteTimingRecord, PatternNote};
        use crate::{Articulation, Hand, Instrument};

        for (initial_support, initial_subdivision, should_add) in [
            (MetronomeSupport::Off, 1, true),
            (MetronomeSupport::Click, 1, true),
            (MetronomeSupport::Subdivision, 2, false),
            (MetronomeSupport::Subdivision, 3, true),
            (MetronomeSupport::Subdivision, 4, false),
        ] {
            let mut session =
                crate::learning::LearningSession::new(SteadyCoachPolicy::default(), config())
                    .unwrap();
            let make_pass = |attempt, support, subdivision| {
                let mut pass = observation(attempt, 80.0, support, 14, 16);
                pass.performed_bars = vec![0, 2];
                pass.conditions.click_subdivision = subdivision;
                pass.canonical.late = 2;
                pass.note_timing = vec![
                    NoteTimingRecord {
                        bar: 2,
                        offset_micro_beats: 0,
                        instrument: Instrument::Snare,
                        outcome: NoteTimingOutcome::OnTime,
                        count: 1,
                        authored_order: 0,
                    },
                    NoteTimingRecord {
                        bar: 2,
                        offset_micro_beats: 500_000,
                        instrument: Instrument::Snare,
                        outcome: NoteTimingOutcome::Late,
                        count: 1,
                        authored_order: 1,
                    },
                    NoteTimingRecord {
                        bar: 2,
                        offset_micro_beats: 1_000_000,
                        instrument: Instrument::Snare,
                        outcome: NoteTimingOutcome::OnTime,
                        count: 1,
                        authored_order: 2,
                    },
                ];
                pass.patterns = vec![crate::learning::BarPattern {
                    bar: 2,
                    signature: crate::learning::PatternSignature::Musical(
                        crate::learning::MusicalPattern {
                            meter_numerator: 4,
                            meter_denominator: 4,
                            bar_micro_beats: 4_000_000,
                            notes: (0..8)
                                .map(|slot| PatternNote {
                                    offset_micro_beats: slot * 500_000,
                                    instrument: Instrument::Snare,
                                    articulation: Articulation::Unspecified,
                                    accent: false,
                                    velocity: 96,
                                    hand: Hand::Unknown,
                                })
                                .collect(),
                        },
                    ),
                }];
                pass
            };

            let first = make_pass(1, initial_support, initial_subdivision);
            let second = make_pass(2, initial_support, initial_subdivision);
            session.observe(&first).unwrap();
            let focused = session.observe(&second).unwrap();
            assert_eq!(focused.scope, PracticeScope::Section(BarRange::new(2, 2)));
            assert_eq!(
                focused.guidance.targeted_click,
                should_add.then_some(super::super::guidance::TargetedClick::StraightEighthOffbeats)
            );
            assert_eq!(
                focused.guidance.next.click_subdivision,
                if should_add { 2 } else { initial_subdivision }
            );
            if should_add {
                assert_eq!(
                    focused.metronome,
                    MetronomeRequest::Set(MetronomeSupport::Subdivision)
                );
                assert!(
                    focused
                        .guidance
                        .next_text()
                        .contains("Count 1 and 2 and. I’ll play the offbeats this time.")
                );
            } else {
                assert_eq!(focused.metronome, MetronomeRequest::Hold);
            }

            let focused_support = if should_add {
                MetronomeSupport::Subdivision
            } else {
                initial_support
            };
            let focused_subdivision = if should_add { 2 } else { initial_subdivision };
            let mut focus = make_pass(3, focused_support, focused_subdivision);
            focus.performed_bars = vec![2];
            session.observe(&focus).unwrap();
            focus.attempt = 4;
            let retest = session.observe(&focus).unwrap();
            assert_eq!(retest.intent, PracticeIntent::Consolidate);
            assert_eq!(retest.guidance.next.metronome, initial_support);
            assert_eq!(retest.guidance.next.click_subdivision, initial_subdivision);
            assert_eq!(
                retest.metronome,
                if should_add {
                    MetronomeRequest::Set(initial_support)
                } else {
                    MetronomeRequest::Hold
                }
            );
        }
    }

    #[test]
    fn steady_coach_retest_needs_the_original_target_without_new_errors() {
        use crate::learning::{NoteTimingOutcome, NoteTimingRecord};
        let target = NoteTimingRecord {
            bar: 2,
            offset_micro_beats: 2_000_000,
            instrument: crate::Instrument::Snare,
            outcome: NoteTimingOutcome::Late,
            count: 1,
            authored_order: 10,
        };
        let mut session =
            crate::learning::LearningSession::new(SteadyCoachPolicy::default(), config()).unwrap();
        let mut baseline = observation(1, 80.0, MetronomeSupport::Click, 14, 16);
        baseline.canonical.late = 2;
        baseline.note_timing = vec![target];
        session.observe(&baseline).unwrap();
        baseline.attempt = 2;
        session.observe(&baseline).unwrap();
        let mut focus = observation(3, 80.0, MetronomeSupport::Click, 4, 4);
        focus.performed_bars = vec![2];
        session.observe(&focus).unwrap();
        focus.attempt = 4;
        let restore = session.observe(&focus).unwrap();
        assert_eq!(restore.intent, PracticeIntent::Consolidate);
        assert!(restore.guidance.repeated_timing.is_none());

        let mut held = observation(5, 80.0, MetronomeSupport::Click, 16, 16);
        held.note_timing = vec![NoteTimingRecord {
            outcome: NoteTimingOutcome::OnTime,
            ..target
        }];
        let mut repeated = held.clone();
        repeated.canonical.perfect = 14;
        repeated.canonical.late = 2;
        repeated.note_timing = vec![target];
        let mut missed = held.clone();
        missed.canonical.perfect = 15;
        missed.canonical.missed = 1;
        missed.note_timing.push(NoteTimingRecord {
            bar: 3,
            authored_order: 14,
            outcome: NoteTimingOutcome::Missed,
            ..target
        });
        let mut extra = held.clone();
        extra.canonical.extra = 1;
        let mut incomparable = held.clone();
        incomparable.conditions.click_subdivision += 1;

        for (check, takeaway, marked, verdict) in [
            (
                held,
                "16 of 16 on time (was 14). Held.",
                false,
                CoachRetest::Held,
            ),
            (
                repeated,
                "14 of 16 on time (was 14). Still difficult.",
                true,
                CoachRetest::TargetUnresolved,
            ),
            (
                missed,
                "15 of 16 on time (was 14). Still difficult.",
                true,
                CoachRetest::OtherErrors,
            ),
            (
                extra,
                "16 of 16 on time (was 14). Still difficult.",
                true,
                CoachRetest::OtherErrors,
            ),
            (
                incomparable,
                "Inconclusive.",
                true,
                CoachRetest::Inconclusive,
            ),
        ] {
            let mut branch = session.clone();
            let finish = branch.observe(&check).unwrap();
            assert_eq!(finish.intent, PracticeIntent::Complete);
            assert_eq!(finish.guidance.repeated_timing.is_some(), marked);
            assert!(finish.explanation.summary.contains(takeaway));
            let result = finish.guidance.coach_retest_result.unwrap();
            assert_eq!(result.verdict, verdict);
            assert_eq!(result.baseline, Some(baseline.canonical));
            assert_eq!(result.target.authored_order, target.authored_order);
            assert!(branch.state().mastery().is_empty());
        }
    }

    fn config() -> LearningPolicyConfig {
        LearningPolicyConfig::default().validated().unwrap()
    }

    fn conditions(bpm: f64, metronome: MetronomeSupport, tolerance: f64) -> PracticeConditions {
        PracticeConditions::new(bpm, metronome, tolerance, 100.0)
    }

    fn observation(
        attempt: u64,
        bpm: f64,
        metronome: MetronomeSupport,
        perfect: usize,
        expected: usize,
    ) -> AttemptObservation {
        let mut observation = AttemptObservation::new(
            attempt,
            "exercise",
            vec![0, 1, 2, 3],
            conditions(bpm, metronome, 60.0),
        );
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

    fn test_guidance(conditions: PracticeConditions) -> DecisionGuidance {
        let observation = observation(1, conditions.bpm, conditions.metronome, 4, 4);
        DecisionGuidance::from_attempt(
            &LearningState::new(8),
            &observation,
            &LearningPolicyConfig::default(),
            PracticeIntent::Repeat,
            PracticeScope::FullSelection,
            TempoRequest::Hold,
            MetronomeRequest::Hold,
            PrecisionRequest::Hold,
        )
    }

    fn successful_replay() -> ObservationReplay {
        (1..=6)
            .map(|attempt| observation(attempt, 60.0, MetronomeSupport::Off, 4, 4))
            .collect()
    }

    fn replay_into_state(
        replay: &ObservationReplay,
        config: &LearningPolicyConfig,
    ) -> LearningState {
        let mut state = LearningState::new(config.evidence_capacity);
        for observation in replay.iter() {
            state.record(observation, config.familiarisation_attempts);
        }
        state
    }

    #[test]
    fn two_strategies_share_mechanisms_and_diverge_only_in_policy() {
        let config = config();
        let replay = successful_replay();
        let state = replay_into_state(&replay, &config);
        let last = replay.iter().last().unwrap();
        let adaptive =
            AdaptiveLearningPolicy.decide(&state, last, &config, PrecisionAuthority::PolicyOwned);
        let fixed =
            FixedRepeatPolicy.decide(&state, last, &config, PrecisionAuthority::LegacyAutonomous);

        // Identical observations produce identical evidence and explanations
        // of the evidence; only the chosen action differs.
        assert_eq!(adaptive.evidence, fixed.evidence);
        assert_eq!(adaptive.evidence.assessed_attempts, 3);
        assert_eq!(adaptive.intent, PracticeIntent::Advance);
        assert_eq!(adaptive.tempo, TempoRequest::Set(65.0));
        assert_eq!(fixed.intent, PracticeIntent::Repeat);
        assert_eq!(fixed.tempo, TempoRequest::Hold);
        assert_eq!(adaptive.precision, PrecisionRequest::Hold);
        assert_eq!(adaptive.explanation.code, ExplanationCode::TempoAdvanced);
    }

    #[test]
    fn familiarisation_is_silent_for_progression_but_not_for_feedback() {
        let config = config();
        let observation = observation(1, 60.0, MetronomeSupport::Off, 1, 4);
        let mut state = LearningState::new(config.evidence_capacity);
        let recorded = state.record(&observation, config.familiarisation_attempts);
        assert!(recorded.familiarisation);
        assert!(state.evidence().is_empty());
        assert_eq!(state.attempts()[0].canonical.accuracy_pct(), 25.0);
        let decision = AdaptiveLearningPolicy.decide(
            &state,
            &observation,
            &config,
            PrecisionAuthority::PolicyOwned,
        );
        assert_eq!(decision.intent, PracticeIntent::Familiarise);
        assert_eq!(decision.evidence.familiarisation_remaining, 2);
        assert_eq!(decision.changed_dimensions(observation.conditions), vec![]);
    }

    #[test]
    fn difficulty_isolates_a_section_then_adds_one_support_dimension() {
        let config = config();
        let mut replay = ObservationReplay::default();
        for attempt in 1..=6 {
            let mut observation = observation(attempt, 60.0, MetronomeSupport::Off, 2, 4);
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
                    perfect: 2,
                    good: 0,
                    early: 0,
                    late: 0,
                    missed: 0,
                    extra: 0,
                    wrong_instrument: 0,
                    matched_errors_ms: vec![10.0, 12.0],
                },
            ];
            replay.push(observation);
        }
        let state = replay_into_state(&replay, &config);
        let last = replay.iter().last().unwrap();
        let decision =
            AdaptiveLearningPolicy.decide(&state, last, &config, PrecisionAuthority::PolicyOwned);
        assert_eq!(decision.intent, PracticeIntent::AddSupport);
        assert_eq!(decision.scope, PracticeScope::Section(BarRange::new(2, 2)));
        assert_eq!(
            decision.metronome,
            MetronomeRequest::Set(MetronomeSupport::Click)
        );
        assert_eq!(decision.tempo, TempoRequest::Hold);
        assert_eq!(decision.precision, PrecisionRequest::Hold);
        assert_eq!(
            decision.changed_dimensions(last.conditions),
            vec![DifficultyDimension::Metronome]
        );
        assert!(!identify_practice_areas(&state, 2, 4).is_empty());
    }

    #[test]
    fn tempo_change_holds_precision_explicitly() {
        let config = config();
        let mut state = LearningState::new(config.evidence_capacity);
        for attempt in 1..=4 {
            state.record(
                &observation(attempt, 60.0, MetronomeSupport::Off, 4, 4),
                config.familiarisation_attempts,
            );
        }
        let changed = observation(5, 65.0, MetronomeSupport::Off, 4, 4);
        state.record(&changed, config.familiarisation_attempts);
        let decision = AdaptiveLearningPolicy.decide(
            &state,
            &changed,
            &config,
            PrecisionAuthority::PolicyOwned,
        );
        assert_eq!(decision.intent, PracticeIntent::Repeat);
        assert_eq!(decision.precision, PrecisionRequest::Hold);
        assert_eq!(
            decision.explanation.code,
            ExplanationCode::ConditionBoundaryHold
        );
    }

    #[test]
    fn a_tempo_change_hold_does_not_inherit_the_previous_run() {
        let config = config();
        let mut state = LearningState::new(config.evidence_capacity);
        for attempt in 1..=4 {
            state.record(
                &observation(attempt, 60.0, MetronomeSupport::Off, 4, 4),
                config.familiarisation_attempts,
            );
        }
        // One strong attempt at the new tempo is not yet a comparable run.
        let changed = observation(5, 65.0, MetronomeSupport::Off, 4, 4);
        state.record(&changed, config.familiarisation_attempts);
        let decision = AdaptiveLearningPolicy.decide(
            &state,
            &changed,
            &config,
            PrecisionAuthority::PolicyOwned,
        );
        assert_eq!(decision.intent, PracticeIntent::Repeat);
        assert_eq!(decision.evidence.success_streak, 0);
        assert_eq!(decision.evidence.assessed_attempts, 1);
        assert_eq!(
            decision.explanation.code,
            ExplanationCode::ConditionBoundaryHold
        );
    }

    #[test]
    fn invalid_configuration_is_rejected() {
        let config = LearningPolicyConfig {
            tempo: TempoPolicyConfig {
                min_bpm: 200.0,
                ..TempoPolicyConfig::default()
            },
            ..LearningPolicyConfig::default()
        };
        assert_eq!(config.validated(), Err(ConfigError::InvertedTempoRange));
        let config = LearningPolicyConfig {
            precision: PrecisionPolicyConfig {
                step_ms: 0.0,
                ..PrecisionPolicyConfig::default()
            },
            ..LearningPolicyConfig::default()
        };
        assert_eq!(
            config.validated(),
            Err(ConfigError::NonPositiveToleranceStep)
        );
        let config = LearningPolicyConfig {
            evidence_capacity: 0,
            ..LearningPolicyConfig::default()
        };
        assert_eq!(config.validated(), Err(ConfigError::EmptyEvidenceWindow));
    }

    #[test]
    fn conflicting_decision_requests_are_rejected() {
        let config = config();
        let current = conditions(60.0, MetronomeSupport::Off, 60.0);
        let decision = LearningDecision {
            intent: PracticeIntent::Advance,
            scope: PracticeScope::FullSelection,
            tempo: TempoRequest::Set(65.0),
            metronome: MetronomeRequest::Hold,
            precision: PrecisionRequest::SetToleranceMs(50.0),
            explanation: DecisionExplanation {
                code: ExplanationCode::TempoAdvanced,
                summary: "conflicting".into(),
            },
            evidence: DecisionEvidence {
                assessed_attempts: 3,
                mean_accuracy_pct: Some(100.0),
                success_streak: 3,
                difficulty_streak: 0,
                familiarisation_remaining: 0,
                mastery_under_conditions: false,
            },
            guidance: test_guidance(current),
            coach_retest: None,
        };
        assert_eq!(
            decision.validate(&config, current, PrecisionAuthority::PolicyOwned),
            Err(DecisionError::PrecisionMustHoldAcrossTempoChange)
        );
        let mut metronome = decision.clone();
        metronome.precision = PrecisionRequest::Hold;
        metronome.metronome = MetronomeRequest::Set(MetronomeSupport::Click);
        assert!(matches!(
            metronome.validate(&config, current, PrecisionAuthority::PolicyOwned),
            Err(DecisionError::MultipleDifficultyChanges { .. })
        ));
    }

    #[test]
    fn precision_requests_require_policy_ownership() {
        let config = config();
        let current = conditions(60.0, MetronomeSupport::Off, 60.0);
        let decision = LearningDecision {
            intent: PracticeIntent::Consolidate,
            scope: PracticeScope::FullSelection,
            tempo: TempoRequest::Hold,
            metronome: MetronomeRequest::Hold,
            precision: PrecisionRequest::SetToleranceMs(52.0),
            explanation: DecisionExplanation {
                code: ExplanationCode::PrecisionAdjusted,
                summary: "tighten".into(),
            },
            evidence: DecisionEvidence {
                assessed_attempts: 3,
                mean_accuracy_pct: Some(100.0),
                success_streak: 3,
                difficulty_streak: 0,
                familiarisation_remaining: 0,
                mastery_under_conditions: false,
            },
            guidance: test_guidance(current),
            coach_retest: None,
        };
        assert_eq!(
            decision.validate(&config, current, PrecisionAuthority::LegacyAutonomous),
            Err(DecisionError::PrecisionNotAuthorised)
        );
        assert_eq!(
            decision.validate(&config, current, PrecisionAuthority::PolicyOwned),
            Ok(())
        );
        let mechanism = PrecisionMechanism::default();
        let ownership = PrecisionOwnership::policy_owned();
        let command = ownership.command(
            &mechanism,
            Some(52.0),
            60.0,
            false,
            100.0,
            AttemptQuality::new(8, 8, true),
        );
        assert_eq!(command.tolerance_ms, 52.0);
        assert_eq!(
            command.movement,
            crate::learning::mechanisms::PrecisionMovementKind::Tightened
        );
    }

    fn decide_with(
        state: &LearningState,
        observation: &AttemptObservation,
        config: &LearningPolicyConfig,
    ) -> LearningDecision {
        AdaptiveLearningPolicy.decide(state, observation, config, PrecisionAuthority::PolicyOwned)
    }

    #[test]
    fn guidance_reports_real_counts_and_the_late_bar_instead_of_generic_evidence() {
        let config = LearningPolicyConfig {
            familiarisation_attempts: 0,
            ..config()
        };
        let conditions = conditions(60.0, MetronomeSupport::Click, 60.0);
        let mut observation = AttemptObservation::new(1, "exercise", vec![0, 1, 2], conditions);
        observation.canonical = CanonicalAttemptResult {
            expected: 16,
            perfect: 14,
            late: 2,
            ..CanonicalAttemptResult::default()
        };
        observation.bars = vec![BarObservation {
            bar: 2,
            expected: 4,
            perfect: 2,
            late: 2,
            matched_errors_ms: vec![24.0, 26.0],
            ..BarObservation {
                bar: 2,
                expected: 0,
                perfect: 0,
                good: 0,
                early: 0,
                late: 0,
                missed: 0,
                extra: 0,
                wrong_instrument: 0,
                matched_errors_ms: Vec::new(),
            }
        }];
        let mut state = LearningState::new(config.evidence_capacity);
        state.record(&observation, config.familiarisation_attempts);
        let decision = decide_with(&state, &observation, &config);
        let guidance = &decision.guidance;

        assert_eq!(guidance.counts.on_time, 14);
        assert_eq!(guidance.counts.late, 2);
        assert_eq!(guidance.late_bars, vec![BarHitCount { bar: 2, hits: 2 }]);
        assert!(guidance.early_bars.is_empty());
        assert_eq!(
            guidance.observation_text(),
            "14 of 16 on time. Two late in bar 3."
        );
        assert_eq!(
            guidance.next_text(),
            "Try the same run and place them with the click."
        );
        assert_eq!(guidance.outcome, GuidanceOutcome::Continue);
        assert_eq!(guidance.next.metronome, MetronomeSupport::Click);
        assert_eq!(
            guidance.conditions_text(),
            "Next attempt: the full selection at 60 BPM with the click."
        );
        assert!(
            guidance.success_text().contains("or better is the target"),
            "the success measure stays explicit: {}",
            guidance.success_text()
        );
        assert!(
            !guidance.next_text().contains("guarantee"),
            "no pass promises a promotion"
        );
    }

    #[test]
    fn guidance_keeps_reporting_facts_beyond_the_evidence_window() {
        let config = LearningPolicyConfig {
            familiarisation_attempts: 0,
            ..config()
        };
        let conditions = conditions(60.0, MetronomeSupport::Click, 60.0);
        let mut state = LearningState::new(config.evidence_capacity);
        let mut last = None;
        for attempt in 1..=12 {
            let mut observation =
                AttemptObservation::new(attempt, "exercise", vec![0, 1, 2, 3], conditions);
            observation.canonical = CanonicalAttemptResult {
                expected: 16,
                perfect: 14,
                late: 2,
                ..CanonicalAttemptResult::default()
            };
            observation.bars = vec![BarObservation {
                bar: 2,
                expected: 4,
                perfect: 2,
                late: 2,
                matched_errors_ms: vec![24.0, 26.0],
                ..BarObservation {
                    bar: 2,
                    expected: 0,
                    perfect: 0,
                    good: 0,
                    early: 0,
                    late: 0,
                    missed: 0,
                    extra: 0,
                    wrong_instrument: 0,
                    matched_errors_ms: Vec::new(),
                }
            }];
            state.record(&observation, config.familiarisation_attempts);
            last = Some(decide_with(&state, &observation, &config));
        }
        let decision = last.unwrap();
        assert_eq!(
            decision.guidance.observation_text(),
            "14 of 16 on time. Two late in bar 3."
        );
        assert_eq!(decision.guidance.success.remaining_attempts, 0);
        assert_eq!(decision.guidance.success.next_checkpoint_attempt, None);
        assert!(decision.guidance.success_text().contains("Enough"));
    }

    #[test]
    fn guidance_distinguishes_missing_input_from_a_timing_problem() {
        let config = LearningPolicyConfig {
            familiarisation_attempts: 0,
            ..config()
        };
        let conditions = conditions(60.0, MetronomeSupport::Click, 60.0);

        let guidance_for = |canonical: CanonicalAttemptResult| {
            let mut observation = AttemptObservation::new(1, "exercise", vec![0, 1], conditions);
            observation.canonical = canonical;
            decide_with(&LearningState::new(8), &observation, &config).guidance
        };

        let no_notes = guidance_for(CanonicalAttemptResult::default());
        assert_eq!(no_notes.missing, Some(MissingPrerequisite::NoRequiredNotes));
        assert_eq!(no_notes.action, GuidanceAction::ChoosePlayableSelection);
        assert_eq!(no_notes.outcome, GuidanceOutcome::Recover);

        let no_hits = guidance_for(CanonicalAttemptResult {
            expected: 4,
            missed: 4,
            ..CanonicalAttemptResult::default()
        });
        assert_eq!(no_hits.missing, Some(MissingPrerequisite::NoHits));
        assert_eq!(no_hits.action, GuidanceAction::RetryAfterInputCheck);
        assert_eq!(no_hits.next_text(), "Check the kit, then retry.");

        let unmatched = guidance_for(CanonicalAttemptResult {
            expected: 4,
            extra: 2,
            ..CanonicalAttemptResult::default()
        });
        assert_eq!(
            unmatched.missing,
            Some(MissingPrerequisite::NoAttributableMatches)
        );
        assert_eq!(unmatched.action, GuidanceAction::CheckInstrumentMapping);

        let too_few = guidance_for(CanonicalAttemptResult {
            expected: 4,
            perfect: 1,
            ..CanonicalAttemptResult::default()
        });
        assert_eq!(
            too_few.missing,
            Some(MissingPrerequisite::TooFewMatchedNotes { matched: 1 })
        );
        assert_eq!(too_few.action, GuidanceAction::CheckNoteCount);

        // A fully matched one-note exercise is a real short result, not
        // missing input, so it keeps its count and ordinary action.
        let one_note = guidance_for(CanonicalAttemptResult {
            expected: 1,
            perfect: 1,
            ..CanonicalAttemptResult::default()
        });
        assert_eq!(one_note.missing, None);
        assert_eq!(one_note.observation_text(), "1 of 1 on time.");
        assert_eq!(one_note.action, GuidanceAction::RepeatSame);
    }

    #[test]
    fn a_short_clean_pass_gets_a_count_without_a_trend() {
        let config = LearningPolicyConfig {
            familiarisation_attempts: 0,
            ..config()
        };
        let observation = observation(1, 60.0, MetronomeSupport::Off, 4, 4);
        let decision = decide_with(&LearningState::new(8), &observation, &config);
        assert_eq!(decision.guidance.observation_text(), "4 of 4 on time.");
        assert!(decision.guidance.missing.is_none());
        assert!(
            decision.guidance.success_text().contains("comparable pass"),
            "a trend is not claimed from one pass: {}",
            decision.guidance.success_text()
        );
        assert_eq!(decision.guidance.action, GuidanceAction::RepeatSame);
        assert_eq!(decision.guidance.next.bpm, 60.0);
    }

    #[test]
    fn an_aborted_pass_reports_no_fabricated_result() {
        let config = LearningPolicyConfig {
            familiarisation_attempts: 0,
            ..config()
        };
        let mut observation = observation(1, 60.0, MetronomeSupport::Off, 4, 4);
        observation.outcome = AttemptOutcome::Aborted;
        let decision = decide_with(&LearningState::new(8), &observation, &config);
        let guidance = &decision.guidance;
        assert!(!guidance.settled);
        assert_eq!(guidance.outcome, GuidanceOutcome::Retest);
        assert_eq!(
            guidance.observation_text(),
            "This pass was not completed. The last result is unchanged."
        );
        assert_eq!(
            guidance.success_text(),
            "No progress is recorded for an incomplete pass."
        );
    }

    #[test]
    fn an_aborted_pass_holds_every_condition_after_sustained_difficulty() {
        let config = LearningPolicyConfig {
            familiarisation_attempts: 0,
            ..config()
        };
        let mut state = LearningState::new(config.evidence_capacity);
        // Seed sustained difficulty: without the settled guard the aborted
        // attempt below would add click support (or lower tempo).
        for attempt in 1..=3 {
            state.record(
                &observation(attempt, 60.0, MetronomeSupport::Off, 2, 4),
                config.familiarisation_attempts,
            );
        }
        let mut aborted = observation(4, 60.0, MetronomeSupport::Off, 0, 4);
        aborted.outcome = AttemptOutcome::Aborted;
        state.record(&aborted, config.familiarisation_attempts);

        let decision = decide_with(&state, &aborted, &config);
        assert_eq!(decision.intent, PracticeIntent::Hold);
        assert_eq!(decision.tempo, TempoRequest::Hold);
        assert_eq!(decision.metronome, MetronomeRequest::Hold);
        assert_eq!(decision.precision, PrecisionRequest::Hold);
        assert!(decision.changed_dimensions(aborted.conditions).is_empty());
        let guidance = &decision.guidance;
        assert_eq!(guidance.outcome, GuidanceOutcome::Retest);
        assert_eq!(guidance.next.bpm, 60.0);
        assert_eq!(guidance.next.metronome, MetronomeSupport::Off);
        assert!(
            guidance.changed.is_empty(),
            "an incomplete pass never announces a difficulty change: {:?}",
            guidance.changed
        );
        assert_eq!(
            guidance.conditions_text(),
            "Next attempt: the full selection at 60 BPM without the click."
        );
    }

    #[test]
    fn early_hits_are_reported_with_their_bar() {
        let config = LearningPolicyConfig {
            familiarisation_attempts: 0,
            ..config()
        };
        let conditions = conditions(60.0, MetronomeSupport::Click, 60.0);
        let mut observation = AttemptObservation::new(1, "exercise", vec![0, 1, 2], conditions);
        observation.canonical = CanonicalAttemptResult {
            expected: 16,
            perfect: 14,
            early: 2,
            ..CanonicalAttemptResult::default()
        };
        observation.bars = vec![BarObservation {
            bar: 2,
            expected: 4,
            perfect: 2,
            early: 2,
            matched_errors_ms: vec![-24.0, -26.0],
            ..BarObservation {
                bar: 2,
                expected: 0,
                perfect: 0,
                good: 0,
                early: 0,
                late: 0,
                missed: 0,
                extra: 0,
                wrong_instrument: 0,
                matched_errors_ms: Vec::new(),
            }
        }];
        let mut state = LearningState::new(config.evidence_capacity);
        state.record(&observation, config.familiarisation_attempts);
        let decision = decide_with(&state, &observation, &config);
        let guidance = &decision.guidance;

        assert_eq!(guidance.counts.early, 2);
        assert_eq!(guidance.early_bars, vec![BarHitCount { bar: 2, hits: 2 }]);
        assert!(guidance.late_bars.is_empty());
        assert_eq!(
            guidance.observation_text(),
            "14 of 16 on time. Two early in bar 3."
        );
    }

    #[test]
    fn guidance_next_conditions_match_the_decided_scope_tempo_and_support() {
        let config = LearningPolicyConfig {
            familiarisation_attempts: 0,
            ..config()
        };
        let conditions = conditions(60.0, MetronomeSupport::Off, 60.0);
        let mut observation = AttemptObservation::new(1, "exercise", vec![0, 1], conditions);
        observation.canonical = CanonicalAttemptResult {
            expected: 4,
            perfect: 2,
            ..CanonicalAttemptResult::default()
        };
        observation.bars = vec![BarObservation {
            bar: 1,
            expected: 2,
            perfect: 0,
            missed: 2,
            ..BarObservation {
                bar: 1,
                expected: 0,
                perfect: 0,
                good: 0,
                early: 0,
                late: 0,
                missed: 0,
                extra: 0,
                wrong_instrument: 0,
                matched_errors_ms: Vec::new(),
            }
        }];
        let mut state = LearningState::new(config.evidence_capacity);
        for attempt in 1..=4 {
            let mut repeated = observation.clone();
            repeated.attempt = attempt;
            state.record(&repeated, config.familiarisation_attempts);
        }
        let decision = decide_with(&state, &observation, &config);
        let guidance = &decision.guidance;
        assert_eq!(guidance.next.scope, decision.scope);
        assert_eq!(guidance.next.metronome, MetronomeSupport::Click);
        assert_eq!(guidance.next.tolerance_ms, conditions.practice_tolerance_ms);
        assert_eq!(guidance.next.bpm, conditions.bpm);
        assert_eq!(guidance.action, GuidanceAction::AddClick);
        assert_eq!(
            guidance.return_scope,
            PracticeScope::FullSelection,
            "a focused section always states where it returns"
        );
    }

    #[test]
    fn missing_input_holds_every_dimension_and_records_no_evidence() {
        let config = LearningPolicyConfig {
            familiarisation_attempts: 0,
            ..config()
        };
        let mut state = LearningState::new(config.evidence_capacity);
        // Seed real difficulty evidence: without the recovery guard the next
        // attempt would add metronome support or lower tempo.
        for attempt in 1..=3 {
            state.record(
                &observation(attempt, 60.0, MetronomeSupport::Off, 2, 4),
                config.familiarisation_attempts,
            );
        }
        let evidence_before = state.evidence().samples().len();
        let no_hits = observation(4, 60.0, MetronomeSupport::Off, 0, 4);
        state.record(&no_hits, config.familiarisation_attempts);
        assert_eq!(
            state.evidence().samples().len(),
            evidence_before,
            "an attempt with no attributable match is never evidence"
        );

        let decision = decide_with(&state, &no_hits, &config);
        assert_eq!(decision.intent, PracticeIntent::Repeat);
        assert_eq!(decision.tempo, TempoRequest::Hold);
        assert_eq!(decision.metronome, MetronomeRequest::Hold);
        assert_eq!(decision.precision, PrecisionRequest::Hold);
        assert_eq!(decision.changed_dimensions(no_hits.conditions), vec![]);
        assert_eq!(decision.explanation.code, ExplanationCode::InputMissing);
        assert_eq!(decision.guidance.missing, Some(MissingPrerequisite::NoHits));
        assert_eq!(decision.guidance.outcome, GuidanceOutcome::Recover);
        assert_eq!(
            decision.guidance.action,
            GuidanceAction::RetryAfterInputCheck
        );
        assert!(decision.guidance.success_text().contains("No progress"));
    }

    #[test]
    fn repeated_missing_input_keeps_every_condition_held() {
        let config = LearningPolicyConfig {
            familiarisation_attempts: 0,
            ..config()
        };
        let mut state = LearningState::new(config.evidence_capacity);

        // The transition into missing input gets one recovery pass.
        let first = observation(1, 60.0, MetronomeSupport::Click, 0, 4);
        state.record(&first, config.familiarisation_attempts);
        let first_decision = decide_with(&state, &first, &config);
        assert_eq!(
            first_decision.explanation.code,
            ExplanationCode::InputMissing
        );
        assert_eq!(first_decision.tempo, TempoRequest::Hold);

        // A player who repeats the attempt with no input has not recovered.
        // The first three recovery classes hold every dimension, so they can
        // never add support, lower tempo or claim success.
        for attempt in 2..=6 {
            let repeat = observation(attempt, 60.0, MetronomeSupport::Click, 0, 4);
            state.record(&repeat, config.familiarisation_attempts);
            let decision = decide_with(&state, &repeat, &config);
            assert_eq!(decision.explanation.code, ExplanationCode::PolicyHold);
            assert_eq!(decision.intent, PracticeIntent::Hold);
            assert_eq!(decision.tempo, TempoRequest::Hold);
            assert_eq!(decision.metronome, MetronomeRequest::Hold);
            assert_eq!(decision.precision, PrecisionRequest::Hold);
            assert!(decision.changed_dimensions(repeat.conditions).is_empty());
            assert_eq!(decision.guidance.outcome, GuidanceOutcome::Recover);
            assert_eq!(
                decision.guidance.action,
                GuidanceAction::RetryAfterInputCheck
            );
            assert!(decision.guidance.success_text().contains("No progress"));
        }
    }

    #[test]
    fn repeated_missing_input_is_not_difficulty_evidence_for_a_later_pass() {
        let config = LearningPolicyConfig {
            familiarisation_attempts: 0,
            ..config()
        };
        let mut state = LearningState::new(config.evidence_capacity);
        let difficult = observation(1, 60.0, MetronomeSupport::Off, 2, 4);
        state.record(&difficult, config.familiarisation_attempts);
        // Two silent passes: the second is a repeat of the first absence and
        // must still not be recorded as a 0% difficulty sample.
        state.record(
            &observation(2, 60.0, MetronomeSupport::Off, 0, 4),
            config.familiarisation_attempts,
        );
        state.record(
            &observation(3, 60.0, MetronomeSupport::Off, 0, 4),
            config.familiarisation_attempts,
        );
        // One more genuinely difficult pass must leave the difficulty streak
        // at two, not three, so no support is added from missing input.
        let later = observation(4, 60.0, MetronomeSupport::Off, 2, 4);
        state.record(&later, config.familiarisation_attempts);
        let decision = decide_with(&state, &later, &config);
        assert_eq!(
            decision.explanation.code,
            ExplanationCode::EvidenceInsufficient
        );
        assert_eq!(decision.metronome, MetronomeRequest::Hold);
        assert_eq!(decision.intent, PracticeIntent::Repeat);
        assert_eq!(decision.guidance.action, GuidanceAction::RepeatSame);
    }

    #[test]
    fn repeated_unmatched_hits_hold_every_condition() {
        let config = LearningPolicyConfig {
            familiarisation_attempts: 0,
            ..config()
        };
        let mut state = LearningState::new(config.evidence_capacity);
        let mut first = observation(1, 60.0, MetronomeSupport::Off, 0, 4);
        first.canonical.extra = 2;
        state.record(&first, config.familiarisation_attempts);
        let first_decision = decide_with(&state, &first, &config);
        assert_eq!(first_decision.guidance.outcome, GuidanceOutcome::Recover);
        assert_eq!(
            first_decision.guidance.action,
            GuidanceAction::CheckInstrumentMapping
        );

        for attempt in 2..=4 {
            let mut repeat = observation(attempt, 60.0, MetronomeSupport::Off, 0, 4);
            repeat.canonical.extra = 2;
            state.record(&repeat, config.familiarisation_attempts);
            let decision = decide_with(&state, &repeat, &config);
            assert_eq!(decision.tempo, TempoRequest::Hold);
            assert_eq!(decision.metronome, MetronomeRequest::Hold);
            assert_eq!(decision.precision, PrecisionRequest::Hold);
            assert_eq!(decision.guidance.outcome, GuidanceOutcome::Recover);
            assert_eq!(
                decision.guidance.action,
                GuidanceAction::CheckInstrumentMapping
            );
        }
    }

    #[test]
    fn no_required_notes_offers_a_playable_selection_and_holds_conditions() {
        let config = LearningPolicyConfig {
            familiarisation_attempts: 0,
            ..config()
        };
        let mut state = LearningState::new(config.evidence_capacity);
        for attempt in 1..=3 {
            let empty = observation(attempt, 60.0, MetronomeSupport::Click, 0, 0);
            state.record(&empty, config.familiarisation_attempts);
            let decision = decide_with(&state, &empty, &config);
            assert_eq!(decision.tempo, TempoRequest::Hold);
            assert_eq!(decision.metronome, MetronomeRequest::Hold);
            assert_eq!(decision.precision, PrecisionRequest::Hold);
            assert_eq!(decision.guidance.outcome, GuidanceOutcome::Recover);
            assert_eq!(
                decision.guidance.action,
                GuidanceAction::ChoosePlayableSelection
            );
            assert!(decision.guidance.success_text().contains("No progress"));
        }
    }

    #[test]
    fn the_third_familiarisation_boundary_reports_evidence_instead_of_progress() {
        let config = config();
        assert_eq!(config.familiarisation_attempts, 3);
        let mut state = LearningState::new(config.evidence_capacity);
        for attempt in 1..=3 {
            let observation = observation(attempt, 60.0, MetronomeSupport::Off, 4, 4);
            state.record(&observation, config.familiarisation_attempts);
            let decision = decide_with(&state, &observation, &config);
            if attempt < 3 {
                assert_eq!(decision.intent, PracticeIntent::Familiarise);
                assert_eq!(
                    decision.evidence.familiarisation_remaining,
                    3 - attempt as u32
                );
            } else {
                // The counter reaches three before the decision: the third
                // pass is still excluded from progression evidence.
                assert_eq!(decision.intent, PracticeIntent::Repeat);
                assert_eq!(
                    decision.explanation.code,
                    ExplanationCode::EvidenceInsufficient
                );
                assert_eq!(decision.evidence.assessed_attempts, 0);
                assert!(
                    decision
                        .changed_dimensions(observation.conditions)
                        .is_empty()
                );
                assert_eq!(decision.guidance.observation_text(), "4 of 4 on time.");
            }
        }
    }

    #[test]
    fn missing_input_at_the_third_familiarisation_boundary_still_recovers() {
        let config = config();
        let mut state = LearningState::new(config.evidence_capacity);
        for attempt in 1..=2 {
            state.record(
                &observation(attempt, 60.0, MetronomeSupport::Off, 4, 4),
                config.familiarisation_attempts,
            );
        }
        let no_hits = observation(3, 60.0, MetronomeSupport::Off, 0, 4);
        state.record(&no_hits, config.familiarisation_attempts);
        let decision = decide_with(&state, &no_hits, &config);
        assert_eq!(decision.explanation.code, ExplanationCode::InputMissing);
        assert_eq!(decision.intent, PracticeIntent::Repeat);
        assert_eq!(decision.tempo, TempoRequest::Hold);
        assert_eq!(decision.metronome, MetronomeRequest::Hold);
        assert_eq!(decision.guidance.outcome, GuidanceOutcome::Recover);
        assert_eq!(decision.guidance.missing, Some(MissingPrerequisite::NoHits));
    }

    #[test]
    fn guidance_names_a_changed_click_and_practice_window() {
        let config = LearningPolicyConfig {
            familiarisation_attempts: 0,
            ..config()
        };
        let mut state = LearningState::new(config.evidence_capacity);
        let first = observation(1, 60.0, MetronomeSupport::Click, 4, 4);
        state.record(&first, config.familiarisation_attempts);
        let mut changed = observation(2, 60.0, MetronomeSupport::Off, 4, 4);
        changed.conditions = conditions(60.0, MetronomeSupport::Off, 70.0);
        state.record(&changed, config.familiarisation_attempts);

        let decision = decide_with(&state, &changed, &config);
        assert_eq!(
            decision.explanation.code,
            ExplanationCode::ConditionBoundaryHold
        );
        let guidance = &decision.guidance;
        assert!(guidance.changed.contains(&ConditionChange::Metronome));
        assert!(guidance.changed.contains(&ConditionChange::Tolerance));
        assert!(guidance.observation_text().contains("the click changed"));
        assert!(
            guidance
                .observation_text()
                .contains("the practice window changed")
        );
        assert!(
            !guidance.conditions_text().contains("Practice window:"),
            "a held window is not a successor change: {}",
            guidance.conditions_text()
        );
    }

    #[test]
    fn guidance_renders_the_successor_tolerance_only_when_it_differs() {
        let observation = observation(1, 60.0, MetronomeSupport::Off, 4, 4);
        let guidance = DecisionGuidance::from_attempt(
            &LearningState::new(8),
            &observation,
            &LearningPolicyConfig::default(),
            PracticeIntent::Consolidate,
            PracticeScope::FullSelection,
            TempoRequest::Hold,
            MetronomeRequest::Hold,
            PrecisionRequest::SetToleranceMs(52.0),
        );
        assert_eq!(guidance.current_tolerance_ms, 60.0);
        assert_eq!(guidance.next.tolerance_ms, 52.0);
        assert!(
            guidance
                .conditions_text()
                .contains("Practice window: 52 ms."),
            "the actual successor window is visible: {}",
            guidance.conditions_text()
        );
    }

    #[test]
    fn finished_and_recovering_guidance_queue_no_difficulty_successor() {
        let usable = observation(1, 60.0, MetronomeSupport::Click, 4, 4);
        let finished = DecisionGuidance::from_attempt(
            &LearningState::new(8),
            &usable,
            &LearningPolicyConfig::default(),
            PracticeIntent::Complete,
            PracticeScope::FullSelection,
            TempoRequest::Hold,
            MetronomeRequest::Hold,
            PrecisionRequest::Hold,
        );
        assert_eq!(finished.outcome, GuidanceOutcome::Finish);
        assert_eq!(finished.conditions_text(), "");
        assert_eq!(finished.success_text(), "Lesson complete.");

        let no_hits = observation(1, 60.0, MetronomeSupport::Click, 0, 4);
        let recovering = DecisionGuidance::from_attempt(
            &LearningState::new(8),
            &no_hits,
            &LearningPolicyConfig::default(),
            PracticeIntent::Hold,
            PracticeScope::FullSelection,
            TempoRequest::Hold,
            MetronomeRequest::Hold,
            PrecisionRequest::Hold,
        );
        assert_eq!(recovering.outcome, GuidanceOutcome::Recover);
        assert_eq!(recovering.action, GuidanceAction::RetryAfterInputCheck);
        let text = recovering.conditions_text();
        assert!(text.contains("Recovery: check the kit input"), "{text}");
        assert!(text.contains("60 BPM"), "{text}");
        assert!(text.contains("with the click"), "{text}");
        assert!(!text.contains("Next attempt"), "{text}");
    }

    #[test]
    fn guidance_renders_the_next_checkpoint_while_collecting_evidence() {
        let config = LearningPolicyConfig {
            familiarisation_attempts: 0,
            ..config()
        };
        let decision = decide_with(
            &LearningState::new(config.evidence_capacity),
            &observation(1, 60.0, MetronomeSupport::Off, 4, 4),
            &config,
        );
        assert_eq!(decision.guidance.success.remaining_attempts, 3);
        assert_eq!(decision.guidance.success.next_checkpoint_attempt, Some(4));
        assert!(
            decision
                .guidance
                .success_text()
                .contains("Next checkpoint: attempt 4."),
            "the next checkpoint is part of the measure: {}",
            decision.guidance.success_text()
        );
    }

    #[test]
    fn a_rejected_decision_still_has_typed_hold_guidance() {
        let config = config();
        let session =
            crate::learning::LearningSession::new(AdaptiveLearningPolicy, config).unwrap();
        let no_hits = observation(1, 60.0, MetronomeSupport::Click, 0, 4);
        let guidance = session.fallback_guidance(&no_hits);
        assert_eq!(guidance.missing, Some(MissingPrerequisite::NoHits));
        assert_eq!(guidance.outcome, GuidanceOutcome::Recover);
        assert_eq!(guidance.next.bpm, 60.0);
        assert_eq!(guidance.next.metronome, MetronomeSupport::Click);
        assert!(guidance.conditions_text().contains("60 BPM with the click"));
        assert!(guidance.success_text().contains("No progress"));
    }

    #[test]
    fn decisions_are_explainable_with_structured_evidence() {
        let config = config();
        let replay = successful_replay();
        let state = replay_into_state(&replay, &config);
        let last = replay.iter().last().unwrap();
        let decision =
            AdaptiveLearningPolicy.decide(&state, last, &config, PrecisionAuthority::PolicyOwned);
        assert!(!decision.explanation.summary.is_empty());
        assert_eq!(decision.evidence.assessed_attempts, 3);
        assert_eq!(decision.evidence.mean_accuracy_pct, Some(100.0));
        assert_eq!(decision.evidence.success_streak, 3);
        assert_eq!(decision.evidence.difficulty_streak, 0);
    }
}
