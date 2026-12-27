//! Player-history selection for the single-exercise warm-up.

use crate::{
    BuiltinRudiment, Difficulty, Favourites, SessionRecord, builtin_catalogue,
    learning_paths::{best_gold_stars, eligible_for_best, record_matches_builtin},
};

const FOUNDATIONS: [&str; 3] = [
    "f01_singles_quarters",
    "f02_singles_eighths",
    "f04_singles_sixteenths",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WarmUpPlan {
    pub exercise_ids: Vec<String>,
    pub bpm: u32,
    /// Hardest level in the assembled plan, recorded with each completed
    /// session so later comparisons can tell when the material changed.
    pub difficulty: String,
}

fn level(difficulty: Difficulty) -> u8 {
    match difficulty {
        Difficulty::Beginner => 0,
        Difficulty::Intermediate => 1,
        Difficulty::Advanced => 2,
    }
}

fn suitable(entry: &BuiltinRudiment) -> bool {
    entry.meter == "4/4" && entry.bars >= 2 && entry.note_count > 0
}

/// Only a scored attempt with at least two stars establishes ability above
/// beginner level. Favourites affect preference, never the ability ceiling.
pub fn plan(history: &[SessionRecord], favourites: &Favourites) -> WarmUpPlan {
    let catalogue = builtin_catalogue();
    let ability = catalogue
        .iter()
        .filter(|entry| suitable(entry))
        .filter(|entry| {
            history.iter().any(|session| {
                eligible_for_best(session)
                    && record_matches_builtin(session, entry)
                    && session.stars() >= 2
            })
        })
        .map(|entry| level(entry.difficulty))
        .max()
        .unwrap_or(0);

    let mut ranked = catalogue
        .iter()
        .filter(|entry| {
            suitable(entry) && entry.id != FOUNDATIONS[0] && level(entry.difficulty) <= ability
        })
        .filter_map(|entry| {
            let played = history
                .iter()
                .filter(|session| {
                    eligible_for_best(session) && record_matches_builtin(session, entry)
                })
                .count();
            let favourite = favourites.builtin.contains(&entry.id);
            (played > 0 || favourite).then_some((
                entry,
                played * 4
                    + usize::from(favourite) * 6
                    + usize::from(best_gold_stars(&entry.id, history)) * 2,
            ))
        })
        .collect::<Vec<_>>();
    ranked.sort_by(|(left, left_score), (right, right_score)| {
        right_score
            .cmp(left_score)
            .then_with(|| left.id.cmp(&right.id))
    });

    let mut chosen = vec![
        catalogue
            .iter()
            .find(|entry| entry.id == FOUNDATIONS[0])
            .expect("foundation exercise exists"),
    ];
    for (entry, _) in ranked.into_iter().take(2) {
        chosen.push(entry);
    }
    for id in FOUNDATIONS.iter().skip(1) {
        if chosen.len() >= 3 {
            break;
        }
        let entry = catalogue
            .iter()
            .find(|entry| entry.id == *id)
            .expect("foundation exercise exists");
        if !chosen.iter().any(|selected| selected.id == entry.id) {
            chosen.push(entry);
        }
    }
    chosen.sort_by_key(|entry| {
        (
            level(entry.difficulty),
            entry.note_count as u64 * 100 / u64::from(entry.bars),
            entry.id.as_str(),
        )
    });
    let difficulty = match chosen
        .iter()
        .map(|entry| level(entry.difficulty))
        .max()
        .unwrap_or(0)
    {
        0 => "Beginner",
        1 => "Intermediate",
        _ => "Advanced",
    }
    .to_string();
    let mut exercise_ids = chosen
        .iter()
        .map(|entry| entry.id.clone())
        .collect::<Vec<_>>();
    exercise_ids.extend(chosen.iter().rev().skip(1).map(|entry| entry.id.clone()));

    let mut tempos = history
        .iter()
        .filter(|session| {
            eligible_for_best(session) && session.stars() >= 2 && session.bpm.is_finite()
        })
        .map(|session| session.bpm.round().clamp(50.0, 90.0) as u32)
        .collect::<Vec<_>>();
    tempos.sort_unstable();
    let bpm = tempos.get(tempos.len() / 2).copied().unwrap_or(60);
    WarmUpPlan {
        exercise_ids,
        bpm,
        difficulty,
    }
}

pub fn personalized_plan(history: &[SessionRecord], favourites: &Favourites) -> Option<WarmUpPlan> {
    let personalized = plan(history, favourites);
    (personalized != plan(&[], &Favourites::default())).then_some(personalized)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::AppMode;
    use rudiment_core::{InputSource, SCORING_VERSION, SessionSummary};

    fn record(id: &str, score: f64) -> SessionRecord {
        SessionRecord {
            id: id.into(),
            ended_at: "2026-12-13T12:00:00Z".into(),
            exercise_id: id.into(),
            exercise_title: id.into(),
            exercise_hash: String::new(),
            bpm: 72.0,
            input_mode: InputSource::Demo,
            scoring_version: SCORING_VERSION.into(),
            tolerance_ms: 80.0,
            latency_ms: 0.0,
            summary: SessionSummary {
                score: Some(score),
                matched: 16,
                expected: 16,
                missed: 0,
                extras: 0,
                wrong_instrument: 0,
                mean_abs_error_ms: None,
                signed_mean_error_ms: None,
                timing_consistency_ms: None,
                scoring_version: SCORING_VERSION.into(),
                results: vec![],
            },
            observed: vec![],
            aggregates: None,
            schema_version: 1,
            mode: AppMode::Performance,
        }
    }

    #[test]
    fn no_history_uses_foundational_pyramid() {
        assert_eq!(
            plan(&[], &Favourites::default()).exercise_ids,
            vec![
                "f01_singles_quarters",
                "f02_singles_eighths",
                "f04_singles_sixteenths",
                "f02_singles_eighths",
                "f01_singles_quarters"
            ]
        );
    }

    #[test]
    fn no_player_data_does_not_make_a_personalized_plan() {
        assert_eq!(personalized_plan(&[], &Favourites::default()), None);
    }

    #[test]
    fn favourites_can_personalize_a_plan_without_history() {
        let favourites = Favourites {
            builtin: vec!["f05_doubles_eighths".into()],
            personal: vec![],
        };
        assert!(
            personalized_plan(&[], &favourites)
                .is_some_and(|plan| plan.exercise_ids.contains(&"f05_doubles_eighths".into()))
        );
    }

    #[test]
    fn history_changes_selection_without_exceeding_ability() {
        let beginner = plan(
            &[record("f05_doubles_eighths", 80.0)],
            &Favourites::default(),
        );
        assert!(
            beginner
                .exercise_ids
                .contains(&"f05_doubles_eighths".into())
        );
        assert!(
            !beginner
                .exercise_ids
                .contains(&"f06_doubles_sixteenths".into())
        );
        let intermediate = plan(
            &[record("f06_doubles_sixteenths", 80.0)],
            &Favourites::default(),
        );
        assert!(
            intermediate
                .exercise_ids
                .contains(&"f06_doubles_sixteenths".into())
        );
        assert_ne!(beginner.exercise_ids, intermediate.exercise_ids);
        assert_eq!(intermediate.bpm, 72);
    }

    #[test]
    fn favourite_cannot_raise_ability_ceiling() {
        let favourites = Favourites {
            builtin: vec!["f06_doubles_sixteenths".into()],
            personal: vec![],
        };
        let selected = plan(&[], &favourites);
        assert!(
            !selected
                .exercise_ids
                .contains(&"f06_doubles_sixteenths".into())
        );
    }

    #[test]
    fn completed_material_outweighs_equally_frequent_attempts() {
        let selected = plan(
            &[
                record("f02_singles_eighths", 60.0),
                record("f04_singles_sixteenths", 95.0),
                record("f05_doubles_eighths", 80.0),
            ],
            &Favourites::default(),
        );
        assert!(
            selected
                .exercise_ids
                .contains(&"f04_singles_sixteenths".into())
        );
        assert!(
            selected
                .exercise_ids
                .contains(&"f05_doubles_eighths".into())
        );
        assert!(
            !selected
                .exercise_ids
                .contains(&"f02_singles_eighths".into())
        );
    }
}
