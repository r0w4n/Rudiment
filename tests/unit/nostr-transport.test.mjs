import assert from 'node:assert/strict';
import test from 'node:test';
import { schnorrVerify } from '../../web/js/passkey-identity.mjs';
import {
  DEFAULT_RELAYS,
  NostrTransport,
  RelayPool,
  base64ToBytes,
  bytesToBase64,
  createNostrEvent,
  eventId,
  nip44Decrypt,
  nip44Encrypt,
  nip44PaddedLength,
} from '../../web/js/nostr-transport.mjs';

const key = (value) => new Uint8Array(32).fill(value);
const hexToBytes = (hex) => Uint8Array.from(hex.match(/../g), (byte) => Number.parseInt(byte, 16));
const publicKeyFor = async (secret) =>
  (await import('../../web/js/passkey-identity.mjs')).nostrIdentity(secret).publicKey;

/** An in-memory relay network: records opens/sends and can refuse or die. */
function mockRelayNetwork({ refuse = [], dead = [] } = {}) {
  const opened = [];
  const sockets = new Map();
  const handlers = new Map();
  const connect = async (url, relayHandlers = {}) => {
    if (refuse.includes(url)) throw new Error(`relay ${url} refused`);
    const socket = {
      url,
      sent: [],
      closed: false,
      send(text) {
        if (this.closed || dead.includes(url)) throw new Error(`relay ${url} is down`);
        this.sent.push(text);
      },
      close() {
        this.closed = true;
      },
    };
    opened.push(url);
    sockets.set(url, socket);
    handlers.set(url, relayHandlers);
    return socket;
  };
  return { connect, opened, sockets, handlers };
}

test('NIP-44 round-trips between two keys and to the same key', async () => {
  const alice = key(1);
  const bob = key(2);
  const bobPublic = await publicKeyFor(bob);
  const alicePublic = await publicKeyFor(alice);

  const payload = await nip44Encrypt(alice, bobPublic, 'hello across the relay');
  assert.equal(await nip44Decrypt(bob, alicePublic, payload), 'hello across the relay');

  const selfPayload = await nip44Encrypt(alice, alicePublic, 'sync with myself');
  assert.equal(await nip44Decrypt(alice, alicePublic, selfPayload), 'sync with myself');
});

test('NIP-44 payloads are ciphertext only and fail closed when tampered', async () => {
  const secret = key(3);
  const publicKey = await publicKeyFor(secret);
  const payload = await nip44Encrypt(secret, publicKey, 'never visible on a relay');
  assert.ok(!payload.includes('never visible'));
  assert.ok(!Buffer.from(payload, 'base64').toString('utf8').includes('never visible'));

  const raw = base64ToBytes(payload);
  raw[40] ^= 0xff;
  await assert.rejects(nip44Decrypt(secret, publicKey, bytesToBase64(raw)), /authenticated/);

  const other = key(4);
  await assert.rejects(nip44Decrypt(other, publicKey, payload), /authenticated/);
});

test('NIP-44 padding follows the specified buckets', () => {
  assert.equal(nip44PaddedLength(1), 32);
  assert.equal(nip44PaddedLength(32), 32);
  assert.equal(nip44PaddedLength(33), 64);
  assert.equal(nip44PaddedLength(100), 128);
  assert.equal(nip44PaddedLength(1000), 1024);
});

test('event ids are canonical and signatures verify only for the author', async () => {
  const secret = key(5);
  const event = await createNostrEvent({
    kind: 1,
    content: 'note',
    tags: [['t', 'x']],
    createdAt: 1700000000,
    secretKey: secret,
  });
  assert.equal(event.id, await eventId(event));
  assert.ok(await schnorrVerify(event.pubkey, hexToBytes(event.id), hexToBytes(event.sig)));
  assert.equal(await schnorrVerify(await publicKeyFor(key(6)), hexToBytes(event.id), hexToBytes(event.sig)), false);
});

test('the relay set has two primaries and operator diversity', () => {
  const primaries = DEFAULT_RELAYS.filter((relay) => relay.role === 'primary');
  assert.equal(primaries.length, 2);
  assert.equal(DEFAULT_RELAYS.length, 10);
  const operators = new Set(DEFAULT_RELAYS.map((relay) => relay.operator));
  assert.equal(operators.size, DEFAULT_RELAYS.length);
});

test('fallbacks connect lazily and only when a primary is lost', async () => {
  const network = mockRelayNetwork();
  const relays = [
    { url: 'wss://a', role: 'primary' },
    { url: 'wss://b', role: 'primary' },
    { url: 'wss://c', role: 'fallback' },
    { url: 'wss://d', role: 'fallback' },
  ];
  const pool = new RelayPool({ relays, connect: network.connect });
  assert.deepEqual(network.opened, []);
  await pool.start();
  assert.deepEqual(network.opened, ['wss://a', 'wss://b']);

  network.handlers.get('wss://a').onClose();
  await pool.ensureCapacity();
  assert.deepEqual(network.opened, ['wss://a', 'wss://b', 'wss://c']);
  assert.deepEqual(pool.active.sort(), ['wss://b', 'wss://c']);
});

test('refusing and dead relays are skipped silently', async () => {
  const errors = [];
  const original = { error: console.error, warn: console.warn };
  console.error = (...args) => errors.push(args);
  console.warn = (...args) => errors.push(args);
  try {
    const network = mockRelayNetwork({ refuse: ['wss://refuses'], dead: ['wss://dies'] });
    const pool = new RelayPool({
      relays: [
        { url: 'wss://refuses', role: 'primary' },
        { url: 'wss://dies', role: 'primary' },
        { url: 'wss://works', role: 'fallback' },
      ],
      connect: network.connect,
      minActive: 2,
    });
    await pool.start();
    assert.ok(pool.skipped.has('wss://refuses'));
    assert.deepEqual(pool.active, ['wss://dies', 'wss://works']);

    const delivered = await pool.publish(['EVENT', { id: 'x' }]);
    assert.equal(delivered, 1, 'the dead relay is dropped, the working one receives');
    assert.ok(pool.skipped.has('wss://dies'));
    assert.deepEqual(errors, []);
  } finally {
    console.error = original.error;
    console.warn = original.warn;
  }
});

test('the transport publishes ciphertext-only events that the account can read back', async () => {
  const network = mockRelayNetwork();
  const pool = new RelayPool({
    relays: [{ url: 'wss://relay', role: 'primary' }],
    connect: network.connect,
    minActive: 1,
  });
  await pool.start();
  const secret = key(7);
  const transport = new NostrTransport({ pool, secretKey: secret });

  const { event, delivered } = await transport.publish({ content: 'private sync payload', tags: [['d', 'rudiment']] });
  assert.equal(delivered, 1);
  const wire = network.sockets.get('wss://relay').sent[0];
  assert.ok(!wire.includes('private sync payload'));
  const [type, sent] = JSON.parse(wire);
  assert.equal(type, 'EVENT');
  assert.equal(sent.content, event.content);
  assert.equal(await nip44Decrypt(secret, sent.pubkey, sent.content), 'private sync payload');
});

test('subscriptions decrypt for this account and ignore foreign traffic', async () => {
  const network = mockRelayNetwork();
  const pool = new RelayPool({
    relays: [{ url: 'wss://relay', role: 'primary' }],
    connect: network.connect,
    minActive: 1,
  });
  await pool.start();
  const secret = key(8);
  const publicKey = await publicKeyFor(secret);
  const transport = new NostrTransport({ pool, secretKey: secret });

  let received;
  const arrival = new Promise((resolve) => {
    received = resolve;
  });
  const subscriptionId = await transport.subscribe({ kinds: [30078] }, (event) => received(event));

  const ciphertext = await nip44Encrypt(secret, publicKey, 'incoming sync payload');
  const event = await createNostrEvent({ kind: 30078, content: ciphertext, secretKey: secret });
  const send = network.handlers.get('wss://relay').onMessage;
  send(JSON.stringify(['EVENT', subscriptionId, { ...event, content: 'not-a-valid-payload' }]));
  send(JSON.stringify(['EVENT', subscriptionId, event]));

  const decrypted = await arrival;
  assert.equal(decrypted.content, 'incoming sync payload');
  assert.equal(decrypted.id, event.id);
  await pool.closeSubscription(subscriptionId);
});
