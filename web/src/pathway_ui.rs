//! Learning-pathway navigation: the topbar trigger, the path roadmap dialog,
//! the roadmap scroll/close effects and the pathway result announcement.
//!
//! Pathway selection, progress and eligibility stay in [`crate::learning_paths`].
//! The advancement countdown lives in [`crate::pathway_advance`]; this module
//! only presents its state inside the result fragment and the trigger dialog.

use std::rc::Rc;

use leptos::prelude::*;
use lucide_leptos::{Route, Star, X};
use wasm_bindgen::{JsCast, prelude::Closure};

use crate::{
    AdaptiveSplash, Exercise, SessionRecord, learning_paths, load_bundled_from_library,
    trap_dialog_tab,
};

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
        .map(|entry| entry.title.clone())
        .unwrap_or_else(|| exercise_id.to_string());
    let display_name = format!("{title}.mid");
    load_bundled_from_library(&url, &display_name, exercise_id);
}

/// Brings one roadmap step into view inside the learning-paths modal after the
/// modal has rendered, without scrolling the page behind the modal: only the
/// modal's own scroll container is moved, mirroring `scrollIntoView(nearest)`.
fn scroll_learning_path_step_into_view(position: usize) {
    let callback = Closure::once_into_js(move || {
        let Some(document) = web_sys::window().and_then(|window| window.document()) else {
            return;
        };
        let Some(list) = document
            .get_element_by_id("learning-path-step-list")
            .and_then(|element| element.dyn_into::<web_sys::Element>().ok())
        else {
            return;
        };
        let Some(step) = document
            .get_element_by_id(&format!("learning-path-step-{position}"))
            .and_then(|element| element.dyn_into::<web_sys::Element>().ok())
        else {
            return;
        };
        let list_rect = list.get_bounding_client_rect();
        let step_rect = step.get_bounding_client_rect();
        let top = step_rect.top() - list_rect.top() + list.scroll_top() as f64;
        let bottom = top + step_rect.height();
        if top < list.scroll_top() as f64 {
            list.set_scroll_top(top.round() as i32);
        } else if bottom > list.scroll_top() as f64 + list.client_height() as f64 {
            list.set_scroll_top((bottom - list.client_height() as f64).round() as i32);
        }
    });
    if let Some(window) = web_sys::window() {
        let _ = window.request_animation_frame(callback.unchecked_ref());
    }
}

/// Installs the roadmap's two watchers: bring the next recommended step into
/// view whenever a roadmap opens or changes, and return to the overview when
/// the modal closes.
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
    // Closing the modal always returns to the path overview.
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
      <button id="learning-paths-trigger" class=move || if active_pathway.get().is_some(){"stats-trigger pathway-active"}else{"stats-trigger"} type="button" aria-label=move || active_pathway.get().as_deref().and_then(learning_paths::path).map(|definition|format!("Learning paths · following {}",definition.title)).unwrap_or_else(||"Learning Paths".to_string()) title=move || active_pathway.get().as_deref().and_then(learning_paths::path).map(|definition|format!("Learning paths · following {}",definition.title)).unwrap_or_else(||"Learning paths".to_string()) aria-haspopup="dialog" aria-expanded=move || learning_paths_open.get().to_string() aria-pressed=move || active_pathway.get().is_some().to_string() on:click=move |_|{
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
            let next_title = learning_paths::catalogue_entry(next_step.exercise_id)
                .map(|entry| entry.title.clone())
                .unwrap_or_else(|| next_step.exercise_id.to_string());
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
                    <span class="learning-path-advance-countdown" role="timer">{format!("Advancing automatically in {} s",remaining.ceil() as u64)}</span>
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
}

/// The whole conditional Learning Paths dialog: overview of every committed
/// path, or one path's roadmap.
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
    } = inputs;
    move || {
        if learning_paths_open.get() {
            view!{
              <div class="stats-backdrop" on:click=move |_|{learning_paths_open.set(false);restore_learning_paths_focus();}>
                <section id="learning-paths-dialog" class="stats-modal learning-paths-modal" role="dialog" aria-modal="true" aria-labelledby="learning-paths-title" on:click=|event|event.stop_propagation() on:keydown=move |event:web_sys::KeyboardEvent|{
                  match event.key().as_str(){
                    "Escape"=>{event.prevent_default();learning_paths_open.set(false);restore_learning_paths_focus();},
                    "Tab"=>trap_dialog_tab(&event,"#learning-paths-dialog"),
                    _=>{},
                  }
                }>
                  <div class="stats-modal-header">
                    <div><span class="eyebrow">"LEARNING PATHS"</span><h2 id="learning-paths-title">"Learning paths"</h2></div>
                    <button id="learning-paths-close" autofocus=true aria-label="Close learning paths" on:click=move |_|{learning_paths_open.set(false);restore_learning_paths_focus();}><X size=20/></button>
                  </div>
                  {move || if learning_paths_detail.get(){
                    let path_id=selected_learning_path.get();
                    let Some(definition)=learning_paths::path(&path_id) else {return ().into_any()};
                    let history_value=history.get();
                    // Issue 180: the exercise currently loaded in the workspace is
                    // marked in the roadmap when it belongs to this pathway.
                    let current_exercise_id=exercise.get().id;
                    let steps=learning_paths::path_steps(&path_id).unwrap_or_default();
                    let next=learning_paths::next_recommended_step(&path_id,&history_value);
                    let complete=learning_paths::path_complete(&path_id,&history_value);
                    let progress=learning_paths::path_progress(&path_id,&history_value);
                    view!{
                      <div class="learning-path-detail">
                        <div class="learning-path-detail-head">
                          <button class="learning-path-back" aria-label="Back to all learning paths" on:click=move |_|learning_paths_detail.set(false)>"\u{2190} All paths"</button>
                          {if active_pathway.get().as_deref()==Some(path_id.as_str()){
                            // Issue 180: the unambiguous exit action. It clears the
                            // active pathway context (highlight, direct roadmap
                            // reopen and result-dialog context) and returns to
                            // standalone practice; saved pathway progress in the
                            // performance history is never touched.
                            // Issue 561: exiting keeps the Learning Paths modal
                            // open and returns to its overview so another path
                            // can be browsed or chosen immediately. Focus stays
                            // inside the still-open dialog.
                            let exit_title=definition.title;
                            view!{<button class="learning-path-exit" aria-label=format!("Exit Pathway · {exit_title}") on:click=move |_|{
                              active_pathway.set(None);
                              learning_path_origin.set(None);
                              learning_paths_detail.set(false);
                              focus_learning_paths_close();
                            }>"Exit Pathway"</button>}.into_any()
                          }else{().into_any()}}
                        </div>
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
                                  let status=learning_paths::step_status(step,&history_value);
                                  let recommended=next.as_ref().is_some_and(|next|next.position==step.position);
                                  let is_current=step.exercise_id==current_exercise_id;
                                  let step_id=format!("learning-path-step-{}",step.position);
                                  let stars=match status{learning_paths::StepStatus::Attempted{best_stars}=>best_stars,learning_paths::StepStatus::Completed=>3,_=>0};
                                  let class=match status{
                                    learning_paths::StepStatus::Completed=>"learning-path-step completed",
                                    learning_paths::StepStatus::Attempted{..}=>"learning-path-step in-progress",
                                    _=>"learning-path-step",
                                  };
                                  let class=if recommended{format!("{class} recommended")}else{class.to_string()};
                                  let class=if is_current{format!("{class} current")}else{class};
                                  let status_label=match status{
                                    learning_paths::StepStatus::Completed=>"Completed",
                                    learning_paths::StepStatus::Attempted{..}=>"In progress",
                                    _=>"Not attempted",
                                  };
                                  let meta=match step.pas_number{Some(number)=>format!("\u{b7} PAS {number}"),None=>String::new()};
                                  let label=match status{
                                    learning_paths::StepStatus::Completed=>format!("{}: completed, best result 3 of 3 gold stars",entry.title),
                                    learning_paths::StepStatus::Attempted{best_stars}=>format!("{}: in progress, best result {best_stars} of 3 gold stars",entry.title),
                                    _=>format!("{}: not attempted",entry.title),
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
                                      <span class="learning-path-stars" aria-hidden="true">
                                        {(0..3).map(|index|view!{<Star size=13 fill=if index<stars{"currentColor"}else{"none"}/>}).collect_view()}
                                      </span>
                                      <span class="learning-path-status">{status_label}</span>
                                    </button>
                                  })}).collect_view()}
                              </section>
                            }
                          }).collect_view()}
                        </div>
                        <footer class="learning-path-footer">
                          {if let Some(next_step)=next{
                            let load_path=next_step.path_id;
                            let load_exercise=next_step.exercise_id;
                            let title=learning_paths::catalogue_entry(next_step.exercise_id).map(|entry|entry.title.clone()).unwrap_or_else(||next_step.exercise_id.to_string());
                            view!{<button class="primary learning-path-continue" on:click=move |_|load_bundled_path_step(load_path,load_exercise,learning_paths_open,learning_paths_detail,pending_path_load,active_pathway)>{format!("Practise {title}")}</button>}.into_any()
                          }else if let Some(first)=steps.first(){
                            let load_path=first.path_id;
                            let load_exercise=first.exercise_id;
                            view!{<button class="primary learning-path-continue" on:click=move |_|load_bundled_path_step(load_path,load_exercise,learning_paths_open,learning_paths_detail,pending_path_load,active_pathway)>"Replay from the start"</button>}.into_any()
                          }else{().into_any()}}
                        </footer>
                      </div>
                    }.into_any()
                  }else{
                    view!{
                      <div class="learning-path-overview">
                        {learning_paths::learning_paths().iter().chain(std::iter::once(learning_paths::stage_journey_definition())).map(|definition|{
                          let path_id=definition.id;
                          view!{
                            <article class=if path_id==learning_paths::STAGE_JOURNEY_ID{"learning-path-card stage-journey-card"}else{"learning-path-card"}>
                              <h3>{definition.title}</h3>
                              <p>{definition.description}</p>
                              <div class="learning-path-card-meta">
                                {move || {let progress=learning_paths::path_progress(path_id,&history.get());view!{<span class="learning-path-progress" role="status">{progress.map(|progress|format!("{} of {} completed \u{b7} {:.0}% complete",progress.completed_steps,progress.total_steps,progress.percent)).unwrap_or_default()}</span>}.into_any()}}
                                {move || {let percent=learning_paths::path_progress(path_id,&history.get()).map(|progress|progress.percent).unwrap_or(0.0);view!{<span class="learning-path-bar" aria-hidden="true"><i style=move || format!("width:{:.0}%",percent)></i></span>}.into_any()}}
                              </div>
                              <button class="learning-path-continue" aria-label=format!("Continue {}",definition.title) on:click=move |_|{selected_learning_path.set(path_id.to_string());selected_learning_path_saved.set(true);active_pathway.set(Some(path_id.to_string()));learning_paths_detail.set(true);}>"Continue"</button>
                            </article>
                          }
                        }).collect_view()}
                      </div>
                    }.into_any()
                  }}
                </section>
              </div>
            }.into_any()
        } else {
            ().into_any()
        }
    }
}
