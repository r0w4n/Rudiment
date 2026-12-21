//! Append-only event log for local, network-free state synchronisation.
//!
//! IndexedDB remains the source of truth for Rudiment's state. This module is
//! the browser-independent data model that can mirror that state as immutable
//! events, merge logs that were produced independently and replay them into
//! the same materialised state. It intentionally performs no I/O, has no
//! network or account concept, and does not replace the existing stores.
//!
//! The merge is a deterministic set union by event id followed by a total
//! order, so it is commutative, associative and idempotent: receiving the same
//! events twice, or in a different order, cannot change the replayed result.
//! Session events are grow-only by convention (a recorded run is never
//! rewritten), while mastery, profile and settings entries are last-writer-wins
//! registers. A delete is an ordinary event with a later order key, which keeps
//! it as a tombstone instead of letting an older set resurrect the value.
//!
//! Keys are opaque strings owned by the caller. The integration layer is
//! expected to namespace them when several local players share one log (for
//! example `profile:<id>:bpm`) so independent scopes cannot collide.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::BTreeMap;

/// Version of the persisted event envelope. Events from a newer schema are
/// still merged by their stable fields, but callers can inspect this to decide
/// whether they understand the payload.
pub const EVENT_LOG_SCHEMA_VERSION: u16 = 1;

/// The kind of application data an event carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Entity {
    Session,
    Mastery,
    Profile,
    Settings,
}

impl Entity {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Session => "session",
            Self::Mastery => "mastery",
            Self::Profile => "profile",
            Self::Settings => "settings",
        }
    }
}

/// Whether an event writes a value or removes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EventKind {
    Set,
    Delete,
}

/// One immutable fact in the log.
///
/// `id` is the deduplication identity and must be stable for the lifetime of
/// the fact. `origin` identifies one local log (an installation or browser
/// profile), and `sequence` is monotonic within that origin. Neither is a user
/// identity; they only provide a deterministic tie-break when two logs edited
/// the same key at the same wall-clock millisecond.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoggedEvent {
    #[serde(default = "default_schema_version")]
    pub schema_version: u16,
    pub id: String,
    pub origin: String,
    pub sequence: u64,
    pub timestamp_ms: i64,
    pub entity: Entity,
    pub key: String,
    pub kind: EventKind,
    #[serde(default)]
    pub value: Value,
}

fn default_schema_version() -> u16 {
    EVENT_LOG_SCHEMA_VERSION
}

impl LoggedEvent {
    /// Create a value-writing event. `id` must be unique for this fact.
    #[allow(clippy::too_many_arguments)]
    pub fn set(
        id: impl Into<String>,
        origin: impl Into<String>,
        sequence: u64,
        timestamp_ms: i64,
        entity: Entity,
        key: impl Into<String>,
        value: Value,
    ) -> Self {
        Self {
            schema_version: EVENT_LOG_SCHEMA_VERSION,
            id: id.into(),
            origin: origin.into(),
            sequence,
            timestamp_ms,
            entity,
            key: key.into(),
            kind: EventKind::Set,
            value,
        }
    }

    /// Create a tombstone event. A delete only wins over writes with an
    /// earlier order key, so an older set can never resurrect the value.
    #[allow(clippy::too_many_arguments)]
    pub fn delete(
        id: impl Into<String>,
        origin: impl Into<String>,
        sequence: u64,
        timestamp_ms: i64,
        entity: Entity,
        key: impl Into<String>,
    ) -> Self {
        Self {
            schema_version: EVENT_LOG_SCHEMA_VERSION,
            id: id.into(),
            origin: origin.into(),
            sequence,
            timestamp_ms,
            entity,
            key: key.into(),
            kind: EventKind::Delete,
            value: Value::Null,
        }
    }

    /// The total order used by merge and replay. Wall-clock time is only a
    /// hint: origin, sequence and id make the order deterministic even when
    /// clocks are equal, skewed or move backwards.
    fn order_key(&self) -> (i64, &str, u64, &str) {
        (
            self.timestamp_ms,
            self.origin.as_str(),
            self.sequence,
            self.id.as_str(),
        )
    }
}

/// Merge any number of event streams into one canonical log.
///
/// Duplicate ids collapse to the event with the greatest order key, and the
/// result is sorted by that key. Passing the same events in another order, or
/// passing them twice, yields exactly the same vector.
pub fn merge_events<'a>(events: impl IntoIterator<Item = &'a LoggedEvent>) -> Vec<LoggedEvent> {
    let mut by_id: BTreeMap<&str, &LoggedEvent> = BTreeMap::new();
    for event in events {
        match by_id.get(event.id.as_str()) {
            Some(existing) if event.order_key() <= existing.order_key() => {}
            _ => {
                by_id.insert(event.id.as_str(), event);
            }
        }
    }
    let mut merged: Vec<LoggedEvent> = by_id.into_values().cloned().collect();
    merged.sort_by(|left, right| left.order_key().cmp(&right.order_key()));
    merged
}

/// Materialised application state produced by replaying a log.
///
/// Every entity is a keyed map. Session entries are the compact records the
/// existing IndexedDB stores hold; mastery, profile and settings entries keep
/// the same JSON values they had before the log existed.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ReplayedState {
    pub sessions: BTreeMap<String, Value>,
    pub mastery: BTreeMap<String, Value>,
    pub profiles: BTreeMap<String, Value>,
    pub settings: BTreeMap<String, Value>,
}

impl ReplayedState {
    fn map_mut(&mut self, entity: Entity) -> &mut BTreeMap<String, Value> {
        match entity {
            Entity::Session => &mut self.sessions,
            Entity::Mastery => &mut self.mastery,
            Entity::Profile => &mut self.profiles,
            Entity::Settings => &mut self.settings,
        }
    }

    fn apply(&mut self, event: &LoggedEvent) {
        let map = self.map_mut(event.entity);
        match event.kind {
            EventKind::Set => {
                map.insert(event.key.clone(), event.value.clone());
            }
            EventKind::Delete => {
                map.remove(&event.key);
            }
        }
    }
}

/// Replay a log into materialised state.
///
/// The input is merged first, so callers may pass an unsorted or duplicated
/// log. Replay is a pure fold: no event is mutated and no clock is read.
pub fn replay(events: &[LoggedEvent]) -> ReplayedState {
    let mut state = ReplayedState::default();
    for event in merge_events(events) {
        state.apply(&event);
    }
    state
}

/// A snapshot of the mutable state that exists before the event log.
///
/// This mirrors what the IndexedDB stores hold today: session records, profile
/// records, the logical settings map and any persisted mastery entries. Values
/// stay as JSON so migration preserves them byte-for-byte instead of
/// reinterpreting a record written by an older application version.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LegacyState {
    pub sessions: Vec<Value>,
    pub profiles: Vec<Value>,
    pub mastery: BTreeMap<String, Value>,
    pub settings: BTreeMap<String, Value>,
}

fn record_id(value: &Value, fallback: &str) -> String {
    value
        .get("id")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
        .unwrap_or(fallback)
        .to_string()
}

fn migration_event(
    origin: &str,
    sequence: u64,
    entity: Entity,
    key: String,
    value: Value,
) -> LoggedEvent {
    LoggedEvent::set(
        format!("{origin}:migration:{}:{key}", entity.as_str()),
        origin,
        sequence,
        0,
        entity,
        key,
        value,
    )
}

/// Turn the current mutable state into an equivalent append-only log.
///
/// The generated ids depend only on the origin and the record key, so running
/// migration again (after a crash, or on a device that still has the old
/// stores) produces events that merge away instead of duplicating history.
/// Migration events use timestamp zero, so any later user edit wins.
pub fn migrate_legacy_state(legacy: &LegacyState, origin: &str) -> Vec<LoggedEvent> {
    let mut events = Vec::new();
    let mut sequence = 0u64;

    for (index, session) in legacy.sessions.iter().enumerate() {
        let key = record_id(session, &format!("session-{index}"));
        events.push(migration_event(
            origin,
            sequence,
            Entity::Session,
            key,
            session.clone(),
        ));
        sequence += 1;
    }
    for (index, profile) in legacy.profiles.iter().enumerate() {
        let key = record_id(profile, &format!("profile-{index}"));
        events.push(migration_event(
            origin,
            sequence,
            Entity::Profile,
            key,
            profile.clone(),
        ));
        sequence += 1;
    }
    for (key, value) in &legacy.mastery {
        events.push(migration_event(
            origin,
            sequence,
            Entity::Mastery,
            key.clone(),
            value.clone(),
        ));
        sequence += 1;
    }
    for (key, value) in &legacy.settings {
        events.push(migration_event(
            origin,
            sequence,
            Entity::Settings,
            key.clone(),
            value.clone(),
        ));
        sequence += 1;
    }
    events
}

/// Convenience wrapper: migrate a legacy snapshot and replay the result.
pub fn replay_legacy_state(legacy: &LegacyState, origin: &str) -> ReplayedState {
    replay(&migrate_legacy_state(legacy, origin))
}

/// The settings entries of a legacy snapshot as a flat logical map.
///
/// The current `settings` IndexedDB store keeps the main record under `app`
/// and a few auxiliary keys beside it. Flattening the `app` object makes each
/// setting an independently mergeable event; auxiliary keys keep their own
/// names.
pub fn flatten_settings_store(
    records: impl IntoIterator<Item = (String, Value)>,
) -> BTreeMap<String, Value> {
    let mut flat = BTreeMap::new();
    for (key, value) in records {
        if key == "app"
            && let Value::Object(entries) = value
        {
            flat.extend(entries);
        } else {
            flat.insert(key, value);
        }
    }
    flat
}

/// The inverse of [`flatten_settings_store`] for the main `app` record.
///
/// Auxiliary entries (for example `favourites` or `practiceTime`) are returned
/// separately because they live in their own records, not inside `app`.
pub fn unflatten_settings(
    settings: &BTreeMap<String, Value>,
    auxiliary_keys: &[&str],
) -> (Map<String, Value>, BTreeMap<String, Value>) {
    let mut app = Map::new();
    let mut auxiliary = BTreeMap::new();
    for (key, value) in settings {
        if auxiliary_keys.contains(&key.as_str()) {
            auxiliary.insert(key.clone(), value.clone());
        } else {
            app.insert(key.clone(), value.clone());
        }
    }
    (app, auxiliary)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn set(
        id: &str,
        origin: &str,
        sequence: u64,
        timestamp_ms: i64,
        entity: Entity,
        key: &str,
        value: Value,
    ) -> LoggedEvent {
        LoggedEvent::set(id, origin, sequence, timestamp_ms, entity, key, value)
    }

    fn profile(
        id: &str,
        origin: &str,
        sequence: u64,
        timestamp_ms: i64,
        name: &str,
    ) -> LoggedEvent {
        set(
            id,
            origin,
            sequence,
            timestamp_ms,
            Entity::Profile,
            "player-1",
            json!({ "id": "player-1", "name": name }),
        )
    }

    #[test]
    fn merge_is_order_and_duplication_invariant() {
        let events = vec![
            set("a", "device-a", 1, 10, Entity::Settings, "bpm", json!(90)),
            set("b", "device-b", 1, 20, Entity::Settings, "bpm", json!(120)),
            set(
                "c",
                "device-a",
                2,
                30,
                Entity::Session,
                "run-1",
                json!({ "id": "run-1", "score": 88 }),
            ),
            set(
                "d",
                "device-b",
                2,
                40,
                Entity::Profile,
                "player-1",
                json!({ "id": "player-1", "name": "Ada" }),
            ),
        ];
        let baseline = merge_events(events.iter());
        let reordered = [
            events[2].clone(),
            events[0].clone(),
            events[3].clone(),
            events[1].clone(),
        ];
        let duplicated: Vec<LoggedEvent> = events.iter().chain(events.iter()).cloned().collect();

        assert_eq!(merge_events(reordered.iter()), baseline);
        assert_eq!(merge_events(duplicated.iter()), baseline);
        assert_eq!(replay(&events), replay(&reordered));
        assert_eq!(replay(&events), replay(&duplicated));
    }

    #[test]
    fn conflicting_profile_edits_resolve_to_one_deterministic_winner() {
        let older = profile("edit-1", "device-a", 1, 100, "Ada");
        let newer = profile("edit-2", "device-b", 1, 200, "Alicia");

        let forward = replay(&[older.clone(), newer.clone()]);
        let reverse = replay(&[newer.clone(), older.clone()]);
        assert_eq!(forward, reverse);
        assert_eq!(forward.profiles["player-1"]["name"], json!("Alicia"));

        // Equal wall-clock time falls back to origin, then sequence, then id.
        let from_a = profile("same-time-a", "device-a", 1, 300, "From A");
        let from_b = profile("same-time-b", "device-b", 1, 300, "From B");
        assert_eq!(
            replay(&[from_a.clone(), from_b.clone()]).profiles["player-1"]["name"],
            json!("From B")
        );
        assert_eq!(
            replay(&[from_b, from_a]).profiles["player-1"]["name"],
            json!("From B")
        );
    }

    #[test]
    fn deletes_are_tombstones_that_never_resurrect_from_an_older_set() {
        let write = set(
            "write",
            "device-a",
            1,
            10,
            Entity::Settings,
            "metronome",
            json!(true),
        );
        let delete =
            LoggedEvent::delete("delete", "device-b", 1, 20, Entity::Settings, "metronome");

        assert!(replay(&[write.clone(), delete.clone()]).settings.is_empty());
        assert!(replay(&[delete, write]).settings.is_empty());
    }

    #[test]
    fn duplicate_ids_with_diverging_payloads_still_converge() {
        let first = set(
            "shared",
            "device-a",
            1,
            10,
            Entity::Settings,
            "volume",
            json!(0.5),
        );
        let second = set(
            "shared",
            "device-b",
            2,
            20,
            Entity::Settings,
            "volume",
            json!(0.75),
        );
        assert_eq!(
            replay(&[first.clone(), second.clone()]),
            replay(&[second, first])
        );
    }

    #[test]
    fn migration_preserves_history_profiles_mastery_and_settings() {
        let legacy = LegacyState {
            sessions: vec![
                json!({ "id": "run-1", "score": 92, "endedAt": "2026-01-01" }),
                json!({ "id": "run-2", "score": 75, "endedAt": "2026-01-02" }),
            ],
            profiles: vec![
                json!({ "id": "player-1", "name": "Ada" }),
                json!({ "id": "player-2", "name": "Grace" }),
            ],
            mastery: BTreeMap::from([("exercise-a".to_string(), json!({ "stars": 3 }))]),
            settings: BTreeMap::from([
                ("bpm".to_string(), json!(100)),
                (
                    "profileRegistry".to_string(),
                    json!({ "multiUser": true, "profiles": [{ "id": "player-1", "name": "Ada" }] }),
                ),
            ]),
        };

        let migrated = migrate_legacy_state(&legacy, "device-a");
        let state = replay(&migrated);
        assert_eq!(state.sessions.len(), 2);
        assert_eq!(state.sessions["run-1"]["score"], json!(92));
        assert_eq!(state.profiles["player-2"]["name"], json!("Grace"));
        assert_eq!(state.mastery["exercise-a"]["stars"], json!(3));
        assert_eq!(state.settings["bpm"], json!(100));
        assert_eq!(
            state.settings["profileRegistry"]["profiles"][0]["id"],
            json!("player-1")
        );

        // Re-running migration is a no-op after merge.
        let rerun = migrate_legacy_state(&legacy, "device-a");
        assert_eq!(
            merge_events(migrated.iter().chain(rerun.iter())),
            merge_events(migrated.iter())
        );
    }

    #[test]
    fn migration_does_not_hide_a_later_edit_of_migrated_state() {
        let legacy = LegacyState {
            profiles: vec![json!({ "id": "player-1", "name": "Ada" })],
            ..LegacyState::default()
        };
        let migrated = migrate_legacy_state(&legacy, "device-a");
        let rename = profile("rename", "device-a", 9, 1_000, "Ada Lovelace");
        let state = replay(&migrated.into_iter().chain([rename]).collect::<Vec<_>>());
        assert_eq!(state.profiles["player-1"]["name"], json!("Ada Lovelace"));
    }

    #[test]
    fn settings_store_round_trips_through_the_flat_view() {
        let records = vec![
            ("app".to_string(), json!({ "bpm": 120, "metronome": true })),
            (
                "favourites".to_string(),
                json!({ "builtin": ["a"], "personal": [] }),
            ),
            ("practiceTime".to_string(), json!(42)),
        ];
        let flat = flatten_settings_store(records);
        assert_eq!(flat["bpm"], json!(120));
        assert_eq!(flat["favourites"]["builtin"], json!(["a"]));

        let (app, auxiliary) = unflatten_settings(&flat, &["favourites", "practiceTime"]);
        assert_eq!(app["metronome"], json!(true));
        assert_eq!(auxiliary["practiceTime"], json!(42));
    }

    #[test]
    fn events_serialise_with_stable_tagged_fields() {
        let event = set(
            "id-1",
            "device-a",
            3,
            99,
            Entity::Session,
            "run-1",
            json!([1, 2]),
        );
        let encoded = serde_json::to_value(&event).unwrap();
        assert_eq!(encoded["entity"], json!("session"));
        assert_eq!(encoded["kind"], json!("set"));
        assert_eq!(encoded["schemaVersion"], json!(EVENT_LOG_SCHEMA_VERSION));
        let decoded: LoggedEvent = serde_json::from_value(encoded).unwrap();
        assert_eq!(decoded, event);
    }

    #[test]
    fn missing_envelope_fields_stay_compatible_with_older_events() {
        let decoded: LoggedEvent = serde_json::from_value(json!({
            "id": "legacy-1",
            "origin": "device-a",
            "sequence": 1,
            "timestampMs": 5,
            "entity": "settings",
            "key": "bpm",
            "kind": "set",
        }))
        .unwrap();
        assert_eq!(decoded.schema_version, EVENT_LOG_SCHEMA_VERSION);
        assert_eq!(decoded.value, Value::Null);
    }
}
