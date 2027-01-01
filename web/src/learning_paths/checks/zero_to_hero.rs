/// Golden stage boundaries of the flattened Zero to Hero playlist. Duplicated
/// on purpose: the snapshot must not read the production stage definitions it
/// is checking.
const ZERO_TO_HERO_STAGES: [(&str, usize); 11] = [
    ("pulse", 1),
    ("subdivisions", 13),
    ("rests-and-feet", 14),
    ("backbeat", 9),
    ("displacement-and-dynamics", 46),
    ("phrases-and-fills", 7),
    ("independent-systems", 9),
    ("contrasting-feels", 6),
    ("compound-time-and-swing", 7),
    ("comping-and-coordination", 4),
    ("integrated-performances", 3),
];

const ASSESSMENT_ONLY_PROBES: [&str; 4] = [
    "s01_pulse_omission_assessment",
    "g03_backbeat_ghost_control_assessment",
    "s04_eighth_displacement_assessment",
    "l04_independent_foot_transfer_assessment",
];

#[test]
fn zero_to_hero_is_first_and_a_plain_curated_playlist() {
    let paths = learning_paths();
    assert_eq!(paths.len(), 6);
    assert_eq!(paths[0].id, STAGE_JOURNEY_ID);
    let definition = path(STAGE_JOURNEY_ID).expect("Zero to Hero path exists");
    assert_eq!(definition.title, "Zero to Hero");
    assert_eq!(definition.view.selection.source, PoolSource::Curated);
    assert_eq!(definition.view.ordering, OrderingRule::Curated);
    assert_eq!(
        definition.view.curated_order.as_slice(),
        zero_to_hero::ZERO_TO_HERO_ORDER
    );
    assert_eq!(definition.view.pins.len(), 0);
    assert_eq!(definition.view.excludes.len(), 0);
    validate_pathway(definition).expect("Zero to Hero view is valid");
}

#[test]
fn zero_to_hero_ids_resolve_without_repeats_and_keep_stage_headings() {
    let steps = path_steps(STAGE_JOURNEY_ID).expect("Zero to Hero resolves");
    let resolved: Vec<&str> = steps.iter().map(|step| step.exercise_id).collect();
    assert_eq!(resolved, zero_to_hero::ZERO_TO_HERO_ORDER);
    assert_eq!(steps.len(), 119);
    let unique: std::collections::HashSet<&str> = resolved.iter().copied().collect();
    assert_eq!(unique.len(), resolved.len(), "no repeated exercise IDs");
    for id in &resolved {
        assert!(catalogue_entry(id).is_some(), "missing catalogue id {id}");
    }

    let mut grouped: Vec<(&str, usize)> = Vec::new();
    for step in &steps {
        match grouped.last_mut() {
            Some((stage_id, count)) if *stage_id == step.stage_id => *count += 1,
            _ => grouped.push((step.stage_id.as_str(), 1)),
        }
    }
    assert_eq!(grouped, ZERO_TO_HERO_STAGES);
    let total: usize = ZERO_TO_HERO_STAGES.iter().map(|(_, count)| count).sum();
    assert_eq!(total, resolved.len(), "take-counts sum to order length");

    let definition = path(STAGE_JOURNEY_ID).unwrap();
    let titles: Vec<&str> = definition.stages.iter().map(|stage| stage.title).collect();
    assert_eq!(
        &titles[..],
        [
            "Pulse",
            "Subdivisions",
            "Rests and feet",
            "Backbeat",
            "Displacement and dynamics",
            "Phrases and fills",
            "Independent systems",
            "Contrasting feels and orchestration",
            "Compound time and swing",
            "Comping and coordination",
            "Integrated performances",
        ]
    );
    for probe in ASSESSMENT_ONLY_PROBES {
        assert!(!resolved.contains(&probe), "{probe} stays out of Zero to Hero");
        assert!(crate::catalogue::is_assessment_only(catalogue_entry(probe).unwrap()));
    }
}

#[test]
fn zero_to_hero_progress_and_continue_match_foundations_behaviour() {
    let steps = path_steps(STAGE_JOURNEY_ID).unwrap();
    assert_eq!(
        next_recommended_step(STAGE_JOURNEY_ID, &[]).map(|step| step.position),
        Some(0)
    );
    let history: Vec<SessionRecord> = steps[..5]
        .iter()
        .enumerate()
        .map(|(index, step)| record(&format!("z{index}"), step.exercise_id, 99.0))
        .collect();
    let progress = path_progress(STAGE_JOURNEY_ID, &history).unwrap();
    assert_eq!(progress.completed_steps, 5);
    assert_eq!(progress.total_steps, 118);
    assert_eq!(progress.percent, 100.0 * 5.0 / 118.0);
    assert_eq!(
        next_recommended_step(STAGE_JOURNEY_ID, &history)
            .expect("next step remains")
            .exercise_id,
        steps[5].exercise_id
    );
    assert!(!path_complete(STAGE_JOURNEY_ID, &history));

    // Completing an exercise once counts in Zero to Hero and every pathway
    // that shares it, exactly as the other curated playlists do.
    let shared = "pas01_single_stroke_roll";
    let shared_history = vec![record("shared", shared, 99.0)];
    let zero_step = steps
        .iter()
        .find(|step| step.exercise_id == shared)
        .unwrap();
    assert_eq!(
        step_status(zero_step, &shared_history),
        StepStatus::Completed
    );
    let pas_step = path_steps(PAS_ID)
        .unwrap()
        .into_iter()
        .find(|step| step.exercise_id == shared)
        .unwrap();
    assert_eq!(
        step_status(&pas_step, &shared_history),
        StepStatus::Completed
    );

    // Every step complete means no further recommendation and path complete.
    let all_history: Vec<SessionRecord> = steps
        .iter()
        .enumerate()
        .map(|(index, step)| record(&format!("all{index}"), step.exercise_id, 99.0))
        .collect();
    assert!(next_recommended_step(STAGE_JOURNEY_ID, &all_history).is_none());
    assert!(path_complete(STAGE_JOURNEY_ID, &all_history));
}
