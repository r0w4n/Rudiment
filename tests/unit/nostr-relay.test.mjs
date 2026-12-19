import assert from 'node:assert/strict';
import { test } from 'node:test';
import { RelayPool } from '../../web/js/nostr-relay.mjs';

const event = id => ({ id, kind: 30078, content: `cipher-${id}` });

class FakeWebSocket {
  static instances = [];
  static behaviour = () => 'accept';
  static reset() {
    FakeWebSocket.instances = [];
    FakeWebSocket.behaviour = () => 'accept';
  }
  constructor(url) {
    this.url = url;
    this.readyState = 0;
    this.sent = [];
    FakeWebSocket.instances.push(this);
    queueMicrotask(() => {
      const behaviour = FakeWebSocket.behaviour(url);
      if (behaviour === 'fail') {
        this.onerror?.({});
        this.onclose?.({});
        return;
      }
      this.readyState = 1;
      this.onopen?.({});
    });
  }
  send(raw) {
    const message = JSON.parse(raw);
    this.sent.push(message);
    const behaviour = FakeWebSocket.behaviour(this.url);
    if (behaviour === 'fail' || behaviour === 'silent') return;
    if (message[0] === 'EVENT') {
      queueMicrotask(() => this.onmessage?.({ data: JSON.stringify(['OK', message[1].id, true, '']) }));
    } else if (message[0] === 'REQ') {
      queueMicrotask(() => {
        for (const stored of behaviour.events ?? []) {
          this.onmessage?.({ data: JSON.stringify(['EVENT', message[1], stored]) });
        }
        this.onmessage?.({ data: JSON.stringify(['EOSE', message[1]]) });
      });
    }
  }
  close() {
    this.readyState = 3;
    this.onclose?.({});
  }
}

const relays = [
  { url: 'wss://primary-1', role: 'primary' },
  { url: 'wss://primary-2', role: 'primary' },
  { url: 'wss://fallback-1', role: 'fallback' },
  { url: 'wss://fallback-2', role: 'fallback' },
];

const pool = () => new RelayPool({ relays, WebSocketImpl: FakeWebSocket, timeoutMs: 30 });

test('publication uses the primaries and never dials a fallback while they accept', async () => {
  FakeWebSocket.reset();
  const accepted = await pool().publish(event('e1'));

  assert.deepEqual(accepted.sort(), ['wss://primary-1', 'wss://primary-2']);
  assert.equal(FakeWebSocket.instances.some(socket => socket.url.includes('fallback')), false);
});

test('when the primaries are dead, publication and reading continue through fallbacks', async () => {
  FakeWebSocket.reset();
  FakeWebSocket.behaviour = url => {
    if (url.includes('primary')) return 'fail';
    if (url === 'wss://fallback-1') return { events: [event('remote-1')] };
    return 'accept';
  };
  const relayPool = pool();

  const accepted = await relayPool.publish(event('e1'));
  assert.ok(accepted.includes('wss://fallback-1'));

  const events = await relayPool.query({ kinds: [30078] });
  assert.deepEqual(events.map(entry => entry.id), ['remote-1']);
});

test('reads merge every reachable relay and collapse duplicates', async () => {
  FakeWebSocket.reset();
  FakeWebSocket.behaviour = url => ({
    events: url === 'wss://primary-1' ? [event('a'), event('b')] : [event('b'), event('c')],
  });
  const events = await pool().query({ kinds: [30078] });

  assert.deepEqual(events.map(entry => entry.id).sort(), ['a', 'b', 'c']);
});

test('a single surviving relay is enough to keep sync working', async () => {
  FakeWebSocket.reset();
  FakeWebSocket.behaviour = url => {
    if (url === 'wss://fallback-2') return { events: [event('survivor')] };
    return 'fail';
  };
  const events = await pool().query({ kinds: [30078] });

  assert.deepEqual(events.map(entry => entry.id), ['survivor']);
});

test('silent relays time out without rejecting the caller', async () => {
  FakeWebSocket.reset();
  FakeWebSocket.behaviour = () => 'silent';
  const started = Date.now();
  const events = await pool().query({ kinds: [30078] });

  assert.deepEqual(events, []);
  assert.ok(Date.now() - started < 1000);
});
