import assert from 'node:assert/strict';
import test from 'node:test';
import { SYNC_PHASE, createBackgroundSync } from '../../web/js/background-sync.mjs';

/** A deterministic timer queue so retry behaviour is asserted, not slept. */
function fakeTimers() {
  let nextId = 1;
  const tasks = new Map();
  return {
    setTimeout(task) {
      const id = nextId++;
      tasks.set(id, task);
      return id;
    },
    clearTimeout(id) {
      tasks.delete(id);
    },
    pending: () => tasks.size,
    async runNext() {
      const [id, task] = tasks.entries().next().value ?? [];
      if (!id) return false;
      tasks.delete(id);
      await task();
      // Let the engine's promise chain settle before the assertion.
      await new Promise((resolve) => setImmediate(resolve));
      return true;
    },
  };
}

const settleUntil = async (condition) => {
  for (let attempt = 0; attempt < 50 && !condition(); attempt += 1) {
    await new Promise((resolve) => setImmediate(resolve));
  }
  assert.ok(condition(), 'condition did not settle');
};

function harness(overrides = {}) {
  const timers = fakeTimers();
  const published = [];
  const applied = [];
  let enabled = false;
  const statuses = [];
  const controller = createBackgroundSync({
    loadEnabled: async () => enabled,
    saveEnabled: async (value) => {
      enabled = value;
    },
    identity: async () => ({ publicKey: 'npub-shared' }),
    createTransport: async () => ({
      publish: async (payload) => {
        published.push(payload);
      },
      receive: async () => ({ remote: true }),
    }),
    collect: async () => ({ local: true }),
    apply: async (payload) => {
      applied.push(payload);
    },
    onStatus: (status) => statuses.push(status),
    now: () => 1000,
    setTimeout: timers.setTimeout,
    clearTimeout: timers.clearTimeout,
    retryBaseMs: 1000,
    random: () => 1,
    ...overrides,
  });
  return { controller, timers, published, applied, statuses, isEnabled: () => enabled };
}

test('enabling sync persists the opt-in and publishes the local payload', async () => {
  const { controller, published, applied, isEnabled } = harness();
  const status = await controller.enable();
  assert.equal(isEnabled(), true);
  assert.equal(status.enabled, true);
  assert.equal(status.phase, SYNC_PHASE.SYNCED);
  assert.deepEqual(published, [{ local: true }]);
  assert.deepEqual(applied, [{ remote: true }]);
});

test('start syncs automatically on open once enabled, without a prompt', async () => {
  const { controller, published } = harness({
    loadEnabled: async () => true,
  });
  const status = await controller.start();
  assert.equal(status.enabled, true);
  // start() must not await the network: it returns immediately and the sync
  // continues in the background.
  await settleUntil(() => published.length === 1);
  assert.deepEqual(published, [{ local: true }]);
});

test('start stays idle when sync was never enabled', async () => {
  const { controller, published } = harness();
  await controller.start();
  await controller.notifyPracticeSaved();
  assert.deepEqual(published, []);
  assert.equal(controller.status().phase, SYNC_PHASE.IDLE);
});

test('overlapping requests coalesce into one sync plus one queued pass', async () => {
  let release;
  const gate = new Promise((resolve) => {
    release = resolve;
  });
  const published = [];
  const { controller } = harness({
    createTransport: async () => ({
      publish: async (payload) => {
        published.push(payload);
        if (published.length === 1) await gate;
      },
    }),
  });
  await controller.start();
  const enabling = controller.enable();
  await settleUntil(() => published.length === 1);
  // The first pass is blocked in publish; these requests must join it.
  const during = [controller.notifyPracticeSaved(), controller.request()];
  release();
  await Promise.all([enabling, ...during]);
  assert.equal(published.length, 2);
  assert.deepEqual(published[0], published[1]);
});

test('a failed relay retries quietly with backoff and recovers without a prompt', async () => {
  const timers = fakeTimers();
  let attempts = 0;
  const published = [];
  const statuses = [];
  const controller = createBackgroundSync({
    loadEnabled: async () => true,
    identity: async () => ({ publicKey: 'npub-shared' }),
    createTransport: async () => ({
      publish: async (payload) => {
        attempts += 1;
        if (attempts < 3) throw Object.assign(new Error('relay refused'), { code: 'relay-down' });
        published.push(payload);
      },
    }),
    collect: async () => ({ local: true }),
    onStatus: (status) => statuses.push(status),
    setTimeout: timers.setTimeout,
    clearTimeout: timers.clearTimeout,
    retryBaseMs: 1000,
    random: () => 1,
  });

  await controller.start();
  await controller.request();
  assert.equal(attempts, 1);
  const waiting = statuses.at(-1);
  assert.equal(waiting.phase, SYNC_PHASE.WAITING);
  assert.equal(waiting.retryInMs, 1000);
  assert.equal(waiting.error, 'relay-down');

  assert.equal(await timers.runNext(), true);
  assert.equal(attempts, 2);
  assert.equal(statuses.at(-1).retryInMs, 2000);

  assert.equal(await timers.runNext(), true);
  assert.equal(attempts, 3);
  assert.deepEqual(published, [{ local: true }]);
  assert.equal(statuses.at(-1).phase, SYNC_PHASE.SYNCED);
  assert.equal(timers.pending(), 0);
});

test('a missing identity stops retrying instead of prompting in a loop', async () => {
  const timers = fakeTimers();
  let calls = 0;
  const controller = createBackgroundSync({
    loadEnabled: async () => true,
    identity: async () => {
      calls += 1;
      throw Object.assign(new Error('choose a passkey'), { code: 'not-configured' });
    },
    createTransport: async () => ({ publish: async () => {} }),
    setTimeout: timers.setTimeout,
    clearTimeout: timers.clearTimeout,
  });
  await controller.start();
  await settleUntil(() => calls === 1);
  assert.equal(calls, 1);
  assert.equal(timers.pending(), 0);
  assert.equal(controller.status().phase, SYNC_PHASE.IDLE);
  assert.equal(controller.status().error, 'not-configured');
});

test('a transport failure never rejects the practice path or escapes as unhandled', async () => {
  const unhandled = [];
  const record = (error) => unhandled.push(error);
  process.on('unhandledRejection', record);
  try {
    const { controller } = harness({
      createTransport: async () => ({
        publish: async () => {
          throw new Error('socket closed');
        },
      }),
    });
    await controller.start();
    await controller.enable();
    assert.equal(controller.status().phase, SYNC_PHASE.WAITING);
    // notifyPracticeSaved returns a promise that always resolves with status.
    const status = await controller.notifyPracticeSaved();
    assert.equal(typeof status.phase, 'string');
    await new Promise((resolve) => setImmediate(resolve));
    assert.deepEqual(unhandled, []);
  } finally {
    process.off('unhandledRejection', record);
  }
});

test('status subscribers see updates and can unsubscribe', async () => {
  const { controller } = harness();
  const seen = [];
  const unsubscribe = controller.subscribe((status) => seen.push(status.phase));
  await controller.enable();
  unsubscribe();
  const count = seen.length;
  await controller.request();
  assert.equal(seen.length, count);
  assert.ok(seen.includes(SYNC_PHASE.SYNCED));
});
