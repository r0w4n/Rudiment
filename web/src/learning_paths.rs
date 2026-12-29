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

mod foundations;
mod groove;
mod limb_independence;
mod pas;
mod syncopation;

use foundations::foundations_definition;
use groove::groove_definition;
use limb_independence::limb_independence_definition;
use pas::pas_definition;
use syncopation::syncopation_definition;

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
    /// Optional binding to the versioned interleaved stage programme (#717).
    /// Focused paths leave this `None`; the stage map UI resolves the bound
    /// programme through the same catalogue and history selectors.
    pub stage_programme: Option<StageProgrammeBinding>,
    /// Authored relative order for each teaching family. Under composite
    /// ordering each listed block sorts at its first entry's difficulty
    /// position, in block order, so an extended variant cannot overtake the
    /// entry it extends when the composite scores them backwards. It orders
    /// the view; it does not decide membership.
    pub family_order: Vec<&'static [&'static str]>,
}

/// Versioned binding from a canonical pool view to a stage programme.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StageProgrammeBinding {
    pub key: &'static str,
    pub version: u16,
}

/// Stable occurrence role inside the interleaved stage programme.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StageOccurrenceRole {
    FirstTeaching,
    ConsolidationApplication,
    Revisit,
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

    /// Only the entries named in the view's curated order.
    ///
    /// This is a positive membership rule, so a view's curated sequence is the
    /// single source of truth for both its members and their order. A larger
    /// pool cannot silently expand it.
    pub const fn curated() -> Self {
        Self {
            source: PoolSource::Curated,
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

    fn matches(&self, entry: &BuiltinRudiment, curated_order: &[&'static str]) -> bool {
        let source_matches = match self.source {
            PoolSource::Any => true,
            PoolSource::Pas => entry.pas_number.is_some(),
            PoolSource::NonPas => entry.pas_number.is_none(),
            PoolSource::Curated => curated_order.iter().any(|id| entry.id == *id),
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
    /// Only entries named in the view's curated order.
    Curated,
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
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PathStep {
    pub path_id: &'static str,
    pub stage_id: String,
    /// Zero-based stage index within the path.
    pub stage_index: usize,
    /// Zero-based position across the whole path.
    pub position: usize,
    pub exercise_id: &'static str,
    /// Official PAS number when the step is a PAS rudiment.
    pub pas_number: Option<u32>,
    /// Stable stage key when the step comes from the stage programme.
    pub stage_key: Option<String>,
    /// Stable occurrence key when the step comes from the stage programme.
    pub occurrence_key: Option<String>,
    /// Occurrence role: first teaching, consolidation or explicit revisit.
    pub role: Option<StageOccurrenceRole>,
    /// Intended skill taken from the exercise's authored skill weights.
    pub intended_skill: Option<SkillTag>,
    /// Explicit revisit objective for a revisit occurrence.
    pub revisit_objective: Option<String>,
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
    UnknownFamilyExercise {
        path_id: &'static str,
        exercise_id: &'static str,
    },
    DuplicateFamilyExercise {
        path_id: &'static str,
        exercise_id: &'static str,
    },
    FamilyExerciseNotSelected {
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
/// Stable path-like handle for the published Zero to Hero stage journey.
/// The five focused paths stay unchanged in [`learning_paths`].
pub const STAGE_JOURNEY_ID: &str = "zero-to-hero-stages";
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

/// Restore a saved pathway identifier only when it still names a current
/// committed path (including the Zero to Hero stage journey). Retired or
/// unknown saved identifiers recover safely as `None` instead of breaking
/// startup or leaving a stale active highlight.
pub fn restore_active_pathway(saved: Option<String>) -> Option<String> {
    saved.filter(|id| path(id).is_some())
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

/// The published Zero to Hero stage journey view (stages 0–10). This is a
/// path-like handle over the canonical catalogue for the existing library,
/// launch, results and Continue flow; it is not one of the five focused paths.
pub fn stage_journey_definition() -> &'static LearningPathDefinition {
    static JOURNEY: std::sync::OnceLock<LearningPathDefinition> = std::sync::OnceLock::new();
    JOURNEY.get_or_init(|| LearningPathDefinition {
        id: STAGE_JOURNEY_ID,
        title: "Zero to Hero",
        description: "Start from a quarter-note pulse and play through the Zero to Hero stages: subdivisions, rests and feet, backbeat, displacement and dynamics, then phrases and fills, independent systems, contrasting feels and orchestration, compound time and swing, and comping and coordination.",
        view: crate::stage_programme::stage_programme_pool_view(),
        stages: vec![
            LearningStageDefinition {
                id: "pulse",
                title: "Pulse",
                selector: StageSelector::Take(None),
                focus_skill: Some(SkillTag::Rudiments),
                focus_exception: None,
            },
            LearningStageDefinition {
                id: "subdivisions",
                title: "Subdivisions",
                selector: StageSelector::Take(None),
                focus_skill: Some(SkillTag::Rudiments),
                focus_exception: None,
            },
            LearningStageDefinition {
                id: "rests-and-feet",
                title: "Rests and feet",
                selector: StageSelector::Take(None),
                focus_skill: Some(SkillTag::Reading),
                focus_exception: None,
            },
            LearningStageDefinition {
                id: "backbeat",
                title: "Backbeat",
                selector: StageSelector::Take(None),
                focus_skill: Some(SkillTag::Groove),
                focus_exception: None,
            },
            LearningStageDefinition {
                id: "displacement-and-dynamics",
                title: "Displacement and dynamics",
                selector: StageSelector::Take(None),
                focus_skill: Some(SkillTag::Syncopation),
                focus_exception: None,
            },
            LearningStageDefinition {
                id: "phrases-and-fills",
                title: "Phrases and fills",
                selector: StageSelector::Take(None),
                focus_skill: Some(SkillTag::Fills),
                focus_exception: None,
            },
            LearningStageDefinition {
                id: "independent-systems",
                title: "Independent systems",
                selector: StageSelector::Take(None),
                focus_skill: Some(SkillTag::LimbIndependence),
                focus_exception: None,
            },
            LearningStageDefinition {
                id: "contrasting-feels",
                title: "Contrasting feels and orchestration",
                selector: StageSelector::Take(None),
                focus_skill: Some(SkillTag::Groove),
                focus_exception: None,
            },
            LearningStageDefinition {
                id: "compound-time-and-swing",
                title: "Compound time and swing",
                selector: StageSelector::Take(None),
                focus_skill: Some(SkillTag::Groove),
                focus_exception: None,
            },
            LearningStageDefinition {
                id: "comping-and-coordination",
                title: "Comping and coordination",
                selector: StageSelector::Take(None),
                focus_skill: Some(SkillTag::Groove),
                focus_exception: None,
            },
            LearningStageDefinition {
                id: "integrated-performances",
                title: "Integrated performances",
                selector: StageSelector::Take(None),
                focus_skill: Some(SkillTag::Fills),
                focus_exception: None,
            },
        ],
    })
}

/// A committed focused path or the published Zero to Hero journey by its
/// stable ID.
pub fn path(path_id: &str) -> Option<&'static LearningPathDefinition> {
    if path_id == STAGE_JOURNEY_ID {
        return Some(stage_journey_definition());
    }
    learning_paths()
        .iter()
        .find(|candidate| candidate.id == path_id)
}

/// The catalogue entry backing a canonical built-in exercise ID.
pub fn catalogue_entry(exercise_id: &str) -> Option<&'static BuiltinRudiment> {
    catalogue_entry_in(builtin_catalogue(), exercise_id)
}

fn catalogue_entry_in(
    catalogue: &'static [BuiltinRudiment],
    exercise_id: &str,
) -> Option<&'static BuiltinRudiment> {
    catalogue.iter().find(|entry| entry.id == exercise_id)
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
    view_entries_in(view, builtin_catalogue())
}

fn view_entries_in(
    view: &PoolView,
    catalogue: &'static [BuiltinRudiment],
) -> Vec<&'static BuiltinRudiment> {
    let mut entries: Vec<&'static BuiltinRudiment> = catalogue
        .iter()
        .filter(|entry| {
            !crate::catalogue::is_assessment_only(entry)
                && view.selection.matches(entry, &view.curated_order)
        })
        .collect();

    // Pins are explicit inclusions: they may add an entry the rule did not
    // select, but a later exclusion still removes it.
    for pin in &view.pins {
        if let Some(entry) = catalogue_entry_in(catalogue, pin.exercise_id)
            && !crate::catalogue::is_assessment_only(entry)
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

    // Each authored family keeps its head entry's position and internal
    // order, so an extended variant never overtakes the entry it extends.
    // Every entry maps to one fixed key, which keeps the comparison a total
    // order even when two families share an anchor score.
    let family_anchors: Vec<(u8, u8)> = match view.ordering {
        OrderingRule::Composite(skill) => view
            .family_order
            .iter()
            .map(|block| {
                block
                    .first()
                    .and_then(|id| catalogue_entry_in(catalogue, id))
                    .map(|entry| composite_key(entry, skill))
                    .unwrap_or((1, 0))
            })
            .collect(),
        OrderingRule::Curated => Vec::new(),
    };
    let family_rank = |id: &str| {
        view.family_order
            .iter()
            .enumerate()
            .find_map(|(block_index, block)| {
                block
                    .iter()
                    .position(|candidate| *candidate == id)
                    .map(|rank| (block_index, rank))
            })
    };
    entries.sort_by(|left, right| {
        let primary = match view.ordering {
            OrderingRule::Curated => std::cmp::Ordering::Equal,
            OrderingRule::Composite(skill) => {
                let key = |entry: &BuiltinRudiment| match family_rank(&entry.id) {
                    Some((block_index, rank)) => (family_anchors[block_index], block_index, rank),
                    None => (composite_key(entry, skill), usize::MAX, usize::MAX),
                };
                key(left).cmp(&key(right))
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
    steps_of_in(definition, builtin_catalogue())
}

fn steps_of_in(
    definition: &LearningPathDefinition,
    catalogue: &'static [BuiltinRudiment],
) -> Vec<PathStep> {
    if definition.id == STAGE_JOURNEY_ID {
        return crate::stage_programme::resolve_stage_programme(
            crate::stage_programme::stage_programme(),
            catalogue,
        )
        .expect("committed stage journey resolves");
    }
    let entries = view_entries_in(&definition.view, catalogue);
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
            stage_id: definition.stages[stage_index].id.to_string(),
            stage_index,
            position,
            exercise_id: entry.id.as_str(),
            pas_number: entry.pas_number,
            stage_key: Some(definition.stages[stage_index].id.to_string()),
            occurrence_key: None,
            role: None,
            intended_skill: definition.stages[stage_index].focus_skill,
            revisit_objective: None,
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
    Some(steps_with_equipment(
        definition,
        available,
        builtin_catalogue(),
    ))
}

fn steps_with_equipment(
    definition: &LearningPathDefinition,
    available: &[Equipment],
    catalogue: &'static [BuiltinRudiment],
) -> Vec<PathStep> {
    let mut steps = steps_of_in(definition, catalogue);
    steps.retain(|step| {
        catalogue_entry_in(catalogue, step.exercise_id)
            .is_some_and(|entry| equipment_satisfied(&entry.metadata.equipment, available))
    });
    for (position, step) in steps.iter_mut().enumerate() {
        step.position = position;
    }
    steps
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
    // A record that explicitly carries Practice mode is not performance
    // evidence (issue 780). Records written before the mode field existed
    // deserialise to the default Practice with schema_version 0; keep those
    // legacy performances eligible.
    let performance_evidence =
        session.mode == crate::AppMode::Performance || session.schema_version == 0;
    session.scoring_version == SCORING_VERSION
        && session.summary.score.is_some()
        && performance_evidence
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
    best_scored_stars_in(exercise_id, history, builtin_catalogue())
}

fn best_scored_stars_in(
    exercise_id: &str,
    history: &[SessionRecord],
    catalogue: &'static [BuiltinRudiment],
) -> Option<u8> {
    let entry = catalogue_entry_in(catalogue, exercise_id)?;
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
    prerequisites_met_in(exercise_id, history, builtin_catalogue())
}

fn prerequisites_met_in(
    exercise_id: &str,
    history: &[SessionRecord],
    catalogue: &'static [BuiltinRudiment],
) -> bool {
    catalogue_entry_in(catalogue, exercise_id).is_some_and(|entry| {
        entry.metadata.prerequisites.iter().all(|prerequisite| {
            best_scored_stars_in(prerequisite, history, catalogue).unwrap_or(0) >= 3
        })
    })
}

/// Status of one resolved step against the saved history.
pub fn step_status(step: &PathStep, history: &[SessionRecord]) -> StepStatus {
    step_status_in(step, history, builtin_catalogue())
}

fn step_status_in(
    step: &PathStep,
    history: &[SessionRecord],
    catalogue: &'static [BuiltinRudiment],
) -> StepStatus {
    let stars = best_scored_stars_in(step.exercise_id, history, catalogue);
    // A revisit asks for the same notes under a changed demand. Base-exercise
    // mastery does not prove that changed demand was played (issue 779), so a
    // revisit step is never completed by the primary performance's stars; it
    // is shown as optional maintenance with the prior best visible.
    if step.role == Some(StageOccurrenceRole::Revisit) {
        return match stars {
            Some(best_stars) if best_stars > 0 => StepStatus::Attempted { best_stars },
            _ => StepStatus::Unattempted,
        };
    }
    match stars {
        Some(stars) if stars >= 3 => StepStatus::Completed,
        Some(best_stars) => StepStatus::Attempted { best_stars },
        None => StepStatus::Unattempted,
    }
}

fn progress_of(definition: &LearningPathDefinition, history: &[SessionRecord]) -> PathProgress {
    progress_of_in(definition, history, builtin_catalogue())
}

fn progress_of_in(
    definition: &LearningPathDefinition,
    history: &[SessionRecord],
    catalogue: &'static [BuiltinRudiment],
) -> PathProgress {
    let steps = steps_of_in(definition, catalogue);
    // Optional revisits are counted once through their primary occurrence
    // (issue 779): they neither add a second completion nor inflate the
    // denominator with a step that base mastery cannot complete.
    let countable: Vec<&PathStep> = steps
        .iter()
        .filter(|step| step.role != Some(StageOccurrenceRole::Revisit))
        .collect();
    let total_steps = countable.len();
    let completed_steps = countable
        .iter()
        .filter(|step| step_status_in(step, history, catalogue) == StepStatus::Completed)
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
    next_recommended_step_of_in(definition, history, available, builtin_catalogue())
}

fn next_recommended_step_of_in(
    definition: &LearningPathDefinition,
    history: &[SessionRecord],
    available: &[Equipment],
    catalogue: &'static [BuiltinRudiment],
) -> Option<PathStep> {
    steps_of_in(definition, catalogue).into_iter().find(|step| {
        // Optional revisits reference prior mastery instead of becoming the
        // next required step (issue 779), so they never displace the next
        // primary exercise.
        step.role != Some(StageOccurrenceRole::Revisit)
            && step_status_in(step, history, catalogue) != StepStatus::Completed
            && catalogue_entry_in(catalogue, step.exercise_id)
                .is_some_and(|entry| equipment_satisfied(&entry.metadata.equipment, available))
            && prerequisites_met_in(step.exercise_id, history, catalogue)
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
    validate_pathway_in(definition, builtin_catalogue())
}

fn validate_pathway_in(
    definition: &LearningPathDefinition,
    catalogue: &'static [BuiltinRudiment],
) -> Result<(), Vec<PathwayError>> {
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

        // Curated order may decide membership (for a curated selection rule)
        // or only rank view members; pins can contribute curated entries the
        // selection rule did not match, while an excluded entry is not part of
        // the view at all.
        let entries = view_entries_in(view, catalogue);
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
            match catalogue_entry_in(catalogue, exercise_id) {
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

        let mut family = std::collections::HashSet::new();
        for block in &view.family_order {
            for exercise_id in *block {
                if !family.insert(*exercise_id) {
                    errors.push(PathwayError::DuplicateFamilyExercise {
                        path_id,
                        exercise_id,
                    });
                }
                match catalogue_entry_in(catalogue, exercise_id) {
                    None => errors.push(PathwayError::UnknownFamilyExercise {
                        path_id,
                        exercise_id,
                    }),
                    Some(_) if !members.contains(*exercise_id) => {
                        errors.push(PathwayError::FamilyExerciseNotSelected {
                            path_id,
                            exercise_id,
                        });
                    }
                    Some(_) => {}
                }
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
            if catalogue_entry_in(catalogue, pin.exercise_id).is_none() {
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
            if catalogue_entry_in(catalogue, exclude.exercise_id).is_none() {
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
                family_order: Vec::new(),
                curated_order: exercise_ids.to_vec(),
                stage_programme: None,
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

    /// A view whose membership comes exclusively from its curated order.
    fn curated_fixture(id: &'static str, exercise_ids: &[&'static str]) -> LearningPathDefinition {
        LearningPathDefinition {
            id,
            title: id,
            description: "test fixture",
            view: PoolView {
                selection: SelectionRule::curated(),
                ordering: OrderingRule::Curated,
                pins: Vec::new(),
                excludes: Vec::new(),
                family_order: Vec::new(),
                curated_order: exercise_ids.to_vec(),
                stage_programme: None,
            },
            stages: vec![LearningStageDefinition {
                id: "curated-stage",
                title: "Curated",
                selector: StageSelector::Take(None),
                focus_skill: None,
                focus_exception: None,
            }],
        }
    }

    /// Synthetic non-PAS specialists inserted around the legacy entries. They
    /// are test-only records, never additions to the shipped catalogue.
    const SYNTHETIC_SPECIALIST_IDS: [&str; 3] = [
        "specialist-before-legacy",
        "specialist-within-legacy",
        "specialist-after-legacy",
    ];

    fn synthetic_specialist(id: &'static str) -> BuiltinRudiment {
        let mut entry = catalogue_entry("single-paradiddle")
            .expect("startup paradiddle is catalogued")
            .clone();
        entry.id = id.to_string();
        entry.title = format!("Synthetic specialist {id}");
        entry.description = "Test-only specialist exercise.".into();
        entry.metadata.stable_id = id.to_string();
        entry.metadata.prerequisites.clear();
        entry.metadata.skill_tags = vec![
            WeightedSkillTag::new(SkillTag::Syncopation, 80),
            WeightedSkillTag::new(SkillTag::Rudiments, 40),
        ];
        entry.sha256 = format!("synthetic-{id}");
        entry.pas_number = None;
        entry.pas_family = None;
        entry.pas_tier = None;
        entry.pas_tier_order = None;
        entry.pas_learning_order = None;
        entry.authoring_profile = Some(synthetic_specialist_profile(id));
        entry
    }

    /// A valid authoring profile for a test-only specialist. It annotates an
    /// ID that already exists in the test catalogue; it never adds one.
    fn synthetic_specialist_profile(
        id: &'static str,
    ) -> rudiment_core::authoring::ExerciseAuthoringProfile {
        use rudiment_core::authoring::{
            AUTHORING_SCHEMA_VERSION, Authorship, BeatOffset, DeclaredPattern, DifficultyDimension,
            EventRef, EventSelector, ExerciseAuthoringProfile, ExpectedAttack, ExpectedSilence,
            Grid, InapplicableField, LearningRole, Limb, LimbAssignment, LineRole, Meter,
            NotationIntent, ParentEdit, PedagogicalMethod, ProfileField, SystemCycle,
        };
        let reading = EventRef::new(1, BeatOffset::new(0, 1), 38);
        ExerciseAuthoringProfile {
            schema_version: AUTHORING_SCHEMA_VERSION,
            exercise_id: id.into(),
            family_id: "synthetic-specialist-family".into(),
            pedagogical_method: PedagogicalMethod::Groove,
            learning_objective: "Read an isolated offbeat".into(),
            role: LearningRole::Teaching,
            progression_parent: Some("single-paradiddle".into()),
            learner_prerequisite: None,
            assessment_reference: None,
            implementation_blocker: None,
            primary_dimension: DifficultyDimension::Offbeat,
            fixed_dimensions: std::collections::BTreeMap::from([(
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
            expected_silences: Vec::<ExpectedSilence>::new(),
            reading_event_selector: EventSelector {
                description: "The reading line".into(),
                events: vec![reading.clone()],
            },
            system_cycle: None::<SystemCycle>,
            limb_assignments: vec![LimbAssignment {
                event: reading,
                limb: Limb::Rh,
            }],
            fixed_limbs: Vec::new(),
            reading_limb: None,
            declared_patterns: Vec::<DeclaredPattern>::new(),
            notation_intent: NotationIntent {
                rest_or_tie: "Rest on the omitted position".into(),
                sticking: "Show the assigned limb".into(),
                articulation: "No added articulation".into(),
                rendering_verification: "Compare the engraving with the declared events".into(),
            },
            expected_parent_edit: Some(ParentEdit {
                summary: "Move one onset off the beat".into(),
                invariants: vec!["Keep the subdivision unchanged".into()],
            }),
            authorship: Authorship {
                author: "Rudiment tests".into(),
                provenance: "Test-only synthetic specialist".into(),
                originality: "Original test fixture".into(),
            },
            inapplicable_fields: vec![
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
            ],
        }
    }

    /// The real catalogue plus three synthetic specialists inserted before,
    /// within and after the legacy entries. Reusable across pathway tests so
    /// they all exercise the same view and stage logic as production.
    fn specialist_test_catalogue() -> &'static [BuiltinRudiment] {
        static CATALOGUE: std::sync::OnceLock<Vec<BuiltinRudiment>> = std::sync::OnceLock::new();
        CATALOGUE.get_or_init(|| {
            let mut entries = builtin_catalogue().to_vec();
            entries.insert(0, synthetic_specialist(SYNTHETIC_SPECIALIST_IDS[0]));
            let middle = entries.len() / 2;
            entries.insert(middle, synthetic_specialist(SYNTHETIC_SPECIALIST_IDS[1]));
            entries.push(synthetic_specialist(SYNTHETIC_SPECIALIST_IDS[2]));
            // The same authoring validation the shipped catalogue uses. The
            // specialists are profiled; the 70 legacy IDs stay exempt.
            let ids: Vec<&str> = entries.iter().map(|entry| entry.id.as_str()).collect();
            let profiles: Vec<_> = entries
                .iter()
                .filter_map(|entry| entry.authoring_profile.clone())
                .collect();
            rudiment_core::authoring::validate_catalogue(&ids, &profiles)
                .expect("test authoring catalogue is valid");
            entries
        })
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

    include!("learning_paths/checks/syncopation.rs");

    #[test]
    fn feature_stage_selector_claims_by_content_and_leaves_the_rest() {
        let view = PoolView {
            selection: SelectionRule::all(),
            ordering: OrderingRule::Curated,
            pins: Vec::new(),
            excludes: Vec::new(),
            family_order: Vec::new(),
            curated_order: Vec::new(),
            stage_programme: None,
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
                family_order: Vec::new(),
                curated_order: Vec::new(),
                stage_programme: None,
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

    include!("learning_paths/checks/foundations.rs");

    include!("learning_paths/checks/pas.rs");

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
    fn explicitly_imported_practice_is_not_performance_evidence() {
        // Issue 780: a current-format record that explicitly says practice
        // must not complete a stage outcome or advance a recommendation.
        let mut session = record("r1", "f01_singles_quarters", 100.0);
        session.mode = crate::AppMode::Practice;
        assert!(
            !eligible_for_best(&session),
            "explicit practice is not performance evidence"
        );
        assert_eq!(
            best_gold_stars("f01_singles_quarters", &[session.clone()]),
            0
        );

        // Pre-mode legacy performances deserialise to the default Practice with
        // schema_version 0; they stay eligible.
        session.schema_version = 0;
        assert!(
            eligible_for_best(&session),
            "legacy records without the mode field stay eligible"
        );
        assert_eq!(best_gold_stars("f01_singles_quarters", &[session]), 3);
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
            family_order: Vec::new(),
            curated_order: foundations::FOUNDATIONS_ORDER.to_vec(),
            stage_programme: None,
        };
        let entries = view_entries(&view);
        // 43 two-limb entries, the two L03 three-limb systems (#575), the
        // two G01 kick-variation bridge entries, the two G02 kick-phrase
        // studies (#576, #577), the two G03 ghost-note groove studies (#578),
        // the four G04/G05 fill, phrase and contrasting-feel grooves (#480)
        // the three Z04a soft-stroke/kit-transfer studies (#720), the four
        // Z04b fill-recovery studies (#721), the four Z04d independent-foot
        // studies (#723), the four Z04e feel/orchestration studies (#724)
        // the three Z05a compound-meter studies (#725), the four Z05b swing
        // ride studies (#726), the four Z05c comping studies (#727) and the
        // three Z05d integrated performances (#728). Assessment-only probes
        // are excluded from the teaching pool.
        assert_eq!(entries.len(), 83);
        assert!(
            entries
                .iter()
                .all(|entry| !entry.id.ends_with("_assessment"))
        );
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
        // The non-PAS rule still selects every non-PAS entry globally; only
        // Foundations' own view changed to curated membership.
        let non_pas = SelectionRule::non_pas();
        let selected = builtin_catalogue()
            .iter()
            .filter(|entry| non_pas.matches(entry, &[]))
            .count();
        let expected = builtin_catalogue()
            .iter()
            .filter(|entry| entry.pas_number.is_none())
            .count();
        assert_eq!(selected, expected);

        let reading = SelectionRule::all().requiring(WeightedSkillTag::new(SkillTag::Reading, 1));
        let entries = builtin_catalogue()
            .iter()
            .filter(|entry| reading.matches(entry, &[]))
            .count();
        assert_eq!(entries, builtin_catalogue().len(), "every entry reads");

        let narrow = SelectionRule::non_pas()
            .requiring(WeightedSkillTag::new(SkillTag::FootTechnique, 1))
            .with_difficulty(CompositeRange::new(SkillTag::Groove, 0, 100));
        for entry in builtin_catalogue()
            .iter()
            .filter(|entry| narrow.matches(entry, &[]))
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
        assert!(
            builtin_catalogue()
                .iter()
                .all(|entry| !none.matches(entry, &[]))
        );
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
            family_order: Vec::new(),
            curated_order: Vec::new(),
            stage_programme: None,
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
            family_order: Vec::new(),
            curated_order: Vec::new(),
            stage_programme: None,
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
                family_order: vec![&[
                    "not-in-the-pool",
                    "f01_singles_quarters",
                    "f01_singles_quarters",
                ]],
                curated_order: vec![
                    "not-in-the-pool",
                    "f01_singles_quarters",
                    "f01_singles_quarters",
                ],
                stage_programme: None,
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
            PathwayError::UnknownFamilyExercise {
                path_id: "fixture-invalid",
                exercise_id: "not-in-the-pool",
            },
            PathwayError::DuplicateFamilyExercise {
                path_id: "fixture-invalid",
                exercise_id: "f01_singles_quarters",
            },
            PathwayError::FamilyExerciseNotSelected {
                path_id: "fixture-invalid",
                exercise_id: "f01_singles_quarters",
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
                family_order: Vec::new(),
                curated_order: Vec::new(),
                stage_programme: None,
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
                .filter(|entry| !crate::catalogue::is_assessment_only(entry))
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

    include!("learning_paths/checks/limb_independence.rs");

    include!("learning_paths/checks/groove.rs");

    /// Ordered `(path ID, step exercise ID, stage index)` sequences for all
    /// five committed pathways, recorded from `path_steps` before the pathway
    /// families were split into modules. Never regenerate this from the code
    /// under test: it is the characterisation baseline for the extraction.
    const PATHWAY_STEP_SEQUENCES: &[(&str, &[(&str, usize)])] = &[
        (
            "foundations",
            &[
                ("f01_singles_quarters", 0),
                ("f02_singles_eighths", 0),
                ("f04_singles_sixteenths", 0),
                ("f05_doubles_eighths", 0),
                ("f06_doubles_sixteenths", 0),
                ("w09_singles_to_doubles", 0),
                ("f11_accent_displacement_eighths", 0),
                ("single-paradiddle", 0),
                ("w01_eight_on_a_hand", 0),
                ("f07_singles_kick_quarters", 0),
                ("f08_singles_kick_eighths", 0),
                ("f14_basic_groove_quarters", 0),
                ("f15_basic_groove_eighths", 0),
                ("w10_beginner_warmup", 0),
                ("w03_beginner_subdivision_pyramid", 1),
                ("f03_singles_triplets", 1),
                ("f09_singles_kick_triplets", 1),
                ("f10_singles_kick_sixteenths", 1),
                ("f12_accent_displacement_sixteenths", 1),
                ("f13_accent_ghost_control", 1),
                ("f16_basic_groove_moving_kick", 1),
                ("f17_groove_and_fill", 1),
                ("w02_hand_count_pyramid", 1),
                ("w06_beginner_coordination_pyramid", 1),
                ("w04_full_subdivision_pyramid", 1),
                ("w07_full_coordination_pyramid", 1),
                ("w11_intermediate_warmup", 1),
                ("w05_advanced_subdivision_pyramid", 2),
                ("w08_advanced_coordination_pyramid", 2),
                ("w12_advanced_warmup", 2),
            ],
        ),
        (
            "pas-40",
            &[
                ("pas01_single_stroke_roll", 0),
                ("pas04_multiple_bounce_roll", 0),
                ("pas06_double_stroke_open_roll", 0),
                ("pas16_single_paradiddle", 0),
                ("pas20_flam", 0),
                ("pas31_drag", 0),
                ("pas02_single_stroke_four", 1),
                ("pas03_single_stroke_seven", 1),
                ("pas17_double_paradiddle", 1),
                ("pas18_triple_paradiddle", 1),
                ("pas19_single_paradiddle_diddle", 1),
                ("pas07_five_stroke_roll", 1),
                ("pas10_nine_stroke_roll", 1),
                ("pas09_seven_stroke_roll", 1),
                ("pas22_flam_tap", 1),
                ("pas21_flam_accent", 1),
                ("pas34_lesson_25", 1),
                ("pas32_single_drag_tap", 1),
                ("pas13_thirteen_stroke_roll", 2),
                ("pas14_fifteen_stroke_roll", 2),
                ("pas15_seventeen_stroke_roll", 2),
                ("pas08_six_stroke_roll", 2),
                ("pas11_ten_stroke_roll", 2),
                ("pas12_eleven_stroke_roll", 2),
                ("pas35_single_dragadiddle", 2),
                ("pas36_drag_paradiddle_1", 2),
                ("pas37_drag_paradiddle_2", 2),
                ("pas25_single_flammed_mill", 2),
                ("pas28_swiss_army_triplet", 2),
                ("pas23_flamacue", 2),
                ("pas05_triple_stroke_roll", 2),
                ("pas24_flam_paradiddle", 2),
                ("pas27_pataflafla", 2),
                ("pas33_double_drag_tap", 2),
                ("pas26_flam_paradiddle_diddle", 2),
                ("pas38_single_ratamacue", 2),
                ("pas39_double_ratamacue", 2),
                ("pas40_triple_ratamacue", 2),
                ("pas29_inverted_flam_tap", 2),
                ("pas30_flam_drag", 2),
            ],
        ),
        (
            "syncopation",
            &[
                ("s01_on_beat_omission", 0),
                ("s01_on_beat_omission_placement", 0),
                ("s02_strong_beat_omission", 0),
                ("s02_downbeat_omission", 1),
                ("s03_isolated_offbeat", 2),
                ("s03_isolated_offbeat_placement", 2),
                ("s04_eighth_displacement", 2),
                ("s04_eighth_displacement_placement", 2),
                ("single-paradiddle", 3),
                ("f13_accent_ghost_control", 3),
                ("pas16_single_paradiddle", 3),
                ("pas32_single_drag_tap", 4),
                ("pas34_lesson_25", 4),
                ("f11_accent_displacement_eighths", 5),
                ("f12_accent_displacement_sixteenths", 5),
                ("pas07_five_stroke_roll", 5),
                ("pas12_eleven_stroke_roll", 5),
                ("pas09_seven_stroke_roll", 5),
                ("pas13_thirteen_stroke_roll", 5),
                ("pas14_fifteen_stroke_roll", 5),
                ("pas35_single_dragadiddle", 6),
                ("pas38_single_ratamacue", 6),
                ("pas39_double_ratamacue", 6),
                ("pas28_swiss_army_triplet", 6),
                ("pas22_flam_tap", 7),
                ("pas26_flam_paradiddle_diddle", 7),
                ("pas29_inverted_flam_tap", 7),
                ("pas25_single_flammed_mill", 7),
                ("pas24_flam_paradiddle", 7),
                ("pas27_pataflafla", 7),
                ("pas23_flamacue", 7),
                ("f14_basic_groove_quarters", 8),
                ("f15_basic_groove_eighths", 8),
                ("g05_shuffle_groove_jazz", 8),
                ("g01_kick_variation_bridge", 8),
                ("g03_ghost_groove_1and", 8),
                ("f17_groove_and_fill", 8),
                ("f16_basic_groove_moving_kick", 8),
                ("g03_ghost_groove_1and_3and", 8),
                ("g01_kick_variation_bridge_displaced", 8),
                ("g04_fill_transition_1bar", 8),
                ("g02_kick_phrase_alternating", 8),
                ("g02_kick_phrase_pairing", 8),
                ("g04_transition_two_bar_phrase", 8),
                ("g05_sixteenth_funk_groove", 8),
                ("w11_intermediate_warmup", 8),
                ("w12_advanced_warmup", 8),
            ],
        ),
        (
            "limb-independence",
            &[
                ("l01_two_limb_reading", 0),
                ("l02_two_limb_foot_reading", 0),
                ("l01_two_limb_reading_offbeat", 1),
                ("l02_two_limb_foot_reading_offbeat", 1),
                ("f08_singles_kick_eighths", 1),
                // The two L03 three-limb systems join the on-beat ostinato
                // stage in their authored A-then-B order.
                ("l03_three_limb_system", 1),
                ("l03_three_limb_system_offbeat", 1),
                ("f07_singles_kick_quarters", 1),
                ("f10_singles_kick_sixteenths", 2),
                ("f09_singles_kick_triplets", 2),
                ("w11_intermediate_warmup", 3),
                ("w10_beginner_warmup", 3),
                ("w07_full_coordination_pyramid", 4),
                ("w06_beginner_coordination_pyramid", 4),
                ("w08_advanced_coordination_pyramid", 5),
                ("w12_advanced_warmup", 6),
            ],
        ),
        (
            "groove",
            &[
                ("f14_basic_groove_quarters", 0),
                ("f15_basic_groove_eighths", 1),
                ("g01_kick_variation_bridge", 2),
                ("g01_kick_variation_bridge_displaced", 2),
                ("g02_kick_phrase_alternating", 2),
                ("g02_kick_phrase_pairing", 2),
                ("f16_basic_groove_moving_kick", 2),
                ("g03_ghost_groove_1and", 3),
                ("g03_ghost_groove_1and_3and", 3),
                ("f13_accent_ghost_control", 3),
                ("f17_groove_and_fill", 4),
                ("g04_fill_transition_1bar", 4),
                ("g04_transition_two_bar_phrase", 4),
                ("g05_sixteenth_funk_groove", 5),
                ("g05_shuffle_groove_jazz", 5),
                ("w12_advanced_warmup", 5),
            ],
        ),
    ];

    /// Stable stage IDs of every pathway, independent of the production stage
    /// definitions. The three specialist paths must stay unchanged when
    /// Foundations membership changes.
    const PATHWAY_STAGE_IDS: &[(&str, &[&str])] = &[
        (
            "foundations",
            &[
                "foundations-beginner",
                "foundations-intermediate",
                "foundations-advanced",
            ],
        ),
        (
            "pas-40",
            &["pas-beginner", "pas-intermediate", "pas-advanced"],
        ),
        (
            "syncopation",
            &[
                "syncopation-on-beat-omissions",
                "syncopation-strong-beat-omissions",
                "syncopation-sparse-offbeats",
                "syncopation-offbeats",
                "syncopation-rests",
                "syncopation-displacement",
                "syncopation-sixteenths",
                "syncopation-mixed-phrases",
                "syncopation-kit-voices",
            ],
        ),
        (
            "limb-independence",
            &[
                "limb-independence-single-reader",
                "limb-independence-ostinato",
                "limb-independence-reading",
                "limb-independence-third-limb",
                "limb-independence-pyramid",
                "limb-independence-hi-hat-pedal",
                "limb-independence-advanced-ostinato",
            ],
        ),
        (
            "groove",
            &[
                "groove-backbeat",
                "groove-steady-hat",
                "groove-kick-variation",
                "groove-dynamics",
                "groove-fills-and-phrases",
                "groove-contrasting-feels",
            ],
        ),
    ];

    #[test]
    fn pathway_stage_ids_are_stable() {
        for (path_id, expected) in PATHWAY_STAGE_IDS {
            let actual: Vec<&str> = path(path_id)
                .unwrap_or_else(|| panic!("missing path {path_id}"))
                .stages
                .iter()
                .map(|stage| stage.id)
                .collect();
            assert_eq!(&actual, expected, "{path_id}");
        }
    }

    #[test]
    fn pathway_step_sequences_survive_the_family_split() {
        let actual: Vec<(&str, Vec<(&str, usize)>)> = learning_paths()
            .iter()
            .map(|definition| {
                (
                    definition.id,
                    path_steps(definition.id)
                        .expect("committed pathway resolves")
                        .into_iter()
                        .map(|step| (step.exercise_id, step.stage_index))
                        .collect(),
                )
            })
            .collect();
        let expected: Vec<(&str, Vec<(&str, usize)>)> = PATHWAY_STEP_SEQUENCES
            .iter()
            .map(|(path_id, steps)| (*path_id, steps.to_vec()))
            .collect();
        assert_eq!(actual, expected);
    }
}
