use technique_controls::{TechniqueNotesDialog, focus_technique_notes_close};

pub(super) fn guidance_view(inputs: GuidanceInputs) -> impl IntoView {
    let GuidanceInputs {
        exercise,
        technique_drill,
        phase,
    } = inputs;
    let notes_open = RwSignal::new(false);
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
            .map(|(title, cue, lesson, technique_lesson)| {
                let notes_title = title.clone();
                let notes_cue = cue.clone();
                let notes_lesson = lesson.clone();
                view! {
                  <>
                    <aside class="exercise-guidance" aria-label="Exercise notes">
                      <button
                        id="technique-notes-trigger"
                        class="exercise-info-trigger"
                        type="button"
                        aria-haspopup="dialog"
                        aria-controls="technique-notes-dialog"
                        aria-expanded=move || notes_open.get().to_string()
                        aria-label=format!("Exercise notes for {title}")
                        title="Exercise notes"
                        on:click=move |_| {
                          notes_open.set(true);
                          focus_technique_notes_close();
                        }
                      >
                        <Info size=18/>
                        <span>"Exercise notes"</span>
                      </button>
                      <Show when=move || technique_drill.get() && matches!(phase.get().as_str(), "running" | "count_in" | "starting")>
                        <p class="technique-drill-active" role="status">
                          {if technique_lesson {
                            "Technique drill active — hits are not scored and no result is saved."
                          } else {
                            "Free technique practice active — hits are not scored and no result is saved."
                          }}
                        </p>
                      </Show>
                    </aside>
                    <Show when=move || notes_open.get()>
                      <TechniqueNotesDialog
                        title=notes_title.clone()
                        cue=notes_cue.clone()
                        lesson=notes_lesson.clone()
                        technique_lesson
                        open=notes_open
                      />
                    </Show>
                  </>
                }
                .into_any()
            })
    }
}
