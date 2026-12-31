//! Versioned interleaved stage programme, evidence and advisory gates (issue #717).
//!
//! This is a pure domain layer over the canonical catalogue, metadata and
//! saved history. It does not add a catalogue, progress ledger or scoring
//! engine: occurrences reference canonical exercise IDs, completion reuses
//! [`crate::learning_paths::best_gold_stars`] (best-ever three gold stars), and
//! focused-path history is read through the same selectors.
//!
//! The definition is versioned and bound from the canonical [`PoolView`]. The
//! Z01 mapping (`stage-map.json`) supplies stages, primary assignments and
//! explicit revisits; occurrence keys, ordering, prerequisites and intended
//! skills are resolved deterministically from that mapping and canonical
//! metadata. Future stages stay fixture-only until the contiguous published
//! prefix reaches them.

use crate::learning_paths::{
    self, OrderingRule, PathStep, PoolView, SelectionRule, StageOccurrenceRole,
    StageProgrammeBinding,
};
use crate::{BuiltinRudiment, SessionRecord, builtin_catalogue};
use rudiment_core::authoring::LearningRole;
use rudiment_core::metadata::{Equipment, SkillTag};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::str::FromStr;
use std::sync::OnceLock;

/// Stable programme key bound from the canonical pool view.
pub const STAGE_PROGRAMME_KEY: &str = "zero-to-hero-stages";
/// Version of the stage programme definition.
pub const STAGE_PROGRAMME_VERSION: u16 = 1;
/// Contiguous published prefix: stages 0 through 10 are playable now; no
/// later stages remain unpublished in this release slice.
pub const STAGE_PROGRAMME_PUBLISHED_PREFIX: u8 = 10;
/// Stable synthetic path ID for resolved programme steps.
pub const STAGE_PROGRAMME_PATH_ID: &str = "zero-to-hero-stages";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StageOutcomeDefinition {
    pub key: String,
    pub statement: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StageDefinition {
    pub stage: u8,
    pub key: String,
    pub title: String,
    pub observable_outcomes: Vec<StageOutcomeDefinition>,
    pub focus_skill_tags: Vec<SkillTag>,
    pub first_teaching_ids: Vec<String>,
    pub consolidation_application_ids: Vec<String>,
    pub evidence: Vec<String>,
    pub unseen_evidence: bool,
    pub missing_outcomes: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OccurrenceDefinition {
    /// Stable occurrence key (for example `stage-1-f02_singles_eighths`).
    pub key: String,
    pub stage: u8,
    pub exercise_id: String,
    pub role: StageOccurrenceRole,
    pub outcome_key: Option<String>,
    /// Authored intended skill (dominant authored skill weight, never inferred
    /// from limb identity or sight-reading).
    pub intended_skill: SkillTag,
    /// Ordered learner prerequisites by canonical ID.
    pub prerequisites: Vec<String>,
    /// Explicit revisit objective (required for revisit occurrences).
    pub revisit_objective: Option<String>,
    pub changed_demand: Option<String>,
    pub primary_stage: Option<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StageProgrammeDefinition {
    pub version: u16,
    pub mapping_schema_version: u16,
    pub stages: Vec<StageDefinition>,
    pub occurrences: Vec<OccurrenceDefinition>,
    pub held_out_ids: BTreeSet<String>,
    /// Inclusive highest published stage; stages above it are fixture-only.
    pub published_prefix: u8,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StageProgrammeError {
    WrongVersion {
        expected: u16,
        actual: u16,
    },
    DuplicateStageKey(String),
    NonContiguousStages,
    DuplicateOccurrenceKey(String),
    UnknownStage {
        occurrence_key: String,
    },
    UnknownExerciseId {
        occurrence_key: String,
        exercise_id: String,
    },
    DuplicateExerciseWithoutReason {
        exercise_id: String,
        occurrence_key: String,
    },
    RevisitWithoutPrimary {
        exercise_id: String,
        occurrence_key: String,
    },
    InvalidRevisitObjective {
        occurrence_key: String,
    },
    AssessmentLeakage {
        occurrence_key: String,
        exercise_id: String,
    },
    UnknownPrerequisite {
        occurrence_key: String,
        prerequisite: String,
    },
    ForwardPrerequisite {
        occurrence_key: String,
        prerequisite: String,
    },
    PrerequisiteCycle(Vec<String>),
    NonContiguousPublication {
        prefix: u8,
        missing_stage: u8,
    },
    EmptyPublishedStage {
        stage: u8,
    },
    UncoveredOutcome {
        stage: u8,
        outcome_key: String,
    },
    UnknownPublishedOccurrence(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecommendedStep {
    pub step: PathStep,
    pub outcome_key: Option<String>,
    pub advisory_reasons: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutcomeEvidenceStatus {
    Gap,
    NotStarted,
    InProgress,
    Met,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutcomeEvidence {
    pub outcome_key: String,
    pub statement: String,
    /// Eligible, distinct canonical IDs that back this named outcome. These
    /// come only from primary stage occurrences, never held-out probes,
    /// optional warm-ups or a global tag average.
    pub eligible_ids: Vec<String>,
    pub completed_ids: Vec<String>,
    pub attempted_ids: Vec<String>,
    pub status: OutcomeEvidenceStatus,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StageCoverage {
    pub stage: u8,
    pub key: String,
    pub title: String,
    pub total_primary_ids: usize,
    pub completed_primary_ids: usize,
    pub has_any_evidence: bool,
    pub complete: bool,
    pub outcomes: Vec<OutcomeEvidence>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecommendationStatus {
    NoHistory,
    PartialEvidence,
    Complete,
    SkippedStage,
    UnavailableEquipment,
    InsufficientData,
}

/// Read-only assessment/Coach evidence input for later placement. This layer
/// never writes attempts, stars or completion from it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssessmentEvidence {
    pub source: String,
    pub completed_outcome_keys: Vec<String>,
    pub completed_exercise_ids: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlacementEvidenceState {
    AbsentFallback,
    ReadOnlyProvided {
        accepted_outcome_keys: Vec<String>,
        accepted_exercise_ids: Vec<String>,
        ignored_keys: Vec<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlacementEvidenceView {
    pub state: PlacementEvidenceState,
    pub advisory_reasons: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StageRecommendation {
    pub status: RecommendationStatus,
    pub programme_key: &'static str,
    pub programme_version: u16,
    pub published_prefix: u8,
    pub earliest_incomplete_stage: Option<u8>,
    pub recommendation: Option<RecommendedStep>,
    /// Advisory override descriptor; it does not create a saved attempt.
    pub override_launch: Option<DirectLaunch>,
    pub stages: Vec<StageCoverage>,
    pub reasons: Vec<String>,
    pub next_steps: Vec<String>,
    pub equipment_advice: Vec<String>,
    /// Tempo advice stays separate from outcome completion.
    pub tempo_advice: Option<String>,
    /// Context advice stays separate from outcome completion.
    pub context_advice: Option<String>,
    pub placement: PlacementEvidenceView,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirectLaunch {
    pub step: PathStep,
    pub override_required: bool,
    pub advisory_reasons: Vec<String>,
    /// Direct launch and override never fabricate an attempt or completion.
    pub records_attempt: bool,
}

#[derive(Debug, Deserialize)]
struct RawStageMap {
    schema_version: u16,
    stages: Vec<RawStage>,
    assignments: Vec<RawAssignment>,
    revisits: Vec<RawRevisit>,
}

#[derive(Debug, Deserialize)]
struct RawStage {
    stage: u8,
    key: String,
    title: String,
    observable_outcomes: Vec<RawOutcome>,
    focus_skill_tags: Vec<String>,
    first_teaching_ids: Vec<String>,
    consolidation_application_ids: Vec<String>,
    evidence: Vec<String>,
    #[serde(default)]
    unseen_evidence: bool,
    #[serde(default)]
    missing_outcomes: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct RawOutcome {
    key: String,
    statement: String,
}

#[derive(Debug, Deserialize)]
struct RawAssignment {
    id: String,
    disposition: String,
    #[serde(default)]
    stage: Option<u8>,
    #[serde(default)]
    role: Option<String>,
    #[serde(default)]
    outcome_key: Option<String>,
}

#[derive(Debug, Deserialize)]
struct RawRevisit {
    id: String,
    stage: u8,
    occurrence_key: String,
    primary_stage: u8,
    objective: String,
    changed_demand: String,
}

fn catalogue_entry(id: &str) -> Option<&'static BuiltinRudiment> {
    learning_paths::catalogue_entry(id)
}

fn intended_skill_for(entry: &BuiltinRudiment) -> SkillTag {
    let mut best = entry
        .metadata
        .skill_tags
        .first()
        .map(|tag| tag.tag)
        .unwrap_or(SkillTag::Rudiments);
    let mut best_weight = entry
        .metadata
        .skill_tags
        .first()
        .map(|tag| tag.weight)
        .unwrap_or(0);
    for tag in &entry.metadata.skill_tags {
        if tag.weight > best_weight {
            best = tag.tag;
            best_weight = tag.weight;
        }
    }
    best
}

fn ordered_prerequisites(id: &str) -> Vec<String> {
    let Some(entry) = catalogue_entry(id) else {
        return Vec::new();
    };
    let mut prerequisites = entry.metadata.prerequisites.clone();
    if let Some(profile) = entry.authoring_profile.as_ref()
        && let Some(learner) = profile.learner_prerequisite.as_ref()
        && !learner.is_empty()
        && !prerequisites.iter().any(|existing| existing == learner)
    {
        prerequisites.push(learner.clone());
    }
    prerequisites
}

fn parse_tag(value: &str) -> SkillTag {
    SkillTag::from_str(value).unwrap_or_else(|_| panic!("stage-map has invalid skill tag {value}"))
}

fn build_definition(raw: RawStageMap) -> StageProgrammeDefinition {
    let stages: Vec<StageDefinition> = raw
        .stages
        .into_iter()
        .map(|stage| StageDefinition {
            stage: stage.stage,
            key: stage.key,
            title: stage.title,
            observable_outcomes: stage
                .observable_outcomes
                .into_iter()
                .map(|outcome| StageOutcomeDefinition {
                    key: outcome.key,
                    statement: outcome.statement,
                })
                .collect(),
            focus_skill_tags: stage
                .focus_skill_tags
                .iter()
                .map(|tag| parse_tag(tag))
                .collect(),
            first_teaching_ids: stage.first_teaching_ids,
            consolidation_application_ids: stage.consolidation_application_ids,
            evidence: stage.evidence,
            unseen_evidence: stage.unseen_evidence,
            missing_outcomes: stage.missing_outcomes,
        })
        .collect();

    let mut held_out_ids = BTreeSet::new();
    let mut occurrences = Vec::new();
    for assignment in raw.assignments {
        match assignment.disposition.as_str() {
            "primary" => {
                // Keep missing stages and unknown IDs as occurrences so
                // validation reports them instead of silently dropping rows.
                let stage = assignment.stage.unwrap_or(u8::MAX);
                let stage_key = assignment
                    .stage
                    .map(|value| value.to_string())
                    .unwrap_or_else(|| "unknown".to_string());
                let intended_skill = catalogue_entry(&assignment.id)
                    .map(intended_skill_for)
                    .unwrap_or(SkillTag::Rudiments);
                let role = match assignment.role.as_deref() {
                    Some("consolidation_application") => {
                        StageOccurrenceRole::ConsolidationApplication
                    }
                    _ => StageOccurrenceRole::FirstTeaching,
                };
                occurrences.push(OccurrenceDefinition {
                    key: format!("stage-{stage_key}-{}", assignment.id),
                    stage,
                    exercise_id: assignment.id.clone(),
                    role,
                    outcome_key: assignment.outcome_key,
                    intended_skill,
                    prerequisites: ordered_prerequisites(&assignment.id),
                    revisit_objective: None,
                    changed_demand: None,
                    primary_stage: Some(stage),
                });
            }
            "held_out_probe" => {
                held_out_ids.insert(assignment.id);
            }
            _ => {}
        }
    }
    for revisit in raw.revisits {
        let intended_skill = catalogue_entry(&revisit.id)
            .map(intended_skill_for)
            .unwrap_or(SkillTag::Rudiments);
        occurrences.push(OccurrenceDefinition {
            key: revisit.occurrence_key,
            stage: revisit.stage,
            exercise_id: revisit.id.clone(),
            role: StageOccurrenceRole::Revisit,
            outcome_key: None,
            intended_skill,
            prerequisites: ordered_prerequisites(&revisit.id),
            revisit_objective: Some(revisit.objective),
            changed_demand: Some(revisit.changed_demand),
            primary_stage: Some(revisit.primary_stage),
        });
    }
    // Held-out assessments stay in the mapping-derived occurrences so
    // validation reports assessment leakage instead of silently dropping them.

    StageProgrammeDefinition {
        version: STAGE_PROGRAMME_VERSION,
        mapping_schema_version: raw.schema_version,
        stages,
        occurrences,
        held_out_ids,
        published_prefix: STAGE_PROGRAMME_PUBLISHED_PREFIX,
    }
}

/// The committed, embedded stage programme definition derived from Z01.
pub fn stage_programme() -> &'static StageProgrammeDefinition {
    static PROGRAMME: OnceLock<StageProgrammeDefinition> = OnceLock::new();
    PROGRAMME.get_or_init(|| {
        let raw: RawStageMap =
            serde_json::from_str(include_str!("../public/exercises/rudiments/stage-map.json"))
                .expect("stage-map.json parses");
        build_definition(raw)
    })
}

/// Canonical pool view bound to the versioned stage programme. All focused
/// paths leave `stage_programme` as `None`.
pub fn stage_programme_pool_view() -> PoolView {
    PoolView {
        selection: SelectionRule::all(),
        ordering: OrderingRule::Curated,
        pins: Vec::new(),
        excludes: Vec::new(),
        family_order: Vec::new(),
        curated_order: Vec::new(),
        stage_programme: Some(StageProgrammeBinding {
            key: STAGE_PROGRAMME_KEY,
            version: STAGE_PROGRAMME_VERSION,
        }),
    }
}

fn stage_by_key<'a>(
    definition: &'a StageProgrammeDefinition,
    key: &str,
) -> Option<&'a StageDefinition> {
    definition.stages.iter().find(|stage| stage.key == key)
}

fn stage_by_number(definition: &StageProgrammeDefinition, number: u8) -> Option<&StageDefinition> {
    definition.stages.iter().find(|stage| stage.stage == number)
}

/// Primary occurrences of one stage in deterministic preferred order:
/// first-teaching list order, then consolidation/application list order, then
/// any unlisted occurrences in mapping order.
fn stage_primary_occurrences<'a>(
    definition: &'a StageProgrammeDefinition,
    stage: &StageDefinition,
) -> Vec<&'a OccurrenceDefinition> {
    let mut ordered = Vec::new();
    let mut used = BTreeSet::new();
    for id in stage
        .first_teaching_ids
        .iter()
        .chain(stage.consolidation_application_ids.iter())
    {
        if let Some(occurrence) = definition.occurrences.iter().find(|occurrence| {
            occurrence.stage == stage.stage
                && occurrence.exercise_id == *id
                && occurrence.role != StageOccurrenceRole::Revisit
                && !used.contains(&occurrence.key)
        }) {
            used.insert(occurrence.key.clone());
            ordered.push(occurrence);
        }
    }
    for occurrence in &definition.occurrences {
        if occurrence.stage == stage.stage
            && occurrence.role != StageOccurrenceRole::Revisit
            && !used.contains(&occurrence.key)
        {
            used.insert(occurrence.key.clone());
            ordered.push(occurrence);
        }
    }
    ordered
}

/// All occurrences in deterministic preferred order for stages up to and
/// including `max_stage`: primary occurrences per stage first, then revisits.
fn preferred_occurrences(
    definition: &StageProgrammeDefinition,
    max_stage: u8,
) -> Vec<&OccurrenceDefinition> {
    let mut stages: Vec<&StageDefinition> = definition
        .stages
        .iter()
        .filter(|stage| stage.stage <= max_stage)
        .collect();
    stages.sort_by_key(|stage| stage.stage);
    let mut ordered = Vec::new();
    for stage in stages {
        ordered.extend(stage_primary_occurrences(definition, stage));
        ordered.extend(definition.occurrences.iter().filter(|occurrence| {
            occurrence.stage == stage.stage && occurrence.role == StageOccurrenceRole::Revisit
        }));
    }
    ordered
}

/// Validate the versioned definition, its prerequisites, cycles, duplicates,
/// assessment leakage and the contiguous published prefix.
pub fn validate_stage_programme(
    definition: &StageProgrammeDefinition,
    catalogue: &'static [BuiltinRudiment],
) -> Vec<StageProgrammeError> {
    let mut errors = Vec::new();
    if definition.version != STAGE_PROGRAMME_VERSION {
        errors.push(StageProgrammeError::WrongVersion {
            expected: STAGE_PROGRAMME_VERSION,
            actual: definition.version,
        });
    }
    let mut stage_keys = BTreeSet::new();
    for stage in &definition.stages {
        if !stage_keys.insert(stage.key.clone()) {
            errors.push(StageProgrammeError::DuplicateStageKey(stage.key.clone()));
        }
    }
    let mut numbers: Vec<u8> = definition.stages.iter().map(|stage| stage.stage).collect();
    numbers.sort_unstable();
    if numbers != (0..numbers.len() as u8).collect::<Vec<_>>() {
        errors.push(StageProgrammeError::NonContiguousStages);
    }
    if let Some(missing) = (0..=definition.published_prefix)
        .find(|number| stage_by_number(definition, *number).is_none())
    {
        errors.push(StageProgrammeError::NonContiguousPublication {
            prefix: definition.published_prefix,
            missing_stage: missing,
        });
    }

    let mut occurrence_keys = BTreeSet::new();
    for occurrence in &definition.occurrences {
        if occurrence.key.is_empty() || !occurrence_keys.insert(occurrence.key.clone()) {
            errors.push(StageProgrammeError::DuplicateOccurrenceKey(
                occurrence.key.clone(),
            ));
        }
        if stage_by_number(definition, occurrence.stage).is_none() {
            errors.push(StageProgrammeError::UnknownStage {
                occurrence_key: occurrence.key.clone(),
            });
        }
        let Some(entry) = catalogue
            .iter()
            .find(|entry| entry.id == occurrence.exercise_id)
        else {
            errors.push(StageProgrammeError::UnknownExerciseId {
                occurrence_key: occurrence.key.clone(),
                exercise_id: occurrence.exercise_id.clone(),
            });
            continue;
        };
        if definition.held_out_ids.contains(&occurrence.exercise_id)
            || entry
                .authoring_profile
                .as_ref()
                .is_some_and(|profile| profile.role == LearningRole::Assessment)
        {
            errors.push(StageProgrammeError::AssessmentLeakage {
                occurrence_key: occurrence.key.clone(),
                exercise_id: occurrence.exercise_id.clone(),
            });
        }
        if occurrence.role == StageOccurrenceRole::Revisit
            && occurrence
                .revisit_objective
                .as_deref()
                .is_none_or(|objective| objective.trim().is_empty())
        {
            errors.push(StageProgrammeError::InvalidRevisitObjective {
                occurrence_key: occurrence.key.clone(),
            });
        }
    }

    // Duplicate canonical IDs: only a reasoned revisit may reuse an ID.
    let mut primary_first: HashMap<String, (usize, u8, String)> = HashMap::new();
    let preferred = preferred_occurrences(definition, u8::MAX);
    for (index, occurrence) in preferred.iter().enumerate() {
        if occurrence.role == StageOccurrenceRole::Revisit {
            continue;
        }
        if primary_first.contains_key(&occurrence.exercise_id) {
            errors.push(StageProgrammeError::DuplicateExerciseWithoutReason {
                exercise_id: occurrence.exercise_id.clone(),
                occurrence_key: occurrence.key.clone(),
            });
        } else {
            primary_first.insert(
                occurrence.exercise_id.clone(),
                (index, occurrence.stage, occurrence.key.clone()),
            );
        }
    }
    for occurrence in &definition.occurrences {
        if occurrence.role != StageOccurrenceRole::Revisit {
            continue;
        }
        match primary_first.get(&occurrence.exercise_id) {
            None => errors.push(StageProgrammeError::RevisitWithoutPrimary {
                exercise_id: occurrence.exercise_id.clone(),
                occurrence_key: occurrence.key.clone(),
            }),
            Some((_, stage, _)) if occurrence.primary_stage != Some(*stage) => {
                errors.push(StageProgrammeError::InvalidRevisitObjective {
                    occurrence_key: occurrence.key.clone(),
                });
            }
            Some(_) => {}
        }
    }

    // Prerequisite order, unknown IDs and forward references.
    let index_by_key: HashMap<&str, usize> = preferred
        .iter()
        .enumerate()
        .map(|(index, occurrence)| (occurrence.key.as_str(), index))
        .collect();
    for occurrence in &preferred {
        for prerequisite in &occurrence.prerequisites {
            let Some(entry) = catalogue.iter().find(|entry| entry.id == *prerequisite) else {
                errors.push(StageProgrammeError::UnknownPrerequisite {
                    occurrence_key: occurrence.key.clone(),
                    prerequisite: prerequisite.clone(),
                });
                continue;
            };
            let _ = entry;
            let Some((prereq_index, _, _)) = primary_first.get(prerequisite) else {
                errors.push(StageProgrammeError::UnknownPrerequisite {
                    occurrence_key: occurrence.key.clone(),
                    prerequisite: prerequisite.clone(),
                });
                continue;
            };
            let own_index = index_by_key
                .get(occurrence.key.as_str())
                .copied()
                .unwrap_or(usize::MAX);
            if *prereq_index >= own_index {
                errors.push(StageProgrammeError::ForwardPrerequisite {
                    occurrence_key: occurrence.key.clone(),
                    prerequisite: prerequisite.clone(),
                });
            }
        }
    }

    // Cycle detection over canonical prerequisite edges. Revisit occurrences
    // reuse their primary node and cannot hide a cycle.
    let mut graph: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for occurrence in &preferred {
        if occurrence.role == StageOccurrenceRole::Revisit {
            continue;
        }
        graph
            .entry(occurrence.exercise_id.as_str())
            .or_default()
            .extend(occurrence.prerequisites.iter().map(String::as_str));
    }
    fn visiting(
        node: &str,
        graph: &BTreeMap<&str, Vec<&str>>,
        state: &mut HashMap<String, u8>,
        stack: &mut Vec<String>,
        cycle: &mut Option<Vec<String>>,
    ) {
        if cycle.is_some() {
            return;
        }
        match state.get(node).copied().unwrap_or(0) {
            2 => return,
            1 => {
                let start = stack.iter().position(|item| item == node).unwrap_or(0);
                let mut nodes = stack[start..].to_vec();
                nodes.push(node.to_string());
                *cycle = Some(nodes);
                return;
            }
            _ => {}
        }
        state.insert(node.to_string(), 1);
        stack.push(node.to_string());
        if let Some(edges) = graph.get(node) {
            for edge in edges {
                if graph.contains_key(edge) {
                    visiting(edge, graph, state, stack, cycle);
                }
            }
        }
        stack.pop();
        state.insert(node.to_string(), 2);
    }
    let mut state = HashMap::new();
    let mut stack = Vec::new();
    let mut cycle = None;
    for node in graph.keys() {
        visiting(node, &graph, &mut state, &mut stack, &mut cycle);
        if cycle.is_some() {
            break;
        }
    }
    if let Some(nodes) = cycle {
        errors.push(StageProgrammeError::PrerequisiteCycle(nodes));
    }

    // Publication of a stage must be non-empty and every named outcome must be
    // backed by at least one primary occurrence. Future stages above the prefix
    // stay fixture-only and are allowed to remain gaps.
    for number in 0..=definition.published_prefix {
        let Some(stage) = stage_by_number(definition, number) else {
            continue;
        };
        let primary = stage_primary_occurrences(definition, stage);
        if primary.is_empty() {
            errors.push(StageProgrammeError::EmptyPublishedStage { stage: number });
        }
        for outcome in &stage.observable_outcomes {
            let covered = primary
                .iter()
                .any(|occurrence| occurrence.outcome_key.as_deref() == Some(outcome.key.as_str()));
            if !covered {
                errors.push(StageProgrammeError::UncoveredOutcome {
                    stage: number,
                    outcome_key: outcome.key.clone(),
                });
            }
        }
    }
    errors
}

fn path_step_for(
    definition: &StageProgrammeDefinition,
    occurrence: &OccurrenceDefinition,
    position: usize,
) -> Option<PathStep> {
    let entry = catalogue_entry(&occurrence.exercise_id)?;
    let stage = stage_by_number(definition, occurrence.stage)?;
    Some(PathStep {
        path_id: STAGE_PROGRAMME_PATH_ID,
        stage_id: stage.key.clone(),
        stage_index: stage.stage as usize,
        position,
        exercise_id: entry.id.as_str(),
        pas_number: entry.pas_number,
        stage_key: Some(stage.key.clone()),
        occurrence_key: Some(occurrence.key.clone()),
        role: Some(occurrence.role),
        intended_skill: Some(occurrence.intended_skill),
        revisit_objective: occurrence.revisit_objective.clone(),
    })
}

/// Resolve published steps in deterministic order, rejecting any invalid
/// definition or uncovered published stage.
pub fn resolve_stage_programme(
    definition: &StageProgrammeDefinition,
    catalogue: &'static [BuiltinRudiment],
) -> Result<Vec<PathStep>, Vec<StageProgrammeError>> {
    let errors = validate_stage_programme(definition, catalogue);
    if !errors.is_empty() {
        return Err(errors);
    }
    Ok(
        preferred_occurrences(definition, definition.published_prefix)
            .into_iter()
            .enumerate()
            .filter_map(|(position, occurrence)| path_step_for(definition, occurrence, position))
            .collect(),
    )
}

/// Resolve the committed programme's published steps.
pub fn published_stage_steps() -> Vec<PathStep> {
    resolve_stage_programme(stage_programme(), builtin_catalogue())
        .expect("committed stage programme is valid")
}

fn eligible_records(history: &[SessionRecord]) -> Vec<&SessionRecord> {
    history
        .iter()
        .filter(|session| learning_paths::eligible_for_best(session))
        .collect()
}

fn best_stars_for(id: &str, history: &[SessionRecord]) -> u8 {
    learning_paths::best_gold_stars(id, history)
}

fn has_eligible_attempt(id: &str, eligible: &[&SessionRecord]) -> bool {
    catalogue_entry(id).is_some_and(|entry| {
        eligible
            .iter()
            .any(|session| learning_paths::record_matches_builtin(session, entry))
    })
}

fn primary_ids_for_stage(
    definition: &StageProgrammeDefinition,
    stage: &StageDefinition,
) -> Vec<String> {
    let mut seen = BTreeSet::new();
    stage_primary_occurrences(definition, stage)
        .into_iter()
        .filter_map(|occurrence| {
            if seen.insert(occurrence.exercise_id.clone()) {
                Some(occurrence.exercise_id.clone())
            } else {
                None
            }
        })
        .collect()
}

fn outcome_evidence(
    definition: &StageProgrammeDefinition,
    stage: &StageDefinition,
    history: &[SessionRecord],
    eligible: &[&SessionRecord],
) -> Vec<OutcomeEvidence> {
    let primary = stage_primary_occurrences(definition, stage);
    stage
        .observable_outcomes
        .iter()
        .map(|outcome| {
            let mut seen = BTreeSet::new();
            let eligible_ids: Vec<String> = primary
                .iter()
                .filter(|occurrence| {
                    occurrence.outcome_key.as_deref() == Some(outcome.key.as_str())
                })
                .filter_map(|occurrence| {
                    if seen.insert(occurrence.exercise_id.clone()) {
                        Some(occurrence.exercise_id.clone())
                    } else {
                        None
                    }
                })
                .collect();
            let completed_ids: Vec<String> = eligible_ids
                .iter()
                .filter(|id| best_stars_for(id, history) >= 3)
                .cloned()
                .collect();
            let attempted_ids: Vec<String> = eligible_ids
                .iter()
                .filter(|id| has_eligible_attempt(id, eligible))
                .cloned()
                .collect();
            let status = if eligible_ids.is_empty() {
                OutcomeEvidenceStatus::Gap
            } else if completed_ids.len() == eligible_ids.len() {
                OutcomeEvidenceStatus::Met
            } else if attempted_ids.is_empty() {
                OutcomeEvidenceStatus::NotStarted
            } else {
                OutcomeEvidenceStatus::InProgress
            };
            OutcomeEvidence {
                outcome_key: outcome.key.clone(),
                statement: outcome.statement.clone(),
                eligible_ids,
                completed_ids,
                attempted_ids,
                status,
            }
        })
        .collect()
}

fn coverage_for_stage(
    definition: &StageProgrammeDefinition,
    stage: &StageDefinition,
    history: &[SessionRecord],
    eligible: &[&SessionRecord],
) -> StageCoverage {
    let primary_ids = primary_ids_for_stage(definition, stage);
    let completed_primary_ids = primary_ids
        .iter()
        .filter(|id| best_stars_for(id, history) >= 3)
        .count();
    let has_any_evidence = primary_ids
        .iter()
        .any(|id| has_eligible_attempt(id, eligible));
    let outcomes = outcome_evidence(definition, stage, history, eligible);
    let complete = !primary_ids.is_empty() && completed_primary_ids == primary_ids.len();
    StageCoverage {
        stage: stage.stage,
        key: stage.key.clone(),
        title: stage.title.clone(),
        total_primary_ids: primary_ids.len(),
        completed_primary_ids,
        has_any_evidence,
        complete,
        outcomes,
    }
}

fn prerequisites_completed(occurrence: &OccurrenceDefinition, history: &[SessionRecord]) -> bool {
    occurrence
        .prerequisites
        .iter()
        .all(|prerequisite| best_stars_for(prerequisite, history) >= 3)
}

pub(crate) fn equipment_label(equipment: Equipment) -> &'static str {
    match equipment {
        Equipment::PracticePad => "practice pad",
        Equipment::SnareDrum => "snare drum",
        Equipment::DrumKit => "drum kit",
        Equipment::BassDrum => "bass drum",
        Equipment::BassDrumPedal => "bass drum pedal",
        Equipment::HiHat => "hi-hat",
        Equipment::HiHatPedal => "hi-hat pedal",
        Equipment::RideCymbal => "ride cymbal",
        Equipment::CrashCymbal => "crash cymbal",
        Equipment::Tom => "tom",
        Equipment::Metronome => "metronome",
    }
}

fn missing_equipment(entry: &BuiltinRudiment, available: &[Equipment]) -> Vec<Equipment> {
    entry
        .metadata
        .equipment
        .required
        .iter()
        .copied()
        .filter(|equipment| !available.contains(equipment))
        .collect()
}

fn equipment_advice_for(entry: &BuiltinRudiment, available: &[Equipment]) -> Vec<String> {
    let mut advice = Vec::new();
    if learning_paths::equipment_satisfied(&entry.metadata.equipment, available) {
        let required_missing = entry
            .metadata
            .equipment
            .required
            .iter()
            .any(|equipment| !available.contains(equipment));
        if required_missing && let Some(fallback) = entry.metadata.equipment.fallback.as_ref() {
            advice.push(format!("Documented fallback in use: {}.", fallback.note));
        }
        return advice;
    }
    let missing: Vec<&str> = missing_equipment(entry, available)
        .into_iter()
        .map(equipment_label)
        .collect();
    if !missing.is_empty() {
        advice.push(format!(
            "Required equipment unavailable for {}: {}.",
            entry.id,
            missing.join(", ")
        ));
    }
    if let Some(fallback) = entry.metadata.equipment.fallback.as_ref() {
        let missing_fallback: Vec<&str> = fallback
            .equipment
            .iter()
            .copied()
            .filter(|equipment| !available.contains(equipment))
            .map(equipment_label)
            .collect();
        if missing_fallback.is_empty() {
            advice.push(format!(
                "Documented fallback is available: {}.",
                fallback.note
            ));
        } else {
            advice.push(format!(
                "Documented fallback needs {}: {}.",
                missing_fallback.join(", "),
                fallback.note
            ));
        }
    }
    advice
}

fn tempo_advice_for(id: &str, history: &[SessionRecord]) -> Option<String> {
    let entry = catalogue_entry(id)?;
    let benchmarks = entry.metadata.tempo_benchmarks;
    let best_bpm = history
        .iter()
        .filter(|session| learning_paths::eligible_for_best(session))
        .filter(|session| learning_paths::record_matches_builtin(session, entry))
        .filter(|session| session.stars() >= 3)
        .map(|session| session.bpm)
        .filter(|bpm| bpm.is_finite() && *bpm > 0.0)
        .fold(None, |best: Option<f64>, bpm| {
            Some(best.map_or(bpm, |current| current.max(bpm)))
        });
    let best = best_bpm
        .map(|bpm| format!(" Best three-gold pass so far: {bpm:.0} BPM."))
        .unwrap_or_default();
    Some(format!(
        "Tempo guidance only (not outcome completion): foundation {} BPM, gig-ready {} BPM, stretch {} BPM.{best}",
        benchmarks.foundation, benchmarks.gig_ready, benchmarks.stretch
    ))
}

fn context_advice_for(id: &str) -> Option<String> {
    let entry = catalogue_entry(id)?;
    let mut parts = Vec::new();
    if let Some(objective) = entry
        .authoring_profile
        .as_ref()
        .map(|profile| profile.learning_objective.trim())
        .filter(|objective| !objective.is_empty())
    {
        parts.push(objective.to_string());
    }
    let styles: Vec<&str> = entry
        .metadata
        .style_tags
        .iter()
        .map(|tag| tag.as_str())
        .collect();
    if !styles.is_empty() {
        parts.push(format!("styles: {}", styles.join(", ")));
    }
    if !entry.technique_tags.is_empty() {
        parts.push(format!("technique: {}", entry.technique_tags.join(", ")));
    }
    if parts.is_empty() {
        parts.push(format!("exercise type: {}", entry.exercise_type));
    }
    Some(format!(
        "Context only (not outcome completion): {}.",
        parts.join("; ")
    ))
}

fn placement_view(
    definition: &StageProgrammeDefinition,
    placement: Option<&AssessmentEvidence>,
) -> PlacementEvidenceView {
    let Some(evidence) = placement else {
        return PlacementEvidenceView {
            state: PlacementEvidenceState::AbsentFallback,
            advisory_reasons: vec![
                "No assessment or Coach evidence supplied; using saved history only.".into(),
            ],
        };
    };
    let published_outcomes: BTreeSet<&str> = definition
        .stages
        .iter()
        .filter(|stage| stage.stage <= definition.published_prefix)
        .flat_map(|stage| {
            stage
                .observable_outcomes
                .iter()
                .map(|outcome| outcome.key.as_str())
        })
        .collect();
    let published_ids: BTreeSet<&str> =
        preferred_occurrences(definition, definition.published_prefix)
            .into_iter()
            .map(|occurrence| occurrence.exercise_id.as_str())
            .collect();
    let mut accepted_outcome_keys = Vec::new();
    let mut accepted_exercise_ids = Vec::new();
    let mut ignored_keys = Vec::new();
    for key in &evidence.completed_outcome_keys {
        if published_outcomes.contains(key.as_str()) {
            accepted_outcome_keys.push(key.clone());
        } else {
            ignored_keys.push(key.clone());
        }
    }
    for id in &evidence.completed_exercise_ids {
        if published_ids.contains(id.as_str()) {
            accepted_exercise_ids.push(id.clone());
        } else {
            ignored_keys.push(id.clone());
        }
    }
    let mut advisory_reasons = vec![format!(
        "Read-only placement evidence from {} was considered; it does not create attempts or completion.",
        evidence.source
    )];
    if !ignored_keys.is_empty() {
        advisory_reasons.push(format!(
            "Ignored placement keys outside published stages: {}.",
            ignored_keys.join(", ")
        ));
    }
    PlacementEvidenceView {
        state: PlacementEvidenceState::ReadOnlyProvided {
            accepted_outcome_keys,
            accepted_exercise_ids,
            ignored_keys,
        },
        advisory_reasons,
    }
}

fn direct_launch_for_occurrence(
    definition: &StageProgrammeDefinition,
    occurrence: &OccurrenceDefinition,
    history: &[SessionRecord],
    available: &[Equipment],
    recommended_key: Option<&str>,
) -> Option<DirectLaunch> {
    let steps = resolve_stage_programme(definition, builtin_catalogue()).ok()?;
    let step = steps
        .iter()
        .find(|step| step.occurrence_key.as_deref() == Some(occurrence.key.as_str()))?
        .clone();
    let entry = catalogue_entry(&occurrence.exercise_id)?;
    let equipment_ok = learning_paths::equipment_satisfied(&entry.metadata.equipment, available);
    let prereqs_ok = prerequisites_completed(occurrence, history);
    let mut advisory_reasons = Vec::new();
    if !equipment_ok {
        advisory_reasons.extend(equipment_advice_for(entry, available));
    }
    if !prereqs_ok {
        advisory_reasons.push(format!(
            "Advisory prerequisite gate: complete {} first, or use this direct launch as an override.",
            occurrence.prerequisites.join(", ")
        ));
    }
    let override_required =
        !equipment_ok || !prereqs_ok || recommended_key != Some(occurrence.key.as_str());
    Some(DirectLaunch {
        step,
        override_required,
        advisory_reasons,
        records_attempt: false,
    })
}

/// Recommend the next published stage step using saved history, equipment and
/// optional read-only assessment evidence.
pub fn recommend_stage_with_placement(
    definition: &StageProgrammeDefinition,
    history: &[SessionRecord],
    available: &[Equipment],
    placement: Option<&AssessmentEvidence>,
) -> StageRecommendation {
    let placement_view = placement_view(definition, placement);
    let mut stages_definitions: Vec<&StageDefinition> = definition
        .stages
        .iter()
        .filter(|stage| stage.stage <= definition.published_prefix)
        .collect();
    stages_definitions.sort_by_key(|stage| stage.stage);
    let eligible = eligible_records(history);
    let stages: Vec<StageCoverage> = stages_definitions
        .iter()
        .map(|stage| coverage_for_stage(definition, stage, history, &eligible))
        .collect();
    let published_ids: BTreeSet<&str> =
        preferred_occurrences(definition, definition.published_prefix)
            .into_iter()
            .map(|occurrence| occurrence.exercise_id.as_str())
            .collect();
    let any_matching_record = eligible.iter().any(|session| {
        published_ids.iter().any(|id| {
            catalogue_entry(id)
                .is_some_and(|entry| learning_paths::record_matches_builtin(session, entry))
        })
    });

    let mut reasons = Vec::new();
    let mut next_steps = Vec::new();
    let mut equipment_advice = Vec::new();
    let mut recommendation = None;
    let mut override_launch = None;
    let mut earliest_incomplete_stage = None;
    let mut tempo_advice = None;
    let mut context_advice = None;

    let mut status = if history.is_empty() {
        RecommendationStatus::NoHistory
    } else if eligible.is_empty() || !any_matching_record {
        RecommendationStatus::InsufficientData
    } else if stages.iter().all(|stage| stage.complete) {
        RecommendationStatus::Complete
    } else {
        RecommendationStatus::PartialEvidence
    };

    if status == RecommendationStatus::Complete {
        reasons.push(format!(
            "All published stages 0-{} are complete with best-ever three-gold results. This is an advanced fixed-study endpoint: it does not claim improvisation, musical interaction or professional proficiency.",
            definition.published_prefix
        ));
        next_steps.push(
            "Revisit any published stage for maintenance, or launch an exercise directly; the endpoint does not claim improvisation, musical interaction or professional proficiency."
                .into(),
        );
        return StageRecommendation {
            status,
            programme_key: STAGE_PROGRAMME_KEY,
            programme_version: definition.version,
            published_prefix: definition.published_prefix,
            earliest_incomplete_stage: None,
            recommendation,
            override_launch,
            stages,
            reasons,
            next_steps,
            equipment_advice,
            tempo_advice,
            context_advice,
            placement: placement_view,
        };
    }

    if status == RecommendationStatus::NoHistory {
        reasons.push("No saved performance history yet.".into());
    } else if status == RecommendationStatus::InsufficientData {
        reasons.push(format!(
            "Saved history has {} record(s), but no eligible current-version scored matches back the published stages; no placement or completion is inferred.",
            history.len()
        ));
    }

    let earliest = stages.iter().find(|stage| !stage.complete).cloned();
    if let Some(earliest) = earliest {
        earliest_incomplete_stage = Some(earliest.stage);
        let stage_definition = stage_by_number(definition, earliest.stage)
            .expect("published stage exists in definition");
        let primary = stage_primary_occurrences(definition, stage_definition);
        let incomplete: Vec<&OccurrenceDefinition> = primary
            .iter()
            .copied()
            .filter(|occurrence| best_stars_for(&occurrence.exercise_id, history) < 3)
            .collect();

        if status == RecommendationStatus::PartialEvidence {
            let later_evidence = stages
                .iter()
                .any(|stage| stage.stage > earliest.stage && stage.has_any_evidence);
            if !earliest.has_any_evidence && later_evidence {
                status = RecommendationStatus::SkippedStage;
                let later_stage = stages
                    .iter()
                    .find(|stage| stage.stage > earliest.stage && stage.has_any_evidence)
                    .map(|stage| format!("stage {} ({})", stage.stage, stage.title))
                    .unwrap_or_else(|| "a later stage".into());
                reasons.push(format!(
                    "Skipped-stage evidence: stage {} ({}) has no eligible evidence while {later_stage} has activity; earlier outcomes still need evidence.",
                    earliest.stage, earliest.title
                ));
            } else {
                reasons.push(format!(
                    "Stage {} ({}) is in progress: {} of {} primary exercises have best-ever three-gold results.",
                    earliest.stage,
                    earliest.title,
                    earliest.completed_primary_ids,
                    earliest.total_primary_ids
                ));
            }
        } else {
            reasons.push(format!(
                "Start with stage {} ({}): {} primary exercises introduce the named outcomes.",
                earliest.stage, earliest.title, earliest.total_primary_ids
            ));
        }

        let missing_outcomes: Vec<&str> = earliest
            .outcomes
            .iter()
            .filter(|outcome| outcome.status != OutcomeEvidenceStatus::Met)
            .map(|outcome| outcome.outcome_key.as_str())
            .collect();
        if !missing_outcomes.is_empty() {
            reasons.push(format!(
                "Missing named outcomes for stage {}: {}.",
                earliest.stage,
                missing_outcomes.join(", ")
            ));
        }

        // Find the first incomplete primary whose prerequisites and equipment
        // allow a normal recommendation.
        let mut chosen: Option<&OccurrenceDefinition> = None;
        for occurrence in &incomplete {
            let Some(entry) = catalogue_entry(&occurrence.exercise_id) else {
                continue;
            };
            let prereqs_ok = prerequisites_completed(occurrence, history);
            let equipment_ok =
                learning_paths::equipment_satisfied(&entry.metadata.equipment, available);
            if prereqs_ok && equipment_ok {
                chosen = Some(occurrence);
                break;
            }
        }

        if chosen.is_none()
            && let Some(first) = incomplete.first()
            && let Some(entry) = catalogue_entry(&first.exercise_id)
            && !learning_paths::equipment_satisfied(&entry.metadata.equipment, available)
        {
            status = RecommendationStatus::UnavailableEquipment;
            equipment_advice.extend(equipment_advice_for(entry, available));
            reasons.push(format!(
                "Unavailable equipment blocks the next step {} in stage {} ({}); the gate is advisory and direct launch remains available.",
                first.exercise_id, earliest.stage, earliest.title
            ));
            override_launch =
                direct_launch_for_occurrence(definition, first, history, available, None);
            next_steps.extend(equipment_advice.iter().cloned());
            next_steps.push(format!(
                "Direct launch {} as an advisory override if you want to try now; no attempt or completion is recorded until you play.",
                first.exercise_id
            ));
        } else if let Some(chosen) = chosen {
            let steps = published_stage_steps();
            let step = steps
                .iter()
                .find(|step| step.occurrence_key.as_deref() == Some(chosen.key.as_str()))
                .cloned();
            if let Some(step) = step {
                // Surface equipment or prerequisite advice for earlier
                // incomplete steps that were skipped in favour of this one.
                for earlier in &incomplete {
                    if earlier.key == chosen.key {
                        break;
                    }
                    if let Some(entry) = catalogue_entry(&earlier.exercise_id) {
                        let notes = equipment_advice_for(entry, available);
                        if !notes.is_empty() {
                            equipment_advice.extend(notes);
                        }
                        if !prerequisites_completed(earlier, history) {
                            reasons.push(format!(
                                "{} is waiting on {}.",
                                earlier.exercise_id,
                                earlier.prerequisites.join(", ")
                            ));
                        }
                    }
                }
                let title = catalogue_entry(&chosen.exercise_id)
                    .map(|entry| entry.title.clone())
                    .unwrap_or_else(|| chosen.exercise_id.clone());
                recommendations_advice(
                    chosen,
                    history,
                    available,
                    &mut tempo_advice,
                    &mut context_advice,
                    &mut equipment_advice,
                );
                recommendation = Some(RecommendedStep {
                    step: step.clone(),
                    outcome_key: chosen.outcome_key.clone(),
                    advisory_reasons: vec![format!(
                        "Recommended next occurrence {} for outcome {}.",
                        chosen.key,
                        chosen.outcome_key.as_deref().unwrap_or("stage outcome")
                    )],
                });
                next_steps.push(format!(
                    "Practice {} ({}) for stage {} ({}).",
                    title, chosen.exercise_id, earliest.stage, earliest.title
                ));
                if let Some(previous) = incomplete.first().filter(|first| first.key != chosen.key) {
                    override_launch = direct_launch_for_occurrence(
                        definition,
                        previous,
                        history,
                        available,
                        Some(chosen.key.as_str()),
                    );
                }
            }
        } else if let Some(first) = incomplete.first() {
            reasons.push(format!(
                "The next incomplete step {} needs advisory prerequisites: {}.",
                first.exercise_id,
                first.prerequisites.join(", ")
            ));
            recommendations_advice(
                first,
                history,
                available,
                &mut tempo_advice,
                &mut context_advice,
                &mut equipment_advice,
            );
            override_launch =
                direct_launch_for_occurrence(definition, first, history, available, None);
            next_steps.push(format!(
                "Complete the prerequisites for {}, or direct launch it as an override without recording a fake attempt.",
                first.exercise_id
            ));
        }
    }

    StageRecommendation {
        status,
        programme_key: STAGE_PROGRAMME_KEY,
        programme_version: definition.version,
        published_prefix: definition.published_prefix,
        earliest_incomplete_stage,
        recommendation,
        override_launch,
        stages,
        reasons,
        next_steps,
        equipment_advice,
        tempo_advice,
        context_advice,
        placement: placement_view,
    }
}

fn recommendations_advice(
    occurrence: &OccurrenceDefinition,
    history: &[SessionRecord],
    available: &[Equipment],
    tempo_advice: &mut Option<String>,
    context_advice: &mut Option<String>,
    equipment_advice: &mut Vec<String>,
) {
    *tempo_advice = tempo_advice_for(&occurrence.exercise_id, history);
    *context_advice = context_advice_for(&occurrence.exercise_id);
    if let Some(entry) = catalogue_entry(&occurrence.exercise_id) {
        equipment_advice.extend(equipment_advice_for(entry, available));
    }
}

/// Convenience wrapper using committed history and equipment with no optional
/// assessment evidence.
pub fn recommend_stage(history: &[SessionRecord], available: &[Equipment]) -> StageRecommendation {
    recommend_stage_with_placement(stage_programme(), history, available, None)
}

/// Directly launch a published occurrence with an explicit advisory override.
/// It returns the launch descriptor only; no attempt, star or completion is
/// created until a real performance is recorded.
pub fn direct_launch_stage_occurrence(
    definition: &StageProgrammeDefinition,
    occurrence_key: &str,
    history: &[SessionRecord],
    available: &[Equipment],
) -> Result<DirectLaunch, Vec<StageProgrammeError>> {
    let errors = validate_stage_programme(definition, builtin_catalogue());
    if !errors.is_empty() {
        return Err(errors);
    }
    let occurrence = preferred_occurrences(definition, definition.published_prefix)
        .into_iter()
        .find(|occurrence| occurrence.key == occurrence_key)
        .cloned()
        .ok_or_else(|| {
            vec![StageProgrammeError::UnknownPublishedOccurrence(
                occurrence_key.to_string(),
            )]
        })?;
    let recommendation = recommend_stage_with_placement(definition, history, available, None);
    let recommended_key = recommendation
        .recommendation
        .as_ref()
        .and_then(|recommended| recommended.step.occurrence_key.as_deref());
    direct_launch_for_occurrence(definition, &occurrence, history, available, recommended_key)
        .ok_or_else(|| {
            vec![StageProgrammeError::UnknownPublishedOccurrence(
                occurrence_key.to_string(),
            )]
        })
}

/// One documented equipment alternative for a stage-map step. It is shown as
/// optional information only and never creates kit evidence or a separate
/// completion path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StageEquipmentAlternative {
    pub equipment: Vec<Equipment>,
    pub note: String,
    pub available: bool,
}

/// One rendered-ready step of the published stage map. It carries the canonical
/// step, the learner's best-ever evidence and the advisory equipment state;
/// nothing here writes history.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StageMapStep {
    pub step: PathStep,
    pub title: String,
    pub stars: u8,
    pub attempted: bool,
    pub completed: bool,
    pub outcome_key: Option<String>,
    pub outcome_statement: Option<String>,
    pub role_label: &'static str,
    pub revisit_objective: Option<String>,
    pub changed_demand: Option<String>,
    pub equipment_required: Vec<Equipment>,
    pub equipment_missing: Vec<Equipment>,
    pub equipment_available: bool,
    pub fallback_in_use: bool,
    pub optional_alternative: Option<StageEquipmentAlternative>,
    /// Optional alternatives never award kit evidence; this is the explicit
    /// advisory text shown beside a fallback.
    pub alternative_note: Option<String>,
    pub advisory_reasons: Vec<String>,
    pub override_required: bool,
}

/// Per-intended-skill progress inside one stage's primary evidence. Revisits
/// are excluded so one exercise cannot count twice.
#[derive(Debug, Clone, PartialEq)]
pub struct StageSkillProgress {
    pub skill: SkillTag,
    pub total_primary_ids: usize,
    pub completed_primary_ids: usize,
    pub percent: f64,
}

/// One published stage with its named outcomes, per-skill progress and steps.
#[derive(Debug, Clone, PartialEq)]
pub struct StageMapStage {
    pub stage: u8,
    pub key: String,
    pub title: String,
    pub total_primary_ids: usize,
    pub completed_primary_ids: usize,
    pub complete: bool,
    pub outcomes: Vec<OutcomeEvidence>,
    pub skills: Vec<StageSkillProgress>,
    pub steps: Vec<StageMapStep>,
}

/// Complete published navigation view. `pool_skill_mastery` is the pool-wide
/// weighted skill percentage kept separate from the stage outcomes above.
#[derive(Debug, Clone, PartialEq)]
pub struct StageMapView {
    pub programme_key: &'static str,
    pub programme_version: u16,
    pub published_prefix: u8,
    pub recommendation: StageRecommendation,
    pub stages: Vec<StageMapStage>,
    pub pool_skill_mastery: Vec<learning_paths::SkillMastery>,
}

fn role_label(role: StageOccurrenceRole) -> &'static str {
    match role {
        StageOccurrenceRole::FirstTeaching => "First teaching",
        StageOccurrenceRole::ConsolidationApplication => "Consolidation",
        StageOccurrenceRole::Revisit => "Revisit",
    }
}

fn stage_map_step_for(
    definition: &StageProgrammeDefinition,
    occurrence: &OccurrenceDefinition,
    step: &PathStep,
    history: &[SessionRecord],
    eligible: &[&SessionRecord],
    available: &[Equipment],
    recommendation: &StageRecommendation,
) -> Option<StageMapStep> {
    let entry = catalogue_entry(&occurrence.exercise_id)?;
    let stars = best_stars_for(&occurrence.exercise_id, history);
    let attempted = has_eligible_attempt(&occurrence.exercise_id, eligible);
    // A revisit row references prior mastery of the primary occurrence; base
    // stars cannot show that its changed demand was played (issue 779), so it
    // is never marked complete.
    let completed = stars >= 3 && occurrence.role != StageOccurrenceRole::Revisit;
    let equipment_missing = missing_equipment(entry, available);
    let equipment_available =
        learning_paths::equipment_satisfied(&entry.metadata.equipment, available);
    let fallback_in_use =
        learning_paths::equipment_fallback(&entry.metadata.equipment, available).is_some();
    let optional_alternative =
        entry
            .metadata
            .equipment
            .fallback
            .as_ref()
            .map(|fallback| StageEquipmentAlternative {
                available: fallback
                    .equipment
                    .iter()
                    .all(|item| available.contains(item)),
                equipment: fallback.equipment.clone(),
                note: fallback.note.clone(),
            });
    let alternative_note = optional_alternative.as_ref().map(|alternative| {
        let mut text = if alternative.available {
            format!("Optional alternative: {}.", alternative.note)
        } else {
            let missing: Vec<&str> = alternative
                .equipment
                .iter()
                .copied()
                .filter(|item| !available.contains(item))
                .map(equipment_label)
                .collect();
            format!(
                "Optional alternative needs {}: {}.",
                missing.join(", "),
                alternative.note
            )
        };
        text.push_str(" Optional alternatives do not award kit evidence.");
        text
    });
    let prereqs_ok = prerequisites_completed(occurrence, history);
    let recommended_key = recommendation
        .recommendation
        .as_ref()
        .and_then(|recommended| recommended.step.occurrence_key.as_deref());
    let mut advisory_reasons = Vec::new();
    if !equipment_available {
        advisory_reasons.extend(equipment_advice_for(entry, available));
    }
    if !prereqs_ok {
        advisory_reasons.push(format!(
            "Advisory prerequisite gate: complete {} first, or use this direct launch as an override.",
            occurrence.prerequisites.join(", ")
        ));
    }
    let override_required =
        !equipment_available || !prereqs_ok || recommended_key != Some(occurrence.key.as_str());
    let outcome_statement = occurrence.outcome_key.as_deref().and_then(|key| {
        stage_by_number(definition, occurrence.stage)
            .and_then(|stage| {
                stage
                    .observable_outcomes
                    .iter()
                    .find(|outcome| outcome.key == key)
            })
            .map(|outcome| outcome.statement.clone())
    });
    Some(StageMapStep {
        step: step.clone(),
        title: entry.title.clone(),
        stars,
        attempted,
        completed,
        outcome_key: occurrence.outcome_key.clone(),
        outcome_statement,
        role_label: role_label(occurrence.role),
        revisit_objective: occurrence.revisit_objective.clone(),
        changed_demand: occurrence.changed_demand.clone(),
        equipment_required: entry.metadata.equipment.required.clone(),
        equipment_missing,
        equipment_available,
        fallback_in_use,
        optional_alternative,
        alternative_note,
        advisory_reasons,
        override_required,
    })
}

/// Build the published stage-map view from the same canonical catalogue,
/// history and progression selectors used by the rest of the app. Only stages
/// up to the published prefix and their resolved occurrences are exposed;
/// held-out probes and future stages remain hidden. Later publication just
/// grows the definition/prefix and this view follows without UI changes.
pub fn stage_map_view(
    definition: &StageProgrammeDefinition,
    history: &[SessionRecord],
    available: &[Equipment],
) -> StageMapView {
    let recommendation = recommend_stage_with_placement(definition, history, available, None);
    let eligible = eligible_records(history);
    let steps = resolve_stage_programme(definition, builtin_catalogue()).unwrap_or_default();
    let mut stages = Vec::new();
    for number in 0..=definition.published_prefix {
        let Some(stage_definition) = stage_by_number(definition, number) else {
            continue;
        };
        let Some(coverage) = recommendation
            .stages
            .iter()
            .find(|coverage| coverage.stage == number)
        else {
            continue;
        };
        let mut stage_steps = Vec::new();
        for step in steps
            .iter()
            .filter(|step| step.stage_index == stage_definition.stage as usize)
        {
            let Some(occurrence) = step.occurrence_key.as_deref().and_then(|key| {
                definition
                    .occurrences
                    .iter()
                    .find(|occurrence| occurrence.key == key)
            }) else {
                continue;
            };
            if let Some(view_step) = stage_map_step_for(
                definition,
                occurrence,
                step,
                history,
                &eligible,
                available,
                &recommendation,
            ) {
                stage_steps.push(view_step);
            }
        }
        // Per-skill progress over distinct primary occurrences of this stage.
        let mut skill_order = Vec::new();
        let mut skill_totals: BTreeMap<SkillTag, (usize, usize)> = BTreeMap::new();
        let mut seen_primary = BTreeSet::new();
        for occurrence in stage_primary_occurrences(definition, stage_definition) {
            if !seen_primary.insert(occurrence.exercise_id.clone()) {
                continue;
            }
            let skill = occurrence.intended_skill;
            if !skill_totals.contains_key(&skill) {
                skill_order.push(skill);
            }
            let entry = skill_totals.entry(skill).or_insert((0, 0));
            entry.0 += 1;
            if best_stars_for(&occurrence.exercise_id, history) >= 3 {
                entry.1 += 1;
            }
        }
        let skills = skill_order
            .into_iter()
            .map(|skill| {
                let (total, completed) = skill_totals[&skill];
                StageSkillProgress {
                    skill,
                    total_primary_ids: total,
                    completed_primary_ids: completed,
                    percent: if total == 0 {
                        0.0
                    } else {
                        100.0 * completed as f64 / total as f64
                    },
                }
            })
            .collect();
        stages.push(StageMapStage {
            stage: stage_definition.stage,
            key: stage_definition.key.clone(),
            title: stage_definition.title.clone(),
            total_primary_ids: coverage.total_primary_ids,
            completed_primary_ids: coverage.completed_primary_ids,
            complete: coverage.complete,
            outcomes: coverage.outcomes.clone(),
            skills,
            steps: stage_steps,
        });
    }
    StageMapView {
        programme_key: definition_key(definition),
        programme_version: definition.version,
        published_prefix: definition.published_prefix,
        recommendation,
        stages,
        pool_skill_mastery: learning_paths::skill_mastery(history),
    }
}

fn definition_key(definition: &StageProgrammeDefinition) -> &'static str {
    // The committed definition is keyed by the canonical programme key; a
    // fixture definition still presents the same stable key.
    let _ = definition;
    STAGE_PROGRAMME_KEY
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::learning_paths::{
        ALL_EQUIPMENT, STAGE_JOURNEY_ID, best_gold_stars, learning_paths, path_progress,
        path_steps, skill_mastery_for, validate_pathways,
    };
    use crate::{AppMode, InputSource};
    use rudiment_core::{SCORING_VERSION, SessionSummary};
    use std::path::Path;

    fn manifest() -> serde_json::Value {
        let path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("public/exercises/rudiments/manifest.json");
        serde_json::from_str(&std::fs::read_to_string(path).expect("manifest readable"))
            .expect("manifest JSON")
    }

    fn summary(score: f64) -> SessionSummary {
        SessionSummary {
            score: Some(score),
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

    fn record(id: &str, exercise_id: &str, score: f64, bpm: f64) -> SessionRecord {
        SessionRecord {
            id: id.into(),
            ended_at: "2026-01-01T00:00:00Z".into(),
            exercise_id: exercise_id.into(),
            exercise_title: exercise_id.into(),
            exercise_hash: String::new(),
            bpm,
            input_mode: InputSource::Demo,
            scoring_version: SCORING_VERSION.into(),
            tolerance_ms: 35.0,
            latency_ms: 0.0,
            summary: summary(score),
            observed: vec![],
            aggregates: None,
            schema_version: 1,
            mode: AppMode::Performance,
        }
    }

    fn retired_record(id: &str, exercise_id: &str) -> SessionRecord {
        let mut record = record(id, exercise_id, 100.0, 80.0);
        record.scoring_version = "0".into();
        record
    }

    fn complete_ids(ids: &[&str]) -> Vec<SessionRecord> {
        ids.iter()
            .enumerate()
            .map(|(index, id)| record(&format!("gold-{index}-{id}"), id, 100.0, 90.0))
            .collect()
    }

    fn all_primary_ids_for_stage(stage_number: u8) -> Vec<String> {
        let definition = stage_programme();
        let stage = stage_by_number(definition, stage_number).expect("stage");
        primary_ids_for_stage(definition, stage)
    }

    fn published_primary_ids() -> Vec<String> {
        let definition = stage_programme();
        (0..=definition.published_prefix)
            .flat_map(all_primary_ids_for_stage)
            .collect()
    }

    fn fnv1a(parts: &[String]) -> u64 {
        let mut hash = 0xcbf29ce484222325_u64;
        for part in parts {
            for byte in part.as_bytes() {
                hash ^= u64::from(*byte);
                hash = hash.wrapping_mul(0x100000001b3);
            }
            hash ^= 0xff;
            hash = hash.wrapping_mul(0x100000001b3);
        }
        hash
    }

    fn focused_path_golden() -> Vec<(&'static str, u64)> {
        learning_paths()
            .iter()
            .map(|definition| {
                let steps = path_steps(definition.id).expect("path resolves");
                let parts: Vec<String> = steps
                    .iter()
                    .map(|step| format!("{}:{}:{}", step.path_id, step.stage_id, step.exercise_id))
                    .collect();
                (definition.id, fnv1a(&parts))
            })
            .collect()
    }

    #[test]
    fn definition_is_versioned_and_valid_for_published_prefix() {
        let definition = stage_programme();
        assert_eq!(definition.version, STAGE_PROGRAMME_VERSION);
        assert_eq!(definition.mapping_schema_version, 1);
        assert_eq!(definition.published_prefix, 10);
        let errors = validate_stage_programme(definition, builtin_catalogue());
        assert!(errors.is_empty(), "definition errors: {errors:#?}");
        let view = stage_programme_pool_view();
        assert_eq!(
            view.stage_programme,
            Some(StageProgrammeBinding {
                key: STAGE_PROGRAMME_KEY,
                version: STAGE_PROGRAMME_VERSION
            })
        );
        for path in learning_paths() {
            assert!(path.view.stage_programme.is_none());
        }
        let focus_tags: BTreeSet<SkillTag> = definition
            .stages
            .iter()
            .flat_map(|stage| stage.focus_skill_tags.iter().copied())
            .collect();
        for tag in SkillTag::ALL {
            assert!(focus_tags.contains(&tag), "missing focus tag {tag}");
        }
        // Stage 2 starts with counting through S01 omissions and reaches the
        // F07 foot anchor; stage 1 starts with alternating F02 eighths.
        let first_stage2 = stage_by_number(definition, 2)
            .map(|stage| {
                stage_primary_occurrences(definition, stage)[0]
                    .exercise_id
                    .clone()
            })
            .unwrap();
        assert_eq!(first_stage2, "s01_on_beat_omission");
        let stage2: Vec<String> =
            stage_primary_occurrences(definition, stage_by_number(definition, 2).unwrap())
                .into_iter()
                .map(|occurrence| occurrence.exercise_id.clone())
                .collect();
        assert!(stage2.contains(&"f07_singles_kick_quarters".to_string()));
        assert!(
            stage2
                .iter()
                .position(|id| id == "s01_on_beat_omission")
                .unwrap()
                < stage2
                    .iter()
                    .position(|id| id == "f07_singles_kick_quarters")
                    .unwrap()
        );
        // Optional warm-ups and held-out assessment never enter occurrences.
        assert!(!definition.occurrences.iter().any(|occurrence| {
            occurrence.exercise_id.starts_with("w10_")
                || occurrence.exercise_id.starts_with("w11_")
                || occurrence.exercise_id.starts_with("w12_")
                || occurrence.exercise_id == "s04_eighth_displacement_assessment"
        }));
        // L03's nested-cycle revisit and G04 recovery revisit have explicit
        // objectives and stable occurrence keys.
        let revisit_keys: BTreeSet<&str> = definition
            .occurrences
            .iter()
            .filter(|occurrence| occurrence.role == StageOccurrenceRole::Revisit)
            .filter_map(|occurrence| occurrence.revisit_objective.as_deref())
            .collect();
        assert!(revisit_keys.len() >= 4);
        for key in [
            "stage-3-f07-foot-anchor-return",
            "stage-7-l03-nested-cycles",
            "stage-5-g02-abab",
            "stage-5-g02-aabb",
            "stage-5-w09-hand-change-phrase",
            "stage-8-g05-swing-transfer",
        ] {
            let occurrence = definition
                .occurrences
                .iter()
                .find(|occurrence| occurrence.key == key)
                .unwrap_or_else(|| panic!("missing revisit {key}"));
            assert!(
                occurrence
                    .revisit_objective
                    .as_deref()
                    .is_some_and(|s| !s.is_empty())
            );
            assert!(
                occurrence
                    .changed_demand
                    .as_deref()
                    .is_some_and(|s| !s.is_empty())
            );
        }
        // All seven authored skill tags appear in the canonical metadata of
        // programme occurrence IDs too.
        let occurrence_tags: BTreeSet<SkillTag> = definition
            .occurrences
            .iter()
            .flat_map(|occurrence| {
                catalogue_entry(&occurrence.exercise_id)
                    .unwrap()
                    .metadata
                    .skill_tags
                    .iter()
                    .map(|tag| tag.tag)
            })
            .collect();
        for tag in SkillTag::ALL {
            assert!(occurrence_tags.contains(&tag), "occurrence IDs lack {tag}");
        }
    }

    #[test]
    fn resolver_is_deterministic_and_keeps_future_stages_out_of_navigation() {
        let definition = stage_programme();
        let first = resolve_stage_programme(definition, builtin_catalogue()).expect("valid");
        let second = resolve_stage_programme(definition, builtin_catalogue()).expect("valid");
        assert_eq!(first, second);
        assert!(!first.is_empty());
        assert!(
            first
                .windows(2)
                .all(|pair| pair[0].stage_index <= pair[1].stage_index)
        );
        assert!(first.iter().all(|step| step.stage_index <= 10));
        assert!(!first.iter().any(|step| step.stage_index > 10));
        assert_eq!(first[0].exercise_id, "f01_singles_quarters");
        assert_eq!(
            first[0].occurrence_key.as_deref(),
            Some("stage-0-f01_singles_quarters")
        );
        assert_eq!(first[0].role, Some(StageOccurrenceRole::FirstTeaching));
        assert_eq!(first[0].intended_skill, Some(SkillTag::Rudiments));
        assert!(first.iter().any(|step| step.occurrence_key.as_deref()
            == Some("stage-3-f07-foot-anchor-return")
            && step.role == Some(StageOccurrenceRole::Revisit)
            && step.revisit_objective.is_some()));
        assert!(
            !first
                .iter()
                .any(|step| step.occurrence_key.as_deref() == Some("stage-5-g04-groove-recovery"))
        );
        assert!(first.iter().any(|step| step.occurrence_key.as_deref()
            == Some("stage-8-g05-swing-transfer")
            && step.role == Some(StageOccurrenceRole::Revisit)
            && step.revisit_objective.is_some()));
        assert!(
            !first
                .iter()
                .any(|step| step.exercise_id == "s04_eighth_displacement_assessment")
        );
        for step in &first {
            let entry = catalogue_entry(step.exercise_id).unwrap();
            assert!(step.stage_key.is_some());
            assert_eq!(step.intended_skill, Some(intended_skill_for(entry)));
        }
        // Future stage 10 stays out of the definition and navigation.
        let future: Vec<&OccurrenceDefinition> = definition
            .occurrences
            .iter()
            .filter(|occurrence| occurrence.stage > definition.published_prefix)
            .collect();
        assert!(future.is_empty());
        assert!(first.iter().all(|step| step.stage_index <= 10));
    }

    #[test]
    fn validation_rejects_cycles_unknown_duplicates_forward_assessment_and_empty_or_uncovered_publication()
     {
        let base = stage_programme().clone();
        let catalogue = builtin_catalogue();

        // Wrong version.
        let mut wrong = base.clone();
        wrong.version = 99;
        assert!(
            validate_stage_programme(&wrong, catalogue)
                .iter()
                .any(|error| matches!(error, StageProgrammeError::WrongVersion { .. }))
        );

        // Unknown exercise ID.
        let mut unknown = base.clone();
        unknown.occurrences[0].exercise_id = "not_a_canonical_id".into();
        assert!(
            validate_stage_programme(&unknown, catalogue)
                .iter()
                .any(|error| matches!(error, StageProgrammeError::UnknownExerciseId { .. }))
        );

        // Duplicate occurrence key.
        let mut duplicate_key = base.clone();
        let clone = duplicate_key.occurrences[0].clone();
        duplicate_key.occurrences.push(clone);
        assert!(
            validate_stage_programme(&duplicate_key, catalogue)
                .iter()
                .any(|error| matches!(error, StageProgrammeError::DuplicateOccurrenceKey(_)))
        );

        // Unreasoned duplicate canonical ID (a second primary, no revisit).
        let mut duplicate_id = base.clone();
        let mut duplicate = duplicate_id
            .occurrences
            .iter()
            .find(|occurrence| occurrence.exercise_id == "f02_singles_eighths")
            .unwrap()
            .clone();
        duplicate.key = "duplicate-f02".into();
        duplicate_id.occurrences.push(duplicate);
        assert!(
            validate_stage_programme(&duplicate_id, catalogue)
                .iter()
                .any(|error| matches!(
                    error,
                    StageProgrammeError::DuplicateExerciseWithoutReason { .. }
                ))
        );

        // Unreasoned revisit without an objective.
        let mut empty_objective = base.clone();
        let revisit = empty_objective
            .occurrences
            .iter_mut()
            .find(|occurrence| occurrence.role == StageOccurrenceRole::Revisit)
            .unwrap();
        revisit.revisit_objective = Some("  ".into());
        assert!(
            validate_stage_programme(&empty_objective, catalogue)
                .iter()
                .any(|error| matches!(error, StageProgrammeError::InvalidRevisitObjective { .. }))
        );

        // Unknown prerequisite.
        let mut unknown_prereq = base.clone();
        unknown_prereq
            .occurrences
            .iter_mut()
            .find(|occurrence| occurrence.exercise_id == "f02_singles_eighths")
            .unwrap()
            .prerequisites = vec!["missing_prerequisite".into()];
        assert!(
            validate_stage_programme(&unknown_prereq, catalogue)
                .iter()
                .any(|error| matches!(error, StageProgrammeError::UnknownPrerequisite { .. }))
        );

        // Forward prerequisite.
        let mut forward = base.clone();
        forward
            .occurrences
            .iter_mut()
            .find(|occurrence| occurrence.exercise_id == "f01_singles_quarters")
            .unwrap()
            .prerequisites = vec!["f02_singles_eighths".into()];
        assert!(
            validate_stage_programme(&forward, catalogue)
                .iter()
                .any(|error| matches!(error, StageProgrammeError::ForwardPrerequisite { .. }))
        );

        // Cycle between two canonical IDs.
        let mut cycle = base.clone();
        for occurrence in &mut cycle.occurrences {
            if occurrence.exercise_id == "f01_singles_quarters" {
                occurrence.prerequisites = vec!["f02_singles_eighths".into()];
            }
            if occurrence.exercise_id == "f02_singles_eighths" {
                occurrence.prerequisites = vec!["f01_singles_quarters".into()];
            }
        }
        assert!(
            validate_stage_programme(&cycle, catalogue)
                .iter()
                .any(|error| matches!(error, StageProgrammeError::PrerequisiteCycle(_)))
        );

        // Assessment leakage (held-out probe injected, and a profile-role
        // assessment exercise).
        let mut leakage = base.clone();
        leakage.occurrences.push(OccurrenceDefinition {
            key: "leaked-assessment".into(),
            stage: 0,
            exercise_id: "s04_eighth_displacement_assessment".into(),
            role: StageOccurrenceRole::FirstTeaching,
            outcome_key: Some("pulse-even-quarters".into()),
            intended_skill: SkillTag::Reading,
            prerequisites: Vec::new(),
            revisit_objective: None,
            changed_demand: None,
            primary_stage: Some(0),
        });
        assert!(
            validate_stage_programme(&leakage, catalogue)
                .iter()
                .any(|error| matches!(error, StageProgrammeError::AssessmentLeakage { .. }))
        );

        // Empty published stage.
        let mut empty_stage = base.clone();
        empty_stage
            .occurrences
            .retain(|occurrence| occurrence.stage != 1);
        assert!(
            validate_stage_programme(&empty_stage, catalogue)
                .iter()
                .any(|error| matches!(
                    error,
                    StageProgrammeError::EmptyPublishedStage { stage: 1 }
                ))
        );

        // Uncovered published outcome: removing the study that covers stage
        // 5's phrase-rudiment-application makes the published prefix invalid.
        let mut uncovered = base.clone();
        uncovered.published_prefix = 5;
        uncovered.occurrences.retain(|occurrence| {
            !(occurrence.stage == 5 && occurrence.exercise_id == "g06_long_phrase_return")
        });
        let errors = validate_stage_programme(&uncovered, catalogue);
        assert!(errors.iter().any(|error| matches!(
            error,
            StageProgrammeError::UncoveredOutcome { stage: 5, outcome_key } if outcome_key == "phrase-rudiment-application"
        )));

        // Non-contiguous publication / fixture-only future stages: future
        // stages remain allowed while unpublished, but publication needs every
        // stage in the prefix.
        let mut gap = base.clone();
        gap.published_prefix = 12;
        assert!(
            validate_stage_programme(&gap, catalogue)
                .iter()
                .any(|error| matches!(error, StageProgrammeError::NonContiguousPublication { .. }))
        );

        // Contiguous published prefix + fixture future stage: adding a fixture
        // stage above the prefix is valid if it is structurally sound.
        let mut fixture = base.clone();
        fixture.stages.push(StageDefinition {
            stage: 11,
            key: "fixture-future".into(),
            title: "Fixture future".into(),
            observable_outcomes: vec![StageOutcomeDefinition {
                key: "fixture-outcome".into(),
                statement: "Fixture outcome".into(),
            }],
            focus_skill_tags: vec![SkillTag::Reading],
            first_teaching_ids: Vec::new(),
            consolidation_application_ids: Vec::new(),
            evidence: vec!["Fixture-only".into()],
            unseen_evidence: true,
            missing_outcomes: vec!["Fixture-only future gap".into()],
        });
        assert!(validate_stage_programme(&fixture, catalogue).is_empty());
        assert!(
            resolve_stage_programme(&fixture, catalogue)
                .expect("future fixture stays out of navigation")
                .iter()
                .all(|step| step.stage_index <= 10)
        );
    }

    #[test]
    fn five_focused_paths_and_history_compatibility_are_preserved() {
        validate_pathways().expect("focused paths stay valid");
        let ids: Vec<&str> = learning_paths().iter().map(|path| path.id).collect();
        assert_eq!(
            ids,
            vec![
                "foundations",
                "pas-40",
                "syncopation",
                "limb-independence",
                "groove"
            ]
        );
        // Golden fingerprints pin every focused path's resolved order. The
        // expected values are filled from the unchanged pre-Z02 resolution.
        let golden = focused_path_golden();
        assert_eq!(
            golden,
            vec![
                ("foundations", 6467418625169824269),
                ("pas-40", 9943021121856103479),
                ("syncopation", 6686866515020879394),
                ("limb-independence", 11293413128441284932),
                ("groove", 16805331076196134934),
            ]
        );

        // Best-ever three-gold completion and shared history across focused
        // paths and the stage programme.
        let history = vec![
            record("first", "f01_singles_quarters", 100.0, 72.0),
            record("weaker", "f01_singles_quarters", 78.0, 60.0),
        ];
        assert_eq!(best_gold_stars("f01_singles_quarters", &history), 3);
        let foundation = path_progress("foundations", &history).unwrap();
        assert_eq!(foundation.completed_steps, 1);
        let recommendation = recommend_stage(&history, &ALL_EQUIPMENT);
        assert!(recommendation.stages[0].complete);
        assert_eq!(recommendation.earliest_incomplete_stage, Some(1));
        assert_eq!(
            recommendation.recommendation.unwrap().step.exercise_id,
            "f02_singles_eighths"
        );

        // Retired scoring versions do not count as completion/evidence.
        let retired = vec![retired_record("old", "f01_singles_quarters")];
        assert_eq!(best_gold_stars("f01_singles_quarters", &retired), 0);
        let insufficient = recommend_stage(&retired, &ALL_EQUIPMENT);
        assert_eq!(insufficient.status, RecommendationStatus::InsufficientData);
        assert_eq!(
            insufficient.recommendation.unwrap().step.exercise_id,
            "f01_singles_quarters"
        );

        // Legacy content-hash identity matches the canonical exercise.
        let entry = catalogue_entry("f01_singles_quarters").unwrap();
        let mut legacy = record("legacy", "legacy-singles-quarter", 100.0, 80.0);
        legacy.exercise_hash = entry.sha256.clone();
        assert_eq!(best_gold_stars("f01_singles_quarters", &[legacy]), 3);

        // Missing/corrupt scores (no summary score) contribute nothing.
        let mut unscored = record("unscored", "f01_singles_quarters", 100.0, 80.0);
        unscored.summary.score = None;
        assert_eq!(best_gold_stars("f01_singles_quarters", &[unscored]), 0);
    }

    #[test]
    fn recommendation_statuses_cover_no_history_partial_complete_skipped_gear_and_insufficient() {
        // No history.
        let fresh = recommend_stage(&[], &ALL_EQUIPMENT);
        assert_eq!(fresh.status, RecommendationStatus::NoHistory);
        assert_eq!(
            fresh.recommendation.as_ref().unwrap().step.exercise_id,
            "f01_singles_quarters"
        );
        assert!(
            fresh
                .next_steps
                .iter()
                .any(|step| step.contains("f01_singles_quarters"))
        );
        assert!(
            fresh
                .reasons
                .iter()
                .any(|reason| reason.contains("No saved"))
        );
        assert!(
            fresh
                .tempo_advice
                .as_deref()
                .is_some_and(|advice| advice.contains("Tempo guidance only"))
        );
        assert!(
            fresh
                .context_advice
                .as_deref()
                .is_some_and(|advice| advice.contains("Context only"))
        );

        // Partial evidence: stage 0 complete, stage 1 started at 2 stars.
        let mut partial_history = complete_ids(&["f01_singles_quarters"]);
        partial_history.push(record("partial-f02", "f02_singles_eighths", 80.0, 68.0));
        let partial = recommend_stage(&partial_history, &ALL_EQUIPMENT);
        assert_eq!(partial.status, RecommendationStatus::PartialEvidence);
        assert_eq!(partial.earliest_incomplete_stage, Some(1));
        assert_eq!(
            partial.recommendation.as_ref().unwrap().step.exercise_id,
            "f02_singles_eighths"
        );
        assert!(partial.stages[1].outcomes.iter().any(|outcome| {
            outcome.outcome_key == "subdivision-straight-eighths"
                && outcome.status == OutcomeEvidenceStatus::InProgress
                && outcome.eligible_ids == vec!["f02_singles_eighths"]
        }));
        assert_eq!(
            partial.stages[0].outcomes[0].status,
            OutcomeEvidenceStatus::Met
        );

        // Complete: all primary IDs in published stages have 3 gold stars.
        let complete_history = complete_ids(
            &published_primary_ids()
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>(),
        );
        let complete = recommend_stage(&complete_history, &ALL_EQUIPMENT);
        assert_eq!(complete.status, RecommendationStatus::Complete);
        assert!(complete.recommendation.is_none());
        assert!(complete.stages.iter().all(|stage| stage.complete));
        assert!(
            complete
                .reasons
                .iter()
                .any(|reason| reason.contains("best-ever three-gold"))
        );
        assert!(complete.tempo_advice.is_none());

        // Skipped stage: activity in stage 2 while stage 0 has no evidence.
        let skipped_history = complete_ids(&["s01_on_beat_omission"]);
        let skipped = recommend_stage(&skipped_history, &ALL_EQUIPMENT);
        assert_eq!(skipped.status, RecommendationStatus::SkippedStage);
        assert_eq!(skipped.earliest_incomplete_stage, Some(0));
        assert_eq!(
            skipped.recommendation.as_ref().unwrap().step.exercise_id,
            "f01_singles_quarters"
        );
        assert!(
            skipped
                .reasons
                .iter()
                .any(|reason| reason.contains("Skipped-stage"))
        );
        assert!(!skipped.stages[0].complete);

        // Insufficient data: records exist but none are eligible scored
        // current-version matches.
        let unmatched = vec![record("unmatched", "personal-import", 100.0, 90.0)];
        let insufficient = recommend_stage(&unmatched, &ALL_EQUIPMENT);
        assert_eq!(insufficient.status, RecommendationStatus::InsufficientData);
        assert!(!insufficient.stages[0].complete);
        assert!(
            insufficient
                .reasons
                .iter()
                .any(|reason| reason.contains("no eligible"))
        );

        // Equipment alternatives: stages 0-2 complete. A practice pad can use
        // the documented kit fallback, while no playable setup blocks the next
        // step with an advisory gate and a direct-launch override.
        let stages_zero_to_two: Vec<String> = (0..=2).flat_map(all_primary_ids_for_stage).collect();
        let pre_kit = complete_ids(
            &stages_zero_to_two
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>(),
        );
        let pad_only = [Equipment::PracticePad];
        let pad = recommend_stage(&pre_kit, &pad_only);
        assert_eq!(pad.status, RecommendationStatus::PartialEvidence);
        assert_eq!(
            pad.recommendation.as_ref().unwrap().step.exercise_id,
            "f14_basic_groove_quarters"
        );
        assert!(
            pad.equipment_advice
                .iter()
                .any(|advice| advice.contains("fallback"))
        );
        let no_gear = [Equipment::Metronome];
        let gear = recommend_stage(&pre_kit, &no_gear);
        assert_eq!(gear.status, RecommendationStatus::UnavailableEquipment);
        assert!(gear.recommendation.is_none());
        assert!(
            gear.equipment_advice
                .iter()
                .any(|advice| advice.contains("drum kit") || advice.contains("Required equipment"))
        );
        assert!(
            gear.override_launch
                .as_ref()
                .is_some_and(|launch| launch.override_required)
        );
        assert!(
            gear.next_steps
                .iter()
                .any(|step| step.contains("Direct launch"))
        );
        // Full kit recommends the same stage normally.
        let kit = recommend_stage(&pre_kit, &ALL_EQUIPMENT);
        assert_eq!(kit.status, RecommendationStatus::PartialEvidence);
        assert_eq!(
            kit.recommendation.as_ref().unwrap().step.exercise_id,
            "f14_basic_groove_quarters"
        );
        assert!(
            kit.recommendation
                .as_ref()
                .unwrap()
                .step
                .occurrence_key
                .is_some()
        );
    }

    #[test]
    fn named_outcomes_use_distinct_ids_and_are_not_a_global_tag_average() {
        let definition = stage_programme();
        let history = complete_ids(&["f14_basic_groove_quarters"]);
        let recommendation = recommend_stage(&history, &ALL_EQUIPMENT);
        let stage3 = recommendation
            .stages
            .iter()
            .find(|stage| stage.stage == 3)
            .unwrap();
        let backbeat = stage3
            .outcomes
            .iter()
            .find(|outcome| outcome.outcome_key == "backbeat-quarter")
            .unwrap();
        assert_eq!(backbeat.eligible_ids, vec!["f14_basic_groove_quarters"]);
        assert_eq!(backbeat.completed_ids, vec!["f14_basic_groove_quarters"]);
        assert_eq!(backbeat.status, OutcomeEvidenceStatus::Met);
        let kick = stage3
            .outcomes
            .iter()
            .find(|outcome| outcome.outcome_key == "backbeat-kick-variation")
            .unwrap();
        assert!(!kick.eligible_ids.is_empty());
        assert!(
            kick.eligible_ids
                .iter()
                .all(|id| id != "f14_basic_groove_quarters")
        );
        assert_eq!(kick.status, OutcomeEvidenceStatus::NotStarted);
        // Stage completion still needs all primary IDs and every outcome.
        assert!(!stage3.complete);
        // Global weighted skill mastery is a separate aggregate; it can be
        // non-zero while stage coverage remains incomplete.
        let groove_mastery = skill_mastery_for(SkillTag::Groove, &history);
        assert!(groove_mastery.completed >= 1);
        assert!(!recommendation.stages[0].complete);
        // Distinct eligible IDs are deduplicated even when a revisit reuses a
        // canonical ID.
        let definition_with_revisit = definition;
        let stage1_outcome = outcome_evidence(
            definition_with_revisit,
            stage_by_number(definition_with_revisit, 1).unwrap(),
            &[],
            &[],
        );
        assert!(stage1_outcome.iter().all(|outcome| {
            let mut unique = BTreeSet::new();
            outcome.eligible_ids.iter().all(|id| unique.insert(id))
        }));
    }

    #[test]
    fn placement_evidence_is_read_only_with_absence_fallback() {
        let definition = stage_programme();
        let empty: Vec<SessionRecord> = Vec::new();
        let baseline = recommend_stage_with_placement(definition, &empty, &ALL_EQUIPMENT, None);
        assert_eq!(
            baseline.placement.state,
            PlacementEvidenceState::AbsentFallback
        );
        assert_eq!(
            baseline.recommendation.as_ref().unwrap().step.exercise_id,
            "f01_singles_quarters"
        );

        let evidence = AssessmentEvidence {
            source: "placement-assessment".into(),
            completed_outcome_keys: vec!["pulse-even-quarters".into(), "unknown-outcome".into()],
            completed_exercise_ids: vec![
                "f14_basic_groove_quarters".into(),
                "not-published".into(),
            ],
        };
        let with_evidence =
            recommend_stage_with_placement(definition, &empty, &ALL_EQUIPMENT, Some(&evidence));
        match &with_evidence.placement.state {
            PlacementEvidenceState::ReadOnlyProvided {
                accepted_outcome_keys,
                accepted_exercise_ids,
                ignored_keys,
            } => {
                assert_eq!(
                    accepted_outcome_keys,
                    &vec!["pulse-even-quarters".to_string()]
                );
                assert_eq!(
                    accepted_exercise_ids,
                    &vec!["f14_basic_groove_quarters".to_string()]
                );
                assert_eq!(ignored_keys.len(), 2);
            }
            other => panic!("expected read-only placement evidence, got {other:?}"),
        }
        // No attempts, stars or completion were fabricated by the evidence.
        assert_eq!(best_gold_stars("f01_singles_quarters", &empty), 0);
        assert_eq!(with_evidence.status, RecommendationStatus::NoHistory);
        assert_eq!(
            with_evidence.recommendation.unwrap().step.exercise_id,
            baseline.recommendation.unwrap().step.exercise_id
        );
        let progress = path_progress("foundations", &empty).unwrap();
        assert_eq!(progress.completed_steps, 0);
    }

    #[test]
    fn direct_launch_and_override_do_not_fabricate_attempts_and_remount_is_stable() {
        let definition = stage_programme();
        let history: Vec<SessionRecord> = Vec::new();
        let no_gear = [Equipment::Metronome];
        let before = recommend_stage_with_placement(definition, &history, &no_gear, None);
        let launch = direct_launch_stage_occurrence(
            definition,
            "stage-3-f14_basic_groove_quarters",
            &history,
            &no_gear,
        )
        .expect("published occurrence launches with override");
        assert!(launch.override_required);
        assert!(!launch.records_attempt);
        assert!(
            launch
                .advisory_reasons
                .iter()
                .any(|reason| reason.contains("equipment") || reason.contains("drum kit"))
        );
        assert_eq!(launch.step.exercise_id, "f14_basic_groove_quarters");
        // Nothing was written: history, stars and recommendation are unchanged.
        assert!(history.is_empty());
        assert_eq!(best_gold_stars("f14_basic_groove_quarters", &history), 0);
        let after = recommend_stage_with_placement(definition, &history, &no_gear, None);
        assert_eq!(before, after);

        // Published stage 8 launches with the same advisory override: no
        // fabricated attempt and no equipment gate.
        let stage8_launch = direct_launch_stage_occurrence(
            definition,
            "stage-8-c01_six_eight_pulse_grouping",
            &history,
            &no_gear,
        )
        .expect("published stage 8 occurrence launches with override");
        assert!(stage8_launch.override_required);
        assert!(!stage8_launch.records_attempt);
        assert_eq!(
            stage8_launch.step.exercise_id,
            "c01_six_eight_pulse_grouping"
        );
        // Held-out assessment cannot be launched.
        assert!(
            direct_launch_stage_occurrence(
                definition,
                "stage-0-s04_eighth_displacement_assessment",
                &history,
                &ALL_EQUIPMENT,
            )
            .is_err()
        );

        // Remount/resume: recomputing with the same shared history is stable.
        let history = complete_ids(&["f01_singles_quarters"]);
        let remount = recommend_stage(&history, &ALL_EQUIPMENT);
        let resume = recommend_stage(&history, &ALL_EQUIPMENT);
        assert_eq!(remount, resume);
        assert_eq!(remount.earliest_incomplete_stage, Some(1));
        // Focused path and stage progress share the same record and never
        // double-count revisits.
        let stages = remount
            .stages
            .iter()
            .map(|stage| stage.stage)
            .collect::<Vec<_>>();
        assert_eq!(stages, vec![0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10]);
        assert!(
            remount
                .stages
                .iter()
                .all(|stage| stage.outcomes.iter().all(|outcome| {
                    let mut unique = BTreeSet::new();
                    outcome.eligible_ids.iter().all(|id| unique.insert(id))
                }))
        );
    }

    #[test]
    fn advice_and_reasons_do_not_infer_sight_reading_or_limb_identity() {
        let scenarios = [
            recommend_stage(&[], &ALL_EQUIPMENT),
            recommend_stage(&complete_ids(&["f01_singles_quarters"]), &ALL_EQUIPMENT),
            recommend_stage(&complete_ids(&["s01_on_beat_omission"]), &ALL_EQUIPMENT),
        ];
        for recommendation in scenarios {
            let text = format!(
                "{:?}",
                (
                    &recommendation.reasons,
                    &recommendation.next_steps,
                    &recommendation.equipment_advice,
                    &recommendation.tempo_advice,
                    &recommendation.context_advice,
                    &recommendation.placement
                )
            )
            .to_lowercase();
            for forbidden in [
                "sight-reading",
                "sight reading",
                "left hand",
                "right hand",
                "left foot",
                "right foot",
                "limb identity",
            ] {
                assert!(
                    !text.contains(forbidden),
                    "unexpected inference phrase {forbidden} in {text}"
                );
            }
        }
        // Intended skill comes only from authored skill weights.
        for occurrence in &stage_programme().occurrences {
            let entry = catalogue_entry(&occurrence.exercise_id).unwrap();
            assert_eq!(occurrence.intended_skill, intended_skill_for(entry));
        }
    }
    #[test]
    fn published_journey_has_golden_order_objectives_evidence_and_no_forced_pas_sweep() {
        use crate::learning_paths::STAGE_JOURNEY_ID;
        let journey = learning_paths::path(STAGE_JOURNEY_ID).expect("journey path handle");
        assert_eq!(journey.title, "Zero to Hero");
        assert_eq!(
            journey
                .stages
                .iter()
                .map(|stage| stage.id)
                .collect::<Vec<_>>(),
            vec![
                "pulse",
                "subdivisions",
                "rests-and-feet",
                "backbeat",
                "displacement-and-dynamics",
                "phrases-and-fills",
                "independent-systems",
                "contrasting-feels",
                "compound-time-and-swing",
                "comping-and-coordination",
                "integrated-performances"
            ]
        );
        let steps = path_steps(STAGE_JOURNEY_ID).expect("journey resolves");
        let expected_keys = [
            "stage-0-f01_singles_quarters",
            "stage-1-f02_singles_eighths",
            "stage-1-f03_singles_triplets",
            "stage-1-f04_singles_sixteenths",
            "stage-1-f05_doubles_eighths",
            "stage-1-f06_doubles_sixteenths",
            "stage-1-pas01_single_stroke_roll",
            "stage-1-pas04_multiple_bounce_roll",
            "stage-1-pas06_double_stroke_open_roll",
            "stage-1-w02_hand_count_pyramid",
            "stage-1-w03_beginner_subdivision_pyramid",
            "stage-1-w04_full_subdivision_pyramid",
            "stage-1-w05_advanced_subdivision_pyramid",
            "stage-1-w09_singles_to_doubles",
            "stage-2-s01_on_beat_omission",
            "stage-2-s01_on_beat_omission_placement",
            "stage-2-s03_isolated_offbeat",
            "stage-2-l01_two_limb_reading",
            "stage-2-f07_singles_kick_quarters",
            "stage-2-f08_singles_kick_eighths",
            "stage-2-f09_singles_kick_triplets",
            "stage-2-f10_singles_kick_sixteenths",
            "stage-2-s02_strong_beat_omission",
            "stage-2-s02_downbeat_omission",
            "stage-2-s03_isolated_offbeat_placement",
            "stage-2-l01_two_limb_reading_offbeat",
            "stage-2-l02_two_limb_foot_reading",
            "stage-2-l02_two_limb_foot_reading_offbeat",
            "stage-3-f14_basic_groove_quarters",
            "stage-3-f15_basic_groove_eighths",
            "stage-3-g03_ghost_groove_1and",
            "stage-3-g01_kick_variation_bridge",
            "stage-3-g01_kick_variation_bridge_displaced",
            "stage-3-g02_kick_phrase_alternating",
            "stage-3-g02_kick_phrase_pairing",
            "stage-3-f16_basic_groove_moving_kick",
            "stage-3-g03_ghost_groove_1and_3and",
            "stage-3-f07-foot-anchor-return",
            "stage-4-f11_accent_displacement_eighths",
            "stage-4-f12_accent_displacement_sixteenths",
            "stage-4-s05_isolated_ghost",
            "stage-4-f13_accent_ghost_control",
            "stage-4-s04_eighth_displacement",
            "stage-4-s05_ghost_pair",
            "stage-4-pas02_single_stroke_four",
            "stage-4-pas03_single_stroke_seven",
            "stage-4-pas05_triple_stroke_roll",
            "stage-4-pas07_five_stroke_roll",
            "stage-4-pas08_six_stroke_roll",
            "stage-4-pas09_seven_stroke_roll",
            "stage-4-pas10_nine_stroke_roll",
            "stage-4-pas11_ten_stroke_roll",
            "stage-4-pas12_eleven_stroke_roll",
            "stage-4-pas13_thirteen_stroke_roll",
            "stage-4-pas14_fifteen_stroke_roll",
            "stage-4-pas15_seventeen_stroke_roll",
            "stage-4-pas16_single_paradiddle",
            "stage-4-pas17_double_paradiddle",
            "stage-4-pas18_triple_paradiddle",
            "stage-4-pas19_single_paradiddle_diddle",
            "stage-4-pas20_flam",
            "stage-4-pas21_flam_accent",
            "stage-4-pas22_flam_tap",
            "stage-4-pas23_flamacue",
            "stage-4-pas24_flam_paradiddle",
            "stage-4-pas25_single_flammed_mill",
            "stage-4-pas26_flam_paradiddle_diddle",
            "stage-4-pas27_pataflafla",
            "stage-4-pas28_swiss_army_triplet",
            "stage-4-pas29_inverted_flam_tap",
            "stage-4-pas30_flam_drag",
            "stage-4-pas31_drag",
            "stage-4-pas32_single_drag_tap",
            "stage-4-pas33_double_drag_tap",
            "stage-4-pas34_lesson_25",
            "stage-4-pas35_single_dragadiddle",
            "stage-4-pas36_drag_paradiddle_1",
            "stage-4-pas37_drag_paradiddle_2",
            "stage-4-pas38_single_ratamacue",
            "stage-4-pas39_double_ratamacue",
            "stage-4-pas40_triple_ratamacue",
            "stage-4-single-paradiddle",
            "stage-4-s04_eighth_displacement_placement",
            "stage-4-s05_displacement_ghost_kit",
            "stage-5-f17_groove_and_fill",
            "stage-5-g06_short_snare_pickup",
            "stage-5-g06_tom_fill_transfer",
            "stage-5-g06_long_phrase_return",
            "stage-5-g06_pickup_entry_shift",
            "stage-5-g04_fill_transition_1bar",
            "stage-5-g04_transition_two_bar_phrase",
            "stage-5-g02-abab",
            "stage-5-g02-aabb",
            "stage-5-w09-hand-change-phrase",
            "stage-6-w06_beginner_coordination_pyramid",
            "stage-6-l03_three_limb_system",
            "stage-6-l04_reading_foot_transfer",
            "stage-6-l04_pedal_foot_independence",
            "stage-6-l04_changed_cycle_reading",
            "stage-6-l04_phrase_pedal_consolidation",
            "stage-6-w07_full_coordination_pyramid",
            "stage-6-w08_advanced_coordination_pyramid",
            "stage-6-l03_three_limb_system_offbeat",
            "stage-6-g04-groove-recovery",
            "stage-7-g05_sixteenth_funk_groove",
            "stage-7-g07_closed_to_open_hat",
            "stage-7-g07_ride_pulse_transfer",
            "stage-7-g07_displaced_hat_opening",
            "stage-7-g07_fill_crash_recovery",
            "stage-7-g05_shuffle_groove_jazz",
            "stage-7-l03-nested-cycles",
            "stage-8-c01_six_eight_pulse_grouping",
            "stage-8-s08_swing_ride_skip_notes",
            "stage-8-c02_six_eight_rest_reading",
            "stage-8-c03_six_eight_kit_backing",
            "stage-8-s08_swing_changed_phrase",
            "stage-8-s08_swing_pedal_backbeat",
            "stage-8-s08_swing_sparse_snare_transfer",
            "stage-8-g05-swing-transfer",
            "stage-9-s09_snare_displaced_responses",
            "stage-9-s09_snare_long_silence_consolidation",
            "stage-9-s09_kick_response_transfer",
            "stage-9-s09_complementary_snare_kick_comping",
            "stage-9-l04-reading-foot-return",
            "stage-9-l04-pedal-control-return",
            "stage-10-p10_straight_dynamic_fill_landing",
            "stage-10-p10_compound_phrase_reading",
            "stage-10-p10_swing_comping_recovery",
        ];
        assert_eq!(
            steps
                .iter()
                .map(|step| step.occurrence_key.as_deref().unwrap())
                .collect::<Vec<_>>(),
            expected_keys.to_vec()
        );
        assert_eq!(steps.len(), 128);
        assert!(steps.iter().all(|step| step.stage_index <= 10));
        assert!(steps.iter().all(|step| {
            step.stage_key.is_some()
                && step.occurrence_key.is_some()
                && step.role.is_some()
                && step.intended_skill.is_some()
        }));
        // Every form is canonical and comes from the Z01 mapping; no unseen
        // form, held-out probe or optional warm-up enters the route.
        let manifest = manifest();
        let manifest_ids: BTreeSet<&str> = manifest["exercises"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|entry| entry["id"].as_str())
            .collect();
        for step in &steps {
            assert!(manifest_ids.contains(step.exercise_id));
            assert_ne!(step.exercise_id, "s04_eighth_displacement_assessment");
            assert!(!step.exercise_id.starts_with("w10_"));
            assert!(!step.exercise_id.starts_with("w11_"));
            assert!(!step.exercise_id.starts_with("w12_"));
        }
        let definition = stage_programme();
        let published_primary: Vec<&OccurrenceDefinition> = definition
            .occurrences
            .iter()
            .filter(|occurrence| {
                occurrence.stage <= definition.published_prefix
                    && occurrence.role != StageOccurrenceRole::Revisit
            })
            .collect();
        let published_primary_ids: BTreeSet<&str> = published_primary
            .iter()
            .map(|occurrence| occurrence.exercise_id.as_str())
            .collect();
        // Objectives and evidence are committed for every published stage and
        // every primary occurrence names an outcome with a statement.
        for number in 0..=10 {
            let stage = stage_by_number(definition, number).unwrap();
            assert!(!stage.evidence.is_empty());
            assert!(!stage.observable_outcomes.is_empty());
            assert!(
                stage
                    .observable_outcomes
                    .iter()
                    .all(|outcome| !outcome.statement.trim().is_empty())
            );
            let primary = stage_primary_occurrences(definition, stage);
            assert!(!primary.is_empty());
            for outcome in &stage.observable_outcomes {
                assert!(primary.iter().any(|occurrence| {
                    occurrence.outcome_key.as_deref() == Some(outcome.key.as_str())
                }));
            }
        }
        let by_id = |id: &str| {
            published_primary
                .iter()
                .find(|o| o.exercise_id == id)
                .unwrap()
        };
        assert_eq!(
            by_id("f01_singles_quarters").outcome_key.as_deref(),
            Some("pulse-even-quarters")
        );
        assert_eq!(
            by_id("f02_singles_eighths").outcome_key.as_deref(),
            Some("subdivision-straight-eighths")
        );
        assert_eq!(
            by_id("s01_on_beat_omission").outcome_key.as_deref(),
            Some("rest-omission-reading")
        );
        assert_eq!(
            by_id("f07_singles_kick_quarters").outcome_key.as_deref(),
            Some("feet-kick-quarter")
        );
        assert_eq!(
            by_id("f14_basic_groove_quarters").outcome_key.as_deref(),
            Some("backbeat-quarter")
        );
        assert_eq!(
            by_id("g03_ghost_groove_1and").outcome_key.as_deref(),
            Some("backbeat-ghost-dynamics")
        );
        assert!(
            stage_by_number(definition, 3)
                .unwrap()
                .observable_outcomes
                .iter()
                .any(|outcome| outcome.key == "backbeat-quarter"
                    && outcome.statement.contains("kick on 1 and 3"))
        );
        let revisit = definition
            .occurrences
            .iter()
            .find(|occurrence| occurrence.key == "stage-3-f07-foot-anchor-return")
            .unwrap();
        assert!(
            revisit.revisit_objective.as_deref().is_some_and(
                |objective| objective.contains("Return to the quarter-kick foot anchor")
            )
        );
        assert!(
            revisit
                .changed_demand
                .as_deref()
                .is_some_and(|demand| demand.contains("Spaced return"))
        );

        // Golden equipment cases for the route.
        let equipment = |id: &str| {
            let profile = &catalogue_entry(id).unwrap().metadata.equipment;
            (profile.required.clone(), profile.fallback.clone())
        };
        let (required, fallback) = equipment("f01_singles_quarters");
        assert_eq!(required, vec![Equipment::SnareDrum]);
        assert_eq!(
            fallback.as_ref().unwrap().equipment,
            vec![Equipment::PracticePad]
        );
        let (required, fallback) = equipment("s01_on_beat_omission");
        assert_eq!(required, vec![Equipment::SnareDrum]);
        assert_eq!(
            fallback.as_ref().unwrap().equipment,
            vec![Equipment::PracticePad]
        );
        let (required, fallback) = equipment("f07_singles_kick_quarters");
        assert_eq!(
            required,
            vec![
                Equipment::BassDrum,
                Equipment::BassDrumPedal,
                Equipment::SnareDrum
            ]
        );
        assert_eq!(
            fallback.as_ref().unwrap().equipment,
            vec![Equipment::PracticePad]
        );
        for id in [
            "f14_basic_groove_quarters",
            "f15_basic_groove_eighths",
            "g03_ghost_groove_1and",
        ] {
            let (required, fallback) = equipment(id);
            assert_eq!(
                required,
                vec![
                    Equipment::BassDrum,
                    Equipment::BassDrumPedal,
                    Equipment::HiHat,
                    Equipment::SnareDrum
                ]
            );
            assert_eq!(
                fallback.as_ref().unwrap().equipment,
                vec![Equipment::PracticePad]
            );
        }

        // No orphan prerequisites: every prerequisite of a published
        // occurrence is itself an earlier published primary ID.
        let primary_position: BTreeMap<&str, usize> = published_primary
            .iter()
            .enumerate()
            .map(|(index, occurrence)| (occurrence.exercise_id.as_str(), index))
            .collect();
        for occurrence in &published_primary {
            for prerequisite in &occurrence.prerequisites {
                assert!(
                    published_primary_ids.contains(prerequisite.as_str()),
                    "orphan prerequisite {prerequisite} for {}",
                    occurrence.exercise_id
                );
                assert!(
                    primary_position[prerequisite.as_str()]
                        < primary_position[occurrence.exercise_id.as_str()],
                    "forward prerequisite {prerequisite} for {}",
                    occurrence.exercise_id
                );
            }
        }

        // No skipped gaps in the published prefix and no duplicate mastery:
        // primary IDs are unique and revisits never add new eligible IDs.
        let primary_set: BTreeSet<&str> = published_primary
            .iter()
            .map(|occurrence| occurrence.exercise_id.as_str())
            .collect();
        assert_eq!(primary_set.len(), published_primary.len());
        let recommendation = recommend_stage(&[], &ALL_EQUIPMENT);
        assert_eq!(recommendation.stages.len(), 11);
        for stage in &recommendation.stages {
            assert!(!stage.outcomes.is_empty());
            assert!(
                stage
                    .outcomes
                    .iter()
                    .all(|outcome| !outcome.eligible_ids.is_empty())
            );
            for outcome in &stage.outcomes {
                let unique: BTreeSet<&str> =
                    outcome.eligible_ids.iter().map(String::as_str).collect();
                assert_eq!(unique.len(), outcome.eligible_ids.len());
                assert!(
                    outcome
                        .eligible_ids
                        .iter()
                        .all(|id| published_primary_ids.contains(id.as_str()))
                );
            }
        }
        // Revisits are explicit and objective-bearing; they do not add primary
        // coverage or double-count mastery.
        let published_revisits: Vec<&OccurrenceDefinition> = definition
            .occurrences
            .iter()
            .filter(|occurrence| {
                occurrence.stage <= definition.published_prefix
                    && occurrence.role == StageOccurrenceRole::Revisit
            })
            .collect();
        assert_eq!(published_revisits.len(), 9);
        for revisit in &published_revisits {
            assert!(revisit.outcome_key.is_none());
            assert!(
                revisit
                    .revisit_objective
                    .as_deref()
                    .is_some_and(|s| !s.is_empty())
            );
            assert!(published_primary_ids.contains(revisit.exercise_id.as_str()));
            assert!(
                revisit
                    .primary_stage
                    .is_some_and(|primary_stage| primary_stage < revisit.stage)
            );
        }

        // Stages 0-3 contain only the three prepared stage-1 rolls; the
        // published stage 4 carries the mapped thorough rudiment consolidation
        // (the remaining 37 PAS entries plus single-paradiddle).
        let early_pas: Vec<&str> = steps
            .iter()
            .filter(|step| step.pas_number.is_some() && step.stage_index <= 3)
            .map(|step| step.exercise_id)
            .collect();
        assert_eq!(
            early_pas,
            vec![
                "pas01_single_stroke_roll",
                "pas04_multiple_bounce_roll",
                "pas06_double_stroke_open_roll"
            ]
        );
        let pas_ids: Vec<&str> = steps
            .iter()
            .filter(|step| step.pas_number.is_some())
            .map(|step| step.exercise_id)
            .collect();
        assert_eq!(pas_ids.len(), 40);
        assert!(
            steps
                .iter()
                .filter(|step| step.pas_number.is_some() && step.stage_index == 4)
                .count()
                == 37
        );
        // Stages 0-10 are published with no future stage in navigation.
        assert!(steps.iter().any(|step| step.stage_index == 9));
        assert!(steps.iter().any(|step| step.stage_index == 10));
        assert!(!steps.iter().any(|step| step.stage_index > 10));
        for stage in 0..=10 {
            assert!(steps.iter().any(|step| step.stage_index == stage));
        }
    }

    #[test]
    fn journey_flow_covers_fresh_foundations_shared_skip_pad_full_kit_reload_and_end_prefix() {
        use crate::learning_paths::{
            STAGE_JOURNEY_ID, next_recommended_step, next_recommended_step_with_equipment,
            path_complete, path_steps_with_equipment,
        };
        // Fresh: one clearly suggested start is F01 in stage 0.
        let fresh_steps = path_steps(STAGE_JOURNEY_ID).expect("journey resolves");
        assert_eq!(fresh_steps[0].exercise_id, "f01_singles_quarters");
        assert_eq!(
            path_steps_with_equipment(STAGE_JOURNEY_ID, &[Equipment::PracticePad])
                .unwrap()
                .first()
                .unwrap()
                .exercise_id,
            "f01_singles_quarters"
        );
        let fresh = recommend_stage(&[], &ALL_EQUIPMENT);
        assert_eq!(fresh.status, RecommendationStatus::NoHistory);
        assert_eq!(
            fresh.recommendation.as_ref().unwrap().step.exercise_id,
            "f01_singles_quarters"
        );
        assert_eq!(
            next_recommended_step(STAGE_JOURNEY_ID, &[])
                .unwrap()
                .exercise_id,
            "f01_singles_quarters"
        );
        assert_eq!(
            path_progress(STAGE_JOURNEY_ID, &[])
                .unwrap()
                .completed_steps,
            0
        );

        // Partly mastered from Foundations: the first four curated Foundations
        // steps complete; journey and focused path share the same completion
        // and the journey suggests the next incomplete stage-1 step F03.
        let foundations_prefix = complete_ids(&[
            "f01_singles_quarters",
            "f02_singles_eighths",
            "f04_singles_sixteenths",
            "f05_doubles_eighths",
        ]);
        let foundation_progress = path_progress("foundations", &foundations_prefix).unwrap();
        let journey_progress = path_progress(STAGE_JOURNEY_ID, &foundations_prefix).unwrap();
        assert_eq!(foundation_progress.completed_steps, 4);
        assert_eq!(journey_progress.completed_steps, 4);
        assert_eq!(
            next_recommended_step(STAGE_JOURNEY_ID, &foundations_prefix)
                .unwrap()
                .exercise_id,
            "f03_singles_triplets"
        );
        let partial = recommend_stage(&foundations_prefix, &ALL_EQUIPMENT);
        assert_eq!(partial.status, RecommendationStatus::PartialEvidence);
        assert_eq!(partial.earliest_incomplete_stage, Some(1));
        assert_eq!(
            partial.recommendation.as_ref().unwrap().step.exercise_id,
            "f03_singles_triplets"
        );
        assert!(partial.stages[0].complete);
        assert_eq!(partial.stages[1].completed_primary_ids, 3);

        // First launch plus a skip via direct launch: launching stage-3 F14 early
        // is an advisory override; it records no attempt and does not advance
        // the recommendation away from F02.
        let first_only = complete_ids(&["f01_singles_quarters"]);
        let before_skip = recommend_stage(&first_only, &ALL_EQUIPMENT);
        let skip = direct_launch_stage_occurrence(
            stage_programme(),
            "stage-3-f14_basic_groove_quarters",
            &first_only,
            &ALL_EQUIPMENT,
        )
        .expect("published stage 3 occurrence launches with override");
        assert!(skip.override_required);
        assert!(!skip.records_attempt);
        assert!(
            skip.advisory_reasons
                .iter()
                .any(|reason| reason.contains("prerequisite") || reason.contains("Advisory"))
        );
        assert_eq!(
            next_recommended_step(STAGE_JOURNEY_ID, &first_only)
                .unwrap()
                .exercise_id,
            "f02_singles_eighths"
        );
        let after_skip = recommend_stage(&first_only, &ALL_EQUIPMENT);
        assert_eq!(before_skip, after_skip);
        assert_eq!(
            path_progress(STAGE_JOURNEY_ID, &first_only)
                .unwrap()
                .completed_steps,
            1
        );

        // Pad-only and full-kit histories share stages 0-2 completion. Pad-only
        // uses the documented kit fallback and full-kit needs no fallback; both
        // suggest F14 as the first stage-3 occurrence.
        let stages_zero_to_two: Vec<String> = (0..=2).flat_map(all_primary_ids_for_stage).collect();
        let pre_kit = complete_ids(
            &stages_zero_to_two
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>(),
        );
        let pad_only = [Equipment::PracticePad];
        let pad_recommendation = recommend_stage(&pre_kit, &pad_only);
        assert_eq!(
            pad_recommendation.status,
            RecommendationStatus::PartialEvidence
        );
        assert_eq!(
            pad_recommendation
                .recommendation
                .as_ref()
                .unwrap()
                .step
                .exercise_id,
            "f14_basic_groove_quarters"
        );
        assert!(
            pad_recommendation
                .equipment_advice
                .iter()
                .any(|advice| advice.contains("fallback"))
        );
        assert_eq!(
            next_recommended_step_with_equipment(STAGE_JOURNEY_ID, &pre_kit, &pad_only)
                .unwrap()
                .exercise_id,
            "f14_basic_groove_quarters"
        );
        let full_kit_recommendation = recommend_stage(&pre_kit, &ALL_EQUIPMENT);
        assert_eq!(
            full_kit_recommendation.status,
            RecommendationStatus::PartialEvidence
        );
        assert_eq!(
            full_kit_recommendation
                .recommendation
                .as_ref()
                .unwrap()
                .step
                .exercise_id,
            "f14_basic_groove_quarters"
        );
        assert!(full_kit_recommendation.equipment_advice.is_empty());
        assert_eq!(
            next_recommended_step_with_equipment(STAGE_JOURNEY_ID, &pre_kit, &ALL_EQUIPMENT)
                .unwrap()
                .exercise_id,
            "f14_basic_groove_quarters"
        );
        // Pad-only completion of the whole published prefix also reaches the
        // end, because kit material is playable through the documented pad
        // fallback.
        let all_published = published_primary_ids();
        let all_history =
            complete_ids(&all_published.iter().map(String::as_str).collect::<Vec<_>>());
        let pad_end = recommend_stage(&all_history, &pad_only);
        assert_eq!(pad_end.status, RecommendationStatus::Complete);

        // Reload: the active journey context round-trips through the existing
        // settings store and the path handle resolves after restore.
        let saved = crate::settings::Settings {
            active_pathway: Some(crate::learning_paths::STAGE_JOURNEY_ID.into()),
            learning_path: Some(crate::learning_paths::STAGE_JOURNEY_ID.into()),
            ..crate::settings::Settings::default()
        };
        let stored = serde_json::to_value(&saved).unwrap();
        assert_eq!(stored["activePathway"], STAGE_JOURNEY_ID);
        let restored: crate::settings::Settings = serde_json::from_value(stored).unwrap();
        let restored_id = restored.active_pathway.unwrap();
        assert!(learning_paths::path(&restored_id).is_some());
        assert_eq!(
            learning_paths::path(&restored_id).unwrap().title,
            "Zero to Hero"
        );
        assert_eq!(
            path_progress(&restored_id, &foundations_prefix)
                .unwrap()
                .completed_steps,
            journey_progress.completed_steps
        );
        assert_eq!(
            next_recommended_step(&restored_id, &foundations_prefix)
                .unwrap()
                .exercise_id,
            "f03_singles_triplets"
        );

        // End of the available prefix: all stages 0-10 complete, no next step.
        let end = recommend_stage(&all_history, &ALL_EQUIPMENT);
        assert_eq!(end.status, RecommendationStatus::Complete);
        assert!(end.recommendation.is_none());
        assert!(end.stages.iter().all(|stage| stage.complete));
        let end_progress = path_progress(STAGE_JOURNEY_ID, &all_history).unwrap();
        assert_eq!(end_progress.completed_steps, end_progress.total_steps);
        assert_eq!(end_progress.total_steps, 119);
        assert!(path_complete(STAGE_JOURNEY_ID, &all_history));
        assert!(next_recommended_step(STAGE_JOURNEY_ID, &all_history).is_none());
        assert_eq!(
            path_steps(STAGE_JOURNEY_ID)
                .unwrap()
                .iter()
                .filter(|step| step.stage_index > 10)
                .count(),
            0
        );
    }

    #[test]
    fn one_primary_performance_does_not_complete_its_revisit() {
        // Issue 779: one three-star F07 kick performance is one countable
        // journey completion. The stage-3 revisit asks for the same notes under
        // a changed demand, so prior mastery must not mark it complete.
        let history = complete_ids(&["f07_singles_kick_quarters"]);
        let progress = path_progress(STAGE_JOURNEY_ID, &history).unwrap();
        assert_eq!(progress.completed_steps, 1);
        assert_eq!(progress.total_steps, 119);

        let view = stage_map_view(stage_programme(), &history, &ALL_EQUIPMENT);
        let rows: Vec<&StageMapStep> = view
            .stages
            .iter()
            .flat_map(|stage| stage.steps.iter())
            .collect();
        let primary = rows
            .iter()
            .find(|row| {
                row.step.occurrence_key.as_deref() == Some("stage-2-f07_singles_kick_quarters")
            })
            .expect("primary F07 row");
        assert!(primary.completed);
        let revisit = rows
            .iter()
            .find(|row| {
                row.step.occurrence_key.as_deref() == Some("stage-3-f07-foot-anchor-return")
            })
            .expect("revisit F07 row");
        assert!(
            !revisit.completed,
            "prior mastery does not complete the changed demand"
        );
        assert!(revisit.attempted, "the revisit references prior mastery");
        assert_eq!(revisit.stars, 3);
        // Completion counts distinct primary evidence only.
        assert_eq!(
            view.stages
                .iter()
                .map(|stage| stage.completed_primary_ids)
                .sum::<usize>(),
            1
        );
    }

    #[test]
    fn stage_map_separates_outcomes_from_pool_skills_and_counts_shared_revisits_once() {
        let definition = stage_programme();
        let fresh = stage_map_view(definition, &[], &ALL_EQUIPMENT);
        assert_eq!(fresh.published_prefix, 10);
        assert_eq!(
            fresh
                .stages
                .iter()
                .map(|stage| stage.stage)
                .collect::<Vec<_>>(),
            vec![0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10]
        );
        assert_eq!(fresh.stages[0].total_primary_ids, 1);
        assert_eq!(fresh.stages[0].completed_primary_ids, 0);
        // Named stage outcomes stay separate from the pool-wide weighted
        // skill percentages.
        let pulse = fresh.stages[0]
            .outcomes
            .iter()
            .find(|outcome| outcome.outcome_key == "pulse-even-quarters")
            .unwrap();
        assert_eq!(pulse.eligible_ids, vec!["f01_singles_quarters"]);
        assert_eq!(pulse.status, OutcomeEvidenceStatus::NotStarted);
        assert_eq!(fresh.pool_skill_mastery.len(), SkillTag::ALL.len());
        assert!(
            fresh
                .pool_skill_mastery
                .iter()
                .all(|mastery| mastery.percent == 0.0)
        );
        // Only published stages/occurrences are exposed; no held-out title or
        // future stage launch leaks into the view.
        for stage in &fresh.stages {
            for step in &stage.steps {
                assert!(step.step.stage_index <= 10);
                assert!(!step.title.contains("Displacement assessment"));
                assert_ne!(step.step.exercise_id, "w10_beginner_warmup");
            }
        }
        // Optional alternatives are shown explicitly without awarding kit
        // evidence.
        let f14 = fresh.stages[3]
            .steps
            .iter()
            .find(|step| step.step.exercise_id == "f14_basic_groove_quarters")
            .unwrap();
        assert!(f14.optional_alternative.is_some());
        assert!(
            f14.alternative_note
                .as_deref()
                .unwrap()
                .contains("do not award kit evidence")
        );

        // A shared exercise completes its primary exactly once; the reasoned
        // revisit in stage 3 shows completed but adds no duplicate credit.
        let shared = complete_ids(&["f01_singles_quarters", "f07_singles_kick_quarters"]);
        let view = stage_map_view(definition, &shared, &ALL_EQUIPMENT);
        assert_eq!(view.stages[0].completed_primary_ids, 1);
        assert!(view.stages[0].complete);
        assert_eq!(view.stages[2].completed_primary_ids, 1);
        assert!(!view.stages[2].complete);
        let feet = view.stages[2]
            .outcomes
            .iter()
            .find(|outcome| outcome.outcome_key == "feet-kick-quarter")
            .unwrap();
        assert_eq!(feet.completed_ids, vec!["f07_singles_kick_quarters"]);
        assert_eq!(feet.status, OutcomeEvidenceStatus::Met);
        let backbeat = &view.stages[3];
        assert_eq!(backbeat.completed_primary_ids, 0);
        assert_eq!(backbeat.total_primary_ids, 9);
        assert_eq!(backbeat.steps.len(), 10);
        let revisit = backbeat
            .steps
            .iter()
            .find(|step| {
                step.step.occurrence_key.as_deref() == Some("stage-3-f07-foot-anchor-return")
            })
            .unwrap();
        // Prior mastery of the primary occurrence does not complete the
        // revisit's changed demand (issue 779); it stays optional.
        assert!(!revisit.completed);
        assert!(revisit.attempted);
        assert_eq!(revisit.stars, 3);
        assert_eq!(revisit.role_label, "Revisit");
        assert!(revisit.revisit_objective.is_some());
        assert!(revisit.changed_demand.is_some());
        let total_primary: usize = view
            .stages
            .iter()
            .map(|stage| stage.total_primary_ids)
            .sum();
        let total_steps: usize = view.stages.iter().map(|stage| stage.steps.len()).sum();
        assert_eq!(total_primary, 119);
        assert_eq!(total_steps, 128);

        // A weaker later score cannot erase an earlier three-gold completion.
        let mut weaker = complete_ids(&["f01_singles_quarters"]);
        weaker.push(record("weaker-later", "f01_singles_quarters", 70.0, 60.0));
        let weaker_view = stage_map_view(definition, &weaker, &ALL_EQUIPMENT);
        assert!(weaker_view.stages[0].complete);
        let f01 = weaker_view.stages[0]
            .steps
            .iter()
            .find(|step| step.step.exercise_id == "f01_singles_quarters")
            .unwrap();
        assert_eq!(f01.stars, 3);
        assert!(f01.completed);
    }

    #[test]
    fn stage_map_shows_unavailable_equipment_alternatives_and_override_without_completion() {
        let definition = stage_programme();
        let no_gear = [Equipment::Metronome];
        let fresh = stage_map_view(definition, &[], &no_gear);
        let f14 = fresh.stages[3]
            .steps
            .iter()
            .find(|step| step.step.exercise_id == "f14_basic_groove_quarters")
            .unwrap();
        assert!(!f14.equipment_available);
        assert!(f14.equipment_missing.contains(&Equipment::BassDrum));
        assert!(f14.override_required);
        assert!(
            f14.alternative_note
                .as_deref()
                .unwrap()
                .contains("Optional alternative needs practice pad")
        );
        assert!(
            f14.advisory_reasons
                .iter()
                .any(|reason| reason.contains("Required equipment"))
        );

        let pad_only = [Equipment::PracticePad];
        let pad_view = stage_map_view(definition, &[], &pad_only);
        let pad_f14 = pad_view.stages[3]
            .steps
            .iter()
            .find(|step| step.step.exercise_id == "f14_basic_groove_quarters")
            .unwrap();
        assert!(pad_f14.equipment_available);
        assert!(pad_f14.fallback_in_use);
        assert!(pad_f14.equipment_missing.contains(&Equipment::BassDrum));
        assert!(pad_f14.optional_alternative.as_ref().unwrap().available);
        assert!(
            pad_f14
                .alternative_note
                .as_deref()
                .unwrap()
                .contains("do not award kit evidence")
        );

        // Direct launch/override never fabricates an attempt or completion.
        let history: Vec<SessionRecord> = vec![];
        let launch = direct_launch_stage_occurrence(
            definition,
            "stage-3-f14_basic_groove_quarters",
            &history,
            &pad_only,
        )
        .unwrap();
        assert!(!launch.records_attempt);
        assert!(launch.override_required);
        let after = stage_map_view(definition, &history, &pad_only);
        assert_eq!(after.stages[3].completed_primary_ids, 0);
        assert!(history.is_empty());

        // Unpublished and held-out launches are rejected.
        let future_key = "stage-11-future".to_string();
        assert!(matches!(
            direct_launch_stage_occurrence(definition, &future_key, &history, &ALL_EQUIPMENT),
            Err(errors) if errors.contains(&StageProgrammeError::UnknownPublishedOccurrence(future_key))
        ));
        assert!(
            direct_launch_stage_occurrence(
                definition,
                "stage-0-s04_eighth_displacement_assessment",
                &history,
                &ALL_EQUIPMENT
            )
            .is_err()
        );

        // Resume keeps the journey; stale/retired saved positions recover safely.
        assert_eq!(
            learning_paths::restore_active_pathway(Some("retired-stage-path".into())),
            None
        );
        assert_eq!(learning_paths::restore_active_pathway(None), None);
        assert_eq!(
            learning_paths::restore_active_pathway(Some(
                crate::learning_paths::STAGE_JOURNEY_ID.into()
            )),
            Some(crate::learning_paths::STAGE_JOURNEY_ID.into())
        );
        let resumed = learning_paths::restore_active_pathway(Some(
            crate::learning_paths::STAGE_JOURNEY_ID.into(),
        ))
        .unwrap();
        assert_eq!(path_steps(&resumed).unwrap().len(), 128);
    }

    fn growing_stage_fixture(stage_count: u8, published_prefix: u8) -> StageProgrammeDefinition {
        let base = stage_programme();
        let primaries: Vec<&OccurrenceDefinition> =
            preferred_occurrences(base, base.published_prefix)
                .into_iter()
                .filter(|occurrence| {
                    occurrence.role != StageOccurrenceRole::Revisit
                        && occurrence.primary_stage == Some(occurrence.stage)
                })
                .collect();
        let mut stages = Vec::new();
        let mut occurrences = Vec::new();
        for stage_number in 0..stage_count {
            let stage = base
                .stages
                .iter()
                .find(|stage| stage.stage == stage_number % 4)
                .cloned()
                .unwrap();
            let ids: Vec<&OccurrenceDefinition> = primaries
                .iter()
                .enumerate()
                .filter(|(index, _)| {
                    ((index * usize::from(stage_count)) / primaries.len()) as u8 == stage_number
                })
                .map(|(_, occurrence)| *occurrence)
                .collect();
            assert!(
                !ids.is_empty(),
                "fixture stage {stage_number} needs a primary"
            );
            let outcome_key = format!("fixture-outcome-{stage_number}");
            let first_teaching_ids: Vec<String> = ids
                .iter()
                .map(|occurrence| occurrence.exercise_id.clone())
                .collect();
            stages.push(StageDefinition {
                stage: stage_number,
                key: format!("fixture-stage-{stage_number}"),
                title: format!("Fixture stage {stage_number}"),
                observable_outcomes: vec![StageOutcomeDefinition {
                    key: outcome_key.clone(),
                    statement: format!("Demonstrate fixture stage {stage_number} outcomes."),
                }],
                focus_skill_tags: stage.focus_skill_tags.clone(),
                first_teaching_ids,
                consolidation_application_ids: Vec::new(),
                evidence: vec![format!("Fixture evidence for stage {stage_number}.")],
                unseen_evidence: false,
                missing_outcomes: Vec::new(),
            });
            for occurrence in ids {
                occurrences.push(OccurrenceDefinition {
                    key: format!("fixture-stage-{stage_number}-{}", occurrence.exercise_id),
                    stage: stage_number,
                    exercise_id: occurrence.exercise_id.clone(),
                    role: StageOccurrenceRole::FirstTeaching,
                    outcome_key: Some(outcome_key.clone()),
                    intended_skill: occurrence.intended_skill,
                    prerequisites: occurrence.prerequisites.clone(),
                    revisit_objective: None,
                    changed_demand: None,
                    primary_stage: Some(stage_number),
                });
            }
        }
        StageProgrammeDefinition {
            version: base.version,
            mapping_schema_version: base.mapping_schema_version,
            stages,
            occurrences,
            held_out_ids: base.held_out_ids.clone(),
            published_prefix,
        }
    }

    #[test]
    fn stage_map_grows_from_four_to_eleven_stage_fixture_without_ui_changes() {
        let four = growing_stage_fixture(11, 3);
        let four_errors = validate_stage_programme(&four, builtin_catalogue());
        assert!(
            four_errors.is_empty(),
            "four-stage fixture invalid: {four_errors:?}"
        );
        let four_steps = resolve_stage_programme(&four, builtin_catalogue()).unwrap();
        let four_view = stage_map_view(&four, &[], &ALL_EQUIPMENT);
        assert_eq!(four_view.stages.len(), 4);
        assert_eq!(
            four_view
                .stages
                .iter()
                .map(|stage| stage.stage)
                .collect::<Vec<_>>(),
            vec![0, 1, 2, 3]
        );

        let full = growing_stage_fixture(11, 10);
        let errors = validate_stage_programme(&full, builtin_catalogue());
        assert!(
            errors.is_empty(),
            "eleven-stage fixture invalid: {errors:?}"
        );
        let steps = resolve_stage_programme(&full, builtin_catalogue()).unwrap();
        let view = stage_map_view(&full, &[], &ALL_EQUIPMENT);
        assert_eq!(view.published_prefix, 10);
        assert_eq!(view.stages.len(), 11);
        assert_eq!(
            view.stages
                .iter()
                .map(|stage| stage.stage)
                .collect::<Vec<_>>(),
            (0..=10).collect::<Vec<_>>()
        );
        assert!(steps.len() > four_steps.len());
        assert_eq!(
            steps.len(),
            view.stages
                .iter()
                .map(|stage| stage.steps.len())
                .sum::<usize>()
        );
        assert!(view.stages.iter().any(|stage| stage.stage > 3));
        assert_eq!(view.recommendation.stages.len(), 11);
        for stage in &view.stages {
            for step in &stage.steps {
                assert!(!full.held_out_ids.contains(step.step.exercise_id));
            }
        }
    }

    #[test]
    fn build_definition_keeps_malformed_primary_rows_for_validation() {
        let mut raw: serde_json::Value =
            serde_json::from_str(include_str!("../public/exercises/rudiments/stage-map.json"))
                .unwrap();
        let assignments = raw["assignments"].as_array_mut().unwrap();
        let template = assignments
            .iter()
            .find(|assignment| assignment["disposition"] == "primary")
            .unwrap()
            .clone();
        let mut unknown = template.clone();
        unknown["id"] = serde_json::json!("not_a_canonical_id");
        assignments.push(unknown);
        let mut missing_stage = template;
        missing_stage["id"] = serde_json::json!("f02_singles_eighths");
        missing_stage.as_object_mut().unwrap().remove("stage");
        assignments.push(missing_stage);

        let definition = build_definition(serde_json::from_value(raw).unwrap());
        let errors = validate_stage_programme(&definition, builtin_catalogue());
        assert!(errors.iter().any(|error| matches!(
            error,
            StageProgrammeError::UnknownExerciseId { exercise_id, .. }
                if exercise_id == "not_a_canonical_id"
        )));
        assert!(
            errors
                .iter()
                .any(|error| matches!(error, StageProgrammeError::UnknownStage { .. }))
        );
    }

    #[test]
    fn stage8_requires_both_metre_and_swing_outcomes_before_routine_advance_with_override() {
        let definition = stage_programme();
        let before_stage8: Vec<String> = (0..=7).flat_map(all_primary_ids_for_stage).collect();
        let stage8 = all_primary_ids_for_stage(8);
        let compound: Vec<&str> = stage8
            .iter()
            .filter(|id| id.starts_with("c0"))
            .map(String::as_str)
            .collect();
        let swing: Vec<&str> = stage8
            .iter()
            .filter(|id| id.starts_with("s08_"))
            .map(String::as_str)
            .collect();
        assert_eq!(
            compound,
            vec![
                "c01_six_eight_pulse_grouping",
                "c02_six_eight_rest_reading",
                "c03_six_eight_kit_backing"
            ]
        );
        assert_eq!(
            swing,
            vec![
                "s08_swing_ride_skip_notes",
                "s08_swing_changed_phrase",
                "s08_swing_pedal_backbeat",
                "s08_swing_sparse_snare_transfer"
            ]
        );

        let stage8_view = |extra: &[&str]| {
            let mut ids: Vec<&str> = before_stage8.iter().map(String::as_str).collect();
            ids.extend_from_slice(extra);
            let view = stage_map_view(definition, &complete_ids(&ids), &ALL_EQUIPMENT);
            view.stages[8].clone()
        };
        let compound_only = stage8_view(&compound);
        assert!(!compound_only.complete);
        let compound_outcome = compound_only
            .outcomes
            .iter()
            .find(|outcome| outcome.outcome_key == "compound-meter")
            .unwrap();
        let swing_outcome = compound_only
            .outcomes
            .iter()
            .find(|outcome| outcome.outcome_key == "swing-repertoire")
            .unwrap();
        assert_eq!(compound_outcome.status, OutcomeEvidenceStatus::Met);
        assert_eq!(swing_outcome.status, OutcomeEvidenceStatus::NotStarted);
        // Routine navigation does not advance on one outcome alone.
        let compound_history = {
            let mut ids: Vec<&str> = before_stage8.iter().map(String::as_str).collect();
            ids.extend_from_slice(&compound);
            complete_ids(&ids)
        };
        let compound_rec = recommend_stage(&compound_history, &ALL_EQUIPMENT);
        assert_ne!(compound_rec.status, RecommendationStatus::Complete);
        let compound_next = compound_rec.recommendation.as_ref().unwrap();
        assert_eq!(compound_next.step.stage_index, 8);
        assert_eq!(compound_next.step.exercise_id, "s08_swing_ride_skip_notes");

        let swing_only = stage8_view(&swing);
        assert!(!swing_only.complete);
        assert_eq!(
            swing_only
                .outcomes
                .iter()
                .find(|outcome| outcome.outcome_key == "compound-meter")
                .unwrap()
                .status,
            OutcomeEvidenceStatus::NotStarted
        );
        assert_eq!(
            swing_only
                .outcomes
                .iter()
                .find(|outcome| outcome.outcome_key == "swing-repertoire")
                .unwrap()
                .status,
            OutcomeEvidenceStatus::Met
        );
        let swing_history = {
            let mut ids: Vec<&str> = before_stage8.iter().map(String::as_str).collect();
            ids.extend_from_slice(&swing);
            complete_ids(&ids)
        };
        let swing_rec = recommend_stage(&swing_history, &ALL_EQUIPMENT);
        assert_ne!(swing_rec.status, RecommendationStatus::Complete);
        assert_eq!(
            swing_rec.recommendation.as_ref().unwrap().step.exercise_id,
            "c01_six_eight_pulse_grouping"
        );

        // Both named outcomes met: stage 8 and the published prefix complete.
        let all_stage8 = stage8_view(&stage8.iter().map(String::as_str).collect::<Vec<_>>());
        assert!(all_stage8.complete);
        assert!(
            all_stage8
                .outcomes
                .iter()
                .all(|outcome| outcome.status == OutcomeEvidenceStatus::Met)
        );
        let mut all_ids: Vec<&str> = before_stage8.iter().map(String::as_str).collect();
        all_ids.extend(stage8.iter().map(String::as_str));
        let both_history = complete_ids(&all_ids);
        let both_rec = recommend_stage(&both_history, &ALL_EQUIPMENT);
        // Stage 8 is complete, so routine navigation advances to stage 9
        // rather than jumping to complete.
        assert_eq!(both_rec.status, RecommendationStatus::PartialEvidence);
        assert_eq!(
            both_rec.recommendation.as_ref().unwrap().step.exercise_id,
            "s09_snare_displaced_responses"
        );
        assert!(both_rec.stages[8].complete);

        // Accessible override remains available without evidence or equipment.
        let no_gear = [Equipment::PracticePad];
        let launch = direct_launch_stage_occurrence(
            definition,
            "stage-8-s08_swing_sparse_snare_transfer",
            &[],
            &no_gear,
        )
        .expect("stage 8 swing study launches with override");
        assert!(launch.override_required);
        assert!(!launch.records_attempt);
        assert_eq!(launch.step.exercise_id, "s08_swing_sparse_snare_transfer");
    }

    #[test]
    fn stage9_publishes_comping_returns_equipment_alternatives_bypass_and_shared_history() {
        let definition = stage_programme();
        assert_eq!(definition.published_prefix, 10);
        let before_stage9: Vec<String> = (0..=8).flat_map(all_primary_ids_for_stage).collect();
        let stage9 = all_primary_ids_for_stage(9);
        assert_eq!(
            stage9,
            vec![
                "s09_snare_displaced_responses",
                "s09_snare_long_silence_consolidation",
                "s09_kick_response_transfer",
                "s09_complementary_snare_kick_comping"
            ]
        );
        let history = complete_ids(&before_stage9.iter().map(String::as_str).collect::<Vec<_>>());
        let rec = recommend_stage(&history, &ALL_EQUIPMENT);
        assert_eq!(rec.status, RecommendationStatus::PartialEvidence);
        assert_eq!(rec.stages.len(), 11);
        assert!(
            rec.reasons.iter().any(
                |reason| reason.contains("Missing named outcomes for stage 9")
                    && reason.contains("comping-chart")
                    && reason.contains("coordination-song-form")
            ),
            "missing evidence reasons name both stage 9 outcomes: {:?}",
            rec.reasons
        );
        let next = rec.recommendation.as_ref().unwrap();
        assert_eq!(next.step.exercise_id, "s09_snare_displaced_responses");

        // Returns to reading and control tasks are explicit revisits; shared
        // stage 6 history provides prior mastery (stars) but, per issue 779,
        // does not claim the changed demand is complete, and adds no stage 9
        // primary credit.
        let view = stage_map_view(definition, &history, &ALL_EQUIPMENT);
        let s9 = &view.stages[9];
        assert_eq!(s9.total_primary_ids, 4);
        assert_eq!(s9.completed_primary_ids, 0);
        assert_eq!(s9.steps.len(), 6);
        assert_eq!(
            s9.outcomes
                .iter()
                .map(|outcome| outcome.outcome_key.as_str())
                .collect::<Vec<_>>(),
            vec!["comping-chart", "coordination-song-form"]
        );
        assert!(
            s9.outcomes
                .iter()
                .all(|outcome| outcome.status == OutcomeEvidenceStatus::NotStarted)
        );
        for key in [
            "stage-9-l04-reading-foot-return",
            "stage-9-l04-pedal-control-return",
        ] {
            let revisit = s9
                .steps
                .iter()
                .find(|step| step.step.occurrence_key.as_deref() == Some(key))
                .unwrap_or_else(|| panic!("missing stage 9 revisit {key}"));
            assert!(
                !revisit.completed,
                "prior mastery does not complete the changed demand for {key}"
            );
            assert!(
                revisit.attempted,
                "the revisit references prior mastery for {key}"
            );
            assert_eq!(revisit.stars, 3);
            assert_eq!(revisit.role_label, "Revisit");
            assert!(revisit.revisit_objective.is_some());
            assert!(revisit.changed_demand.is_some());
        }

        // Pad-only equipment: the documented practice-pad alternative is
        // available, required gear is reported missing, and no kit evidence is
        // awarded by the alternative.
        let pad_only = [Equipment::PracticePad];
        let pad_view = stage_map_view(definition, &history, &pad_only);
        let pad_step = pad_view.stages[9]
            .steps
            .iter()
            .find(|step| step.step.exercise_id == "s09_complementary_snare_kick_comping")
            .unwrap();
        assert!(pad_step.equipment_available);
        assert!(pad_step.fallback_in_use);
        assert!(pad_step.equipment_missing.contains(&Equipment::RideCymbal));
        assert!(pad_step.equipment_missing.contains(&Equipment::BassDrum));
        assert!(
            pad_step
                .optional_alternative
                .as_ref()
                .is_some_and(|alt| alt.available)
        );
        assert!(
            pad_step
                .alternative_note
                .as_deref()
                .unwrap()
                .contains("do not award kit evidence")
        );

        // Bypass/override remains available without evidence or equipment and
        // fabricates no attempt or completion.
        let no_gear = [Equipment::Metronome];
        let launch = direct_launch_stage_occurrence(
            definition,
            "stage-9-s09_complementary_snare_kick_comping",
            &[],
            &no_gear,
        )
        .expect("stage 9 integrated four-limb application launches with override");
        assert!(launch.override_required);
        assert!(!launch.records_attempt);
        assert_eq!(
            launch.step.exercise_id,
            "s09_complementary_snare_kick_comping"
        );

        // Shared history completion: stage 9 primary IDs complete both named
        // outcomes and preserve the shared revisit completed state without
        // double counting revisits; routine navigation then advances to the
        // stage 10 endpoint.
        let mut all_ids: Vec<&str> = before_stage9.iter().map(String::as_str).collect();
        all_ids.extend(stage9.iter().map(String::as_str));
        let all_history = complete_ids(&all_ids);
        let end = recommend_stage(&all_history, &ALL_EQUIPMENT);
        assert_eq!(end.status, RecommendationStatus::PartialEvidence);
        assert_eq!(
            end.recommendation.as_ref().unwrap().step.exercise_id,
            "p10_straight_dynamic_fill_landing"
        );
        let end_view = stage_map_view(definition, &all_history, &ALL_EQUIPMENT);
        assert!(end_view.stages[9].complete);
        assert!(
            end_view.stages[9]
                .outcomes
                .iter()
                .all(|outcome| outcome.status == OutcomeEvidenceStatus::Met)
        );
        assert_eq!(end_view.stages[9].completed_primary_ids, 4);
    }

    #[test]
    fn matched_assessment_probes_are_held_out_and_never_earn_stage_progress() {
        // Z06a (#729): the assessment-only form bank is reserved for optional
        // placement/Coach evidence. It never enters ordinary routes, primary
        // outcome evidence or earned stage completion; saved history stays
        // preserved as exposure only.
        let definition = stage_programme();
        let probes = [
            "s01_pulse_omission_assessment",
            "g03_backbeat_ghost_control_assessment",
            "l04_independent_foot_transfer_assessment",
            "s04_eighth_displacement_assessment",
        ];
        let route = path_steps(crate::learning_paths::STAGE_JOURNEY_ID).unwrap();
        assert_eq!(route.len(), 128);
        for probe in probes {
            assert!(definition.held_out_ids.contains(probe), "{probe} held out");
            assert!(
                !route.iter().any(|step| step.exercise_id == probe),
                "{probe} not on route"
            );
            assert!(
                !published_primary_ids().iter().any(|id| id == probe),
                "{probe} not primary"
            );
            let probe_history = complete_ids(&[probe]);
            let view = stage_map_view(definition, &probe_history, &ALL_EQUIPMENT);
            assert!(
                view.stages
                    .iter()
                    .all(|stage| !stage.complete && stage.completed_primary_ids == 0)
            );
            assert_eq!(
                path_progress(crate::learning_paths::STAGE_JOURNEY_ID, &probe_history)
                    .unwrap()
                    .completed_steps,
                0
            );
        }
        // Completed teaching evidence plus probe attempts keeps the same earned
        // progress and endpoint; exposure does not add or erase learning.
        let published = published_primary_ids();
        let mut with_probes: Vec<String> = published.clone();
        with_probes.extend(probes.iter().map(|probe| probe.to_string()));
        let base_history = complete_ids(&published.iter().map(String::as_str).collect::<Vec<_>>());
        let probe_history =
            complete_ids(&with_probes.iter().map(String::as_str).collect::<Vec<_>>());
        assert_eq!(
            path_progress(crate::learning_paths::STAGE_JOURNEY_ID, &base_history)
                .unwrap()
                .completed_steps,
            119
        );
        assert_eq!(
            path_progress(crate::learning_paths::STAGE_JOURNEY_ID, &probe_history)
                .unwrap()
                .completed_steps,
            119
        );
        let base = recommend_stage(&base_history, &ALL_EQUIPMENT);
        let with = recommend_stage(&probe_history, &ALL_EQUIPMENT);
        assert_eq!(with.status, base.status);
        assert_eq!(with.status, RecommendationStatus::Complete);
        assert_eq!(
            with.stages
                .iter()
                .map(|stage| stage.completed_primary_ids)
                .collect::<Vec<_>>(),
            base.stages
                .iter()
                .map(|stage| stage.completed_primary_ids)
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn stage10_publishes_full_route_residual_limits_interrupted_history_bypass_incomplete_gear_and_honest_end_text()
     {
        let definition = stage_programme();
        assert_eq!(definition.published_prefix, 10);
        let route = path_steps(crate::learning_paths::STAGE_JOURNEY_ID).unwrap();
        assert_eq!(route.len(), 128);
        let primary_in_route: BTreeSet<&str> = route
            .iter()
            .filter(|step| step.role != Some(StageOccurrenceRole::Revisit))
            .map(|step| step.exercise_id)
            .collect();
        assert_eq!(primary_in_route.len(), 119);
        assert_eq!(
            route
                .iter()
                .filter(|step| step.role == Some(StageOccurrenceRole::Revisit))
                .count(),
            9
        );
        for stage in 0..=10 {
            assert!(
                route.iter().any(|step| step.stage_index == stage),
                "route covers stage {stage}"
            );
        }
        let stage10_ids = all_primary_ids_for_stage(10);
        assert_eq!(
            stage10_ids,
            vec![
                "p10_straight_dynamic_fill_landing",
                "p10_compound_phrase_reading",
                "p10_swing_comping_recovery"
            ]
        );
        assert!(
            route
                .iter()
                .any(|step| step.exercise_id == "p10_straight_dynamic_fill_landing")
        );
        assert!(
            !route
                .iter()
                .any(|step| step.exercise_id == "s04_eighth_displacement_assessment")
        );
        assert!(
            !route.iter().any(|step| step.exercise_id.starts_with("w10_")
                || step.exercise_id.starts_with("w11_")
                || step.exercise_id.starts_with("w12_"))
        );
        for id in &stage10_ids {
            assert!(!definition.held_out_ids.contains(id));
        }
        // All seven skill areas appear across the journey definitions; stage 10
        // names all seven in its focus.
        let stage10 = stage_by_number(definition, 10).unwrap();
        assert_eq!(
            stage10
                .focus_skill_tags
                .iter()
                .map(|tag| tag.as_str())
                .collect::<BTreeSet<_>>(),
            SkillTag::ALL
                .iter()
                .map(|tag| tag.as_str())
                .collect::<BTreeSet<_>>()
        );
        let journey = learning_paths::path(crate::learning_paths::STAGE_JOURNEY_ID).unwrap();
        assert_eq!(journey.stages.len(), 11);
        assert_eq!(
            journey.stages.last().map(|stage| stage.id),
            Some("integrated-performances")
        );

        // Complete history reaches the honest fixed-study endpoint text.
        let published = published_primary_ids();
        let complete_history =
            complete_ids(&published.iter().map(String::as_str).collect::<Vec<_>>());
        let complete = recommend_stage(&complete_history, &ALL_EQUIPMENT);
        assert_eq!(complete.status, RecommendationStatus::Complete);
        assert!(complete.recommendation.is_none());
        assert_eq!(complete.published_prefix, 10);
        assert_eq!(complete.stages.len(), 11);
        assert!(complete.stages.iter().all(|stage| stage.complete));
        assert!(complete.reasons.iter().any(|reason| {
            reason.contains("All published stages 0-10 are complete")
                && reason.contains("advanced fixed-study endpoint")
                && reason.contains("does not claim improvisation, musical interaction or professional proficiency")
        }), "honest end-state reason: {:?}", complete.reasons);
        assert!(complete.next_steps.iter().any(|step| {
            step.contains("Revisit any published stage for maintenance")
                && step.contains(
                    "does not claim improvisation, musical interaction or professional proficiency",
                )
        }));
        let endpoint = stage_map_view(definition, &complete_history, &ALL_EQUIPMENT);
        assert!(endpoint.stages[10].complete);
        assert!(endpoint.stages[10].outcomes.iter().all(|outcome| {
            outcome.status == OutcomeEvidenceStatus::Met
                && outcome.statement.contains("does not claim improvisation")
        }));

        // Interrupted history: stages 0-9 complete plus the first stage 10
        // performance is partial stage 10 evidence, not completion.
        let mut interrupted_ids: Vec<String> = published
            .iter()
            .filter(|id| !stage10_ids.contains(id))
            .cloned()
            .collect();
        interrupted_ids.push(stage10_ids[0].clone());
        let interrupted_history = complete_ids(
            &interrupted_ids
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>(),
        );
        let interrupted = recommend_stage(&interrupted_history, &ALL_EQUIPMENT);
        assert_eq!(interrupted.status, RecommendationStatus::PartialEvidence);
        assert_eq!(interrupted.earliest_incomplete_stage, Some(10));
        assert_eq!(
            interrupted
                .recommendation
                .as_ref()
                .unwrap()
                .step
                .exercise_id,
            "p10_compound_phrase_reading"
        );
        assert_eq!(interrupted.stages[10].completed_primary_ids, 1);
        assert!(!interrupted.stages[10].complete);
        assert!(
            interrupted.stages[10]
                .outcomes
                .iter()
                .all(|outcome| { outcome.status != OutcomeEvidenceStatus::Met })
        );
        let interrupted_view = stage_map_view(definition, &interrupted_history, &ALL_EQUIPMENT);
        assert_eq!(interrupted_view.stages[10].completed_primary_ids, 1);
        assert_eq!(
            path_progress(
                crate::learning_paths::STAGE_JOURNEY_ID,
                &interrupted_history
            )
            .unwrap()
            .completed_steps,
            117
        );

        // Incomplete gear: pad-only fallback is available, required kit is
        // reported missing, and no kit evidence is awarded.
        let pad_only = [Equipment::PracticePad];
        let pad_view = stage_map_view(definition, &[], &pad_only);
        let pad_step = pad_view.stages[10]
            .steps
            .iter()
            .find(|step| step.step.exercise_id == "p10_straight_dynamic_fill_landing")
            .unwrap();
        assert!(pad_step.equipment_available);
        assert!(pad_step.fallback_in_use);
        assert!(!pad_step.equipment_missing.is_empty());
        assert!(pad_step.equipment_missing.contains(&Equipment::RideCymbal));
        assert!(pad_step.equipment_missing.contains(&Equipment::CrashCymbal));
        assert!(pad_step.equipment_missing.contains(&Equipment::Tom));
        assert!(
            pad_step
                .optional_alternative
                .as_ref()
                .is_some_and(|alt| alt.available)
        );
        assert!(
            pad_step
                .alternative_note
                .as_deref()
                .unwrap()
                .contains("do not award kit evidence")
        );

        // Deliberate bypass: direct launch without equipment or evidence stays
        // open, requires an explicit override and records no attempt.
        let no_gear = [Equipment::Metronome];
        let launch = direct_launch_stage_occurrence(
            definition,
            "stage-10-p10_swing_comping_recovery",
            &[],
            &no_gear,
        )
        .expect("stage 10 performance can be directly launched with override");
        assert!(launch.override_required);
        assert!(!launch.records_attempt);
        assert_eq!(launch.step.exercise_id, "p10_swing_comping_recovery");

        // Focused-path compatibility and order stay pinned unchanged while the
        // journey grows to stage 10.
        assert_eq!(
            focused_path_golden(),
            vec![
                ("foundations", 6467418625169824269),
                ("pas-40", 9943021121856103479),
                ("syncopation", 6686866515020879394),
                ("limb-independence", 11293413128441284932),
                ("groove", 16805331076196134934),
            ]
        );

        // Residual gaps: no stage budget gaps remain, and stage 10 scope limits
        // are carried by the special case and endpoint statement.
        let map_json: serde_json::Value =
            serde_json::from_str(include_str!("../public/exercises/rudiments/stage-map.json"))
                .unwrap();
        let residual = map_json["special_cases"]
            .as_array()
            .unwrap()
            .iter()
            .find(|case| case["key"] == "advanced-ensemble-gap")
            .unwrap();
        assert_eq!(
            residual["ids"],
            serde_json::json!([
                "p10_straight_dynamic_fill_landing",
                "p10_compound_phrase_reading",
                "p10_swing_comping_recovery"
            ])
        );
        assert!(
            residual["description"]
                .as_str()
                .unwrap()
                .contains("Residual limits after stage 10")
        );
    }
}
