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
/// Contiguous published prefix: stages 0 through 3 are playable now; stages
/// 4 through 10 remain fixture-only in this release slice.
pub const STAGE_PROGRAMME_PUBLISHED_PREFIX: u8 = 3;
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

#[derive(Debug, Clone, PartialEq, Eq)]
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
    let mut primary_seen = BTreeSet::new();
    for assignment in raw.assignments {
        match assignment.disposition.as_str() {
            "primary" => {
                let Some(stage) = assignment.stage else {
                    continue;
                };
                let Some(entry) = catalogue_entry(&assignment.id) else {
                    continue;
                };
                let role = match assignment.role.as_deref() {
                    Some("consolidation_application") => {
                        StageOccurrenceRole::ConsolidationApplication
                    }
                    _ => StageOccurrenceRole::FirstTeaching,
                };
                primary_seen.insert(assignment.id.clone());
                occurrences.push(OccurrenceDefinition {
                    key: format!("stage-{stage}-{}", assignment.id),
                    stage,
                    exercise_id: assignment.id.clone(),
                    role,
                    outcome_key: assignment.outcome_key,
                    intended_skill: intended_skill_for(entry),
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
        let Some(entry) = catalogue_entry(&revisit.id) else {
            continue;
        };
        occurrences.push(OccurrenceDefinition {
            key: revisit.occurrence_key,
            stage: revisit.stage,
            exercise_id: revisit.id.clone(),
            role: StageOccurrenceRole::Revisit,
            outcome_key: None,
            intended_skill: intended_skill_for(entry),
            prerequisites: ordered_prerequisites(&revisit.id),
            revisit_objective: Some(revisit.objective),
            changed_demand: Some(revisit.changed_demand),
            primary_stage: Some(revisit.primary_stage),
        });
    }
    // Keep held-out assessments out of the teaching occurrences even if a
    // future mapping accidentally lists one as primary; validation rejects it,
    // and the resolver never publishes it.
    occurrences.retain(|occurrence| !held_out_ids.contains(&occurrence.exercise_id));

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

fn stage_by_number<'a>(
    definition: &'a StageProgrammeDefinition,
    number: u8,
) -> Option<&'a StageDefinition> {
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
fn preferred_occurrences<'a>(
    definition: &'a StageProgrammeDefinition,
    max_stage: u8,
) -> Vec<&'a OccurrenceDefinition> {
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

fn equipment_label(equipment: Equipment) -> &'static str {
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
            "All published stages 0-{} are complete with best-ever three-gold results.",
            definition.published_prefix
        ));
        next_steps.push(
            "Revisit any published stage for maintenance, or launch an exercise directly.".into(),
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::learning_paths::{
        ALL_EQUIPMENT, best_gold_stars, learning_paths, path_progress, path_steps,
        skill_mastery_for, validate_pathways,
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
            .flat_map(|stage| all_primary_ids_for_stage(stage))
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
        assert_eq!(definition.published_prefix, 3);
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
            "stage-2-l03-nested-cycles",
            "stage-3-g04-groove-recovery",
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
        assert!(first.iter().all(|step| step.stage_index <= 3));
        assert!(!first.iter().any(|step| step.stage_index > 3));
        assert_eq!(first[0].exercise_id, "f01_singles_quarters");
        assert_eq!(
            first[0].occurrence_key.as_deref(),
            Some("stage-0-f01_singles_quarters")
        );
        assert_eq!(first[0].role, Some(StageOccurrenceRole::FirstTeaching));
        assert_eq!(first[0].intended_skill, Some(SkillTag::Rudiments));
        assert!(first.iter().any(|step| step.occurrence_key.as_deref()
            == Some("stage-2-l03-nested-cycles")
            && step.role == Some(StageOccurrenceRole::Revisit)
            && step.revisit_objective.is_some()));
        assert!(
            first
                .iter()
                .any(|step| step.occurrence_key.as_deref() == Some("stage-3-g04-groove-recovery"))
        );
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
        // Future stages 4..10 are present in the definition but not published.
        let future: Vec<&OccurrenceDefinition> = definition
            .occurrences
            .iter()
            .filter(|occurrence| occurrence.stage > definition.published_prefix)
            .collect();
        assert!(!future.is_empty());
        assert!(future.iter().all(|occurrence| {
            !first
                .iter()
                .any(|step| step.occurrence_key.as_deref() == Some(occurrence.key.as_str()))
        }));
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

        // Uncovered published outcome: stage 5's phrase-rudiment-application
        // currently has no primary IDs, so publishing through stage 5 fails.
        let mut uncovered = base.clone();
        uncovered.published_prefix = 5;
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
                .all(|step| step.stage_index <= 3)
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

        // Unreleased stages and held-out assessment cannot be launched.
        assert!(
            direct_launch_stage_occurrence(
                definition,
                "stage-4-f11_accent_displacement_eighths",
                &history,
                &ALL_EQUIPMENT,
            )
            .is_err()
        );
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
        assert_eq!(stages, vec![0, 1, 2, 3]);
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
}
