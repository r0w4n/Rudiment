# Sync (issue 463)

Sync is built on immutable events, never a mutable blob. Rudiment keeps
IndexedDB as the source of truth and treats Nostr relays as untrusted,
replaceable encrypted storage. There is no Rudiment backend and no account:
one installation-wide identity covers every local player profile.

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
| `payload`       | Type-specific data (`record`, `name`, `value`, `profileId`, ...). |

Events are persisted in the installation-wide `syncEvents` store and appended
when a performance is saved, a profile is created/renamed/deleted, or settings
change. Session events keep the full record locally but are published as
summaries (no per-hit `observed` hits or `summary.results`).

## Merge rules

`mergeEventLog` is a set union keyed by `id`, so it is idempotent and
commutative: `merge(a, b) === merge(b, a)`. Conflicting events with different
ids are ordered by `lamport`, then `recordedAt`, then `deviceId`, then `id`.
Completed performances reuse the history-import record order (later
completion, more detail, canonical content), so import and sync agree on the
surviving session.

`materializeEventLog` folds a merged log into the agreed state:

- profiles keep the latest edit per id, including a deletion tombstone;
- performances keep one record per session id, with the originating profile;
- settings and mastery keep the latest value per key.

## Identity

- A passkey's WebAuthn PRF output derives a wrapping key (HKDF-SHA-256 →
  AES-256-GCM). The generated Nostr secret is wrapped with it and the wrapped
  envelope is published as a signed Nostr event addressed by a lookup tag
  derived from the PRF output.
- A second device with the same synced passkey computes the same lookup tag,
  finds the envelope, unwraps the secret and merges the event log. No accounts,
  emails or provider integrations exist.
- The PRF salt is fixed (`rudiment-sync-prf-v1`) so the same passkey produces
  the same key on every device.
- After setup no passkey prompt is needed per session: the unwrapped secret is
  kept in the local installation database so background sync can run. The
  passkey protects recovery/cross-device setup, not a compromised local
  browser profile.
- Platforms without PRF get a one-time recovery code (Crockford base32 with a
  checksum, shown once). The code is a recovery code, not a word mnemonic.
  **Lost-passkey wording:** if both the passkey and the recovery code are lost,
  the relay ciphertext cannot be decrypted by anyone, including Rudiment.
  Keeping the recovery code somewhere safe is the honest requirement.

## Relays

Ten relays ship in the known set. Two primaries hold the normal connections;
the eight fallbacks connect lazily only when primaries fail or a periodic
verification republishes. Publication succeeds with one accepting relay and
reads merge every reachable relay, so killing any single relay (or all but one)
does not interrupt sync or surface an error.

| Relay | Role | Operator |
| --- | --- | --- |
| `wss://relay.damus.io` | primary | Damus |
| `wss://nos.lol` | primary | nos |
| `wss://relay.primal.net` | fallback | Primal |
| `wss://relay.snort.social` | fallback | Snort |
| `wss://relay.nostr.band` | fallback | Nostr Band |
| `wss://nostr.wine` | fallback | Nostr Wine |
| `wss://purplepag.es` | fallback | Purple Pages |
| `wss://offchain.pub` | fallback | Offchain |
| `wss://relay.nostr.bg` | fallback | Nostr.bg |
| `wss://nostr.mom` | fallback | Nostr Mom |

Rationale: two primaries give low latency plus immediate mutual redundancy
without ten open websockets; the fallback set deliberately spans independent
operators and hosting regions rather than ten aliases of one operator. Some
operators have persistence or payment policies that differ, which is why the
set is a pool rather than a single trusted relay. The shipped set is kept
honest by the relay health check in issue #464.

Relays see the Nostr pubkey, event kind/tags, timestamps and ciphertext. Event
payloads are AES-256-GCM encrypted with a key derived from the Nostr secret;
signatures are BIP-340 Schnorr over secp256k1.

## Background behaviour

- Sync runs on open (if enabled), after practice saves, when the browser comes
  back online, when the tab becomes visible, and on a ten-minute verification
  cadence.
- Failures retry with exponential backoff (5 s to 5 min), silently. The only
  visible trace is the status line in the player management section of
  Settings; practice, scoring and local saves never wait for a relay.
- The Nostr identity is installation-wide, while materialised sessions are
  written back to the profile database named in their events.

## History import

JSON import accepts the record export, the versioned record envelope and a sync
event-log envelope. Event logs are merged through the same event-log rules for
every event type, and the agreed profile/settings/performance state is applied,
so import and sync do not disagree about which facts survive.

## Verification status

Unit tests cover key wrapping, payload encryption, recovery-code round trips,
Nostr signing/verification, relay fallback down to one relay, lazy fallback
dialling, cross-device join with the same PRF, offline retry and merge
idempotence. Real relay connectivity, iPad Safari, platform PRF availability
and a physical second-device restore remain manual checks; simulated Web MIDI
or headless browser tests would not establish them.
