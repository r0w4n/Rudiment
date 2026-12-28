// Coach C03: the inline plan is a pure projection of the resolved sequence
// and tempo, so it can be asserted without a browser and cannot drift from
// the selection an adaptive session launches.

#[test]
fn coach_plan_names_the_exact_selection_tempo_and_first_objective() {
    let plan = CoachPlan::for_selection(&[1, 4], 8, 70.0);
    assert_eq!(plan.headline(), "Bars 2, 5 \u{00b7} 70 BPM");
    assert_eq!(
        plan.detail(),
        "Practice, no stars. Play the selected bars once to start. If a problem repeats, we'll focus, then check the selection."
    );
    assert!(
        !plan.headline().contains("2\u{2013}5"),
        "disjoint bars must never collapse into a span: {}",
        plan.headline()
    );
}

#[test]
fn coach_plan_keeps_consecutive_spans_and_distinguishes_the_full_selection() {
    let span = CoachPlan::for_selection(&[3, 1, 2], 8, 80.0);
    assert_eq!(span.headline(), "Bars 2\u{2013}4 \u{00b7} 80 BPM");

    let all = CoachPlan::for_selection(&(0..8).collect::<Vec<_>>(), 8, 60.0);
    assert_eq!(all.headline(), "Bars 1\u{2013}8 \u{00b7} 60 BPM");
    assert_eq!(
        all.detail(),
        "Practice, no stars. Play once to start. If a problem repeats, we'll focus on it, then check all bars."
    );
}

#[test]
fn coach_plan_formats_the_shared_tempo_precision() {
    assert_eq!(
        CoachPlan::for_selection(&[0], 4, 77.5).headline(),
        "Bar 1 \u{00b7} 77.5 BPM"
    );
}

#[test]
fn coach_plan_announces_the_selection_the_adaptive_session_launches() {
    let plan = CoachPlan::for_selection(&[1, 4], 8, 70.0);
    let mut session =
        AdaptiveSession::new(AdaptiveSettings::default(), 70.0, vec![1, 4], 8, vec![], 4.0, false);
    let start = session.start();
    assert_eq!(start.bars, vec![1, 4]);
    assert!(
        plan.headline().starts_with("Bars 2, 5"),
        "the plan names the launched bars: {}",
        plan.headline()
    );
}
