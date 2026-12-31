//! PAS04 unscored technique lesson: guidance, practice state and persistence.
use leptos::prelude::*;
use rudiment_core::practice::{CountIn, ExecutionStart};
use rudiment_core::{Exercise, ObservedHit};
use std::collections::BTreeSet;
use wasm_bindgen::{JsCast, JsValue};

fn storage_key() -> String {
    if browser_get("localStorage", "rudiment-profiles").is_none() {
        return "rudiment-technique-lessons".into();
    }
    match browser_get("sessionStorage", "rudiment-active-profile") {
        Some(id) => format!("rudiment-profile-{id}:rudiment-technique-lessons"),
        None => "rudiment-profile-pending:rudiment-technique-lessons".into(),
    }
}

fn browser_get(storage_name: &str, key: &str) -> Option<String> {
    let window = web_sys::window()?;
    let storage = js_sys::Reflect::get(&window, &JsValue::from_str(storage_name)).ok()?;
    if !storage.is_object() {
        return None;
    }
    let get_item = js_sys::Reflect::get(&storage, &JsValue::from_str("getItem"))
        .ok()?
        .dyn_into::<js_sys::Function>()
        .ok()?;
    get_item
        .call1(&storage, &JsValue::from_str(key))
        .ok()?
        .as_string()
}

fn browser_set(key: &str, value: &str) {
    let Some(window) = web_sys::window() else {
        return;
    };
    let Ok(storage) = js_sys::Reflect::get(&window, &JsValue::from_str("localStorage")) else {
        return;
    };
    if !storage.is_object() {
        return;
    }
    let Ok(set_item) = js_sys::Reflect::get(&storage, &JsValue::from_str("setItem"))
        .and_then(|value| value.dyn_into::<js_sys::Function>())
    else {
        return;
    };
    let _ = set_item.call2(&storage, &JsValue::from_str(key), &JsValue::from_str(value));
}

pub(super) fn load_practised() -> BTreeSet<String> {
    let Some(raw) = browser_get("localStorage", &storage_key()) else {
        return BTreeSet::new();
    };
    serde_json::from_str::<Vec<String>>(&raw)
        .map(|values| values.into_iter().collect())
        .unwrap_or_default()
}

pub(super) fn mark_practised(signal: RwSignal<BTreeSet<String>>, exercise_id: &str) {
    signal.update(|items| {
        items.insert(exercise_id.to_string());
    });
    let snapshot: Vec<String> = signal.get_untracked().into_iter().collect();
    if let Ok(value) = serde_json::to_string(&snapshot) {
        browser_set(&storage_key(), &value);
    }
}

pub(super) struct GuidanceInputs {
    pub(super) exercise: RwSignal<Exercise>,
    pub(super) technique_drill: RwSignal<bool>,
    pub(super) technique_practised: RwSignal<BTreeSet<String>>,
    pub(super) adaptive_mode: RwSignal<bool>,
    pub(super) phase: RwSignal<String>,
    pub(super) observed: RwSignal<Vec<ObservedHit>>,
    pub(super) result: RwSignal<Option<crate::SessionRecord>>,
    pub(super) count_in: RwSignal<u8>,
    pub(super) start_drill: StoredValue<crate::StartRun, LocalStorage>,
}

include!("guidance_views.rs");
