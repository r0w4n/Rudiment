use crate::{
    Favourites, SessionRecord, learning_paths,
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
    favourites: &Favourites,
    path_id: &str,
) -> StartupSession {
    if let Some(plan) = warm_up::personalized_plan(history, favourites) {
        return StartupSession::WarmUp(plan);
    }
    if let Some(step) = learning_paths::next_recommended_step(path_id, history) {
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
            select(&[], &favourites, "foundations"),
            StartupSession::WarmUp(_)
        ));
    }

    #[test]
    fn selects_the_next_path_step_when_warm_up_is_not_personalized() {
        assert_eq!(
            select(&[], &Favourites::default(), "foundations"),
            StartupSession::LearningPath {
                path_id: "foundations",
                exercise_id: "f01_singles_quarters",
            }
        );
    }

    #[test]
    fn keeps_the_existing_default_when_neither_fallback_resolves() {
        assert_eq!(
            select(&[], &Favourites::default(), "unknown-path"),
            StartupSession::ExistingDefault
        );
    }
}
