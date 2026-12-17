import assert from 'node:assert/strict';
import { test } from 'node:test';
import { SyncEngine } from '../../web/js/sync-engine.mjs';
import { decryptPayload } from '../../web/js/sync-crypto.mjs';

const prfOutput = new Uint8Array(32).fill(9);
const passkeyApi = {
  createPasskey: async () => ({ credentialId: 'credential-1', prfOutput }),
  getPasskey: async () => ({ credentialId: 'credential-1', prfOutput }),
};

function memoryStorage() {
  const data = { identity: null, events: [], cursor: 0, published: [], state: null };
  return {
    data,
    loadIdentity: async () => data.identity,
    saveIdentity: async identity => { data.identity = identity; },
    loadEvents: async () => data.events,
    saveEvents: async events => { data.events = events; },
    loadCursor: async () => data.cursor,
    saveCursor: async cursor => { data.cursor = cursor; },
    loadPublishedIds: async () => data.published,
    savePublishedIds: async ids => { data.published = ids; },
    applyState: async state => { data.state = state; },
  };
}

function fakePool() {
  const pool = {
    published: [],
    queries: [],
    queryResults: [],
    failing: false,
    async publish(event) {
      if (pool.failing) return [];
      pool.published.push(event);
      return ['wss://relay'];
    },
    async query(filter) {
      pool.queries.push(filter);
      if (pool.failing) throw new Error('offline');
      const index = pool.queryResults.findIndex(entry => entry.match(filter));
      return index < 0 ? [] : pool.queryResults.splice(index, 1)[0].events;
    },
    close() {},
  };
  return pool;
}

const sessionRecord = (id, endedAt = '2026-12-17T10:00:00Z') => ({
  id,
  endedAt,
  exerciseId: 'rudiments/paradiddle',
  summary: { score: 88, results: [{ index: 0 }] },
  observed: [{ index: 0, deltaMs: 4 }],
  schemaVersion: 1,
});

test('enabling creates one installation identity and publishes only its wrapped envelope', async () => {
  const storage = memoryStorage();
  const pool = fakePool();
  const engine = new SyncEngine({ storage, relayFactory: () => pool, passkeyApi, autoSync: false, deviceId: 'device-a' });

  const status = await engine.enable();

  assert.equal(status.enabled, true);
  assert.equal(storage.data.identity.nostrPublicKey.length, 64);
  assert.ok(storage.data.identity.wrappedSecret);
  assert.equal(pool.published.length, 1);
  assert.equal(JSON.parse(pool.published[0].content).wrappedSecret, storage.data.identity.wrappedSecret);
});

test('appended events persist, publish and materialise without per-hit detail', async () => {
  const storage = memoryStorage();
  const pool = fakePool();
  const engine = new SyncEngine({ storage, relayFactory: () => pool, passkeyApi, autoSync: false, deviceId: 'device-a' });
  await engine.enable();
  await engine.appendEvent(engine.sessionEvent(sessionRecord('s1'), 'player-1'));

  await engine.syncNow();

  assert.equal(storage.data.events.length, 1);
  assert.deepEqual(storage.data.published, ['session:s1']);
  assert.equal(storage.data.state.sessions.length, 1);
  const batchEvent = pool.published.at(-1);
  const batch = await decryptPayload(storage.data.identity.secretKey, batchEvent.content);
  assert.equal(batch[0].payload.record.observed, undefined);
  assert.equal(batch[0].payload.record.summary.results, undefined);
  assert.equal(batch[0].payload.profileId, 'player-1');
});

test('a second device joins with the same passkey and merges the published log', async () => {
  const firstStorage = memoryStorage();
  const firstPool = fakePool();
  const first = new SyncEngine({ storage: firstStorage, relayFactory: () => firstPool, passkeyApi, autoSync: false, deviceId: 'device-a' });
  await first.enable();
  await first.appendEvent(first.sessionEvent(sessionRecord('s1'), 'player-1'));
  await first.syncNow();

  const secondStorage = memoryStorage();
  const secondPool = fakePool();
  secondPool.queryResults.push(
    { match: filter => Boolean(filter['#d']), events: [firstPool.published[0]] },
    { match: filter => Boolean(filter.authors), events: firstPool.published.slice(1) },
  );
  const second = new SyncEngine({ storage: secondStorage, relayFactory: () => secondPool, passkeyApi, autoSync: false, deviceId: 'device-b' });

  const status = await second.join();

  assert.equal(status.enabled, true);
  assert.equal(secondStorage.data.identity.secretKey, firstStorage.data.identity.secretKey);
  assert.deepEqual(secondStorage.data.events.map(event => event.id), ['session:s1']);
  assert.equal(secondStorage.data.state.sessions.length, 1);
});

test('a relay outage is silent, keeps local data and settles into a retry state', async () => {
  const storage = memoryStorage();
  const pool = fakePool();
  const engine = new SyncEngine({ storage, relayFactory: () => pool, passkeyApi, autoSync: false, deviceId: 'device-a' });
  await engine.enable();
  await engine.appendEvent(engine.sessionEvent(sessionRecord('s1')));
  pool.failing = true;

  const status = await engine.syncNow();

  assert.equal(status.state, 'offline');
  assert.equal(storage.data.events.length, 1);
  assert.equal(storage.data.published.length, 0);
});

test('the event log is idempotent across repeated syncs', async () => {
  const storage = memoryStorage();
  const pool = fakePool();
  const engine = new SyncEngine({ storage, relayFactory: () => pool, passkeyApi, autoSync: false, deviceId: 'device-a' });
  await engine.enable();
  await engine.appendEvent(engine.sessionEvent(sessionRecord('s1')));
  await engine.syncNow();

  pool.queryResults.push({ match: filter => Boolean(filter.authors), events: [pool.published.at(-1)] });
  await engine.syncNow();

  assert.equal(storage.data.events.length, 1);
});

test('a recovery code restores the identity when PRF is unavailable', async () => {
  const firstStorage = memoryStorage();
  const noPrfPasskey = { createPasskey: async () => ({ credentialId: 'credential-1', prfOutput: null }), getPasskey: async () => ({ credentialId: 'credential-1', prfOutput: null }) };
  const firstPool = fakePool();
  const first = new SyncEngine({ storage: firstStorage, relayFactory: () => firstPool, passkeyApi: noPrfPasskey, autoSync: false, deviceId: 'device-a' });
  const status = await first.enable();
  assert.ok(status.recoveryCode);

  const secondStorage = memoryStorage();
  const second = new SyncEngine({ storage: secondStorage, relayFactory: () => fakePool(), passkeyApi: noPrfPasskey, autoSync: false, deviceId: 'device-b' });
  await second.joinWithRecoveryCode(status.recoveryCode);

  assert.equal(secondStorage.data.identity.secretKey, firstStorage.data.identity.secretKey);
  assert.equal(secondStorage.data.identity.nostrPublicKey, firstStorage.data.identity.nostrPublicKey);
});

test('a wrong recovery code is rejected without replacing an existing identity', async () => {
  const storage = memoryStorage();
  storage.data.identity = { secretKey: 'kept', nostrPublicKey: 'kept' };
  const engine = new SyncEngine({ storage, relayFactory: () => fakePool(), passkeyApi, autoSync: false });
  await engine.joinWithRecoveryCode('NOT-A-REAL-CODE');

  assert.equal(storage.data.identity.secretKey, 'kept');
});
