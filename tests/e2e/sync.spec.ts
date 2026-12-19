import { test, expect } from './fixtures';

// Issue 463: browser evidence for enable -> background append -> restore on a
// second device. The passkey PRF and Nostr relays are deterministic doubles:
// this proves the UI, storage and merge wiring in a real browser, not real
// relay reachability, iPad Safari or platform passkey behaviour.

const RELAY_STORE = '__rudiment_test_relay_events';

type RelayEvent = { id: string; pubkey: string; kind: number; tags: string[][]; created_at: number; content: string; sig: string };

async function installSyncDoubles(page: import('@playwright/test').Page) {
  await page.addInitScript((relayStoreKey) => {
    const prf = new Uint8Array(32).fill(7);
    const credential = {
      rawId: new Uint8Array([1, 2, 3, 4]).buffer,
      getClientExtensionResults: () => ({ prf: { results: { first: prf } } }),
    };
    Object.defineProperty(navigator, 'credentials', {
      configurable: true,
      value: { create: async () => credential, get: async () => credential },
    });
    (window as unknown as { PublicKeyCredential: unknown }).PublicKeyCredential = class {};

    const readRelay = (): RelayEvent[] => {
      try { return JSON.parse(localStorage.getItem(relayStoreKey) || '[]'); } catch { return []; }
    };
    const writeRelay = (events: RelayEvent[]) => localStorage.setItem(relayStoreKey, JSON.stringify(events));
    const matches = (event: RelayEvent, filter: Record<string, unknown>) => {
      if (Array.isArray(filter.kinds) && !(filter.kinds as number[]).includes(event.kind)) return false;
      if (Array.isArray(filter.authors) && !(filter.authors as string[]).includes(event.pubkey)) return false;
      if (typeof filter.since === 'number' && event.created_at < (filter.since as number)) return false;
      for (const [key, wanted] of Object.entries(filter)) {
        if (!key.startsWith('#')) continue;
        const tagName = key.slice(1);
        const values = event.tags.filter(tag => tag[0] === tagName).map(tag => tag[1]);
        if (!(wanted as string[]).some(value => values.includes(value))) return false;
      }
      return true;
    };

    class FakeWebSocket {
      url: string;
      readyState = 0;
      onopen: ((event: unknown) => void) | null = null;
      onerror: ((event: unknown) => void) | null = null;
      onclose: ((event: unknown) => void) | null = null;
      onmessage: ((event: { data: string }) => void) | null = null;
      constructor(url: string) {
        this.url = url;
        setTimeout(() => { this.readyState = 1; this.onopen?.({}); }, 0);
      }
      send(raw: string) {
        const message = JSON.parse(raw);
        if (message[0] === 'EVENT') {
          const events = readRelay();
          if (!events.some(event => event.id === message[1].id)) events.push(message[1]);
          writeRelay(events);
          setTimeout(() => this.onmessage?.({ data: JSON.stringify(['OK', message[1].id, true, '']) }), 0);
        } else if (message[0] === 'REQ') {
          const filter = message[2] || {};
          const events = readRelay().filter(event => matches(event, filter));
          setTimeout(() => {
            for (const event of events) this.onmessage?.({ data: JSON.stringify(['EVENT', message[1], event]) });
            this.onmessage?.({ data: JSON.stringify(['EOSE', message[1]]) });
          }, 0);
        }
      }
      close() { this.readyState = 3; this.onclose?.({}); }
    }
    (window as unknown as { WebSocket: unknown }).WebSocket = FakeWebSocket;
  }, RELAY_STORE);
}

function historyRecord(id: string) {
  return {
    id,
    inputMode: 'demo',
    scoringVersion: 'v3',
    toleranceMs: 60,
    latencyMs: 0,
    endedAt: new Date().toISOString(),
    exerciseId: 'rudiments/single-stroke-roll',
    summary: { score: 82, matched: 8, expected: 10, missed: 2, extras: 0, wrong_instrument: 0, mean_abs_error_ms: 20, signed_mean_error_ms: 0, timing_consistency_ms: 10, scoring_version: 'v3', results: [] },
    observed: [],
    schemaVersion: 1,
    mode: 'performance',
  };
}

async function readStore(page: import('@playwright/test').Page, store: string, key?: string) {
  return page.evaluate(([storeName, recordKey]) => new Promise<unknown>((resolve, reject) => {
    const request = indexedDB.open('rudiment');
    request.onerror = () => reject(request.error);
    request.onsuccess = () => {
      const db = request.result;
      const tx = db.transaction(storeName, 'readonly');
      const read = recordKey === undefined ? tx.objectStore(storeName).getAll() : tx.objectStore(storeName).get(recordKey);
      read.onerror = () => reject(read.error);
      read.onsuccess = () => resolve(read.result);
    };
  }), [store, key] as const);
}

async function clearLocalState(page: import('@playwright/test').Page) {
  await page.evaluate(() => new Promise<void>((resolve, reject) => {
    const request = indexedDB.open('rudiment');
    request.onerror = () => reject(request.error);
    request.onsuccess = () => {
      const db = request.result;
      const stores = ['syncIdentity', 'syncEvents', 'sessions', 'sessionDetails'].filter(store => db.objectStoreNames.contains(store));
      const tx = db.transaction(stores, 'readwrite');
      for (const store of stores) tx.objectStore(store).clear();
      tx.oncomplete = () => { db.close(); resolve(); };
      tx.onerror = () => reject(tx.error);
      tx.onabort = () => reject(tx.error);
    };
  }));
}

test('sync enables with a passkey, appends practice in the background and restores on a second device', async ({ page }) => {
  await installSyncDoubles(page);
  await page.goto('/');
  await page.getByRole('button', { name: 'Open settings' }).click();
  await page.locator('#sync-data').click();

  await expect(page.getByText(/Sync is on/)).toBeVisible();
  const identityRecord = await readStore(page, 'syncIdentity', 'identity') as { value?: { wrappedSecret?: string } } | undefined;
  expect(identityRecord?.value?.wrappedSecret).toBeTruthy();

  // A completed performance is appended to the event log and published by the
  // background sync without any further prompt or button press.
  await page.evaluate(record => (window as unknown as { rudiment: { saveSession: (value: unknown) => Promise<void> } }).rudiment.saveSession(record), historyRecord('sync-session'));
  await expect.poll(async () => (await readStore(page, 'syncEvents') as Array<{ type: string }>).filter(event => event.type === 'session.completed').length).toBe(1);
  await expect.poll(async () => page.evaluate(() => (JSON.parse(localStorage.getItem('__rudiment_test_relay_events') || '[]') as Array<{ tags: string[][] }>).filter(event => event.tags.some(tag => tag[0] === 't' && tag[1] === 'rudiment-sync-event')).length)).toBeGreaterThan(0);

  // Second device: same browser, but every local store is gone. The relay
  // double (localStorage) and the synced passkey survive, as they would on a
  // real second device.
  await clearLocalState(page);
  await page.reload();
  await page.getByRole('button', { name: 'Open settings' }).click();
  await page.locator('#join-sync').click();

  await expect.poll(async () => (await readStore(page, 'sessions') as Array<{ id: string }>).map(record => record.id)).toContain('sync-session');
});
