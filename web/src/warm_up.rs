//! Player-history selection for the single-exercise warm-up.

use crate::{
    BuiltinRudiment, Difficulty, Favourites, SessionRecord, WarmUpSessionRecord, builtin_catalogue,
    learning_paths::{best_gold_stars, eligible_for_best, record_matches_builtin},
    parse_difficulty_label,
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

fn warm_up_level(difficulty: &str) -> u8 {
    parse_difficulty_label(difficulty).map(level).unwrap_or(0)
}

/// Only a scored attempt with at least two stars establishes ability above
/// beginner level. A warm-up result at or above the same 75-point two-star
/// boundary shows readiness for one level above the warm-up's own difficulty
/// ceiling. Favourites affect preference, never the ability ceiling.
///
/// The most recent completed ordinary exercise is always included in the next
/// plan when it fits the ability ceiling, so a new result visibly changes the
/// warm-up even when older familiar exercises have more lifetime plays.
/// Completed warm-ups contribute tempo and played material; they do not add
/// new material that has never been played or favourited.
pub fn plan(
    history: &[SessionRecord],
    warm_ups: &[WarmUpSessionRecord],
    favourites: &Favourites,
) -> WarmUpPlan {
    let catalogue = builtin_catalogue();
    let history_ability = catalogue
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
    let warm_up_ability = warm_ups
        .iter()
        .filter(|session| session.score >= 75.0)
        .map(|session| (warm_up_level(&session.difficulty) + 1).min(2))
        .max()
        .unwrap_or(0);
    let ability = history_ability.max(warm_up_ability);

    let mut eligible_sessions = history
        .iter()
        .filter(|session| eligible_for_best(session))
        .collect::<Vec<_>>();
    eligible_sessions.sort_by(|left, right| {
        right
            .ended_at
            .cmp(&left.ended_at)
            .then_with(|| right.id.cmp(&left.id))
    });
    let latest = eligible_sessions.iter().find_map(|session| {
        catalogue.iter().find(|entry| {
            suitable(entry)
                && entry.id != FOUNDATIONS[0]
                && level(entry.difficulty) <= ability
                && record_matches_builtin(session, entry)
        })
    });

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
                .count()
                + warm_ups
                    .iter()
                    .filter(|session| session.exercise_ids.iter().any(|id| id == &entry.id))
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
    if let Some(entry) = latest {
        chosen.push(entry);
    }
    for (entry, _) in ranked {
        if chosen.len() >= 3 {
            break;
        }
        if !chosen.iter().any(|selected| selected.id == entry.id) {
            chosen.push(entry);
        }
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
        0 => Difficulty::Beginner,
        1 => Difficulty::Intermediate,
        _ => Difficulty::Advanced,
    }
    .label()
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
        .chain(
            warm_ups
                .iter()
                .filter(|session| session.score >= 75.0 && session.bpm.is_finite())
                .map(|session| session.bpm.round().clamp(50.0, 90.0) as u32),
        )
        .collect::<Vec<_>>();
    tempos.sort_unstable();
    let bpm = tempos.get(tempos.len() / 2).copied().unwrap_or(60);
    WarmUpPlan {
        exercise_ids,
        bpm,
        difficulty,
    }
}

pub fn personalized_plan(
    history: &[SessionRecord],
    warm_ups: &[WarmUpSessionRecord],
    favourites: &Favourites,
) -> Option<WarmUpPlan> {
    let personalized = plan(history, warm_ups, favourites);
    (personalized != plan(&[], &[], &Favourites::default())).then_some(personalized)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::AppMode;
    use rudiment_core::{InputSource, SCORING_VERSION, SessionSummary};

    fn record_at(id: &str, exercise_id: &str, score: f64, ended_at: &str) -> SessionRecord {
        SessionRecord {
            id: id.into(),
            ended_at: ended_at.into(),
            exercise_id: exercise_id.into(),
            exercise_title: exercise_id.into(),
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
                ornament_expected: 0,
                ornament_detected: 0,
                scoring_version: SCORING_VERSION.into(),
                results: vec![],
            },
            observed: vec![],
            aggregates: None,
            schema_version: 1,
            mode: Some(AppMode::Performance),
        }
    }

    fn record(id: &str, score: f64) -> SessionRecord {
        record_at(id, id, score, "2026-12-13T12:00:00Z")
    }

    fn warm_up_record(
        id: &str,
        ended_at: &str,
        score: f64,
        bpm: f64,
        difficulty: &str,
        exercise_ids: &[&str],
    ) -> WarmUpSessionRecord {
        WarmUpSessionRecord {
            id: id.into(),
            ended_at: ended_at.into(),
            score,
            bpm,
            difficulty: difficulty.into(),
            exercise_ids: exercise_ids.iter().map(|id| (*id).into()).collect(),
        }
    }

    #[test]
    fn no_history_uses_foundational_pyramid() {
        assert_eq!(
            plan(&[], &[], &Favourites::default()).exercise_ids,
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
        assert_eq!(personalized_plan(&[], &[], &Favourites::default()), None);
    }

    #[test]
    fn favourites_can_personalize_a_plan_without_history() {
        let favourites = Favourites {
            builtin: vec!["f05_doubles_eighths".into()],
            personal: vec![],
        };
        assert!(
            personalized_plan(&[], &[], &favourites)
                .is_some_and(|plan| plan.exercise_ids.contains(&"f05_doubles_eighths".into()))
        );
    }

    #[test]
    fn history_changes_selection_without_exceeding_ability() {
        let beginner = plan(
            &[record("f05_doubles_eighths", 80.0)],
            &[],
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
            &[],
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
        let selected = plan(&[], &[], &favourites);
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
            &[],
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

    #[test]
    fn recent_completed_exercise_changes_the_next_warm_up() {
        let mut history = Vec::new();
        for index in 0..6 {
            history.push(record_at(
                &format!("old-eighths-{index}"),
                "f02_singles_eighths",
                85.0,
                "2026-01-01T00:00:00Z",
            ));
            history.push(record_at(
                &format!("old-sixteenths-{index}"),
                "f04_singles_sixteenths",
                85.0,
                "2026-01-02T00:00:00Z",
            ));
        }
        let before = plan(&history, &[], &Favourites::default());
        assert!(
            !before
                .exercise_ids
                .contains(&"f06_doubles_sixteenths".into())
        );
        history.push(record_at(
            "recent-doubles",
            "f06_doubles_sixteenths",
            85.0,
            "2026-12-28T00:00:00Z",
        ));
        let after = plan(&history, &[], &Favourites::default());
        assert!(
            after
                .exercise_ids
                .contains(&"f06_doubles_sixteenths".into())
        );
        assert_ne!(before.exercise_ids, after.exercise_ids);
    }

    #[test]
    fn history_that_cannot_change_the_plan_does_not_make_a_personalized_plan() {
        let history = [
            record("import-not-built-in", 60.0),
            record_at(
                "low-foundations",
                "f01_singles_quarters",
                60.0,
                "2026-12-13T12:00:00Z",
            ),
        ];
        assert_eq!(
            personalized_plan(&history, &[], &Favourites::default()),
            None
        );
    }

    #[test]
    fn completed_warm_up_results_feed_the_next_warm_up() {
        // A below-threshold Intermediate attempt cannot enter the warm-up yet.
        let history = [record("f06_doubles_sixteenths", 60.0)];
        let before = plan(&history, &[], &Favourites::default());
        assert!(
            !before
                .exercise_ids
                .contains(&"f06_doubles_sixteenths".into())
        );
        // A reachable Beginner warm-up at 82 credits the next level, so the
        // Intermediate attempt now fits the ceiling and the new tempo is used.
        let warm_ups = [warm_up_record(
            "warm-up-1",
            "2026-12-28T00:00:00Z",
            82.0,
            84.0,
            "Beginner",
            &["f01_singles_quarters", "f02_singles_eighths"],
        )];
        let personalized = personalized_plan(&history, &warm_ups, &Favourites::default())
            .expect("warm-up history changes the next plan");
        assert!(
            personalized
                .exercise_ids
                .contains(&"f06_doubles_sixteenths".into())
        );
        assert_eq!(personalized.bpm, 84);
        assert_eq!(personalized.difficulty, "Intermediate");
    }
    #[test]
    fn warm_up_only_history_adapts_tempo_without_claiming_new_material() {
        let warm_ups = [warm_up_record(
            "warm-up-1",
            "2026-12-28T00:00:00Z",
            82.0,
            84.0,
            "Beginner",
            &[
                "f01_singles_quarters",
                "f02_singles_eighths",
                "f04_singles_sixteenths",
                "f02_singles_eighths",
                "f01_singles_quarters",
            ],
        )];
        let personalized = personalized_plan(&[], &warm_ups, &Favourites::default())
            .expect("warm-up history makes the next warm-up personal");
        assert_eq!(personalized.bpm, 84);
        assert_eq!(
            personalized.exercise_ids,
            vec![
                "f01_singles_quarters",
                "f02_singles_eighths",
                "f04_singles_sixteenths",
                "f02_singles_eighths",
                "f01_singles_quarters"
            ]
        );
    }
}
