//! Pathway advancement: the automatic-advancement countdown armed after a
//! three-star pathway result and its presentation announcement.
//!
//! This module owns the countdown mechanics (deadline, cancellation
//! generation and tick chain) and the pathway-specific announcement text.
//! Scoring, exercise loading and the learning-path policy stay with their
//! existing owners.

use js_sys::Function;
use leptos::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::Closure;

use crate::pathway_ui::load_bundled_path_step;
use crate::{AdaptiveSplash, SessionRecord, dismiss_result, learning_paths, performance_now_ms};

/// Issue 181: the short, visible automatic-advancement countdown shown in the
/// results modal after a three-star pathway result. The manual "Next exercise"
/// action is available immediately and never has to wait for it.
pub(super) const PATH_ADVANCE_COUNTDOWN_MS: f64 = 5000.0;
/// Tick interval of the visible countdown; fast enough to render whole
/// seconds smoothly without doing meaningful per-tick work.
const PATH_ADVANCE_TICK_MS: i32 = 200;
/// Issue 284: how long the three-star success announcement stays visible over
/// the workspace after the results modal closes during the transition. Long
/// enough to read while the next exercise loads, then it clears itself so a
/// stale message never lingers into unrelated practice.
pub(super) const PATH_ADVANCE_ANNOUNCEMENT_MS: i32 = 6000;

/// Shared holder for a self-rechaining `setTimeout` callback closure.
type TimeoutClosureHolder = Rc<RefCell<Option<Closure<dyn Fn()>>>>;

/// Issue 181: drives the automatic-advancement countdown armed for a
/// three-star pathway result. The chain ticks the visible remaining seconds
/// and fires the shared advancement exactly once when the deadline passes.
/// `token`/`generation` are the cancellation mechanism: any manual selection,
/// pause, dismissal or new exercise load bumps the token, so a pending tick
/// sees a superseded generation and stops without firing - the countdown and
/// the manual action can therefore never advance twice.
pub(super) fn schedule_path_advance_tick(
    deadline_ms: f64,
    generation: u64,
    token: Rc<Cell<u64>>,
    remaining: RwSignal<Option<f64>>,
    fire: Rc<dyn Fn()>,
) {
    let holder: TimeoutClosureHolder = Rc::new(RefCell::new(None));
    let tick: Closure<dyn Fn()> = {
        let holder = holder.clone();
        let fire = fire.clone();
        Closure::new(move || {
            if token.get() != generation {
                return;
            }
            let now = performance_now_ms();
            if now >= deadline_ms {
                remaining.set(None);
                fire();
                return;
            }
            remaining.set(Some((deadline_ms - now) / 1000.0));
            if let Some(window) = web_sys::window() {
                let callback = holder
                    .borrow()
                    .as_ref()
                    .map(|closure| closure.as_ref().unchecked_ref::<js_sys::Function>().clone());
                if let Some(callback) = callback {
                    let _ = window.set_timeout_with_callback_and_timeout_and_arguments_0(
                        &callback,
                        PATH_ADVANCE_TICK_MS,
                    );
                }
            }
        })
    };
    *holder.borrow_mut() = Some(tick);
    if let Some(window) = web_sys::window() {
        let callback = holder
            .borrow()
            .as_ref()
            .map(|closure| closure.as_ref().unchecked_ref::<js_sys::Function>().clone());
        if let Some(callback) = callback {
            let _ = window.set_timeout_with_callback_and_timeout_and_arguments_0(&callback, 0);
        }
    }
}

impl AdaptiveSplash {
    /// Issue 284: the pathway advancement announcement, in the same
    /// short-heading-plus-detail presentation as the adaptive phase
    /// transitions. The destination is the actually selected next step.
    pub(super) fn path_advance(next_title: &str) -> Self {
        Self {
            heading: "Congratulations \u{2014} three stars!".into(),
            detail: format!("Moving on to {next_title}."),
        }
    }

    /// Issue 284: the distinct pathway-completion announcement for the final
    /// step's three-star result. It never implies another exercise or another
    /// path is starting.
    pub(super) fn path_complete(path_title: &str) -> Self {
        Self {
            heading: "Congratulations \u{2014} three stars!".into(),
            detail: format!("{path_title} complete \u{2014} every step earned."),
        }
    }
}

/// Free captures and shared signals the countdown is wired to.
pub(super) struct PathAdvanceInputs {
    pub(super) result_modal_open: RwSignal<bool>,
    pub(super) result_dismiss_after_ms: RwSignal<f64>,
    pub(super) historical_result: RwSignal<Option<SessionRecord>>,
    pub(super) stats_open: RwSignal<bool>,
    pub(super) learning_paths_open: RwSignal<bool>,
    pub(super) learning_paths_detail: RwSignal<bool>,
    pub(super) pending_path_load: RwSignal<Option<String>>,
    pub(super) active_pathway: RwSignal<Option<String>>,
    pub(super) learning_stage_index: RwSignal<Option<u8>>,
}

/// The countdown handles App still reads. Internal generation state stays in
/// this module so there is exactly one token, epoch, load flag and fire action.
pub(super) struct PathAdvanceBindings {
    pub(super) path_advance_target: RwSignal<Option<(&'static str, &'static str, u8)>>,
    pub(super) path_announcement: RwSignal<Option<AdaptiveSplash>>,
    pub(super) clear_path_announcement: Rc<dyn Fn()>,
    pub(super) show_path_announcement: Rc<dyn Fn(AdaptiveSplash)>,
    pub(super) clear_path_announcement_after: Rc<dyn Fn()>,
    pub(super) path_advance_load_flag: Rc<Cell<bool>>,
    pub(super) path_advance_paused: RwSignal<bool>,
    pub(super) path_advance_remaining: RwSignal<Option<f64>>,
    pub(super) cancel_path_advance: Rc<dyn Fn()>,
    pub(super) start_path_advance: Rc<dyn Fn(f64)>,
    pub(super) pause_path_advance: Rc<dyn Fn()>,
    pub(super) resume_path_advance: Rc<dyn Fn()>,
    pub(super) fire_path_advance: Rc<dyn Fn()>,
}

/// Constructs the automatic-advancement countdown and its announcement.
pub(super) fn init_path_advance(inputs: PathAdvanceInputs) -> PathAdvanceBindings {
    let PathAdvanceInputs {
        result_modal_open,
        result_dismiss_after_ms,
        historical_result,
        stats_open,
        learning_paths_open,
        learning_paths_detail,
        pending_path_load,
        active_pathway,
        learning_stage_index,
    } = inputs;
    let path_advance_token: Rc<Cell<u64>> = Rc::new(Cell::new(0));
    let path_advance_target: RwSignal<Option<(&'static str, &'static str, u8)>> =
        RwSignal::new(None);
    let path_advance_deadline: RwSignal<Option<f64>> = RwSignal::new(None);
    let path_advance_paused: RwSignal<bool> = RwSignal::new(false);
    let path_advance_remaining: RwSignal<Option<f64>> = RwSignal::new(None);
    // Issue 284: the shared success announcement for a qualifying three-star
    // pathway result. It reuses the adaptive transition presentation
    // (issue 208) and is shown prominently in the results modal while the
    // countdown runs, then — after the modal closes with the advancement —
    // stays visible over the workspace while the next exercise loads, before
    // clearing itself. Cancellation, pausing, dismissal, a new run or a
    // lower result clear it, so it never claims an advancement that is not
    // happening.
    let path_announcement: RwSignal<Option<AdaptiveSplash>> = RwSignal::new(None);
    // Guards the announcement's self-clear timer: every set or clear bumps
    // the epoch, so a superseded timer is inert and can never remove a newer
    // announcement.
    let path_announcement_epoch: Rc<Cell<u64>> = Rc::new(Cell::new(0));
    let clear_path_announcement: Rc<dyn Fn()> = {
        let announcement = path_announcement;
        let epoch = path_announcement_epoch.clone();
        Rc::new(move || {
            epoch.set(epoch.get() + 1);
            announcement.set(None);
        })
    };
    let show_path_announcement: Rc<dyn Fn(AdaptiveSplash)> = {
        let announcement = path_announcement;
        let epoch = path_announcement_epoch.clone();
        Rc::new(move |splash: AdaptiveSplash| {
            epoch.set(epoch.get() + 1);
            announcement.set(Some(splash));
        })
    };
    let clear_path_announcement_after: Rc<dyn Fn()> = {
        let epoch = path_announcement_epoch.clone();
        let clear = clear_path_announcement.clone();
        Rc::new(move || {
            let generation = epoch.get();
            let clear = clear.clone();
            let epoch = epoch.clone();
            let callback = Closure::once_into_js(move || {
                if epoch.get() == generation {
                    clear();
                }
            });
            if let Some(window) = web_sys::window() {
                let _ = window.set_timeout_with_callback_and_timeout_and_arguments_0(
                    callback.unchecked_ref::<Function>(),
                    PATH_ADVANCE_ANNOUNCEMENT_MS,
                );
            }
        })
    };

    // Issue 284: set when an advancement hands off to the shared bundled
    // file-load mechanism; the load callback re-states the announcement from
    // the exercise that actually loaded, so the message survives the
    // transition that load itself performs.
    let path_advance_load_flag: Rc<Cell<bool>> = Rc::new(Cell::new(false));

    let cancel_path_advance: Rc<dyn Fn()> = {
        let token = path_advance_token.clone();
        let clear_announcement = clear_path_announcement.clone();
        Rc::new(move || {
            token.set(token.get() + 1);
            path_advance_target.set(None);
            path_advance_deadline.set(None);
            path_advance_paused.set(false);
            path_advance_remaining.set(None);
            // Issue 284: a cancelled countdown must never leave an
            // announcement claiming an advancement that is no longer
            // happening.
            clear_announcement();
        })
    };
    // The single advancement entry point shared by the manual "Next exercise"
    // action and the countdown expiry: it dismisses the results modal and
    // loads the next step through the exact pathway load mechanism, which
    // re-asserts the active pathway and applies the issue 196 practice
    // initialisation (adaptive off, full bar selection, single pass).
    let fire_path_advance: Rc<dyn Fn()> = {
        let cancel = cancel_path_advance.clone();
        let load_flag = path_advance_load_flag.clone();
        Rc::new(move || {
            let Some((path_id, exercise_id, stage_index)) = path_advance_target.get_untracked()
            else {
                return;
            };
            // Exactly one advancement: bumping the token here supersedes a
            // racing countdown tick, and the guard keeps an already-dismissed
            // modal from advancing anything.
            cancel();
            if !result_modal_open.get_untracked() {
                return;
            }
            dismiss_result(
                result_modal_open,
                result_dismiss_after_ms,
                historical_result,
                stats_open,
                &cancel,
            );
            // Issue 284: the announcement is re-stated by the shared file-load
            // callback once the next exercise actually loaded (the same
            // callback would otherwise clear it as an exercise change), so
            // the success message stays visible across the transition and
            // then self-clears.
            load_flag.set(true);
            load_bundled_path_step(
                path_id,
                exercise_id,
                Some(stage_index),
                learning_paths_open,
                learning_paths_detail,
                pending_path_load,
                active_pathway,
                learning_stage_index,
            );
        })
    };
    // Arms (or re-arms, after a resume) the countdown chain at `delay_ms`.
    let start_path_advance: Rc<dyn Fn(f64)> = {
        let token = path_advance_token.clone();
        let fire = fire_path_advance.clone();
        Rc::new(move |delay_ms: f64| {
            let delay_ms = delay_ms.max(0.0);
            token.set(token.get() + 1);
            let generation = token.get();
            let deadline = performance_now_ms() + delay_ms;
            path_advance_deadline.set(Some(deadline));
            path_advance_paused.set(false);
            path_advance_remaining.set(Some(delay_ms / 1000.0));
            schedule_path_advance_tick(
                deadline,
                generation,
                token.clone(),
                path_advance_remaining,
                fire.clone(),
            );
        })
    };
    // Pausing stops the ticking chain by bumping the generation and freezes
    // the visible remaining time; the manual action stays available and the
    // countdown can be resumed or cancelled. Issue 284: while paused, the
    // announcement must not claim the learner is advancing, so it clears and
    // is re-stated on resume.
    let pause_path_advance: Rc<dyn Fn()> = {
        let token = path_advance_token.clone();
        let clear_announcement = clear_path_announcement.clone();
        Rc::new(move || {
            if path_advance_deadline.get_untracked().is_some()
                && !path_advance_paused.get_untracked()
            {
                token.set(token.get() + 1);
                path_advance_paused.set(true);
                if let Some(deadline) = path_advance_deadline.get_untracked() {
                    path_advance_remaining
                        .set(Some(((deadline - performance_now_ms()) / 1000.0).max(0.0)));
                }
                clear_announcement();
            }
        })
    };
    let resume_path_advance: Rc<dyn Fn()> = {
        let start = start_path_advance.clone();
        let fire = fire_path_advance.clone();
        let show = show_path_announcement.clone();
        Rc::new(move || {
            if !path_advance_paused.get_untracked() {
                return;
            }
            let remaining = path_advance_remaining.get_untracked().unwrap_or(0.0);
            path_advance_paused.set(false);
            if remaining <= 0.0 {
                fire();
            } else {
                start(remaining * 1000.0);
                // Issue 284: resuming re-arms the advancing claim from the
                // still-armed target.
                if let Some((_, exercise_id, _)) = path_advance_target.get_untracked() {
                    let next_title = learning_paths::catalogue_entry(exercise_id)
                        .map(|entry| entry.title.clone())
                        .unwrap_or_else(|| exercise_id.to_string());
                    show(AdaptiveSplash::path_advance(&next_title));
                }
            }
        })
    };
    PathAdvanceBindings {
        path_advance_target,
        path_announcement,
        clear_path_announcement,
        show_path_announcement,
        clear_path_announcement_after,
        path_advance_load_flag,
        path_advance_paused,
        path_advance_remaining,
        cancel_path_advance,
        start_path_advance,
        pause_path_advance,
        resume_path_advance,
        fire_path_advance,
    }
}

/// Inputs for the path-only tail of a finished run's result handling.
pub(super) struct PathAdvanceArmInputs {
    pub(super) fresh_stars: u8,
    pub(super) history: Vec<SessionRecord>,
    pub(super) learning_path_origin: Option<String>,
    pub(super) cancel: Rc<dyn Fn()>,
    pub(super) show: Rc<dyn Fn(AdaptiveSplash)>,
    pub(super) target: RwSignal<Option<(&'static str, &'static str, u8)>>,
    pub(super) start: Rc<dyn Fn(f64)>,
}

/// Issue 181: a three-star performance inside the pathway that initiated the
/// run arms the short, visible automatic-advancement countdown next to the
/// immediately available manual action. Any lower result, a finished path and
/// every non-path performance never arm it, so failed attempts cannot advance;
/// progress was saved exactly once by the caller and is untouched here.
pub(super) fn arm_after_result(inputs: PathAdvanceArmInputs) {
    let PathAdvanceArmInputs {
        fresh_stars,
        history,
        learning_path_origin,
        cancel,
        show,
        target,
        start,
    } = inputs;
    let next_step = learning_path_origin
        .as_deref()
        .and_then(|path_id| learning_paths::next_recommended_step(path_id, &history));
    // Issue 284: any non-qualifying outcome clears any leftover announcement
    // before a qualifying one is stated below.
    cancel();
    if fresh_stars == 3 {
        if let Some(step) = next_step {
            // Issue 284: acknowledge the three-star achievement and explain
            // the imminent next step - named from the actual selected target -
            // alongside the existing countdown.
            let next_title = learning_paths::catalogue_entry(step.exercise_id)
                .map(|entry| entry.title.clone())
                .unwrap_or_else(|| step.exercise_id.to_string());
            show(AdaptiveSplash::path_advance(&next_title));
            target.set(Some((
                step.path_id,
                step.exercise_id,
                step.stage_index as u8,
            )));
            start(PATH_ADVANCE_COUNTDOWN_MS);
        } else if let Some(path_id) = learning_path_origin.as_deref() {
            // Issue 284: the final step's three-star result completes the
            // whole pathway: a distinct congratulatory completion message that
            // never implies another exercise or another path is starting, and
            // no automatic path selection.
            let path_title = learning_paths::path(path_id)
                .map(|definition| definition.title.to_string())
                .unwrap_or_else(|| path_id.to_string());
            show(AdaptiveSplash::path_complete(&path_title));
        }
    }
}
