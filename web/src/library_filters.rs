//! Library catalogue facets, filters and their persisted selections.
//!
//! Filters consume catalogue metadata through the crate-root aliases; the
//! catalogue never depends on this module.

use leptos::prelude::{RwSignal, Set};
use serde::{Deserialize, Serialize};
use wasm_bindgen::JsValue;
use wasm_bindgen_futures::{JsFuture, spawn_local};

use crate::{BuiltinRudiment, Difficulty, SavedMidiImport, save_favourites};

// Library catalogue metadata (issue 117, catalogue from #116). Built-in
// entries carry their authoritative manifest metadata: exercise type,
// technique tags and an instrument list derived from the supplied manifest's
// GM mapping. Personal imports carry unknown metadata and match only the
// "All" value of a facet.
pub(super) fn builtin_type(item: &BuiltinRudiment) -> &str {
    &item.exercise_type
}

// The manifest stores lowercase tags; the library facet shows them
// title-cased. Multi-technique entries match any of their tags.
fn builtin_techniques(item: &BuiltinRudiment) -> Vec<String> {
    item.technique_tags
        .iter()
        .map(|tag| {
            let mut characters = tag.chars();
            match characters.next() {
                Some(first) => first.to_uppercase().collect::<String>() + characters.as_str(),
                None => String::new(),
            }
        })
        .collect()
}

pub(super) fn builtin_instruments(item: &BuiltinRudiment) -> String {
    let available: std::collections::BTreeSet<&str> = item
        .instruments
        .iter()
        .map(|instrument| instrument.as_str())
        .collect();
    let mut parts: Vec<&str> = Vec::new();
    if available.contains("snare") {
        parts.push("Snare");
    }
    if available.contains("closed hi-hat") || available.contains("pedal hi-hat") {
        parts.push("Hi-hat");
    }
    if available.contains("kick") {
        parts.push("Kick");
    }
    if available.contains("high tom")
        || available.contains("mid tom")
        || available.contains("floor tom")
    {
        parts.push("Toms");
    }
    if parts.is_empty() {
        // Unknown instruments stay grouped under the generic kit label.
        "Snare".to_string()
    } else {
        parts.join(", ")
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(super) struct Favourites {
    pub(super) builtin: Vec<String>,
    pub(super) personal: Vec<String>,
}

impl Favourites {
    pub(super) fn toggle_builtin(&mut self, id: &str) {
        if let Some(position) = self.builtin.iter().position(|item| item == id) {
            self.builtin.remove(position);
        } else {
            self.builtin.push(id.to_string());
        }
    }

    pub(super) fn toggle_personal(&mut self, hash: &str) {
        if let Some(position) = self.personal.iter().position(|item| item == hash) {
            self.personal.remove(position);
        } else {
            self.personal.push(hash.to_string());
        }
    }
}

// Shared filter rules so every view applies the same combinable predicates.
#[derive(Clone)]
pub(super) struct LibraryFilters {
    pub(super) search: String,
    pub(super) difficulty: Option<Difficulty>,
    pub(super) kind: String,
    pub(super) technique: String,
    pub(super) instruments: String,
    pub(super) favourites_only: bool,
    pub(super) favourites: Favourites,
}

impl PartialEq for LibraryFilters {
    fn eq(&self, other: &Self) -> bool {
        self.search == other.search
            && self.difficulty == other.difficulty
            && self.kind == other.kind
            && self.technique == other.technique
            && self.instruments == other.instruments
            && self.favourites_only == other.favourites_only
            && self.favourites == other.favourites
    }
}

impl LibraryFilters {
    pub(super) fn matches_builtin(&self, item: &BuiltinRudiment) -> bool {
        if !self.search.is_empty() {
            let query = self.search.to_lowercase();
            let hay = format!(
                "{} {} {}",
                item.title,
                item.description,
                item.technique_tags.join(" ")
            );
            if !hay.to_lowercase().contains(&query) {
                return false;
            }
        }
        if self
            .difficulty
            .is_some_and(|level| item.difficulty != level)
        {
            return false;
        }
        if self.kind != "All" && builtin_type(item) != self.kind {
            return false;
        }
        if self.technique != "All" && !builtin_techniques(item).contains(&self.technique) {
            return false;
        }
        if self.instruments != "All" && builtin_instruments(item) != self.instruments {
            return false;
        }
        if self.favourites_only && !self.favourites.builtin.contains(&item.id) {
            return false;
        }
        true
    }

    pub(super) fn matches_import(&self, item: &SavedMidiImport) -> bool {
        // Imports carry unknown difficulty/technique/instrument facets, so a
        // specific facet value excludes them; the name search and favourites
        // still apply.
        if !self.search.is_empty()
            && !item
                .name
                .to_lowercase()
                .contains(&self.search.to_lowercase())
        {
            return false;
        }
        if self.kind != "All"
            || self.difficulty.is_some()
            || self.technique != "All"
            || self.instruments != "All"
        {
            return false;
        }
        if self.favourites_only && !self.favourites.personal.contains(&item.hash) {
            return false;
        }
        true
    }
}

// Filter selections persist in local storage (issue 117 feedback) so reopening
// the library or reloading the page restores them. Only the *selections* are
// persisted: the collapsed/expanded panel state deliberately starts collapsed
// on every open. Values are sanitised against the current facet options so a
// stale stored value can never hide the whole catalogue.
#[derive(Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub(super) struct SavedLibraryFilters {
    pub(super) source: Option<String>,
    pub(super) difficulty: Option<String>,
    pub(super) kind: Option<String>,
    pub(super) technique: Option<String>,
    pub(super) instruments: Option<String>,
    pub(super) favourites_only: Option<bool>,
}

pub(super) const LIBRARY_SOURCES: [&str; 3] = ["All", "Built-in", "Your imports"];
// Facet vocabularies follow the versioned catalogue manifest (#116): exercise
// types come straight from `exercise_type`, techniques from the manifest's
// lowercase `technique_tags` (shown title-cased), and instruments from the
// manifest instrument lists (see `builtin_instruments`).
pub(super) const LIBRARY_TYPES: [&str; 6] = [
    "All",
    "Rudiment",
    "Technical Exercise",
    "Pyramid",
    "Groove",
    "Warm-up",
];
pub(super) const LIBRARY_TECHNIQUES: [&str; 12] = [
    "All",
    "Accents",
    "Coordination",
    "Doubles",
    "Drags",
    "Flams",
    "Ghost notes",
    "Grooves",
    "Paradiddles",
    "Rolls",
    "Singles",
    "Subdivisions",
];
pub(super) const LIBRARY_INSTRUMENTS: [&str; 5] = [
    "All",
    "Snare",
    "Snare, Kick",
    "Snare, Hi-hat, Kick",
    "Snare, Hi-hat, Kick, Toms",
];

pub(super) fn sanitise_library_facet(value: Option<String>, allowed: &[&str]) -> String {
    value
        .filter(|candidate| allowed.contains(&candidate.as_str()))
        .unwrap_or_else(|| "All".to_string())
}

// Favourite persistence: one IndexedDB write per toggle, failures surface in
// the existing import-error row without interrupting the library.
pub(super) fn persist_favourites(value: Favourites, import_error: RwSignal<Option<String>>) {
    spawn_local(async move {
        let payload = serde_wasm_bindgen::to_value(&value).unwrap_or(JsValue::NULL);
        if let Err(error) = JsFuture::from(save_favourites(payload)).await {
            import_error.set(Some(format!(
                "Favourites could not be saved: {}",
                error.as_string().unwrap_or_else(|| format!("{error:?}"))
            )));
        }
    });
}
