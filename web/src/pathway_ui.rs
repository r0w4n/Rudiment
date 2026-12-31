//! Learning-pathway navigation: the topbar trigger, the path roadmap dialog,
//! the roadmap scroll/close effects and the pathway result announcement.
//!
//! Pathway selection, progress and eligibility stay in [`crate::learning_paths`].
//! The advancement countdown lives in [`crate::pathway_advance`]; this module
//! only presents its state inside the result fragment and the trigger dialog.

use std::rc::Rc;

use leptos::prelude::*;
use lucide_leptos::{Route, Star};
use wasm_bindgen::{JsCast, prelude::Closure};

use crate::modal_shell::ModalShell;
use crate::numeric::{saturating_i32, saturating_u64};
use crate::{AdaptiveSplash, Exercise, SessionRecord, learning_paths, load_bundled_from_library};

pub(super) fn restore_learning_paths_focus() {
    if let Some(button) = web_sys::window()
        .and_then(|window| window.document())
        .and_then(|document| document.get_element_by_id("learning-paths-trigger"))
        .and_then(|element| element.dyn_into::<web_sys::HtmlElement>().ok())
    {
        let _ = button.focus();
    }
}

pub(super) fn focus_learning_paths_close() {
    let callback = Closure::once_into_js(|| {
        if let Some(button) = web_sys::window()
            .and_then(|window| window.document())
            .and_then(|document| document.get_element_by_id("learning-paths-close"))
            .and_then(|element| element.dyn_into::<web_sys::HtmlElement>().ok())
        {
            let _ = button.focus();
        }
    });
    if let Some(window) = web_sys::window() {
        let _ = window.request_animation_frame(callback.unchecked_ref());
    }
}

/// Loads a canonical built-in exercise chosen from a learning path through the
/// exact same shared bundle-loading mechanism the library uses, closing the
/// learning-paths modal without starting playback (issue 166). The initiating
/// path is recorded so the result dialog can show path context (issue 167).
/// Issue 180: loading a step also keeps that pathway as the active context, so
/// the highlighted trigger and roadmap survive practising individual exercises.
#[allow(clippy::too_many_arguments)]
pub(super) fn load_bundled_path_step(
    path_id: &'static str,
    exercise_id: &'static str,
    learning_paths_open: RwSignal<bool>,
    learning_paths_detail: RwSignal<bool>,
    pending_path_load: RwSignal<Option<String>>,
    active_pathway: RwSignal<Option<String>>,
) {
    learning_paths_open.set(false);
    learning_paths_detail.set(false);
    restore_learning_paths_focus();
    pending_path_load.set(Some(path_id.to_string()));
    active_pathway.set(Some(path_id.to_string()));
    let url = format!("public/exercises/rudiments/{exercise_id}.mid");
    let title = learning_paths::catalogue_entry(exercise_id)
        .map_or_else(|| exercise_id.to_string(), |entry| entry.title.clone());
    let display_name = format!("{title}.mid");
    load_bundled_from_library(&url, &display_name, exercise_id);
}

/// Brings one roadmap element (a step or a stage section) into view inside
/// the learning-paths modal after the modal has rendered, without scrolling
/// the page behind the modal. The modal itself is the single scroll region
/// (issue 761): no inner list scrolls separately, so only the modal's own
/// scroll position moves, mirroring `scrollIntoView(nearest)` — except that
/// a section taller than the modal top-aligns, because bottom-aligning a
/// full stage would hide its header, status and first steps behind the
/// section's own tail.
fn scroll_modal_element_into_view(element_id: &str) {
    let element_id = element_id.to_string();
    let callback = Closure::once_into_js(move || {
        let Some(document) = web_sys::window().and_then(|window| window.document()) else {
            return;
        };
        let Some(modal) = document
            .get_element_by_id("learning-paths-body")
            .and_then(|element| element.dyn_into::<web_sys::Element>().ok())
        else {
            return;
        };
        let Some(element) = document
            .get_element_by_id(&element_id)
            .and_then(|element| element.dyn_into::<web_sys::Element>().ok())
        else {
            return;
        };
        let modal_rect = modal.get_bounding_client_rect();
        let element_rect = element.get_bounding_client_rect();
        let scroll_top = f64::from(modal.scroll_top());
        let viewport_height = f64::from(modal.client_height());
        let top = element_rect.top() - modal_rect.top() + scroll_top;
        let bottom = top + element_rect.height();
        // A section taller than the modal (a whole stage) can never fit
        // inside the viewport: bottom-aligning it would scroll past its
        // header, status and first steps to its tail. Top-align such
        // sections instead (issue 761); small elements keep nearest-style
        // alignment.
        if element_rect.height() > viewport_height || top < scroll_top {
            modal.set_scroll_top(saturating_i32((top - 8.0).max(0.0).round()));
        } else if bottom > scroll_top + viewport_height {
            modal.set_scroll_top(saturating_i32((bottom - viewport_height).round()));
        }
    });
    if let Some(window) = web_sys::window() {
        let _ = window.request_animation_frame(callback.unchecked_ref());
    }
}

/// Brings the next recommended roadmap step into view inside the modal.
fn scroll_learning_path_step_into_view(position: usize) {
    scroll_modal_element_into_view(&format!("learning-path-step-{position}"));
}

/// Installs the roadmap's watchers: scroll the next recommendation into view
/// and return to the overview when the modal closes (single scroll region, #761).
pub(super) fn install_roadmap_effects(
    learning_paths_open: RwSignal<bool>,
    learning_paths_detail: RwSignal<bool>,
    selected_learning_path: RwSignal<String>,
    history: RwSignal<Vec<SessionRecord>>,
) {
    // Whenever a path roadmap opens (first open, reopen, or a different path),
    // the first not-yet-3-star step in path order is brought into view. The
    // scroll fires once per open/path change and reads the history untracked,
    // so later performances and manual browsing inside the open modal never
    // move the list behind the reader (issue 166).
    Effect::new(move |_| {
        if learning_paths_open.get() && learning_paths_detail.get() {
            let path_id = selected_learning_path.get_untracked();
            let next = learning_paths::next_recommended_step(&path_id, &history.get_untracked());
            if let Some(position) = next.map(|step| step.position) {
                scroll_learning_path_step_into_view(position);
            }
        }
    });
    // Closing the modal always returns to the path overview and drops any
    // one-open return focus so the next open follows the current recommendation.
    Effect::new(move |_| {
        if !learning_paths_open.get() {
            learning_paths_detail.set(false);
        }
    });
}

/// The topbar Learning Paths trigger. While a pathway is active it highlights
/// and reopens that pathway's roadmap directly; otherwise it opens the
/// overview.
pub(super) fn pathway_trigger(
    active_pathway: RwSignal<Option<String>>,
    learning_paths_open: RwSignal<bool>,
    selected_learning_path: RwSignal<String>,
    learning_paths_detail: RwSignal<bool>,
) -> impl IntoView {
    view! {
      <button id="learning-paths-trigger" class=move || if active_pathway.get().is_some(){"stats-trigger pathway-active"}else{"stats-trigger"} type="button" aria-label=move || active_pathway.get().as_deref().and_then(learning_paths::path).map_or_else(||"Learning Paths".to_string(), |definition|format!("Learning paths · following {}",definition.title)) title=move || active_pathway.get().as_deref().and_then(learning_paths::path).map_or_else(||"Learning paths".to_string(), |definition|format!("Learning paths · following {}",definition.title)) aria-haspopup="dialog" aria-expanded=move || learning_paths_open.get().to_string() aria-pressed=move || active_pathway.get().is_some().to_string() on:click=move |_|{
        // Issue 180: while a pathway is active, the highlighted trigger
        // reopens that pathway's roadmap directly; without one it opens the
        // overview as before.
        if let Some(path_id)=active_pathway.get_untracked(){
          selected_learning_path.set(path_id);
          learning_paths_detail.set(true);
        }
        learning_paths_open.set(true);
        focus_learning_paths_close();
      }><Route size=19/></button>
    }
}

/// The pathway success announcement that outlives the results modal during an
/// automatic transition. While the modal is open the announcement lives inside
/// it instead, so the two never duplicate at once.
pub(super) fn pathway_announcement(
    result_modal_open: RwSignal<bool>,
    path_announcement: RwSignal<Option<AdaptiveSplash>>,
) -> impl IntoView {
    move || {
        if result_modal_open.get() {
            return ().into_any();
        }
        path_announcement
            .get()
            .map(|splash| {
                view! {
                  <aside class="adaptive-splash learning-path-splash" role="status">
                    <strong class="adaptive-splash-heading">{splash.heading}</strong>
                    <span class="adaptive-splash-detail">{splash.detail}</span>
                  </aside>
                }
            })
            .into_any()
    }
}

/// Free captures of the learning-path result fragment shown inside the results
/// modal after a path-initiated performance.
pub(super) struct PathwayResultInputs {
    pub(super) displayed_result: Signal<Option<SessionRecord>>,
    pub(super) historical_result: RwSignal<Option<SessionRecord>>,
    pub(super) learning_path_origin: RwSignal<Option<String>>,
    pub(super) history: RwSignal<Vec<SessionRecord>>,
    pub(super) path_announcement: RwSignal<Option<AdaptiveSplash>>,
    pub(super) path_advance_paused: RwSignal<bool>,
    pub(super) path_advance_remaining: RwSignal<Option<f64>>,
    pub(super) fire: StoredValue<Rc<dyn Fn()>, LocalStorage>,
    pub(super) pause: StoredValue<Rc<dyn Fn()>, LocalStorage>,
    pub(super) resume: StoredValue<Rc<dyn Fn()>, LocalStorage>,
    pub(super) cancel: StoredValue<Rc<dyn Fn()>, LocalStorage>,
    pub(super) result_modal_open: RwSignal<bool>,
    pub(super) result_dismiss_after_ms: RwSignal<f64>,
    pub(super) learning_paths_open: RwSignal<bool>,
    pub(super) learning_paths_detail: RwSignal<bool>,
}

/// Issue 167: unobtrusive learning-path context for a fresh, path-initiated
/// performance. It never replaces the result cards and never forces a new
/// exercise; historical results opened from the statistics dialog keep their
/// own view.
// Renders the full conditional result fragment in one place so the countdown,
// advance controls and path context stay aligned.
#[allow(clippy::too_many_lines, clippy::needless_pass_by_value)]
pub(super) fn pathway_result(inputs: PathwayResultInputs) -> impl IntoView {
    let PathwayResultInputs {
        displayed_result,
        historical_result,
        learning_path_origin,
        history,
        path_announcement,
        path_advance_paused,
        path_advance_remaining,
        fire,
        pause,
        resume,
        cancel,
        result_modal_open,
        result_dismiss_after_ms,
        learning_paths_open,
        learning_paths_detail,
    } = inputs;
    move || {
        let Some(session) = displayed_result.get() else {
            return ().into_any();
        };
        if historical_result.get().is_some() {
            return ().into_any();
        }
        let Some(path_id) = learning_path_origin.get() else {
            return ().into_any();
        };
        let Some(definition) = learning_paths::path(&path_id) else {
            return ().into_any();
        };
        let history_value = history.get();
        let stars = learning_paths::best_gold_stars(&session.exercise_id, &history_value);
        let progress = learning_paths::path_progress(&path_id, &history_value);
        let next = learning_paths::next_recommended_step(&path_id, &history_value);
        let status = match progress {
            Some(progress) => format!(
                "Best result {stars} of 3 gold stars \u{b7} {} of {} steps complete",
                progress.completed_steps, progress.total_steps
            ),
            None => format!("Best result {stars} of 3 gold stars"),
        };
        // Issue 181: the progression action - and the visible
        // automatic-advancement countdown beside it - belongs to a
        // three-star result only. Anything below three stars keeps
        // the unobtrusive context and the established retry controls
        // without any next-exercise action or automatic advancement.
        if session.stars() == 3
            && let Some(next_step) = next
        {
            let next_title = learning_paths::catalogue_entry(next_step.exercise_id).map_or_else(
                || next_step.exercise_id.to_string(),
                |entry| entry.title.clone(),
            );
            let fire = fire.get_value();
            let cancel = cancel.get_value();
            view! {
              <aside class="learning-path-result" aria-label="Learning path progress">
                {move || path_announcement.get().map(|splash|view!{
                  <p class="learning-path-announcement" role="status">
                    <strong class="learning-path-announcement-heading">{splash.heading}</strong>
                    <span class="learning-path-announcement-detail">{splash.detail}</span>
                  </p>
                })}
                <span class="learning-path-result-path">{definition.title}</span>
                <p role="status">{status}</p>
                // The prominent manual action: immediately available,
                // never waiting for the countdown, and sharing the
                // single advancement entry point with it.
                <button class="learning-path-next" on:click=move |_|fire()>{format!("Next exercise \u{b7} {next_title}")}</button>
                <div class="learning-path-advance">
                  {move || path_advance_remaining.get().map(|remaining|view!{
                    <span class="learning-path-advance-countdown" role="timer">{format!("Advancing automatically in {} s",saturating_u64(remaining.ceil()))}</span>
                  })}
                  {move || {let pause=pause.get_value();let resume=resume.get_value();if path_advance_paused.get(){view!{
                    <button class="learning-path-advance-control" aria-label="Resume automatic advancement" on:click=move |_|resume()>"Resume"</button>
                  }.into_any()}else{view!{
                    <button class="learning-path-advance-control" aria-label="Pause automatic advancement" on:click=move |_|pause()>"Pause"</button>
                  }.into_any()}}}
                  <button class="learning-path-advance-control" aria-label="Cancel automatic advancement" on:click=move |_|cancel()>"Cancel"</button>
                </div>
              </aside>
            }.into_any()
        } else if next.is_some() {
            // Below three stars: context only, no progression action.
            view! {
              <aside class="learning-path-result" aria-label="Learning path progress">
                <span class="learning-path-result-path">{definition.title}</span>
                <p role="status">{status}</p>
              </aside>
            }
            .into_any()
        } else {
            view! {
              <aside class="learning-path-result" aria-label="Learning path progress">
                {move || path_announcement.get().map(|splash|view!{
                  <p class="learning-path-announcement" role="status">
                    <strong class="learning-path-announcement-heading">{splash.heading}</strong>
                    <span class="learning-path-announcement-detail">{splash.detail}</span>
                  </p>
                })}
                <span class="learning-path-result-path">{definition.title}</span>
                <p role="status">{format!("{status} \u{b7} path complete")}</p>
                <button on:click=move |_|{result_modal_open.set(false);result_dismiss_after_ms.set(f64::INFINITY);learning_paths_detail.set(true);learning_paths_open.set(true);focus_learning_paths_close();}>"Open learning paths"</button>
              </aside>
            }.into_any()
        }
    }
}

/// Free captures of the learning-path roadmap dialog.
pub(super) struct PathwayDialogInputs {
    pub(super) learning_paths_open: RwSignal<bool>,
    pub(super) learning_paths_detail: RwSignal<bool>,
    pub(super) selected_learning_path: RwSignal<String>,
    pub(super) selected_learning_path_saved: RwSignal<bool>,
    pub(super) history: RwSignal<Vec<SessionRecord>>,
    pub(super) exercise: RwSignal<Exercise>,
    pub(super) active_pathway: RwSignal<Option<String>>,
    pub(super) learning_path_origin: RwSignal<Option<String>>,
    pub(super) pending_path_load: RwSignal<Option<String>>,
    pub(super) touch_pathway: StoredValue<Rc<dyn Fn()>, LocalStorage>,
    pub(super) technique_practised: RwSignal<std::collections::BTreeSet<String>>,
}

/// The whole conditional Learning Paths dialog: overview of every committed
/// path, or one path's roadmap.
// Keeps the conditional overview and detail branches in one shell so header
// actions and footer share the same signals. The grouped inputs are
// Copy signal handles, so passing the struct by value keeps the closures
// self-contained.
#[allow(clippy::too_many_lines, clippy::needless_pass_by_value)]
pub(super) fn pathway_dialog(inputs: PathwayDialogInputs) -> impl IntoView {
    let PathwayDialogInputs {
        learning_paths_open,
        learning_paths_detail,
        selected_learning_path,
        selected_learning_path_saved,
        history,
        exercise,
        active_pathway,
        learning_path_origin,
        pending_path_load,
        touch_pathway,
        technique_practised,
    } = inputs;
    move || {
        if learning_paths_open.get() {
            let shell_class = Signal::derive(|| "learning-paths-modal".to_string());
            let show_footer = Signal::derive(move || learning_paths_detail.get());
            let secondary_action=view!{ {move || if learning_paths_detail.get(){
              view!{<button class="learning-path-back" type="button" aria-label="Back to all paths" on:click=move |_|learning_paths_detail.set(false)>"\u{2190} All paths"</button>}.into_any()
            }else{().into_any()}} }.into_any();
            let primary_action=view!{ {move || {
              let path_id=selected_learning_path.get();
              if learning_paths_detail.get() && active_pathway.get().as_deref()==Some(path_id.as_str()){
                let exit_title=learning_paths::path(&path_id).map(|definition|definition.title).unwrap_or_default();
                view!{<button class="learning-path-exit" type="button" aria-label=format!("Exit Pathway \u{b7} {exit_title}") on:click=move |_|{
                  touch_pathway.get_value()();
                  active_pathway.set(None);
                  learning_path_origin.set(None);
                  learning_paths_detail.set(false);
                  focus_learning_paths_close();
                }>"Exit Pathway"</button>}.into_any()
              }else{().into_any()}
            }} }.into_any();
            let footer=view!{ {move || {
              if !show_footer.get(){return ().into_any()}
              let path_id=selected_learning_path.get();
              let history_value=history.get();
              let steps=learning_paths::path_steps(&path_id).unwrap_or_default();
              let next=learning_paths::next_recommended_step(&path_id,&history_value);
              if let Some(next_step)=next{
                let load_path=next_step.path_id;
                let load_exercise=next_step.exercise_id;
                let title=learning_paths::catalogue_entry(next_step.exercise_id).map_or_else(||next_step.exercise_id.to_string(), |entry|entry.title.clone());
                view!{<button class="primary learning-path-continue" on:click=move |_|load_bundled_path_step(load_path,load_exercise,learning_paths_open,learning_paths_detail,pending_path_load,active_pathway)>{format!("Practise {title}")}</button>}.into_any()
              }else if let Some(first)=steps.first(){
                let load_path=first.path_id;
                let load_exercise=first.exercise_id;
                view!{<button class="primary learning-path-continue" on:click=move |_|load_bundled_path_step(load_path,load_exercise,learning_paths_open,learning_paths_detail,pending_path_load,active_pathway)>"Replay from the start"</button>}.into_any()
              }else{().into_any()}
            }} }.into_any();
            view!{
              <div class="stats-backdrop" on:click=move |_|{learning_paths_open.set(false);restore_learning_paths_focus();}>
                <ModalShell id="learning-paths-dialog" shell_class=shell_class labelled_by="learning-paths-title" eyebrow="LEARNING PATHS" title="Learning paths" secondary_action=secondary_action primary_action=primary_action close_id="learning-paths-close" close_label="Close learning paths" close_signal=learning_paths_open restore_focus=restore_learning_paths_focus body_id="learning-paths-body" show_footer=show_footer footer=footer>
                  {move || if learning_paths_detail.get(){
                    let path_id=selected_learning_path.get();
                    let Some(definition)=learning_paths::path(&path_id) else {return ().into_any()};
                    let history_value=history.get();
                    let practised=technique_practised.get();
                    let current_exercise_id=exercise.get().id;
                    let steps=learning_paths::path_steps(&path_id).unwrap_or_default();
                    let next=learning_paths::next_recommended_step(&path_id,&history_value);
                    let complete=learning_paths::path_complete(&path_id,&history_value);
                    let progress=learning_paths::path_progress(&path_id,&history_value);
                    view!{
                      <div class="learning-path-detail">
                        <h3>{definition.title}</h3>
                        <p class="learning-path-progress" role="status">{progress.map(|progress|format!("{} of {} completed \u{b7} {:.0}% complete",progress.completed_steps,progress.total_steps,progress.percent)).unwrap_or_default()}</p>
                        {if complete{view!{<p class="learning-path-complete" role="status">"Every step in this path has earned three gold stars. Replay any step to improve, or start again from the top."</p>}.into_any()}else{().into_any()}}
                        <div id="learning-path-step-list" class="learning-path-steps" aria-label="Path roadmap">
                          {definition.stages.iter().enumerate().map(|(stage_index,stage)|{
                            let stage_title=stage.title;
                            view!{
                              <section class="learning-path-stage">
                                <h4>{stage_title}</h4>
                                {steps.iter().filter(|step|step.stage_index==stage_index).filter_map(|step|{
                                  let entry=learning_paths::catalogue_entry(step.exercise_id)?;
                                  let status=learning_paths::step_status_with_practice(step,&history_value,&practised);
                                  let recommended=next.as_ref().is_some_and(|next|next.position==step.position);
                                  let is_current=step.exercise_id==current_exercise_id;
                                  let step_id=format!("learning-path-step-{}",step.position);
                                  let optional=matches!(status,learning_paths::StepStatus::Optional{..});
                                  let stars=match status{learning_paths::StepStatus::Attempted{best_stars}=>best_stars,learning_paths::StepStatus::Completed=>3,learning_paths::StepStatus::Unattempted|learning_paths::StepStatus::Optional{..}=>0};
                                  let class=match status{
                                    learning_paths::StepStatus::Completed=>"learning-path-step completed",
                                    learning_paths::StepStatus::Attempted{..}=>"learning-path-step in-progress",
                                    learning_paths::StepStatus::Optional{practised:true}=>"learning-path-step optional practised",
                                    learning_paths::StepStatus::Optional{practised:false}=>"learning-path-step optional",
                                    learning_paths::StepStatus::Unattempted=>"learning-path-step",
                                  };
                                  let class=if recommended{format!("{class} recommended")}else{class.to_string()};
                                  let class=if is_current{format!("{class} current")}else{class};
                                  let status_label=match status{
                                    learning_paths::StepStatus::Completed=>"Completed",
                                    learning_paths::StepStatus::Attempted{..}=>"In progress",
                                    learning_paths::StepStatus::Optional{practised:true}=>"Practised · unscored",
                                    learning_paths::StepStatus::Optional{practised:false}=>"Optional · unscored",
                                    learning_paths::StepStatus::Unattempted=>"Not attempted",
                                  };
                                  let meta=match step.pas_number{Some(number)=>format!("\u{b7} PAS {number}"),None=>String::new()};
                                  let label=match status{
                                    learning_paths::StepStatus::Completed=>format!("{}: completed, best result 3 of 3 gold stars",entry.title),
                                    learning_paths::StepStatus::Attempted{best_stars}=>format!("{}: in progress, best result {best_stars} of 3 gold stars",entry.title),
                                    learning_paths::StepStatus::Optional{practised:true}=>format!("{}: optional unscored technique lesson, practised; buzz technique is not verified",entry.title),
                                    learning_paths::StepStatus::Optional{practised:false}=>format!("{}: optional unscored technique lesson, not practised yet; buzz technique is not verified",entry.title),
                                    learning_paths::StepStatus::Unattempted=>format!("{}: not attempted",entry.title),
                                  };
                                  let label=if recommended{format!("{label}, up next")}else{label};
                                  let label=if is_current{format!("{label}, currently loaded in the workspace")}else{label};
                                  let load_exercise=step.exercise_id;
                                  let load_path=step.path_id;
                                  Some(view!{
                                    <button id=step_id class=class type="button" aria-current=if recommended{"true"}else{"false"} aria-label=label.clone() title=label.clone() on:click=move |_|load_bundled_path_step(load_path,load_exercise,learning_paths_open,learning_paths_detail,pending_path_load,active_pathway)>
                                      <span class="learning-path-step-head"><strong>{entry.title.clone()}</strong>
                                        {if recommended{view!{<span class="learning-path-recommended" aria-hidden="true">"Up next"</span>}.into_any()}else{().into_any()}}
                                        {if is_current{view!{<span class="learning-path-current" aria-hidden="true">"Current"</span>}.into_any()}else{().into_any()}}
                                      </span>
                                      <small>{format!("{}{}",entry.difficulty.label(),if meta.is_empty(){String::new()}else{format!(" {meta}")})}</small>
                                      {if optional{().into_any()}else{view!{
                                        <span class="learning-path-stars" aria-hidden="true">
                                          {(0..3).map(|index|view!{<Star size=13 fill=if index<stars{"currentColor"}else{"none"}/>}).collect_view()}
                                        </span>
                                      }.into_any()}}
                                      <span class="learning-path-status">{status_label}</span>
                                    </button>
                                  })}).collect_view()}
                              </section>
                            }
                          }).collect_view()}
                        </div>
                      </div>
                    }.into_any()
                  }else{
                    view!{
                      <div class="learning-path-overview">
                        {learning_paths::learning_paths().iter().map(|definition|{
                          let path_id=definition.id;
                          view!{
                            <article class="learning-path-card">
                              <h3>{definition.title}</h3>
                              <p>{definition.description}</p>
                              <div class="learning-path-card-meta">
                                {move || {let progress=learning_paths::path_progress(path_id,&history.get());view!{<span class="learning-path-progress" role="status">{progress.map(|progress|format!("{} of {} completed \u{b7} {:.0}% complete",progress.completed_steps,progress.total_steps,progress.percent)).unwrap_or_default()}</span>}.into_any()}}
                                {move || {let percent=learning_paths::path_progress(path_id,&history.get()).map_or(0.0, |progress|progress.percent);view!{<span class="learning-path-bar" aria-hidden="true"><i style=move || format!("width:{percent:.0}%")></i></span>}.into_any()}}
                              </div>
                              <button class="learning-path-continue" aria-label=format!("Continue {}",definition.title) on:click=move |_|{touch_pathway.get_value()();selected_learning_path.set(path_id.to_string());selected_learning_path_saved.set(true);active_pathway.set(Some(path_id.to_string()));learning_paths_detail.set(true);}>"Continue"</button>
                            </article>
                          }
                        }).collect_view()}
                      </div>
                    }.into_any()
                  }}
                </ModalShell>
              </div>
            }.into_any()
        } else {
            ().into_any()
        }
    }
}
