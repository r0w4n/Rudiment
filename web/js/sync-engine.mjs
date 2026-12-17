// Background sync orchestration for Rudiment (issue 463).
//
// The engine owns the installation-wide identity, the append-only event log and
// the quiet relay round trips. It is deliberately independent of the DOM and of
// IndexedDB: bridge.js supplies a small storage adapter, the relay pool and the
// passkey implementation, and the engine can therefore be unit tested with
// in-memory fakes.
//
// Design rules from the issue:
// - one identity per installation; profiles are events inside the payload;
// - background after setup: no prompt or manual sync is required per session;
// - retries are silent and practice is never blocked by sync;
// - relays are untrusted and only ever receive encrypted event payloads.

import { decryptPayload, encryptPayload, generateNostrKeypair, nostrPublicKey, prfLookupTag, secretToRecoveryCode, recoveryCodeToSecret, unwrapSecretKey, wrapSecretKey, buildNostrEvent, verifyNostrEvent, utf8ToBytes, bytesToBase64Url } from './sync-crypto.mjs';
import { materializeEventLog, mergeEventLog, summarizeEvent } from './sync-event-log.mjs';
import { RelayPool, RELAY_SET } from './nostr-relay.mjs';
import { createPasskey, getPasskey } from './passkey.mjs';

/** Fixed PRF salt so a synced passkey unlocks the same identity on another device. */
export const SYNC_PRF_SALT = bytesToBase64Url(utf8ToBytes('rudiment-sync-prf-v1'));
export const SYNC_BATCH_SIZE = 20;
const RETRY_BASE_MS = 5000;
const RETRY_MAX_MS = 5 * 60 * 1000;
const DEBOUNCE_MS = 2000;

const defaultStatus = () => ({
  enabled: false,
  state: 'disabled',
  lastSyncedAt: null,
  pending: 0,
  relayCount: RELAY_SET.length,
  recoveryCode: null,
});

/**
 * @param {object} options
 * @param {object} options.storage - persistence adapter (see docs/sync-event-log.md)
 * @param {Function} [options.relayFactory]
 * @param {object} [options.cryptoApi]
 * @param {object} [options.passkeyApi]
 * @param {boolean} [options.autoSync] - scheduling switch; tests drive syncNow directly
 */
export class SyncEngine {
  constructor({
    storage,
    relayFactory = () => new RelayPool(),
    cryptoApi = { decryptPayload, encryptPayload, generateNostrKeypair, nostrPublicKey, prfLookupTag, secretToRecoveryCode, recoveryCodeToSecret, unwrapSecretKey, wrapSecretKey, buildNostrEvent, verifyNostrEvent },
    passkeyApi = { createPasskey, getPasskey },
    deviceId = 'device',
    now = () => Date.now(),
    autoSync = true,
    schedule = (fn, ms) => setTimeout(fn, ms),
    cancel = id => clearTimeout(id),
    onStatus = () => {},
  }) {
    this.storage = storage;
    this.relayFactory = relayFactory;
    this.crypto = cryptoApi;
    this.passkey = passkeyApi;
    this.deviceId = deviceId;
    this.now = now;
    this.autoSync = autoSync;
    this.scheduleImpl = schedule;
    this.cancelImpl = cancel;
    this.onStatus = onStatus;
    this.poolValue = null;
    this.identity = null;
    this.events = [];
    this.cursor = 0;
    this.published = new Set();
    this.timer = null;
    this.running = null;
    this.backoff = RETRY_BASE_MS;
    this.status = defaultStatus();
  }

  snapshot() {
    return { ...this.status };
  }

  setStatus(patch) {
    this.status = { ...this.status, ...patch, pending: Math.max(0, this.events.length - this.published.size) };
    this.onStatus(this.snapshot());
  }

  async init() {
    this.identity = (await this.storage.loadIdentity()) ?? null;
    this.events = mergeEventLog((await this.storage.loadEvents()) ?? []);
    this.cursor = (await this.storage.loadCursor()) ?? 0;
    this.published = new Set((await this.storage.loadPublishedIds()) ?? []);
    if (this.identity) {
      this.setStatus({ enabled: true, state: 'idle' });
      this.scheduleSync(0);
    }
    return this.snapshot();
  }

  nextLamport() {
    return this.events.reduce((max, event) => Math.max(max, event.lamport ?? 0), 0) + 1;
  }

  /**
   * Persist one immutable event and queue a quiet sync. Never rejects: a
   * storage or relay problem must not interrupt practice.
   */
  async appendEvent(event) {
    return this.appendEvents([event]);
  }

  /** Merge several events in one storage write (used by history import). */
  async appendEvents(events) {
    try {
      this.events = mergeEventLog(this.events, events);
      await this.storage.saveEvents(this.events);
      this.scheduleSync(DEBOUNCE_MS);
    } catch {
      this.setStatus({ state: 'offline' });
    }
    return this.events;
  }

  sessionEvent(record, profileId = null, lamport = this.nextLamport()) {
    return {
      id: `session:${record.id}`,
      type: 'session.completed',
      subject: record.id,
      deviceId: this.deviceId,
      lamport,
      recordedAt: record.endedAt,
      schemaVersion: 1,
      payload: { record, profileId },
    };
  }

  /** Append a whole imported history in one storage write. */
  async appendSessionRecords(records, profileId = null) {
    const base = this.nextLamport();
    return this.appendEvents(records.map((record, index) => this.sessionEvent(record, profileId, base + index)));
  }

  profileEvent(type, profile) {
    return {
      id: `${type}:${profile.id}:${this.now()}:${this.deviceId}`,
      type,
      subject: profile.id,
      deviceId: this.deviceId,
      lamport: this.nextLamport(),
      recordedAt: new Date(this.now()).toISOString(),
      schemaVersion: 1,
      payload: { name: profile.name },
    };
  }

  settingsEvent(key, value, profileId = null) {
    const subject = `${profileId ?? 'local'}:${key}`;
    return {
      id: `settings:${subject}:${this.now()}:${this.deviceId}`,
      type: 'settings.changed',
      subject,
      deviceId: this.deviceId,
      lamport: this.nextLamport(),
      recordedAt: new Date(this.now()).toISOString(),
      schemaVersion: 1,
      payload: { key, value, profileId },
    };
  }

  scheduleSync(delay) {
    if (!this.autoSync || !this.identity) return;
    if (this.timer !== null) this.cancelImpl(this.timer);
    this.timer = this.scheduleImpl(() => {
      this.timer = null;
      this.syncNow();
    }, delay);
  }

  scheduleRetry() {
    if (!this.autoSync || !this.identity) return;
    this.scheduleSync(this.backoff);
    this.backoff = Math.min(RETRY_MAX_MS, this.backoff * 2);
  }

  /**
   * Start sync on this installation. One tap plus the passkey prompt; after
   * this call the engine runs in the background. Returns the status snapshot.
   */
  async enable() {
    if (this.identity) return this.syncNow();
    try {
      const created = await this.passkey.createPasskey({ prfSalt: SYNC_PRF_SALT });
      const keypair = this.crypto.generateNostrKeypair();
      const identity = {
        version: 1,
        prfSalt: SYNC_PRF_SALT,
        credentialId: created.credentialId ?? null,
        nostrPublicKey: keypair.publicKey,
        secretKey: keypair.secretKey,
        createdAt: new Date(this.now()).toISOString(),
        recoveryOnly: !created.prfOutput,
      };
      if (created.prfOutput) {
        identity.prfTag = this.crypto.prfLookupTag(created.prfOutput);
        identity.wrappedSecret = await this.crypto.wrapSecretKey(keypair.secretKey, created.prfOutput, SYNC_PRF_SALT);
      } else {
        identity.recoveryCode = this.crypto.secretToRecoveryCode(keypair.secretKey);
      }
      await this.storage.saveIdentity(identity);
      this.identity = identity;
      this.setStatus({ enabled: true, state: 'idle', recoveryCode: identity.recoveryCode ?? null });
      if (identity.wrappedSecret) await this.publishIdentityEnvelope(identity);
      this.scheduleSync(0);
    } catch (error) {
      this.setStatus({ state: 'offline', message: error?.message ?? String(error) });
    }
    return this.snapshot();
  }

  /** Publish the passkey-wrapped secret so a second device can find it. */
  async publishIdentityEnvelope(identity) {
    const content = JSON.stringify({ version: 1, prfSalt: identity.prfSalt, wrappedSecret: identity.wrappedSecret });
    const event = this.crypto.buildNostrEvent({
      secretKey: identity.secretKey,
      tags: [['d', identity.prfTag], ['t', 'rudiment-sync-identity']],
      content,
    });
    await this.pool().publish(event);
  }

  /**
   * Recovery/join on a new device: the same synced passkey unwraps the secret
   * published by the first device, then the event log is merged from relays.
   */
  async join() {
    try {
      const assertion = await this.passkey.getPasskey({ prfSalt: SYNC_PRF_SALT });
      if (!assertion.prfOutput) throw new Error('This passkey cannot unlock Rudiment sync. Use your recovery code instead.');
      const tag = this.crypto.prfLookupTag(assertion.prfOutput);
      const envelopes = await this.pool().query({ kinds: [30078], '#d': [tag], '#t': ['rudiment-sync-identity'], limit: 5 });
      for (const envelope of envelopes) {
        try {
          const data = JSON.parse(envelope.content);
          const secretKey = await this.crypto.unwrapSecretKey(data.wrappedSecret, assertion.prfOutput, data.prfSalt ?? SYNC_PRF_SALT);
          const identity = {
            version: 1,
            prfSalt: data.prfSalt ?? SYNC_PRF_SALT,
            credentialId: assertion.credentialId ?? null,
            nostrPublicKey: this.crypto.nostrPublicKey(secretKey),
            secretKey,
            prfTag: tag,
            wrappedSecret: data.wrappedSecret,
            createdAt: new Date(this.now()).toISOString(),
          };
          await this.storage.saveIdentity(identity);
          this.identity = identity;
          this.setStatus({ enabled: true, state: 'idle' });
          await this.syncNow();
          return this.snapshot();
        } catch { /* try the next envelope */ }
      }
      throw new Error('No synced Rudiment data was found for this passkey.');
    } catch (error) {
      this.setStatus({ state: 'offline', message: error?.message ?? String(error) });
      return this.snapshot();
    }
  }

  /** Join with the one-time recovery code shown when PRF was unavailable. */
  async joinWithRecoveryCode(code) {
    try {
      const secretKey = this.crypto.recoveryCodeToSecret(code);
      const identity = {
        version: 1,
        prfSalt: SYNC_PRF_SALT,
        credentialId: null,
        nostrPublicKey: this.crypto.nostrPublicKey(secretKey),
        secretKey,
        recoveryOnly: true,
        createdAt: new Date(this.now()).toISOString(),
      };
      await this.storage.saveIdentity(identity);
      this.identity = identity;
      this.setStatus({ enabled: true, state: 'idle' });
      await this.syncNow();
      return this.snapshot();
    } catch (error) {
      this.setStatus({ state: 'offline', message: error?.message ?? String(error) });
      return this.snapshot();
    }
  }

  /** Resolve when the current round (or an already-running one) finishes. */
  syncNow() {
    if (!this.identity) return Promise.resolve(this.snapshot());
    if (this.running) return this.running;
    this.running = this.runSync().finally(() => { this.running = null; });
    return this.running;
  }

  async runSync() {
    this.setStatus({ state: 'syncing', message: null });
    try {
      const pool = this.pool();
      await this.publishPending(pool);
      await this.readRemote(pool);
      this.backoff = RETRY_BASE_MS;
      this.setStatus({ state: 'idle', lastSyncedAt: new Date(this.now()).toISOString(), message: null });
    } catch {
      this.setStatus({ state: 'offline', message: 'Sync will retry automatically.' });
      this.scheduleRetry();
    }
    return this.snapshot();
  }

  pool() {
    if (!this.poolValue) this.poolValue = this.relayFactory();
    return this.poolValue;
  }

  async publishPending(pool) {
    const pending = this.events.filter(event => !this.published.has(event.id));
    for (let start = 0; start < pending.length; start += SYNC_BATCH_SIZE) {
      const batch = pending.slice(start, start + SYNC_BATCH_SIZE).map(summarizeEvent);
      const batchId = `batch:${batch[0].id}:${batch[batch.length - 1].id}:${batch.length}`;
      const content = await this.crypto.encryptPayload(this.identity.secretKey, batch);
      const event = this.crypto.buildNostrEvent({
        secretKey: this.identity.secretKey,
        tags: [['d', batchId], ['t', 'rudiment-sync-event']],
        content,
      });
      const accepted = await pool.publish(event);
      if (accepted?.length) {
        for (const entry of batch) this.published.add(entry.id);
      }
    }
    if (pending.length) await this.storage.savePublishedIds([...this.published]);
    this.setStatus({});
  }

  async readRemote(pool) {
    const filter = { kinds: [30078], authors: [this.identity.nostrPublicKey], '#t': ['rudiment-sync-event'], limit: 500 };
    if (this.cursor) filter.since = Math.max(0, this.cursor - 60);
    const relayEvents = await pool.query(filter);
    const remote = [];
    for (const relayEvent of relayEvents) {
      if (!this.crypto.verifyNostrEvent(relayEvent)) continue;
      try {
        const value = await this.crypto.decryptPayload(this.identity.secretKey, relayEvent.content);
        for (const event of Array.isArray(value) ? value : [value]) if (event?.id) remote.push(event);
        this.cursor = Math.max(this.cursor, relayEvent.created_at ?? 0);
      } catch { /* not one of ours, or a corrupt relay copy */ }
    }
    if (remote.length) {
      const merged = mergeEventLog(this.events, remote);
      if (merged.length !== this.events.length) {
        this.events = merged;
        await this.storage.saveEvents(merged);
      }
    }
    await this.storage.saveCursor(this.cursor);
    await this.storage.applyState(materializeEventLog(this.events));
  }

  close() {
    if (this.timer !== null) this.cancelImpl(this.timer);
    this.timer = null;
    this.poolValue?.close?.();
    this.poolValue = null;
  }
}
