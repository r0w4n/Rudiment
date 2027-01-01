//! Timing cue presentation view.
//!
//! The cue is app feedback, not a Coach mode (#847). It renders whenever the
//! independent timing-cue setting is on, in both score views, and never
//! touches playback, scoring, transport or canonical state.

use leptos::prelude::*;
use rudiment_core::timing_cue::TimingCue;

/// Free captures of the timing cue and its polite live region.
pub(super) struct CoachCueInputs {
    pub(super) enabled: RwSignal<bool>,
    pub(super) coach_cue: RwSignal<TimingCue>,
}

/// Timing cue (issues 533, 638, 760 and 847): a large action-first speed-up or
/// slow-down icon overlay with a short visible label. The icon and label are
/// pre-rendered while the setting is on and only its `data-cue` attribute and
/// label text change on a transition. A stable offset asks for placement
/// instead of a speed correction. It never takes pointer events and the polite
/// live region carries the equivalent instruction without announcing per hit.
pub(super) fn coach_cue_view(inputs: CoachCueInputs) -> impl IntoView {
    let CoachCueInputs { enabled, coach_cue } = inputs;
    view! {
      {move || enabled.get().then(|| view!{
        <div class="coach-cue" data-cue=move || coach_cue.get().as_str() aria-hidden="true">
          <span class="coach-cue-icon" aria-hidden="true">
            {move || match coach_cue.get() {
              TimingCue::Rushing => view!{<svg viewBox="0 0 48 48" focusable="false" aria-hidden="true"><path d="M24 10 L10 24 L24 38 Z M42 10 L28 24 L42 38 Z" fill="currentColor"/></svg>}.into_any(),
              TimingCue::Dragging => view!{<svg viewBox="0 0 48 48" focusable="false" aria-hidden="true"><path d="M24 10 L38 24 L24 38 Z M6 10 L20 24 L6 38 Z" fill="currentColor"/></svg>}.into_any(),
              TimingCue::Placement => view!{<svg viewBox="0 0 48 48" focusable="false" aria-hidden="true"><circle cx="24" cy="24" r="14" fill="none" stroke="currentColor" stroke-width="5"/><circle cx="24" cy="24" r="5" fill="currentColor"/></svg>}.into_any(),
              TimingCue::Neutral => ().into_any(),
            }}
          </span>
          <span class="coach-cue-label">{move || coach_cue.get().label()}</span>
        </div>
      })}
      <p class="coach-cue-live sr-only" aria-live="polite" aria-atomic="true">{move || if enabled.get() { coach_cue.get().announcement() } else { "" }}</p>
    }
}

/// Timing feedback key: the colour legend beside the transport controls. It
/// is app feedback, not Coach state, and stays visible in ordinary practice.
pub(super) fn timing_key_view() -> impl IntoView {
    view! {
      <aside class="timing-key" aria-label="Timing feedback key">
        <span class="perfect"><i aria-hidden="true"></i>"Perfect"</span>
        <span class="good"><i aria-hidden="true"></i>"Good"</span>
        <span class="early"><i aria-hidden="true"></i>"Early"</span>
        <span class="late"><i aria-hidden="true"></i>"Late"</span>
        <span class="unmatched"><i aria-hidden="true"></i>"Unmatched"</span>
      </aside>
    }
}
