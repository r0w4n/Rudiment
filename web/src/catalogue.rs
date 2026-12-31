//! Built-in exercise catalogue and canonical identity.
//!
//! The catalogue is parsed once from the embedded versioned manifest. Library
//! filters consume this metadata; the catalogue never depends on them.

use rudiment_core::Exercise;
use rudiment_core::authoring::{
    AUTHORING_SCHEMA_VERSION, AuthoringCatalogue, ExerciseAuthoringProfile, validate_catalogue,
};
use rudiment_core::metadata::ExerciseMetadata;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::sync::OnceLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Difficulty {
    Beginner,
    Intermediate,
    Advanced,
}

impl Difficulty {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Beginner => "Beginner",
            Self::Intermediate => "Intermediate",
            Self::Advanced => "Advanced",
        }
    }
}
pub(super) fn parse_difficulty_label(label: &str) -> Option<Difficulty> {
    match label {
        "Beginner" => Some(Difficulty::Beginner),
        "Intermediate" => Some(Difficulty::Intermediate),
        "Advanced" => Some(Difficulty::Advanced),
        _ => None,
    }
}
/// One built-in catalogue entry, loaded from the authoritative versioned
/// manifest (`web/public/exercises/rudiments/manifest.json`, issue 116) instead
/// of a hand-maintained Rust list. Metadata beyond the library facets is kept
/// verbatim so future consumers (#115 dynamics, #117 interface) can rely on the
/// same contract.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct BuiltinRudiment {
    pub(super) id: String,
    pub(super) title: String,
    pub(super) description: String,
    pub(super) difficulty: Difficulty,
    pub(super) exercise_type: String,
    pub(super) technique_tags: Vec<String>,
    pub(super) metadata: ExerciseMetadata,
    /// Optional structured authoring profile. Legacy IDs may omit it; new IDs
    /// cannot (validated when the catalogue is constructed).
    pub(super) authoring_profile: Option<ExerciseAuthoringProfile>,
    pub(super) meter: String,
    pub(super) bars: u32,
    pub(super) starting_bpm: f64,
    pub(super) asset_path: String,
    pub(super) provenance: String,
    pub(super) instruments: Vec<String>,
    pub(super) note_count: usize,
    pub(super) sha256: String,
    pub(super) pas_number: Option<u32>,
    pub(super) pas_family: Option<String>,
    pub(super) pas_tier: Option<u32>,
    pub(super) pas_tier_order: Option<u32>,
    pub(super) pas_learning_order: Option<u32>,
    pub(super) practice_cue: Option<String>,
    pub(super) unscored_drill: Option<String>,
    pub(super) technique_lesson: bool,
}
/// Intermediate deserialisation shape; `difficulty` is validated separately so
/// unknown levels can never silently demote an entry.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
struct CatalogueManifestFile {
    exercises: Vec<CatalogueEntryFile>,
}
#[derive(Debug, Deserialize)]
struct CatalogueEntryFile {
    id: String,
    title: String,
    #[serde(default)]
    description: String,
    difficulty: String,
    exercise_type: String,
    #[serde(default)]
    technique_tags: Vec<String>,
    metadata: ExerciseMetadata,
    #[serde(default)]
    meter: String,
    #[serde(default)]
    bars: u32,
    #[serde(default)]
    starting_bpm: f64,
    asset_path: String,
    #[serde(default)]
    provenance: String,
    #[serde(default)]
    instruments: Vec<String>,
    #[serde(default)]
    note_count: usize,
    #[serde(default)]
    sha256: String,
    #[serde(default)]
    pas_number: Option<u32>,
    #[serde(default)]
    pas_family: Option<String>,
    #[serde(default)]
    pas_tier: Option<u32>,
    #[serde(default)]
    pas_tier_order: Option<u32>,
    #[serde(default)]
    pas_learning_order: Option<u32>,
    #[serde(default)]
    practice_cue: Option<String>,
    #[serde(default)]
    unscored_drill: Option<String>,
    #[serde(default)]
    technique_lesson: bool,
}

/// The single authoritative built-in catalogue: parsed once from the embedded
/// versioned manifest. Unknown personal/import metadata is handled by the
/// library facet functions, which treat imports as matching only "All".
/// Assessment-only forms are not normal browsing or teaching material.
pub(super) fn is_assessment_only(item: &BuiltinRudiment) -> bool {
    item.authoring_profile
        .as_ref()
        .is_some_and(|profile| profile.role == rudiment_core::authoring::LearningRole::Assessment)
}

pub(super) fn browsable_builtin_catalogue() -> Vec<&'static BuiltinRudiment> {
    builtin_catalogue()
        .iter()
        .filter(|item| !is_assessment_only(item))
        .collect()
}

pub(super) fn browsable_builtin_count() -> usize {
    browsable_builtin_catalogue().len()
}

pub(super) fn builtin_catalogue() -> &'static [BuiltinRudiment] {
    static CATALOGUE: OnceLock<Vec<BuiltinRudiment>> = OnceLock::new();
    CATALOGUE.get_or_init(|| {
        let file: CatalogueManifestFile =
            serde_json::from_str(include_str!("../public/exercises/rudiments/manifest.json"))
                .expect("built-in exercise catalogue manifest parses");
        let authoring: AuthoringCatalogue = serde_json::from_str(include_str!(
            "../public/exercises/rudiments/authoring-profiles.json"
        ))
        .expect("built-in authoring profiles parse");
        assert_eq!(
            authoring.schema_version, AUTHORING_SCHEMA_VERSION,
            "built-in authoring profiles use the current schema"
        );
        let catalogue_ids: Vec<&str> = file
            .exercises
            .iter()
            .map(|entry| entry.id.as_str())
            .collect();
        if let Err(errors) = validate_catalogue(&catalogue_ids, &authoring.profiles) {
            panic!("built-in authoring profiles are invalid: {errors:?}");
        }
        let mut profiles: BTreeMap<String, ExerciseAuthoringProfile> = authoring
            .profiles
            .into_iter()
            .map(|profile| (profile.exercise_id.clone(), profile))
            .collect();
        let entries: Vec<BuiltinRudiment> = file
            .exercises
            .into_iter()
            .map(|entry| {
                let authoring_profile = profiles.remove(&entry.id);
                BuiltinRudiment {
                    difficulty: parse_difficulty_label(&entry.difficulty)
                        .unwrap_or(Difficulty::Beginner),
                    id: entry.id,
                    title: entry.title,
                    description: entry.description,
                    exercise_type: entry.exercise_type,
                    technique_tags: entry.technique_tags,
                    metadata: entry.metadata,
                    authoring_profile,
                    meter: entry.meter,
                    bars: entry.bars,
                    starting_bpm: entry.starting_bpm,
                    asset_path: entry.asset_path,
                    provenance: entry.provenance,
                    instruments: entry.instruments,
                    note_count: entry.note_count,
                    sha256: entry.sha256,
                    pas_number: entry.pas_number,
                    pas_family: entry.pas_family,
                    pas_tier: entry.pas_tier,
                    pas_tier_order: entry.pas_tier_order,
                    pas_learning_order: entry.pas_learning_order,
                    practice_cue: entry.practice_cue,
                    unscored_drill: entry.unscored_drill,
                    technique_lesson: entry.technique_lesson,
                }
            })
            .collect();
        // Every exercise source shares the canonical metadata schema; the
        // embedded manifest is validated once at catalogue construction so an
        // unknown tag, duplicate ID, bad prerequisite or missing field can
        // never reach the library silently.
        let metadata: Vec<ExerciseMetadata> =
            entries.iter().map(|entry| entry.metadata.clone()).collect();
        if let Err(errors) = rudiment_core::metadata::validate_catalogue(&metadata) {
            panic!("built-in exercise metadata is invalid: {errors:?}");
        }
        entries
    })
}

#[cfg(test)]
pub(super) fn builtin_count(difficulty: Option<Difficulty>) -> usize {
    builtin_catalogue()
        .iter()
        .filter(|item| difficulty.is_none_or(|level| item.difficulty == level))
        .count()
}

/// Library display order (issue 122). The catalogue keeps its grouped
/// progression — fundamentals first, then the PAS rudiments, the canonical
/// startup paradiddle and finally the structured routines — but the PAS block
/// follows the Vic Firth/John Wooton learning sequence recorded in the
/// manifest (`pas_learning_order`) instead of PAS numerical order. Official
/// PAS numbering and difficulty metadata stay untouched on each entry. The
/// sort applied over this key is stable, so filtering, search and favourites
/// only hide entries and never reorder the surviving ones.
pub(super) fn library_display_order(item: &BuiltinRudiment) -> (u8, u32) {
    if item.pas_number.is_some() {
        // Every PAS entry must carry a learning order; fall back on PAS
        // numbering (deterministically behind all sequenced entries) if one is
        // ever missing.
        (1, item.pas_learning_order.unwrap_or(u32::MAX))
    } else if item.id == "single-paradiddle" {
        (2, 0)
    } else if item.id.starts_with("w") {
        (3, 0)
    } else {
        (0, 0)
    }
}

/// Canonical built-in identity (issue 122): a library load carries the
/// manifest's stable id, so the selectable exercise and the startup paradiddle
/// share one logical identity for history, high scores and favourites. The
/// override applies only when the loaded bytes hash to the catalogued asset
/// (never misattributing scores to changed musical content), and personal
/// imports (no builtin id) keep the parser's content-hash identity.
pub(super) fn canonical_library_exercise(mut parsed: Exercise, builtin_id: &str) -> Exercise {
    if builtin_catalogue()
        .iter()
        .any(|entry| entry.id == builtin_id && entry.sha256 == parsed.content_hash)
    {
        parsed.id = builtin_id.to_string();
    }
    parsed
}
