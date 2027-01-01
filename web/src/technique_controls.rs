use leptos::prelude::*;
use wasm_bindgen::{JsCast, prelude::Closure};

use crate::modal_shell::ModalShell;
use rudiment_core::Exercise;

pub(super) fn restore_technique_notes_focus() {
    if let Some(button) = web_sys::window()
        .and_then(|window| window.document())
        .and_then(|document| document.get_element_by_id("technique-notes-trigger"))
        .and_then(|element| element.dyn_into::<web_sys::HtmlElement>().ok())
    {
        let _ = button.focus();
    }
}

pub(super) fn focus_technique_notes_close() {
    let callback = Closure::once_into_js(|| {
        if let Some(button) = web_sys::window()
            .and_then(|window| window.document())
            .and_then(|document| document.get_element_by_id("technique-notes-close"))
            .and_then(|element| element.dyn_into::<web_sys::HtmlElement>().ok())
        {
            let _ = button.focus();
        }
    });
    if let Some(window) = web_sys::window() {
        let _ = window.request_animation_frame(callback.unchecked_ref());
    }
}

#[component]
pub(super) fn TechniqueNotesDialog(
    title: String,
    cue: String,
    lesson: Option<String>,
    technique_lesson: bool,
    open: RwSignal<bool>,
) -> impl IntoView {
    let shell_class = Signal::derive(|| String::from("technique-notes-modal"));
    view! {
      <div class="stats-backdrop technique-notes-backdrop" on:click=move |_| {
        open.set(false);
        restore_technique_notes_focus();
      }>
        <ModalShell
          id="technique-notes-dialog"
          shell_class=shell_class
          labelled_by="technique-notes-title"
          eyebrow=if technique_lesson { "TECHNIQUE LESSON (UNSCORED)" } else { "PRACTICE NOTE" }
          title="Exercise notes"
          dynamic_title=title
          close_id="technique-notes-close"
          close_label="Close exercise notes"
          close_signal=open
          restore_focus=restore_technique_notes_focus
          body_id="technique-notes-body"
        >
          {if technique_lesson {
            view! {
              <section class="technique-notes-section">
                <p class="technique-lesson-note">{lesson.unwrap_or_default()}</p>
                <span class="eyebrow">"HAND-PULSE TIMING STUDY (SCORED, OPTIONAL)"</span>
                <p class="timing-study-note">{cue}</p>
                <p class="technique-notes-disclaimer">"The scored timing study measures hand-pulse timing only; it is not evidence of buzz technique."</p>
              </section>
            }.into_any()
          } else if let Some(practice) = lesson {
            view! {
              <section class="technique-notes-section">
                <span class="eyebrow">"EXACT-SPACING TIMING STUDY"</span>
                <p class="timing-study-note">{cue}</p>
                <p class="technique-practice-note">{practice}</p>
              </section>
            }.into_any()
          } else {
            view! {
              <section class="technique-notes-section">
                <span class="eyebrow">"PRACTICE NOTE"</span>
                <p>{cue}</p>
              </section>
            }.into_any()
          }}
        </ModalShell>
      </div>
    }
}

#[component]
pub(crate) fn TechniquePracticeMode(
    exercise: RwSignal<Exercise>,
    technique_drill: RwSignal<bool>,
    adaptive_mode: RwSignal<bool>,
    phase: RwSignal<String>,
) -> impl IntoView {
    view! {
      <Show when=move || crate::builtin_catalogue().iter().any(|entry| entry.id==exercise.get().id && entry.unscored_drill.is_some())>
        <button
          id="technique-practice-mode"
          class="technique-practice-mode"
          type="button"
          aria-pressed=move || technique_drill.get().to_string()
          disabled=move || adaptive_mode.get() || !matches!(phase.get().as_str(),"idle"|"complete")
          on:click=move |_| technique_drill.update(|enabled| *enabled = !*enabled)
        >
          {move || if technique_drill.get() { "Unscored technique practice on" } else { "Unscored technique practice" }}
        </button>
      </Show>
    }
}
