//! Tempo and metronome controls shared by the metronome pop-over and the
//! Settings drawer.

use leptos::prelude::*;
use rudiment_core::Exercise;
use rudiment_core::practice::{
    BeatPattern, BeatPreset, BeatState, ClickMix, CountIn, GapCycle, GapPreset, Subdivision,
    TEMPO_MAX_BPM as TEMPO_MAX, TEMPO_MIN_BPM as TEMPO_MIN, Tempo,
};
use std::cell::Cell;
use std::rc::Rc;
use wasm_bindgen_futures::{JsFuture, spawn_local};

use super::{apply_click_mix, preview_click, set_beat_pattern, set_volumes};

// Usable metronome tempo range (#54) is defined once by the practice
// execution controls (`TEMPO_MIN_BPM`/`TEMPO_MAX_BPM`, aliased above): every
// integer BPM inside it must stay selectable, so sliders keep unit steps and
// snapping is applied to pointer input only.
/// Slider drags and taps snap to this grid; the -/+ buttons and typed values
/// keep 1 BPM precision.
const TEMPO_SLIDER_SNAP: f64 = 5.0;

/// #238: the selected exercise's own tempo is the metronome default shown in
/// the tempo settings. It is clamped and rounded exactly like the load path
/// that seeds `bpm` from a loaded exercise, so the displayed default, its
/// slider marker and the reset target always agree. Current practice or
/// adaptive tempo changes never feed this value.
pub(super) fn default_tempo_of(exercise: &Exercise) -> f64 {
    Tempo::clamped(exercise.tempo_bpm).bpm().round()
}

#[component]
fn TempoNumberInput(
    bpm: RwSignal<f64>,
    change_tempo: Rc<dyn Fn(f64)>,
    save: Rc<dyn Fn()>,
    bpm_display: NodeRef<leptos::html::Input>,
) -> impl IntoView {
    let tempo_input = change_tempo.clone();
    let tempo_enter = change_tempo.clone();
    let tempo_commit = change_tempo;
    let save_input = save.clone();
    let save_enter = save.clone();
    let save_commit = save;
    view! {
      <input
        aria-label="Tempo in BPM"
        title=format!("Type a tempo from {} to {} BPM", TEMPO_MIN, TEMPO_MAX)
        type="number"
        inputmode="numeric"
        min=format!("{TEMPO_MIN}")
        max=format!("{TEMPO_MAX}")
        step="1"
        node_ref=bpm_display
        prop:value=move || bpm.get().round().to_string()
        on:focus=move |event|{event_target::<web_sys::HtmlInputElement>(&event).select();}
        on:input=move |event|{
          if let Ok(value)=event_target_value(&event).parse::<f64>() && (TEMPO_MIN..=TEMPO_MAX).contains(&value){
            tempo_input(value.round());save_input();
          }
        }
        on:keydown=move |event: web_sys::KeyboardEvent|{
          if event.key()=="Enter" {
            event.prevent_default();
            event.stop_propagation();
            let input=event_target::<web_sys::HtmlInputElement>(&event);
            let value=Tempo::clamped(input.value().parse::<f64>().ok().filter(|value|value.is_finite()).unwrap_or_else(||bpm.get_untracked()).round()).bpm();
            tempo_enter(value);input.set_value(&bpm.get_untracked().round().to_string());save_enter();
          }
        }
        on:change=move |event|{
          let input=event_target::<web_sys::HtmlInputElement>(&event);
          let value=Tempo::clamped(input.value().parse::<f64>().ok().filter(|value|value.is_finite()).unwrap_or_else(||bpm.get_untracked()).round()).bpm();
          tempo_commit(value);input.set_value(&bpm.get_untracked().round().to_string());save_commit();
        }
      />
    }
}

#[component]
fn TempoSlider(
    bpm: RwSignal<f64>,
    change_tempo: Rc<dyn Fn(f64)>,
    save: Rc<dyn Fn()>,
    bpm_display: NodeRef<leptos::html::Input>,
    // #238: the selected exercise's default tempo, marked on the slider and
    // offered as the reset target.
    default_bpm: Memo<f64>,
    // Pointer drags and taps snap to `TEMPO_SLIDER_SNAP`; keyboard input keeps
    // 1 BPM steps so fine-adjusted values stay reachable on the slider itself.
    snap: bool,
) -> impl IntoView {
    let tempo_input = change_tempo.clone();
    let tempo_commit = change_tempo.clone();
    let save_input = save.clone();
    let save_commit = save.clone();
    // #238: the exercise's default tempo is marked on the slider and the
    // default label doubles as the reset control. The marker is reactive only
    // in the loaded exercise (`default_bpm`), so changing, adapting or
    // retiming the current tempo never moves or rewrites it. When the current
    // tempo matches the default the label says so explicitly instead of
    // relying on the marker's position or colour alone.
    let reset_default = change_tempo.clone();
    let save_default = save_input.clone();
    // The BPM value beside the slider must follow the thumb live. The reactive
    // `prop:value` bindings already track `bpm`, but dragging was observed
    // leaving displays stale (#18), so input/change events also mirror the
    // authoritative tempo into both displays. Reading `bpm` after
    // `change_tempo` keeps the mirrors desync-safe: when tempo changes are
    // suppressed (adaptive sessions) or clamped, the unchanged tempo is
    // mirrored instead of the raw slider position.
    let mirror_display = move || {
        if let Some(display) = bpm_display.get() {
            display.set_value(&bpm.get_untracked().round().to_string());
        }
    };
    let mirror_on_input = mirror_display;
    // Tracks whether the live input event stream comes from a pointer
    // interaction so only drags and taps snap; the next change, keydown or
    // pointercancel closes it.
    let pointer_active = Rc::new(Cell::new(false));
    let pointer_down = pointer_active.clone();
    let pointer_input = pointer_active.clone();
    let pointer_key = pointer_active.clone();
    let pointer_cancelled = pointer_active.clone();
    let pointer_change = pointer_active;
    let snap_input = move |raw: f64| {
        if snap {
            (raw / TEMPO_SLIDER_SNAP).round() * TEMPO_SLIDER_SNAP
        } else {
            raw
        }
    };
    let snap_commit = snap_input;
    // #238: the exercise's default tempo is marked on the slider and the
    // default label doubles as the reset control. The marker is reactive only
    // in the loaded exercise (`default_bpm`), so changing, adapting or
    // retiming the current tempo never moves or rewrites it. When the current
    // tempo matches the default the label says so explicitly instead of
    // relying on the marker's position or colour alone.
    // #488: emphasise the reset control only when it would change the tempo.
    // At the default it stays subdued; above or below it uses the bright style.
    let at_default = move || bpm.get().round() == default_bpm.get();
    view! {
      <div class="tempo-slider-wrap">
        <span
          class="tempo-default-tick"
          aria-hidden="true"
          style=move || format!("--tempo-default-ratio:{:.6}", ((default_bpm.get()-TEMPO_MIN)/(TEMPO_MAX-TEMPO_MIN)).clamp(0.0,1.0))
        ></span>
        <input
        type="range"
        class="tempo-slider"
        aria-label="Tempo slider"
        title=move || format!("Drag to change tempo from {} to {} BPM", TEMPO_MIN, TEMPO_MAX)
        min=format!("{TEMPO_MIN}")
        max=format!("{TEMPO_MAX}")
        step="1"
        prop:value=move || bpm.get().round().to_string()
        on:pointerdown=move |_|{pointer_down.set(true);}
        on:pointercancel=move |_|{pointer_cancelled.set(false);}
        on:keydown=move |_|{pointer_key.set(false);}
        on:input=move |event|{
          let input=event_target::<web_sys::HtmlInputElement>(&event);
          if let Ok(raw)=event_target_value(&event).parse::<f64>() {
            let value=if pointer_input.get(){snap_input(raw.round())}else{raw.round()};
            tempo_input(value);save_input();
            let applied=bpm.get_untracked().round().to_string();
            input.set_value(&applied);mirror_on_input();
          }
        }
        on:change=move |event|{
          let was_pointer=pointer_change.get();pointer_change.set(false);
          let input=event_target::<web_sys::HtmlInputElement>(&event);
          let raw=input.value().parse::<f64>().ok().filter(|value|value.is_finite()).unwrap_or_else(||bpm.get_untracked()).round();
          let value=if was_pointer{snap_commit(raw)}else{raw};
          tempo_commit(value);
          let applied=bpm.get_untracked().round().to_string();
          input.set_value(&applied);mirror_display();save_commit();
        }
      />
        <button
          type="button"
          class=move || if at_default(){"tempo-default-reset"}else{"tempo-default-reset is-away-from-default"}
          title=move || format!("Set tempo to the exercise default of {:.0} BPM", default_bpm.get())
          on:click=move |_|{reset_default(default_bpm.get_untracked());save_default();}
        >
          {move || format!("Default: {:.0} BPM", default_bpm.get())}
        </button>
      </div>
    }
}

// #54: the metronome pop-up gives tempo its own full-width section at the
// bottom (slider that snaps to 5 BPM plus -/+ buttons for 1 BPM precision),
// while the Settings drawer keeps its compact tempo field. Both edit the same
// `bpm` signal through `change_tempo`, so persistence and playback behave
// identically.
#[component]
fn TempoControl(
    bpm: RwSignal<f64>,
    change_tempo: Rc<dyn Fn(f64)>,
    save: Rc<dyn Fn()>,
    default_bpm: Memo<f64>,
    popup: bool,
) -> impl IntoView {
    let bpm_display = NodeRef::<leptos::html::Input>::new();
    if popup {
        let step_down = change_tempo.clone();
        let step_up = change_tempo.clone();
        let slider_tempo = change_tempo.clone();
        let save_down = save.clone();
        let save_up = save.clone();
        let slider_save = save.clone();
        let number_display = bpm_display;
        view! {
          <div class="metronome-tempo">
            <div class="metronome-tempo-head">
              <span class="metronome-tempo-label">"Tempo"</span>
            </div>
            <div class="metronome-tempo-adjust">
              <button type="button" class="metronome-tempo-step" aria-label="Decrease tempo by 1 BPM" title="Decrease tempo by 1 BPM"
                prop:disabled=move || { Tempo::clamped(bpm.get()).is_at_min() }
                on:click=move |_|{step_down(Tempo::clamped(bpm.get_untracked()).adjusted(-1.0).bpm());save_down();}
              >"−"</button>
              <div class="metronome-tempo-value">
                <TempoNumberInput bpm=bpm change_tempo=change_tempo save=save bpm_display=number_display/>
                <span>"BPM"</span>
              </div>
              <button type="button" class="metronome-tempo-step" aria-label="Increase tempo by 1 BPM" title="Increase tempo by 1 BPM"
                prop:disabled=move || { Tempo::clamped(bpm.get()).is_at_max() }
                on:click=move |_|{step_up(Tempo::clamped(bpm.get_untracked()).adjusted(1.0).bpm());save_up();}
              >"+"</button>
            </div>
            <TempoSlider bpm=bpm change_tempo=slider_tempo save=slider_save bpm_display=bpm_display default_bpm=default_bpm snap=true/>
          </div>
        }
        .into_any()
    } else {
        view! {
          <div class="tempo-field"><span>"Tempo (BPM)"</span>
            <div class="tempo-value">
              <TempoNumberInput bpm=bpm change_tempo=change_tempo.clone() save=save.clone() bpm_display=bpm_display/>
              <span>"BPM"</span>
            </div>
            <TempoSlider bpm=bpm change_tempo=change_tempo save=save bpm_display=bpm_display default_bpm=default_bpm snap=false/>
          </div>
        }
        .into_any()
    }
}

#[component]
fn MetronomeEnabledToggle(
    metronome: RwSignal<bool>,
    save: Rc<dyn Fn()>,
    touch: Rc<dyn Fn(&'static str)>,
) -> impl IntoView {
    view! {
      <label class="toggle-row metronome-enabled"><span>"Click during exercise"</span><input type="checkbox" prop:checked=move || metronome.get() on:change=move |event|{touch("metronome");metronome.set(event_target_checked(&event));save();}/></label>
    }
}

#[component]
fn MetronomeSharedFields(
    count_in: RwSignal<u8>,
    subdivision: RwSignal<u8>,
    timbre: RwSignal<String>,
    error: RwSignal<Option<String>>,
    click_volume: RwSignal<f64>,
    click_mix: RwSignal<ClickMix>,
    beat_pattern: RwSignal<BeatPattern>,
    beat_cells: Memo<usize>,
    gap_cycle: RwSignal<GapCycle>,
    snare_volume: RwSignal<f64>,
    snare_muted: RwSignal<bool>,
    save: Rc<dyn Fn()>,
    touch: Rc<dyn Fn(&'static str)>,
) -> impl IntoView {
    let save_count = save.clone();
    let save_subdivision = save.clone();
    let save_timbre = save.clone();
    // The per-grid mix sliders are built inside a reactive view closure, which
    // must be Send; the save callback is a local Rc, so reach it through a
    // local stored value.
    let save_mix_positions = StoredValue::new_local(save.clone());
    let save_pattern = StoredValue::new_local(save.clone());
    let save_gap = StoredValue::new_local(save.clone());
    let touch_count = touch.clone();
    let touch_subdivision = touch.clone();
    let touch_timbre = touch.clone();
    let touch_volume = touch.clone();
    let touch_mix = StoredValue::new_local(touch.clone());
    let touch_pattern = StoredValue::new_local(touch.clone());
    let touch_gap = StoredValue::new_local(touch);
    view! {
      <label class="metronome-count-in">"Count-in"<select prop:value=move || count_in.get().to_string() on:change=move |event|{touch_count("count_in_bars");count_in.set(CountIn::from_stored(event_target_value(&event).parse().unwrap_or(1)).stored());save_count();}><option value="0">"Off"</option><option value="3">"Half bar"</option><option value="1">"1 bar"</option><option value="2">"2 bars"</option></select></label>
      <label class="metronome-subdivision">"Subdivision"<select prop:value=move || subdivision.get().to_string() on:change=move |event|{touch_subdivision("subdivision");subdivision.set(Subdivision::from_stored(event_target_value(&event).parse().unwrap_or(1)).steps());save_subdivision();}>{Subdivision::ALL.into_iter().map(|grid| view!{<option value=grid.steps().to_string()>{grid.label()}</option>}).collect_view()}</select></label>
      <label class="metronome-timbre">"Click timbre"<div class="inline-select"><select prop:value=move || timbre.get() on:change=move |event|{touch_timbre("timbre");timbre.set(event_target_value(&event));save_timbre();}><option value="woodblock">"Warm woodblock"</option><option value="crisp">"Crisp click"</option><option value="cowbell">"Cowbell"</option></select><button type="button" on:click=move |_|{
        error.set(None);
        let promise=preview_click(&timbre.get_untracked());
        spawn_local(async move{
          if let Err(detail)=JsFuture::from(promise).await{
            let detail=detail.as_string().unwrap_or_else(||format!("{detail:?}"));
            error.set(Some(format!("Metronome preview failed: {detail}")));
          }
        });
      }>"Preview"</button></div></label>
      <small role="alert" class=move || if error.get().is_some(){"metronome-preview-error"}else{"metronome-preview-error hidden"}>{move || error.get().unwrap_or_default()}</small>
      <label class="metronome-volume">"Metronome volume"<input type="range" min="0" max="1" step="0.01" prop:value=move || click_volume.get() on:input=move |event|{touch_volume("click_volume");let value=event_target_value(&event).parse().unwrap_or(0.72);click_volume.set(value);set_volumes(if snare_muted.get_untracked(){0.0}else{snare_volume.get_untracked()},value);save();}/></label>
      <div class="metronome-disclosures">
      <details class="metronome-mix">
        <summary>"Click mix"</summary>
        <div class="metronome-mix-grid">
           <label>"Downbeat"<input type="range" min="0" max="1" step="0.05" prop:value=move || click_mix.get().accent on:input=move |event|{touch_mix.get_value()("click_mix");let value=event_target_value(&event).parse().unwrap_or(1.0);click_mix.update(|mix| mix.accent=value);apply_click_mix(click_mix.get_untracked());save_mix_positions.get_value()();}/><output>{move || format!("{:.0}%",click_mix.get().accent*100.0)}</output></label>
           <label>"Main pulse"<input type="range" min="0" max="1" step="0.05" prop:value=move || click_mix.get().main on:input=move |event|{touch_mix.get_value()("click_mix");let value=event_target_value(&event).parse().unwrap_or(1.0);click_mix.update(|mix| mix.main=value);apply_click_mix(click_mix.get_untracked());save_mix_positions.get_value()();}/><output>{move || format!("{:.0}%",click_mix.get().main*100.0)}</output></label>
          {move || {
            let grid=Subdivision::from_stored(subdivision.get());
            (1..grid.steps()).map(|position|{
              view!{
                 <label>{grid.position_label(position)}<input type="range" min="0" max="1" step="0.05" prop:value=move || click_mix.get().subdivisions[(position - 1) as usize] on:input=move |event|{touch_mix.get_value()("click_mix");let value=event_target_value(&event).parse().unwrap_or(1.0);click_mix.update(|mix| mix.subdivisions[(position - 1) as usize]=value);apply_click_mix(click_mix.get_untracked());save_mix_positions.get_value()();}/><output>{move || format!("{:.0}%",click_mix.get().subdivisions[(position - 1) as usize]*100.0)}</output></label>
              }
            }).collect_view()
          }}
        </div>
        <small>"Each level scales the metronome volume for that click; zero mutes it."</small>
      </details>
      <details class="metronome-pattern">
        <summary>"Beat pattern"</summary>
        <div class="metronome-pattern-body">
           <div class="metronome-pattern-head"><button type="button" title="Reset beat pattern to standard" on:click=move |_|{touch_pattern.get_value()("beat_pattern");beat_pattern.set(BeatPattern::default());set_beat_pattern("");save_pattern.get_value()();}>"Reset to standard"</button></div>
          <div class="metronome-pattern-beats" role="group" aria-label="Beat pattern">
            {move || (0..beat_cells.get()).map(|beat| {
              let state=beat_pattern.get().state(beat);
              let class=match state{BeatState::Accent=>"beat-option accented",BeatState::Muted=>"beat-option muted",BeatState::Normal=>"beat-option"};
              view!{
                <button type="button" class=class title=format!("Beat {}: {}. Activate to change.",beat+1,state.label()) on:click=move |_|{
                   touch_pattern.get_value()("beat_pattern");
                   beat_pattern.update(|pattern| pattern.cycle(beat));
                  set_beat_pattern(&beat_pattern.get_untracked().codes());
                  save_pattern.get_value()();
                }>
                  <span>{beat+1}</span><small>{state.label()}</small>
                </button>
              }
            }).collect_view()}
          </div>
          <div class="metronome-pattern-presets" role="group" aria-label="Beat pattern presets">
            {move || {
              let beats=beat_cells.get();
              BeatPreset::ALL.into_iter().map(|preset| view!{
                <button type="button" disabled=!preset.available(beats) on:click=move |_|{
                   touch_pattern.get_value()("beat_pattern");
                   beat_pattern.set(preset.pattern(beat_cells.get_untracked()));
                  set_beat_pattern(&beat_pattern.get_untracked().codes());
                  save_pattern.get_value()();
                }>{preset.label()}</button>
              }).collect_view()
            }}
          </div>
          <small>"Muted beats stay on the click grid but sound nothing, including their subdivisions."</small>
        </div>
      </details>
      <details class="metronome-gap">
        <summary>"Gap practice"</summary>
        <div class="metronome-gap-body">
          <label class="toggle-row metronome-gap-enabled"><span>"Repeating quiet bars"</span><input type="checkbox" prop:checked=move || gap_cycle.get().is_active() on:change=move |event|{
             touch_gap.get_value()("gap");
             let enabled=event_target_checked(&event);
            gap_cycle.update(move |gap| {
              if enabled {
                // Enabling restores the saved configuration exactly —
                // including an explicit 0% quiet volume — and seeds a
                // reduced-volume 2-bar cycle only on the FIRST ever enable
                // (or when nothing is configured): an untouched 0% volume on
                // a never-active cycle is a default, not a deliberate mute.
                let first_enable = !gap.ever_active;
                if gap.quiet_bars == 0 {
                    gap.quiet_bars = 2;
                }
                if first_enable && gap.quiet_volume <= 0.0 {
                    gap.quiet_volume = 0.25;
                }
                gap.audible_bars = gap.audible_bars.max(1);
                gap.enabled = true;
                gap.ever_active = true;
              } else {
                // Disabling keeps the configured counts and volume, so
                // re-enabling restores the same cycle.
                gap.enabled = false;
              }
            });
            save_gap.get_value()();
          }/></label>
          <div class="metronome-gap-presets" role="group" aria-label="Gap practice presets">
            {move || GapPreset::ALL.into_iter().map(|preset| {
              let (audible, quiet)=preset.bars();
              let selected=move || {
                let gap=gap_cycle.get();
                gap.is_active() && gap.audible_bars==audible && gap.quiet_bars==quiet
              };
              view!{
                <button type="button" class=move || if selected(){"gap-option selected"}else{"gap-option"} aria-pressed=move || selected().to_string() title=format!("Cycle of {audible} audible bars and {quiet} quiet bars") on:click=move |_|{
                   touch_gap.get_value()("gap");
                   gap_cycle.update(move |gap|{
                    // A cycle that has run before keeps its saved volume
                    // (including an explicit 0%); a never-active one seeds an
                    // audible default so the first quiet span sounds.
                    let first_enable = !gap.ever_active;
                    gap.audible_bars=audible; gap.quiet_bars=quiet;
                    if !gap.is_active() {
                        if first_enable && gap.quiet_volume <= 0.0 {
                            gap.quiet_volume = 0.25;
                        }
                        gap.audible_bars = gap.audible_bars.max(1);
                        gap.enabled = true;
                        gap.ever_active = true;
                    }
                  });
                  save_gap.get_value()();
                }>{preset.label()}</button>
              }
            }).collect_view()}
          </div>
          <div class="metronome-gap-grid">
            <label>"Audible bars"<input aria-label="Audible bars in the gap cycle" type="number" min="1" max="8" step="1" prop:value=move || gap_cycle.get().audible_bars.max(1).to_string() on:change=move |event|{
              let value=event_target::<web_sys::HtmlInputElement>(&event).value().parse::<u8>().unwrap_or(gap_cycle.get_untracked().audible_bars).clamp(1,GapCycle::MAX_BARS);
               touch_gap.get_value()("gap");
               gap_cycle.update(move |gap|{gap.audible_bars=value;});
              save_gap.get_value()();
            }/></label>
            <label>"Quiet bars"<input aria-label="Quiet bars in the gap cycle" type="number" min="1" max="8" step="1" prop:value=move || gap_cycle.get().quiet_bars.max(1).to_string() on:change=move |event|{
              let value=event_target::<web_sys::HtmlInputElement>(&event).value().parse::<u8>().unwrap_or(gap_cycle.get_untracked().quiet_bars.max(1)).clamp(1,GapCycle::MAX_BARS);
               touch_gap.get_value()("gap");
               gap_cycle.update(move |gap|{gap.quiet_bars=value;});
              save_gap.get_value()();
            }/></label>
            <label>"Quiet volume"<input aria-label="Quiet bar click volume" type="range" min="0" max="1" step="0.05" prop:value=move || gap_cycle.get().quiet_volume on:input=move |event|{
              let value=event_target_value(&event).parse().unwrap_or(0.0);
               touch_gap.get_value()("gap");
               gap_cycle.update(move |gap|{gap.quiet_volume=value;});
              save_gap.get_value()();
            }/><output>{move || format!("{:.0}%",gap_cycle.get().quiet_volume*100.0)}</output></label>
          </div>
          <label class="toggle-row metronome-gap-visual"><span>"Hide visual timing in quiet bars"</span><input type="checkbox" prop:checked=move || gap_cycle.get().hide_visual on:change=move |event|{
            let hide=event_target_checked(&event);
             touch_gap.get_value()("gap");
             gap_cycle.update(move |gap|{gap.hide_visual=hide;});
            save_gap.get_value()();
          }/></label>
          <small>"Enabling starts the quiet bars at a reduced volume; set the slider to zero for fully silent quiet bars. Disabling keeps the configured counts and volume so re-enabling restores the same cycle. The cycle follows the bars you actually play, repeats across loops and continues after a resume; it restarts when you start or reset. The count-in always sounds normally. Changes apply on the next start."</small>
        </div>
      </details>
      </div>
    }
}

#[component]
pub(super) fn MetronomeSettings(
    bpm: RwSignal<f64>,
    count_in: RwSignal<u8>,
    subdivision: RwSignal<u8>,
    timbre: RwSignal<String>,
    metronome: RwSignal<bool>,
    click_volume: RwSignal<f64>,
    click_mix: RwSignal<ClickMix>,
    beat_pattern: RwSignal<BeatPattern>,
    beat_cells: Memo<usize>,
    gap_cycle: RwSignal<GapCycle>,
    snare_volume: RwSignal<f64>,
    snare_muted: RwSignal<bool>,
    error: RwSignal<Option<String>>,
    change_tempo: Rc<dyn Fn(f64)>,
    save: Rc<dyn Fn()>,
    touch: Rc<dyn Fn(&'static str)>,
    // #238: the selected exercise's default tempo, shown and marked in both
    // metronome settings surfaces.
    default_bpm: Memo<f64>,
    // The metronome pop-up places the tempo control in its own full-width
    // section at the bottom; the Settings drawer keeps the compact field.
    popup: bool,
) -> impl IntoView {
    if popup {
        view! {
          <MetronomeEnabledToggle metronome=metronome save=save.clone() touch=touch.clone()/>
          <MetronomeSharedFields count_in=count_in subdivision=subdivision timbre=timbre error=error click_volume=click_volume click_mix=click_mix beat_pattern=beat_pattern beat_cells=beat_cells gap_cycle=gap_cycle snare_volume=snare_volume snare_muted=snare_muted save=save.clone() touch=touch.clone()/>
          <small class="metronome-scheduling-help">"Count-in and gap practice apply on the next start; subdivision, timbre and click enablement on the next start or resume."</small>
          <TempoControl bpm=bpm change_tempo=change_tempo.clone() save=save.clone() default_bpm=default_bpm popup=true/>
        }
        .into_any()
    } else {
        view! {
          <MetronomeEnabledToggle metronome=metronome save=save.clone() touch=touch.clone()/>
          <TempoControl bpm=bpm change_tempo=change_tempo.clone() save=save.clone() default_bpm=default_bpm popup=false/>
          <MetronomeSharedFields count_in=count_in subdivision=subdivision timbre=timbre error=error click_volume=click_volume click_mix=click_mix beat_pattern=beat_pattern beat_cells=beat_cells gap_cycle=gap_cycle snare_volume=snare_volume snare_muted=snare_muted save=save.clone() touch=touch.clone()/>
          <small class="metronome-scheduling-help">"Count-in and gap practice apply on the next start; subdivision, timbre and click enablement on the next start or resume."</small>
        }
        .into_any()
    }
}
