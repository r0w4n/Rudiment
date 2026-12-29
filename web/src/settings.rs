//! Persisted player profiles and settings.

use leptos::prelude::*;
use rudiment_core::practice::{BeatPattern, ClickMix, GapCycle};
use serde::{Deserialize, Serialize};
use wasm_bindgen::JsValue;
use wasm_bindgen_futures::{JsFuture, spawn_local};

use crate::{
    AdaptiveSettings, AppMode, MidiBinding, PrecisionState, RepeatTolerance, save_settings,
};

/// A named local player (issue 391). The id is stable across renames so the
/// profile's stored data is never re-keyed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub(super) struct PlayerProfile {
    pub(super) id: String,
    pub(super) name: String,
}

/// Registry returned by the bridge. `needsSelection` is true only when
/// multi-user mode is active with more than one player and no player has been
/// chosen for this launch.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub(super) struct ProfileRegistry {
    pub(super) multi_user: bool,
    pub(super) profiles: Vec<PlayerProfile>,
    pub(super) active_id: Option<String>,
    pub(super) needs_selection: bool,
}

impl ProfileRegistry {
    /// True while startup still needs a player choice: either the bridge
    /// reported a multi-player registry with no selection, or the picker is
    /// still blocking with no active player (for example after deleting one of
    /// two players in the chooser).
    pub(super) fn selection_pending(&self) -> bool {
        self.needs_selection || (self.multi_user && self.active_id.is_none())
    }
}

/// Which profile dialog the player chooser or Settings is showing.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum ProfilePrompt {
    Enable,
    Add,
    Rename(PlayerProfile),
    Delete(PlayerProfile),
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub(super) struct Settings {
    pub(super) mode: Option<AppMode>,
    pub(super) bpm: Option<f64>,
    pub(super) count_in_bars: Option<u8>,
    pub(super) subdivision: Option<u8>,
    pub(super) timbre: Option<String>,
    pub(super) metronome: Option<bool>,
    pub(super) click_volume: Option<f64>,
    /// Per-role click levels (D3). Absent means the current full-level sound.
    pub(super) click_mix: Option<ClickMix>,
    /// Per-main-beat accent/mute pattern (D4). Absent means the standard one.
    pub(super) beat_pattern: Option<BeatPattern>,
    /// Repeating audible/quiet bar cycle for manual practice (D5). Absent or
    /// with no quiet bars means today's continuous click.
    pub(super) gap: Option<GapCycle>,
    pub(super) snare_volume: Option<f64>,
    pub(super) snare_muted: Option<bool>,
    pub(super) snare_reference_mode: Option<String>,
    pub(super) loops: Option<u8>,
    pub(super) repeat_bar_until_good: Option<bool>,
    pub(super) repeat_tolerance: Option<RepeatTolerance>,
    pub(super) selection_start_bar: Option<usize>,
    pub(super) selection_end_bar: Option<usize>,
    pub(super) selected_bars: Option<Vec<usize>>,
    pub(super) latency_ms: Option<f64>,
    pub(super) on_time_ms: Option<f64>,
    pub(super) excellent_ms: Option<f64>,
    pub(super) snare_note: Option<u8>,
    pub(super) snare_channel: Option<u8>,
    pub(super) midi_bindings: Option<Vec<MidiBinding>>,
    pub(super) last_import_hash: Option<String>,
    pub(super) auto_show_statistics: Option<bool>,
    pub(super) auto_reset_on_miss: Option<bool>,
    pub(super) adaptive: Option<AdaptiveSettings>,
    pub(super) selected_track: Option<usize>,
    pub(super) learning_path: Option<String>,
    /// Marks a path chosen explicitly; absent in legacy records that always
    /// persisted the default Foundations tab.
    pub(super) learning_path_explicit: Option<bool>,
    pub(super) active_pathway: Option<String>,
    /// Adaptive precision projection state (issue 209), schema-versioned in
    /// `rudiment_core::precision`. Absent/invalid/legacy data falls back to
    /// the cold-start default.
    pub(super) precision: Option<PrecisionState>,
}

impl Settings {
    pub(super) fn has_explicit_learning_path(&self) -> bool {
        self.learning_path_explicit.unwrap_or_else(|| {
            self.active_pathway
                .as_deref()
                .and_then(crate::learning_paths::path)
                .is_some()
                || self
                    .learning_path
                    .as_deref()
                    .is_some_and(|path| path != "foundations")
        })
    }
}

/// A stored settings record read field by field. `rejected` names the fields
/// that could not be interpreted; `recovered` counts the fields that could, so
/// the caller can tell an empty record from an unreadable one.
pub(super) struct RecoveredSettings {
    pub(super) settings: Settings,
    pub(super) rejected: Vec<String>,
    pub(super) recovered: usize,
}

/// Convert a value read from IndexedDB into plain JSON. `JSON.stringify` drops
/// `undefined` members, which is exactly how the settings record is written.
pub(super) fn settings_json(value: &JsValue) -> Result<serde_json::Value, String> {
    let text = js_sys::JSON::stringify(value)
        .ok()
        .and_then(|text| text.as_string())
        .ok_or_else(|| "the saved record is not valid JSON".to_string())?;
    serde_json::from_str(&text)
        .map_err(|error| format!("the saved record is not valid JSON: {error}"))
}

/// Read a stored settings object field by field. A single malformed field
/// (for example a precision state from another schema) must not discard the
/// valid fields beside it: that is how a stored 111 BPM used to reload as the
/// 60 BPM default and then get overwritten by autosave.
pub(super) fn recover_settings(value: &serde_json::Value) -> Option<RecoveredSettings> {
    let object = value.as_object()?;
    let mut recovered = RecoveredSettings {
        settings: Settings::default(),
        rejected: Vec::new(),
        recovered: 0,
    };
    macro_rules! field {
        ($key:literal, $member:ident, $ty:ty) => {
            match object.get($key) {
                None | Some(serde_json::Value::Null) => {}
                Some(raw) => match serde_json::from_value::<$ty>(raw.clone()) {
                    Ok(parsed) => {
                        recovered.settings.$member = Some(parsed);
                        recovered.recovered += 1;
                    }
                    Err(_) => recovered.rejected.push($key.to_string()),
                },
            }
        };
    }
    field!("mode", mode, AppMode);
    field!("bpm", bpm, f64);
    field!("countInBars", count_in_bars, u8);
    field!("subdivision", subdivision, u8);
    field!("timbre", timbre, String);
    field!("metronome", metronome, bool);
    field!("clickVolume", click_volume, f64);
    field!("clickMix", click_mix, ClickMix);
    field!("beatPattern", beat_pattern, BeatPattern);
    field!("gap", gap, GapCycle);
    // Legacy migration (D5 review): records written before the `enabled`
    // flag existed have no way to express "disabled" — quiet bars in such a
    // record always meant an active cycle. Infer once here so the flag's
    // absence is not confused with an explicit disable, which must survive
    // every reload.
    if let Some(gap) = recovered.settings.gap.as_mut()
        && gap.quiet_bars > 0
        && object
            .get("gap")
            .and_then(|raw| raw.get("enabled"))
            .is_none()
    {
        gap.enabled = true;
        gap.ever_active = true;
    }
    field!("snareVolume", snare_volume, f64);
    field!("snareMuted", snare_muted, bool);
    field!("snareReferenceMode", snare_reference_mode, String);
    field!("loops", loops, u8);
    field!("repeatBarUntilGood", repeat_bar_until_good, bool);
    field!("repeatTolerance", repeat_tolerance, RepeatTolerance);
    field!("selectionStartBar", selection_start_bar, usize);
    field!("selectionEndBar", selection_end_bar, usize);
    field!("selectedBars", selected_bars, Vec<usize>);
    field!("latencyMs", latency_ms, f64);
    field!("onTimeMs", on_time_ms, f64);
    field!("excellentMs", excellent_ms, f64);
    field!("snareNote", snare_note, u8);
    field!("snareChannel", snare_channel, u8);
    field!("midiBindings", midi_bindings, Vec<MidiBinding>);
    field!("lastImportHash", last_import_hash, String);
    field!("autoShowStatistics", auto_show_statistics, bool);
    field!("autoResetOnMiss", auto_reset_on_miss, bool);
    field!("adaptive", adaptive, AdaptiveSettings);
    field!("selectedTrack", selected_track, usize);
    field!("learningPath", learning_path, String);
    field!("learningPathExplicit", learning_path_explicit, bool);
    field!("activePathway", active_pathway, String);
    field!("precision", precision, PrecisionState);
    Some(recovered)
}

#[cfg(test)]
#[test]
fn retired_diagnosis_fields_do_not_block_settings_recovery() {
    let old = serde_json::json!({
        "bpm": 111,
        "diagnosisEnabled": "invalid",
        "diagnosisDismissed": "old exercise",
    });
    let recovered = recover_settings(&old).unwrap();
    assert_eq!(recovered.settings.bpm, Some(111.0));
    assert!(recovered.rejected.is_empty());
    let next = serde_json::to_value(&recovered.settings).unwrap();
    assert!(next.get("diagnosisEnabled").is_none());
    assert!(next.get("diagnosisDismissed").is_none());
}

pub(super) fn persist_settings(settings: Settings, error: RwSignal<Option<String>>) {
    match serde_wasm_bindgen::to_value(&settings) {
        Ok(value) => spawn_local(async move {
            if let Err(failure) = JsFuture::from(save_settings(value)).await {
                error.set(Some(format!(
                    "Settings could not be saved: {}",
                    failure
                        .as_string()
                        .unwrap_or_else(|| format!("{failure:?}"))
                )));
            }
        }),
        Err(failure) => error.set(Some(format!("Settings could not be saved: {failure}"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_default_foundations_path_is_not_an_explicit_choice() {
        let legacy_default = recover_settings(&serde_json::json!({
            "learningPath": "foundations"
        }))
        .unwrap()
        .settings;
        assert!(!legacy_default.has_explicit_learning_path());

        let legacy_active_path = recover_settings(&serde_json::json!({
            "learningPath": "foundations",
            "activePathway": "foundations"
        }))
        .unwrap()
        .settings;
        assert!(legacy_active_path.has_explicit_learning_path());

        let legacy_nondefault_path = recover_settings(&serde_json::json!({
            "learningPath": "pas-40"
        }))
        .unwrap()
        .settings;
        assert!(legacy_nondefault_path.has_explicit_learning_path());

        let current_explicit_choice = recover_settings(&serde_json::json!({
            "learningPath": "foundations",
            "learningPathExplicit": true
        }))
        .unwrap()
        .settings;
        assert!(current_explicit_choice.has_explicit_learning_path());

        let current_unselected_default = recover_settings(&serde_json::json!({
            "learningPathExplicit": false
        }))
        .unwrap()
        .settings;
        assert!(!current_unselected_default.has_explicit_learning_path());
    }

    #[test]
    fn legacy_gap_records_without_an_enabled_flag_infer_active() {
        // Records written before the `enabled` flag existed had no way to
        // express "disabled": quiet bars always meant an active cycle. The
        // recovery boundary infers that once; an explicit false must never
        // be resurrected by a clamp (the round-2 regression this pins).
        let legacy = serde_json::json!({"gap": {"audibleBars": 4, "quietBars": 2}});
        let recovered = recover_settings(&legacy).expect("recovery must succeed");
        assert!(
            recovered.rejected.is_empty(),
            "unexpectedly rejected: {:?}",
            recovered.rejected
        );
        let gap = recovered
            .settings
            .gap
            .as_ref()
            .expect("gap must be recovered");
        assert!(
            gap.enabled,
            "a missing flag on a configured record infers active"
        );
        assert!(gap.clamped().is_active());

        let explicit_off =
            serde_json::json!({"gap": {"audibleBars": 4, "quietBars": 2, "enabled": false}});
        let recovered = recover_settings(&explicit_off).unwrap();
        let gap = recovered.settings.gap.as_ref().unwrap();
        assert!(!gap.enabled);
        assert!(
            !gap.clamped().is_active(),
            "an explicit disable survives recovery and clamp"
        );

        let explicit_on =
            serde_json::json!({"gap": {"audibleBars": 4, "quietBars": 2, "enabled": true}});
        let recovered = recover_settings(&explicit_on).unwrap();
        assert!(recovered.settings.gap.as_ref().unwrap().enabled);
    }
}
