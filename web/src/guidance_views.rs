pub(super) fn guidance_view(inputs: GuidanceInputs) -> impl IntoView {
    let GuidanceInputs {
        exercise,
        technique_drill,
        technique_practised,
        adaptive_mode,
        phase,
        observed,
        result,
        count_in,
        start_drill,
    } = inputs;
    move || {
        let id = exercise.get().id;
        crate::builtin_catalogue()
            .iter()
            .find(|entry| entry.id == id)
            .and_then(|entry| {
                entry.practice_cue.as_ref().map(|cue| {
                    (
                        entry.title.clone(),
                        cue.clone(),
                        entry.unscored_drill.clone(),
                        entry.technique_lesson,
                    )
                })
            })
            .map(|(title, cue, drill, technique_lesson)| {
                if technique_lesson {
                    let lesson = drill.unwrap_or_default();
                    let lesson_id = id.to_string();
                    view! {
                      <aside class="exercise-guidance technique-lesson-guidance" aria-label="Exercise guidance">
                        <div>
                          <span class="eyebrow">"TECHNIQUE LESSON (UNSCORED)"</span>
                          <strong>{title}</strong>
                          <p class="technique-lesson-note">{lesson}</p>
                          <button id="technique-drill-start" type="button" disabled=move || adaptive_mode.get() || !matches!(phase.get().as_str(), "idle" | "complete") on:click=move |_| {
                            mark_practised(technique_practised, &lesson_id);
                            technique_drill.set(true);
                            observed.set(vec![]);
                            result.set(None);
                            start_drill.get_value()(ExecutionStart::resolve(CountIn::from_stored(count_in.get_untracked()), false));
                          }>"Start technique drill (unscored)"</button>
                          <Show when=move || technique_drill.get()>
                            <p class="technique-drill-active" role="status">"Technique drill active — hits are not scored and no result is saved."</p>
                          </Show>
                          <span class="eyebrow">"HAND-PULSE TIMING STUDY (SCORED, OPTIONAL)"</span>
                          <p class="timing-study-note">{cue}</p>
                        </div>
                      </aside>
                    }.into_any()
                } else if let Some(practice) = drill {
                    let practice_id = id.to_string();
                    view! {
                      <aside class="exercise-guidance grace-timing-guidance" aria-label="Exercise guidance">
                        <div>
                          <span class="eyebrow">"PRACTICE NOTE — EXACT-SPACING TIMING STUDY"</span>
                          <strong>{title}</strong>
                          <p class="timing-study-note">{cue}</p>
                          <p class="technique-practice-note" role="status">{practice}</p>
                          <button id="technique-drill-start" type="button" disabled=move || adaptive_mode.get() || !matches!(phase.get().as_str(), "idle" | "complete") on:click=move |_| {
                            mark_practised(technique_practised, &practice_id);
                            technique_drill.set(true);
                            observed.set(vec![]);
                            result.set(None);
                            start_drill.get_value()(ExecutionStart::resolve(CountIn::from_stored(count_in.get_untracked()), false));
                          }>"Start free technique practice (unscored)"</button>
                          <Show when=move || technique_drill.get()>
                            <p class="technique-drill-active" role="status">"Free technique practice active — hits are not scored and no result is saved."</p>
                          </Show>
                        </div>
                      </aside>
                    }.into_any()
                } else {
                    view! {
                      <aside class="exercise-guidance" aria-label="Exercise guidance">
                        <div>
                          <span class="eyebrow">"PRACTICE NOTE"</span>
                          <strong>{title}</strong>
                          <p>{cue}</p>
                        </div>
                      </aside>
                    }.into_any()
                }
            })
    }
}
