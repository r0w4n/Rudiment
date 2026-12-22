#[test]
fn foundations_view_preserves_the_legacy_stage_membership_and_order() {
    let steps = path_steps(FOUNDATIONS_ID).expect("steps resolve");
    let resolved: Vec<&str> = steps.iter().map(|step| step.exercise_id).collect();
    assert_eq!(resolved, LEGACY_FOUNDATIONS_ORDER);
    // Golden stage boundaries: 14, 13, 3.
    let indices: Vec<usize> = steps.iter().map(|step| step.stage_index).collect();
    assert!(indices.windows(2).all(|window| window[0] <= window[1]));
    assert_eq!(indices.iter().filter(|index| **index == 0).count(), 14);
    assert_eq!(indices.iter().filter(|index| **index == 1).count(), 13);
    assert_eq!(indices.iter().filter(|index| **index == 2).count(), 3);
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
    for step in steps.iter().filter(|step| step.stage_index == 2) {
        assert_eq!(
            catalogue_entry(step.exercise_id).unwrap().difficulty,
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
