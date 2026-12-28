//! Coach presentation views: the drift cue, the phase splash and the adaptive
//! status line.
//!
//! These render changing teaching state only. The Coach toggle, settings help
//! and reset/stop plumbing stay in [`crate::App`].

use leptos::prelude::*;
use rudiment_core::timing_cue::TimingCue;

use crate::{AdaptiveSplash, coach_plan::CoachPlan, coach_status::AdaptiveStatus};

/// Free captures of the Coach drift cue and its polite live region.
pub(super) struct CoachCueInputs {
    pub(super) adaptive_mode: RwSignal<bool>,
    pub(super) coach_cue: RwSignal<TimingCue>,
}

/// Coach timing cue (issues 533, 638 and recovery B): a large action-first
/// speed-up or slow-down icon overlay with a short visible label. The icon and
/// label are pre-rendered while Coach is on and only its `data-cue` attribute
/// and label text change on a transition. A stable offset asks for placement
/// instead of a speed correction. It never takes pointer events and the polite
/// live region carries the equivalent instruction without announcing per hit.
pub(super) fn coach_cue_view(inputs: CoachCueInputs) -> impl IntoView {
    let CoachCueInputs {
        adaptive_mode,
        coach_cue,
    } = inputs;
    view! {
      {move || adaptive_mode.get().then(|| view!{
        <div class="coach-cue" data-cue=move || coach_cue.get().as_str() aria-hidden="true">
          <span class="coach-cue-icon" aria-hidden="true">
            {move || match coach_cue.get() {
              TimingCue::Rushing => view!{<svg viewBox="0 0 48 48" focusable="false" aria-hidden="true"><path d="M10 12 L24 26 L38 12 M10 24 L24 38 L38 24" fill="none" stroke="currentColor" stroke-width="6" stroke-linecap="round" stroke-linejoin="round"/></svg>}.into_any(),
              TimingCue::Dragging => view!{<svg viewBox="0 0 48 48" focusable="false" aria-hidden="true"><path d="M10 36 L24 22 L38 36 M10 24 L24 10 L38 24" fill="none" stroke="currentColor" stroke-width="6" stroke-linecap="round" stroke-linejoin="round"/></svg>}.into_any(),
              TimingCue::Placement => view!{<svg viewBox="0 0 48 48" focusable="false" aria-hidden="true"><circle cx="24" cy="24" r="14" fill="none" stroke="currentColor" stroke-width="5"/><circle cx="24" cy="24" r="5" fill="currentColor"/></svg>}.into_any(),
              TimingCue::Neutral => ().into_any(),
            }}
          </span>
          <span class="coach-cue-label">{move || coach_cue.get().label()}</span>
        </div>
      })}
      <p class="coach-cue-live sr-only" aria-live="polite" aria-atomic="true">{move || if adaptive_mode.get() { coach_cue.get().announcement() } else { "" }}</p>
    }
}

/// Free captures of the phase splash announcement.
pub(super) struct CoachSplashInputs {
    pub(super) adaptive_splash: RwSignal<Option<AdaptiveSplash>>,
    pub(super) coach_preview_splash: Option<AdaptiveSplash>,
}

/// The brief centrally positioned phase announcement (issue 208): shown only
/// during the count-in before the upcoming attempt, non-interactive and
/// cleared when the transport runs. It never blocks input or playback; the
/// existing status line keeps the current phase visible throughout.
pub(super) fn coach_splash_view(inputs: CoachSplashInputs) -> impl IntoView {
    let CoachSplashInputs {
        adaptive_splash,
        coach_preview_splash,
    } = inputs;
    view! {
      {move || adaptive_splash.get().or_else(|| coach_preview_splash.clone()).map(|splash| view!{
        <aside class="adaptive-splash" role="status">
          <strong class="adaptive-splash-heading">{splash.heading}</strong>
          <span class="adaptive-splash-detail">{splash.detail}</span>
        </aside>
      })}
    }
}

/// Free captures of the adaptive status line, preview codes and the timing-key
/// alternative.
pub(super) struct CoachStatusInputs {
    pub(super) adaptive_session_active: RwSignal<bool>,
    pub(super) coach_preview_active: bool,
    pub(super) adaptive_status: RwSignal<Option<AdaptiveStatus>>,
    pub(super) coach_clue: RwSignal<Option<String>>,
    /// C11b follow-up hint. When present it owns the single entry slot ahead
    /// of the C10 Performance clue.
    pub(super) coach_followup: RwSignal<Option<String>>,
    pub(super) on_start_fresh: Callback<()>,
    pub(super) coach_preview_codes: String,
    /// The inline pre-start plan while Coach is on and no session owns the
    /// run. It reflects the selection and tempo the next Start would use.
    pub(super) coach_plan: Memo<Option<CoachPlan>>,
}

/// The adaptive status replaces the timing key while an adaptive session owns
/// the run, and the key returns when the session ends. Both occupy the fourth
/// transport column beside the compact Adaptive toggle, which sits immediately
/// to the right of the Start button (issue 168).
pub(super) fn coach_status_view(inputs: CoachStatusInputs) -> impl IntoView {
    let CoachStatusInputs {
        adaptive_session_active,
        coach_preview_active,
        adaptive_status,
        coach_clue,
        coach_followup,
        on_start_fresh,
        coach_preview_codes,
        coach_plan,
    } = inputs;
    view! {
      {move || if adaptive_session_active.get() || coach_preview_active {adaptive_status.get().map(|status|view!{<p class="adaptive-status" role="status">{status.reason()}</p>}.into_any()).unwrap_or_else(||().into_any())}else{().into_any()}}
      {move || if adaptive_session_active.get() || coach_preview_active {adaptive_status.get().and_then(|status| status.guidance_text()).map(|text| view!{<p class="coach-guidance" role="status">{text}</p>}.into_any()).unwrap_or_else(||().into_any())}else{().into_any()}}
      {move || if adaptive_session_active.get() || coach_preview_active {adaptive_status.get().and_then(|status| status.guidance_success()).map(|text| view!{<p class="coach-guidance-success" role="status" aria-atomic="true">{text}</p>}.into_any()).unwrap_or_else(||().into_any())}else{().into_any()}}
      {coach_preview_active.then(|| view!{<span class="sr-only" data-coach-preview-codes=coach_preview_codes.clone()>{coach_preview_codes.clone()}</span>})}
      {move || {
        if adaptive_session_active.get() || coach_preview_active {
          return ().into_any();
        }
        if let Some(hint) = coach_followup.get() {
          return view!{
            <p class="coach-plan coach-followup coach-lesson-recap" role="status" aria-atomic="true">
              <span class="coach-plan-detail">{hint}</span>
              <button class="coach-start-fresh" type="button" on:click=move |_| on_start_fresh.run(())>"Start fresh"</button>
            </p>
          }.into_any();
        }
        if let Some(clue) = coach_clue.get() {
          return view!{
            <p class="coach-plan coach-clue" role="status" aria-atomic="true">
              <span class="coach-plan-detail">{clue}</span>
            </p>
          }.into_any();
        }
        coach_plan.get().map(|plan|view!{
          <p class="coach-plan" role="status" aria-atomic="true">
            <strong class="coach-plan-headline">{plan.headline()}</strong>
            <span class="coach-plan-detail">{plan.detail()}</span>
          </p>
        }.into_any()).unwrap_or_else(||().into_any())
      }}
      {move || if adaptive_session_active.get() || coach_plan.get().is_some(){().into_any()}else{view!{
        <aside class="timing-key" aria-label="Timing feedback key">
          <span class="perfect"><i aria-hidden="true"></i>"Perfect"</span>
          <span class="good"><i aria-hidden="true"></i>"Good"</span>
          <span class="early"><i aria-hidden="true"></i>"Early"</span>
          <span class="late"><i aria-hidden="true"></i>"Late"</span>
          <span class="unmatched"><i aria-hidden="true"></i>"Unmatched"</span>
        </aside>
      }.into_any()}}
    }
}
