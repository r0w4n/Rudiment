use crate::{
    Favourites, SessionRecord, WarmUpSessionRecord, learning_paths,
    warm_up::{self, WarmUpPlan},
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum StartupSession {
    WarmUp(WarmUpPlan),
    LearningPath {
        path_id: &'static str,
        exercise_id: &'static str,
    },
    ExistingDefault,
}

pub(super) fn select(
    history: &[SessionRecord],
    warm_ups: &[WarmUpSessionRecord],
    favourites: &Favourites,
    path_id: Option<&str>,
) -> StartupSession {
    if let Some(plan) = warm_up::personalized_plan(history, warm_ups, favourites) {
        return StartupSession::WarmUp(plan);
    }
    if let Some(path_id) = path_id
        && let Some(step) = learning_paths::next_recommended_step(path_id, history)
    {
        return StartupSession::LearningPath {
            path_id: step.path_id,
            exercise_id: step.exercise_id,
        };
    }
    StartupSession::ExistingDefault
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selects_personalized_warm_up_when_available() {
        let favourites = Favourites {
            builtin: vec!["f05_doubles_eighths".into()],
            personal: vec![],
        };
        assert!(matches!(
            select(&[], &[], &favourites, Some("foundations")),
            StartupSession::WarmUp(_)
        ));
    }

    #[test]
    fn selects_personalized_warm_up_from_warm_up_history() {
        let warm_ups = [WarmUpSessionRecord {
            id: "warm-up-1".into(),
            ended_at: "2026-12-28T00:00:00Z".into(),
            score: 82.0,
            bpm: 72.0,
            difficulty: "Beginner".into(),
            exercise_ids: vec!["f01_singles_quarters".into()],
        }];
        assert!(matches!(
            select(&[], &warm_ups, &Favourites::default(), Some("foundations")),
            StartupSession::WarmUp(_)
        ));
    }

    #[test]
    fn selects_the_next_step_of_a_saved_path_when_warm_up_is_not_personalized() {
        assert_eq!(
            select(&[], &[], &Favourites::default(), Some("foundations")),
            StartupSession::LearningPath {
                path_id: "foundations",
                exercise_id: "f01_singles_quarters",
            }
        );
    }

    #[test]
    fn keeps_the_existing_default_when_no_path_is_selected() {
        assert_eq!(
            select(&[], &[], &Favourites::default(), None),
            StartupSession::ExistingDefault
        );
    }

    #[test]
    fn keeps_the_existing_default_when_the_selected_path_has_no_step() {
        assert_eq!(
            select(&[], &[], &Favourites::default(), Some("unknown-path")),
            StartupSession::ExistingDefault
        );
    }
}
