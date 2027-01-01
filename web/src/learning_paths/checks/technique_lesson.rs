#[test]
fn pas04_is_an_optional_unscored_technique_lesson_not_timing_mastery() {
    let pas_steps = path_steps(PAS_ID).unwrap();
    assert_eq!(pas_steps.len(), 40, "PAS keeps all 40 entries");
    let step = pas_steps
        .iter()
        .find(|step| step.exercise_id == "pas04_multiple_bounce_roll")
        .expect("PAS04 remains in PAS");
    let entry = catalogue_entry(step.exercise_id).unwrap();
    assert!(entry.technique_lesson);
    assert_eq!(step_status(step, &[]), StepStatus::Optional { practised: false });

    // Plain taps can score 100 in the timing study, but they earn no buzz credit.
    let plain_taps = vec![record("plain", "pas04_multiple_bounce_roll", 100.0)];
    assert_eq!(best_gold_stars("pas04_multiple_bounce_roll", &plain_taps), 3);
    assert_eq!(
        step_status(step, &plain_taps),
        StepStatus::Optional { practised: false }
    );

    // Explicit practice state records the unscored lesson, not timing mastery.
    let practised: std::collections::BTreeSet<String> =
        ["pas04_multiple_bounce_roll".to_string()].into_iter().collect();
    assert_eq!(
        step_status_with_practice(step, &plain_taps, &practised),
        StepStatus::Optional { practised: true }
    );
    let progress = path_progress(PAS_ID, &plain_taps).unwrap();
    assert_eq!(progress.completed_steps, 0);
    assert_eq!(progress.total_steps, 39);

    // Complete every required step without any PAS04 timing record: rebounds
    // and timing runs cannot block path completion.
    let mut complete_history: Vec<SessionRecord> = pas_steps
        .iter()
        .filter(|step| step.exercise_id != "pas04_multiple_bounce_roll")
        .enumerate()
        .map(|(index, step)| record(&format!("ok{index}"), step.exercise_id, 99.0))
        .collect();
    let progress = path_progress(PAS_ID, &complete_history).unwrap();
    assert_eq!(progress.completed_steps, 39);
    assert_eq!(progress.total_steps, 39);
    assert_eq!(progress.percent, 100.0);
    assert!(path_complete(PAS_ID, &complete_history));
    assert!(next_recommended_step(PAS_ID, &complete_history).is_none());

    // A timing run for PAS04 does not change completion or recommendation.
    complete_history.extend(plain_taps.clone());
    assert!(path_complete(PAS_ID, &complete_history));
    let after_first = vec![
        record("first", "pas01_single_stroke_roll", 99.0),
        record("plain", "pas04_multiple_bounce_roll", 100.0),
    ];
    let next = next_recommended_step(PAS_ID, &after_first).unwrap();
    assert_ne!(next.exercise_id, "pas04_multiple_bounce_roll");
    let expected = pas_steps
        .iter()
        .find(|step| {
            step.exercise_id != "pas01_single_stroke_roll"
                && step.exercise_id != "pas04_multiple_bounce_roll"
        })
        .unwrap();
    assert_eq!(next.exercise_id, expected.exercise_id);

    // The shared Zero to Hero playlist lists the lesson but only requires 118.
    let zero_steps = path_steps(STAGE_JOURNEY_ID).unwrap();
    assert_eq!(zero_steps.len(), 119);
    assert!(zero_steps.iter().any(|step| step.exercise_id == "pas04_multiple_bounce_roll"));
    let zero_history: Vec<SessionRecord> = zero_steps
        .iter()
        .filter(|step| step.exercise_id != "pas04_multiple_bounce_roll")
        .enumerate()
        .map(|(index, step)| record(&format!("zero{index}"), step.exercise_id, 99.0))
        .collect();
    let zero_progress = path_progress(STAGE_JOURNEY_ID, &zero_history).unwrap();
    assert_eq!(zero_progress.completed_steps, 118);
    assert_eq!(zero_progress.total_steps, 118);
    assert!(path_complete(STAGE_JOURNEY_ID, &zero_history));
    assert!(next_recommended_step(STAGE_JOURNEY_ID, &zero_history).is_none());
}

#[test]
fn filtered_single_event_pad_cannot_claim_verified_buzz_and_other_extras_stay_penalised() {
    let entry = catalogue_entry("pas04_multiple_bounce_roll").unwrap();
    let lesson = entry.unscored_drill.as_deref().unwrap();
    let cue = entry.practice_cue.as_deref().unwrap();
    assert!(lesson.contains("No score"));
    assert!(lesson.contains("verified buzz quality"));
    assert!(cue.contains("not evidence of buzz technique"));
    assert!(!entry.description.contains("verified buzz technique"));
    let step = path_steps(PAS_ID)
        .unwrap()
        .into_iter()
        .find(|step| step.exercise_id == "pas04_multiple_bounce_roll")
        .unwrap();
    let single_event_pad = vec![record("pad", "pas04_multiple_bounce_roll", 100.0)];
    let practised: std::collections::BTreeSet<String> =
        ["pas04_multiple_bounce_roll".to_string()].into_iter().collect();
    let status = step_status_with_practice(&step, &single_event_pad, &practised);
    assert_eq!(status, StepStatus::Optional { practised: true });
    assert_ne!(status, StepStatus::Completed);

    // Ordinary exercises keep their normal extra-hit penalty.
    let path = format!(
        "{}/public/exercises/rudiments/f02_singles_eighths.mid",
        env!("CARGO_MANIFEST_DIR")
    );
    let data = std::fs::read(path).unwrap();
    let exercise = rudiment_core::parse_midi(&data, "F02", None).unwrap();
    let clean: Vec<rudiment_core::ObservedHit> = exercise
        .hits
        .iter()
        .map(|hit| rudiment_core::ObservedHit {
            timestamp_ms: hit.beat * 1_000.0,
            instrument: hit.instrument,
            articulation: hit.articulation,
            velocity: 100,
            source: rudiment_core::InputSource::Demo,
            raw_note: Some(hit.note),
            raw_channel: Some(9),
        })
        .collect();
    let clean_summary = rudiment_core::score_session(&exercise.hits, &clean, 60.0, 0.0, 0.0);
    assert_eq!(clean_summary.score, Some(100.0));
    let mut extra = clean.clone();
    extra.push(rudiment_core::ObservedHit {
        timestamp_ms: exercise.hits[0].beat * 1_000.0 + 120.0,
        instrument: exercise.hits[0].instrument,
        articulation: exercise.hits[0].articulation,
        velocity: 60,
        source: rudiment_core::InputSource::Demo,
        raw_note: Some(exercise.hits[0].note),
        raw_channel: Some(9),
    });
    extra.sort_by(|left, right| left.timestamp_ms.total_cmp(&right.timestamp_ms));
    let extra_summary = rudiment_core::score_session(&exercise.hits, &extra, 60.0, 0.0, 0.0);
    assert!(extra_summary.extras > 0);
    assert!(extra_summary.score.unwrap() < clean_summary.score.unwrap());
}
