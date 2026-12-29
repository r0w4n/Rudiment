//! MIDI library state, trigger and dialog.
//!
//! The library's filter signals, catalogue result memos and persisted
//! selections live here, together with the topbar trigger and the always
//! mounted library dialog (including its nested delete confirmation). App
//! keeps the shared exercise/import signals and the MIDI file callback because
//! they also serve non-library loads.

use std::rc::Rc;

use leptos::prelude::*;
use lucide_leptos::{FolderOpen, Star, X};
use wasm_bindgen::{JsCast, JsValue, closure::Closure};
use wasm_bindgen_futures::{JsFuture, spawn_local};

use crate::{
    BuiltinRudiment, Difficulty, Exercise, Favourites, LIBRARY_INSTRUMENTS, LIBRARY_SOURCES,
    LIBRARY_TECHNIQUES, LIBRARY_TYPES, LibraryFilters, MAX_MIDI_FILE_BYTES, MidiFileCallback,
    SavedLibraryFilters, SavedMidiImport, browsable_builtin_catalogue, browsable_builtin_count,
    builtin_instruments, builtin_type, choose_midi, delete_import, keyboard_targets_control,
    keyboard_targets_form_field, library_display_order, load_bundled_from_library,
    load_saved_import, parse_difficulty_label, parse_midi, persist_favourites,
    sanitise_library_facet, save_last_import, save_library_filters, saved_library_filters,
    trap_dialog_tab,
};

/// Handles created by [`init_library_filters`]. Fields read outside the
/// library (the reset-settings action, warm-up and startup restore) are
/// `pub(super)`; the rest stay private to this module.
#[derive(Clone)]
pub(super) struct LibraryBindings {
    pub(super) library_source: RwSignal<String>,
    pub(super) library_search: RwSignal<String>,
    pub(super) library_difficulty: RwSignal<Option<Difficulty>>,
    pub(super) library_type: RwSignal<String>,
    pub(super) library_technique: RwSignal<String>,
    pub(super) library_instruments: RwSignal<String>,
    pub(super) library_favourites_only: RwSignal<bool>,
    pub(super) favourites: RwSignal<Favourites>,
    library_filters_expanded: RwSignal<bool>,
    library_builtin_results: Memo<Vec<&'static BuiltinRudiment>>,
    library_import_results: Memo<Vec<SavedMidiImport>>,
    library_active_filters: Memo<usize>,
}

/// Restores the persisted filter selections and creates every library filter
/// signal, result memo and persistence effect exactly once per app.
pub(super) fn init_library_filters(
    library_open: RwSignal<bool>,
    saved_imports: RwSignal<Vec<SavedMidiImport>>,
) -> LibraryBindings {
    // One unified list: a compact source filter replaces the former tabs.
    // Filter selections are restored from local storage before the derived
    // memos are created, so a reload reopens the library already filtered.
    let saved_library_filters: SavedLibraryFilters =
        serde_wasm_bindgen::from_value(saved_library_filters()).unwrap_or_default();
    let library_source = RwSignal::new(sanitise_library_facet(
        saved_library_filters.source,
        &LIBRARY_SOURCES,
    ));
    let library_search = RwSignal::new(String::new());
    let library_difficulty = RwSignal::new(
        saved_library_filters
            .difficulty
            .as_deref()
            .and_then(parse_difficulty_label),
    );
    let library_type = RwSignal::new(sanitise_library_facet(
        saved_library_filters.kind,
        &LIBRARY_TYPES,
    ));
    let library_technique = RwSignal::new(sanitise_library_facet(
        saved_library_filters.technique,
        &LIBRARY_TECHNIQUES,
    ));
    let library_instruments = RwSignal::new(sanitise_library_facet(
        saved_library_filters.instruments,
        &LIBRARY_INSTRUMENTS,
    ));
    let library_favourites_only =
        RwSignal::new(saved_library_filters.favourites_only.unwrap_or(false));
    // The filter panel starts collapsed every time the library opens; only
    // the selections persist, never the expanded state.
    let library_filters_expanded = RwSignal::new(false);
    let favourites = RwSignal::new(Favourites::default());
    // Combinable library filters (issue 117): search, the source filter and
    // facet selections derive the visible list.
    let library_filters = Memo::new(move |_| LibraryFilters {
        search: library_search.get(),
        difficulty: library_difficulty.get(),
        kind: library_type.get(),
        technique: library_technique.get(),
        instruments: library_instruments.get(),
        favourites_only: library_favourites_only.get(),
        favourites: favourites.get(),
    });
    let library_builtin_results = Memo::new(move |_| {
        if library_source.get() == "Your imports" {
            return Vec::new();
        }
        let filters = library_filters.get();
        let mut results = browsable_builtin_catalogue()
            .into_iter()
            .filter(|item| filters.matches_builtin(item))
            .collect::<Vec<&'static BuiltinRudiment>>();
        // Stable ordering retains relative order under filtering/search/
        // favourites while presenting the PAS block in its learning sequence.
        results.sort_by_key(|item| library_display_order(item));
        results
    });
    let library_import_results = Memo::new(move |_| {
        if library_source.get() == "Built-in" {
            return Vec::new();
        }
        let filters = library_filters.get();
        saved_imports
            .get()
            .into_iter()
            .filter(|item| filters.matches_import(item))
            .collect::<Vec<SavedMidiImport>>()
    });
    // Number of filters currently not at their neutral value, shown on the
    // compact toggle even while the panel is collapsed.
    let library_active_filters = Memo::new(move |_| {
        [
            library_source.get() != "All",
            library_difficulty.get().is_some(),
            library_type.get() != "All",
            library_technique.get() != "All",
            library_instruments.get() != "All",
            library_favourites_only.get(),
        ]
        .into_iter()
        .filter(|active| *active)
        .count()
    });
    // Filter selections persist in local storage; an all-default state clears
    // the stored value, so "Clear all" removes the persisted state too.
    Effect::new(move |_| {
        let all_default = library_source.get() == "All"
            && library_difficulty.get().is_none()
            && library_type.get() == "All"
            && library_technique.get() == "All"
            && library_instruments.get() == "All"
            && !library_favourites_only.get();
        let payload = if all_default {
            JsValue::NULL
        } else {
            serde_wasm_bindgen::to_value(&SavedLibraryFilters {
                source: Some(library_source.get()),
                difficulty: library_difficulty
                    .get()
                    .map(|level| level.label().to_string()),
                kind: Some(library_type.get()),
                technique: Some(library_technique.get()),
                instruments: Some(library_instruments.get()),
                favourites_only: Some(library_favourites_only.get()),
            })
            .unwrap_or(JsValue::NULL)
        };
        save_library_filters(payload);
    });
    // The panel collapses every time the library opens; collapsing never
    // resets the selections.
    Effect::new(move |_| {
        if library_open.get() {
            library_filters_expanded.set(false);
        }
    });
    LibraryBindings {
        library_source,
        library_search,
        library_difficulty,
        library_type,
        library_technique,
        library_instruments,
        library_favourites_only,
        library_filters_expanded,
        favourites,
        library_builtin_results,
        library_import_results,
        library_active_filters,
    }
}

pub(super) fn restore_library_focus() {
    if let Some(button) = web_sys::window()
        .and_then(|window| window.document())
        .and_then(|document| document.get_element_by_id("midi-library-trigger"))
        .and_then(|element| element.dyn_into::<web_sys::HtmlElement>().ok())
    {
        let _ = button.focus();
    }
}

pub(super) fn focus_library_close() {
    let callback = Closure::once_into_js(|| {
        if let Some(button) = web_sys::window()
            .and_then(|window| window.document())
            .and_then(|document| document.get_element_by_id("midi-library-close"))
            .and_then(|element| element.dyn_into::<web_sys::HtmlElement>().ok())
        {
            let _ = button.focus();
        }
    });
    if let Some(window) = web_sys::window() {
        let _ = window.request_animation_frame(callback.unchecked_ref());
    }
}

fn focus_import_delete(hash: String) {
    let callback = Closure::once_into_js(move || {
        if let Some(button) = web_sys::window()
            .and_then(|window| window.document())
            .and_then(|document| document.get_element_by_id(&format!("delete-import-{hash}")))
            .and_then(|element| element.dyn_into::<web_sys::HtmlElement>().ok())
        {
            let _ = button.focus();
        }
    });
    if let Some(window) = web_sys::window() {
        let _ = window.request_animation_frame(callback.unchecked_ref());
    }
}

fn focus_import_delete_cancel() {
    let callback = Closure::once_into_js(|| {
        if let Some(button) = web_sys::window()
            .and_then(|window| window.document())
            .and_then(|document| document.get_element_by_id("import-delete-cancel"))
            .and_then(|element| element.dyn_into::<web_sys::HtmlElement>().ok())
        {
            let _ = button.focus();
        }
    });
    if let Some(window) = web_sys::window() {
        let _ = window.request_animation_frame(callback.unchecked_ref());
    }
}

pub(super) fn dismiss_import_delete(
    pending_import_delete: RwSignal<Option<(String, String)>>,
    hash: String,
) {
    pending_import_delete.set(None);
    focus_import_delete(hash);
}

/// Values the topbar trigger reads from App.
pub(super) struct LibraryTriggerInputs {
    pub(super) library_open: RwSignal<bool>,
    pub(super) saved_imports: RwSignal<Vec<SavedMidiImport>>,
    pub(super) pending_import_delete: RwSignal<Option<(String, String)>>,
}

pub(super) fn library_trigger(inputs: LibraryTriggerInputs) -> impl IntoView {
    let LibraryTriggerInputs {
        library_open,
        saved_imports,
        pending_import_delete,
    } = inputs;
    view! {
                  <button id="midi-library-trigger" class="stats-trigger library-topbar-trigger" aria-label=move || format!("MIDI library · {} exercises",saved_imports.get().len()+browsable_builtin_count()) title=move || format!("MIDI library · {} exercises",saved_imports.get().len()+browsable_builtin_count()) aria-haspopup="dialog" aria-expanded=move || library_open.get().to_string() on:click=move |_|{
                    pending_import_delete.set(None);
                    library_open.set(true);
                    focus_library_close();
                  }><FolderOpen size=19/><span class="library-count" aria-hidden="true">{move || saved_imports.get().len()+browsable_builtin_count()}</span></button>
    }
}

/// App state the library dialog reads without owning it: the shared exercise
/// and import signals, the MIDI file callback and the import stop action.
pub(super) struct LibraryDialogInputs {
    pub(super) library_open: RwSignal<bool>,
    pub(super) pending_import_delete: RwSignal<Option<(String, String)>>,
    pub(super) saved_imports: RwSignal<Vec<SavedMidiImport>>,
    pub(super) choose_cb: Rc<MidiFileCallback>,
    pub(super) stop_for_import: Rc<dyn Fn()>,
    pub(super) imported_name: RwSignal<String>,
    pub(super) imported_bytes: RwSignal<Vec<u8>>,
    pub(super) exercise: RwSignal<Exercise>,
    pub(super) import_error: RwSignal<Option<String>>,
    pub(super) selected_import: RwSignal<Option<String>>,
}

pub(super) fn library_dialog(
    bindings: LibraryBindings,
    inputs: LibraryDialogInputs,
) -> impl IntoView {
    let LibraryBindings {
        library_source,
        library_search,
        library_difficulty,
        library_type,
        library_technique,
        library_instruments,
        library_favourites_only,
        library_filters_expanded,
        favourites,
        library_builtin_results,
        library_import_results,
        library_active_filters,
    } = bindings;
    let LibraryDialogInputs {
        library_open,
        pending_import_delete,
        saved_imports,
        choose_cb,
        stop_for_import,
        imported_name,
        imported_bytes,
        exercise,
        import_error,
        selected_import,
    } = inputs;
    view! {
            <div class=move || if library_open.get(){"stats-backdrop library-backdrop"}else{"stats-backdrop library-backdrop hidden"} on:click=move |_|{pending_import_delete.set(None);library_open.set(false);restore_library_focus();}>
              <section id="midi-library-dialog" class="stats-modal library-modal" role="dialog" aria-modal="true" aria-labelledby="midi-library-title" inert=move || pending_import_delete.get().is_some() on:click=|event|event.stop_propagation() on:keydown=move |event:web_sys::KeyboardEvent|{
                match event.key().as_str(){
                  "Escape"=>{event.prevent_default();event.stop_propagation();pending_import_delete.set(None);library_open.set(false);restore_library_focus();},
                  "Tab"=>trap_dialog_tab(&event,"#midi-library-dialog"),
                  "j"|"J"|"r"|"R" if !keyboard_targets_form_field(&event)=>{event.prevent_default();event.stop_propagation();},
                  " " if !keyboard_targets_control(&event)&&!keyboard_targets_form_field(&event)=>{event.prevent_default();event.stop_propagation();},
                  _=>{},
                }
              }>
                <div class="stats-modal-header library-modal-header">
                  <div><span class="eyebrow">"EXERCISES"</span><h2 id="midi-library-title">"MIDI library"</h2><p>{move || format!("{} built-in · {} personal",browsable_builtin_count(),saved_imports.get().len())}</p></div>
                  <div class="library-header-actions">
                    <button class="library-import" on:click={let callback=choose_cb.clone();let stop=stop_for_import.clone();move |_|{
                      stop();
                      choose_midi(callback.as_ref().as_ref().unchecked_ref(), MAX_MIDI_FILE_BYTES);
                    }}>"Import MIDI"</button>
                    <button id="midi-library-close" aria-label="Close MIDI library" on:click=move |_|{pending_import_delete.set(None);library_open.set(false);restore_library_focus();}><X size=20/></button>
                  </div>
                </div>
                <section class="library-current-file" aria-label="Current file information">
                  <div class="library-current-file-heading">
                    <div><span class="eyebrow">"CURRENT FILE"</span><strong>{move || if imported_name.get().is_empty(){exercise.get().title}else{imported_name.get()}}</strong></div>
                    <span>{move || format!("{} playable drum track{}",exercise.get().playable_tracks.len(),if exercise.get().playable_tracks.len()==1{""}else{"s"})}</span>
                  </div>
                  <label class={move || if exercise.get().playable_tracks.len()>1{"track-picker"}else{"track-picker hidden"}}>"Drum track"<select aria-label="Drum track" prop:value=move || exercise.get().selected_track.to_string() on:change=move |event|{let index=event_target_value(&event).parse::<usize>().unwrap_or(0);if let Ok(parsed)=parse_midi(&imported_bytes.get_untracked(),&imported_name.get_untracked(),Some(index)){exercise.set(parsed);}}>{move || exercise.get().playable_tracks.into_iter().map(|track|view!{<option value=track.index.to_string()>{track.name}</option>}).collect_view()}</select></label>
                  <ul class={move || if exercise.get().warnings.is_empty(){"file-warnings hidden"}else{"file-warnings"}}>{move || exercise.get().warnings.into_iter().map(|warning|view!{<li>{warning}</li>}).collect_view()}</ul>
                </section>
                <div class="library-filter-bar">
                  <input class="library-search" type="search" placeholder="Search exercises" aria-label="Search exercises" prop:value=move || library_search.get() on:input=move |event|library_search.set(event_target_value(&event)) on:keydown=move |event:web_sys::KeyboardEvent|{
                    // Enter (or the mobile keyboard's Search/Go action)
                    // releases input focus so the on-screen keyboard closes,
                    // while the query and filtered results stay untouched.
                    if event.key()=="Enter"{
                      event.prevent_default();
                      if let Some(field)=event.target().and_then(|target|target.dyn_into::<web_sys::HtmlInputElement>().ok()){
                        let _=field.blur();
                      }
                    }
                  }/>
                  <button id="library-filters-toggle" class="library-filters-toggle" type="button" aria-controls="library-filter-panel" aria-expanded=move || library_filters_expanded.get().to_string() on:click=move |_|library_filters_expanded.update(|open|*open = !*open)>{move || {let count=library_active_filters.get();if count>0{format!("Filters ({count})")}else{"Filters".to_string()}}}</button>
                </div>
                <div id="library-filter-panel" class=move || if library_filters_expanded.get(){"library-filter-panel"}else{"library-filter-panel hidden"} role="group" aria-label="Exercise filters">
                  <select aria-label="Exercise source" prop:value=move || library_source.get() on:change=move |event|library_source.set(event_target_value(&event))><option value="All">"All sources"</option><option value="Built-in">"Built-in"</option><option value="Your imports">"Your imports"</option></select>
                  <select aria-label="Exercise difficulty" disabled=move || library_source.get()=="Your imports" prop:value=move || library_difficulty.get().map(Difficulty::label).unwrap_or("All") on:change=move |event|{let value=event_target_value(&event);library_difficulty.set(parse_difficulty_label(value.as_str()));}><option value="All">"All levels"</option><option value="Beginner">"Beginner"</option><option value="Intermediate">"Intermediate"</option><option value="Advanced">"Advanced"</option></select>
                  <select aria-label="Exercise type" disabled=move || library_source.get()=="Your imports" prop:value=move || library_type.get() on:change=move |event|library_type.set(event_target_value(&event))><option value="All">"All types"</option><option value="Rudiment">"Rudiment"</option><option value="Technical Exercise">"Technical Exercise"</option><option value="Pyramid">"Pyramid"</option><option value="Groove">"Groove"</option><option value="Warm-up">"Warm-up"</option></select>
                  <select aria-label="Exercise technique" disabled=move || library_source.get()=="Your imports" prop:value=move || library_technique.get() on:change=move |event|library_technique.set(event_target_value(&event))><option value="All">"All techniques"</option><option value="Accents">"Accents"</option><option value="Coordination">"Coordination"</option><option value="Doubles">"Doubles"</option><option value="Drags">"Drags"</option><option value="Flams">"Flams"</option><option value="Ghost notes">"Ghost notes"</option><option value="Grooves">"Grooves"</option><option value="Paradiddles">"Paradiddles"</option><option value="Rolls">"Rolls"</option><option value="Singles">"Singles"</option><option value="Subdivisions">"Subdivisions"</option></select>
                  <select aria-label="Exercise instruments" disabled=move || library_source.get()=="Your imports" prop:value=move || library_instruments.get() on:change=move |event|library_instruments.set(event_target_value(&event))><option value="All">"All instruments"</option><option value="Snare">"Snare"</option><option value="Snare, Kick">"Snare, Kick"</option><option value="Snare, Hi-hat, Kick">"Snare, Hi-hat, Kick"</option><option value="Snare, Hi-hat, Kick, Toms">"Snare, Hi-hat, Kick, Toms"</option></select>
                  <label class="library-favourites-filter"><input type="checkbox" aria-label="Favourites only" prop:checked=move || library_favourites_only.get() on:change=move |event|library_favourites_only.set(event_target_checked(&event))/><span>"★ Only"</span></label>
                  <button class="library-reset" aria-label="Clear all library filters" on:click=move |_|{library_source.set("All".into());library_search.set(String::new());library_difficulty.set(None);library_type.set("All".into());library_technique.set("All".into());library_instruments.set("All".into());library_favourites_only.set(false);}>"Clear all"</button>
                </div>
                <p class="library-result-count" role="status">{move || {
                  let source=library_source.get();
                  let (matching,total)=(library_builtin_results.get().len()+library_import_results.get().len(),match source.as_str(){
                    "Built-in"=>browsable_builtin_count(),
                    "Your imports"=>saved_imports.get().len(),
                    _=>browsable_builtin_count()+saved_imports.get().len(),
                  });
                  format!("{} of {} exercises",matching,total)
                }}</p>
                <div class="library-page" role="list">
                  {move || {
                    let builtin_items: Vec<&'static BuiltinRudiment>=library_builtin_results.get();
                    let import_items: Vec<SavedMidiImport>=library_import_results.get();
                    if builtin_items.is_empty()&&import_items.is_empty(){
                      let source=library_source.get_untracked();
                      let (title,hint)=if source=="Your imports"&&saved_imports.get_untracked().is_empty(){
                        ("No personal imports yet","Import a MIDI file to add it to your library on this device.")
                      }else if library_favourites_only.get_untracked()&&favourites.get_untracked().builtin.len()+favourites.get_untracked().personal.len()>0{
                        ("No matching favourites","Adjust the search or filters, or reset them to see your starred exercises.")
                      }else if library_favourites_only.get_untracked(){
                        ("No favourites yet","Use the star on any exercise to keep it handy across every visit.")
                      }else{
                        ("No matching exercises","Adjust the search or filters, or reset them to see every exercise.")
                      };
                      view!{<div class="library-empty-state"><strong>{title}</strong><span>{hint}</span></div>}.into_any()
                    }else{
                      builtin_items.into_iter().map(|item|{
                        let midi_url=format!("public/exercises/rudiments/{}.mid",item.id);
                        let load_name=format!("{}.mid",item.title);
                        let load_id=item.id.clone();
                                                view!{
                          <article class="library-card bundled-entry" role="listitem">
                            <button class="library-load" on:click=move |_|{
                              library_open.set(false);
                              restore_library_focus();
                              load_bundled_from_library(&midi_url,&load_name,&load_id);
                            }><strong>{item.title.clone()}</strong><small>{format!("{} · {} · {}",item.difficulty.label(),builtin_type(item),builtin_instruments(item))}</small><small>{item.description.clone()}</small>{item.practice_cue.as_ref().map(|cue|view!{<small class="library-guidance">{cue.clone()}</small>})}</button>
                            <button class=move || if favourites.get().builtin.contains(&item.id){"library-favourite active"}else{"library-favourite"} aria-pressed=move || favourites.get().builtin.contains(&item.id).to_string() aria-label=move || if favourites.get().builtin.contains(&item.id){format!("Remove {} from favourites",item.title)}else{format!("Add {} to favourites",item.title)} on:click=move |event:web_sys::MouseEvent|{
                              event.stop_propagation();
                              favourites.update(|value|value.toggle_builtin(&item.id));
                              persist_favourites(favourites.get_untracked(),import_error);
                            }><span aria-hidden="true"><Star size=14/></span></button>
                          </article>
                        }.into_any()
                      }).chain(import_items.into_iter().map(|item|{
                        let hash=item.hash.clone();
                        let name=item.name.clone();
                        let duplicate_name=saved_imports.get_untracked().iter().filter(|saved|saved.name==name).count()>1;
                        let display_name=if duplicate_name{format!("{} · {}",name,&hash[..6])}else{name.clone()};
                        let class_hash=hash.clone();
                        let load_hash=hash.clone();
                        let delete_hash=hash.clone();
                        let delete_name=name.clone();
                        let fav_hash=hash.clone();
                        let fav_hash_class=fav_hash.clone();
                        let fav_hash_pressed=fav_hash.clone();
                        let fav_hash_label=fav_hash.clone();
                        view!{
                          <article class="library-card personal-library-card" role="listitem">
                            <button class=move || if selected_import.get().as_deref()==Some(class_hash.as_str()){"library-load selected"}else{"library-load"} aria-current=move || if selected_import.get().as_deref()==Some(hash.as_str()){"true"}else{"false"} on:click=move |_|{
                              library_open.set(false);
                              restore_library_focus();
                              let hash=load_hash.clone();
                              spawn_local(async move{
                                if let Err(error)=JsFuture::from(load_saved_import(&hash)).await{
                                  import_error.set(Some(format!("Saved MIDI file could not be loaded: {}",error.as_string().unwrap_or_else(||format!("{error:?}")))));
                                }
                              });
                            }><strong>{display_name}</strong><small>"Saved on this device"</small></button>
                            <button class=move || if favourites.get().personal.contains(&fav_hash_class){"library-favourite active"}else{"library-favourite"} aria-pressed=move || favourites.get().personal.contains(&fav_hash_pressed).to_string() aria-label=move || if favourites.get().personal.contains(&fav_hash_label){format!("Remove {name} from favourites")}else{format!("Add {name} to favourites")} on:click=move |event:web_sys::MouseEvent|{
                              event.stop_propagation();
                              favourites.update(|value|value.toggle_personal(fav_hash.as_str()));
                              persist_favourites(favourites.get_untracked(),import_error);
                            }><span aria-hidden="true"><Star size=14/></span></button>
                            <button id=format!("delete-import-{delete_hash}") class="library-delete" aria-label=format!("Delete {delete_name}") on:click=move |event:web_sys::MouseEvent|{
                              event.stop_propagation();
                              pending_import_delete.set(Some((delete_hash.clone(),delete_name.clone())));
                              focus_import_delete_cancel();
                            }>"Delete"</button>
                          </article>
                        }.into_any()
                      })).collect_view().into_any()
                    }
                  }}
                </div>
              </section>
              {move || pending_import_delete.get().map(|(hash,name)|{
                let backdrop_hash=hash.clone();
                let cancel_hash=hash.clone();
                let confirm_hash=hash.clone();
                view!{
                  <div class="delete-confirm-backdrop" on:click=move |event:web_sys::MouseEvent|{event.stop_propagation();dismiss_import_delete(pending_import_delete,backdrop_hash.clone());}>
                    <section id="import-delete-dialog" class="delete-confirm-dialog" role="alertdialog" aria-modal="true" aria-labelledby="import-delete-title" aria-describedby="import-delete-description" on:click=|event|event.stop_propagation() on:keydown=move |event:web_sys::KeyboardEvent|{
                      if event.key()=="Tab"{
                        trap_dialog_tab(&event,"#import-delete-dialog");
                        event.stop_propagation();
                      }
                    }>
                      <span class="eyebrow">"REMOVE IMPORT"</span>
                      <h2 id="import-delete-title">"Delete MIDI file?"</h2>
                      <p id="import-delete-description">{format!("“{name}” will be permanently removed from the MIDI library on this browser.")}</p>
                      <div class="delete-confirm-actions">
                        <button id="import-delete-cancel" on:click=move |event:web_sys::MouseEvent|{event.stop_propagation();dismiss_import_delete(pending_import_delete,cancel_hash.clone());}>"Cancel"</button>
                        <button class="delete-confirm-danger" on:click=move |event:web_sys::MouseEvent|{
                          event.stop_propagation();
                          pending_import_delete.set(None);
                          focus_library_close();
                          let hash=confirm_hash.clone();
                          spawn_local(async move{
                            match JsFuture::from(delete_import(&hash)).await{
                              Ok(_)=>{
                                saved_imports.update(|items|items.retain(|item|item.hash!=hash));
                                // A deleted import leaves no dangling favourite.
                                favourites.update(|value|value.personal.retain(|id|id!=&hash));
                                persist_favourites(favourites.get_untracked(),import_error);
                                if selected_import.get_untracked().as_deref()==Some(hash.as_str()){
                                  selected_import.set(None);
                                  if let Err(error)=JsFuture::from(save_last_import(JsValue::NULL)).await{
                                    import_error.set(Some(format!("File deleted, but the last-selection setting could not be updated: {}",error.as_string().unwrap_or_else(||format!("{error:?}")))));
                                  }
                                }
                              }
                              Err(error)=>import_error.set(Some(format!("Could not delete saved MIDI file: {}",error.as_string().unwrap_or_else(||format!("{error:?}"))))),
                            }
                          });
                        }>"Delete file"</button>
                      </div>
                    </section>
                  </div>
                }
              })}
            </div>
    }
}
