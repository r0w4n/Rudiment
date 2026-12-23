// Background sync engine (issue 504, sync sequence 5/6).
//
// This is the orchestration layer between the local stores and the encrypted
// transport: it decides *when* to sync, coalesces overlapping requests and
// retries quietly. It deliberately owns no storage, identity, crypto or relay
// code - those are injected - so the same engine serves the real bridge and
// browser tests with mocked transport and identity.
//
// Two rules shape the design:
//
// * Practice is never blocked. `request()` returns a promise for callers that
//   want one, but the practice path only calls `notifyPracticeSaved()` and
//   ignores it. Every failure is caught and turned into status, never into an
//   unhandled rejection.
// * Failure is quiet. A refused relay or an offline browser schedules a
//   jittered exponential retry and reports `waiting`; there is no dialog, no
//   repeated prompt and no tight retry loop.

export const SYNC_PHASE = Object.freeze({
  IDLE: 'idle',
  SYNCING: 'syncing',
  SYNCED: 'synced',
  WAITING: 'waiting',
});

const isRetryable = (error) =>
  error?.retryable !== false && !['not-configured', 'cancelled', 'prf-unavailable'].includes(error?.code);

/**
 * @param {object} options
 * @param {() => Promise<boolean>} [options.loadEnabled] Persisted opt-in.
 * @param {(enabled: boolean) => Promise<void>} [options.saveEnabled] Persist it.
 * @param {() => Promise<object|null>} options.identity Resolve the sync identity.
 * @param {(identity: object) => Promise<object>} options.createTransport
 * @param {() => Promise<unknown>} [options.collect] Local payload (null = nothing).
 * @param {(payload: unknown) => Promise<void>} [options.apply] Remote payload.
 * @param {(status: object) => void} [options.onStatus]
 * @param {() => void} [options.onSynced]
 */
export function createBackgroundSync({
  loadEnabled = async () => false,
  saveEnabled = async () => {},
  identity,
  createTransport,
  collect = async () => null,
  apply = async () => {},
  onStatus,
  onSynced,
  now = () => Date.now(),
  setTimeout: schedule = (task, delay) => globalThis.setTimeout(task, delay),
  clearTimeout: cancel = (handle) => globalThis.clearTimeout(handle),
  retryBaseMs = 1000,
  retryMaxMs = 60_000,
  random = Math.random,
} = {}) {
  if (typeof identity !== 'function' || typeof createTransport !== 'function') {
    throw new TypeError('Background sync needs an identity provider and a transport factory.');
  }

  let enabled = false;
  let disposed = false;
  let started = false;
  let running = null;
  let retryTimer = null;
  let retryAttempt = 0;
  const listeners = new Set();
  let state = {
    enabled: false,
    phase: SYNC_PHASE.IDLE,
    pending: false,
    lastSyncedAt: null,
    retryInMs: null,
    error: null,
  };

  const snapshot = () => ({ ...state });
  const notify = () => {
    const value = snapshot();
    try {
      onStatus?.(value);
    } catch {
      // A status observer must never break the engine.
    }
    for (const listener of listeners) {
      try {
        listener(value);
      } catch {
        // Same for UI subscribers.
      }
    }
  };
  const patch = (next) => {
    state = { ...state, ...next };
    notify();
  };
  const clearRetry = () => {
    if (retryTimer !== null) {
      cancel(retryTimer);
      retryTimer = null;
    }
  };

  function scheduleRetry(delay) {
    clearRetry();
    retryTimer = schedule(() => {
      retryTimer = null;
      if (enabled && !disposed) void request('retry');
    }, delay);
  }

  async function attempt() {
    clearRetry();
    patch({ phase: SYNC_PHASE.SYNCING, retryInMs: null, error: null });
    try {
      const resolvedIdentity = await identity();
      if (!resolvedIdentity) {
        const error = new Error('Sync is not set up.');
        error.code = 'not-configured';
        throw error;
      }
      const transport = await createTransport(resolvedIdentity);
      const payload = await collect();
      if (payload !== null && payload !== undefined) await transport.publish(payload);
      const incoming = await transport.receive?.();
      if (incoming !== null && incoming !== undefined) await apply(incoming);
      retryAttempt = 0;
      patch({ phase: SYNC_PHASE.SYNCED, lastSyncedAt: now(), retryInMs: null, error: null });
      await onSynced?.(snapshot());
    } catch (error) {
      if (disposed) return;
      state.error = error?.code ?? 'unavailable';
      if (!isRetryable(error)) {
        patch({ phase: SYNC_PHASE.IDLE, retryInMs: null });
        return;
      }
      retryAttempt += 1;
      const delay = Math.round(
        Math.min(retryMaxMs, retryBaseMs * 2 ** (retryAttempt - 1)) * (0.5 + random() * 0.5),
      );
      patch({ phase: SYNC_PHASE.WAITING, retryInMs: delay });
      scheduleRetry(delay);
    }
  }

  async function drain() {
    do {
      patch({ pending: false });
      await attempt();
    } while (state.pending && enabled && !disposed && retryTimer === null);
    return snapshot();
  }

  function request() {
    if (disposed || !enabled) return Promise.resolve(snapshot());
    patch({ pending: true });
    if (!running) {
      running = drain().finally(() => {
        running = null;
      });
    }
    return running;
  }

  async function start() {
    if (started || disposed) return snapshot();
    started = true;
    try {
      enabled = Boolean(await loadEnabled());
    } catch {
      enabled = false;
    }
    patch({ enabled });
    if (enabled) void request('open');
    return snapshot();
  }

  async function enable() {
    if (disposed) return snapshot();
    await saveEnabled(true);
    enabled = true;
    patch({ enabled, error: null });
    return request('enable');
  }

  async function disable() {
    if (disposed) return snapshot();
    await saveEnabled(false);
    enabled = false;
    clearRetry();
    patch({ enabled, phase: SYNC_PHASE.IDLE, pending: false, retryInMs: null, error: null });
    return snapshot();
  }

  return {
    start,
    enable,
    disable,
    request,
    notifyPracticeSaved: () => request('practice'),
    status: snapshot,
    subscribe(listener) {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
    dispose() {
      disposed = true;
      enabled = false;
      clearRetry();
      listeners.clear();
    },
  };
}
