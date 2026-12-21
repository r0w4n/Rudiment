//! Learning Paths domain/data layer (issue 165, stage 1 of 3 of #164; pool
//! view migration for issue #499).
//!
//! A web-independent, presentation-free data layer over the existing canonical
//! built-in catalogue and the locally saved performance history. It contains
//! no UI, no transport changes, no MIDI parsing and no second scoring engine:
//! gold stars are derived with the existing single scoring engine's
//! [`rudiment_core::performance_rating`] from saved [`SessionRecord`]s, and
//! exercise identity reuses the canonical built-in IDs already established by
//! the versioned catalogue manifest (issue 116/122).
//!
//! # Pathways are views over one pool
//!
//! A pathway no longer owns a private exercise list. Its [`PoolView`] selects
//! members from the shared, metadata-tagged catalogue with a [`SelectionRule`]
//! (source, weighted skill tags and an optional per-skill composite difficulty
//! range), orders them with an [`OrderingRule`] (curated order or per-skill
//! composite difficulty) and applies explicit [`PoolPin`]/[`PoolExclude`]
//! pedagogical exceptions. Stage grouping is a presentation concern layered on
//! the same ordered view. One exercise can therefore serve several pathways,
//! and its mastery is stored once per exercise and shared everywhere.
//!
//! The Foundations and PAS 40 pathways are migrated views. Their resolved
//! stage membership and order are pinned by golden tests to the sequences the
//! previous hand-maintained definitions produced, so migration is not
//! learner-visible.
//!
//! # Completion rule
//!
//! A step counts as complete only when the *best-ever saved performance
//! result* for its exercise earned exactly 3 gold stars. 0, 1 or 2 stars, or
//! never having attempted it, means incomplete. A weaker later performance can
//! never erase an earlier completion, because the maximum over history is
//! taken. White/mastery awards keep their existing semantics elsewhere in the
//! app and are not redefined here: three gold stars is the completion
//! threshold, exactly as the result view already displays them.
//!
//! # Storage and identity conventions (reused, not reinvented)
//!
//! Performance results live in IndexedDB via the existing bridge and are
//! loaded into the `history` signal in `main.rs` as [`SessionRecord`]s. A
//! record matches a built-in exercise when its `exercise_id` equals the
//! manifest's stable ID, or — for legacy records recorded before the
//! canonical identity unification (issue 122) and for personal imports of the
//! same catalogued asset — when its content hash matches the catalogued asset
//! hash (including the paradiddle legacy-hash alias used by
//! `exercise_hash_matches`). Only records recorded under the current scoring
//! version count, mirroring the existing high-score convention: star
//! semantics are version-scoped, so scores from retired scoring versions
//! (which are not comparable) are deliberately excluded.
//!
//! # Deterministic fallbacks
//!
//! - Unknown or retired exercise IDs in a view are dropped when steps are
//!   resolved, never invented or renamed. Tests pin every committed ID against
//!   the current manifest so accidental drift fails the build.
//! - Repeated exercise IDs inside one view resolve to their first occurrence
//!   only; committed views are validated to contain no duplicates.
//! - Missing, empty or corrupt records contribute nothing (0 stars); an
//!   unknown path ID yields `None` from every selector.
//! - PAS stage membership is grouped from the authoritative manifest instead
//!   of a duplicated 40-ID list, so the learning sequence can never drift from
//!   the library.

use rudiment_core::SCORING_VERSION;
use rudiment_core::difficulty::DifficultyFeature;
use rudiment_core::metadata::{
    Equipment, EquipmentFallback, EquipmentProfile, SkillTag, WeightedSkillTag,
};

use crate::{BuiltinRudiment, Difficulty, SessionRecord, builtin_catalogue, exercise_hash_matches};

/// A declarative, versioned learning path.
///
/// `id` is stable across releases and is the handle stage 2 (navigation UI)
/// stores and passes around. Stage ordering is the display order; step
/// ordering is the recommended practice order.
pub struct LearningPathDefinition {
    pub id: &'static str,
    pub title: &'static str,
    pub description: &'static str,
    /// The metadata view over the shared exercise pool.
    pub view: PoolView,
    /// Presentation grouping applied to the ordered view.
    pub stages: Vec<LearningStageDefinition>,
}

/// A pathway expressed as a view over the shared exercise pool.
#[derive(Debug, Clone, PartialEq)]
pub struct PoolView {
    /// Which pool entries the view selects.
    pub selection: SelectionRule,
    /// How selected entries are ordered.
    pub ordering: OrderingRule,
    /// Explicit pedagogical inclusions (they may add entries the rule did not
    /// select, but never resurrect an excluded one).
    pub pins: Vec<PoolPin>,
    /// Explicit pedagogical exclusions. Exclusion always wins.
    pub excludes: Vec<PoolExclude>,
    /// Curated sequence used by [`OrderingRule::Curated`] and as the
    /// final ranking input for composite ordering. It orders the view; it does
    /// not decide membership.
    pub curated_order: Vec<&'static str>,
}

/// Restriction of the pool to a subset of its metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelectionRule {
    pub source: PoolSource,
    /// A candidate must train every listed skill at least at the given weight.
    pub skill_tags: Vec<WeightedSkillTag>,
    /// Optional inclusive range on one skill's composite difficulty.
    pub difficulty: Option<CompositeRange>,
}

impl SelectionRule {
    /// The whole pool.
    pub const fn all() -> Self {
        Self {
            source: PoolSource::Any,
            skill_tags: Vec::new(),
            difficulty: None,
        }
    }

    /// Only the PAS rudiments.
    pub const fn pas() -> Self {
        Self {
            source: PoolSource::Pas,
            skill_tags: Vec::new(),
            difficulty: None,
        }
    }

    /// Only the non-PAS fundamentals, routines and startup paradiddle.
    pub const fn non_pas() -> Self {
        Self {
            source: PoolSource::NonPas,
            skill_tags: Vec::new(),
            difficulty: None,
        }
    }

    /// Require one skill area at a minimum weight.
    pub fn requiring(mut self, skill: WeightedSkillTag) -> Self {
        self.skill_tags.push(skill);
        self
    }

    /// Restrict to an inclusive composite difficulty range.
    pub const fn with_difficulty(mut self, range: CompositeRange) -> Self {
        self.difficulty = Some(range);
        self
    }

    fn matches(&self, entry: &BuiltinRudiment) -> bool {
        let source_matches = match self.source {
            PoolSource::Any => true,
            PoolSource::Pas => entry.pas_number.is_some(),
            PoolSource::NonPas => entry.pas_number.is_none(),
        };
        source_matches
            && self.skill_tags.iter().all(|required| {
                entry
                    .metadata
                    .skill_weight(required.tag)
                    .is_some_and(|weight| weight >= required.weight)
            })
            && self.difficulty.as_ref().is_none_or(|range| {
                entry
                    .metadata
                    .difficulty
                    .as_ref()
                    .map(|profile| profile.composite(range.skill).score)
                    .is_some_and(|score| score >= range.min && score <= range.max)
            })
    }
}

/// Part of the pool a view may select from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PoolSource {
    Any,
    /// Entries carrying an official PAS number.
    Pas,
    /// Everything else: fundamentals, routines and the startup paradiddle.
    NonPas,
}

/// An inclusive range on one skill's composite difficulty (0-100).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CompositeRange {
    pub skill: SkillTag,
    pub min: u8,
    pub max: u8,
}

impl CompositeRange {
    pub const fn new(skill: SkillTag, min: u8, max: u8) -> Self {
        Self { skill, min, max }
    }
}

/// How a view's selected entries are ordered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OrderingRule {
    /// Curated sequence, falling back to the library display order.
    Curated,
    /// Easiest per-skill composite first, curated order as the tie-break.
    Composite(SkillTag),
}

/// An explicit pedagogical inclusion.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PoolPin {
    pub exercise_id: &'static str,
    pub reason: &'static str,
}

/// An explicit pedagogical exclusion. Exclusion always wins over selection
/// and pins.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PoolExclude {
    pub exercise_id: &'static str,
    pub reason: &'static str,
}

/// One named stage (group) of a path, in practice order.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LearningStageDefinition {
    pub id: &'static str,
    pub title: &'static str,
    /// How this stage claims steps from the ordered view.
    pub selector: StageSelector,
    /// Skill the stage focuses on, used for difficulty presentation.
    pub focus_skill: Option<SkillTag>,
    /// Why this stage intentionally departs from the derived difficulty order
    /// of its focus skill. The hand band stays authoritative for the library;
    /// the composite is explanatory, so a disagreement is recorded, never
    /// silently re-banded.
    pub focus_exception: Option<&'static str>,
}

/// How a stage claims its share of the ordered view.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum StageSelector {
    /// The next `count` steps (`None` takes the remainder).
    Take(Option<usize>),
    /// Every step whose catalogue hand band equals this.
    HandBand(Difficulty),
    /// Every step whose computed difficulty features satisfy all bounds.
    ///
    /// This groups by musical content (offbeat onsets, omitted downbeats,
    /// displaced accents, ...) instead of by position, which keeps a stage's
    /// membership aligned with its title even when the composite order does
    /// not follow those categories. Entries without a stored difficulty
    /// profile never match. Empty bounds match every profiled entry and are
    /// rejected by [`validate_pathway`], as are non-finite or inverted bounds.
    Features(&'static [FeatureBound]),
}

/// One inclusive bound on a computed difficulty feature, used by
/// [`StageSelector::Features`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FeatureBound {
    pub feature: DifficultyFeature,
    pub min: Option<f64>,
    pub max: Option<f64>,
}

impl FeatureBound {
    /// Match values greater than or equal to `min`.
    pub const fn at_least(feature: DifficultyFeature, min: f64) -> Self {
        Self {
            feature,
            min: Some(min),
            max: None,
        }
    }

    /// Match values less than or equal to `max`.
    pub const fn at_most(feature: DifficultyFeature, max: f64) -> Self {
        Self {
            feature,
            min: None,
            max: Some(max),
        }
    }

    fn matches(self, entry: &BuiltinRudiment) -> bool {
        entry.metadata.difficulty.as_ref().is_some_and(|profile| {
            let value = profile.features.value(self.feature);
            self.min.is_none_or(|min| value >= min) && self.max.is_none_or(|max| value <= max)
        })
    }
}

/// Whether a feature-bound list is a meaningful selector: at least one bound,
/// each bound constrains something, all values are finite and no minimum is
/// above its maximum.
fn valid_feature_bounds(bounds: &[FeatureBound]) -> bool {
    !bounds.is_empty()
        && bounds.iter().all(|bound| {
            let constrains = bound.min.is_some() || bound.max.is_some();
            let finite =
                bound.min.is_none_or(f64::is_finite) && bound.max.is_none_or(f64::is_finite);
            let ordered = match (bound.min, bound.max) {
                (Some(min), Some(max)) => min <= max,
                _ => true,
            };
            constrains && finite && ordered
        })
}

/// A resolved, catalogue-backed step of a path in overall path order.
#[derive(Debug, Clone, PartialEq)]
pub struct PathStep {
    pub path_id: &'static str,
    pub stage_id: &'static str,
    /// Zero-based stage index within the path.
    pub stage_index: usize,
    /// Zero-based position across the whole path.
    pub position: usize,
    pub exercise_id: &'static str,
    /// Official PAS number when the step is a PAS rudiment.
    pub pas_number: Option<u32>,
}

/// Best-ever star state of one step (0–3 gold stars; 3 means complete).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepStatus {
    /// No scored performance has ever been saved for this exercise.
    Unattempted,
    /// Attempted, but the best-ever result earned fewer than 3 gold stars.
    Attempted { best_stars: u8 },
    /// The best-ever saved result earned exactly 3 gold stars.
    Completed,
}

/// Aggregate progress of one path over the locally saved history.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PathProgress {
    /// Steps whose best-ever result earned exactly 3 gold stars.
    pub completed_steps: usize,
    /// Resolved steps in the path (unknown/retired IDs excluded).
    pub total_steps: usize,
    /// `100 * completed / total`, or 0 for an (unexpectedly) empty path.
    pub percent: f64,
}

/// Mastery aggregation for one skill area across the shared pool.
///
/// It is derived from the same per-exercise best-ever mastery every pathway
/// uses, so completing an exercise once counts in every pathway and in every
/// skill the exercise trains.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SkillMastery {
    pub skill: SkillTag,
    /// Pool exercises training this skill.
    pub exercises: usize,
    /// Of those, exercises whose best-ever result earned 3 gold stars.
    pub completed: usize,
    /// Weighted completion percentage (by each exercise's skill weight).
    pub percent: f64,
}

/// A pathway definition that is structurally inconsistent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PathwayError {
    UnknownCuratedExercise {
        path_id: &'static str,
        exercise_id: &'static str,
    },
    DuplicateCuratedExercise {
        path_id: &'static str,
        exercise_id: &'static str,
    },
    CuratedExerciseNotSelected {
        path_id: &'static str,
        exercise_id: &'static str,
    },
    UnknownPinnedExercise {
        path_id: &'static str,
        exercise_id: &'static str,
    },
    UnknownExcludedExercise {
        path_id: &'static str,
        exercise_id: &'static str,
    },
    ConflictingOverride {
        path_id: &'static str,
        exercise_id: &'static str,
    },
    DuplicatePin {
        path_id: &'static str,
        exercise_id: &'static str,
    },
    DuplicateExclude {
        path_id: &'static str,
        exercise_id: &'static str,
    },
    EmptyReason {
        path_id: &'static str,
        exercise_id: &'static str,
    },
    DuplicateStageId {
        path_id: &'static str,
        stage_id: &'static str,
    },
    EmptyStageException {
        path_id: &'static str,
        stage_id: &'static str,
    },
    /// A `Features` stage selector with empty bounds, a bound that constrains
    /// nothing, a non-finite value, or a minimum above its maximum.
    InvalidStageFeatureBounds {
        path_id: &'static str,
        stage_id: &'static str,
    },
    UngroupedExercise {
        path_id: &'static str,
        exercise_id: &'static str,
    },
}

const FOUNDATIONS_ID: &str = "foundations";
const PAS_ID: &str = "pas-40";
const SYNCOPATION_ID: &str = "syncopation";
const LIMB_INDEPENDENCE_ID: &str = "limb-independence";
const GROOVE_ID: &str = "groove";

/// Every equipment variant. Used by the default selectors, which do not gate
/// on a particular setup; callers that know the learner's setup pass their own
/// availability list instead.
pub const ALL_EQUIPMENT: [Equipment; 11] = [
    Equipment::PracticePad,
    Equipment::SnareDrum,
    Equipment::DrumKit,
    Equipment::BassDrum,
    Equipment::BassDrumPedal,
    Equipment::HiHat,
    Equipment::HiHatPedal,
    Equipment::RideCymbal,
    Equipment::CrashCymbal,
    Equipment::Tom,
    Equipment::Metronome,
];

/// The curated Foundations sequence, preserved exactly from the previous
/// hand-maintained definition so the migration is not learner-visible.
const FOUNDATIONS_ORDER: [&str; 30] = [
    // Foundations stage.
    "f01_singles_quarters",
    "f02_singles_eighths",
    "f04_singles_sixteenths",
    "f05_doubles_eighths",
    "f06_doubles_sixteenths",
    "w09_singles_to_doubles",
    "f11_accent_displacement_eighths",
    "single-paradiddle",
    "w01_eight_on_a_hand",
    "f07_singles_kick_quarters",
    "f08_singles_kick_eighths",
    "f14_basic_groove_quarters",
    "f15_basic_groove_eighths",
    "w10_beginner_warmup",
    // Developing stage.
    "w03_beginner_subdivision_pyramid",
    "f03_singles_triplets",
    "f09_singles_kick_triplets",
    "f10_singles_kick_sixteenths",
    "f12_accent_displacement_sixteenths",
    "f13_accent_ghost_control",
    "f16_basic_groove_moving_kick",
    "f17_groove_and_fill",
    "w02_hand_count_pyramid",
    "w06_beginner_coordination_pyramid",
    "w04_full_subdivision_pyramid",
    "w07_full_coordination_pyramid",
    "w11_intermediate_warmup",
    // Advanced stage.
    "w05_advanced_subdivision_pyramid",
    "w08_advanced_coordination_pyramid",
    "w12_advanced_warmup",
];

fn foundations_definition() -> LearningPathDefinition {
    LearningPathDefinition {
        id: FOUNDATIONS_ID,
        title: "Foundations → Advanced",
        description: "A curated progression through every fundamentals, groove and routine \
             exercise, from first singles to the advanced capstones.",
        view: PoolView {
            // Membership is every non-PAS pool entry; the curated order only
            // decides the pedagogical sequence inside that view.
            selection: SelectionRule::non_pas(),
            ordering: OrderingRule::Curated,
            pins: Vec::new(),
            excludes: Vec::new(),
            curated_order: FOUNDATIONS_ORDER.to_vec(),
        },
        stages: vec![
            LearningStageDefinition {
                id: "foundations-beginner",
                title: "Foundations",
                selector: StageSelector::Take(Some(14)),
                focus_skill: Some(SkillTag::Rudiments),
                focus_exception: None,
            },
            LearningStageDefinition {
                id: "foundations-intermediate",
                title: "Developing",
                selector: StageSelector::Take(Some(13)),
                focus_skill: Some(SkillTag::Reading),
                focus_exception: None,
            },
            LearningStageDefinition {
                id: "foundations-advanced",
                title: "Advanced",
                selector: StageSelector::Take(None),
                focus_skill: Some(SkillTag::LimbIndependence),
                focus_exception: None,
            },
        ],
    }
}

fn pas_definition() -> LearningPathDefinition {
    LearningPathDefinition {
        id: PAS_ID,
        title: "PAS 40",
        description: "All 40 PAS rudiments in the Vic Firth/John Wooton learning sequence \
             supplied with the catalogue.",
        view: PoolView {
            selection: SelectionRule::pas(),
            ordering: OrderingRule::Curated,
            pins: Vec::new(),
            excludes: Vec::new(),
            // Empty: the pool's library order already follows the manifest's
            // `pas_learning_order`, so no ID list is duplicated here.
            curated_order: Vec::new(),
        },
        stages: vec![
            LearningStageDefinition {
                id: "pas-beginner",
                title: "Beginner",
                selector: StageSelector::HandBand(Difficulty::Beginner),
                focus_skill: Some(SkillTag::Rudiments),
                focus_exception: None,
            },
            LearningStageDefinition {
                id: "pas-intermediate",
                title: "Intermediate",
                selector: StageSelector::HandBand(Difficulty::Intermediate),
                focus_skill: Some(SkillTag::Rudiments),
                // The hand band stays authoritative. The rudiments composite
                // dips slightly for the intermediate PAS rolls; the
                // disagreement is already recorded in
                // `docs/difficulty-calibration.md` for review.
                focus_exception: Some(
                    "Hand band is authoritative; PAS roll composites disagree (see difficulty-calibration.md).",
                ),
            },
            LearningStageDefinition {
                id: "pas-advanced",
                title: "Advanced",
                selector: StageSelector::HandBand(Difficulty::Advanced),
                focus_skill: Some(SkillTag::Rudiments),
                focus_exception: None,
            },
        ],
    }
}

/// Content bounds for the Syncopation entry stage: mixed on-beat/offbeat
/// reading (at least half the onsets offbeat, but never all of them, so the
/// on-beat pulse stays present as the anchor), two-hand snare content, no
/// rests, no displaced accents and no deep subdivision yet.
static SYNCOPATION_OFFBEAT_BOUNDS: [FeatureBound; 6] = [
    FeatureBound::at_least(DifficultyFeature::OffbeatOnsetShare, 0.5),
    FeatureBound::at_most(DifficultyFeature::OffbeatOnsetShare, 0.8),
    FeatureBound::at_most(DifficultyFeature::OmittedDownbeatShare, 0.0),
    FeatureBound::at_most(DifficultyFeature::DisplacedAccentShare, 0.0),
    FeatureBound::at_most(DifficultyFeature::LimbCount, 2.0),
    FeatureBound::at_most(DifficultyFeature::SubdivisionDepth, 4.0),
];

/// Content bounds for the Syncopation rests stage: at least half of the bars
/// omit the downbeat (a rest or a tie across it), read on two hands without
/// displaced accents. Deeper sixteenth-note material is left to stage four.
static SYNCOPATION_REST_BOUNDS: [FeatureBound; 4] = [
    FeatureBound::at_least(DifficultyFeature::OmittedDownbeatShare, 0.5),
    FeatureBound::at_most(DifficultyFeature::SubdivisionDepth, 4.0),
    FeatureBound::at_most(DifficultyFeature::DisplacedAccentShare, 0.0),
    FeatureBound::at_most(DifficultyFeature::LimbCount, 2.0),
];

/// Content bounds for the Syncopation displacement stage: accents moved off
/// the beat on two hands, with the downbeat still present.
static SYNCOPATION_DISPLACEMENT_BOUNDS: [FeatureBound; 3] = [
    FeatureBound::at_least(DifficultyFeature::DisplacedAccentShare, 0.5),
    FeatureBound::at_most(DifficultyFeature::OmittedDownbeatShare, 0.0),
    FeatureBound::at_most(DifficultyFeature::LimbCount, 2.0),
];

/// Content bounds for the sixteenth-placement stage: two-hand material at a
/// sixteenth-note or deeper subdivision, which is where syncopated sixteenth
/// cells, rolls and drag figures live.
static SYNCOPATION_SIXTEENTH_BOUNDS: [FeatureBound; 2] = [
    FeatureBound::at_least(DifficultyFeature::SubdivisionDepth, 6.0),
    FeatureBound::at_most(DifficultyFeature::LimbCount, 2.0),
];

/// Content bounds for the mixed/displaced phrase stage: the remaining two-hand
/// phrases that combine omitted downbeats with displaced accents (flams,
/// ratamacues, drags).
static SYNCOPATION_MIXED_BOUNDS: [FeatureBound; 2] = [
    FeatureBound::at_least(DifficultyFeature::OmittedDownbeatShare, 0.5),
    FeatureBound::at_most(DifficultyFeature::LimbCount, 2.0),
];

/// Content bounds for the kit-transfer stage: exercises that add a third or
/// fourth limb, so the syncopated reading is applied across the kit rather
/// than isolated on the snare.
static SYNCOPATION_KIT_BOUNDS: [FeatureBound; 1] =
    [FeatureBound::at_least(DifficultyFeature::LimbCount, 3.0)];

/// The Syncopation pathway (issue #473 stages 1-3, issue #474 stages 4-6).
///
/// It is a metadata view, not a private exercise list: membership comes from
/// the shared pool's weighted `syncopation` tag, order from that skill's
/// composite difficulty, and only the pedagogical exceptions are explicit.
/// Stages are grouped by content (offbeat onsets, omitted downbeats, displaced
/// accents, sixteenth placements, mixed/displaced phrases, kit transfer)
/// rather than by position, so each stage's title matches what it teaches.
///
/// The entry stage keeps the issue's on-beat entry point as the pulse anchor:
/// it requires a mixed onset share (at least half offbeat, never all), because
/// outside the groove fundamentals the non-PAS syncopation pool has no purely
/// on-beat entry. That gap is recorded here rather than claimed as covered.
/// The non-PAS pool also has no rest-bearing entry, so PAS rudiments are
/// pinned for the rests stage; one exercise may serve several pathways and
/// mastery stays shared with PAS 40 and Foundations.
///
/// Stages four to six extend the same view instead of introducing a second
/// content list: sixteenth-note placements, the remaining mixed/displaced
/// phrases, and finally transfer to kit voices (the groove fundamentals and
/// kit warm-ups that add limbs). The kit stage deliberately records a
/// composite exception, because limb coordination rises while the
/// snare-centric syncopation composite falls.
fn syncopation_definition() -> LearningPathDefinition {
    LearningPathDefinition {
        id: SYNCOPATION_ID,
        title: "Syncopation",
        description: "Offbeat onsets, rests and ties, then accent displacement against a \
             steady pulse, ordered by the syncopation difficulty composite.",
        view: PoolView {
            selection: SelectionRule::non_pas()
                .requiring(WeightedSkillTag::new(SkillTag::Syncopation, 20)),
            ordering: OrderingRule::Composite(SkillTag::Syncopation),
            pins: vec![
                PoolPin {
                    exercise_id: "pas16_single_paradiddle",
                    reason: "Accented paradiddle sticking over a mostly-offbeat subdivision; shared with PAS 40.",
                },
                PoolPin {
                    exercise_id: "pas22_flam_tap",
                    reason: "Primary flam strokes fall off the downbeat, supplying the omitted-downbeat reading the non-PAS pool lacks; shared with PAS 40.",
                },
                PoolPin {
                    exercise_id: "pas35_single_dragadiddle",
                    reason: "Dragadiddle places drags inside an offbeat pattern against a steady pulse; shared with PAS 40.",
                },
                PoolPin {
                    exercise_id: "pas38_single_ratamacue",
                    reason: "Ratamacue phrasing omits downbeats, extending the rests and ties stage beyond the flam content; shared with PAS 40.",
                },
                PoolPin {
                    exercise_id: "pas32_single_drag_tap",
                    reason: "Drag-tap places the principal stroke off the downbeat, giving a compact rest-reading entry; shared with PAS 40.",
                },
                PoolPin {
                    exercise_id: "pas34_lesson_25",
                    reason: "Lesson 25 combines an omitted downbeat with a sixteenth-note drag cell; shared with PAS 40.",
                },
                PoolPin {
                    exercise_id: "pas07_five_stroke_roll",
                    reason: "Five-stroke roll closes on an offbeat sixteenth, a sixteenth-placement figure; shared with PAS 40.",
                },
                PoolPin {
                    exercise_id: "pas09_seven_stroke_roll",
                    reason: "Seven-stroke roll spreads a longer run across sixteenth placements; shared with PAS 40.",
                },
                PoolPin {
                    exercise_id: "pas12_eleven_stroke_roll",
                    reason: "Eleven-stroke roll sustains sixteenth-note placement over a longer phrase; shared with PAS 40.",
                },
                PoolPin {
                    exercise_id: "pas13_thirteen_stroke_roll",
                    reason: "Thirteen-stroke roll extends the sixteenth-placement run; shared with PAS 40.",
                },
                PoolPin {
                    exercise_id: "pas14_fifteen_stroke_roll",
                    reason: "Fifteen-stroke roll is the longest sixteenth-placement roll in the pool; shared with PAS 40.",
                },
                PoolPin {
                    exercise_id: "pas28_swiss_army_triplet",
                    reason: "Swiss army triplet mixes a flam with a displaced triplet inside sixteenth material; shared with PAS 40.",
                },
                PoolPin {
                    exercise_id: "pas39_double_ratamacue",
                    reason: "Double ratamacue combines displaced drags with omitted downbeats; shared with PAS 40.",
                },
                PoolPin {
                    exercise_id: "pas23_flamacue",
                    reason: "Flamacue mixes rests, flams and displaced accents in one phrase; shared with PAS 40.",
                },
                PoolPin {
                    exercise_id: "pas24_flam_paradiddle",
                    reason: "Flam paradiddle displaces the accent across a rest-bearing phrase; shared with PAS 40.",
                },
                PoolPin {
                    exercise_id: "pas25_single_flammed_mill",
                    reason: "Single flammed mill combines flams with a displaced accent; shared with PAS 40.",
                },
                PoolPin {
                    exercise_id: "pas27_pataflafla",
                    reason: "Pataflafla is a displaced flam phrase with omitted downbeats; shared with PAS 40.",
                },
                PoolPin {
                    exercise_id: "pas26_flam_paradiddle_diddle",
                    reason: "Flam paradiddle-diddle bridges flam phrasing with a partially displaced accent; shared with PAS 40.",
                },
                PoolPin {
                    exercise_id: "pas29_inverted_flam_tap",
                    reason: "Inverted flam tap places the flam off the beat inside a rest-bearing phrase; shared with PAS 40.",
                },
            ],
            excludes: Vec::new(),
            curated_order: Vec::new(),
        },
        stages: vec![
            LearningStageDefinition {
                id: "syncopation-offbeats",
                title: "Offbeat onsets",
                // Mixed on-beat/offbeat reading with no rests or displaced
                // accents yet: the on-beat pulse is still present as the
                // anchor while offbeats are introduced.
                selector: StageSelector::Features(&SYNCOPATION_OFFBEAT_BOUNDS),
                focus_skill: Some(SkillTag::Syncopation),
                focus_exception: None,
            },
            LearningStageDefinition {
                id: "syncopation-rests",
                title: "Rests and ties",
                // Omitted downbeats are the measurable rest content; the
                // pinned PAS entries are the pool exercises that carry it.
                selector: StageSelector::Features(&SYNCOPATION_REST_BOUNDS),
                focus_skill: Some(SkillTag::Syncopation),
                focus_exception: None,
            },
            LearningStageDefinition {
                id: "syncopation-displacement",
                title: "Accent displacement",
                selector: StageSelector::Features(&SYNCOPATION_DISPLACEMENT_BOUNDS),
                focus_skill: Some(SkillTag::Syncopation),
                focus_exception: Some(
                    "Stage three returns to two-hand accent displacement fundamentals after the rest-bearing PAS rudiments in stage two; their composite is higher, but this is the intended next reading skill.",
                ),
            },
            LearningStageDefinition {
                id: "syncopation-sixteenths",
                title: "Sixteenth placements",
                // Sixteenth-note cells, rolls and drag figures on two hands.
                selector: StageSelector::Features(&SYNCOPATION_SIXTEENTH_BOUNDS),
                focus_skill: Some(SkillTag::Syncopation),
                focus_exception: None,
            },
            LearningStageDefinition {
                id: "syncopation-mixed-phrases",
                title: "Mixed and displaced phrases",
                // Flam, ratamacue and drag phrases that combine omitted
                // downbeats with displaced accents.
                selector: StageSelector::Features(&SYNCOPATION_MIXED_BOUNDS),
                focus_skill: Some(SkillTag::Syncopation),
                focus_exception: Some(
                    "Mixed flam and ratamacue phrases raise the syncopation composite but lower the all-skill calibration mean versus the preceding roll stage; the pathway focuses on syncopation, not on every skill at once.",
                ),
            },
            LearningStageDefinition {
                id: "syncopation-kit-voices",
                title: "Transfer to kit voices",
                // The syncopated reading applied across three or four limbs:
                // groove fundamentals and kit warm-ups, reusing existing IDs.
                selector: StageSelector::Features(&SYNCOPATION_KIT_BOUNDS),
                focus_skill: Some(SkillTag::Syncopation),
                focus_exception: Some(
                    "Kit transfer raises limb coordination while the snare-centric syncopation composite falls; the groove voices are reused for musical application, not scored as harder snare reading.",
                ),
            },
        ],
    }
}

/// Content bounds for the limb-independence ostinato stage: on-beat-dominant
/// material where the foot ostinato lands together with the hand line, read on
/// at most three limbs at a shallow subdivision. The simultaneous-hit bound is
/// what makes it an ostinato stage rather than a free reading exercise; the
/// subdivision bound keeps the denser coordination pyramids in later stages.
static LIMB_INDEPENDENCE_OSTINATO_BOUNDS: [FeatureBound; 4] = [
    FeatureBound::at_most(DifficultyFeature::OffbeatOnsetShare, 0.4),
    FeatureBound::at_least(DifficultyFeature::SimultaneousHitShare, 0.5),
    FeatureBound::at_most(DifficultyFeature::LimbCount, 3.0),
    FeatureBound::at_most(DifficultyFeature::SubdivisionDepth, 2.0),
];

/// Content bounds for the limb-independence reading stage: the reading line
/// moves off the beat while the same three-limb setup is kept. The simultaneous
/// floor keeps a coupled anchor in this stage; fully alternating limbs are the
/// next stage. Deeper four-limb coordination belongs to later stages.
static LIMB_INDEPENDENCE_READING_BOUNDS: [FeatureBound; 3] = [
    FeatureBound::at_least(DifficultyFeature::OffbeatOnsetShare, 0.5),
    FeatureBound::at_least(DifficultyFeature::SimultaneousHitShare, 0.3),
    FeatureBound::at_most(DifficultyFeature::LimbCount, 3.0),
];

/// Content bounds for the limb-independence third-limb stage: the offbeat line
/// is played across three limbs with little simultaneous striking, so the
/// second and third limbs alternate independently instead of tracking an
/// anchor.
static LIMB_INDEPENDENCE_THIRD_LIMB_BOUNDS: [FeatureBound; 4] = [
    FeatureBound::at_least(DifficultyFeature::OffbeatOnsetShare, 0.4),
    FeatureBound::at_most(DifficultyFeature::SimultaneousHitShare, 0.3),
    FeatureBound::at_least(DifficultyFeature::LimbCount, 3.0),
    FeatureBound::at_most(DifficultyFeature::LimbCount, 3.0),
];

/// Content bounds for the limb-independence coordination-pyramid stage: the
/// sustained three-limb pyramids. Their phrase length and reading-line load
/// exceed the earlier warm-ups while a strong ostinato anchor (≥ 0.9) remains,
/// and a fourth limb is still reserved for the pedal stages.
static LIMB_INDEPENDENCE_PYRAMID_BOUNDS: [FeatureBound; 4] = [
    FeatureBound::at_least(DifficultyFeature::SubdivisionDepth, 4.0),
    FeatureBound::at_least(DifficultyFeature::LimbCount, 3.0),
    FeatureBound::at_most(DifficultyFeature::LimbCount, 3.0),
    FeatureBound::at_least(DifficultyFeature::OstinatoLoad, 0.9),
];

/// Content bounds for the limb-independence hi-hat-pedal stage: the fourth
/// limb joins as a pedal hi-hat while the hands and feet still strike together
/// often. Equipment requirements are pool metadata, not a pathway flag.
static LIMB_INDEPENDENCE_HI_HAT_PEDAL_BOUNDS: [FeatureBound; 3] = [
    FeatureBound::at_least(DifficultyFeature::LimbCount, 4.0),
    FeatureBound::at_least(DifficultyFeature::IndependentPatterns, 4.0),
    FeatureBound::at_least(DifficultyFeature::SimultaneousHitShare, 0.5),
];

/// Content bounds for the limb-independence advanced-ostinato stage: four
/// independent limbs with a strong repeating anchor and displaced accents, so
/// the ostinato survives while the reading line moves against it.
static LIMB_INDEPENDENCE_ADVANCED_OSTINATO_BOUNDS: [FeatureBound; 4] = [
    FeatureBound::at_least(DifficultyFeature::LimbCount, 4.0),
    FeatureBound::at_least(DifficultyFeature::IndependentPatterns, 4.0),
    FeatureBound::at_least(DifficultyFeature::OstinatoLoad, 0.9),
    FeatureBound::at_least(DifficultyFeature::DisplacedAccentShare, 0.5),
];

/// The Limb Independence pathway (issue #475 stages 1-2, issue #476 stages
/// 3-4, issue #477 stages 5-6).
///
/// It is a metadata view over the shared pool, not a private exercise list.
/// Membership is the pool's weighted `limb-independence` tag, ordering is that
/// skill's composite, and only pedagogical exceptions are explicit. Stages are
/// grouped by content:
///
/// 1. an on-beat foot ostinato under a hand line, where the limbs strike
///    together;
/// 2. the same setup with the reading line moving off the beat while a
///    simultaneous anchor remains;
/// 3. the offbeat line spread across three alternating limbs;
/// 4. the sustained three-limb coordination pyramids, with a stronger ostinato
///    anchor and a longer reading line;
/// 5. the fourth limb joining as a pedal hi-hat, still striking together;
/// 6. four independent limbs over a displaced, advanced ostinato.
///
/// Each stage adds one principal dimension: reading independence, then a third
/// alternating limb, then a sustained pyramid, then a pedal fourth limb, then
/// displacement over the advanced ostinato.
///
/// Groove fundamentals are excluded because they are musical application, not
/// preparatory drills.
///
/// Equipment requirements and their non-pedal fallback come from each
/// exercise's canonical metadata (`EquipmentProfile`), so stages five and six
/// gate on the learner's setup without a pathway-local flag.
///
/// `ostinato_load` and `reading_line_load` in each exercise's canonical
/// difficulty profile record the two structures separately, so a fixed anchor
/// and a moving reading line are distinguishable instead of collapsing into
/// one coordination score.
fn limb_independence_definition() -> LearningPathDefinition {
    LearningPathDefinition {
        id: LIMB_INDEPENDENCE_ID,
        title: "Limb Independence",
        description: "A fixed foot ostinato under a hand reading line, moving from a tracked \
             on-beat anchor to three alternating limbs and finally four independent patterns.",
        view: PoolView {
            selection: SelectionRule::non_pas()
                .requiring(WeightedSkillTag::new(SkillTag::LimbIndependence, 20)),
            ordering: OrderingRule::Composite(SkillTag::LimbIndependence),
            pins: Vec::new(),
            excludes: vec![
                PoolExclude {
                    exercise_id: "f14_basic_groove_quarters",
                    reason: "Groove application, not a preparatory limb-independence drill.",
                },
                PoolExclude {
                    exercise_id: "f15_basic_groove_eighths",
                    reason: "Groove application, not a preparatory limb-independence drill.",
                },
                PoolExclude {
                    exercise_id: "f16_basic_groove_moving_kick",
                    reason: "Groove application, not a preparatory limb-independence drill.",
                },
                PoolExclude {
                    exercise_id: "f17_groove_and_fill",
                    reason: "Groove application, not a preparatory limb-independence drill.",
                },
            ],
            curated_order: Vec::new(),
        },
        stages: vec![
            LearningStageDefinition {
                id: "limb-independence-ostinato",
                title: "On-beat ostinato",
                selector: StageSelector::Features(&LIMB_INDEPENDENCE_OSTINATO_BOUNDS),
                focus_skill: Some(SkillTag::LimbIndependence),
                focus_exception: None,
            },
            LearningStageDefinition {
                id: "limb-independence-reading",
                title: "Independent reading line",
                selector: StageSelector::Features(&LIMB_INDEPENDENCE_READING_BOUNDS),
                focus_skill: Some(SkillTag::LimbIndependence),
                focus_exception: Some(
                    "The reading line moves off the beat, so simultaneous hits fall even though limb independence rises; the composite therefore dips at the transfer from a tracked ostinato to an independent line.",
                ),
            },
            LearningStageDefinition {
                id: "limb-independence-third-limb",
                title: "Third alternating limb",
                selector: StageSelector::Features(&LIMB_INDEPENDENCE_THIRD_LIMB_BOUNDS),
                focus_skill: Some(SkillTag::LimbIndependence),
                focus_exception: Some(
                    "Little simultaneous striking remains once three limbs alternate independently, so the limb-independence composite dips even though the coordination demand rises; the composite weights simultaneous hits as difficulty.",
                ),
            },
            LearningStageDefinition {
                id: "limb-independence-pyramid",
                title: "Coordination pyramids",
                selector: StageSelector::Features(&LIMB_INDEPENDENCE_PYRAMID_BOUNDS),
                focus_skill: Some(SkillTag::LimbIndependence),
                focus_exception: None,
            },
            LearningStageDefinition {
                id: "limb-independence-hi-hat-pedal",
                title: "Hi-hat pedal coordination",
                selector: StageSelector::Features(&LIMB_INDEPENDENCE_HI_HAT_PEDAL_BOUNDS),
                focus_skill: Some(SkillTag::LimbIndependence),
                focus_exception: None,
            },
            LearningStageDefinition {
                id: "limb-independence-advanced-ostinato",
                title: "Advanced ostinato",
                selector: StageSelector::Features(&LIMB_INDEPENDENCE_ADVANCED_OSTINATO_BOUNDS),
                focus_skill: Some(SkillTag::LimbIndependence),
                focus_exception: Some(
                    "The displaced reading line lowers simultaneous striking and the limb-independence composite versus the pedal-coordination stage, even though the independent ostinato is harder; the composite weights simultaneous hits as difficulty.",
                ),
            },
        ],
    }
}

/// Content bounds for the groove backbeat stage: the quarter-note hi-hat
/// foundation, where kick, snare and hat state the backbeat together. Eighth
/// subdivisions belong to the steady-hi-hat stage.
static GROOVE_BACKBEAT_BOUNDS: [FeatureBound; 2] = [
    FeatureBound::at_most(DifficultyFeature::SubdivisionDepth, 1.0),
    FeatureBound::at_least(DifficultyFeature::SimultaneousHitShare, 0.5),
];

/// Content bounds for the groove steady-hi-hat stage: a continuous eighth-note
/// hat while the kick stays on the beat. The offbeat bound keeps the moving-kick
/// exercises in the next stage; the limb bound keeps the four-limb capstones
/// later still.
static GROOVE_STEADY_HAT_BOUNDS: [FeatureBound; 3] = [
    FeatureBound::at_least(DifficultyFeature::SubdivisionDepth, 2.0),
    FeatureBound::at_most(DifficultyFeature::OffbeatOnsetShare, 0.35),
    FeatureBound::at_most(DifficultyFeature::LimbCount, 3.0),
];

/// Content bounds for the groove kick-placement stage: the kick leaves the
/// downbeat while the hat keeps moving, read across three limbs. Dynamic
/// accents are deliberately excluded here so this stage varies placement
/// only; accent and ghost contrast is the next stage's principal dimension.
static GROOVE_KICK_VARIATION_BOUNDS: [FeatureBound; 3] = [
    FeatureBound::at_least(DifficultyFeature::OffbeatOnsetShare, 0.35),
    FeatureBound::at_most(DifficultyFeature::AccentGhostContrast, 0.1),
    FeatureBound::at_least(DifficultyFeature::LimbCount, 3.0),
];

/// Content bounds for the groove dynamics stage: authored accent/ghost
/// contrast. This is the stage where MIDI velocity is assessed, and the
/// canonical difficulty vector records that position through
/// `accent-ghost-contrast` and `velocity-spread`.
static GROOVE_DYNAMICS_BOUNDS: [FeatureBound; 1] = [FeatureBound::at_least(
    DifficultyFeature::AccentGhostContrast,
    0.2,
)];

/// The Groove pathway (issue #478 stages 1-2, issue #479 stages 3-4).
///
/// Groove is musical application, not a preparatory drill: it consumes
/// prerequisites from the limb-independence and syncopation paths. It is a
/// metadata view over the shared pool, so one saved result completes an
/// exercise in Groove, Foundations and Syncopation alike. Membership is the
/// weighted `groove` tag, ordering is that skill's composite, and only
/// pedagogical exceptions are explicit. Stages are grouped by content, each
/// adding one principal dimension:
///
/// 1. the quarter-note backbeat foundation, where the limbs state the pulse
///    together;
/// 2. the steady eighth-note hi-hat while the kick stays on the beat;
/// 3. kick placement variation across three limbs, without dynamic accents;
/// 4. snare dynamics: accents and ghost notes, where velocity is assessed.
///
/// The accent/ghost control exercise keeps its rudiment/syncopation ownership
/// and gains a weighted `groove` tag rather than being duplicated under a new
/// ID; the advanced warm-up is reused as the four-limb accent capstone.
fn groove_definition() -> LearningPathDefinition {
    LearningPathDefinition {
        id: GROOVE_ID,
        title: "Groove",
        description: "Backbeat foundation, steady hi-hat, kick placement and snare dynamics, \
             applied over the shared exercise pool.",
        view: PoolView {
            selection: SelectionRule::non_pas()
                .requiring(WeightedSkillTag::new(SkillTag::Groove, 20)),
            ordering: OrderingRule::Composite(SkillTag::Groove),
            pins: Vec::new(),
            excludes: Vec::new(),
            curated_order: Vec::new(),
        },
        stages: vec![
            LearningStageDefinition {
                id: "groove-backbeat",
                title: "Backbeat foundation",
                selector: StageSelector::Features(&GROOVE_BACKBEAT_BOUNDS),
                focus_skill: Some(SkillTag::Groove),
                focus_exception: None,
            },
            LearningStageDefinition {
                id: "groove-steady-hat",
                title: "Steady hi-hat",
                selector: StageSelector::Features(&GROOVE_STEADY_HAT_BOUNDS),
                focus_skill: Some(SkillTag::Groove),
                focus_exception: None,
            },
            LearningStageDefinition {
                id: "groove-kick-variation",
                title: "Kick placement variation",
                selector: StageSelector::Features(&GROOVE_KICK_VARIATION_BOUNDS),
                focus_skill: Some(SkillTag::Groove),
                focus_exception: None,
            },
            LearningStageDefinition {
                id: "groove-dynamics",
                title: "Snare accents and ghost notes",
                selector: StageSelector::Features(&GROOVE_DYNAMICS_BOUNDS),
                focus_skill: Some(SkillTag::Groove),
                focus_exception: None,
            },
        ],
    }
}

/// Every committed learning path, in stable definition order.
pub fn learning_paths() -> &'static [LearningPathDefinition] {
    static PATHS: std::sync::OnceLock<Vec<LearningPathDefinition>> = std::sync::OnceLock::new();
    PATHS.get_or_init(|| {
        vec![
            foundations_definition(),
            pas_definition(),
            syncopation_definition(),
            limb_independence_definition(),
            groove_definition(),
        ]
    })
}

/// A committed path by its stable ID.
pub fn path(path_id: &str) -> Option<&'static LearningPathDefinition> {
    learning_paths()
        .iter()
        .find(|candidate| candidate.id == path_id)
}

/// The catalogue entry backing a canonical built-in exercise ID.
pub fn catalogue_entry(exercise_id: &str) -> Option<&'static BuiltinRudiment> {
    builtin_catalogue()
        .iter()
        .find(|entry| entry.id == exercise_id)
}

fn curated_rank(view: &PoolView, exercise_id: &str) -> (u8, usize) {
    match view
        .curated_order
        .iter()
        .position(|candidate| *candidate == exercise_id)
    {
        Some(rank) => (0, rank),
        None => (1, 0),
    }
}

fn composite_key(entry: &BuiltinRudiment, skill: SkillTag) -> (u8, u8) {
    match &entry.metadata.difficulty {
        Some(profile) => (0, profile.composite(skill).score),
        // Missing difficulty sorts last instead of pretending to be easiest.
        None => (1, 0),
    }
}

/// Resolve the view's members in display order.
fn view_entries(view: &PoolView) -> Vec<&'static BuiltinRudiment> {
    let mut entries: Vec<&'static BuiltinRudiment> = builtin_catalogue()
        .iter()
        .filter(|entry| view.selection.matches(entry))
        .collect();

    // Pins are explicit inclusions: they may add an entry the rule did not
    // select, but a later exclusion still removes it.
    for pin in &view.pins {
        if let Some(entry) = catalogue_entry(pin.exercise_id)
            && !entries.iter().any(|candidate| candidate.id == entry.id)
        {
            entries.push(entry);
        }
    }

    // Exclusion always wins, including over a pin.
    entries.retain(|entry| {
        !view
            .excludes
            .iter()
            .any(|excluded| excluded.exercise_id == entry.id)
    });

    entries.sort_by(|left, right| {
        let primary = match view.ordering {
            OrderingRule::Curated => std::cmp::Ordering::Equal,
            OrderingRule::Composite(skill) => {
                composite_key(left, skill).cmp(&composite_key(right, skill))
            }
        };
        primary
            .then_with(|| curated_rank(view, &left.id).cmp(&curated_rank(view, &right.id)))
            .then_with(|| {
                crate::library_display_order(left).cmp(&crate::library_display_order(right))
            })
            .then_with(|| left.id.cmp(&right.id))
    });
    entries
}

/// Assign each ordered entry to a stage. Returns the stage index per entry
/// plus any entries no stage claimed.
fn assign_stage_indices(
    entries: &[&BuiltinRudiment],
    stages: &[LearningStageDefinition],
) -> (Vec<usize>, Vec<usize>) {
    const UNASSIGNED: usize = usize::MAX;
    let mut assigned = vec![UNASSIGNED; entries.len()];
    let mut remaining: Vec<usize> = (0..entries.len()).collect();
    for (stage_index, stage) in stages.iter().enumerate() {
        match stage.selector {
            StageSelector::Take(Some(count)) => {
                let count = count.min(remaining.len());
                let taken: Vec<usize> = remaining.drain(..count).collect();
                for index in taken {
                    assigned[index] = stage_index;
                }
            }
            StageSelector::Take(None) => {
                for index in remaining.drain(..) {
                    assigned[index] = stage_index;
                }
            }
            StageSelector::HandBand(band) => {
                let mut keep = Vec::new();
                for index in remaining.drain(..) {
                    if entries[index].difficulty == band {
                        assigned[index] = stage_index;
                    } else {
                        keep.push(index);
                    }
                }
                remaining = keep;
            }
            StageSelector::Features(bounds) => {
                let mut keep = Vec::new();
                for index in remaining.drain(..) {
                    if bounds.iter().all(|bound| bound.matches(entries[index])) {
                        assigned[index] = stage_index;
                    } else {
                        keep.push(index);
                    }
                }
                remaining = keep;
            }
        }
    }
    let ungrouped = remaining;
    // Deterministic fallback for malformed definitions: the last stage owns
    // leftovers. `validate_pathways` reports them so committed views stay
    // clean.
    if let Some(last) = stages.len().checked_sub(1) {
        for index in &ungrouped {
            assigned[*index] = last;
        }
    }
    (assigned, ungrouped)
}

fn steps_of(definition: &LearningPathDefinition) -> Vec<PathStep> {
    let entries = view_entries(&definition.view);
    let (stage_indices, _) = assign_stage_indices(&entries, &definition.stages);
    let mut ordered: Vec<(usize, usize, &'static BuiltinRudiment)> = entries
        .iter()
        .enumerate()
        .filter(|(sequence, _)| stage_indices[*sequence] != usize::MAX)
        .map(|(sequence, entry)| (stage_indices[sequence], sequence, *entry))
        .collect();
    // Stage grouping is authoritative for display order, exactly as the
    // previous stage-grouped definitions were.
    ordered.sort_by_key(|(stage_index, sequence, _)| (*stage_index, *sequence));
    ordered
        .into_iter()
        .enumerate()
        .map(|(position, (stage_index, _, entry))| PathStep {
            path_id: definition.id,
            stage_id: definition.stages[stage_index].id,
            stage_index,
            position,
            exercise_id: entry.id.as_str(),
            pas_number: entry.pas_number,
        })
        .collect()
}

/// Resolves a path definition into ordered, catalogue-backed steps.
///
/// Unknown or retired IDs are dropped and repeats collapse to their first
/// occurrence, both deterministically; committed definitions are pinned by
/// tests so neither fallback should ever engage for the shipped manifest.
pub fn path_steps(path_id: &str) -> Option<Vec<PathStep>> {
    path(path_id).map(steps_of)
}

/// Steps playable with the supplied equipment.
///
/// An exercise is playable when every required item is available, or when its
/// documented fallback is fully available instead.
pub fn path_steps_with_equipment(path_id: &str, available: &[Equipment]) -> Option<Vec<PathStep>> {
    let definition = path(path_id)?;
    let mut steps = steps_of(definition);
    steps.retain(|step| {
        catalogue_entry(step.exercise_id)
            .is_some_and(|entry| equipment_satisfied(&entry.metadata.equipment, available))
    });
    for (position, step) in steps.iter_mut().enumerate() {
        step.position = position;
    }
    Some(steps)
}

/// Whether an equipment profile can be used with the available setup.
pub fn equipment_satisfied(profile: &EquipmentProfile, available: &[Equipment]) -> bool {
    let has_all = |items: &[Equipment]| items.iter().all(|item| available.contains(item));
    has_all(&profile.required)
        || profile
            .fallback
            .as_ref()
            .is_some_and(|fallback| has_all(&fallback.equipment))
}

/// The fallback in use, if the required setup is unavailable but a documented
/// fallback is. `None` means the exercise is either fully equipped or not
/// playable at all.
pub fn equipment_fallback<'a>(
    profile: &'a EquipmentProfile,
    available: &[Equipment],
) -> Option<&'a EquipmentFallback> {
    if profile.required.iter().all(|item| available.contains(item)) {
        return None;
    }
    profile.fallback.as_ref().filter(|fallback| {
        fallback
            .equipment
            .iter()
            .all(|item| available.contains(item))
    })
}

/// Whether a saved session is eligible for a persistent best-ever rating.
///
/// Star and high-score semantics are scoring-version scoped, so only scored
/// performances under the current version count; retired versions are not
/// comparable. Shared by the path and best-achievement selectors so the rule
/// exists once.
pub fn eligible_for_best(session: &SessionRecord) -> bool {
    session.scoring_version == SCORING_VERSION && session.summary.score.is_some()
}

/// One logical exercise identity across saved sessions.
///
/// A non-empty content hash is authoritative (including the legacy paradiddle
/// alias handled by [`exercise_hash_matches`]); records without one fall back
/// to the stable exercise ID. Empty identities never match.
pub fn same_exercise(left: &SessionRecord, right: &SessionRecord) -> bool {
    if !left.exercise_hash.is_empty() && !right.exercise_hash.is_empty() {
        exercise_hash_matches(&left.exercise_hash, &right.exercise_hash)
    } else {
        !left.exercise_id.is_empty() && left.exercise_id == right.exercise_id
    }
}

/// Does one saved session belong to a built-in exercise?
///
/// Canonical records carry the manifest's stable `exercise_id`; legacy records
/// (recorded before the identity unification, or via imports of the same
/// catalogued asset) may instead only carry the catalogued content hash,
/// including the paradiddle legacy-hash alias. Catalogue matching therefore
/// accepts either identity, deliberately more permissively than
/// [`same_exercise`] compares two saved sessions.
pub(crate) fn record_matches_builtin(session: &SessionRecord, entry: &BuiltinRudiment) -> bool {
    session.exercise_id == entry.id || exercise_hash_matches(&session.exercise_hash, &entry.sha256)
}

/// Best-ever gold stars across the saved history for a built-in exercise, or
/// `None` when no eligible scored performance exists.
fn best_scored_stars(exercise_id: &str, history: &[SessionRecord]) -> Option<u8> {
    let entry = catalogue_entry(exercise_id)?;
    history
        .iter()
        .filter(|session| eligible_for_best(session))
        .filter(|session| record_matches_builtin(session, entry))
        .map(|session| session.stars())
        .max()
}

/// Best-ever gold stars (0–3) across the saved history for a built-in
/// exercise. Missing, empty or corrupt history contributes 0 stars.
pub fn best_gold_stars(exercise_id: &str, history: &[SessionRecord]) -> u8 {
    best_scored_stars(exercise_id, history).unwrap_or(0)
}

/// Whether every declared prerequisite of an exercise has been mastered
/// (3 gold stars) in the shared history.
pub fn prerequisites_met(exercise_id: &str, history: &[SessionRecord]) -> bool {
    catalogue_entry(exercise_id).is_some_and(|entry| {
        entry
            .metadata
            .prerequisites
            .iter()
            .all(|prerequisite| best_gold_stars(prerequisite, history) >= 3)
    })
}

/// Status of one resolved step against the saved history.
pub fn step_status(step: &PathStep, history: &[SessionRecord]) -> StepStatus {
    match best_scored_stars(step.exercise_id, history) {
        Some(stars) if stars >= 3 => StepStatus::Completed,
        Some(best_stars) => StepStatus::Attempted { best_stars },
        None => StepStatus::Unattempted,
    }
}

fn progress_of(definition: &LearningPathDefinition, history: &[SessionRecord]) -> PathProgress {
    let steps = steps_of(definition);
    let total_steps = steps.len();
    let completed_steps = steps
        .iter()
        .filter(|step| step_status(step, history) == StepStatus::Completed)
        .count();
    let percent = if total_steps == 0 {
        0.0
    } else {
        100.0 * completed_steps as f64 / total_steps as f64
    };
    PathProgress {
        completed_steps,
        total_steps,
        percent,
    }
}

/// Progress of a path: how many steps are complete and the completion
/// percentage. `None` for an unknown path ID.
pub fn path_progress(path_id: &str, history: &[SessionRecord]) -> Option<PathProgress> {
    path(path_id).map(|definition| progress_of(definition, history))
}

fn next_recommended_step_of(
    definition: &LearningPathDefinition,
    history: &[SessionRecord],
    available: &[Equipment],
) -> Option<PathStep> {
    steps_of(definition).into_iter().find(|step| {
        step_status(step, history) != StepStatus::Completed
            && catalogue_entry(step.exercise_id)
                .is_some_and(|entry| equipment_satisfied(&entry.metadata.equipment, available))
            && prerequisites_met(step.exercise_id, history)
    })
}

/// The first step in path order whose best-ever result has not yet earned 3
/// gold stars and whose prerequisites are met. Deliberately *not* the last
/// visited or highest attained step: users may practise ahead, and the
/// recommendation always restarts from the earliest presentable incomplete
/// step. `None` once every step is complete (or the path is unknown/empty).
pub fn next_recommended_step(path_id: &str, history: &[SessionRecord]) -> Option<PathStep> {
    next_recommended_step_with_equipment(path_id, history, &ALL_EQUIPMENT)
}

/// As [`next_recommended_step`], but also honours the learner's equipment:
/// an exercise whose required setup and fallback are both unavailable is not
/// recommended.
pub fn next_recommended_step_with_equipment(
    path_id: &str,
    history: &[SessionRecord],
    available: &[Equipment],
) -> Option<PathStep> {
    path(path_id).and_then(|definition| next_recommended_step_of(definition, history, available))
}

/// Whether a path is 100% complete: at least one step and every step's
/// best-ever result earned exactly 3 gold stars.
pub fn path_complete(path_id: &str, history: &[SessionRecord]) -> bool {
    path_progress(path_id, history).is_some_and(|progress| {
        progress.total_steps > 0 && progress.completed_steps == progress.total_steps
    })
}

/// Per-skill mastery aggregated from the shared per-exercise mastery.
pub fn skill_mastery(history: &[SessionRecord]) -> Vec<SkillMastery> {
    SkillTag::ALL
        .into_iter()
        .map(|skill| skill_mastery_for(skill, history))
        .collect()
}

/// Mastery of one skill area across the pool.
pub fn skill_mastery_for(skill: SkillTag, history: &[SessionRecord]) -> SkillMastery {
    let mut exercises = 0usize;
    let mut completed = 0usize;
    let mut total_weight = 0u32;
    let mut completed_weight = 0u32;
    for entry in builtin_catalogue() {
        let Some(weight) = entry.metadata.skill_weight(skill) else {
            continue;
        };
        exercises += 1;
        total_weight += u32::from(weight);
        if best_gold_stars(&entry.id, history) >= 3 {
            completed += 1;
            completed_weight += u32::from(weight);
        }
    }
    let percent = if total_weight == 0 {
        0.0
    } else {
        100.0 * f64::from(completed_weight) / f64::from(total_weight)
    };
    SkillMastery {
        skill,
        exercises,
        completed,
        percent,
    }
}

/// Validate every committed pathway view.
///
/// Checks that curated IDs exist, are unique and are selected by the view,
/// that pins/excludes reference real exercises with reasons and cannot
/// conflict, that stage IDs are unique, and that stage grouping leaves no
/// selected exercise ungrouped.
pub fn validate_pathways() -> Result<(), Vec<PathwayError>> {
    let mut errors = Vec::new();
    for definition in learning_paths() {
        if let Err(mut path_errors) = validate_pathway(definition) {
            errors.append(&mut path_errors);
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

/// Validate one pathway view. See [`validate_pathways`].
pub fn validate_pathway(definition: &LearningPathDefinition) -> Result<(), Vec<PathwayError>> {
    let mut errors = Vec::new();
    {
        let path_id = definition.id;
        let view = &definition.view;

        let mut stage_ids = std::collections::HashSet::new();
        for stage in &definition.stages {
            if !stage_ids.insert(stage.id) {
                errors.push(PathwayError::DuplicateStageId {
                    path_id,
                    stage_id: stage.id,
                });
            }
            if stage
                .focus_exception
                .is_some_and(|reason| reason.trim().is_empty())
            {
                errors.push(PathwayError::EmptyStageException {
                    path_id,
                    stage_id: stage.id,
                });
            }
            if let StageSelector::Features(bounds) = stage.selector
                && !valid_feature_bounds(bounds)
            {
                errors.push(PathwayError::InvalidStageFeatureBounds {
                    path_id,
                    stage_id: stage.id,
                });
            }
        }

        // Curated order only ranks view members; it never decides membership.
        // Pins can therefore contribute curated entries the selection rule did
        // not match, while an excluded entry is not part of the view at all.
        let entries = view_entries(view);
        let members: std::collections::HashSet<&str> =
            entries.iter().map(|entry| entry.id.as_str()).collect();
        let mut curated = std::collections::HashSet::new();
        for exercise_id in &view.curated_order {
            if !curated.insert(*exercise_id) {
                errors.push(PathwayError::DuplicateCuratedExercise {
                    path_id,
                    exercise_id,
                });
            }
            match catalogue_entry(exercise_id) {
                None => errors.push(PathwayError::UnknownCuratedExercise {
                    path_id,
                    exercise_id,
                }),
                Some(_) if !members.contains(*exercise_id) => {
                    errors.push(PathwayError::CuratedExerciseNotSelected {
                        path_id,
                        exercise_id,
                    });
                }
                Some(_) => {}
            }
        }

        let mut pins = std::collections::HashSet::new();
        for pin in &view.pins {
            if !pins.insert(pin.exercise_id) {
                errors.push(PathwayError::DuplicatePin {
                    path_id,
                    exercise_id: pin.exercise_id,
                });
            }
            if catalogue_entry(pin.exercise_id).is_none() {
                errors.push(PathwayError::UnknownPinnedExercise {
                    path_id,
                    exercise_id: pin.exercise_id,
                });
            }
            if pin.reason.trim().is_empty() {
                errors.push(PathwayError::EmptyReason {
                    path_id,
                    exercise_id: pin.exercise_id,
                });
            }
        }

        let mut excludes = std::collections::HashSet::new();
        for exclude in &view.excludes {
            if !excludes.insert(exclude.exercise_id) {
                errors.push(PathwayError::DuplicateExclude {
                    path_id,
                    exercise_id: exclude.exercise_id,
                });
            }
            if catalogue_entry(exclude.exercise_id).is_none() {
                errors.push(PathwayError::UnknownExcludedExercise {
                    path_id,
                    exercise_id: exclude.exercise_id,
                });
            }
            if exclude.reason.trim().is_empty() {
                errors.push(PathwayError::EmptyReason {
                    path_id,
                    exercise_id: exclude.exercise_id,
                });
            }
            if pins.contains(exclude.exercise_id) {
                errors.push(PathwayError::ConflictingOverride {
                    path_id,
                    exercise_id: exclude.exercise_id,
                });
            }
        }

        let (_, ungrouped) = assign_stage_indices(&entries, &definition.stages);
        for index in ungrouped {
            errors.push(PathwayError::UngroupedExercise {
                path_id,
                exercise_id: entries[index].id.as_str(),
            });
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::CANONICAL_PARADIDDLE_HASH;
    use rudiment_core::{SessionSummary, performance_rating};

    fn summary(score: f64) -> SessionSummary {
        SessionSummary {
            score: Some(score),
            // One clean matched note of one expected note, so the existing
            // `performance_rating` tiers apply as they do in real sessions
            // (>=95 with a full clean match → 3 gold stars).
            matched: 1,
            expected: 1,
            missed: 0,
            extras: 0,
            wrong_instrument: 0,
            mean_abs_error_ms: None,
            signed_mean_error_ms: None,
            timing_consistency_ms: None,
            scoring_version: SCORING_VERSION.into(),
            results: vec![],
        }
    }

    fn record(id: &str, exercise_id: &str, score: f64) -> SessionRecord {
        SessionRecord {
            id: id.into(),
            ended_at: "2026-01-01T00:00:00Z".into(),
            exercise_id: exercise_id.into(),
            exercise_title: exercise_id.into(),
            exercise_hash: String::new(),
            bpm: 60.0,
            input_mode: crate::InputSource::Demo,
            scoring_version: SCORING_VERSION.into(),
            tolerance_ms: 35.0,
            latency_ms: 0.0,
            summary: summary(score),
            observed: vec![],
            aggregates: None,
            schema_version: 1,
            mode: crate::AppMode::Performance,
        }
    }

    /// Scores map linearly onto the existing gold-star tiers of
    /// `performance_rating`: >=50 → 1, >=75 → 2, >=95 with a clean sheet → 3.
    fn stars_for_score(score: f64) -> u8 {
        performance_rating(&summary(score)).stars
    }

    /// A deliberately minimal view: the rule matches nothing and pins supply
    /// the members, which exercises pins and shared mastery independently of
    /// the committed pathways.
    fn fixture_path(id: &'static str, exercise_ids: &[&'static str]) -> LearningPathDefinition {
        LearningPathDefinition {
            id,
            title: id,
            description: "test fixture",
            view: PoolView {
                selection: SelectionRule::non_pas().with_difficulty(CompositeRange::new(
                    SkillTag::Rudiments,
                    101,
                    255,
                )),
                ordering: OrderingRule::Curated,
                pins: exercise_ids
                    .iter()
                    .map(|exercise_id| PoolPin {
                        exercise_id,
                        reason: "fixture",
                    })
                    .collect(),
                excludes: Vec::new(),
                curated_order: exercise_ids.to_vec(),
            },
            stages: vec![LearningStageDefinition {
                id: "fixture-stage",
                title: "Fixture",
                selector: StageSelector::Take(None),
                focus_skill: None,
                focus_exception: None,
            }],
        }
    }

    /// The order the previous hand-maintained PNAS grouping produced. It is
    /// reimplemented from the manifest here so the golden test does not depend
    /// on the new view machinery.
    fn legacy_pas_order() -> Vec<&'static str> {
        let mut pas: Vec<&BuiltinRudiment> = builtin_catalogue()
            .iter()
            .filter(|entry| entry.pas_number.is_some())
            .collect();
        pas.sort_by(|left, right| {
            left.pas_learning_order
                .cmp(&right.pas_learning_order)
                .then_with(|| left.pas_number.cmp(&right.pas_number))
        });
        let mut ordered = Vec::new();
        for difficulty in [
            Difficulty::Beginner,
            Difficulty::Intermediate,
            Difficulty::Advanced,
        ] {
            ordered.extend(
                pas.iter()
                    .filter(|entry| entry.difficulty == difficulty)
                    .map(|entry| entry.id.as_str()),
            );
        }
        ordered
    }

    #[test]
    fn both_paths_resolve_against_the_catalogue_without_unknown_or_duplicate_ids() {
        for definition in learning_paths() {
            let steps = path_steps(definition.id).expect("committed path resolves");
            let mut seen = std::collections::HashSet::new();
            for step in &steps {
                assert!(
                    catalogue_entry(step.exercise_id).is_some(),
                    "step {} in {} is not in the catalogue",
                    step.exercise_id,
                    definition.id
                );
                assert!(
                    seen.insert(step.exercise_id),
                    "duplicate step {} in {}",
                    step.exercise_id,
                    definition.id
                );
            }
            let entries = view_entries(&definition.view);
            assert_eq!(entries.len(), seen.len(), "definition had unknown ids");
            // Stage IDs are unique and non-empty.
            let mut stage_ids = std::collections::HashSet::new();
            for stage in &definition.stages {
                assert!(!stage.id.is_empty());
                assert!(stage_ids.insert(stage.id));
            }
        }
    }

    #[test]
    fn committed_pathway_views_are_valid() {
        validate_pathways().expect("committed views are valid");
    }

    #[test]
    fn syncopation_view_is_tagged_metadata_with_content_grouped_stages() {
        let definition = path(SYNCOPATION_ID).expect("syncopation pathway exists");
        let stage_ids: Vec<&str> = definition.stages.iter().map(|stage| stage.id).collect();
        assert_eq!(
            stage_ids,
            [
                "syncopation-offbeats",
                "syncopation-rests",
                "syncopation-displacement",
                "syncopation-sixteenths",
                "syncopation-mixed-phrases",
                "syncopation-kit-voices"
            ]
        );
        let steps = path_steps(SYNCOPATION_ID).expect("steps resolve");
        assert!(!steps.is_empty());
        assert!(steps.iter().all(|step| step.stage_index < 6));

        let features = |step: &PathStep| {
            &catalogue_entry(step.exercise_id)
                .expect("catalogued")
                .metadata
                .difficulty
                .as_ref()
                .expect("difficulty features")
                .features
        };

        // Every member trains syncopation, and the *view* is ordered by that
        // skill's composite (the pool's metadata, not a private list). Stage
        // grouping regroups the view, so order is asserted before grouping.
        for step in &steps {
            let entry = catalogue_entry(step.exercise_id).expect("catalogued");
            assert!(
                entry
                    .metadata
                    .skill_weight(SkillTag::Syncopation)
                    .is_some_and(|weight| weight >= 20),
                "{} does not train syncopation",
                step.exercise_id
            );
        }
        let view_scores: Vec<u8> = view_entries(&definition.view)
            .iter()
            .map(|entry| composite_key(entry, SkillTag::Syncopation).1)
            .collect();
        assert!(
            view_scores.windows(2).all(|window| window[0] <= window[1]),
            "{view_scores:?}"
        );

        // Stage 1: offbeat onsets read against the still-present on-beat
        // pulse, with no rest or displacement content yet.
        let stage = |index: usize| -> Vec<&PathStep> {
            steps
                .iter()
                .filter(|step| step.stage_index == index)
                .collect()
        };
        let offbeats = stage(0);
        assert!(!offbeats.is_empty());
        for step in &offbeats {
            let features = features(step);
            assert!(
                features.offbeat_onset_share >= 0.5 && features.offbeat_onset_share <= 0.8,
                "{} must mix on-beat and offbeat onsets, got {}",
                step.exercise_id,
                features.offbeat_onset_share
            );
            assert_eq!(features.omitted_downbeat_share, 0.0, "{}", step.exercise_id);
            assert_eq!(features.displaced_accent_share, 0.0, "{}", step.exercise_id);
            assert!(features.subdivision_depth <= 4, "{}", step.exercise_id);
            assert!(features.limb_count <= 2, "{}", step.exercise_id);
        }

        // Stage 2: the rest/omitted-downbeat content the non-PAS pool lacks,
        // supplied by pinned PAS rudiments.
        let rests = stage(1);
        assert!(!rests.is_empty(), "the rests stage must not be empty");
        for step in &rests {
            let features = features(step);
            assert!(
                features.omitted_downbeat_share >= 0.5,
                "{} is in the rests stage without omitted downbeats",
                step.exercise_id
            );
            assert_eq!(features.displaced_accent_share, 0.0, "{}", step.exercise_id);
            assert!(features.limb_count <= 2, "{}", step.exercise_id);
        }
        let rest_ids: Vec<&str> = rests.iter().map(|step| step.exercise_id).collect();
        assert!(rest_ids.contains(&"pas32_single_drag_tap"), "{rest_ids:?}");
        assert!(rest_ids.contains(&"pas34_lesson_25"), "{rest_ids:?}");

        // Stage 3: accent displacement fundamentals on two hands.
        let displacement = stage(2);
        assert!(!displacement.is_empty());
        for step in &displacement {
            let features = features(step);
            assert!(
                features.displaced_accent_share >= 0.5,
                "{} is in the displacement stage without displaced accents",
                step.exercise_id
            );
            assert_eq!(features.omitted_downbeat_share, 0.0, "{}", step.exercise_id);
        }
        let displacement_ids: Vec<&str> =
            displacement.iter().map(|step| step.exercise_id).collect();
        assert!(
            displacement_ids.contains(&"f11_accent_displacement_eighths"),
            "{displacement_ids:?}"
        );
        assert!(
            displacement_ids.contains(&"f12_accent_displacement_sixteenths"),
            "{displacement_ids:?}"
        );

        // Stage 4: sixteenth-note placements on two hands.
        let sixteenths = stage(3);
        assert!(!sixteenths.is_empty());
        for step in &sixteenths {
            let features = features(step);
            assert!(
                features.subdivision_depth >= 6,
                "{} is in the sixteenth stage below sixteenth depth",
                step.exercise_id
            );
            assert!(features.limb_count <= 2, "{}", step.exercise_id);
        }

        // Stage 5: mixed phrases combining rests with displaced accents.
        let mixed = stage(4);
        assert!(!mixed.is_empty());
        for step in &mixed {
            let features = features(step);
            assert!(
                features.omitted_downbeat_share >= 0.5,
                "{} is in the mixed stage without omitted downbeats",
                step.exercise_id
            );
            assert!(features.limb_count <= 2, "{}", step.exercise_id);
        }

        // Stage 6: transfer to kit voices, which adds limbs and reuses the
        // groove fundamentals rather than duplicating them under new IDs.
        let kit = stage(5);
        assert!(!kit.is_empty());
        for step in &kit {
            assert!(
                features(step).limb_count >= 3,
                "{} is in the kit stage without a third limb",
                step.exercise_id
            );
        }
        let kit_ids: Vec<&str> = kit.iter().map(|step| step.exercise_id).collect();
        for reused in [
            "f14_basic_groove_quarters",
            "f15_basic_groove_eighths",
            "f16_basic_groove_moving_kick",
            "f17_groove_and_fill",
        ] {
            assert!(kit_ids.contains(&reused), "{reused}: {kit_ids:?}");
        }
    }

    #[test]
    fn syncopation_stages_four_to_six_exceed_the_earlier_stages() {
        let definition = path(SYNCOPATION_ID).expect("syncopation pathway exists");
        let steps = steps_of(definition);
        let stage_mean = |index: usize| -> f64 {
            let scores: Vec<f64> = steps
                .iter()
                .filter(|step| step.stage_index == index)
                .filter_map(|step| {
                    let profile = catalogue_entry(step.exercise_id)?
                        .metadata
                        .difficulty
                        .as_ref()?;
                    Some(f64::from(profile.composite(SkillTag::Syncopation).score))
                })
                .collect();
            assert!(!scores.is_empty(), "stage {index} has no scored steps");
            scores.iter().sum::<f64>() / scores.len() as f64
        };
        let early_max = (0..3).map(stage_mean).fold(0.0, f64::max);
        for index in 3..6 {
            let stage = &definition.stages[index];
            let mean = stage_mean(index);
            assert!(
                mean > early_max || stage.focus_exception.is_some(),
                "{} composite {mean} does not exceed the earlier stages' {early_max}",
                stage.id
            );
            if let Some(reason) = stage.focus_exception {
                assert!(!reason.trim().is_empty(), "{} exception is empty", stage.id);
            }
        }
        // Even with the documented kit-transfer dip, the second half is
        // harder overall than the first.
        let half = |range: std::ops::Range<usize>| -> f64 {
            let values: Vec<f64> = range.map(stage_mean).collect();
            values.iter().sum::<f64>() / values.len() as f64
        };
        assert!(
            half(3..6) > half(0..3),
            "stages 4-6 must exceed stages 1-3 overall"
        );
    }

    #[test]
    fn feature_stage_selector_claims_by_content_and_leaves_the_rest() {
        let view = PoolView {
            selection: SelectionRule::all(),
            ordering: OrderingRule::Curated,
            pins: Vec::new(),
            excludes: Vec::new(),
            curated_order: Vec::new(),
        };
        let entries = view_entries(&view);
        static REST_BOUNDS: [FeatureBound; 1] = [FeatureBound::at_least(
            DifficultyFeature::OmittedDownbeatShare,
            0.5,
        )];
        let stages = vec![
            LearningStageDefinition {
                id: "rests",
                title: "Rests",
                selector: StageSelector::Features(&REST_BOUNDS),
                focus_skill: None,
                focus_exception: None,
            },
            LearningStageDefinition {
                id: "remainder",
                title: "Remainder",
                selector: StageSelector::Take(None),
                focus_skill: None,
                focus_exception: None,
            },
        ];
        let (assigned, ungrouped) = assign_stage_indices(&entries, &stages);
        assert!(ungrouped.is_empty());
        for (index, entry) in entries.iter().enumerate() {
            let omitted = entry
                .metadata
                .difficulty
                .as_ref()
                .map_or(0.0, |profile| profile.features.omitted_downbeat_share);
            let expected = if omitted >= 0.5 { 0 } else { 1 };
            assert_eq!(assigned[index], expected, "{}", entry.id);
        }

        // A bound no entry satisfies leaves everything for the later stage.
        static IMPOSSIBLE: [FeatureBound; 1] = [FeatureBound::at_least(
            DifficultyFeature::OffbeatOnsetShare,
            2.0,
        )];
        let stages = vec![
            LearningStageDefinition {
                id: "impossible",
                title: "Impossible",
                selector: StageSelector::Features(&IMPOSSIBLE),
                focus_skill: None,
                focus_exception: None,
            },
            LearningStageDefinition {
                id: "remainder",
                title: "Remainder",
                selector: StageSelector::Take(None),
                focus_skill: None,
                focus_exception: None,
            },
        ];
        let (assigned, ungrouped) = assign_stage_indices(&entries, &stages);
        assert!(ungrouped.is_empty());
        assert!(assigned.iter().all(|stage| *stage == 1));
    }

    #[test]
    fn feature_stage_bounds_are_validated() {
        static EMPTY: [FeatureBound; 0] = [];
        static UNCONSTRAINED: [FeatureBound; 1] = [FeatureBound {
            feature: DifficultyFeature::Density,
            min: None,
            max: None,
        }];
        static INVERTED: [FeatureBound; 1] = [FeatureBound {
            feature: DifficultyFeature::Density,
            min: Some(2.0),
            max: Some(1.0),
        }];
        static NON_FINITE: [FeatureBound; 1] = [FeatureBound {
            feature: DifficultyFeature::Density,
            min: Some(f64::NAN),
            max: None,
        }];
        let stage = |id: &'static str, selector| LearningStageDefinition {
            id,
            title: id,
            selector,
            focus_skill: None,
            focus_exception: None,
        };
        let definition = LearningPathDefinition {
            id: "fixture-bounds",
            title: "bounds",
            description: "",
            view: PoolView {
                selection: SelectionRule::non_pas(),
                ordering: OrderingRule::Curated,
                pins: Vec::new(),
                excludes: Vec::new(),
                curated_order: Vec::new(),
            },
            stages: vec![
                stage("empty", StageSelector::Features(&EMPTY)),
                stage("unconstrained", StageSelector::Features(&UNCONSTRAINED)),
                stage("inverted", StageSelector::Features(&INVERTED)),
                stage("non-finite", StageSelector::Features(&NON_FINITE)),
                stage("remainder", StageSelector::Take(None)),
            ],
        };
        let errors = validate_pathway(&definition).expect_err("invalid bounds rejected");
        for stage_id in ["empty", "unconstrained", "inverted", "non-finite"] {
            assert!(
                errors.contains(&PathwayError::InvalidStageFeatureBounds {
                    path_id: "fixture-bounds",
                    stage_id,
                }),
                "{stage_id}: {errors:?}"
            );
        }
    }

    #[test]
    fn syncopation_display_order_defers_to_prerequisite_gating() {
        let definition = path(SYNCOPATION_ID).expect("syncopation pathway exists");
        // f13 is displayed in the offbeat stage but requires f12, which is
        // grouped later under displacement. The recommendation must not offer
        // f13 until its prerequisite is mastered.
        let history = vec![record("done", "single-paradiddle", 99.0)];
        let next = next_recommended_step_of(definition, &history, &ALL_EQUIPMENT)
            .expect("an incomplete step remains");
        assert_ne!(next.exercise_id, "f13_accent_ghost_control");
        assert_eq!(next.exercise_id, "pas16_single_paradiddle");

        let history = vec![
            record("done", "single-paradiddle", 99.0),
            record("prereq", "f12_accent_displacement_sixteenths", 99.0),
        ];
        let next = next_recommended_step_of(definition, &history, &ALL_EQUIPMENT)
            .expect("an incomplete step remains");
        assert_eq!(next.exercise_id, "f13_accent_ghost_control");
    }

    /// The exact pre-migration Foundations sequence, copied from the previous
    /// hand-maintained definition. Duplicated on purpose: the golden test must
    /// not compare the new view with its own production constant.
    const LEGACY_FOUNDATIONS_ORDER: [&str; 30] = [
        "f01_singles_quarters",
        "f02_singles_eighths",
        "f04_singles_sixteenths",
        "f05_doubles_eighths",
        "f06_doubles_sixteenths",
        "w09_singles_to_doubles",
        "f11_accent_displacement_eighths",
        "single-paradiddle",
        "w01_eight_on_a_hand",
        "f07_singles_kick_quarters",
        "f08_singles_kick_eighths",
        "f14_basic_groove_quarters",
        "f15_basic_groove_eighths",
        "w10_beginner_warmup",
        "w03_beginner_subdivision_pyramid",
        "f03_singles_triplets",
        "f09_singles_kick_triplets",
        "f10_singles_kick_sixteenths",
        "f12_accent_displacement_sixteenths",
        "f13_accent_ghost_control",
        "f16_basic_groove_moving_kick",
        "f17_groove_and_fill",
        "w02_hand_count_pyramid",
        "w06_beginner_coordination_pyramid",
        "w04_full_subdivision_pyramid",
        "w07_full_coordination_pyramid",
        "w11_intermediate_warmup",
        "w05_advanced_subdivision_pyramid",
        "w08_advanced_coordination_pyramid",
        "w12_advanced_warmup",
    ];

    #[test]
    fn foundations_view_preserves_the_legacy_stage_membership_and_order() {
        let steps = path_steps(FOUNDATIONS_ID).expect("steps resolve");
        let resolved: Vec<&str> = steps.iter().map(|step| step.exercise_id).collect();
        assert_eq!(resolved, LEGACY_FOUNDATIONS_ORDER);
        // Golden stage boundaries: 14, 13, 3.
        let indices: Vec<usize> = steps.iter().map(|step| step.stage_index).collect();
        assert!(indices.windows(2).all(|window| window[0] <= window[1]));
        assert_eq!(indices.iter().filter(|index| **index == 0).count(), 14);
        assert_eq!(indices.iter().filter(|index| **index == 1).count(), 13);
        assert_eq!(indices.iter().filter(|index| **index == 2).count(), 3);
    }

    #[test]
    fn pas_view_preserves_the_legacy_stage_membership_and_order() {
        let steps = path_steps(PAS_ID).expect("steps resolve");
        let resolved: Vec<&str> = steps.iter().map(|step| step.exercise_id).collect();
        assert_eq!(resolved, legacy_pas_order());
        let indices: Vec<usize> = steps.iter().map(|step| step.stage_index).collect();
        assert!(indices.windows(2).all(|window| window[0] <= window[1]));
        for step in &steps {
            let band = catalogue_entry(step.exercise_id).unwrap().difficulty;
            let expected = match band {
                Difficulty::Beginner => 0,
                Difficulty::Intermediate => 1,
                Difficulty::Advanced => 2,
            };
            assert_eq!(step.stage_index, expected);
        }
    }

    #[test]
    fn foundations_path_is_a_curated_beginner_to_advanced_sequence() {
        let definition = path(FOUNDATIONS_ID).expect("foundations path exists");
        assert_eq!(definition.title, "Foundations → Advanced");
        assert_eq!(definition.stages.len(), 3);
        assert_eq!(definition.stages[0].title, "Foundations");
        assert_eq!(definition.stages[1].title, "Developing");
        assert_eq!(definition.stages[2].title, "Advanced");

        let steps = path_steps(FOUNDATIONS_ID).expect("steps resolve");
        assert_eq!(
            steps.len(),
            30,
            "all 17 fundamentals + startup paradiddle + 12 routines"
        );
        assert_eq!(steps[0].exercise_id, "f01_singles_quarters");
        assert_eq!(steps.last().unwrap().exercise_id, "w12_advanced_warmup");
        assert_eq!(steps.last().unwrap().stage_id, "foundations-advanced");
        assert!(steps.iter().all(|step| step.pas_number.is_none()));
        // Every non-PAS catalogue exercise appears exactly once, in one of the
        // three stages.
        let expected_non_pas: Vec<&str> = builtin_catalogue()
            .iter()
            .filter(|entry| entry.pas_number.is_none())
            .map(|entry| entry.id.as_str())
            .collect();
        let resolved: Vec<&str> = steps.iter().map(|step| step.exercise_id).collect();
        let mut sorted_expected = expected_non_pas.clone();
        sorted_expected.sort_unstable();
        let mut sorted_resolved = resolved.clone();
        sorted_resolved.sort_unstable();
        assert_eq!(sorted_expected, sorted_resolved);
        // The advanced stage contains only Advanced-labelled capstones.
        for step in steps.iter().filter(|step| step.stage_index == 2) {
            assert_eq!(
                catalogue_entry(step.exercise_id).unwrap().difficulty,
                Difficulty::Advanced
            );
        }
    }

    #[test]
    fn foundations_practises_sixteenth_doubles_before_the_singles_to_doubles_transition() {
        let steps = path_steps(FOUNDATIONS_ID).unwrap();
        let position = |exercise_id: &str| {
            steps
                .iter()
                .position(|step| step.exercise_id == exercise_id)
                .unwrap_or_else(|| panic!("{exercise_id} missing from Foundations"))
        };
        // One new dimension at a time: singles across subdivisions, then
        // doubles from eighths to sixteenths, then the combined transition.
        let eighth_singles = position("f02_singles_eighths");
        let sixteenth_singles = position("f04_singles_sixteenths");
        let eighth_doubles = position("f05_doubles_eighths");
        let sixteenth_doubles = position("f06_doubles_sixteenths");
        let transition = position("w09_singles_to_doubles");
        assert!(eighth_singles < sixteenth_singles);
        assert!(sixteenth_singles < eighth_doubles);
        assert_eq!(sixteenth_doubles, eighth_doubles + 1);
        assert_eq!(transition, sixteenth_doubles + 1);
        assert_eq!(steps[sixteenth_doubles].stage_id, "foundations-beginner");

        // Moving a step between stages never changes exercise identity, so a
        // saved achievement still counts at the bridge's new position.
        let bridge_completed = vec![record("saved", "f06_doubles_sixteenths", 99.0)];
        assert_eq!(
            step_status(&steps[sixteenth_doubles], &bridge_completed),
            StepStatus::Completed
        );

        // An incomplete bridge is recommended in order, and completing it
        // advances to the singles→doubles transition.
        let mut history: Vec<SessionRecord> = steps[..sixteenth_doubles]
            .iter()
            .enumerate()
            .map(|(index, step)| record(&format!("r{index}"), step.exercise_id, 99.0))
            .collect();
        assert_eq!(
            next_recommended_step(FOUNDATIONS_ID, &history)
                .unwrap()
                .exercise_id,
            "f06_doubles_sixteenths"
        );
        history.push(record("bridge", "f06_doubles_sixteenths", 99.0));
        assert_eq!(
            next_recommended_step(FOUNDATIONS_ID, &history)
                .unwrap()
                .exercise_id,
            "w09_singles_to_doubles"
        );
    }

    #[test]
    fn foundations_introduces_skills_before_the_exercises_that_combine_them() {
        let steps = path_steps(FOUNDATIONS_ID).unwrap();
        let position = |exercise_id: &str| {
            steps
                .iter()
                .position(|step| step.exercise_id == exercise_id)
                .unwrap_or_else(|| panic!("{exercise_id} missing from Foundations"))
        };

        // `single-paradiddle` is the first exercise whose MIDI is accented
        // (110 on the first note of each group against 80 taps), so accent
        // control is introduced with `f11` *before* the accented paradiddle
        // rather than only being visited afterwards.
        assert!(
            position("f11_accent_displacement_eighths") < position("single-paradiddle"),
            "accent control precedes the first accented exercise"
        );

        // The beginner subdivision pyramid only contains quarter, eighth and
        // sixteenth bars. It recaps the subdivisions already learned in the
        // beginner stage before `f03` introduces triplets, and long before the
        // full pyramid combines triplets with everything else.
        let beginner_subdivision = position("w03_beginner_subdivision_pyramid");
        assert!(beginner_subdivision < position("f03_singles_triplets"));
        assert!(beginner_subdivision < position("w04_full_subdivision_pyramid"));
    }

    #[test]
    fn pas_path_contains_exactly_40_rudiments_in_the_manifest_learning_order() {
        let definition = path(PAS_ID).expect("PAS path exists");
        assert_eq!(definition.title, "PAS 40");
        let steps = path_steps(PAS_ID).expect("steps resolve");
        assert_eq!(steps.len(), 40, "exactly 40 PAS rudiments");
        assert!(steps.iter().all(|step| step.pas_number.is_some()));

        // Direct comparison against the manifest learning order.
        let mut manifest: Vec<(u32, u32)> = builtin_catalogue()
            .iter()
            .filter_map(|entry| {
                entry
                    .pas_number
                    .zip(entry.pas_learning_order)
                    .map(|(pas_number, learning_order)| (learning_order, pas_number))
            })
            .collect();
        manifest.sort_unstable();
        let manifest_numbers: Vec<u32> = manifest
            .into_iter()
            .map(|(_, pas_number)| pas_number)
            .collect();
        assert_eq!(
            steps
                .iter()
                .map(|step| step.pas_number.unwrap())
                .collect::<Vec<_>>(),
            manifest_numbers,
            "path follows pas_learning_order, not PAS numeric order"
        );
        // Official numbering is preserved: every PAS number 1..=40 appears.
        let numbers: std::collections::HashSet<u32> =
            steps.iter().filter_map(|step| step.pas_number).collect();
        assert_eq!(numbers.len(), 40);
        for pas_number in 1..=40u32 {
            assert!(numbers.contains(&pas_number), "missing PAS {pas_number}");
        }
        // Stages group beginner, intermediate and advanced entries.
        assert_eq!(definition.stages.len(), 3);
        for (stage_index, difficulty) in [
            Difficulty::Beginner,
            Difficulty::Intermediate,
            Difficulty::Advanced,
        ]
        .iter()
        .enumerate()
        {
            let stage_steps: Vec<&PathStep> = steps
                .iter()
                .filter(|step| step.stage_index == stage_index)
                .collect();
            assert!(!stage_steps.is_empty());
            for step in stage_steps {
                assert_eq!(
                    catalogue_entry(step.exercise_id).unwrap().difficulty,
                    *difficulty
                );
            }
        }
    }

    #[test]
    fn unknown_path_ids_and_unknown_exercise_ids_fall_back_deterministically() {
        assert!(path("no-such-path").is_none());
        assert!(path_steps("no-such-path").is_none());
        assert!(path_progress("no-such-path", &[]).is_none());
        assert!(!path_complete("no-such-path", &[]));
        assert!(next_recommended_step("no-such-path", &[]).is_none());
        assert_eq!(best_gold_stars("retired_exercise", &[]), 0);
    }

    #[test]
    fn initial_user_sees_every_step_unattempted_and_starts_at_the_first_step() {
        let steps = path_steps(FOUNDATIONS_ID).unwrap();
        for step in &steps {
            assert_eq!(step_status(step, &[]), StepStatus::Unattempted);
        }
        assert_eq!(
            next_recommended_step(FOUNDATIONS_ID, &[]).map(|step| step.position),
            Some(0)
        );
        let progress = path_progress(FOUNDATIONS_ID, &[]).unwrap();
        assert_eq!(progress.completed_steps, 0);
        assert_eq!(progress.percent, 0.0);
        assert!(!path_complete(FOUNDATIONS_ID, &[]));

        let pas = path_steps(PAS_ID).unwrap();
        assert_eq!(
            next_recommended_step(PAS_ID, &[]).map(|step| step.position),
            Some(0)
        );
        assert_eq!(pas.first().unwrap().exercise_id, "pas01_single_stroke_roll");
    }

    #[test]
    fn best_gold_stars_follow_the_existing_star_tiers() {
        assert_eq!(stars_for_score(10.0), 0);
        assert_eq!(stars_for_score(55.0), 1);
        assert_eq!(stars_for_score(80.0), 2);
        assert_eq!(stars_for_score(99.0), 3);
    }

    #[test]
    fn session_identity_prefers_hash_and_falls_back_to_exercise_id() {
        let mut left = record("left", "exercise-a", 80.0);
        let mut right = record("right", "exercise-b", 80.0);
        left.exercise_hash = "shared-content".into();
        right.exercise_hash = "shared-content".into();
        assert!(same_exercise(&left, &right), "matching hashes win");
        right.exercise_hash.clear();
        assert!(
            !same_exercise(&left, &right),
            "a missing hash falls back to the differing exercise id"
        );
        right.exercise_id = left.exercise_id.clone();
        assert!(same_exercise(&left, &right), "matching ids match");
        left.exercise_id.clear();
        right.exercise_id.clear();
        assert!(
            !same_exercise(&left, &right),
            "empty identities never match"
        );
    }

    #[test]
    fn best_rating_eligibility_is_scored_and_current_version_only() {
        let mut session = record("r1", "f01_singles_quarters", 80.0);
        assert!(eligible_for_best(&session));
        session.summary.score = None;
        assert!(
            !eligible_for_best(&session),
            "unscored sessions are excluded"
        );
        session.summary.score = Some(80.0);
        session.scoring_version = "v3".into();
        assert!(
            !eligible_for_best(&session),
            "retired scoring versions are not comparable"
        );
    }

    #[test]
    fn three_star_boundary_completes_and_lower_scores_do_not() {
        let exercise = "f01_singles_quarters";
        // 0, 1 and 2 best stars stay incomplete...
        for (score, stars) in [(10.0, 0u8), (55.0, 1), (80.0, 2)] {
            let history = vec![record("r1", exercise, score)];
            assert_eq!(best_gold_stars(exercise, &history), stars);
            let steps = path_steps(FOUNDATIONS_ID).unwrap();
            assert_eq!(
                step_status(&steps[0], &history),
                StepStatus::Attempted { best_stars: stars }
            );
            assert_eq!(
                next_recommended_step(FOUNDATIONS_ID, &history)
                    .unwrap()
                    .position,
                0
            );
            assert!(!path_complete(FOUNDATIONS_ID, &history));
        }
        // ...and exactly 3 gold stars completes the step.
        let history = vec![record("r1", exercise, 99.0)];
        assert_eq!(best_gold_stars(exercise, &history), 3);
        let steps = path_steps(FOUNDATIONS_ID).unwrap();
        assert_eq!(step_status(&steps[0], &history), StepStatus::Completed);
        // The recommendation moves to the *next* step, not a later one.
        assert_eq!(
            next_recommended_step(FOUNDATIONS_ID, &history)
                .unwrap()
                .position,
            1
        );
    }

    #[test]
    fn recommendation_is_the_first_incomplete_step_even_when_later_steps_were_attempted() {
        // The user has 3-starred later steps but never completed the first.
        let steps = path_steps(FOUNDATIONS_ID).unwrap();
        let history = vec![
            record("r1", steps[2].exercise_id, 99.0),
            record("r2", steps[0].exercise_id, 80.0),
            record("r3", steps[1].exercise_id, 99.0),
        ];
        assert_eq!(
            next_recommended_step(FOUNDATIONS_ID, &history)
                .unwrap()
                .exercise_id,
            steps[0].exercise_id,
            "the first step with fewer than 3 best stars is recommended"
        );
        assert!(!path_complete(FOUNDATIONS_ID, &history));
    }

    #[test]
    fn weaker_subsequent_performances_never_erase_completion() {
        let exercise = "f02_singles_eighths";
        let history = vec![
            record("good", exercise, 99.0),
            record("weak", exercise, 10.0),
            record("worse", exercise, 30.0),
        ];
        assert_eq!(best_gold_stars(exercise, &history), 3);
        let steps = path_steps(FOUNDATIONS_ID).unwrap();
        assert_eq!(step_status(&steps[1], &history), StepStatus::Completed);
        let progress = path_progress(FOUNDATIONS_ID, &history).unwrap();
        assert_eq!(progress.completed_steps, 1);
        assert!(progress.percent > 0.0);
        assert!(!path_complete(FOUNDATIONS_ID, &history));
    }

    #[test]
    fn all_complete_paths_report_completion_and_no_recommendation() {
        let steps = path_steps(FOUNDATIONS_ID).unwrap();
        let history: Vec<SessionRecord> = steps
            .iter()
            .enumerate()
            .map(|(index, step)| record(format!("r{index}").as_str(), step.exercise_id, 99.0))
            .collect();
        let progress = path_progress(FOUNDATIONS_ID, &history).unwrap();
        assert_eq!(progress.completed_steps, progress.total_steps);
        assert_eq!(progress.percent, 100.0);
        assert!(path_complete(FOUNDATIONS_ID, &history));
        assert!(next_recommended_step(FOUNDATIONS_ID, &history).is_none());
    }

    #[test]
    fn shared_exercises_derive_the_same_best_score_in_both_paths() {
        // The canonical startup paradiddle appears in Foundations; imports of
        // the same catalogued asset share its identity by content hash.
        assert_eq!(
            builtin_catalogue()
                .iter()
                .filter(|entry| entry.id == "single-paradiddle")
                .count(),
            1
        );
        let history = vec![record("import", "single-paradiddle", 80.0)];
        assert_eq!(best_gold_stars("single-paradiddle", &history), 2);
        // A record keyed only by the catalogued content hash (legacy identity)
        // still applies to the canonical paradiddle.
        let mut legacy = record("legacy", "", 99.0);
        legacy.exercise_hash = CANONICAL_PARADIDDLE_HASH.into();
        let legacy_history = vec![legacy];
        assert_eq!(best_gold_stars("single-paradiddle", &legacy_history), 3);
        // The paradiddle contributes only to Foundations, so PAS progress
        // ignores it entirely.
        assert_eq!(
            path_progress(PAS_ID, &legacy_history)
                .unwrap()
                .completed_steps,
            0
        );
        // And the same shared best score shows through Foundations progress.
        let foundations = path_progress(FOUNDATIONS_ID, &legacy_history).unwrap();
        assert_eq!(foundations.completed_steps, 1);
    }

    #[test]
    fn shared_mastery_completes_a_reused_exercise_in_every_pathway() {
        // The same pool exercise appears in two views. One completion must
        // complete it in both, because mastery is stored once per exercise.
        let first = fixture_path("fixture-a", &["single-paradiddle"]);
        let second = fixture_path("fixture-b", &["single-paradiddle"]);
        let history = vec![record("done", "single-paradiddle", 99.0)];
        for definition in [&first, &second] {
            let progress = progress_of(definition, &history);
            assert_eq!(progress.completed_steps, 1);
            assert_eq!(progress.total_steps, 1);
            assert_eq!(progress.percent, 100.0);
            let step = &steps_of(definition)[0];
            assert_eq!(step_status(step, &history), StepStatus::Completed);
        }
    }

    #[test]
    fn syncopation_reuses_foundations_exercises_with_shared_mastery() {
        // Commit-time reuse, not a fixture: the syncopation view shares
        // exercises with Foundations, so one saved result completes them in
        // both pathways.
        let reused: Vec<&str> = path_steps(SYNCOPATION_ID)
            .expect("syncopation steps")
            .iter()
            .map(|step| step.exercise_id)
            .filter(|exercise_id| {
                path_steps(FOUNDATIONS_ID)
                    .expect("foundations steps")
                    .iter()
                    .any(|foundation| foundation.exercise_id == *exercise_id)
            })
            .collect();
        assert!(!reused.is_empty(), "expected at least one reused exercise");
        let exercise = reused[0];
        // Prerequisites of the reused exercise are satisfied by its own
        // prerequisites, or none are required.
        let history = vec![record("done", exercise, 99.0)];
        for path_id in [FOUNDATIONS_ID, SYNCOPATION_ID] {
            let step = path_steps(path_id)
                .expect("steps")
                .into_iter()
                .find(|step| step.exercise_id == exercise)
                .expect("exercise is a step in both paths");
            assert_eq!(step_status(&step, &history), StepStatus::Completed);
        }

        // Pinned syncopation entries are reused from PAS 40, so the same
        // shared-mastery rule must hold there too.
        let pas_reused: Option<&str> = path_steps(SYNCOPATION_ID)
            .expect("syncopation steps")
            .iter()
            .map(|step| step.exercise_id)
            .find(|exercise_id| {
                path_steps(PAS_ID)
                    .expect("pas steps")
                    .iter()
                    .any(|pas| pas.exercise_id == *exercise_id)
            });
        let pas_exercise = pas_reused.expect("expected at least one PAS-reused exercise");
        let history = vec![record("pas-done", pas_exercise, 99.0)];
        for path_id in [PAS_ID, SYNCOPATION_ID] {
            let step = path_steps(path_id)
                .expect("steps")
                .into_iter()
                .find(|step| step.exercise_id == pas_exercise)
                .expect("exercise is a step in both paths");
            assert_eq!(step_status(&step, &history), StepStatus::Completed);
        }
    }

    #[test]
    fn per_tag_mastery_aggregates_shared_exercise_mastery() {
        // `w08_advanced_coordination_pyramid` trains several skills; one
        // completion must count towards each of them, once.
        let exercise = "w08_advanced_coordination_pyramid";
        let entry = catalogue_entry(exercise).expect("catalogued");
        let trained: Vec<SkillTag> = entry
            .metadata
            .skill_tags
            .iter()
            .map(|tag| tag.tag)
            .collect();
        assert!(trained.len() >= 2, "{trained:?}");
        let before = skill_mastery(&[]);
        assert!(before.iter().all(|mastery| mastery.completed == 0));
        let history = vec![record("done", exercise, 99.0)];
        let after = skill_mastery(&history);
        for skill in &trained {
            let mastery = after
                .iter()
                .find(|mastery| mastery.skill == *skill)
                .unwrap();
            assert_eq!(mastery.completed, 1, "{skill}");
            assert!(mastery.percent > 0.0, "{skill}");
            let per_skill = skill_mastery_for(*skill, &history);
            assert_eq!(per_skill, *mastery);
        }
        // An attempt below 3 stars is not mastery.
        let weak = skill_mastery_for(trained[0], &[record("weak", exercise, 80.0)]);
        assert_eq!(weak.completed, 0);
        assert_eq!(weak.percent, 0.0);
    }

    #[test]
    fn prerequisites_gate_the_recommended_step() {
        // f02 requires f01. A view ordered f02 first must not present it until
        // f01 is mastered.
        let definition = fixture_path(
            "fixture-prereq",
            &["f02_singles_eighths", "f01_singles_quarters"],
        );
        assert!(!prerequisites_met("f02_singles_eighths", &[]));
        assert!(prerequisites_met("f01_singles_quarters", &[]));
        assert_eq!(
            next_recommended_step_of(&definition, &[], &ALL_EQUIPMENT)
                .unwrap()
                .exercise_id,
            "f01_singles_quarters",
            "the gated exercise is skipped"
        );
        let history = vec![record("done", "f01_singles_quarters", 99.0)];
        assert!(prerequisites_met("f02_singles_eighths", &history));
        assert_eq!(
            next_recommended_step_of(&definition, &history, &ALL_EQUIPMENT)
                .unwrap()
                .exercise_id,
            "f02_singles_eighths"
        );
    }

    #[test]
    fn equipment_fallback_is_honoured_by_selection() {
        let entry = catalogue_entry("f01_singles_quarters").expect("catalogued");
        // Required snare is unavailable, but the practice-pad fallback is.
        assert!(!entry.metadata.equipment.required.is_empty());
        assert!(equipment_satisfied(
            &entry.metadata.equipment,
            &[Equipment::PracticePad]
        ));
        assert!(equipment_fallback(&entry.metadata.equipment, &[Equipment::PracticePad]).is_some());
        // Neither the required setup nor the fallback: excluded.
        assert!(!equipment_satisfied(&entry.metadata.equipment, &[]));
        assert!(equipment_fallback(&entry.metadata.equipment, &[]).is_none());
        // Fully equipped: no fallback is reported.
        assert!(equipment_satisfied(
            &entry.metadata.equipment,
            &[Equipment::SnareDrum]
        ));
        assert!(equipment_fallback(&entry.metadata.equipment, &[Equipment::SnareDrum]).is_none());

        // Selection honours it: a pad-only learner still sees the snare
        // exercises through their fallback, but a learner with no equipment
        // sees none.
        let with_pad = path_steps_with_equipment(FOUNDATIONS_ID, &[Equipment::PracticePad])
            .expect("path resolves");
        assert_eq!(with_pad.len(), path_steps(FOUNDATIONS_ID).unwrap().len());
        assert!(
            path_steps_with_equipment(FOUNDATIONS_ID, &[])
                .unwrap()
                .is_empty()
        );
        // A snare-only setup excludes exercises that really need a kit: their
        // required items are missing and their fallback needs a pad.
        let snare_only =
            path_steps_with_equipment(FOUNDATIONS_ID, &[Equipment::SnareDrum]).unwrap();
        assert!(snare_only.len() < with_pad.len());
        assert!(
            snare_only.iter().all(
                |step| catalogue_entry(step.exercise_id).is_some_and(|entry| equipment_satisfied(
                    &entry.metadata.equipment,
                    &[Equipment::SnareDrum]
                ))
            )
        );
    }

    #[test]
    fn stage_ordering_is_consistent_with_each_stage_focus_composite() {
        for definition in learning_paths() {
            let steps = steps_of(definition);
            let mut means: Vec<(&str, f64, Option<&str>)> = Vec::new();
            let mut by_skill: std::collections::BTreeMap<SkillTag, Vec<(Option<&str>, f64)>> =
                std::collections::BTreeMap::new();
            for (index, stage) in definition.stages.iter().enumerate() {
                let Some(skill) = stage.focus_skill else {
                    continue;
                };
                let profiles: Vec<&rudiment_core::difficulty::DifficultyProfile> = steps
                    .iter()
                    .filter(|step| step.stage_index == index)
                    .filter_map(|step| {
                        catalogue_entry(step.exercise_id)?
                            .metadata
                            .difficulty
                            .as_ref()
                    })
                    .collect();
                let composite_mean = profiles
                    .iter()
                    .map(|profile| f64::from(profile.composite(skill).score))
                    .sum::<f64>()
                    / profiles.len() as f64;
                by_skill
                    .entry(skill)
                    .or_default()
                    .push((stage.focus_exception, composite_mean));
                let calibration_mean = profiles
                    .iter()
                    .map(|profile| profile.calibration_index())
                    .sum::<f64>()
                    / profiles.len() as f64;
                means.push((stage.id, calibration_mean, stage.focus_exception));
            }
            // The overall calibration index may dip only when the later stage
            // declares the same explicit, reasoned exception as a composite
            // dip, keeping the two checks consistent.
            assert!(
                means
                    .windows(2)
                    .all(|window| window[0].1 <= window[1].1 || window[1].2.is_some()),
                "{} stage difficulty regressed: {means:?}",
                definition.id
            );
            for (skill, values) in by_skill {
                // A composite may dip between stages only when the later
                // stage declares an explicit, reasoned exception.
                assert!(
                    values
                        .windows(2)
                        .all(|window| window[0].1 <= window[1].1 || window[1].0.is_some()),
                    "{} {skill} composite regressed without a pinned exception: {values:?}",
                    definition.id
                );
            }
        }
    }

    #[test]
    fn composite_ordering_sorts_by_skill_difficulty() {
        let view = PoolView {
            selection: SelectionRule::non_pas(),
            ordering: OrderingRule::Composite(SkillTag::LimbIndependence),
            pins: Vec::new(),
            excludes: Vec::new(),
            curated_order: FOUNDATIONS_ORDER.to_vec(),
        };
        let entries = view_entries(&view);
        assert_eq!(entries.len(), 30);
        let scores: Vec<u8> = entries
            .iter()
            .map(|entry| composite_key(entry, SkillTag::LimbIndependence).1)
            .collect();
        assert!(
            scores.windows(2).all(|window| window[0] <= window[1]),
            "{scores:?}"
        );
        // The curated order is only a tie-break, so it still resolves every
        // entry exactly once.
        let ids: std::collections::HashSet<&str> =
            entries.iter().map(|entry| entry.id.as_str()).collect();
        assert_eq!(ids.len(), entries.len());
    }

    #[test]
    fn selection_rules_filter_by_skill_and_difficulty() {
        let reading = SelectionRule::all().requiring(WeightedSkillTag::new(SkillTag::Reading, 1));
        let entries = builtin_catalogue()
            .iter()
            .filter(|entry| reading.matches(entry))
            .count();
        assert_eq!(entries, builtin_catalogue().len(), "every entry reads");

        let narrow = SelectionRule::non_pas()
            .requiring(WeightedSkillTag::new(SkillTag::FootTechnique, 1))
            .with_difficulty(CompositeRange::new(SkillTag::Groove, 0, 100));
        for entry in builtin_catalogue()
            .iter()
            .filter(|entry| narrow.matches(entry))
        {
            assert!(entry.pas_number.is_none());
            assert!(
                entry
                    .metadata
                    .skill_weight(SkillTag::FootTechnique)
                    .is_some()
            );
            assert!(
                entry
                    .metadata
                    .difficulty
                    .as_ref()
                    .unwrap()
                    .composite(SkillTag::Groove)
                    .score
                    <= 100
            );
        }

        // An impossible range selects nothing.
        let none =
            SelectionRule::all().with_difficulty(CompositeRange::new(SkillTag::Groove, 101, 255));
        assert!(builtin_catalogue().iter().all(|entry| !none.matches(entry)));
    }

    #[test]
    fn pin_and_exclude_overrides_are_validated_and_exclusion_wins() {
        // Valid overrides on the committed paths.
        validate_pathways().expect("committed views valid");

        // A pin contributes a view member, so it may also appear in the
        // curated order even though the selection rule did not match it.
        let pinned_fixture = fixture_path("fixture-pinned", &["single-paradiddle"]);
        validate_pathway(&pinned_fixture).expect("pinned curated entries are view members");

        // An excluded entry is not a view member, so curating it is rejected
        // rather than silently ignored.
        let mut excluded_fixture = fixture_path("fixture-excluded", &["single-paradiddle"]);
        excluded_fixture.view.excludes.push(PoolExclude {
            exercise_id: "single-paradiddle",
            reason: "not in this view",
        });
        let errors =
            validate_pathway(&excluded_fixture).expect_err("excluded curated entry rejected");
        assert!(errors.contains(&PathwayError::CuratedExerciseNotSelected {
            path_id: "fixture-excluded",
            exercise_id: "single-paradiddle",
        }));

        // Exclusion wins over both the rule and a pin.
        let view = PoolView {
            selection: SelectionRule::non_pas(),
            ordering: OrderingRule::Curated,
            pins: vec![PoolPin {
                exercise_id: "f01_singles_quarters",
                reason: "pedagogical",
            }],
            excludes: vec![PoolExclude {
                exercise_id: "f01_singles_quarters",
                reason: "duplicate of another entry",
            }],
            curated_order: Vec::new(),
        };
        let entries = view_entries(&view);
        assert!(
            entries
                .iter()
                .all(|entry| entry.id != "f01_singles_quarters")
        );

        // Pins can add an entry the selection rule did not match.
        let pinned_only = PoolView {
            selection: SelectionRule::non_pas().with_difficulty(CompositeRange::new(
                SkillTag::Groove,
                101,
                255,
            )),
            ordering: OrderingRule::Curated,
            pins: vec![PoolPin {
                exercise_id: "single-paradiddle",
                reason: "startup identity",
            }],
            excludes: Vec::new(),
            curated_order: Vec::new(),
        };
        let entries = view_entries(&pinned_only);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].id, "single-paradiddle");

        // Invalid overrides are reported, not silently dropped.
        let stage = LearningStageDefinition {
            id: "stage",
            title: "Stage",
            selector: StageSelector::Take(None),
            focus_skill: None,
            focus_exception: None,
        };
        let invalid = LearningPathDefinition {
            id: "fixture-invalid",
            title: "invalid",
            description: "",
            view: PoolView {
                selection: SelectionRule::non_pas(),
                ordering: OrderingRule::Curated,
                pins: vec![
                    PoolPin {
                        exercise_id: "not-in-the-pool",
                        reason: "typo",
                    },
                    PoolPin {
                        exercise_id: "f01_singles_quarters",
                        reason: " ",
                    },
                    PoolPin {
                        exercise_id: "f01_singles_quarters",
                        reason: "duplicate",
                    },
                ],
                excludes: vec![
                    PoolExclude {
                        exercise_id: "not-in-the-pool-either",
                        reason: "typo",
                    },
                    PoolExclude {
                        exercise_id: "f01_singles_quarters",
                        reason: "conflicts with a pin",
                    },
                ],
                curated_order: vec![
                    "not-in-the-pool",
                    "f01_singles_quarters",
                    "f01_singles_quarters",
                ],
            },
            stages: vec![stage],
        };
        let errors = validate_pathway(&invalid).expect_err("invalid view rejected");
        for expected in [
            PathwayError::UnknownPinnedExercise {
                path_id: "fixture-invalid",
                exercise_id: "not-in-the-pool",
            },
            PathwayError::UnknownExcludedExercise {
                path_id: "fixture-invalid",
                exercise_id: "not-in-the-pool-either",
            },
            PathwayError::ConflictingOverride {
                path_id: "fixture-invalid",
                exercise_id: "f01_singles_quarters",
            },
            PathwayError::DuplicatePin {
                path_id: "fixture-invalid",
                exercise_id: "f01_singles_quarters",
            },
            PathwayError::DuplicateCuratedExercise {
                path_id: "fixture-invalid",
                exercise_id: "f01_singles_quarters",
            },
            PathwayError::UnknownCuratedExercise {
                path_id: "fixture-invalid",
                exercise_id: "not-in-the-pool",
            },
        ] {
            assert!(
                errors.contains(&expected),
                "missing {expected:?}: {errors:?}"
            );
        }
        assert!(errors.contains(&PathwayError::EmptyReason {
            path_id: "fixture-invalid",
            exercise_id: "f01_singles_quarters",
        }));

        // A stage grouping that leaves selected entries ungrouped is reported.
        let ungrouped = LearningPathDefinition {
            id: "fixture-ungrouped",
            title: "ungrouped",
            description: "",
            view: PoolView {
                selection: SelectionRule::non_pas(),
                ordering: OrderingRule::Curated,
                pins: Vec::new(),
                excludes: Vec::new(),
                curated_order: Vec::new(),
            },
            stages: vec![LearningStageDefinition {
                id: "empty-stage",
                title: "Empty",
                selector: StageSelector::Take(Some(0)),
                focus_skill: None,
                focus_exception: None,
            }],
        };
        let errors = validate_pathway(&ungrouped).expect_err("ungrouped entries rejected");
        assert!(
            errors
                .iter()
                .all(|error| matches!(error, PathwayError::UngroupedExercise { .. }))
        );
        assert_eq!(
            errors.len(),
            builtin_catalogue()
                .iter()
                .filter(|entry| entry.pas_number.is_none())
                .count()
        );
    }

    #[test]
    fn every_pool_exercise_has_metadata_and_difficulty_features() {
        for entry in builtin_catalogue() {
            assert_eq!(entry.metadata.stable_id, entry.id);
            assert!(!entry.metadata.skill_tags.is_empty(), "{}", entry.id);
            let profile = entry
                .metadata
                .difficulty
                .as_ref()
                .unwrap_or_else(|| panic!("{} has no difficulty profile", entry.id));
            assert!(profile.reference_bpm > 0.0);
            for composite in profile.composites() {
                assert!(composite.score <= 100);
            }
        }
        let metadata: Vec<_> = builtin_catalogue()
            .iter()
            .map(|entry| entry.metadata.clone())
            .collect();
        rudiment_core::metadata::validate_catalogue(&metadata).expect("all pool metadata is valid");
    }

    #[test]
    fn missing_and_corrupt_records_are_handled_safely() {
        let exercise = "f03_singles_triplets";
        // An unscored (aborted) record contributes nothing.
        let mut unscored = record("aborted", exercise, 99.0);
        unscored.summary.score = None;
        assert_eq!(best_gold_stars(exercise, &[unscored.clone()]), 0);
        let step = path_steps(FOUNDATIONS_ID)
            .unwrap()
            .into_iter()
            .find(|step| step.exercise_id == exercise)
            .unwrap();
        assert_eq!(step_status(&step, &[unscored]), StepStatus::Unattempted);
        // A foreign scoring version is excluded, mirroring the high-score rule.
        let mut stale = record("stale", exercise, 99.0);
        stale.scoring_version = "v3".into();
        assert_eq!(best_gold_stars(exercise, &[stale]), 0);
        // A record for a personal import (hash-keyed, non-catalogued asset)
        // never leaks into built-in steps.
        let mut personal = record("personal", "abc123", 99.0);
        personal.exercise_hash = "not-a-catalogue-hash".into();
        assert_eq!(best_gold_stars(exercise, &[personal]), 0);
    }

    #[test]
    fn pas_history_counts_from_the_existing_launch_flows() {
        // A saved PAS performance recorded through any launch flow keys to the
        // manifest's stable ID.
        let history = vec![
            record("r1", "pas01_single_stroke_roll", 99.0),
            record("r2", "pas04_multiple_bounce_roll", 99.0),
            record("r3", "pas06_double_stroke_open_roll", 99.0),
        ];
        let pas_progress = path_progress(PAS_ID, &history).unwrap();
        assert_eq!(pas_progress.completed_steps, 3);
        assert_eq!(pas_progress.total_steps, 40);
        assert_eq!(pas_progress.percent, 7.5);
        assert_eq!(
            next_recommended_step(PAS_ID, &history).unwrap().exercise_id,
            "pas16_single_paradiddle",
            "the first not-yet-3-star step in learning order is recommended"
        );
    }

    #[test]
    fn each_path_tracks_progress_independently() {
        let foundations_steps = path_steps(FOUNDATIONS_ID).unwrap();
        let pas_steps = path_steps(PAS_ID).unwrap();
        // Completing one Foundations step does not move PAS progress.
        let history = vec![record("r1", foundations_steps[0].exercise_id, 99.0)];
        assert_eq!(
            path_progress(FOUNDATIONS_ID, &history)
                .unwrap()
                .completed_steps,
            1
        );
        assert_eq!(path_progress(PAS_ID, &history).unwrap().completed_steps, 0);
        // Completing a PAS step does not move Foundations progress.
        let pas_history = vec![record("r2", pas_steps[0].exercise_id, 99.0)];
        assert_eq!(
            path_progress(FOUNDATIONS_ID, &pas_history)
                .unwrap()
                .completed_steps,
            0
        );
        assert_eq!(
            path_progress(PAS_ID, &pas_history).unwrap().completed_steps,
            1
        );
    }

    #[test]
    fn limb_independence_view_is_tagged_pool_content_with_six_content_stages() {
        let definition = path(LIMB_INDEPENDENCE_ID).expect("limb-independence path exists");
        validate_pathway(definition).expect("committed limb-independence view is valid");
        assert_eq!(definition.stages.len(), 6);
        let steps = path_steps(LIMB_INDEPENDENCE_ID).expect("steps resolve");
        assert!(!steps.is_empty());

        // Pool membership, not a private list: every step carries the primary
        // tag and the canonical metadata/difficulty vector the pathway reads.
        for step in &steps {
            let entry = catalogue_entry(step.exercise_id).expect("catalogued");
            rudiment_core::metadata::validate_exercise(&entry.metadata)
                .expect("delivered exercise metadata is valid");
            assert!(
                entry
                    .metadata
                    .skill_weight(SkillTag::LimbIndependence)
                    .is_some_and(|weight| weight >= 20),
                "{} is not limb-independence tagged",
                step.exercise_id
            );
            assert!(!entry.metadata.skill_tags.is_empty());
            assert!(entry.metadata.difficulty.is_some());
            let tempo = entry.metadata.tempo_benchmarks;
            assert!(tempo.foundation > 0);
            assert!(tempo.foundation <= tempo.gig_ready);
            assert!(tempo.gig_ready <= tempo.stretch);
            assert!(entry.pas_number.is_none());
        }

        // Stage one is the on-beat, simultaneous ostinato anchor; stage two is
        // the same setup with a moving reading line.
        let by_stage = |index: usize| -> Vec<&PathStep> {
            steps
                .iter()
                .filter(|step| step.stage_index == index)
                .collect()
        };
        let ostinato = by_stage(0);
        let reading = by_stage(1);
        assert!(!ostinato.is_empty());
        assert!(!reading.is_empty());
        for step in &ostinato {
            let features = &catalogue_entry(step.exercise_id)
                .unwrap()
                .metadata
                .difficulty
                .as_ref()
                .unwrap()
                .features;
            assert!(features.offbeat_onset_share <= 0.4, "{}", step.exercise_id);
            assert!(
                features.simultaneous_hit_share >= 0.5,
                "{}",
                step.exercise_id
            );
            assert!(features.limb_count <= 3, "{}", step.exercise_id);
        }
        for step in &reading {
            let features = &catalogue_entry(step.exercise_id)
                .unwrap()
                .metadata
                .difficulty
                .as_ref()
                .unwrap()
                .features;
            assert!(features.offbeat_onset_share >= 0.5, "{}", step.exercise_id);
            assert!(
                features.simultaneous_hit_share >= 0.3,
                "{}",
                step.exercise_id
            );
            assert!(features.limb_count <= 3, "{}", step.exercise_id);
        }

        // Stage three spreads the offbeat line over three alternating limbs.
        let third = by_stage(2);
        assert!(!third.is_empty());
        for step in &third {
            let features = &catalogue_entry(step.exercise_id)
                .unwrap()
                .metadata
                .difficulty
                .as_ref()
                .unwrap()
                .features;
            assert!(features.offbeat_onset_share >= 0.4, "{}", step.exercise_id);
            assert!(
                features.simultaneous_hit_share <= 0.3,
                "{}",
                step.exercise_id
            );
            assert_eq!(features.limb_count, 3, "{}", step.exercise_id);
        }

        // Stage four is the sustained three-limb coordination pyramids: deeper
        // subdivision and a stronger ostinato anchor than the warm-ups, still
        // without a fourth limb.
        let pyramid = by_stage(3);
        assert!(!pyramid.is_empty());
        for step in &pyramid {
            let features = &catalogue_entry(step.exercise_id)
                .unwrap()
                .metadata
                .difficulty
                .as_ref()
                .unwrap()
                .features;
            assert!(features.subdivision_depth >= 4, "{}", step.exercise_id);
            assert_eq!(features.limb_count, 3, "{}", step.exercise_id);
            assert!(features.ostinato_load >= 0.9, "{}", step.exercise_id);
        }

        // Stages five and six add the pedal fourth limb. Stage five still
        // strikes together often; stage six is the displaced advanced ostinato.
        let pedal = by_stage(4);
        let advanced = by_stage(5);
        assert!(!pedal.is_empty());
        assert!(!advanced.is_empty());
        for step in &pedal {
            let entry = catalogue_entry(step.exercise_id).unwrap();
            let features = &entry.metadata.difficulty.as_ref().unwrap().features;
            assert!(features.limb_count >= 4, "{}", step.exercise_id);
            assert!(features.independent_patterns >= 4, "{}", step.exercise_id);
            assert!(
                features.simultaneous_hit_share >= 0.5,
                "{}",
                step.exercise_id
            );
            assert!(
                entry
                    .metadata
                    .equipment
                    .required
                    .contains(&Equipment::HiHatPedal),
                "{} must gate on pool equipment metadata",
                step.exercise_id
            );
        }
        for step in &advanced {
            let entry = catalogue_entry(step.exercise_id).unwrap();
            let features = &entry.metadata.difficulty.as_ref().unwrap().features;
            assert!(features.limb_count >= 4, "{}", step.exercise_id);
            assert!(features.independent_patterns >= 4, "{}", step.exercise_id);
            assert!(features.ostinato_load >= 0.9, "{}", step.exercise_id);
            assert!(
                features.displaced_accent_share >= 0.5,
                "{}",
                step.exercise_id
            );
            assert!(
                entry
                    .metadata
                    .equipment
                    .required
                    .contains(&Equipment::HiHatPedal),
                "{} must gate on pool equipment metadata",
                step.exercise_id
            );
        }

        // Independent-pattern count rises from the alternating three-limb stage
        // to the pedal four-limb stages, and the two pedal stages deliberately
        // contrast a simultaneous-heavy coordination drill with an
        // alternating-heavy displaced ostinato.
        let independent = |stage: &[&PathStep]| -> Vec<u8> {
            stage
                .iter()
                .map(|step| {
                    catalogue_entry(step.exercise_id)
                        .unwrap()
                        .metadata
                        .difficulty
                        .as_ref()
                        .unwrap()
                        .features
                        .independent_patterns
                })
                .collect()
        };
        let third_patterns = independent(&third);
        let pedal_patterns = independent(&pedal);
        assert!(
            pedal_patterns.iter().min() > third_patterns.iter().max(),
            "independent-pattern count must increase from stage 3 to 5: \
             {third_patterns:?} -> {pedal_patterns:?}"
        );
        let simultaneous = |stage: &[&PathStep]| -> Vec<f64> {
            stage
                .iter()
                .map(|step| {
                    catalogue_entry(step.exercise_id)
                        .unwrap()
                        .metadata
                        .difficulty
                        .as_ref()
                        .unwrap()
                        .features
                        .simultaneous_hit_share
                })
                .collect()
        };
        assert!(simultaneous(&pedal).iter().any(|share| *share >= 0.5));
        assert!(simultaneous(&advanced).iter().any(|share| *share <= 0.3));

        // Ostinato and reading-line structure are recorded separately instead
        // of collapsing into one coordination value.
        let anchor = catalogue_entry(ostinato[0].exercise_id)
            .unwrap()
            .metadata
            .difficulty
            .as_ref()
            .unwrap()
            .features
            .clone();
        assert!(anchor.ostinato_load > 0.0);
        assert!(
            reading.iter().any(|step| {
                catalogue_entry(step.exercise_id)
                    .unwrap()
                    .metadata
                    .difficulty
                    .as_ref()
                    .unwrap()
                    .features
                    .reading_line_load
                    > 0.0
            }),
            "the reading stage must carry reading-line load"
        );
    }

    #[test]
    fn limb_independence_later_stages_are_ordered_or_pinned() {
        let definition = path(LIMB_INDEPENDENCE_ID).expect("limb-independence path exists");
        let steps = steps_of(definition);
        let stage_mean = |index: usize| -> f64 {
            let scores: Vec<f64> = steps
                .iter()
                .filter(|step| step.stage_index == index)
                .filter_map(|step| {
                    let profile = catalogue_entry(step.exercise_id)?
                        .metadata
                        .difficulty
                        .as_ref()?;
                    Some(f64::from(
                        profile.composite(SkillTag::LimbIndependence).score,
                    ))
                })
                .collect();
            assert!(!scores.is_empty(), "stage {index} has no scored steps");
            scores.iter().sum::<f64>() / scores.len() as f64
        };
        let mut earlier_max = stage_mean(0);
        for index in 1..definition.stages.len() {
            let stage = &definition.stages[index];
            let mean = stage_mean(index);
            assert!(
                mean > earlier_max || stage.focus_exception.is_some(),
                "{} composite {mean} does not exceed the earlier stages' {earlier_max}",
                stage.id
            );
            earlier_max = earlier_max.max(mean);
        }
        assert!(
            stage_mean(4) > stage_mean(3),
            "the pedal coordination stage must outrank the three-limb pyramid"
        );
        assert!(
            stage_mean(5) > stage_mean(3),
            "the advanced ostinato must outrank the three-limb pyramid"
        );
    }

    #[test]
    fn limb_independence_pedal_stages_gate_on_pool_metadata_with_non_pedal_fallback() {
        let steps = path_steps(LIMB_INDEPENDENCE_ID).expect("limb-independence steps");
        let pedal_steps: Vec<&PathStep> =
            steps.iter().filter(|step| step.stage_index >= 4).collect();
        assert!(!pedal_steps.is_empty());

        for step in &pedal_steps {
            let entry = catalogue_entry(step.exercise_id).expect("catalogued");
            let profile = &entry.metadata.equipment;
            // The pedal requirement is canonical pool metadata, not a
            // pathway-local flag.
            assert!(
                profile.required.contains(&Equipment::HiHatPedal),
                "{} does not require a hi-hat pedal",
                step.exercise_id
            );
            // A learner without a pedal can still be offered the exercise
            // through its documented practice-pad fallback...
            assert!(equipment_satisfied(profile, &[Equipment::PracticePad]));
            let fallback = equipment_fallback(profile, &[Equipment::PracticePad])
                .expect("practice-pad fallback is available");
            assert!(fallback.equipment.contains(&Equipment::PracticePad));
            // ...but not with no equipment at all, and no fallback is reported
            // when the real setup is present.
            assert!(!equipment_satisfied(profile, &[]));
            assert!(equipment_fallback(profile, &[]).is_none());
            let full_setup: Vec<Equipment> = profile
                .required
                .iter()
                .copied()
                .chain([Equipment::PracticePad])
                .collect();
            assert!(equipment_satisfied(profile, &full_setup));
            assert!(equipment_fallback(profile, &full_setup).is_none());
        }

        // The fallback is applied through the pathway's view resolution: with
        // only a practice pad the pedal stages remain selected, and with no
        // equipment the path resolves to nothing.
        let with_pad = path_steps_with_equipment(LIMB_INDEPENDENCE_ID, &[Equipment::PracticePad])
            .expect("equipped steps");
        for step in &pedal_steps {
            assert!(
                with_pad
                    .iter()
                    .any(|candidate| candidate.exercise_id == step.exercise_id),
                "{} dropped despite its non-pedal fallback",
                step.exercise_id
            );
        }
        assert!(
            path_steps_with_equipment(LIMB_INDEPENDENCE_ID, &[])
                .expect("equipped steps")
                .is_empty(),
            "no exercise is playable with no equipment"
        );
    }

    #[test]
    fn limb_independence_reuses_foundations_exercises_with_shared_mastery() {
        // One plain ostinato drill and the pedal four-limb capstone: mastery is
        // stored once per exercise, so it counts in every pathway that reuses it.
        for exercise in [
            "f07_singles_kick_quarters",
            "w08_advanced_coordination_pyramid",
        ] {
            assert!(
                path_steps(FOUNDATIONS_ID)
                    .expect("foundations steps")
                    .iter()
                    .any(|foundation| foundation.exercise_id == exercise),
                "{exercise} is not reused from Foundations"
            );
            let history = vec![record("done", exercise, 99.0)];
            for path_id in [FOUNDATIONS_ID, LIMB_INDEPENDENCE_ID] {
                let step = path_steps(path_id)
                    .expect("steps")
                    .into_iter()
                    .find(|step| step.exercise_id == exercise)
                    .expect("exercise is a step in both paths");
                assert_eq!(step_status(&step, &history), StepStatus::Completed);
            }
        }
    }

    #[test]
    fn groove_view_is_tagged_pool_content_with_four_content_stages() {
        let definition = path(GROOVE_ID).expect("groove path exists");
        validate_pathway(definition).expect("committed groove view is valid");
        assert_eq!(definition.stages.len(), 4);
        let steps = path_steps(GROOVE_ID).expect("steps resolve");
        assert!(!steps.is_empty());

        // Pool membership, not a private list: every step carries the primary
        // tag and the canonical metadata/difficulty vector the pathway reads.
        for step in &steps {
            let entry = catalogue_entry(step.exercise_id).expect("catalogued");
            assert!(
                entry
                    .metadata
                    .skill_weight(SkillTag::Groove)
                    .is_some_and(|weight| weight >= 20),
                "{} is not groove tagged",
                step.exercise_id
            );
            assert!(!entry.metadata.skill_tags.is_empty());
            assert!(entry.metadata.difficulty.is_some());
            assert!(!entry.metadata.prerequisites.is_empty());
            let tempo = entry.metadata.tempo_benchmarks;
            assert!(tempo.foundation > 0);
            assert!(tempo.foundation <= tempo.gig_ready);
            assert!(tempo.gig_ready <= tempo.stretch);
            assert!(entry.pas_number.is_none());
        }

        fn features(step: &PathStep) -> &'static rudiment_core::difficulty::DifficultyFeatures {
            &catalogue_entry(step.exercise_id)
                .expect("catalogued")
                .metadata
                .difficulty
                .as_ref()
                .expect("profiled")
                .features
        }

        // Stages are grouped by content: quarter-note backbeat, steady eighth
        // hat with the kick on the beat, kick placement variation, then snare
        // dynamics.
        let by_stage = |index: usize| -> Vec<&PathStep> {
            steps
                .iter()
                .filter(|step| step.stage_index == index)
                .collect()
        };
        let backbeat = by_stage(0);
        let steady_hat = by_stage(1);
        let kick_variation = by_stage(2);
        let dynamics = by_stage(3);
        for stage in [&backbeat, &steady_hat, &kick_variation, &dynamics] {
            assert!(!stage.is_empty(), "every groove stage has content");
        }
        for step in &backbeat {
            assert!(
                features(step).subdivision_depth <= 1,
                "{}",
                step.exercise_id
            );
            assert!(
                features(step).simultaneous_hit_share >= 0.5,
                "{}",
                step.exercise_id
            );
        }
        for step in &steady_hat {
            assert!(
                features(step).subdivision_depth >= 2,
                "{}",
                step.exercise_id
            );
            assert!(
                features(step).offbeat_onset_share <= 0.35,
                "{}",
                step.exercise_id
            );
            assert!(features(step).limb_count <= 3, "{}", step.exercise_id);
        }
        for step in &kick_variation {
            assert!(
                features(step).offbeat_onset_share >= 0.35,
                "{}",
                step.exercise_id
            );
            // Placement varies before dynamics: no accent/ghost contrast yet.
            assert!(
                features(step).accent_ghost_contrast <= 0.1,
                "{}",
                step.exercise_id
            );
            assert!(features(step).limb_count >= 3, "{}", step.exercise_id);
        }
        for step in &dynamics {
            assert!(
                features(step).accent_ghost_contrast >= 0.2,
                "{}",
                step.exercise_id
            );
        }

        // One principal dimension at a time: kick placement raises the offbeat
        // share over the steady-hat stage, and dynamics raise accent/ghost
        // contrast over the placement stage.
        let mean = |stage: &[&PathStep], feature: DifficultyFeature| -> f64 {
            stage
                .iter()
                .map(|step| features(step).value(feature))
                .sum::<f64>()
                / stage.len() as f64
        };
        assert!(
            mean(&kick_variation, DifficultyFeature::OffbeatOnsetShare)
                > mean(&steady_hat, DifficultyFeature::OffbeatOnsetShare)
        );
        assert!(
            mean(&dynamics, DifficultyFeature::AccentGhostContrast)
                > mean(&kick_variation, DifficultyFeature::AccentGhostContrast)
        );

        // Stage ordering follows the groove composite; no stage needs a pinned
        // exception because each mean exceeds the previous one.
        let stage_mean = |stage: &[&PathStep]| -> f64 {
            stage
                .iter()
                .map(|step| {
                    f64::from(
                        catalogue_entry(step.exercise_id)
                            .unwrap()
                            .metadata
                            .difficulty
                            .as_ref()
                            .unwrap()
                            .composite(SkillTag::Groove)
                            .score,
                    )
                })
                .sum::<f64>()
                / stage.len() as f64
        };
        let means = [
            stage_mean(&backbeat),
            stage_mean(&steady_hat),
            stage_mean(&kick_variation),
            stage_mean(&dynamics),
        ];
        assert!(
            means.windows(2).all(|pair| pair[0] < pair[1]),
            "groove stage composites must rise: {means:?}"
        );
        assert!(
            definition
                .stages
                .iter()
                .all(|stage| stage.focus_exception.is_none()),
            "no groove stage currently departs from its composite order"
        );
    }

    #[test]
    fn groove_dynamics_stage_records_velocity_assessment_in_metadata() {
        let steps = path_steps(GROOVE_ID).expect("steps resolve");
        let dynamics: Vec<&PathStep> = steps.iter().filter(|step| step.stage_index == 3).collect();
        assert!(!dynamics.is_empty());
        let mut techniques = std::collections::BTreeSet::new();
        for step in &dynamics {
            let entry = catalogue_entry(step.exercise_id).expect("catalogued");
            let profile = entry
                .metadata
                .difficulty
                .as_ref()
                .expect("canonical difficulty vector");
            // Velocity assessment lives in the canonical difficulty vector,
            // not only in prose: both dynamic features are present and
            // non-zero, and they contribute to the groove composite.
            assert!(
                profile.features.velocity_spread > 0.0,
                "{}",
                step.exercise_id
            );
            assert!(
                profile.features.accent_ghost_contrast > 0.0,
                "{}",
                step.exercise_id
            );
            let contributions = profile.composite(SkillTag::Groove).contributions;
            for feature in [
                DifficultyFeature::VelocitySpread,
                DifficultyFeature::AccentGhostContrast,
            ] {
                let contribution = contributions
                    .iter()
                    .find(|item| item.feature == feature)
                    .unwrap_or_else(|| panic!("{} lacks {feature:?}", step.exercise_id));
                assert!(contribution.weight > 0.0);
                assert!(contribution.normalized_value > 0.0);
            }
            techniques.extend(entry.metadata.technique_tags.iter().map(String::as_str));
        }
        // Both halves of the dynamic dimension are represented: accent
        // placement and ghost-note control.
        assert!(techniques.contains("accents"), "{techniques:?}");
        assert!(techniques.contains("ghost notes"), "{techniques:?}");
    }

    #[test]
    fn groove_reuses_foundations_exercises_with_shared_mastery() {
        let exercise = path_steps(GROOVE_ID)
            .expect("groove steps")
            .into_iter()
            .map(|step| step.exercise_id)
            .find(|exercise_id| {
                path_steps(FOUNDATIONS_ID)
                    .expect("foundations steps")
                    .iter()
                    .any(|foundation| foundation.exercise_id == *exercise_id)
            })
            .expect("expected at least one reused exercise");
        let history = vec![record("done", exercise, 99.0)];
        for path_id in [FOUNDATIONS_ID, SYNCOPATION_ID, GROOVE_ID] {
            let step = path_steps(path_id)
                .expect("steps")
                .into_iter()
                .find(|step| step.exercise_id == exercise)
                .expect("exercise is a step in every reusing path");
            assert_eq!(step_status(&step, &history), StepStatus::Completed);
        }
    }
}
