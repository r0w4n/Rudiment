//! Coach practice prompts: the settled-attempt diagnosis and the focused
//! repetition trial.
//!
//! Both are presentation plus their existing button handlers. The learning
//! state, policy and trial session remain authoritative elsewhere; this module
//! only reaches them through the handles the application passes in.

use std::{cell::RefCell, rc::Rc};

use leptos::prelude::*;
use rudiment_core::Exercise;
use rudiment_core::learning::{
    DiagnosisChoice, DiagnosisPolicy, DiagnosisRecommendation, ReassessmentVerdict, TrialSession,
};
use rudiment_core::precision::context_cap_ms;

use crate::{
    CallbackSlot, TrialBegin,
    coach_observation::{diagnosis_prompt_key, diagnosis_recommendation_identity},
    coach_trial::{TrialPrompt, resolve_practice_tolerance, restore_metronome_support},
};

/// Free captures of the settled-attempt diagnosis prompt.
pub(super) struct DiagnosisInputs {
    /// Recovery B: prompts are Coach-only. Coach off is silent practice.
    pub(super) adaptive_mode: RwSignal<bool>,
    pub(super) diagnosis_prompt: RwSignal<Option<DiagnosisRecommendation>>,
    pub(super) trial_begin_view: StoredValue<CallbackSlot<TrialBegin>, LocalStorage>,
    pub(super) pending_trial_view:
        StoredValue<Rc<RefCell<Option<DiagnosisRecommendation>>>, LocalStorage>,
    pub(super) phase: RwSignal<String>,
    pub(super) diagnosis_policy_view: StoredValue<Rc<RefCell<DiagnosisPolicy>>, LocalStorage>,
    pub(super) save_diagnosis_view: StoredValue<Rc<dyn Fn()>, LocalStorage>,
    pub(super) diagnosis_dismissed_key: RwSignal<Option<String>>,
    pub(super) diagnosis_run_dismissed: RwSignal<Option<String>>,
}

/// #361: a lightweight, dismissible diagnosis at the settled attempt boundary.
/// It never changes tempo, metronome or precision, never offers an automated
/// cycle (that is part 2), and routes practice through the existing manual bar
/// selection.
pub(super) fn diagnosis_view(inputs: DiagnosisInputs) -> impl IntoView {
    let DiagnosisInputs {
        adaptive_mode,
        diagnosis_prompt,
        trial_begin_view,
        pending_trial_view,
        phase,
        diagnosis_policy_view,
        save_diagnosis_view,
        diagnosis_dismissed_key,
        diagnosis_run_dismissed,
    } = inputs;
    view! {
      {move || adaptive_mode.get().then(|| diagnosis_prompt.get().map(|recommendation| {
        let range = recommendation.range;
        let explanation = recommendation.explanation.clone();
        let start_trial = {
          let recommendation = recommendation.clone();
          let begin_view = trial_begin_view;
          let pending_view = pending_trial_view;
          move |_| {
            let begin = begin_view.get_value().borrow().as_ref().cloned();
            let Some(begin) = begin else { return; };
            if matches!(
              phase.get_untracked().as_str(),
              "running" | "count_in" | "starting"
            ) {
              // Never mutate the live attempt: the next musical
              // boundary starts the focused cycle.
              *pending_view.get_value().borrow_mut() =
                Some(recommendation.clone());
            } else {
              begin(recommendation.clone());
            }
          }
        };
        let dismiss = {
          let recommendation = recommendation.clone();
          let policy = diagnosis_policy_view.get_value();
          let save = save_diagnosis_view.get_value();
          let pending_view = pending_trial_view;
          move |_| {
            pending_view.get_value().borrow_mut().take();
            policy.borrow_mut().choose(DiagnosisChoice::Dismiss, &recommendation);
            diagnosis_dismissed_key.set(Some(diagnosis_prompt_key(&recommendation)));
            diagnosis_run_dismissed
                .set(Some(diagnosis_recommendation_identity(&recommendation)));
            diagnosis_prompt.set(None);
            save();
          }
        };
        let disable = {
          let policy = diagnosis_policy_view.get_value();
          let save = save_diagnosis_view.get_value();
          let pending_view = pending_trial_view;
          move |_| {
            pending_view.get_value().borrow_mut().take();
            policy.borrow_mut().disable();
            diagnosis_prompt.set(None);
            save();
          }
        };
        view!{
          <aside class="diagnosis-prompt" role="region" aria-label="Practice suggestion">
            <strong class="diagnosis-heading">"A section keeps tripping you up"</strong>
            <span class="diagnosis-explanation">{explanation}</span>
            <div class="diagnosis-actions">
              <button class="primary" on:click=start_trial>{format!("Start focused practice: bars {}-{}", range.start + 1, range.end + 1)}</button>
              <button on:click=dismiss>"Dismiss"</button>
              <button on:click=disable>"Don't show again"</button>
            </div>
          </aside>
        }
      })).flatten()}
    }
}

/// Free captures of the focused repetition trial prompt.
pub(super) struct TrialInputs {
    /// Recovery B: prompts are Coach-only. Coach off is silent practice.
    pub(super) adaptive_mode: RwSignal<bool>,
    pub(super) trial_prompt: RwSignal<Option<TrialPrompt>>,
    pub(super) trial_session_view: StoredValue<Rc<RefCell<Option<TrialSession>>>, LocalStorage>,
    pub(super) save_diagnosis_view: StoredValue<Rc<dyn Fn()>, LocalStorage>,
    pub(super) exercise: RwSignal<Exercise>,
    pub(super) bpm: RwSignal<f64>,
    pub(super) selected_bars: RwSignal<Vec<usize>>,
    pub(super) loops: RwSignal<u8>,
    pub(super) repeat_bar_until_good: RwSignal<bool>,
    pub(super) trial_precision_hold: RwSignal<Option<f64>>,
    pub(super) precision_tolerance: RwSignal<f64>,
    pub(super) phase: RwSignal<String>,
    pub(super) selection_changed: RwSignal<bool>,
    pub(super) metronome: RwSignal<bool>,
    pub(super) subdivision: RwSignal<u8>,
}

/// #362: the focused trial. It reports familiarisation, the comparable clean
/// streak, competence, and the honest reassessment verdict; the learner always
/// decides whether to retry or exit, so the cycle never loops automatically.
pub(super) fn trial_view(inputs: TrialInputs) -> impl IntoView {
    let TrialInputs {
        adaptive_mode,
        trial_prompt,
        trial_session_view,
        save_diagnosis_view,
        exercise,
        bpm,
        selected_bars,
        loops,
        repeat_bar_until_good,
        trial_precision_hold,
        precision_tolerance,
        phase,
        selection_changed,
        metronome,
        subdivision,
    } = inputs;
    view! {
      {move || adaptive_mode.get().then(|| trial_prompt.get().map(|prompt| {
        let range = prompt.range();
        let (heading, note) = match &prompt {
          TrialPrompt::Practising { note, .. } => ("Focused practice", note.clone()),
          TrialPrompt::NotComparable { note, .. } => ("Conditions changed", note.clone()),
          TrialPrompt::Competent { note, .. } => ("Section competent", note.clone()),
          TrialPrompt::Reassessed { verdict, note, .. } => (
            match verdict {
              ReassessmentVerdict::Improved => "Reassessment: improved",
              ReassessmentVerdict::Comparable => "Reassessment: similar",
              ReassessmentVerdict::StillDifficult => "Reassessment: still difficult",
            },
            note.clone(),
          ),
        };
        let reassess = {
          let save = save_diagnosis_view.get_value();
          move |_| { trial_prompt.set(None); save(); }
        };
        let retry = {
          let session = trial_session_view.get_value();
          let save = save_diagnosis_view.get_value();
          move |_| {
            if let Some(session) = session.borrow_mut().as_mut() {
              let range = session.retry_focus();
              let held = session.hold().requested_ms();
              let required = session.acceptance().required_clean_attempts;
              let current_exercise = exercise.get_untracked();
              let cap = context_cap_ms(
                &current_exercise.hits,
                bpm.get_untracked(),
                &current_exercise.tempo_map,
              );
              selected_bars.set(range.bars().collect());
              // A retry is another single-pass focused run; the
              // original loop/repeat settings stay in the session for
              // restoration when the trial really ends.
              loops.set(session.single_pass_loops());
              repeat_bar_until_good.set(false);
              trial_precision_hold.set(Some(held));
              precision_tolerance.set(
                resolve_practice_tolerance(Some(held), None, cap).unwrap_or(held),
              );
              if phase.get_untracked() == "paused" {
                selection_changed.set(true);
              }
              trial_prompt.set(Some(TrialPrompt::Practising {
                range,
                clean_streak: 0,
                required,
                note: "Another focused round; metronome and tolerance support may change one step at a time on sustained evidence, with the reason shown, and tempo rises only on sustained success.".into(),
              }));
              save();
            }
          }
        };
        let exit = {
          let session = trial_session_view.get_value();
          let save = save_diagnosis_view.get_value();
          move |_| {
            if let Some(mut session) = session.borrow_mut().take() {
              let restored = session.cancel();
              selected_bars.set(restored.selection);
              loops.set(restored.loops);
              repeat_bar_until_good.set(restored.repeat_until_good);
              precision_tolerance.set(restored.tolerance_ms);
              bpm.set(restored.bpm);
              restore_metronome_support(
                restored.metronome,
                restored.subdivision,
                metronome,
                subdivision,
              );
              if phase.get_untracked() == "paused" {
                selection_changed.set(true);
              }
            }
            trial_precision_hold.set(None);
            trial_prompt.set(None);
            save();
          }
        };
        view!{
          <aside class="diagnosis-prompt" role="region" aria-label="Focused practice trial">
            <strong class="diagnosis-heading">{heading}</strong>
            <span class="diagnosis-explanation">{note}</span>
            <div class="diagnosis-actions">
              <button class="primary" on:click=retry>{format!("Practise bars {}-{} again", range.start + 1, range.end + 1)}</button>
              <button on:click=reassess>"Reassess full exercise"</button>
              <button on:click=exit>"Exit trial"</button>
            </div>
          </aside>
        }
      })).flatten()}
    }
}
