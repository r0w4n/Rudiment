#[test]
fn limb_independence_view_is_tagged_pool_content_with_six_content_stages() {
    let definition = path(LIMB_INDEPENDENCE_ID).expect("limb-independence path exists");
    validate_pathway(definition).expect("committed limb-independence view is valid");
    assert_eq!(definition.stages.len(), 7);
    let steps = path_steps(LIMB_INDEPENDENCE_ID).expect("steps resolve");
    assert!(!steps.is_empty());

    // Pool membership, not a private list: every step carries the primary
    // tag and the canonical metadata/difficulty vector the pathway reads.
    for step in &steps {
        let entry = catalogue_entry(step.exercise_id).expect("catalogued");
        rudiment_core::metadata::validate_exercise(&entry.metadata)
            .expect("delivered exercise metadata is valid");
        assert!(
            entry
                .metadata
                .skill_weight(SkillTag::LimbIndependence)
                .is_some_and(|weight| weight >= 20),
            "{} is not limb-independence tagged",
            step.exercise_id
        );
        assert!(!entry.metadata.skill_tags.is_empty());
        assert!(entry.metadata.difficulty.is_some());
        let tempo = entry.metadata.tempo_benchmarks;
        assert!(tempo.foundation > 0);
        assert!(tempo.foundation <= tempo.gig_ready);
        assert!(tempo.gig_ready <= tempo.stretch);
        assert!(entry.pas_number.is_none());
    }

    // Stage one is the single-hand reader over a quarter anchor; stage two is
    // the on-beat, simultaneous ostinato; stage three moves the reading line.
    let by_stage = |index: usize| -> Vec<&PathStep> {
        steps
            .iter()
            .filter(|step| step.stage_index == index)
            .collect()
    };
    let ostinato = by_stage(1);
    let reading = by_stage(2);
    assert!(!ostinato.is_empty());
    assert!(!reading.is_empty());
    for step in &ostinato {
        let features = &catalogue_entry(step.exercise_id)
            .unwrap()
            .metadata
            .difficulty
            .as_ref()
            .unwrap()
            .features;
        assert!(features.offbeat_onset_share <= 0.4, "{}", step.exercise_id);
        assert!(
            features.simultaneous_hit_share >= 0.5,
            "{}",
            step.exercise_id
        );
        assert!(features.limb_count <= 3, "{}", step.exercise_id);
    }
    for step in &reading {
        let features = &catalogue_entry(step.exercise_id)
            .unwrap()
            .metadata
            .difficulty
            .as_ref()
            .unwrap()
            .features;
        assert!(features.offbeat_onset_share >= 0.5, "{}", step.exercise_id);
        assert!(
            features.simultaneous_hit_share >= 0.3,
            "{}",
            step.exercise_id
        );
        assert!(features.limb_count <= 3, "{}", step.exercise_id);
    }

    // Stage four spreads the offbeat line over three alternating limbs.
    let third = by_stage(3);
    assert!(!third.is_empty());
    for step in &third {
        let features = &catalogue_entry(step.exercise_id)
            .unwrap()
            .metadata
            .difficulty
            .as_ref()
            .unwrap()
            .features;
        assert!(features.offbeat_onset_share >= 0.4, "{}", step.exercise_id);
        assert!(
            features.simultaneous_hit_share <= 0.3,
            "{}",
            step.exercise_id
        );
        assert_eq!(features.limb_count, 3, "{}", step.exercise_id);
    }

    // Stage five is the sustained three-limb coordination pyramids: deeper
    // subdivision and a stronger ostinato anchor than the warm-ups, still
    // without a fourth limb.
    let pyramid = by_stage(4);
    assert!(!pyramid.is_empty());
    for step in &pyramid {
        let features = &catalogue_entry(step.exercise_id)
            .unwrap()
            .metadata
            .difficulty
            .as_ref()
            .unwrap()
            .features;
        assert!(features.subdivision_depth >= 4, "{}", step.exercise_id);
        assert_eq!(features.limb_count, 3, "{}", step.exercise_id);
        assert!(features.ostinato_load >= 0.9, "{}", step.exercise_id);
    }

    // Stages six and seven add the pedal fourth limb. Stage six still
    // strikes together often; stage seven is the displaced advanced ostinato.
    let pedal = by_stage(5);
    let advanced = by_stage(6);
    assert!(!pedal.is_empty());
    assert!(!advanced.is_empty());
    for step in &pedal {
        let entry = catalogue_entry(step.exercise_id).unwrap();
        let features = &entry.metadata.difficulty.as_ref().unwrap().features;
        assert!(features.limb_count >= 4, "{}", step.exercise_id);
        assert!(features.independent_patterns >= 4, "{}", step.exercise_id);
        assert!(
            features.simultaneous_hit_share >= 0.5,
            "{}",
            step.exercise_id
        );
        assert!(
            entry
                .metadata
                .equipment
                .required
                .contains(&Equipment::HiHatPedal),
            "{} must gate on pool equipment metadata",
            step.exercise_id
        );
    }
    for step in &advanced {
        let entry = catalogue_entry(step.exercise_id).unwrap();
        let features = &entry.metadata.difficulty.as_ref().unwrap().features;
        assert!(features.limb_count >= 4, "{}", step.exercise_id);
        assert!(features.independent_patterns >= 4, "{}", step.exercise_id);
        assert!(features.ostinato_load >= 0.9, "{}", step.exercise_id);
        assert!(
            features.displaced_accent_share >= 0.5,
            "{}",
            step.exercise_id
        );
        assert!(
            entry
                .metadata
                .equipment
                .required
                .contains(&Equipment::HiHatPedal),
            "{} must gate on pool equipment metadata",
            step.exercise_id
        );
    }

    // Independent-pattern count rises from the alternating three-limb stage
    // to the pedal four-limb stages, and the two pedal stages deliberately
    // contrast a simultaneous-heavy coordination drill with an
    // alternating-heavy displaced ostinato.
    let independent = |stage: &[&PathStep]| -> Vec<u8> {
        stage
            .iter()
            .map(|step| {
                catalogue_entry(step.exercise_id)
                    .unwrap()
                    .metadata
                    .difficulty
                    .as_ref()
                    .unwrap()
                    .features
                    .independent_patterns
            })
            .collect()
    };
    let third_patterns = independent(&third);
    let pedal_patterns = independent(&pedal);
    assert!(
        pedal_patterns.iter().min() > third_patterns.iter().max(),
        "independent-pattern count must increase from stage 3 to 5: \
             {third_patterns:?} -> {pedal_patterns:?}"
    );
    let simultaneous = |stage: &[&PathStep]| -> Vec<f64> {
        stage
            .iter()
            .map(|step| {
                catalogue_entry(step.exercise_id)
                    .unwrap()
                    .metadata
                    .difficulty
                    .as_ref()
                    .unwrap()
                    .features
                    .simultaneous_hit_share
            })
            .collect()
    };
    assert!(simultaneous(&pedal).iter().any(|share| *share >= 0.5));
    assert!(simultaneous(&advanced).iter().any(|share| *share <= 0.3));

    // Ostinato and reading-line structure are recorded separately instead
    // of collapsing into one coordination value.
    let anchor = catalogue_entry(ostinato[0].exercise_id)
        .unwrap()
        .metadata
        .difficulty
        .as_ref()
        .unwrap()
        .features
        .clone();
    assert!(anchor.ostinato_load > 0.0);
    assert!(
        reading.iter().any(|step| {
            catalogue_entry(step.exercise_id)
                .unwrap()
                .metadata
                .difficulty
                .as_ref()
                .unwrap()
                .features
                .reading_line_load
                > 0.0
        }),
        "the reading stage must carry reading-line load"
    );
}

#[test]
fn both_two_limb_reading_entries_resolve_once_in_order_before_the_pyramids() {
    let steps = path_steps(LIMB_INDEPENDENCE_ID).expect("limb-independence steps");
    let family: Vec<&PathStep> = steps
        .iter()
        .filter(|step| step.exercise_id.starts_with("l01_two_limb_reading"))
        .collect();
    assert_eq!(
        family
            .iter()
            .map(|step| step.exercise_id)
            .collect::<Vec<_>>(),
        ["l01_two_limb_reading", "l01_two_limb_reading_offbeat"],
        "the two teaching entries resolve once each, A then B"
    );
    // A is the single-reader entry; B joins the ostinato stage with isolated
    // offbeats. Both precede the coordination-pyramid stage.
    assert_eq!(family[0].stage_index, 0);
    assert_eq!(family[1].stage_index, 1);
    let pyramid = steps
        .iter()
        .position(|step| step.stage_id == "limb-independence-pyramid")
        .expect("the pyramid stage has steps");
    assert!(family[1].position < pyramid);
    // The real selector really selects them, rather than a private list.
    let definition = path(LIMB_INDEPENDENCE_ID).expect("definition");
    let mut selected: Vec<&str> = view_entries(&definition.view)
        .iter()
        .map(|entry| entry.id.as_str())
        .filter(|id| id.starts_with("l01_two_limb_reading"))
        .collect();
    selected.sort();
    assert_eq!(
        selected,
        ["l01_two_limb_reading", "l01_two_limb_reading_offbeat"]
    );
}

#[test]
fn both_foot_reading_entries_resolve_once_in_order_after_the_l01_sources() {
    let steps = path_steps(LIMB_INDEPENDENCE_ID).expect("limb-independence steps");
    let family: Vec<&PathStep> = steps
        .iter()
        .filter(|step| step.exercise_id.starts_with("l02_two_limb_foot_reading"))
        .collect();
    assert_eq!(
        family
            .iter()
            .map(|step| step.exercise_id)
            .collect::<Vec<_>>(),
        [
            "l02_two_limb_foot_reading",
            "l02_two_limb_foot_reading_offbeat"
        ],
        "the two foot-reading transfer entries resolve once each, A then B"
    );
    // The transfer keeps the L01 stage shape: A joins the single-reader stage,
    // B joins the ostinato stage with the two isolated offbeats.
    assert_eq!(family[0].stage_index, 0);
    assert_eq!(family[1].stage_index, 1);
    let position = |id: &str| {
        steps
            .iter()
            .position(|step| step.exercise_id == id)
            .unwrap_or_else(|| panic!("{id} is a step"))
    };
    assert!(
        position("l02_two_limb_foot_reading") > position("l01_two_limb_reading"),
        "foot reading A follows its hand-reading source"
    );
    assert!(
        position("l02_two_limb_foot_reading_offbeat")
            > position("l01_two_limb_reading_offbeat"),
        "foot reading B follows its hand-reading source"
    );
    // The real selector really selects them, rather than a private list.
    let definition = path(LIMB_INDEPENDENCE_ID).expect("definition");
    let mut selected: Vec<&str> = view_entries(&definition.view)
        .iter()
        .map(|entry| entry.id.as_str())
        .filter(|id| id.starts_with("l02_two_limb_foot_reading"))
        .collect();
    selected.sort();
    assert_eq!(
        selected,
        [
            "l02_two_limb_foot_reading",
            "l02_two_limb_foot_reading_offbeat"
        ]
    );
}

#[test]
fn foot_reading_equipment_keeps_the_reading_foot() {
    for id in [
        "l02_two_limb_foot_reading",
        "l02_two_limb_foot_reading_offbeat",
    ] {
        let profile = &catalogue_entry(id).expect("catalogued").metadata.equipment;
        for required in [
            Equipment::BassDrum,
            Equipment::BassDrumPedal,
            Equipment::SnareDrum,
        ] {
            assert!(
                profile.required.contains(&required),
                "{id} does not require {required:?}"
            );
        }
        // A hands-only pad is not foot-reading equipment: the fallback must
        // keep a foot surface, so pad-only availability is rejected.
        assert!(
            !equipment_satisfied(profile, &[Equipment::PracticePad]),
            "{id} must not award foot-reading evidence for a hands-only fallback"
        );
        assert!(equipment_satisfied(
            profile,
            &[Equipment::PracticePad, Equipment::HiHatPedal]
        ));
        let fallback = equipment_fallback(
            profile,
            &[Equipment::PracticePad, Equipment::HiHatPedal],
        )
        .expect("documented fallback");
        assert!(fallback.equipment.contains(&Equipment::HiHatPedal));
    }
}

#[test]
fn limb_independence_later_stages_are_ordered_or_pinned() {
    let definition = path(LIMB_INDEPENDENCE_ID).expect("limb-independence path exists");
    let steps = steps_of(definition);
    let stage_mean = |index: usize| -> f64 {
        let scores: Vec<f64> = steps
            .iter()
            .filter(|step| step.stage_index == index)
            .filter_map(|step| {
                let profile = catalogue_entry(step.exercise_id)?
                    .metadata
                    .difficulty
                    .as_ref()?;
                Some(f64::from(
                    profile.composite(SkillTag::LimbIndependence).score,
                ))
            })
            .collect();
        assert!(!scores.is_empty(), "stage {index} has no scored steps");
        scores.iter().sum::<f64>() / scores.len() as f64
    };
    let mut earlier_max = stage_mean(0);
    for index in 1..definition.stages.len() {
        let stage = &definition.stages[index];
        let mean = stage_mean(index);
        assert!(
            mean > earlier_max || stage.focus_exception.is_some(),
            "{} composite {mean} does not exceed the earlier stages' {earlier_max}",
            stage.id
        );
        earlier_max = earlier_max.max(mean);
    }
    assert!(
        stage_mean(5) > stage_mean(4),
        "the pedal coordination stage must outrank the three-limb pyramid"
    );
    assert!(
        stage_mean(6) > stage_mean(4),
        "the advanced ostinato must outrank the three-limb pyramid"
    );
}

#[test]
fn limb_independence_pedal_stages_gate_on_pool_metadata_with_non_pedal_fallback() {
    let steps = path_steps(LIMB_INDEPENDENCE_ID).expect("limb-independence steps");
    let pedal_steps: Vec<&PathStep> = steps.iter().filter(|step| step.stage_index >= 5).collect();
    assert!(!pedal_steps.is_empty());

    for step in &pedal_steps {
        let entry = catalogue_entry(step.exercise_id).expect("catalogued");
        let profile = &entry.metadata.equipment;
        // The pedal requirement is canonical pool metadata, not a
        // pathway-local flag.
        assert!(
            profile.required.contains(&Equipment::HiHatPedal),
            "{} does not require a hi-hat pedal",
            step.exercise_id
        );
        // A learner without a pedal can still be offered the exercise
        // through its documented practice-pad fallback...
        assert!(equipment_satisfied(profile, &[Equipment::PracticePad]));
        let fallback = equipment_fallback(profile, &[Equipment::PracticePad])
            .expect("practice-pad fallback is available");
        assert!(fallback.equipment.contains(&Equipment::PracticePad));
        // ...but not with no equipment at all, and no fallback is reported
        // when the real setup is present.
        assert!(!equipment_satisfied(profile, &[]));
        assert!(equipment_fallback(profile, &[]).is_none());
        let full_setup: Vec<Equipment> = profile
            .required
            .iter()
            .copied()
            .chain([Equipment::PracticePad])
            .collect();
        assert!(equipment_satisfied(profile, &full_setup));
        assert!(equipment_fallback(profile, &full_setup).is_none());
    }

    // The fallback is applied through the pathway's view resolution: with
    // only a practice pad the pedal stages remain selected, and with no
    // equipment the path resolves to nothing.
    let with_pad = path_steps_with_equipment(LIMB_INDEPENDENCE_ID, &[Equipment::PracticePad])
        .expect("equipped steps");
    for step in &pedal_steps {
        assert!(
            with_pad
                .iter()
                .any(|candidate| candidate.exercise_id == step.exercise_id),
            "{} dropped despite its non-pedal fallback",
            step.exercise_id
        );
    }
    assert!(
        path_steps_with_equipment(LIMB_INDEPENDENCE_ID, &[])
            .expect("equipped steps")
            .is_empty(),
        "no exercise is playable with no equipment"
    );
}

#[test]
fn limb_independence_reuses_foundations_exercises_with_shared_mastery() {
    // One plain ostinato drill and the pedal four-limb capstone: mastery is
    // stored once per exercise, so it counts in every pathway that reuses it.
    for exercise in [
        "f07_singles_kick_quarters",
        "w08_advanced_coordination_pyramid",
    ] {
        assert!(
            path_steps(FOUNDATIONS_ID)
                .expect("foundations steps")
                .iter()
                .any(|foundation| foundation.exercise_id == exercise),
            "{exercise} is not reused from Foundations"
        );
        let history = vec![record("done", exercise, 99.0)];
        for path_id in [FOUNDATIONS_ID, LIMB_INDEPENDENCE_ID] {
            let step = path_steps(path_id)
                .expect("steps")
                .into_iter()
                .find(|step| step.exercise_id == exercise)
                .expect("exercise is a step in both paths");
            assert_eq!(step_status(&step, &history), StepStatus::Completed);
        }
    }
}

#[test]
fn both_three_limb_system_entries_resolve_once_in_order_before_the_pyramids() {
    let steps = path_steps(LIMB_INDEPENDENCE_ID).expect("limb-independence steps");
    let family: Vec<&PathStep> = steps
        .iter()
        .filter(|step| step.exercise_id.starts_with("l03_three_limb_system"))
        .collect();
    let mut resolved: Vec<&str> = family.iter().map(|step| step.exercise_id).collect();
    resolved.sort();
    assert_eq!(
        resolved,
        ["l03_three_limb_system", "l03_three_limb_system_offbeat"],
        "the two three-limb teaching entries resolve once each"
    );
    // Both are preparatory three-limb systems: they join the on-beat ostinato
    // stage, not a Groove entry. Stage membership is decided by each entry's
    // own features, so it stays valid whether the L02 transfer is present or
    // absent. The composite orders the offbeat variant first because its
    // simultaneous-hit share is lower, the documented limitation of this
    // heuristic; the pair is still a single A-then-B family in the catalogue.
    for step in &family {
        assert_eq!(step.stage_id, "limb-independence-ostinato");
    }
    let position = |id: &str| {
        steps
            .iter()
            .position(|step| step.exercise_id == id)
            .unwrap_or_else(|| panic!("{id} is a step"))
    };
    assert!(
        position("l03_three_limb_system") > position("l01_two_limb_reading_offbeat"),
        "the three-limb system follows its two-limb source"
    );
    assert!(
        position("l03_three_limb_system_offbeat") < position("l03_three_limb_system"),
        "the composite places the offbeat variant before A"
    );
    assert!(
        family
            .iter()
            .map(|step| step.exercise_id)
            .collect::<Vec<_>>()
            .windows(2)
            .all(|pair| pair[0] != pair[1]),
        "no entry resolves twice"
    );
    let pyramid = steps
        .iter()
        .position(|step| step.stage_id == "limb-independence-pyramid")
        .expect("the pyramid stage has steps");
    assert!(position("l03_three_limb_system_offbeat") < pyramid);
    // The real selector really selects them, rather than a private list.
    let definition = path(LIMB_INDEPENDENCE_ID).expect("definition");
    let mut selected: Vec<&str> = view_entries(&definition.view)
        .iter()
        .map(|entry| entry.id.as_str())
        .filter(|id| id.starts_with("l03_three_limb_system"))
        .collect();
    selected.sort();
    assert_eq!(
        selected,
        ["l03_three_limb_system", "l03_three_limb_system_offbeat"]
    );
}

#[test]
fn three_limb_system_equipment_requires_the_struck_hat() {
    for id in ["l03_three_limb_system", "l03_three_limb_system_offbeat"] {
        let profile = &catalogue_entry(id).expect("catalogued").metadata.equipment;
        assert!(
            profile.required.contains(&Equipment::HiHat),
            "{id} does not require the struck closed hi-hat"
        );
        // The documented pad fallback still allows the exercise without the
        // full kit, but never with no equipment at all.
        assert!(equipment_satisfied(profile, &[Equipment::PracticePad]));
        assert!(!equipment_satisfied(profile, &[]));
    }
}
