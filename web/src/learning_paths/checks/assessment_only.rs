#[test]
fn assessment_only_probes_cannot_enter_curated_teaching_routes() {
    let assessment_fixture = curated_fixture(
        "fixture-assessment",
        &["s04_eighth_displacement_assessment"],
    );
    let errors = validate_pathway(&assessment_fixture)
        .expect_err("assessment-only curated entry rejected");
    assert!(errors.contains(&PathwayError::AssessmentOnlyCuratedExercise {
        path_id: "fixture-assessment",
        exercise_id: "s04_eighth_displacement_assessment",
    }));
    assert!(
        view_entries_in(&assessment_fixture.view, builtin_catalogue()).is_empty(),
        "assessment-only entries stay out of resolved views"
    );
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
