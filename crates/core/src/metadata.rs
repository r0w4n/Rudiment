//! Canonical exercise metadata (issue #497).
//!
//! Every exercise source - the tracked built-in manifest, parametric or
//! generated exercises, and later imported or song-derived material - describes
//! itself with the same [`ExerciseMetadata`] record. Metadata carries stable
//! identity, weighted skill tags, technique tags, prerequisites, tempo
//! benchmarks, equipment gating with a fallback, and content ownership/source.
//!
//! Values are usually computed from the exercise's basic properties and may be
//! overridden by curated values. [`MetadataOverrides`] records which fields were
//! overridden in [`ExerciseMetadata::overrides`], so a curated value is always
//! distinguishable from a computed default.
//!
//! This module is deliberately web-independent: it contains no MIDI parsing,
//! transport, scoring or presentation logic and is safe to reuse from any
//! exercise source.

use crate::difficulty::DifficultyProfile;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::str::FromStr;
use thiserror::Error;

/// Version of the canonical metadata record.
pub const METADATA_SCHEMA_VERSION: u16 = 1;

/// The skill areas an exercise can train, with a per-exercise weight.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SkillTag {
    Rudiments,
    Syncopation,
    LimbIndependence,
    Groove,
    Reading,
    FootTechnique,
    Fills,
}

impl SkillTag {
    /// Every skill tag, in stable declaration order.
    pub const ALL: [Self; 7] = [
        Self::Rudiments,
        Self::Syncopation,
        Self::LimbIndependence,
        Self::Groove,
        Self::Reading,
        Self::FootTechnique,
        Self::Fills,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Rudiments => "rudiments",
            Self::Syncopation => "syncopation",
            Self::LimbIndependence => "limb-independence",
            Self::Groove => "groove",
            Self::Reading => "reading",
            Self::FootTechnique => "foot-technique",
            Self::Fills => "fills",
        }
    }
}

impl fmt::Display for SkillTag {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl FromStr for SkillTag {
    type Err = UnknownTag;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|tag| tag.as_str() == value)
            .ok_or_else(|| UnknownTag {
                kind: "skill",
                value: value.to_string(),
            })
    }
}

/// Musical style tags. These describe the idiom of the material and are not
/// weighted skill areas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum StyleTag {
    Rudimental,
    Concert,
    Marching,
    Rock,
    Funk,
    Jazz,
    Latin,
}

impl StyleTag {
    pub const ALL: [Self; 7] = [
        Self::Rudimental,
        Self::Concert,
        Self::Marching,
        Self::Rock,
        Self::Funk,
        Self::Jazz,
        Self::Latin,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Rudimental => "rudimental",
            Self::Concert => "concert",
            Self::Marching => "marching",
            Self::Rock => "rock",
            Self::Funk => "funk",
            Self::Jazz => "jazz",
            Self::Latin => "latin",
        }
    }
}

impl fmt::Display for StyleTag {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl FromStr for StyleTag {
    type Err = UnknownTag;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|tag| tag.as_str() == value)
            .ok_or_else(|| UnknownTag {
                kind: "style",
                value: value.to_string(),
            })
    }
}

/// A tag name that is not part of the canonical vocabulary.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("unknown {kind} tag `{value}`")]
pub struct UnknownTag {
    pub kind: &'static str,
    pub value: String,
}

/// One skill area with its relative training weight (1-100).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WeightedSkillTag {
    pub tag: SkillTag,
    pub weight: u8,
}

impl WeightedSkillTag {
    pub const MAX_WEIGHT: u8 = 100;

    pub const fn new(tag: SkillTag, weight: u8) -> Self {
        Self { tag, weight }
    }
}

/// Tempo benchmarks in beats per minute for three practice horizons.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TempoBenchmarks {
    pub foundation: u16,
    pub gig_ready: u16,
    pub stretch: u16,
}

impl TempoBenchmarks {
    /// Deterministic defaults derived from a starting tempo.
    pub fn around(starting_bpm: u16) -> Self {
        let foundation = starting_bpm.max(1);
        let gig_ready = foundation
            .saturating_add(foundation / 2)
            .max(foundation + 10);
        let stretch = gig_ready.saturating_add(gig_ready / 3).max(gig_ready + 10);
        Self {
            foundation,
            gig_ready,
            stretch,
        }
    }
}

/// Equipment an exercise needs, or that is needed to hit its full intent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Equipment {
    PracticePad,
    SnareDrum,
    DrumKit,
    BassDrum,
    BassDrumPedal,
    HiHat,
    HiHatPedal,
    RideCymbal,
    CrashCymbal,
    Tom,
    Metronome,
}

/// Alternative equipment when the required setup is unavailable.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EquipmentFallback {
    pub equipment: Vec<Equipment>,
    /// Short player-facing explanation of how to use the fallback.
    pub note: String,
}

/// Equipment gating and its fallback.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EquipmentProfile {
    pub required: Vec<Equipment>,
    #[serde(default)]
    pub fallback: Option<EquipmentFallback>,
}

impl EquipmentProfile {
    pub fn practice_pad() -> Self {
        Self {
            required: vec![Equipment::PracticePad],
            fallback: None,
        }
    }
}

/// Where the exercise content came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ContentSourceKind {
    /// The tracked built-in catalogue manifest.
    BuiltinManifest,
    /// Material generated at runtime from parameters.
    ParametricGenerated,
    /// A player-imported MIDI file.
    Imported,
    /// A song-derived arrangement.
    SongDerived,
}

/// Content ownership and provenance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ContentSource {
    pub kind: ContentSourceKind,
    /// Who owns the content.
    pub owner: String,
    /// Human-readable provenance (issue, arrangement note, import name...).
    pub provenance: String,
}

/// A field whose value was curated rather than computed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum MetadataField {
    SkillTags,
    StyleTags,
    TechniqueTags,
    Prerequisites,
    TempoBenchmarks,
    Equipment,
    Source,
}

/// Curated values that replace computed defaults. Every `Some` field is
/// recorded in [`ExerciseMetadata::overrides`] when applied.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MetadataOverrides {
    pub skill_tags: Option<Vec<WeightedSkillTag>>,
    pub style_tags: Option<Vec<StyleTag>>,
    pub technique_tags: Option<Vec<String>>,
    pub prerequisites: Option<Vec<String>>,
    pub tempo_benchmarks: Option<TempoBenchmarks>,
    pub equipment: Option<EquipmentProfile>,
    pub source: Option<ContentSource>,
}

/// The canonical metadata record shared by every exercise source.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExerciseMetadata {
    pub schema_version: u16,
    pub stable_id: String,
    pub skill_tags: Vec<WeightedSkillTag>,
    #[serde(default)]
    pub style_tags: Vec<StyleTag>,
    #[serde(default)]
    pub technique_tags: Vec<String>,
    #[serde(default)]
    pub prerequisites: Vec<String>,
    pub tempo_benchmarks: TempoBenchmarks,
    /// Computed, explainable difficulty features and per-skill composites.
    /// It is derived from the exercise's note data, never curated, so it is
    /// not part of [`MetadataField`] overrides. Absent for records that have
    /// not been scored yet.
    #[serde(default)]
    pub difficulty: Option<DifficultyProfile>,
    pub equipment: EquipmentProfile,
    pub source: ContentSource,
    /// Fields that were explicitly curated instead of computed.
    #[serde(default)]
    pub overrides: Vec<MetadataField>,
}

impl ExerciseMetadata {
    /// A minimal computed record for a new exercise source.
    pub fn computed(
        stable_id: impl Into<String>,
        starting_bpm: u16,
        source: ContentSource,
    ) -> Self {
        Self {
            schema_version: METADATA_SCHEMA_VERSION,
            stable_id: stable_id.into(),
            skill_tags: vec![WeightedSkillTag::new(SkillTag::Rudiments, 50)],
            style_tags: Vec::new(),
            technique_tags: Vec::new(),
            prerequisites: Vec::new(),
            tempo_benchmarks: TempoBenchmarks::around(starting_bpm),
            difficulty: None,
            equipment: EquipmentProfile::practice_pad(),
            source,
            overrides: Vec::new(),
        }
    }

    /// Apply curated values over the computed record, recording each override.
    pub fn apply_overrides(&mut self, overrides: MetadataOverrides) {
        if let Some(value) = overrides.skill_tags {
            self.skill_tags = value;
            self.record_override(MetadataField::SkillTags);
        }
        if let Some(value) = overrides.style_tags {
            self.style_tags = value;
            self.record_override(MetadataField::StyleTags);
        }
        if let Some(value) = overrides.technique_tags {
            self.technique_tags = value;
            self.record_override(MetadataField::TechniqueTags);
        }
        if let Some(value) = overrides.prerequisites {
            self.prerequisites = value;
            self.record_override(MetadataField::Prerequisites);
        }
        if let Some(value) = overrides.tempo_benchmarks {
            self.tempo_benchmarks = value;
            self.record_override(MetadataField::TempoBenchmarks);
        }
        if let Some(value) = overrides.equipment {
            self.equipment = value;
            self.record_override(MetadataField::Equipment);
        }
        if let Some(value) = overrides.source {
            self.source = value;
            self.record_override(MetadataField::Source);
        }
    }

    fn record_override(&mut self, field: MetadataField) {
        if !self.overrides.contains(&field) {
            self.overrides.push(field);
        }
    }

    /// Weight of one skill area, if the exercise trains it.
    pub fn skill_weight(&self, tag: SkillTag) -> Option<u8> {
        self.skill_tags
            .iter()
            .find(|skill| skill.tag == tag)
            .map(|skill| skill.weight)
    }

    /// Skill areas in descending weight order, ties broken by canonical order.
    pub fn ranked_skills(&self) -> Vec<(SkillTag, u8)> {
        let mut ranked: Vec<(SkillTag, u8)> = self
            .skill_tags
            .iter()
            .map(|skill| (skill.tag, skill.weight))
            .collect();
        ranked.sort_by(|left, right| right.1.cmp(&left.1).then_with(|| left.0.cmp(&right.0)));
        ranked
    }
}

/// Intrinsic or catalogue-level metadata validation failure.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum MetadataError {
    #[error("exercise metadata `{id}` uses unsupported schema version {version}")]
    UnsupportedSchemaVersion { id: String, version: u16 },
    #[error("exercise metadata `{id}` is missing required field `{field}`")]
    MissingRequiredField { id: String, field: &'static str },
    #[error("duplicate exercise metadata id `{id}`")]
    DuplicateId { id: String },
    #[error("exercise metadata `{id}` repeats skill tag `{tag}`")]
    DuplicateSkillTag { id: String, tag: SkillTag },
    #[error(
        "exercise metadata `{id}` has invalid weight {weight} for skill `{tag}` (expected 1-100)"
    )]
    InvalidSkillWeight {
        id: String,
        tag: SkillTag,
        weight: u8,
    },
    #[error("exercise metadata `{id}` has invalid tempo benchmarks: {reason}")]
    InvalidTempoBenchmarks { id: String, reason: String },
    #[error("exercise metadata `{id}` lists itself as a prerequisite")]
    SelfPrerequisite { id: String },
    #[error("exercise metadata `{id}` has dangling prerequisite `{prerequisite}`")]
    DanglingPrerequisite { id: String, prerequisite: String },
    #[error("exercise metadata prerequisite cycle: {}", ids.join(" -> "))]
    PrerequisiteCycle { ids: Vec<String> },
    #[error("exercise metadata `{id}` has an invalid equipment fallback: {reason}")]
    InvalidEquipmentFallback { id: String, reason: String },
    #[error("exercise metadata `{id}` has an invalid difficulty profile: {reason}")]
    InvalidDifficulty { id: String, reason: String },
}

/// Validate one record on its own. Prerequisite existence and cycles need the
/// whole catalogue and are checked by [`validate_catalogue`].
pub fn validate_exercise(metadata: &ExerciseMetadata) -> Result<(), Vec<MetadataError>> {
    let id = metadata.stable_id.clone();
    let mut errors = Vec::new();
    if metadata.schema_version != METADATA_SCHEMA_VERSION {
        errors.push(MetadataError::UnsupportedSchemaVersion {
            id: id.clone(),
            version: metadata.schema_version,
        });
    }
    require_non_empty(&mut errors, &id, "skill_tags", &metadata.skill_tags);
    require_non_empty_str(&mut errors, &id, "stable_id", &metadata.stable_id);
    require_non_empty_str(&mut errors, &id, "source.owner", &metadata.source.owner);
    require_non_empty_str(
        &mut errors,
        &id,
        "source.provenance",
        &metadata.source.provenance,
    );

    let mut seen = BTreeSet::new();
    for skill in &metadata.skill_tags {
        if !seen.insert(skill.tag) {
            errors.push(MetadataError::DuplicateSkillTag {
                id: id.clone(),
                tag: skill.tag,
            });
        }
        if skill.weight == 0 || skill.weight > WeightedSkillTag::MAX_WEIGHT {
            errors.push(MetadataError::InvalidSkillWeight {
                id: id.clone(),
                tag: skill.tag,
                weight: skill.weight,
            });
        }
    }

    let tempo = metadata.tempo_benchmarks;
    if tempo.foundation == 0 || tempo.gig_ready == 0 || tempo.stretch == 0 {
        errors.push(MetadataError::InvalidTempoBenchmarks {
            id: id.clone(),
            reason: "benchmarks must be greater than zero".into(),
        });
    } else if !(tempo.foundation < tempo.gig_ready && tempo.gig_ready < tempo.stretch) {
        errors.push(MetadataError::InvalidTempoBenchmarks {
            id: id.clone(),
            reason: "expected foundation < gig-ready < stretch".into(),
        });
    }

    if metadata.prerequisites.iter().any(|item| item == &id) {
        errors.push(MetadataError::SelfPrerequisite { id: id.clone() });
    }

    if let Some(difficulty) = &metadata.difficulty {
        if difficulty.schema_version != crate::difficulty::DIFFICULTY_SCHEMA_VERSION {
            errors.push(MetadataError::InvalidDifficulty {
                id: id.clone(),
                reason: format!("unsupported schema version {}", difficulty.schema_version),
            });
        }
        if !difficulty.reference_bpm.is_finite() || difficulty.reference_bpm <= 0.0 {
            errors.push(MetadataError::InvalidDifficulty {
                id: id.clone(),
                reason: "reference tempo must be a positive finite value".into(),
            });
        }
        if crate::difficulty::DifficultyFeature::ALL
            .into_iter()
            .any(|feature| !difficulty.features.value(feature).is_finite())
        {
            errors.push(MetadataError::InvalidDifficulty {
                id: id.clone(),
                reason: "feature values must be finite".into(),
            });
        }
        let mut seen_skills = BTreeSet::new();
        for composite in difficulty.composites() {
            if !seen_skills.insert(composite.skill) {
                errors.push(MetadataError::InvalidDifficulty {
                    id: id.clone(),
                    reason: format!("duplicate composite for `{}`", composite.skill),
                });
            }
            if composite.score > 100 {
                errors.push(MetadataError::InvalidDifficulty {
                    id: id.clone(),
                    reason: format!("composite `{}` exceeds 100", composite.skill),
                });
            }
            if composite
                .contributions
                .iter()
                .any(|item| !item.weight.is_finite() || !item.normalized_value.is_finite())
            {
                errors.push(MetadataError::InvalidDifficulty {
                    id: id.clone(),
                    reason: format!(
                        "composite `{}` has non-finite contributions",
                        composite.skill
                    ),
                });
            }
        }
    }

    let equipment = &metadata.equipment;
    let required: BTreeSet<Equipment> = equipment.required.iter().copied().collect();
    if required.len() != equipment.required.len() {
        errors.push(MetadataError::InvalidEquipmentFallback {
            id: id.clone(),
            reason: "required equipment is duplicated".into(),
        });
    }
    if let Some(fallback) = &equipment.fallback {
        if fallback.equipment.is_empty() {
            errors.push(MetadataError::InvalidEquipmentFallback {
                id: id.clone(),
                reason: "fallback equipment must not be empty".into(),
            });
        }
        if fallback.note.trim().is_empty() {
            errors.push(MetadataError::InvalidEquipmentFallback {
                id: id.clone(),
                reason: "fallback note must not be empty".into(),
            });
        }
        if fallback
            .equipment
            .iter()
            .any(|item| required.contains(item))
        {
            errors.push(MetadataError::InvalidEquipmentFallback {
                id: id.clone(),
                reason: "fallback equipment must differ from required equipment".into(),
            });
        }
    }

    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

fn require_non_empty<T>(
    errors: &mut Vec<MetadataError>,
    id: &str,
    field: &'static str,
    value: &[T],
) {
    if value.is_empty() {
        errors.push(MetadataError::MissingRequiredField {
            id: id.to_string(),
            field,
        });
    }
}

fn require_non_empty_str(
    errors: &mut Vec<MetadataError>,
    id: &str,
    field: &'static str,
    value: &str,
) {
    if value.trim().is_empty() {
        errors.push(MetadataError::MissingRequiredField {
            id: id.to_string(),
            field,
        });
    }
}

/// Validate a whole catalogue: intrinsic rules, unique IDs, prerequisite
/// existence and acyclic prerequisites.
pub fn validate_catalogue(exercises: &[ExerciseMetadata]) -> Result<(), Vec<MetadataError>> {
    let mut errors = Vec::new();
    let mut ids = BTreeSet::new();
    for metadata in exercises {
        if !ids.insert(metadata.stable_id.as_str()) {
            errors.push(MetadataError::DuplicateId {
                id: metadata.stable_id.clone(),
            });
        }
        if let Err(intrinsic) = validate_exercise(metadata) {
            errors.extend(intrinsic);
        }
    }

    for metadata in exercises {
        for prerequisite in &metadata.prerequisites {
            if !ids.contains(prerequisite.as_str()) {
                errors.push(MetadataError::DanglingPrerequisite {
                    id: metadata.stable_id.clone(),
                    prerequisite: prerequisite.clone(),
                });
            }
        }
    }

    errors.extend(prerequisite_cycles(exercises));
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

fn prerequisite_cycles(exercises: &[ExerciseMetadata]) -> Vec<MetadataError> {
    let graph: BTreeMap<&str, &[String]> = exercises
        .iter()
        .map(|metadata| {
            (
                metadata.stable_id.as_str(),
                metadata.prerequisites.as_slice(),
            )
        })
        .collect();
    // 0 = unvisited, 1 = on the current path, 2 = finished.
    let mut state: BTreeMap<&str, u8> = BTreeMap::new();
    let mut cycles = Vec::new();
    for root in graph.keys().copied() {
        if state.get(root).copied().unwrap_or(0) == 0 {
            visit_prerequisites(root, &graph, &mut state, &mut Vec::new(), &mut cycles);
        }
    }
    cycles
}

fn visit_prerequisites<'a>(
    node: &'a str,
    graph: &BTreeMap<&'a str, &'a [String]>,
    state: &mut BTreeMap<&'a str, u8>,
    path: &mut Vec<&'a str>,
    cycles: &mut Vec<MetadataError>,
) {
    state.insert(node, 1);
    path.push(node);
    for next in graph
        .get(node)
        .copied()
        .into_iter()
        .flatten()
        .map(String::as_str)
        .filter(|candidate| graph.contains_key(candidate))
    {
        match state.get(next).copied().unwrap_or(0) {
            0 => visit_prerequisites(next, graph, state, path, cycles),
            1 => {
                let start = path.iter().position(|item| *item == next).unwrap_or(0);
                let ids: Vec<String> = path[start..]
                    .iter()
                    .map(|item| (*item).to_string())
                    .chain(std::iter::once(next.to_string()))
                    .collect();
                cycles.push(MetadataError::PrerequisiteCycle { ids });
            }
            _ => {}
        }
    }
    path.pop();
    state.insert(node, 2);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source() -> ContentSource {
        ContentSource {
            kind: ContentSourceKind::BuiltinManifest,
            owner: "Rudiment".into(),
            provenance: "original practice arrangement".into(),
        }
    }

    fn metadata(id: &str) -> ExerciseMetadata {
        ExerciseMetadata::computed(id, 60, source())
    }

    #[test]
    fn a_valid_record_round_trips_through_json() {
        let mut record = metadata("f01_singles_quarters");
        record.apply_overrides(MetadataOverrides {
            skill_tags: Some(vec![
                WeightedSkillTag::new(SkillTag::Rudiments, 80),
                WeightedSkillTag::new(SkillTag::Reading, 40),
            ]),
            style_tags: Some(vec![StyleTag::Concert]),
            ..MetadataOverrides::default()
        });
        validate_exercise(&record).expect("valid record");
        let json = serde_json::to_string(&record).expect("serialises");
        let restored: ExerciseMetadata = serde_json::from_str(&json).expect("deserialises");
        assert_eq!(restored, record);
        assert_eq!(
            restored.overrides,
            vec![MetadataField::SkillTags, MetadataField::StyleTags]
        );
    }

    #[test]
    fn one_exercise_can_belong_to_several_weighted_skill_areas() {
        let mut record = metadata("w08_advanced_coordination_pyramid");
        record.apply_overrides(MetadataOverrides {
            skill_tags: Some(vec![
                WeightedSkillTag::new(SkillTag::Rudiments, 40),
                WeightedSkillTag::new(SkillTag::LimbIndependence, 90),
                WeightedSkillTag::new(SkillTag::FootTechnique, 70),
            ]),
            ..MetadataOverrides::default()
        });
        validate_exercise(&record).expect("valid multi-skill record");
        // One metadata record, several skill areas - never duplicate records.
        assert_eq!(record.skill_weight(SkillTag::LimbIndependence), Some(90));
        assert_eq!(record.skill_weight(SkillTag::FootTechnique), Some(70));
        assert_eq!(record.skill_weight(SkillTag::Rudiments), Some(40));
        assert_eq!(
            record
                .ranked_skills()
                .into_iter()
                .map(|(tag, _)| tag)
                .collect::<Vec<_>>(),
            vec![
                SkillTag::LimbIndependence,
                SkillTag::FootTechnique,
                SkillTag::Rudiments
            ]
        );
        validate_catalogue(std::slice::from_ref(&record)).expect("one unique record");
    }

    #[test]
    fn unknown_tags_fail_validation() {
        assert_eq!(
            "blast-beats".parse::<SkillTag>(),
            Err(UnknownTag {
                kind: "skill",
                value: "blast-beats".into()
            })
        );
        assert!("polka".parse::<StyleTag>().is_err());
        // Typed fields also reject unknown tag values while deserialising.
        let json = r#"{
            "schema_version": 1,
            "stable_id": "x",
            "skill_tags": [{"tag": "blast-beats", "weight": 50}],
            "tempo_benchmarks": {"foundation": 60, "gig_ready": 90, "stretch": 120},
            "equipment": {"required": ["practice-pad"]},
            "source": {"kind": "parametric-generated", "owner": "Rudiment", "provenance": "test"}
        }"#;
        assert!(serde_json::from_str::<ExerciseMetadata>(json).is_err());
    }

    #[test]
    fn duplicate_ids_fail_validation() {
        let exercises = [metadata("same"), metadata("same")];
        let errors = validate_catalogue(&exercises).expect_err("duplicate id rejected");
        assert!(errors.contains(&MetadataError::DuplicateId { id: "same".into() }));
    }

    #[test]
    fn missing_required_fields_fail_validation() {
        let mut record = metadata("incomplete");
        record.skill_tags.clear();
        record.source.owner.clear();
        let errors = validate_exercise(&record).expect_err("missing fields rejected");
        assert!(errors.contains(&MetadataError::MissingRequiredField {
            id: "incomplete".into(),
            field: "skill_tags"
        }));
        assert!(errors.contains(&MetadataError::MissingRequiredField {
            id: "incomplete".into(),
            field: "source.owner"
        }));
    }

    #[test]
    fn prerequisite_cycles_fail_validation() {
        let mut first = metadata("first");
        first.prerequisites = vec!["second".into()];
        let mut second = metadata("second");
        second.prerequisites = vec!["third".into()];
        let mut third = metadata("third");
        third.prerequisites = vec!["first".into()];
        let errors = validate_catalogue(&[first, second, third]).expect_err("cycle rejected");
        assert!(
            errors
                .iter()
                .any(|error| matches!(error, MetadataError::PrerequisiteCycle { .. })),
            "{errors:?}"
        );
    }

    #[test]
    fn self_prerequisite_is_a_cycle_and_fails_validation() {
        let mut record = metadata("loop");
        record.prerequisites = vec!["loop".into()];
        let errors = validate_catalogue(&[record]).expect_err("self prerequisite rejected");
        assert!(errors.contains(&MetadataError::SelfPrerequisite { id: "loop".into() }));
    }

    #[test]
    fn dangling_prerequisites_fail_validation() {
        let mut record = metadata("orphan");
        record.prerequisites = vec!["missing".into()];
        let errors = validate_catalogue(&[record]).expect_err("dangling prerequisite rejected");
        assert!(errors.contains(&MetadataError::DanglingPrerequisite {
            id: "orphan".into(),
            prerequisite: "missing".into()
        }));
    }

    #[test]
    fn a_valid_prerequisite_chain_is_accepted() {
        let mut second = metadata("second");
        second.prerequisites = vec!["first".into()];
        let mut third = metadata("third");
        third.prerequisites = vec!["second".into()];
        validate_catalogue(&[metadata("first"), second, third]).expect("acyclic chain");
    }

    #[test]
    fn invalid_skill_weights_and_duplicate_skills_fail_validation() {
        let mut record = metadata("weights");
        record.skill_tags = vec![
            WeightedSkillTag::new(SkillTag::Groove, 0),
            WeightedSkillTag::new(SkillTag::Groove, 50),
        ];
        let errors = validate_exercise(&record).expect_err("bad skills rejected");
        assert!(errors.contains(&MetadataError::InvalidSkillWeight {
            id: "weights".into(),
            tag: SkillTag::Groove,
            weight: 0
        }));
        assert!(errors.contains(&MetadataError::DuplicateSkillTag {
            id: "weights".into(),
            tag: SkillTag::Groove
        }));
    }

    #[test]
    fn tempo_benchmarks_must_increase() {
        let mut record = metadata("tempo");
        record.tempo_benchmarks = TempoBenchmarks {
            foundation: 120,
            gig_ready: 100,
            stretch: 140,
        };
        let errors = validate_exercise(&record).expect_err("unordered benchmarks rejected");
        assert!(matches!(
            errors.as_slice(),
            [MetadataError::InvalidTempoBenchmarks { .. }]
        ));
    }

    #[test]
    fn equipment_gating_and_fallback_are_represented() {
        let mut record = metadata("four_limb");
        record.equipment = EquipmentProfile {
            required: vec![
                Equipment::SnareDrum,
                Equipment::BassDrumPedal,
                Equipment::HiHatPedal,
            ],
            fallback: Some(EquipmentFallback {
                equipment: vec![Equipment::PracticePad],
                note: "Play hands on a pad; tap feet on the floor.".into(),
            }),
        };
        validate_exercise(&record).expect("equipment profile is valid");
        let restored: ExerciseMetadata =
            serde_json::from_str(&serde_json::to_string(&record).unwrap()).unwrap();
        assert_eq!(restored.equipment, record.equipment);
        assert_eq!(
            restored.equipment.fallback.as_ref().unwrap().equipment,
            vec![Equipment::PracticePad]
        );
    }

    #[test]
    fn an_overlapping_or_empty_equipment_fallback_fails_validation() {
        let mut record = metadata("overlap");
        record.equipment = EquipmentProfile {
            required: vec![Equipment::SnareDrum],
            fallback: Some(EquipmentFallback {
                equipment: vec![Equipment::SnareDrum],
                note: "same".into(),
            }),
        };
        assert!(validate_exercise(&record).is_err());

        record.equipment.fallback = Some(EquipmentFallback {
            equipment: Vec::new(),
            note: String::new(),
        });
        let errors = validate_exercise(&record).expect_err("empty fallback rejected");
        assert_eq!(
            errors
                .iter()
                .filter(|error| matches!(error, MetadataError::InvalidEquipmentFallback { .. }))
                .count(),
            2
        );
    }
}
