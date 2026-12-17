# Sync event log (issue 463)

Sync is built on immutable events, never a mutable blob. This document covers
the event-log data model (sequencing step 2); relay transport and passkey
identity (step 3) are not implemented yet.

## Event shape

Every change is one event:

| Field           | Meaning                                                        |
| --------------- | -------------------------------------------------------------- |
| `id`            | Stable unique event id. Duplicates collapse on merge.           |
| `type`          | `profile.created`, `profile.renamed`, `profile.deleted`, `session.completed`, `settings.changed` or `mastery.changed`. |
| `subject`       | Entity the event is about (profile id, session id, setting key).|
| `deviceId`      | Origin device, used as a deterministic tie-break.               |
| `lamport`       | Logical clock; the primary conflict order.                      |
| `recordedAt`    | Wall-clock time, the second tie-break.                          |
| `schemaVersion` | Per-event format version.                                      |
| `payload`       | Type-specific data (`record`, `name`, `value`, ...).            |

## Merge rules

`mergeEventLog` is a set union keyed by `id`, so it is idempotent and
commutative: `merge(a, b) === merge(b, a)`. Conflicting events with different
ids are ordered by `lamport`, then `recordedAt`, then `deviceId`, then `id`.
Completed performances reuse the history-import record order (later
completion, more detail, canonical content), so import and sync agree on the
surviving session.

`materializeEventLog` folds a merged log into the agreed state:

- profiles keep the latest edit per id, including a deletion tombstone;
- performances keep one record per session id;
- settings and mastery keep the latest value per key.

## History import

The existing JSON import accepts a sync envelope (`{schemaVersion, events}`)
in addition to the record export. It currently writes performances only, so a
log containing profile/settings/mastery events is rejected rather than
silently dropping them. Session events are materialised through the same merge
rules as the record import.

## Not yet implemented

- Storing the log locally and appending events as practice/profile/settings
  changes happen.
- Passkey (WebAuthn PRF) identity and key wrapping.
- Nostr relay publishing/reading, multi-relay fallback and ciphertext-only
  payloads.
- Browser evidence for enable → background sync → second-device restore.
