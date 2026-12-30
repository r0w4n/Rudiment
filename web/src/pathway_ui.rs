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

use crate::stage_programme::{self, OutcomeEvidenceStatus, RecommendationStatus, StageMapStep};
use crate::{
    AdaptiveSplash, Exercise, SessionRecord, learning_paths, load_bundled_from_library,
    trap_dialog_tab,
};
use rudiment_core::metadata::SkillTag;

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
    stage_index: Option<u8>,
    learning_paths_open: RwSignal<bool>,
    learning_paths_detail: RwSignal<bool>,
    pending_path_load: RwSignal<Option<String>>,
    active_pathway: RwSignal<Option<String>>,
    learning_stage_index: RwSignal<Option<u8>>,
) {
    learning_paths_open.set(false);
    learning_paths_detail.set(false);
    restore_learning_paths_focus();
    pending_path_load.set(Some(path_id.to_string()));
    active_pathway.set(Some(path_id.to_string()));
    learning_stage_index.set(stage_index);
    let url = format!("public/exercises/rudiments/{exercise_id}.mid");
    let title = learning_paths::catalogue_entry(exercise_id)
        .map(|entry| entry.title.clone())
        .unwrap_or_else(|| exercise_id.to_string());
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
            .get_element_by_id("learning-paths-dialog")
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
        let scroll_top = modal.scroll_top() as f64;
        let viewport_height = modal.client_height() as f64;
        let top = element_rect.top() - modal_rect.top() + scroll_top;
        let bottom = top + element_rect.height();
        // A section taller than the modal (a whole stage) can never fit
        // inside the viewport: bottom-aligning it would scroll past its
        // header, status and first steps to its tail. Top-align such
        // sections instead (issue 761); small elements keep nearest-style
        // alignment.
        if element_rect.height() > viewport_height || top < scroll_top {
            modal.set_scroll_top((top - 8.0).max(0.0).round() as i32);
        } else if bottom > scroll_top + viewport_height {
            modal.set_scroll_top((bottom - viewport_height).round() as i32);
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

/// Brings a stage section into view inside the modal after it has rendered,
/// without scrolling the page behind. The modal is the single scroll region
/// (issue 761), so the section itself never scrolls separately. When the
/// recommendation block, the section's header and its first steps fit in one
/// viewport, the modal aligns to the recommendation so the learner sees both
/// what to play next and where they are at a glance; a section too tall to
/// share the viewport with the recommendation falls back to the shared
/// helper, which top-aligns it rather than hiding its header behind its own
/// tail.
fn scroll_stage_map_stage_into_view(stage: u8) {
    let element_id = format!("stage-map-stage-{stage}");
    let callback = Closure::once_into_js(move || {
        let Some(document) = web_sys::window().and_then(|window| window.document()) else {
            return;
        };
        let Some(modal) = document
            .get_element_by_id("learning-paths-dialog")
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
        let context = modal
            .query_selector(".stage-map-recommendation")
            .ok()
            .flatten()
            .zip(element.query_selector(".stage-map-step").ok().flatten());
        let Some((recommendation, first_step)) = context else {
            // No recommendation or steps to line up: plain element scroll.
            scroll_modal_element_into_view(&element_id);
            return;
        };
        let modal_rect = modal.get_bounding_client_rect();
        let scroll_top = modal.scroll_top() as f64;
        let client_height = modal.client_height() as f64;
        let to_content_top = |rect: &web_sys::DomRect| rect.top() - modal_rect.top() + scroll_top;
        let recommendation_rect = recommendation.get_bounding_client_rect();
        let recommendation_top = to_content_top(&recommendation_rect);
        let recommendation_bottom = recommendation_top + recommendation_rect.height();
        let stage_top = to_content_top(&element.get_bounding_client_rect());
        let first_step_rect = first_step.get_bounding_client_rect();
        let first_step_bottom = to_content_top(&first_step_rect) + first_step_rect.height();
        // The recommendation, the stage header and the first steps are
        // already on screen together: leave the modal where it is.
        if recommendation_top >= scroll_top
            && recommendation_bottom <= scroll_top + client_height
            && stage_top >= scroll_top
            && first_step_bottom <= scroll_top + client_height
        {
            return;
        }
        // Aligning the recommendation to the top of the viewport keeps the
        // stage's header and first steps visible below it: scroll there so
        // "what to play next" and "where you are" stay on screen together.
        let recommendation_scroll = (recommendation_top - 8.0).max(0.0).round() as i32;
        if first_step_bottom <= recommendation_scroll as f64 + client_height {
            modal.set_scroll_top(recommendation_scroll);
            return;
        }
        // The section is too tall to share the viewport with the
        // recommendation: use the shared element scroll, which top-aligns
        // taller-than-viewport sections.
        scroll_modal_element_into_view(&element_id);
    });
    if let Some(window) = web_sys::window() {
        let _ = window.request_animation_frame(callback.unchecked_ref());
    }
}

/// Installs the roadmap's two watchers: bring the next recommended step (or
/// focused stage) into view whenever a roadmap opens or changes, and return to
/// the overview when the modal closes.
pub(super) fn install_roadmap_effects(
    learning_paths_open: RwSignal<bool>,
    learning_paths_detail: RwSignal<bool>,
    selected_learning_path: RwSignal<String>,
    focused_stage: RwSignal<Option<u8>>,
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
            if path_id == learning_paths::STAGE_JOURNEY_ID {
                let target = focused_stage.get_untracked().or_else(|| {
                    learning_paths::next_recommended_step(&path_id, &history.get_untracked())
                        .map(|step| step.stage_index as u8)
                });
                if let Some(stage) = target {
                    scroll_stage_map_stage_into_view(stage);
                }
            } else {
                let next =
                    learning_paths::next_recommended_step(&path_id, &history.get_untracked());
                if let Some(position) = next.map(|step| step.position) {
                    scroll_learning_path_step_into_view(position);
                }
            }
        }
    });
    // Closing the modal always returns to the path overview and drops any
    // one-open return focus so the next open follows the current recommendation.
    Effect::new(move |_| {
        if !learning_paths_open.get() {
            learning_paths_detail.set(false);
            focused_stage.set(None);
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
    pub(super) selected_learning_path: RwSignal<String>,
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
    pub(super) focused_stage: RwSignal<Option<u8>>,
    pub(super) learning_stage_index: RwSignal<Option<u8>>,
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
        selected_learning_path,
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
        focused_stage,
        learning_stage_index,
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
        // Z03b: the journey's results context can return directly to the stage
        // map focused on the stage of the exercise that just finished.
        let journey_stage = if path_id == learning_paths::STAGE_JOURNEY_ID {
            learning_stage_index.get().or_else(|| {
                learning_paths::path_steps(&path_id).and_then(|steps| {
                    steps
                        .iter()
                        .find(|step| step.exercise_id == session.exercise_id.as_str())
                        .map(|step| step.stage_index as u8)
                })
            })
        } else {
            None
        };
        let make_return = move || {
            journey_stage
                .map(|stage| {
                    let cancel_for_return = cancel.get_value();
                    let return_path = path_id.clone();
                    view! {
                      <button class="learning-path-stage-return" on:click=move |_|{
                        cancel_for_return();
                        result_modal_open.set(false);
                        result_dismiss_after_ms.set(f64::INFINITY);
                        focused_stage.set(Some(stage));
                        selected_learning_path.set(return_path.clone());
                        learning_paths_detail.set(true);
                        learning_paths_open.set(true);
                        focus_learning_paths_close();
                      }>{format!("Back to stage map \u{b7} Stage {stage}")}</button>
                    }
                    .into_any()
                })
                .unwrap_or_else(|| ().into_any())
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
                {make_return()}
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
                {make_return()}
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
                {make_return()}
                <button on:click=move |_|{result_modal_open.set(false);result_dismiss_after_ms.set(f64::INFINITY);learning_paths_detail.set(true);learning_paths_open.set(true);focus_learning_paths_close();}>"Open learning paths"</button>
              </aside>
            }.into_any()
        }
    }
}

fn skill_label(skill: SkillTag) -> String {
    let text = skill.as_str().replace('-', " ");
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
        None => String::new(),
    }
}

fn recommendation_status_label(status: RecommendationStatus) -> &'static str {
    match status {
        RecommendationStatus::NoHistory => "Start at the beginning",
        RecommendationStatus::PartialEvidence => "Continue the published stages",
        RecommendationStatus::Complete => "All published stages complete",
        RecommendationStatus::SkippedStage => "Earlier stage evidence needed",
        RecommendationStatus::UnavailableEquipment => "Equipment unavailable for the next step",
        RecommendationStatus::InsufficientData => "Not enough valid saved evidence",
    }
}

fn recommendation_status_slug(status: RecommendationStatus) -> &'static str {
    match status {
        RecommendationStatus::NoHistory => "not-started",
        RecommendationStatus::PartialEvidence => "in-progress",
        RecommendationStatus::Complete => "complete",
        RecommendationStatus::SkippedStage => "needs-evidence",
        RecommendationStatus::UnavailableEquipment => "unavailable",
        RecommendationStatus::InsufficientData => "insufficient",
    }
}

fn outcome_status_label(status: OutcomeEvidenceStatus) -> &'static str {
    match status {
        OutcomeEvidenceStatus::Gap => "Gap",
        OutcomeEvidenceStatus::NotStarted => "Not started",
        OutcomeEvidenceStatus::InProgress => "In progress",
        OutcomeEvidenceStatus::Met => "Met",
    }
}

fn outcome_status_slug(status: OutcomeEvidenceStatus) -> &'static str {
    match status {
        OutcomeEvidenceStatus::Gap => "gap",
        OutcomeEvidenceStatus::NotStarted => "not-started",
        OutcomeEvidenceStatus::InProgress => "in-progress",
        OutcomeEvidenceStatus::Met => "met",
    }
}

/// Z03b: the published stage map. It renders only the resolved published
/// prefix from `stage_programme`, keeps named stage outcomes separate from the
/// pool-wide weighted skill percentages, and offers an explicit direct start
/// (with advisory override text) for every step. Rendering reads saved history
/// only; it never runs inside the playback clock and never writes attempts.
/// Issue 761: the modal is the single scroll region and each stage reads like
/// the other pathways' sections — header, progress, steps — with outcome,
/// skill, equipment and advisory detail behind explicit `<details>`
/// disclosures instead of everything rendered up front.
#[allow(clippy::too_many_arguments)]
fn stage_map_detail(
    definition: &'static learning_paths::LearningPathDefinition,
    history_value: Vec<SessionRecord>,
    current_exercise_id: String,
    active: bool,
    focused_stage: Option<u8>,
    learning_paths_open: RwSignal<bool>,
    learning_paths_detail: RwSignal<bool>,
    pending_path_load: RwSignal<Option<String>>,
    active_pathway: RwSignal<Option<String>>,
    learning_path_origin: RwSignal<Option<String>>,
    learning_stage_index: RwSignal<Option<u8>>,
    touch_pathway: StoredValue<Rc<dyn Fn()>, LocalStorage>,
) -> impl IntoView {
    let view = stage_programme::stage_map_view(
        stage_programme::stage_programme(),
        &history_value,
        &learning_paths::ALL_EQUIPMENT,
    );
    let progress_text = learning_paths::path_progress(definition.id, &history_value)
        .map(|progress| {
            format!(
                "{} of {} completed \u{b7} {:.0}% complete",
                progress.completed_steps, progress.total_steps, progress.percent
            )
        })
        .unwrap_or_default();
    let complete = learning_paths::path_complete(definition.id, &history_value);
    let exit_title = definition.title;
    let recommendation = &view.recommendation;
    let rec_status_label = recommendation_status_label(recommendation.status);
    let rec_status_slug = recommendation_status_slug(recommendation.status);
    let mut reasons = recommendation.reasons.clone();
    reasons.extend(recommendation.next_steps.iter().cloned());
    reasons.extend(recommendation.equipment_advice.iter().cloned());
    reasons.extend(recommendation.tempo_advice.iter().cloned());
    reasons.extend(recommendation.context_advice.iter().cloned());
    reasons.extend(recommendation.placement.advisory_reasons.iter().cloned());

    let missing_evidence = recommendation
        .earliest_incomplete_stage
        .and_then(|number| view.stages.iter().find(|stage| stage.stage == number))
        .map(|stage| {
            let mut items = Vec::new();
            for outcome in &stage.outcomes {
                if outcome.status == OutcomeEvidenceStatus::Met {
                    continue;
                }
                for id in &outcome.eligible_ids {
                    if outcome.completed_ids.contains(id) {
                        continue;
                    }
                    let attempted = outcome.attempted_ids.contains(id);
                    let title = learning_paths::catalogue_entry(id)
                        .map(|entry| entry.title.clone())
                        .unwrap_or_else(|| id.clone());
                    items.push(format!(
                        "Stage {} outcome {}: {} ({}).",
                        stage.stage,
                        outcome.outcome_key,
                        title,
                        if attempted {
                            "attempted, below three gold stars"
                        } else {
                            "not attempted"
                        }
                    ));
                }
            }
            items
        })
        .unwrap_or_default();

    let recommended_view = recommendation
        .recommendation
        .clone()
        .map(|rec_step| {
            let title = learning_paths::catalogue_entry(rec_step.step.exercise_id)
                .map(|entry| entry.title.clone())
                .unwrap_or_else(|| rec_step.step.exercise_id.to_string());
            let load_path = rec_step.step.path_id;
            let load_exercise = rec_step.step.exercise_id;
            let stage_index = Some(rec_step.step.stage_index as u8);
            let outcome = rec_step
                .outcome_key
                .clone()
                .map(|key| format!("Named outcome: {key}"));
            view! {
              <div class="stage-map-next">
                <span class="stage-map-next-label">"Recommended next"</span>
                <strong>{title.clone()}</strong>
                {outcome.map(|text| view! { <small>{text}</small> })}
                <button class="primary learning-path-continue" type="button" aria-label=format!("Start {title}") on:click=move |_|load_bundled_path_step(load_path,load_exercise,stage_index,learning_paths_open,learning_paths_detail,pending_path_load,active_pathway,learning_stage_index)>{format!("Start {title}")}</button>
              </div>
            }
            .into_any()
        })
        .unwrap_or_else(|| ().into_any());

    let override_view = recommendation
        .override_launch
        .clone()
        .map(|launch| {
            let title = learning_paths::catalogue_entry(launch.step.exercise_id)
                .map(|entry| entry.title.clone())
                .unwrap_or_else(|| launch.step.exercise_id.to_string());
            let load_path = launch.step.path_id;
            let load_exercise = launch.step.exercise_id;
            let stage_index = Some(launch.step.stage_index as u8);
            let advisory = if launch.advisory_reasons.is_empty() {
                "Start anyway if you want to try this step early; no completion is recorded until you play.".to_string()
            } else {
                launch.advisory_reasons.join(" ")
            };
            view! {
              <div class="stage-map-override">
                <p class="stage-map-advisory">{advisory}</p>
                <button class="learning-path-continue" type="button" aria-label=format!("Start anyway \u{b7} {title}") on:click=move |_|load_bundled_path_step(load_path,load_exercise,stage_index,learning_paths_open,learning_paths_detail,pending_path_load,active_pathway,learning_stage_index)>{format!("Start anyway \u{b7} {title}")}</button>
              </div>
            }
            .into_any()
        })
        .unwrap_or_else(|| ().into_any());

    let stages_view = view
        .stages
        .iter()
        .map(|stage| {
            let stage_status = if stage.complete {
                "Complete"
            } else if stage.completed_primary_ids > 0
                || stage.steps.iter().any(|step| step.attempted)
            {
                "In progress"
            } else {
                "Not started"
            };
            let stage_slug = if stage.complete {
                "complete"
            } else if stage.completed_primary_ids > 0
                || stage.steps.iter().any(|step| step.attempted)
            {
                "in-progress"
            } else {
                "not-started"
            };
            let focused = focused_stage == Some(stage.stage);
            let is_current = stage
                .steps
                .iter()
                .any(|step| step.step.exercise_id == current_exercise_id.as_str());
            let stage_class = format!(
                "stage-map-stage{}{}",
                if focused { " focused" } else { "" },
                if is_current { " current" } else { "" }
            );
            let stage_number = stage.stage;
            let stage_title = stage.title.clone();
            let primary_progress = format!(
                "{} of {} primary exercises complete",
                stage.completed_primary_ids, stage.total_primary_ids
            );
            let outcomes_view = stage
                .outcomes
                .iter()
                .map(|outcome| {
                    let status_label = outcome_status_label(outcome.status);
                    let status_slug = outcome_status_slug(outcome.status);
                    let missing: Vec<String> = outcome
                        .eligible_ids
                        .iter()
                        .filter(|id| !outcome.completed_ids.contains(id))
                        .map(|id| {
                            let attempted = outcome.attempted_ids.contains(id);
                            let title = learning_paths::catalogue_entry(id)
                                .map(|entry| entry.title.clone())
                                .unwrap_or_else(|| id.clone());
                            format!(
                                "{} ({})",
                                title,
                                if attempted {
                                    "attempted, below three gold stars"
                                } else {
                                    "not attempted"
                                }
                            )
                        })
                        .collect();
                    let missing_text = if missing.is_empty() {
                        None
                    } else {
                        Some(format!("Missing evidence: {}.", missing.join("; ")))
                    };
                    let count_text = format!(
                        "{} of {} eligible exercises complete",
                        outcome.completed_ids.len(),
                        outcome.eligible_ids.len()
                    );
                    let statement = outcome.statement.clone();
                    view! {
                      <div class=format!("stage-map-outcome {}", status_slug)>
                        <div class="stage-map-outcome-main">
                          <strong>{statement}</strong>
                          <span>{count_text}</span>
                        </div>
                        <span class=format!("stage-map-status {}", status_slug)>{status_label}</span>
                        {missing_text.map(|text| view! { <small class="stage-map-missing">{text}</small> })}
                      </div>
                    }
                })
                .collect_view();

            let skills_text = stage
                .skills
                .iter()
                .map(|skill| {
                    format!(
                        "{}: {} of {} ({:.0}%)",
                        skill_label(skill.skill),
                        skill.completed_primary_ids,
                        skill.total_primary_ids,
                        skill.percent
                    )
                })
                .collect::<Vec<_>>()
                .join(" \u{b7} ");

            let steps_view = stage
                .steps
                .iter()
                .map(|step: &StageMapStep| {
                    let title = step.title.clone();
                    // A revisit references prior mastery rather than claiming
                    // its changed demand was completed (issue 779).
                    let revisit = step.step.role == Some(learning_paths::StageOccurrenceRole::Revisit);
                    let status_label = if revisit {
                        if step.stars > 0 {
                            format!("Optional revisit \u{b7} prior best {} of 3 gold stars", step.stars)
                        } else {
                            "Optional revisit".to_string()
                        }
                    } else if step.completed {
                        "Complete".to_string()
                    } else if step.attempted {
                        format!("In progress \u{b7} {} of 3 gold stars", step.stars)
                    } else {
                        "Not started".to_string()
                    };
                    let status_slug = if revisit {
                        if step.stars > 0 { "in-progress" } else { "not-started" }
                    } else if step.completed {
                        "complete"
                    } else if step.attempted {
                        "in-progress"
                    } else {
                        "not-started"
                    };
                    let step_class = format!("stage-map-step {}", status_slug);
                    let role = step.role_label;
                    let override_label = if step.override_required {
                        "Advisory override available"
                    } else {
                        "Recommended next"
                    };
                    let outcome_text = step
                        .outcome_statement
                        .clone()
                        .map(|text| format!("Named outcome: {text}"));
                    let objective = step
                        .revisit_objective
                        .clone()
                        .map(|text| format!("Revisit objective: {text}"));
                    let changed = step
                        .changed_demand
                        .clone()
                        .map(|text| format!("Changed demand: {text}"));
                    let required: Vec<&str> = step
                        .equipment_required
                        .iter()
                        .map(|equipment| stage_programme::equipment_label(*equipment))
                        .collect();
                    let required_text = if required.is_empty() {
                        "Required equipment: none".to_string()
                    } else {
                        format!("Required equipment: {}.", required.join(", "))
                    };
                    let missing: Vec<&str> = step
                        .equipment_missing
                        .iter()
                        .map(|equipment| stage_programme::equipment_label(*equipment))
                        .collect();
                    let missing_text = if missing.is_empty() {
                        None
                    } else {
                        Some(format!("Unavailable equipment: {}.", missing.join(", ")))
                    };
                    let alt = step.alternative_note.clone();
                    let advisory = if step.advisory_reasons.is_empty() {
                        None
                    } else {
                        Some(step.advisory_reasons.join(" "))
                    };
                    let load_path = step.step.path_id;
                    let load_exercise = step.step.exercise_id;
                    let stage_index = Some(step.step.stage_index as u8);
                    let aria_label = if step.override_required {
                        format!("Start anyway \u{b7} {title} \u{b7} advisory override")
                    } else {
                        format!("Start anyway \u{b7} {title}")
                    };
                    let button_text = format!("Start anyway \u{b7} {title}");
                    view! {
                      <article class=step_class>
                        <div class="stage-map-step-main">
                          <div class="stage-map-step-head">
                            <strong>{title.clone()}</strong>
                            <span class=format!("stage-map-status {}", status_slug)>{status_label}</span>
                          </div>
                          <small>{format!("{} \u{b7} {override_label}", role)}</small>
                          // Issue 761: the step card stays scannable (title,
                          // status, role, launch); the supporting detail is
                          // an explicit on-demand disclosure.
                          <details class="stage-map-step-details">
                            <summary aria-label=format!("Details for {title}")>"Details"</summary>
                            {outcome_text.map(|text| view! { <p class="stage-map-step-outcome">{text}</p> })}
                            {objective.map(|text| view! { <p class="stage-map-step-note">{text}</p> })}
                            {changed.map(|text| view! { <p class="stage-map-step-note">{text}</p> })}
                            <p class="stage-map-step-equipment">{required_text}</p>
                            {missing_text.map(|text| view! { <p class="stage-map-unavailable">{text}</p> })}
                            {alt.map(|text| view! { <p class="stage-map-alternative">{text}</p> })}
                            {advisory.map(|text| view! { <p class="stage-map-advisory">{text}</p> })}
                          </details>
                        </div>
                        <button class="learning-path-continue stage-map-start" type="button" aria-label=aria_label on:click=move |_|load_bundled_path_step(load_path,load_exercise,stage_index,learning_paths_open,learning_paths_detail,pending_path_load,active_pathway,learning_stage_index)>{button_text}</button>
                      </article>
                    }
                })
                .collect_view();

            view! {
              <section id=format!("stage-map-stage-{stage_number}") class=stage_class aria-labelledby=format!("stage-map-stage-title-{stage_number}") aria-current=if focused { "true" } else { "false" }>
                <header class="stage-map-stage-head">
                  <h4 id=format!("stage-map-stage-title-{stage_number}")>{format!("Stage {} \u{b7} {}", stage_number, stage_title)}</h4>
                  <span class=format!("stage-map-status {}", stage_slug)>{stage_status}</span>
                </header>
                <p class="stage-map-stage-progress">{primary_progress}</p>
                // Issue 761: a stage reads like the other pathways' sections
                // — header, progress, steps. Outcomes and per-skill focus
                // stay available as on-demand disclosures.
                <div class="stage-map-steps" aria-label=format!("Stage {stage_number} steps")>
                  <h5>"Steps"</h5>
                  {steps_view}
                </div>
                <details class="stage-map-outcomes">
                  <summary><h5>"Stage outcomes"</h5></summary>
                  {outcomes_view}
                </details>
                <details class="stage-map-skills">
                  <summary><h5>"Stage skill focus"</h5></summary>
                  <p>{skills_text}</p>
                </details>
              </section>
            }
        })
        .collect_view();

    let pool_skills_view = view
        .pool_skill_mastery
        .iter()
        .map(|mastery| {
            view! {
              <li>
                <span>{skill_label(mastery.skill)}</span>
                <strong>{format!("{:.0}% \u{b7} {} of {} pool exercises", mastery.percent, mastery.completed, mastery.exercises)}</strong>
              </li>
            }
        })
        .collect_view();

    view! {
      <div class="learning-path-detail stage-map-detail">
        <div class="learning-path-detail-head">
          <button class="learning-path-back" type="button" aria-label="Back to all paths" on:click=move |_|learning_paths_detail.set(false)>"\u{2190} All paths"</button>
          {if active {
            view! { <button class="learning-path-exit" type="button" aria-label=format!("Exit Pathway \u{b7} {exit_title}") on:click=move |_|{
              touch_pathway.get_value()();
              active_pathway.set(None);
              learning_path_origin.set(None);
              learning_paths_detail.set(false);
              focus_learning_paths_close();
            }>"Exit Pathway"</button> }.into_any()
          } else { ().into_any() }}
        </div>
        <h3>{definition.title}</h3>
        <p class="learning-path-progress" role="status">{progress_text}</p>
        {if complete { view! { <p class="learning-path-complete" role="status">"Every published stage is complete. Later stages stay unavailable until published; replay any step to maintain it."</p> }.into_any() } else { ().into_any() }}
        <section class="stage-map-recommendation" aria-labelledby="stage-map-recommendation-title">
          <div class="stage-map-recommendation-head">
            <h4 id="stage-map-recommendation-title">"Current recommendation"</h4>
            <span class=format!("stage-map-status {}", rec_status_slug)>{rec_status_label}</span>
          </div>
          {recommended_view}
          {override_view}
          // Issue 761: the recommendation keeps the next step and its
          // override in plain sight; the reasoning and the missing-evidence
          // register are explicit on-demand disclosures.
          <details class="stage-map-why">
            <summary><h5>"Why"</h5></summary>
            <ul>{reasons.into_iter().map(|reason| view! { <li>{reason}</li> }).collect_view()}</ul>
          </details>
          <details class="stage-map-missing-block">
            <summary><h5>"Missing evidence"</h5></summary>
            {if missing_evidence.is_empty() {
              view! { <p>"No missing outcome evidence for the current stage."</p> }.into_any()
            } else {
              view! { <ul>{missing_evidence.into_iter().map(|item| view! { <li>{item}</li> }).collect_view()}</ul> }.into_any()
            }}
          </details>
        </section>
        <div id="stage-map-stage-list" class="stage-map-stage-list">
          {stages_view}
        </div>
        <details class="stage-map-pool-skills">
          <summary><h5 id="stage-map-pool-skills-title">"Pool-wide skill mastery (weighted \u{2014} not stage completion)"</h5></summary>
          <ul>{pool_skills_view}</ul>
        </details>
      </div>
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
    pub(super) focused_stage: RwSignal<Option<u8>>,
    pub(super) learning_stage_index: RwSignal<Option<u8>>,
    pub(super) touch_pathway: StoredValue<Rc<dyn Fn()>, LocalStorage>,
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
        focused_stage,
        learning_stage_index,
        touch_pathway,
    } = inputs;
    move || {
        if learning_paths_open.get() {
            view!{
              <div class="stats-backdrop" on:click=move |_|{learning_paths_open.set(false);restore_learning_paths_focus();}>
                <section id="learning-paths-dialog" class=move || if learning_paths_detail.get() && selected_learning_path.get()==learning_paths::STAGE_JOURNEY_ID{"stats-modal learning-paths-modal stage-map-modal"}else{"stats-modal learning-paths-modal"} role="dialog" aria-modal="true" aria-labelledby="learning-paths-title" on:click=|event|event.stop_propagation() on:keydown=move |event:web_sys::KeyboardEvent|{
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
                    if path_id==learning_paths::STAGE_JOURNEY_ID{
                      let active=active_pathway.get().as_deref()==Some(path_id.as_str());
                      return stage_map_detail(definition,history_value,current_exercise_id.to_string(),active,focused_stage.get(),learning_paths_open,learning_paths_detail,pending_path_load,active_pathway,learning_path_origin,learning_stage_index,touch_pathway).into_any();
                    }
                    let steps=learning_paths::path_steps(&path_id).unwrap_or_default();
                    let next=learning_paths::next_recommended_step(&path_id,&history_value);
                    let complete=learning_paths::path_complete(&path_id,&history_value);
                    let progress=learning_paths::path_progress(&path_id,&history_value);
                    view!{
                      <div class="learning-path-detail">
                        <div class="learning-path-detail-head">
                          <button class="learning-path-back" aria-label="Back to all paths" on:click=move |_|learning_paths_detail.set(false)>"\u{2190} All paths"</button>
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
                              touch_pathway.get_value()();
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
                                  let revisit=step.role==Some(learning_paths::StageOccurrenceRole::Revisit);
                                  let status_label=if revisit{
                                    "Optional revisit"
                                  }else{match status{
                                    learning_paths::StepStatus::Completed=>"Completed",
                                    learning_paths::StepStatus::Attempted{..}=>"In progress",
                                    _=>"Not attempted",
                                  }};
                                  let meta=match step.pas_number{Some(number)=>format!("\u{b7} PAS {number}"),None=>String::new()};
                                  let label=if revisit{
                                    format!("{}: optional revisit, prior best {stars} of 3 gold stars; its changed demand is not counted as completed",entry.title)
                                  }else{match status{
                                    learning_paths::StepStatus::Completed=>format!("{}: completed, best result 3 of 3 gold stars",entry.title),
                                    learning_paths::StepStatus::Attempted{best_stars}=>format!("{}: in progress, best result {best_stars} of 3 gold stars",entry.title),
                                    _=>format!("{}: not attempted",entry.title),
                                  }};
                                  let label=if recommended{format!("{label}, up next")}else{label};
                                  let label=if is_current{format!("{label}, currently loaded in the workspace")}else{label};
                                  let load_exercise=step.exercise_id;
                                  let load_path=step.path_id;
                                  let load_stage=step.stage_index as u8;
                                  Some(view!{
                                    <button id=step_id class=class type="button" aria-current=if recommended{"true"}else{"false"} aria-label=label.clone() title=label.clone() on:click=move |_|load_bundled_path_step(load_path,load_exercise,Some(load_stage),learning_paths_open,learning_paths_detail,pending_path_load,active_pathway,learning_stage_index)>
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
                            let load_stage=next_step.stage_index as u8;
                            let title=learning_paths::catalogue_entry(next_step.exercise_id).map(|entry|entry.title.clone()).unwrap_or_else(||next_step.exercise_id.to_string());
                            view!{<button class="primary learning-path-continue" on:click=move |_|load_bundled_path_step(load_path,load_exercise,Some(load_stage),learning_paths_open,learning_paths_detail,pending_path_load,active_pathway,learning_stage_index)>{format!("Practise {title}")}</button>}.into_any()
                          }else if let Some(first)=steps.first(){
                            let load_path=first.path_id;
                            let load_exercise=first.exercise_id;
                            let load_stage=first.stage_index as u8;
                            view!{<button class="primary learning-path-continue" on:click=move |_|load_bundled_path_step(load_path,load_exercise,Some(load_stage),learning_paths_open,learning_paths_detail,pending_path_load,active_pathway,learning_stage_index)>"Replay from the start"</button>}.into_any()
                          }else{().into_any()}}
                        </footer>
                      </div>
                    }.into_any()
                  }else{
                    view!{
                      <div class="learning-path-overview">
                        // Issue 761: Zero to Hero leads the learning-path
                        // list, ahead of the five focused paths.
                        {std::iter::once(learning_paths::stage_journey_definition()).chain(learning_paths::learning_paths().iter()).map(|definition|{
                          let path_id=definition.id;
                          view!{
                            <article class=if path_id==learning_paths::STAGE_JOURNEY_ID{"learning-path-card stage-journey-card"}else{"learning-path-card"}>
                              <h3>{definition.title}</h3>
                              <p>{definition.description}</p>
                              <div class="learning-path-card-meta">
                                {move || {let progress=learning_paths::path_progress(path_id,&history.get());view!{<span class="learning-path-progress" role="status">{progress.map(|progress|format!("{} of {} completed \u{b7} {:.0}% complete",progress.completed_steps,progress.total_steps,progress.percent)).unwrap_or_default()}</span>}.into_any()}}
                                {move || {let percent=learning_paths::path_progress(path_id,&history.get()).map(|progress|progress.percent).unwrap_or(0.0);view!{<span class="learning-path-bar" aria-hidden="true"><i style=move || format!("width:{:.0}%",percent)></i></span>}.into_any()}}
                              </div>
                              <button class="learning-path-continue" aria-label=format!("Continue {}",definition.title) on:click=move |_|{touch_pathway.get_value()();selected_learning_path.set(path_id.to_string());selected_learning_path_saved.set(true);active_pathway.set(Some(path_id.to_string()));focused_stage.set(None);learning_paths_detail.set(true);}>"Continue"</button>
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
