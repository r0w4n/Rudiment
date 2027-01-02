//! Saved sessions, MIDI imports and history loading.

use crate::progress::{is_white_mastery, timing_hit_counts};
use crate::{AppMode, load_session_page};
use js_sys::Array;
use leptos::prelude::*;
use rudiment_core::{InputSource, MidiBinding, ObservedHit, SessionSummary, performance_rating};
use serde::{Deserialize, Serialize};
use wasm_bindgen::JsValue;
use wasm_bindgen_futures::JsFuture;
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(super) struct SavedMidiImport {
    pub(super) hash: String,
    pub(super) name: String,
    pub(super) bytes: Vec<u8>,
}
/// Small, view-facing aggregates derived from a session's per-hit detail.
///
/// The statistics, recent-session and result views need only these values, so
/// they can be persisted next to the summary while the (much larger) observed
/// hits and full result list live in a separate IndexedDB store and are loaded
/// lazily for export. `None` on an older record means the aggregates are
/// derived from the inline detail when it is first read.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct SessionAggregates {
    pub(super) perfect: usize,
    pub(super) good: usize,
    pub(super) early: usize,
    pub(super) late: usize,
    pub(super) mastery: bool,
    pub(super) stars: u8,
}

impl SessionAggregates {
    pub(super) fn from_summary(summary: &SessionSummary) -> Self {
        let (perfect, good, early, late) = timing_hit_counts(summary);
        Self {
            perfect,
            good,
            early,
            late,
            mastery: is_white_mastery(summary),
            stars: performance_rating(summary).stars,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct SessionRecord {
    pub(super) id: String,
    pub(super) ended_at: String,
    pub(super) exercise_id: String,
    pub(super) exercise_title: String,
    #[serde(default)]
    pub(super) exercise_hash: String,
    pub(super) bpm: f64,
    pub(super) input_mode: InputSource,
    pub(super) scoring_version: String,
    pub(super) tolerance_ms: f64,
    pub(super) latency_ms: f64,
    pub(super) summary: SessionSummary,
    #[serde(default)]
    pub(super) observed: Vec<ObservedHit>,
    #[serde(default)]
    pub(super) aggregates: Option<SessionAggregates>,
    #[serde(default)]
    pub(super) schema_version: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) mode: Option<AppMode>,
}

impl SessionRecord {
    /// View-facing aggregates, derived from the full summary when this record
    /// predates their persistence or still carries its per-hit detail.
    pub(super) fn aggregates(&self) -> SessionAggregates {
        self.aggregates
            .unwrap_or_else(|| SessionAggregates::from_summary(&self.summary))
    }

    pub(super) fn timing_counts(&self) -> (usize, usize, usize, usize) {
        let aggregates = self.aggregates();
        (
            aggregates.perfect,
            aggregates.good,
            aggregates.early,
            aggregates.late,
        )
    }

    pub(super) fn stars(&self) -> u8 {
        self.aggregates().stars
    }

    pub(super) fn mastery(&self) -> bool {
        self.aggregates().mastery
    }

    /// Freezes the aggregates before the per-hit detail is split out for
    /// storage, so a reloaded record renders exactly like the live one.
    pub(super) fn with_aggregates(mut self) -> Self {
        if self.aggregates.is_none() {
            self.aggregates = Some(SessionAggregates::from_summary(&self.summary));
        }
        self
    }

    /// Keeps only what the history views read. Used when loading: a record
    /// written before detail was split out still has its results and observed
    /// hits inline in IndexedDB (so export is unaffected), but there is no
    /// reason to hold them in memory once the aggregates are known.
    pub(super) fn into_compact(mut self) -> Self {
        if self.aggregates.is_none() {
            self.aggregates = Some(SessionAggregates::from_summary(&self.summary));
        }
        self.observed = Vec::new();
        self.summary.results = Vec::new();
        self
    }
}

/// One completed warm-up, persisted separately from ordinary exercise
/// history. Warm-ups are ephemeral generated exercises, so they never enter
/// the library, high scores or mastery records; this compact record keeps only
/// what the completion chart and its comparisons need.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct WarmUpSessionRecord {
    pub(super) id: String,
    pub(super) ended_at: String,
    pub(super) score: f64,
    pub(super) bpm: f64,
    pub(super) difficulty: String,
    pub(super) exercise_ids: Vec<String>,
}

impl WarmUpSessionRecord {
    pub(super) fn from_session(
        session: &SessionRecord,
        plan: &crate::warm_up::WarmUpPlan,
    ) -> Option<Self> {
        Some(Self {
            id: session.id.clone(),
            ended_at: session.ended_at.clone(),
            score: session.summary.score?,
            bpm: session.bpm,
            difficulty: plan.difficulty.clone(),
            exercise_ids: plan.exercise_ids.clone(),
        })
    }
}
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub(super) struct SavedMidiProfile {
    pub(super) id: String,
    #[serde(default)]
    pub(super) bindings: Vec<MidiBinding>,
}
/// Counts returned by the bridge after a history import merge (issue 463).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(super) struct HistoryImportSummary {
    pub(super) added: usize,
    pub(super) updated: usize,
    pub(super) unchanged: usize,
    pub(super) file_name: String,
    pub(super) schema_version: u32,
}

/// Message of a rejected JS promise, whether it rejected with a string or an
/// Error object.
pub(super) fn js_error_message(error: &JsValue) -> String {
    error
        .as_string()
        .or_else(|| {
            js_sys::Reflect::get(error, &JsValue::from_str("message"))
                .ok()
                .and_then(|message| message.as_string())
        })
        .unwrap_or_else(|| format!("{error:?}"))
}

/// Reads the session index in bounded pages and publishes the compact records.
///
/// Issue 380 revision: each page is a small JS array; every record is
/// deserialised, compacted and dropped before the next one, so legacy inline
/// detail is never held for the whole store at once. Reused after a history
/// import so the views see the merged store without a reload.
pub(super) async fn reload_history(
    history: RwSignal<Vec<SessionRecord>>,
    incomplete_history: RwSignal<usize>,
    warm_up_history_ready: RwSignal<bool>,
    history_read_error: RwSignal<Option<String>>,
) {
    const SESSION_PAGE_SIZE: usize = 20;
    let mut items = Vec::new();
    let mut total = 0usize;
    let mut after: Option<String> = None;
    loop {
        let value = match JsFuture::from(load_session_page(after.clone(), SESSION_PAGE_SIZE)).await
        {
            Ok(value) => value,
            Err(error) => {
                // A failed page read is not an empty history (issue 778). Keep
                // the last good index, do not mark warm-up history ready from
                // a failed read, and report the read as unavailable.
                incomplete_history.set(0);
                history_read_error.set(Some(format!(
                    "History could not be read from this browser: {}. Showing the last loaded history; progress may be incomplete.",
                    js_error_message(&error)
                )));
                return;
            }
        };
        let records = Array::from(&value);
        let count = records.length() as usize;
        if count == 0 {
            break;
        }
        total += count;
        for record in records.iter() {
            if let Ok(parsed) = serde_wasm_bindgen::from_value::<SessionRecord>(record) {
                items.push(parsed.into_compact());
            }
        }
        let last_id = records.iter().last().and_then(|record| {
            js_sys::Reflect::get(&record, &JsValue::from_str("id"))
                .ok()
                .and_then(|id| id.as_string())
        });
        if count < SESSION_PAGE_SIZE {
            break;
        }
        match last_id {
            Some(id) => after = Some(id),
            None => break,
        }
    }
    history_read_error.set(None);
    incomplete_history.set(total.saturating_sub(items.len()));
    items.sort_by(|left, right| {
        left.ended_at
            .cmp(&right.ended_at)
            .then_with(|| left.id.cmp(&right.id))
    });
    history.set(items);
    warm_up_history_ready.set(true);
}

/// Reads only the source observations needed by Coach C10. Missing, malformed
/// or unreadable detail is deliberately returned as `None`, so the caller
/// falls back to the ordinary plan instead of treating uncertainty as MIDI.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
#[allow(dead_code)]
pub(super) struct SessionDetailSource {
    pub(super) id: String,
    pub(super) ended_at: String,
    pub(super) observed: Vec<ObservedHit>,
}

#[allow(dead_code)]
pub(super) async fn load_session_detail(id: &str) -> Option<SessionDetailSource> {
    let value = JsFuture::from(crate::load_session_detail(id)).await.ok()?;
    if value.is_null() || value.is_undefined() {
        return None;
    }
    serde_wasm_bindgen::from_value(value).ok()
}
