//! Structured exercise authoring profiles (issue #567, part of #566).
//!
//! The catalogue manifest describes *what* an exercise contains. This module
//! describes *why* it exists and how its musical material is organised: the
//! family and progression relationship, the learning objective and role, the
//! declared reading system, the bar-relative attacks and silences, the limb
//! mapping and the notation intent. The human-readable contract lives in
//! `docs/exercise-authoring.md`.
//!
//! Profiles are versioned records keyed by the manifest's stable exercise ID.
//! They are *not* a second runtime catalogue: the manifest remains the single
//! source of exercises, and a profile only annotates an ID that already exists
//! there. Every one of the 70 exercises frozen at commit `1f38620` is a legacy
//! exemption and stays valid without a profile. Any new catalogue ID requires
//! one. Exemption is by exact stable ID only - never by index, count or a
//! user-set "legacy" flag.
//!
//! This module owns the schema and its structural validation. Executable
//! musical checks (pattern independence, onset-set transfer ratios and the
//! objective-specific groove/sticking/dynamics checks) belong to #568.

use crate::difficulty::DEFAULT_REFERENCE_BPM;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use thiserror::Error;

/// Version of the authoring profile record.
pub const AUTHORING_SCHEMA_VERSION: u16 = 1;

/// Commit at which the legacy catalogue was frozen for profile exemption.
pub const LEGACY_CATALOGUE_COMMIT: &str = "1f38620";

/// The 70 catalogue IDs frozen at [`LEGACY_CATALOGUE_COMMIT`]. This is the only
/// profile exemption. It is an exact ID list, deliberately not a count.
pub const LEGACY_PROFILE_EXEMPT_IDS: [&str; 70] = [
    "f01_singles_quarters",
    "f02_singles_eighths",
    "f03_singles_triplets",
    "f04_singles_sixteenths",
    "f05_doubles_eighths",
    "f06_doubles_sixteenths",
    "f07_singles_kick_quarters",
    "f08_singles_kick_eighths",
    "f09_singles_kick_triplets",
    "f10_singles_kick_sixteenths",
    "f11_accent_displacement_eighths",
    "f12_accent_displacement_sixteenths",
    "f13_accent_ghost_control",
    "f14_basic_groove_quarters",
    "f15_basic_groove_eighths",
    "f16_basic_groove_moving_kick",
    "f17_groove_and_fill",
    "pas01_single_stroke_roll",
    "pas02_single_stroke_four",
    "pas03_single_stroke_seven",
    "pas04_multiple_bounce_roll",
    "pas05_triple_stroke_roll",
    "pas06_double_stroke_open_roll",
    "pas07_five_stroke_roll",
    "pas08_six_stroke_roll",
    "pas09_seven_stroke_roll",
    "pas10_nine_stroke_roll",
    "pas11_ten_stroke_roll",
    "pas12_eleven_stroke_roll",
    "pas13_thirteen_stroke_roll",
    "pas14_fifteen_stroke_roll",
    "pas15_seventeen_stroke_roll",
    "pas16_single_paradiddle",
    "pas17_double_paradiddle",
    "pas18_triple_paradiddle",
    "pas19_single_paradiddle_diddle",
    "pas20_flam",
    "pas21_flam_accent",
    "pas22_flam_tap",
    "pas23_flamacue",
    "pas24_flam_paradiddle",
    "pas25_single_flammed_mill",
    "pas26_flam_paradiddle_diddle",
    "pas27_pataflafla",
    "pas28_swiss_army_triplet",
    "pas29_inverted_flam_tap",
    "pas30_flam_drag",
    "pas31_drag",
    "pas32_single_drag_tap",
    "pas33_double_drag_tap",
    "pas34_lesson_25",
    "pas35_single_dragadiddle",
    "pas36_drag_paradiddle_1",
    "pas37_drag_paradiddle_2",
    "pas38_single_ratamacue",
    "pas39_double_ratamacue",
    "pas40_triple_ratamacue",
    "single-paradiddle",
    "w01_eight_on_a_hand",
    "w02_hand_count_pyramid",
    "w03_beginner_subdivision_pyramid",
    "w04_full_subdivision_pyramid",
    "w05_advanced_subdivision_pyramid",
    "w06_beginner_coordination_pyramid",
    "w07_full_coordination_pyramid",
    "w08_advanced_coordination_pyramid",
    "w09_singles_to_doubles",
    "w10_beginner_warmup",
    "w11_intermediate_warmup",
    "w12_advanced_warmup",
];

/// Whether a catalogue ID is one of the frozen legacy entries.
pub fn is_legacy_profile_exempt(exercise_id: &str) -> bool {
    LEGACY_PROFILE_EXEMPT_IDS.contains(&exercise_id)
}

/// Whether a catalogue ID must carry an authoring profile.
pub fn requires_authoring_profile(exercise_id: &str) -> bool {
    !is_legacy_profile_exempt(exercise_id)
}

/// The pedagogical shape an exercise follows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PedagogicalMethod {
    /// Reading-line-first material in the Reed tradition.
    ReedLike,
    /// A repeating system plus an independent reading line in the Chester
    /// tradition.
    ChesterLike,
    /// Groove, time and feel material.
    Groove,
    /// Sticking and rudiment material.
    Sticking,
    /// Dynamics and articulation material.
    Dynamics,
}

impl PedagogicalMethod {
    pub const ALL: [Self; 5] = [
        Self::ReedLike,
        Self::ChesterLike,
        Self::Groove,
        Self::Sticking,
        Self::Dynamics,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ReedLike => "reed-like",
            Self::ChesterLike => "chester-like",
            Self::Groove => "groove",
            Self::Sticking => "sticking",
            Self::Dynamics => "dynamics",
        }
    }
}

/// Where an exercise sits in a learner's progression.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LearningRole {
    /// Prepares a prerequisite skill without teaching the target yet.
    Preparation,
    /// Introduces the objective.
    Teaching,
    /// Repeats the objective in a new setting.
    Consolidation,
    /// Structurally equivalent, musically unfamiliar material used to assess
    /// whether the objective transferred. Never part of a teaching sequence.
    Assessment,
}

impl LearningRole {
    pub const ALL: [Self; 4] = [
        Self::Preparation,
        Self::Teaching,
        Self::Consolidation,
        Self::Assessment,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Preparation => "preparation",
            Self::Teaching => "teaching",
            Self::Consolidation => "consolidation",
            Self::Assessment => "assessment",
        }
    }
}

/// The 18 difficulty dimensions. They are deliberately not totally ordered:
/// each has its own ordered levels and prerequisites between dimensions are
/// explicit, so an exercise is never ranked by a single universal number.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DifficultyDimension {
    Duration,
    PhraseLength,
    Subdivision,
    Density,
    Silence,
    Offbeat,
    Displacement,
    ReadingVariation,
    LimbCount,
    LimbRelationship,
    Ostinato,
    ReadingLimbDemand,
    Sticking,
    Dynamics,
    Orchestration,
    Articulation,
    MusicalApplication,
    Tempo,
}

impl std::fmt::Display for DifficultyDimension {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl DifficultyDimension {
    pub const ALL: [Self; 18] = [
        Self::Duration,
        Self::PhraseLength,
        Self::Subdivision,
        Self::Density,
        Self::Silence,
        Self::Offbeat,
        Self::Displacement,
        Self::ReadingVariation,
        Self::LimbCount,
        Self::LimbRelationship,
        Self::Ostinato,
        Self::ReadingLimbDemand,
        Self::Sticking,
        Self::Dynamics,
        Self::Orchestration,
        Self::Articulation,
        Self::MusicalApplication,
        Self::Tempo,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Duration => "duration",
            Self::PhraseLength => "phrase-length",
            Self::Subdivision => "subdivision",
            Self::Density => "density",
            Self::Silence => "silence",
            Self::Offbeat => "offbeat",
            Self::Displacement => "displacement",
            Self::ReadingVariation => "reading-variation",
            Self::LimbCount => "limb-count",
            Self::LimbRelationship => "limb-relationship",
            Self::Ostinato => "ostinato",
            Self::ReadingLimbDemand => "reading-limb-demand",
            Self::Sticking => "sticking",
            Self::Dynamics => "dynamics",
            Self::Orchestration => "orchestration",
            Self::Articulation => "articulation",
            Self::MusicalApplication => "musical-application",
            Self::Tempo => "tempo",
        }
    }
}

/// A limb named explicitly. A bare `F` sticking marker is not enough: the
/// author must say which foot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Limb {
    Rh,
    Lh,
    Rf,
    Lf,
}

impl std::fmt::Display for Limb {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl Limb {
    pub const ALL: [Self; 4] = [Self::Rh, Self::Lh, Self::Rf, Self::Lf];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Rh => "RH",
            Self::Lh => "LH",
            Self::Rf => "RF",
            Self::Lf => "LF",
        }
    }

    /// Preserve the existing MIDI `R`/`L`/`F` sticking vocabulary. `F` is
    /// recognised but ambiguous: a profile must disambiguate it to `RF` or
    /// `LF` before it can be used as a limb assignment.
    pub fn from_sticking_marker(marker: &str) -> Result<Self, LimbMarkerError> {
        match marker {
            "R" => Ok(Self::Rh),
            "L" => Ok(Self::Lh),
            "F" => Err(LimbMarkerError::AmbiguousFoot),
            other => Err(LimbMarkerError::Unknown(other.to_string())),
        }
    }
}

/// Why an existing sticking marker cannot be used as a profile limb.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum LimbMarkerError {
    #[error("the `F` sticking marker does not identify left or right foot")]
    AmbiguousFoot,
    #[error("unknown sticking marker `{0}`")]
    Unknown(String),
}

/// Meter declared by the profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Meter {
    pub numerator: u8,
    pub denominator: u8,
}

impl Meter {
    pub fn beats_per_bar(self) -> f64 {
        f64::from(self.numerator) * 4.0 / f64::from(self.denominator)
    }
}

/// Reading grid declared by the profile: how many positions each beat has.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Grid {
    pub subdivisions_per_beat: u8,
}

/// A bar-relative offset expressed as an exact fraction of a beat. Rational
/// offsets keep the schema deterministic: no floating-point equality is needed
/// to decide whether an onset is on the declared grid.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BeatOffset {
    pub numerator: u32,
    pub denominator: u32,
}

impl BeatOffset {
    pub const fn new(numerator: u32, denominator: u32) -> Self {
        Self {
            numerator,
            denominator,
        }
    }

    pub fn to_beats(self) -> f64 {
        f64::from(self.numerator) / f64::from(self.denominator)
    }

    fn is_on_grid(self, grid: Grid) -> bool {
        if self.denominator == 0 {
            return false;
        }
        u64::from(self.numerator) * u64::from(grid.subdivisions_per_beat)
            % u64::from(self.denominator)
            == 0
    }
}

/// A stable reference to one expected MIDI event: bar, bar-relative onset and
/// GM note. Two simultaneous hand/foot hits differ by note and therefore
/// resolve to two distinct references.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EventRef {
    /// 1-based bar number.
    pub bar: u32,
    pub offset: BeatOffset,
    pub note: u8,
}

impl EventRef {
    pub fn new(bar: u32, offset: BeatOffset, note: u8) -> Self {
        Self { bar, offset, note }
    }
}

/// Which line an expected event belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LineRole {
    /// The line the learner reads.
    Reading,
    /// The repeating system/ostinato.
    System,
}

/// Exactly which events form the reading line (R1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EventSelector {
    pub description: String,
    pub events: Vec<EventRef>,
}

/// One expected attack, identified by its stable event reference.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExpectedAttack {
    pub event: EventRef,
    pub line: LineRole,
}

/// An explicitly expected silent position (R4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExpectedSilence {
    /// 1-based bar number.
    pub bar: u32,
    pub offset: BeatOffset,
    pub line: LineRole,
    /// Optional GM note for a voice-specific rest on a multi-voice line.
    /// When absent, the whole declared line rests.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<u8>,
    pub reason: String,
}

/// One limb mapping for an expected event (C1). Every event resolves once.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LimbAssignment {
    pub event: EventRef,
    pub limb: Limb,
}

/// Declared repetition of a system/ostinato cycle (C2/C4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SystemCycle {
    pub length_bars: u32,
    pub repeats: u32,
    pub description: String,
}

/// A limb's declared repeating pattern (C2/C4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeclaredPattern {
    pub id: String,
    pub limb: Limb,
    /// Length of one complete cycle in bars.
    pub bars: u32,
    /// How many times the complete cycle is shown.
    pub repeats: u32,
    pub description: String,
}

/// What the notation is intended to communicate and how it is verified.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NotationIntent {
    /// Rests versus ties, and why.
    pub rest_or_tie: String,
    /// Sticking display intent.
    pub sticking: String,
    /// Articulation display intent.
    pub articulation: String,
    /// How the rendered notation is checked against this intent.
    pub rendering_verification: String,
}

/// Ownership and originality of the authored material.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Authorship {
    pub author: String,
    pub provenance: String,
    pub originality: String,
}

/// The expected edit from the progression parent and what must not change.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ParentEdit {
    pub summary: String,
    pub invariants: Vec<String>,
}

/// Optional profile fields that may be inapplicable, and must then say why.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ProfileField {
    ProgressionParent,
    LearnerPrerequisite,
    AssessmentReference,
    SystemId,
    SystemCycle,
    FixedLimbs,
    ReadingLimb,
    DeclaredPatterns,
    ExpectedParentEdit,
}

impl std::fmt::Display for ProfileField {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl ProfileField {
    pub const ALL: [Self; 9] = [
        Self::ProgressionParent,
        Self::LearnerPrerequisite,
        Self::AssessmentReference,
        Self::SystemId,
        Self::SystemCycle,
        Self::FixedLimbs,
        Self::ReadingLimb,
        Self::DeclaredPatterns,
        Self::ExpectedParentEdit,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ProgressionParent => "progression_parent",
            Self::LearnerPrerequisite => "learner_prerequisite",
            Self::AssessmentReference => "assessment_reference",
            Self::SystemId => "system_id",
            Self::SystemCycle => "system_cycle",
            Self::FixedLimbs => "fixed_limbs",
            Self::ReadingLimb => "reading_limb",
            Self::DeclaredPatterns => "declared_patterns",
            Self::ExpectedParentEdit => "expected_parent_edit",
        }
    }
}

/// An optional field that does not apply, with the reason.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InapplicableField {
    pub field: ProfileField,
    pub reason: String,
}

/// One structured authoring profile.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExerciseAuthoringProfile {
    pub schema_version: u16,
    pub exercise_id: String,
    pub family_id: String,
    pub pedagogical_method: PedagogicalMethod,
    pub learning_objective: String,
    pub role: LearningRole,
    /// Musical comparison parent used to measure the one authored change.
    pub progression_parent: Option<String>,
    /// Learner prerequisite (a different relationship from the parent).
    pub learner_prerequisite: Option<String>,
    /// Equal-demand assessment reference, only for assessment material.
    pub assessment_reference: Option<String>,
    /// Non-musical reason work cannot proceed, when one exists.
    pub implementation_blocker: Option<String>,
    pub primary_dimension: DifficultyDimension,
    /// Dimensions deliberately held fixed. The primary dimension is changed,
    /// so it can never also be fixed.
    pub fixed_dimensions: BTreeMap<DifficultyDimension, String>,
    pub reading_line_id: String,
    pub system_id: Option<String>,
    pub meter: Meter,
    pub grid: Grid,
    pub expected_attacks: Vec<ExpectedAttack>,
    pub expected_silences: Vec<ExpectedSilence>,
    pub reading_event_selector: EventSelector,
    pub system_cycle: Option<SystemCycle>,
    pub limb_assignments: Vec<LimbAssignment>,
    pub fixed_limbs: Vec<Limb>,
    pub reading_limb: Option<Limb>,
    pub declared_patterns: Vec<DeclaredPattern>,
    pub notation_intent: NotationIntent,
    pub expected_parent_edit: Option<ParentEdit>,
    pub authorship: Authorship,
    pub inapplicable_fields: Vec<InapplicableField>,
}

impl ExerciseAuthoringProfile {
    fn optional_is_present(&self, field: ProfileField) -> bool {
        match field {
            ProfileField::ProgressionParent => self.progression_parent.is_some(),
            ProfileField::LearnerPrerequisite => self.learner_prerequisite.is_some(),
            ProfileField::AssessmentReference => self.assessment_reference.is_some(),
            ProfileField::SystemId => self.system_id.is_some(),
            ProfileField::SystemCycle => self.system_cycle.is_some(),
            ProfileField::FixedLimbs => !self.fixed_limbs.is_empty(),
            ProfileField::ReadingLimb => self.reading_limb.is_some(),
            ProfileField::DeclaredPatterns => !self.declared_patterns.is_empty(),
            ProfileField::ExpectedParentEdit => self.expected_parent_edit.is_some(),
        }
    }

    fn reading_attacks(&self) -> impl Iterator<Item = &ExpectedAttack> {
        self.expected_attacks
            .iter()
            .filter(|attack| attack.line == LineRole::Reading)
    }
}

/// The versioned file of profiles kept alongside the catalogue manifest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AuthoringCatalogue {
    pub schema_version: u16,
    #[serde(default)]
    pub profiles: Vec<ExerciseAuthoringProfile>,
}

impl AuthoringCatalogue {
    pub fn empty() -> Self {
        Self {
            schema_version: AUTHORING_SCHEMA_VERSION,
            profiles: Vec::new(),
        }
    }
}

/// The kind of sequence an exercise ID is being considered for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SequenceKind {
    Teaching,
    Prerequisite,
    Recommendation,
    Assessment,
}

impl SequenceKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Teaching => "teaching",
            Self::Prerequisite => "prerequisite",
            Self::Recommendation => "recommendation",
            Self::Assessment => "assessment",
        }
    }
}

/// Structural authoring/profile failure.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum AuthoringError {
    #[error("authoring catalogue uses unsupported schema version {0}")]
    UnsupportedCatalogueSchemaVersion(u16),
    #[error("authoring profile `{id}` uses unsupported schema version {version}")]
    UnsupportedSchemaVersion { id: String, version: u16 },
    #[error("authoring profile `{id}` is missing required field `{field}`")]
    MissingRequiredField { id: String, field: &'static str },
    #[error("duplicate authoring profile id `{id}`")]
    DuplicateProfileId { id: String },
    #[error("authoring profile `{id}` does not belong to any catalogue exercise")]
    UnknownProfileId { id: String },
    #[error("catalogue exercise `{id}` requires an authoring profile")]
    MissingProfile { id: String },
    #[error("authoring profile `{id}` fixes its primary dimension `{dimension}`")]
    PrimaryDimensionAlsoFixed {
        id: String,
        dimension: DifficultyDimension,
    },
    #[error("authoring profile `{id}` has an empty level for dimension `{dimension}`")]
    EmptyDimensionLevel {
        id: String,
        dimension: DifficultyDimension,
    },
    #[error("authoring profile `{id}` has an invalid meter or grid")]
    InvalidMeterOrGrid { id: String },
    #[error("authoring profile `{id}` places bar {bar} offset {offset} off its declared grid")]
    OffGridEvent {
        id: String,
        bar: u32,
        offset: String,
    },
    #[error("authoring profile `{id}` declares the same expected event more than once: {event}")]
    DuplicateExpectedEvent { id: String, event: String },
    #[error("authoring profile `{id}` assigns a limb to an undeclared event: {event}")]
    LimbAssignmentForUnknownEvent { id: String, event: String },
    #[error("authoring profile `{id}` assigns a limb more than once to: {event}")]
    DuplicateLimbAssignment { id: String, event: String },
    #[error("authoring profile `{id}` does not assign a limb to expected event: {event}")]
    MissingLimbAssignment { id: String, event: String },
    #[error("authoring profile `{id}` assigns `{limb}` to simultaneous strokes at bar {bar}")]
    IncompatibleSimultaneousStrokes { id: String, limb: Limb, bar: u32 },
    #[error("authoring profile `{id}` has an empty reading event selector")]
    EmptyReadingSelector { id: String },
    #[error("authoring profile `{id}` repeats a reading selector event: {event}")]
    DuplicateReadingSelectorEvent { id: String, event: String },
    #[error("authoring profile `{id}` selects an event that is not a reading attack: {event}")]
    SelectorEventIsNotReading { id: String, event: String },
    #[error("authoring profile `{id}` omits reading attack from its selector: {event}")]
    ReadingAttackNotSelected { id: String, event: String },
    #[error(
        "authoring profile `{id}` expects silence where the declared line attacks at bar {bar} offset {offset}"
    )]
    SilenceOverlapsLine {
        id: String,
        bar: u32,
        offset: String,
    },
    #[error("authoring profile `{id}` repeats an expected silence at bar {bar} offset {offset}")]
    DuplicateExpectedSilence {
        id: String,
        bar: u32,
        offset: String,
    },
    #[error("authoring profile `{id}` marks applicable field `{field}` as inapplicable")]
    UnexpectedInapplicableField { id: String, field: ProfileField },
    #[error("authoring profile `{id}` does not explain why `{field}` is inapplicable")]
    MissingInapplicableField { id: String, field: ProfileField },
    #[error("authoring profile `{id}` repeats inapplicable field `{field}`")]
    DuplicateInapplicableField { id: String, field: ProfileField },
    #[error("authoring profile `{id}` gives an empty reason for inapplicable field `{field}`")]
    EmptyInapplicableReason { id: String, field: ProfileField },
    #[error("authoring profile `{id}` is an assessment without an assessment reference")]
    AssessmentReferenceMissing { id: String },
    #[error("authoring profile `{id}` is not assessment material but has an assessment reference")]
    AssessmentReferenceUnexpected { id: String },
    #[error("authoring profile `{id}` references itself as `{link}`")]
    SelfLink { id: String, link: &'static str },
    #[error("authoring profile `{id}` has dangling `{link}`: {target}")]
    DanglingLink {
        id: String,
        link: &'static str,
        target: String,
    },
    #[error("authoring profile progression cycle: {}", ids.join(" -> "))]
    ProgressionCycle { ids: Vec<String> },
    #[error("authoring profile `{id}` uses assessment-only material as a `{link}`: {target}")]
    AssessmentMaterialInLink {
        id: String,
        link: &'static str,
        target: String,
    },
    #[error(
        "authoring profile `{id}` has an assessment reference that is not equal-demand ({reason})"
    )]
    AssessmentReferenceNotEqualDemand { id: String, reason: &'static str },
    #[error("authoring profile `{id}` declares a parent edit without a progression parent")]
    ParentEditWithoutParent { id: String },
    #[error("authoring profile `{id}` has a progression parent but no complete parent edit")]
    MissingParentEdit { id: String },
    #[error("assessment-only exercise `{id}` is in a {sequence} sequence")]
    AssessmentMaterialInSequence { id: String, sequence: &'static str },
    #[error("authoring profile `{id}` is Chester-like but {reason}")]
    InvalidChesterSystem { id: String, reason: &'static str },
    #[error("authoring profile `{id}` declares pattern `{pattern}` for a non-fixed limb")]
    PatternForNonFixedLimb { id: String, pattern: String },
    #[error("authoring profile `{id}` declares no repeating pattern for fixed limb `{limb}`")]
    FixedLimbWithoutPattern { id: String, limb: Limb },
}

fn event_label(event: &EventRef) -> String {
    format!(
        "bar {} offset {}/{} note {}",
        event.bar, event.offset.numerator, event.offset.denominator, event.note
    )
}

fn offset_label(offset: BeatOffset) -> String {
    format!("{}/{}", offset.numerator, offset.denominator)
}

fn require_non_empty(errors: &mut Vec<AuthoringError>, id: &str, field: &'static str, value: &str) {
    if value.trim().is_empty() {
        errors.push(AuthoringError::MissingRequiredField {
            id: id.to_string(),
            field,
        });
    }
}

/// Validate one profile on its own. Cross-profile links and cycles are checked
/// by [`validate_catalogue`].
pub fn validate_profile(profile: &ExerciseAuthoringProfile) -> Result<(), Vec<AuthoringError>> {
    let id = profile.exercise_id.clone();
    let mut errors = Vec::new();

    if profile.schema_version != AUTHORING_SCHEMA_VERSION {
        errors.push(AuthoringError::UnsupportedSchemaVersion {
            id: id.clone(),
            version: profile.schema_version,
        });
    }
    require_non_empty(&mut errors, &id, "exercise_id", &profile.exercise_id);
    require_non_empty(&mut errors, &id, "family_id", &profile.family_id);
    require_non_empty(
        &mut errors,
        &id,
        "learning_objective",
        &profile.learning_objective,
    );
    require_non_empty(
        &mut errors,
        &id,
        "reading_line_id",
        &profile.reading_line_id,
    );
    require_non_empty(
        &mut errors,
        &id,
        "reading_event_selector.description",
        &profile.reading_event_selector.description,
    );
    require_non_empty(
        &mut errors,
        &id,
        "authorship.author",
        &profile.authorship.author,
    );
    require_non_empty(
        &mut errors,
        &id,
        "authorship.provenance",
        &profile.authorship.provenance,
    );
    require_non_empty(
        &mut errors,
        &id,
        "authorship.originality",
        &profile.authorship.originality,
    );
    require_non_empty(
        &mut errors,
        &id,
        "notation_intent.rest_or_tie",
        &profile.notation_intent.rest_or_tie,
    );
    require_non_empty(
        &mut errors,
        &id,
        "notation_intent.sticking",
        &profile.notation_intent.sticking,
    );
    require_non_empty(
        &mut errors,
        &id,
        "notation_intent.articulation",
        &profile.notation_intent.articulation,
    );
    require_non_empty(
        &mut errors,
        &id,
        "notation_intent.rendering_verification",
        &profile.notation_intent.rendering_verification,
    );

    if profile.meter.numerator == 0
        || profile.meter.denominator == 0
        || !profile.meter.denominator.is_power_of_two()
        || profile.grid.subdivisions_per_beat == 0
    {
        errors.push(AuthoringError::InvalidMeterOrGrid { id: id.clone() });
    }

    if profile
        .fixed_dimensions
        .contains_key(&profile.primary_dimension)
    {
        errors.push(AuthoringError::PrimaryDimensionAlsoFixed {
            id: id.clone(),
            dimension: profile.primary_dimension,
        });
    }
    for (dimension, level) in &profile.fixed_dimensions {
        if level.trim().is_empty() {
            errors.push(AuthoringError::EmptyDimensionLevel {
                id: id.clone(),
                dimension: *dimension,
            });
        }
    }

    let mut expected_events = BTreeSet::new();
    for attack in &profile.expected_attacks {
        validate_event_geometry(&mut errors, &id, profile, &attack.event);
        if !expected_events.insert(attack.event.clone()) {
            errors.push(AuthoringError::DuplicateExpectedEvent {
                id: id.clone(),
                event: event_label(&attack.event),
            });
        }
    }

    let mut silences = BTreeSet::new();
    for silence in &profile.expected_silences {
        if silence.offset.denominator == 0
            || !silence.offset.is_on_grid(profile.grid)
            || silence.offset.to_beats() >= f64::from(profile.meter.numerator)
        {
            errors.push(AuthoringError::OffGridEvent {
                id: id.clone(),
                bar: silence.bar,
                offset: offset_label(silence.offset),
            });
        }
        if silence.reason.trim().is_empty() {
            errors.push(AuthoringError::MissingRequiredField {
                id: id.clone(),
                field: "expected_silences.reason",
            });
        }
        if !silences.insert((silence.bar, silence.offset, silence.line, silence.note)) {
            errors.push(AuthoringError::DuplicateExpectedSilence {
                id: id.clone(),
                bar: silence.bar,
                offset: offset_label(silence.offset),
            });
        }
        if profile.expected_attacks.iter().any(|attack| {
            attack.line == silence.line
                && attack.event.bar == silence.bar
                && attack.event.offset == silence.offset
                && silence.note.is_none_or(|note| attack.event.note == note)
        }) {
            errors.push(AuthoringError::SilenceOverlapsLine {
                id: id.clone(),
                bar: silence.bar,
                offset: offset_label(silence.offset),
            });
        }
    }

    if profile.reading_event_selector.events.is_empty() {
        errors.push(AuthoringError::EmptyReadingSelector { id: id.clone() });
    }
    let mut selected = BTreeSet::new();
    for event in &profile.reading_event_selector.events {
        if !selected.insert(event.clone()) {
            errors.push(AuthoringError::DuplicateReadingSelectorEvent {
                id: id.clone(),
                event: event_label(event),
            });
        }
        let is_reading = profile
            .reading_attacks()
            .any(|attack| &attack.event == event);
        if !is_reading {
            errors.push(AuthoringError::SelectorEventIsNotReading {
                id: id.clone(),
                event: event_label(event),
            });
        }
    }
    for attack in profile.reading_attacks() {
        if !selected.contains(&attack.event) {
            errors.push(AuthoringError::ReadingAttackNotSelected {
                id: id.clone(),
                event: event_label(&attack.event),
            });
        }
    }

    let mut limbs_by_event: BTreeMap<&EventRef, Limb> = BTreeMap::new();
    for assignment in &profile.limb_assignments {
        if !expected_events.contains(&assignment.event) {
            errors.push(AuthoringError::LimbAssignmentForUnknownEvent {
                id: id.clone(),
                event: event_label(&assignment.event),
            });
            continue;
        }
        if limbs_by_event
            .insert(&assignment.event, assignment.limb)
            .is_some()
        {
            errors.push(AuthoringError::DuplicateLimbAssignment {
                id: id.clone(),
                event: event_label(&assignment.event),
            });
        }
    }
    for event in &expected_events {
        if !limbs_by_event.contains_key(event) {
            errors.push(AuthoringError::MissingLimbAssignment {
                id: id.clone(),
                event: event_label(event),
            });
        }
    }

    let mut simultaneous: BTreeMap<(u32, BeatOffset), Vec<Limb>> = BTreeMap::new();
    for attack in &profile.expected_attacks {
        if let Some(limb) = limbs_by_event.get(&attack.event) {
            simultaneous
                .entry((attack.event.bar, attack.event.offset))
                .or_default()
                .push(*limb);
        }
    }
    for ((bar, _), limbs) in simultaneous {
        let mut seen = BTreeSet::new();
        if let Some(limb) = limbs.into_iter().find(|limb| !seen.insert(*limb)) {
            errors.push(AuthoringError::IncompatibleSimultaneousStrokes {
                id: id.clone(),
                limb,
                bar,
            });
        }
    }

    let mut seen_fields = BTreeSet::new();
    for entry in &profile.inapplicable_fields {
        if !seen_fields.insert(entry.field) {
            errors.push(AuthoringError::DuplicateInapplicableField {
                id: id.clone(),
                field: entry.field,
            });
        }
        if entry.reason.trim().is_empty() {
            errors.push(AuthoringError::EmptyInapplicableReason {
                id: id.clone(),
                field: entry.field,
            });
        }
        if profile.optional_is_present(entry.field) {
            errors.push(AuthoringError::UnexpectedInapplicableField {
                id: id.clone(),
                field: entry.field,
            });
        }
    }
    for field in ProfileField::ALL {
        if !profile.optional_is_present(field) && !seen_fields.contains(&field) {
            errors.push(AuthoringError::MissingInapplicableField {
                id: id.clone(),
                field,
            });
        }
    }

    for link in [
        ("progression_parent", profile.progression_parent.as_deref()),
        (
            "learner_prerequisite",
            profile.learner_prerequisite.as_deref(),
        ),
        (
            "assessment_reference",
            profile.assessment_reference.as_deref(),
        ),
    ] {
        if link.1 == Some(profile.exercise_id.as_str()) {
            errors.push(AuthoringError::SelfLink {
                id: id.clone(),
                link: link.0,
            });
        }
    }

    match profile.role {
        LearningRole::Assessment => {
            if profile.assessment_reference.is_none() {
                errors.push(AuthoringError::AssessmentReferenceMissing { id: id.clone() });
            }
        }
        _ => {
            if profile.assessment_reference.is_some() {
                errors.push(AuthoringError::AssessmentReferenceUnexpected { id: id.clone() });
            }
        }
    }

    match (&profile.progression_parent, &profile.expected_parent_edit) {
        (Some(_), None) => errors.push(AuthoringError::MissingParentEdit { id: id.clone() }),
        (None, Some(_)) => errors.push(AuthoringError::ParentEditWithoutParent { id: id.clone() }),
        (Some(_), Some(edit)) => {
            if edit.summary.trim().is_empty() || edit.invariants.iter().all(|v| v.trim().is_empty())
            {
                errors.push(AuthoringError::MissingParentEdit { id: id.clone() });
            }
        }
        (None, None) => {}
    }

    if profile.pedagogical_method == PedagogicalMethod::ChesterLike {
        validate_chester_system(&mut errors, profile);
    }

    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

// Profile offsets are fractions of one meter beat (the note value named by
// the meter denominator): a 6/8 bar has six eighth-note beat units, while
// `Meter::beats_per_bar` counts quarter notes (3). Geometry must compare
// against the numerator in meter-beat units so eighths 3-6 of a 6/8 bar are
// valid.
fn validate_event_geometry(
    errors: &mut Vec<AuthoringError>,
    id: &str,
    profile: &ExerciseAuthoringProfile,
    event: &EventRef,
) {
    if event.offset.denominator == 0
        || !event.offset.is_on_grid(profile.grid)
        || event.offset.to_beats() >= f64::from(profile.meter.numerator)
    {
        errors.push(AuthoringError::OffGridEvent {
            id: id.to_string(),
            bar: event.bar,
            offset: offset_label(event.offset),
        });
    }
}

fn validate_chester_system(errors: &mut Vec<AuthoringError>, profile: &ExerciseAuthoringProfile) {
    let id = profile.exercise_id.clone();
    if profile.fixed_limbs.is_empty() {
        errors.push(AuthoringError::InvalidChesterSystem {
            id: id.clone(),
            reason: "it declares no fixed limbs",
        });
        return;
    }
    match profile.reading_limb {
        None => errors.push(AuthoringError::InvalidChesterSystem {
            id: id.clone(),
            reason: "it designates no reading limb",
        }),
        Some(limb) if profile.fixed_limbs.contains(&limb) => {
            errors.push(AuthoringError::InvalidChesterSystem {
                id: id.clone(),
                reason: "its reading limb is also a fixed limb",
            })
        }
        Some(_) => {}
    }
    let Some(cycle) = &profile.system_cycle else {
        errors.push(AuthoringError::InvalidChesterSystem {
            id: id.clone(),
            reason: "it declares no system cycle",
        });
        return;
    };
    if cycle.length_bars == 0 || cycle.repeats == 0 || cycle.description.trim().is_empty() {
        errors.push(AuthoringError::InvalidChesterSystem {
            id: id.clone(),
            reason: "its system cycle is incomplete",
        });
    }
    let mut limbs_with_pattern = BTreeSet::new();
    for pattern in &profile.declared_patterns {
        if !profile.fixed_limbs.contains(&pattern.limb) {
            errors.push(AuthoringError::PatternForNonFixedLimb {
                id: id.clone(),
                pattern: pattern.id.clone(),
            });
        }
        if pattern.bars == 0
            || pattern.repeats < 2
            || pattern.id.trim().is_empty()
            || pattern.description.trim().is_empty()
        {
            errors.push(AuthoringError::InvalidChesterSystem {
                id: id.clone(),
                reason: "a declared pattern is incomplete or not shown more than once",
            });
        }
        limbs_with_pattern.insert(pattern.limb);
    }
    for limb in &profile.fixed_limbs {
        if !limbs_with_pattern.contains(limb) {
            errors.push(AuthoringError::FixedLimbWithoutPattern {
                id: id.clone(),
                limb: *limb,
            });
        }
    }
}

/// Validate the whole profile catalogue against the manifest's exercise IDs.
pub fn validate_catalogue(
    exercise_ids: &[&str],
    profiles: &[ExerciseAuthoringProfile],
) -> Result<(), Vec<AuthoringError>> {
    let mut errors = Vec::new();
    let ids: BTreeSet<&str> = exercise_ids.iter().copied().collect();
    let mut profile_ids = BTreeSet::new();

    for profile in profiles {
        if !profile_ids.insert(profile.exercise_id.as_str()) {
            errors.push(AuthoringError::DuplicateProfileId {
                id: profile.exercise_id.clone(),
            });
        }
        if !ids.contains(profile.exercise_id.as_str()) {
            errors.push(AuthoringError::UnknownProfileId {
                id: profile.exercise_id.clone(),
            });
        }
        if let Err(intrinsic) = validate_profile(profile) {
            errors.extend(intrinsic);
        }
    }

    for exercise_id in exercise_ids {
        if requires_authoring_profile(exercise_id) && !profile_ids.contains(exercise_id) {
            errors.push(AuthoringError::MissingProfile {
                id: (*exercise_id).to_string(),
            });
        }
    }

    let by_id: BTreeMap<&str, &ExerciseAuthoringProfile> = profiles
        .iter()
        .map(|profile| (profile.exercise_id.as_str(), profile))
        .collect();

    for profile in profiles {
        let id = profile.exercise_id.clone();
        if let Some(parent) = &profile.progression_parent {
            // A legacy parent may have no profile: its musical baseline is
            // measured from MIDI rather than retrofitted with metadata.
            if !ids.contains(parent.as_str()) {
                errors.push(AuthoringError::DanglingLink {
                    id: id.clone(),
                    link: "progression_parent",
                    target: parent.clone(),
                });
            } else if by_id
                .get(parent.as_str())
                .is_some_and(|parent_profile| parent_profile.role == LearningRole::Assessment)
            {
                errors.push(AuthoringError::AssessmentMaterialInLink {
                    id: id.clone(),
                    link: "progression_parent",
                    target: parent.clone(),
                });
            }
        }
        if let Some(prerequisite) = &profile.learner_prerequisite {
            if !ids.contains(prerequisite.as_str()) {
                errors.push(AuthoringError::DanglingLink {
                    id: id.clone(),
                    link: "learner_prerequisite",
                    target: prerequisite.clone(),
                });
            } else if by_id
                .get(prerequisite.as_str())
                .is_some_and(|prerequisite_profile| {
                    prerequisite_profile.role == LearningRole::Assessment
                })
            {
                errors.push(AuthoringError::AssessmentMaterialInLink {
                    id: id.clone(),
                    link: "learner_prerequisite",
                    target: prerequisite.clone(),
                });
            }
        }
        if let Some(reference) = &profile.assessment_reference {
            match by_id.get(reference.as_str()) {
                None => errors.push(AuthoringError::DanglingLink {
                    id: id.clone(),
                    link: "assessment_reference",
                    target: reference.clone(),
                }),
                Some(reference_profile) => {
                    if reference_profile.role == LearningRole::Assessment {
                        errors.push(AuthoringError::AssessmentMaterialInLink {
                            id: id.clone(),
                            link: "assessment_reference",
                            target: reference.clone(),
                        });
                    }
                    if profile.primary_dimension != reference_profile.primary_dimension {
                        errors.push(AuthoringError::AssessmentReferenceNotEqualDemand {
                            id: id.clone(),
                            reason: "the primary dimension differs",
                        });
                    }
                    if profile.meter != reference_profile.meter {
                        errors.push(AuthoringError::AssessmentReferenceNotEqualDemand {
                            id: id.clone(),
                            reason: "the meter differs",
                        });
                    }
                    if profile.grid != reference_profile.grid {
                        errors.push(AuthoringError::AssessmentReferenceNotEqualDemand {
                            id: id.clone(),
                            reason: "the reading grid differs",
                        });
                    }
                }
            }
        }
    }

    errors.extend(progression_cycles(&by_id));
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

fn progression_cycles(profiles: &BTreeMap<&str, &ExerciseAuthoringProfile>) -> Vec<AuthoringError> {
    // 0 = unvisited, 1 = on the current path, 2 = finished.
    let mut state: BTreeMap<&str, u8> = BTreeMap::new();
    let mut cycles = Vec::new();
    for root in profiles.keys().copied() {
        if state.get(root).copied().unwrap_or(0) == 0 {
            visit_parent(root, profiles, &mut state, &mut Vec::new(), &mut cycles);
        }
    }
    cycles
}

fn visit_parent<'a>(
    node: &'a str,
    profiles: &BTreeMap<&'a str, &'a ExerciseAuthoringProfile>,
    state: &mut BTreeMap<&'a str, u8>,
    path: &mut Vec<&'a str>,
    cycles: &mut Vec<AuthoringError>,
) {
    state.insert(node, 1);
    path.push(node);
    if let Some(parent) = profiles
        .get(node)
        .and_then(|profile| profile.progression_parent.as_deref())
        .filter(|parent| profiles.contains_key(parent))
    {
        match state.get(parent).copied().unwrap_or(0) {
            0 => visit_parent(parent, profiles, state, path, cycles),
            1 => {
                let start = path.iter().position(|item| *item == parent).unwrap_or(0);
                let ids: Vec<String> = path[start..]
                    .iter()
                    .map(|item| (*item).to_string())
                    .chain(std::iter::once(parent.to_string()))
                    .collect();
                cycles.push(AuthoringError::ProgressionCycle { ids });
            }
            _ => {}
        }
    }
    path.pop();
    state.insert(node, 2);
}

/// Reject assessment-only material in a teaching, prerequisite or
/// recommendation sequence, regardless of its qualifying tags.
pub fn validate_sequence(
    profiles: &[ExerciseAuthoringProfile],
    sequence: &[&str],
    kind: SequenceKind,
) -> Result<(), Vec<AuthoringError>> {
    if kind == SequenceKind::Assessment {
        return Ok(());
    }
    let roles: BTreeMap<&str, LearningRole> = profiles
        .iter()
        .map(|profile| (profile.exercise_id.as_str(), profile.role))
        .collect();
    let errors: Vec<AuthoringError> = sequence
        .iter()
        .filter(|id| roles.get(*id) == Some(&LearningRole::Assessment))
        .map(|id| AuthoringError::AssessmentMaterialInSequence {
            id: (*id).to_string(),
            sequence: kind.as_str(),
        })
        .collect();
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

/// The tempo reference used for difficulty features, kept separate from an
/// exercise's tempo benchmarks.
pub const DIFFICULTY_REFERENCE_BPM: f64 = DEFAULT_REFERENCE_BPM;

#[cfg(test)]
mod tests {
    use super::*;

    fn event(bar: u32, numerator: u32, denominator: u32, note: u8) -> EventRef {
        EventRef::new(bar, BeatOffset::new(numerator, denominator), note)
    }

    fn notation_intent() -> NotationIntent {
        NotationIntent {
            rest_or_tie: "Rest where the reading line is silent; tie only across a barline".into(),
            sticking: "Show the limb assignment above each stroke".into(),
            articulation: "Accent only where the authored dynamic intent says so".into(),
            rendering_verification: "Compare the engraved output with the declared events".into(),
        }
    }

    fn authorship() -> Authorship {
        Authorship {
            author: "Rudiment".into(),
            provenance: "Original practice arrangement".into(),
            originality: "Original".into(),
        }
    }

    fn base_profile(id: &str) -> ExerciseAuthoringProfile {
        let reading = event(1, 0, 1, 38);
        ExerciseAuthoringProfile {
            schema_version: AUTHORING_SCHEMA_VERSION,
            exercise_id: id.into(),
            family_id: "family".into(),
            pedagogical_method: PedagogicalMethod::ReedLike,
            learning_objective: "Read an offbeat eighth".into(),
            role: LearningRole::Teaching,
            progression_parent: None,
            learner_prerequisite: None,
            assessment_reference: None,
            implementation_blocker: None,
            primary_dimension: DifficultyDimension::Offbeat,
            fixed_dimensions: BTreeMap::from([(
                DifficultyDimension::Subdivision,
                "eighths".into(),
            )]),
            reading_line_id: "reading".into(),
            system_id: None,
            meter: Meter {
                numerator: 4,
                denominator: 4,
            },
            grid: Grid {
                subdivisions_per_beat: 2,
            },
            expected_attacks: vec![ExpectedAttack {
                event: reading.clone(),
                line: LineRole::Reading,
            }],
            expected_silences: Vec::new(),
            reading_event_selector: EventSelector {
                description: "The reading line".into(),
                events: vec![reading.clone()],
            },
            system_cycle: None,
            limb_assignments: vec![LimbAssignment {
                event: reading,
                limb: Limb::Rh,
            }],
            fixed_limbs: Vec::new(),
            reading_limb: None,
            declared_patterns: Vec::new(),
            notation_intent: notation_intent(),
            expected_parent_edit: None,
            authorship: authorship(),
            inapplicable_fields: vec![
                InapplicableField {
                    field: ProfileField::ProgressionParent,
                    reason: "First exercise in the family".into(),
                },
                InapplicableField {
                    field: ProfileField::LearnerPrerequisite,
                    reason: "No prerequisite".into(),
                },
                InapplicableField {
                    field: ProfileField::AssessmentReference,
                    reason: "Not assessment material".into(),
                },
                InapplicableField {
                    field: ProfileField::SystemId,
                    reason: "No repeating system".into(),
                },
                InapplicableField {
                    field: ProfileField::SystemCycle,
                    reason: "No repeating system".into(),
                },
                InapplicableField {
                    field: ProfileField::FixedLimbs,
                    reason: "No fixed limbs".into(),
                },
                InapplicableField {
                    field: ProfileField::ReadingLimb,
                    reason: "No designated reading limb".into(),
                },
                InapplicableField {
                    field: ProfileField::DeclaredPatterns,
                    reason: "No declared cycle".into(),
                },
                InapplicableField {
                    field: ProfileField::ExpectedParentEdit,
                    reason: "No progression parent".into(),
                },
            ],
        }
    }

    fn chester_profile(id: &str) -> ExerciseAuthoringProfile {
        let mut profile = base_profile(id);
        profile.pedagogical_method = PedagogicalMethod::ChesterLike;
        profile.system_id = Some("system".into());
        profile.fixed_limbs = vec![Limb::Lh, Limb::Rf];
        profile.reading_limb = Some(Limb::Rh);
        profile.system_cycle = Some(SystemCycle {
            length_bars: 2,
            repeats: 4,
            description: "Two-bar ostinato".into(),
        });
        profile.declared_patterns = vec![
            DeclaredPattern {
                id: "left".into(),
                limb: Limb::Lh,
                bars: 2,
                repeats: 4,
                description: "Left hand cycle".into(),
            },
            DeclaredPattern {
                id: "foot".into(),
                limb: Limb::Rf,
                bars: 2,
                repeats: 4,
                description: "Right foot cycle".into(),
            },
        ];
        for field in [
            ProfileField::SystemId,
            ProfileField::SystemCycle,
            ProfileField::FixedLimbs,
            ProfileField::ReadingLimb,
            ProfileField::DeclaredPatterns,
        ] {
            profile
                .inapplicable_fields
                .retain(|entry| entry.field != field);
        }
        profile
    }

    #[test]
    fn a_valid_reader_profile_passes() {
        let profile = base_profile("reader");
        validate_profile(&profile).expect("valid reader");
        validate_catalogue(&["reader"], std::slice::from_ref(&profile)).expect("valid catalogue");
    }

    #[test]
    fn a_valid_system_transfer_profile_passes() {
        let profile = chester_profile("transfer");
        validate_profile(&profile).expect("valid Chester-like system");
    }

    #[test]
    fn a_valid_groove_profile_passes() {
        let mut profile = base_profile("groove");
        profile.pedagogical_method = PedagogicalMethod::Groove;
        profile.learning_objective = "Keep the backbeat stable while the kick moves".into();
        profile.primary_dimension = DifficultyDimension::MusicalApplication;
        profile.fixed_dimensions = BTreeMap::from([
            (DifficultyDimension::Subdivision, "eighths".into()),
            (DifficultyDimension::Offbeat, "none".into()),
            (DifficultyDimension::Dynamics, "uniform".into()),
        ]);
        validate_profile(&profile).expect("valid groove example");
    }

    #[test]
    fn a_valid_matched_assessment_passes() {
        let teaching = base_profile("teaching");
        let mut assessment = base_profile("assessment");
        assessment.role = LearningRole::Assessment;
        assessment.assessment_reference = Some("teaching".into());
        assessment
            .inapplicable_fields
            .retain(|entry| entry.field != ProfileField::AssessmentReference);
        validate_catalogue(&["teaching", "assessment"], &[teaching, assessment])
            .expect("valid matched assessment example");
    }

    #[test]
    fn a_missing_limb_assignment_is_rejected() {
        let mut profile = base_profile("missing-limb");
        profile.limb_assignments.clear();
        let errors = validate_profile(&profile).expect_err("missing limb");
        assert!(
            errors
                .iter()
                .any(|error| matches!(error, AuthoringError::MissingLimbAssignment { .. }))
        );
    }

    #[test]
    fn a_duplicate_event_is_rejected() {
        let mut profile = base_profile("duplicate-event");
        let attack = profile.expected_attacks[0].clone();
        profile.expected_attacks.push(attack);
        let errors = validate_profile(&profile).expect_err("duplicate event");
        assert!(
            errors
                .iter()
                .any(|error| matches!(error, AuthoringError::DuplicateExpectedEvent { .. }))
        );
    }

    #[test]
    fn an_off_grid_reading_onset_is_rejected() {
        let mut profile = base_profile("off-grid");
        let off_grid = event(1, 1, 3, 38);
        profile.expected_attacks[0].event = off_grid.clone();
        profile.reading_event_selector.events = vec![off_grid.clone()];
        profile.limb_assignments[0].event = off_grid;
        let errors = validate_profile(&profile).expect_err("off grid");
        assert!(
            errors
                .iter()
                .any(|error| matches!(error, AuthoringError::OffGridEvent { .. }))
        );
    }

    #[test]
    fn the_reading_selector_must_match_the_reading_line_exactly() {
        let mut profile = base_profile("selector");
        profile.reading_event_selector.events.clear();
        let errors = validate_profile(&profile).expect_err("selector misses the reading line");
        assert!(
            errors
                .iter()
                .any(|error| matches!(error, AuthoringError::ReadingAttackNotSelected { .. }))
        );
    }

    #[test]
    fn simultaneous_strokes_cannot_share_one_limb() {
        let mut profile = base_profile("simultaneous");
        let second = event(1, 0, 1, 36);
        profile.expected_attacks.push(ExpectedAttack {
            event: second.clone(),
            line: LineRole::System,
        });
        profile.limb_assignments.push(LimbAssignment {
            event: second,
            limb: Limb::Rh,
        });
        let errors = validate_profile(&profile).expect_err("same limb twice");
        assert!(errors.iter().any(|error| matches!(
            error,
            AuthoringError::IncompatibleSimultaneousStrokes { .. }
        )));
    }

    #[test]
    fn an_inapplicable_field_must_have_a_reason_and_must_not_be_present() {
        let mut profile = base_profile("inapplicable");
        profile.inapplicable_fields[0].reason.clear();
        profile.system_id = Some("present".into());
        let errors = validate_profile(&profile).expect_err("bad inapplicable fields");
        assert!(
            errors
                .iter()
                .any(|error| matches!(error, AuthoringError::EmptyInapplicableReason { .. }))
        );
        assert!(
            errors
                .iter()
                .any(|error| matches!(error, AuthoringError::UnexpectedInapplicableField { .. }))
        );
    }

    #[test]
    fn an_absent_field_must_be_marked_inapplicable() {
        let mut profile = base_profile("unmarked");
        profile
            .inapplicable_fields
            .retain(|entry| entry.field != ProfileField::LearnerPrerequisite);
        let errors = validate_profile(&profile).expect_err("unexplained absent field");
        assert!(errors.iter().any(|error| matches!(
            error,
            AuthoringError::MissingInapplicableField {
                field: ProfileField::LearnerPrerequisite,
                ..
            }
        )));
    }

    #[test]
    fn a_duplicate_limb_assignment_is_rejected() {
        let mut profile = base_profile("duplicate-limb");
        let assignment = profile.limb_assignments[0].clone();
        profile.limb_assignments.push(assignment);
        let errors = validate_profile(&profile).expect_err("duplicate limb");
        assert!(
            errors
                .iter()
                .any(|error| matches!(error, AuthoringError::DuplicateLimbAssignment { .. }))
        );
    }

    #[test]
    fn assessment_roles_require_a_reference_and_other_roles_reject_one() {
        let mut profile = base_profile("assessment");
        profile.role = LearningRole::Assessment;
        let errors = validate_profile(&profile).expect_err("missing reference");
        assert!(
            errors
                .iter()
                .any(|error| matches!(error, AuthoringError::AssessmentReferenceMissing { .. }))
        );

        let mut teaching = base_profile("teaching");
        teaching.assessment_reference = Some("assessment".into());
        let errors = validate_profile(&teaching).expect_err("unexpected reference");
        assert!(
            errors
                .iter()
                .any(|error| matches!(error, AuthoringError::AssessmentReferenceUnexpected { .. }))
        );
    }

    #[test]
    fn the_legacy_exemption_is_an_exact_id_list_not_a_count() {
        assert_eq!(LEGACY_PROFILE_EXEMPT_IDS.len(), 70);
        let mut unique = BTreeSet::new();
        for id in LEGACY_PROFILE_EXEMPT_IDS {
            assert!(unique.insert(id), "duplicate legacy id {id}");
            assert!(!requires_authoring_profile(id));
        }
        assert!(requires_authoring_profile("brand-new-exercise"));
        // A new ID substituted at the same count is still not exempt.
        let mut substituted: Vec<&str> = LEGACY_PROFILE_EXEMPT_IDS.to_vec();
        substituted[0] = "brand-new-exercise";
        assert!(substituted.contains(&"brand-new-exercise"));
        validate_catalogue(&substituted, &[]).expect_err("new ID needs a profile");
    }

    #[test]
    fn an_unknown_profile_id_is_rejected() {
        let profile = base_profile("not-in-the-manifest");
        let errors = validate_catalogue(&["known"], &[profile]).expect_err("unknown profile");
        assert!(
            errors
                .iter()
                .any(|error| matches!(error, AuthoringError::UnknownProfileId { .. }))
        );
    }

    #[test]
    fn duplicate_profiles_are_rejected() {
        let profile = base_profile("duplicate");
        let errors =
            validate_catalogue(&["duplicate"], &[profile.clone(), profile]).expect_err("duplicate");
        assert!(
            errors
                .iter()
                .any(|error| matches!(error, AuthoringError::DuplicateProfileId { .. }))
        );
    }

    #[test]
    fn dangling_and_cyclic_progression_parents_are_rejected() {
        let mut dangling = base_profile("dangling");
        dangling.progression_parent = Some("missing".into());
        dangling.expected_parent_edit = Some(ParentEdit {
            summary: "Add one offbeat".into(),
            invariants: vec!["system unchanged".into()],
        });
        dangling
            .inapplicable_fields
            .retain(|entry| entry.field != ProfileField::ProgressionParent);
        dangling
            .inapplicable_fields
            .retain(|entry| entry.field != ProfileField::ExpectedParentEdit);
        let errors = validate_catalogue(&["dangling"], &[dangling]).expect_err("dangling parent");
        assert!(errors.iter().any(|error| matches!(
            error,
            AuthoringError::DanglingLink {
                link: "progression_parent",
                ..
            }
        )));

        let mut first = base_profile("first");
        first.progression_parent = Some("second".into());
        first.expected_parent_edit = Some(ParentEdit {
            summary: "edit".into(),
            invariants: vec!["invariant".into()],
        });
        first
            .inapplicable_fields
            .retain(|entry| entry.field != ProfileField::ProgressionParent);
        first
            .inapplicable_fields
            .retain(|entry| entry.field != ProfileField::ExpectedParentEdit);
        let mut second = first.clone();
        second.exercise_id = "second".into();
        second.progression_parent = Some("first".into());
        let errors = validate_catalogue(&["first", "second"], &[first, second])
            .expect_err("progression cycle");
        assert!(
            errors
                .iter()
                .any(|error| matches!(error, AuthoringError::ProgressionCycle { .. }))
        );
    }

    #[test]
    fn assessment_material_cannot_enter_teaching_prerequisite_or_recommendation_sequences() {
        let mut assessment = base_profile("assessment");
        assessment.role = LearningRole::Assessment;
        assessment.assessment_reference = Some("teaching".into());
        assessment
            .inapplicable_fields
            .retain(|entry| entry.field != ProfileField::AssessmentReference);
        let teaching = base_profile("teaching");
        let profiles = vec![assessment, teaching];
        for kind in [
            SequenceKind::Teaching,
            SequenceKind::Prerequisite,
            SequenceKind::Recommendation,
        ] {
            let errors = validate_sequence(&profiles, &["assessment"], kind)
                .expect_err("assessment material rejected");
            assert!(
                errors.iter().any(|error| matches!(
                    error,
                    AuthoringError::AssessmentMaterialInSequence { .. }
                ))
            );
        }
        validate_sequence(&profiles, &["assessment"], SequenceKind::Assessment)
            .expect("assessment sequence may use assessment material");
    }

    #[test]
    fn a_learner_prerequisite_cannot_point_at_assessment_material() {
        let mut assessment = base_profile("assessment");
        assessment.role = LearningRole::Assessment;
        assessment.assessment_reference = Some("teaching".into());
        assessment
            .inapplicable_fields
            .retain(|entry| entry.field != ProfileField::AssessmentReference);
        let mut teaching = base_profile("teaching");
        teaching.learner_prerequisite = Some("assessment".into());
        teaching
            .inapplicable_fields
            .retain(|entry| entry.field != ProfileField::LearnerPrerequisite);
        let errors = validate_catalogue(&["assessment", "teaching"], &[assessment, teaching])
            .expect_err("assessment prerequisite rejected");
        assert!(errors.iter().any(|error| matches!(
            error,
            AuthoringError::AssessmentMaterialInLink {
                link: "learner_prerequisite",
                ..
            }
        )));
    }

    #[test]
    fn chester_requires_a_reading_limb_fixed_limbs_and_a_declared_cycle() {
        let mut profile = chester_profile("chester");
        profile.reading_limb = None;
        profile.system_cycle = None;
        let errors = validate_profile(&profile).expect_err("incomplete system");
        assert!(
            errors
                .iter()
                .filter(|error| matches!(error, AuthoringError::InvalidChesterSystem { .. }))
                .count()
                >= 2
        );
    }

    #[test]
    fn a_fixed_limb_must_have_a_repeating_pattern() {
        let mut profile = chester_profile("chester");
        profile
            .declared_patterns
            .retain(|pattern| pattern.limb != Limb::Rf);
        let errors = validate_profile(&profile).expect_err("foot has no pattern");
        assert!(errors.iter().any(|error| matches!(
            error,
            AuthoringError::FixedLimbWithoutPattern { limb: Limb::Rf, .. }
        )));
    }

    #[test]
    fn the_foot_sticking_marker_stays_recognised_but_ambiguous() {
        assert_eq!(Limb::from_sticking_marker("R"), Ok(Limb::Rh));
        assert_eq!(Limb::from_sticking_marker("L"), Ok(Limb::Lh));
        assert_eq!(
            Limb::from_sticking_marker("F"),
            Err(LimbMarkerError::AmbiguousFoot)
        );
        assert_eq!(Limb::Rf.as_str(), "RF");
        assert_eq!(Limb::Lf.as_str(), "LF");
    }

    #[test]
    fn profiles_round_trip_through_json() {
        let profile = chester_profile("round-trip");
        let json = serde_json::to_string(&profile).expect("serialises");
        let restored: ExerciseAuthoringProfile = serde_json::from_str(&json).expect("deserialises");
        assert_eq!(restored, profile);
    }
}
