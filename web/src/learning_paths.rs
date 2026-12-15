//! Learning Paths domain/data layer (issue 165, stage 1 of 3 of #164).
//!
//! A web-independent, presentation-free data layer over the existing canonical
//! built-in catalogue and the locally saved performance history. It contains
//! no UI, no transport changes, no MIDI parsing and no second scoring engine:
//! gold stars are derived with the existing single scoring engine's
//! [`rudiment_core::performance_rating`] from saved [`SessionRecord`]s, and
//! exercise identity reuses the canonical built-in IDs already established by
//! the versioned catalogue manifest (issue 116/122).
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
//! - Unknown or retired exercise IDs in a path definition are dropped when
//!   steps are resolved, never invented or renamed. Tests pin every committed
//!   ID against the current manifest so accidental drift fails the build.
//! - Repeated exercise IDs inside one path resolve to their first occurrence
//!   only; committed paths are validated to contain no duplicates.
//! - Missing, empty or corrupt records contribute nothing (0 stars); an
//!   unknown path ID yields `None` from every selector.
//! - The PAS 40 path is derived from the authoritative manifest
//!   (`pas_learning_order`) instead of duplicating its 40 IDs, so the learning
//!   sequence can never drift from the library.

use rudiment_core::SCORING_VERSION;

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
    pub stages: Vec<LearningStageDefinition>,
}

/// One named stage (group) of a path, in practice order.
pub struct LearningStageDefinition {
    pub id: &'static str,
    pub title: &'static str,
    /// Canonical built-in exercise IDs, deliberately curated in a pedagogical
    /// order — never a blind sort by difficulty.
    exercise_ids: Vec<&'static str>,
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

const FOUNDATIONS_ID: &str = "foundations";
const PAS_ID: &str = "pas-40";

/// PAS stage IDs mirror the manifest difficulty of the grouped entries.
const PAS_STAGE_IDS: [(&str, &str); 3] = [
    ("pas-beginner", "Beginner"),
    ("pas-intermediate", "Intermediate"),
    ("pas-advanced", "Advanced"),
];

fn foundations_stages() -> Vec<LearningStageDefinition> {
    vec![
        LearningStageDefinition {
            id: "foundations-beginner",
            title: "Foundations",
            // Beginner fundamentals in playing order: singles across
            // subdivisions, doubles from eighths to sixteenths, then the
            // singles→doubles transition, accent control, canonical sticking,
            // kick coordination, musical grooves and a warm-up to consolidate
            // the stage. Accents are introduced before `single-paradiddle`,
            // whose notation already accents the first note of each group.
            exercise_ids: vec![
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
            ],
        },
        LearningStageDefinition {
            id: "foundations-intermediate",
            title: "Developing",
            // New subdivisions (triplets), kick and accent control at speed,
            // groove vocabulary, then structured pyramids (including the
            // beginner-labelled pyramids as consolidation and the intermediate
            // bridge pyramids) and the intermediate warm-up. The beginner
            // subdivision pyramid contains no triplets, so it opens the stage
            // as a recap of the subdivisions already learned before triplets
            // are introduced.
            exercise_ids: vec![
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
            ],
        },
        LearningStageDefinition {
            id: "foundations-advanced",
            title: "Advanced",
            // Every Advanced-labelled non-PAS exercise as structured capstones.
            exercise_ids: vec![
                "w05_advanced_subdivision_pyramid",
                "w08_advanced_coordination_pyramid",
                "w12_advanced_warmup",
            ],
        },
    ]
}

/// Every committed learning path, in stable definition order.
pub fn learning_paths() -> &'static [LearningPathDefinition] {
    static PATHS: std::sync::OnceLock<Vec<LearningPathDefinition>> = std::sync::OnceLock::new();
    PATHS.get_or_init(|| {
        vec![
            LearningPathDefinition {
                id: FOUNDATIONS_ID,
                title: "Foundations → Advanced",
                description: "A curated progression through every fundamentals, groove and routine \
                     exercise, from first singles to the advanced capstones.",
                stages: foundations_stages(),
            },
            LearningPathDefinition {
                id: PAS_ID,
                title: "PAS 40",
                description: "All 40 PAS rudiments in the Vic Firth/John Wooton learning sequence \
                     supplied with the catalogue.",
                stages: pas_stages(),
            },
        ]
    })
}

/// A committed path by its stable ID.
pub fn path(path_id: &str) -> Option<&'static LearningPathDefinition> {
    learning_paths()
        .iter()
        .find(|candidate| candidate.id == path_id)
}

/// PAS stages are derived from the authoritative manifest rather than a
/// duplicated ID list: all entries with a PAS number, in `pas_learning_order`,
/// grouped into consecutive stages by catalogue difficulty.
fn pas_stages() -> Vec<LearningStageDefinition> {
    let mut pas: Vec<&BuiltinRudiment> = builtin_catalogue()
        .iter()
        .filter(|entry| entry.pas_number.is_some())
        .collect();
    pas.sort_by(|left, right| {
        left.pas_learning_order
            .cmp(&right.pas_learning_order)
            .then_with(|| left.pas_number.cmp(&right.pas_number))
    });
    let mut stages = Vec::new();
    for (index, (stage_id, stage_title)) in PAS_STAGE_IDS.iter().enumerate() {
        let difficulty = match index {
            0 => Difficulty::Beginner,
            1 => Difficulty::Intermediate,
            _ => Difficulty::Advanced,
        };
        let exercise_ids: Vec<&'static str> = pas
            .iter()
            .filter(|entry| entry.difficulty == difficulty)
            // The manifest-backed catalogue is `OnceLock`ed and never mutated,
            // so entry IDs outlive the static path definitions.
            .map(|entry| entry.id.as_str())
            .collect();
        stages.push(LearningStageDefinition {
            id: stage_id,
            title: stage_title,
            exercise_ids,
        });
    }
    stages
}

/// The catalogue entry backing a canonical built-in exercise ID.
pub fn catalogue_entry(exercise_id: &str) -> Option<&'static BuiltinRudiment> {
    builtin_catalogue()
        .iter()
        .find(|entry| entry.id == exercise_id)
}

/// Resolves a path definition into ordered, catalogue-backed steps.
///
/// Unknown or retired IDs are dropped and repeats collapse to their first
/// occurrence, both deterministically; committed definitions are pinned by
/// tests so neither fallback should ever engage for the shipped manifest.
pub fn path_steps(path_id: &str) -> Option<Vec<PathStep>> {
    let definition = path(path_id)?;
    let mut steps = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for (stage_index, stage) in definition.stages.iter().enumerate() {
        for exercise_id in &stage.exercise_ids {
            let Some(entry) = catalogue_entry(exercise_id) else {
                continue;
            };
            if !seen.insert(entry.id.to_string()) {
                continue;
            }
            steps.push(PathStep {
                path_id: definition.id,
                stage_id: stage.id,
                stage_index,
                position: steps.len(),
                exercise_id: entry.id.as_str(),
                pas_number: entry.pas_number,
            });
        }
    }
    Some(steps)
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

/// Status of one resolved step against the saved history.
pub fn step_status(step: &PathStep, history: &[SessionRecord]) -> StepStatus {
    match best_scored_stars(step.exercise_id, history) {
        Some(stars) if stars >= 3 => StepStatus::Completed,
        Some(best_stars) => StepStatus::Attempted { best_stars },
        None => StepStatus::Unattempted,
    }
}

/// Progress of a path: how many steps are complete and the completion
/// percentage. `None` for an unknown path ID.
pub fn path_progress(path_id: &str, history: &[SessionRecord]) -> Option<PathProgress> {
    let steps = path_steps(path_id)?;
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
    Some(PathProgress {
        completed_steps,
        total_steps,
        percent,
    })
}

/// The first step in path order whose best-ever result has not yet earned 3
/// gold stars. Deliberately *not* the last visited or highest attained step:
/// users may practise ahead, and the recommendation always restarts from the
/// earliest incomplete step. `None` once every step is complete (or the path
/// is unknown/empty).
pub fn next_recommended_step(path_id: &str, history: &[SessionRecord]) -> Option<PathStep> {
    path_steps(path_id)?
        .into_iter()
        .find(|step| step_status(step, history) != StepStatus::Completed)
}

/// Whether a path is 100% complete: at least one step and every step's
/// best-ever result earned exactly 3 gold stars.
pub fn path_complete(path_id: &str, history: &[SessionRecord]) -> bool {
    path_progress(path_id, history).is_some_and(|progress| {
        progress.total_steps > 0 && progress.completed_steps == progress.total_steps
    })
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
            let declared: Vec<&str> = definition
                .stages
                .iter()
                .flat_map(|stage| stage.exercise_ids.iter().copied())
                .collect();
            assert_eq!(declared.len(), seen.len(), "definition had unknown ids");
            // Resolved order follows stage order and the declared order.
            let resolved: Vec<&str> = steps.iter().map(|step| step.exercise_id).collect();
            assert_eq!(resolved, declared);
            // Stage IDs are unique and non-empty.
            let mut stage_ids = std::collections::HashSet::new();
            for stage in &definition.stages {
                assert!(!stage.id.is_empty());
                assert!(stage_ids.insert(stage.id));
            }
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
        // Stage boundaries follow the declared grouping, not a difficulty sort.
        let stage_indices: Vec<usize> = steps.iter().map(|step| step.stage_index).collect();
        assert!(
            stage_indices
                .windows(2)
                .all(|window| window[0] <= window[1])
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
        for stage in &definition.stages[2].exercise_ids {
            assert_eq!(
                catalogue_entry(stage).unwrap().difficulty,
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
        let counts: [usize; 3] = [
            definition.stages[0].exercise_ids.len(),
            definition.stages[1].exercise_ids.len(),
            definition.stages[2].exercise_ids.len(),
        ];
        assert_eq!(counts.iter().sum::<usize>(), 40);
        for (index, difficulty) in [
            Difficulty::Beginner,
            Difficulty::Intermediate,
            Difficulty::Advanced,
        ]
        .iter()
        .enumerate()
        {
            for id in &definition.stages[index].exercise_ids {
                assert_eq!(catalogue_entry(id).unwrap().difficulty, *difficulty);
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
    fn missing_and_corrupt_records_are_handled_safely() {
        let exercise = "f03_singles_triplets";
        // An unscored (aborted) record contributes nothing.
        let mut unscored = record("aborted", exercise, 99.0);
        unscored.summary.score = None;
        assert_eq!(best_gold_stars(exercise, &[unscored.clone()]), 0);
        assert_eq!(
            step_status(&path_steps(FOUNDATIONS_ID).unwrap()[2], &[unscored]),
            StepStatus::Unattempted
        );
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
}
