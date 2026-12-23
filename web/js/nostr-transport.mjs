// Encrypted Nostr transport and relay set (issue 503, sync sequence 4/6).
//
// Relays are untrusted storage. Everything this module publishes is NIP-44 v2
// encrypted to the recipient (by default the account's own key, so a device
// syncs with itself), so a relay sees only ciphertext plus ordinary event
// metadata: the author public key, kind, timestamp, tags, id and signature.
// The plaintext never appears in an event.
//
// Relay selection favours availability without opening ten sockets per user:
// two primaries are connected eagerly, and the rest of an operator-diverse set
// is connected lazily only when the active count drops. A relay that refuses
// or dies is skipped silently - it is a storage mirror, not a dependency, and
// one dead host must never break playback or the sync attempt.
//
// Like the other sync modules this file has no DOM dependency: the relay
// connector is injected, and tests supply mocked relay sockets.

import { bytesToHex, hexToBytes, nostrIdentity, nostrSharedSecret, schnorrSign } from './passkey-identity.mjs';

export class NostrTransportError extends Error {
  constructor(code, message, options) {
    super(message, options);
    this.name = 'NostrTransportError';
    this.code = code;
  }
}

const textEncoder = new TextEncoder();
const textDecoder = new TextDecoder();

const concatBytes = (...parts) => {
  const total = parts.reduce((length, part) => length + part.length, 0);
  const result = new Uint8Array(total);
  let offset = 0;
  for (const part of parts) {
    result.set(part, offset);
    offset += part.length;
  }
  return result;
};

// ---- Relay set -----------------------------------------------------------

/**
 * Two primaries plus eight lazy fallbacks, each run by a different operator on
 * independent infrastructure. Diversity matters more than raw count: several
 * relays behind one host or one operator disappear together, and a single
 * policy change can silence them all. The mix deliberately includes free and
 * paid relays and no single jurisdiction or hosting provider as a majority.
 */
export const DEFAULT_RELAYS = Object.freeze([
  { url: 'wss://relay.damus.io', role: 'primary', operator: 'Damus' },
  { url: 'wss://nos.lol', role: 'primary', operator: 'nos.lol' },
  { url: 'wss://relay.nostr.band', role: 'fallback', operator: 'Nostr Band' },
  { url: 'wss://relay.snort.social', role: 'fallback', operator: 'Snort' },
  { url: 'wss://relay.primal.net', role: 'fallback', operator: 'Primal' },
  { url: 'wss://nostr.wine', role: 'fallback', operator: 'Nostr Wine' },
  { url: 'wss://offchain.pub', role: 'fallback', operator: 'Offchain' },
  { url: 'wss://relay.nostr.net', role: 'fallback', operator: 'Nostr.net' },
  { url: 'wss://nostr-pub.wellorder.net', role: 'fallback', operator: 'Wellorder' },
  { url: 'wss://relay.orangepill.dev', role: 'fallback', operator: 'Orange Pill' },
]);

/**
 * Browser connector. Resolves once the socket is open with a tiny connection
 * object; the pool never touches WebSocket directly, so mocks stay trivial.
 */
export function webSocketRelayConnector(url, { onMessage, onClose } = {}) {
  return new Promise((resolve, reject) => {
    const socket = new WebSocket(url);
    let opened = false;
    socket.addEventListener('open', () => {
      opened = true;
      resolve({
        send: (text) => socket.send(text),
        close: () => socket.close(),
      });
    });
    socket.addEventListener('message', (event) => onMessage?.(String(event.data)));
    socket.addEventListener('close', () => {
      if (opened) onClose?.();
      else reject(new Error(`Relay ${url} closed before opening.`));
    });
    socket.addEventListener('error', () => {
      if (!opened) {
        try {
          socket.close();
        } catch {
          // The socket may already be closed; the relay is skipped either way.
        }
        reject(new Error(`Relay ${url} is unavailable.`));
      }
    });
  });
}

const normaliseRelays = (relays) =>
  relays.map((relay) =>
    typeof relay === 'string' ? { url: relay, role: 'fallback', operator: undefined } : { role: 'fallback', ...relay },
  );

/**
 * A small pool over an injected connector.
 *
 * `connect(url, { onMessage, onClose })` must resolve to `{ send, close }`.
 * Rejections, send failures and unexpected closes are treated as a relay being
 * unavailable: the pool moves on without throwing or logging.
 */
export class RelayPool {
  constructor({ relays = DEFAULT_RELAYS, connect = webSocketRelayConnector, minActive = 2 } = {}) {
    if (typeof connect !== 'function')
      throw new NostrTransportError('invalid-connector', 'A relay connector is required.');
    this.relays = normaliseRelays(relays);
    this.connect = connect;
    this.minActive = Math.max(0, minActive);
    this.connections = new Map();
    this.skipped = new Set();
    this.pending = new Set();
    this.subscriptions = new Map();
    this.started = false;
    this.filling = null;
    this.nextSubscription = 0;
  }

  get active() {
    return [...this.connections.keys()];
  }

  async open(relay) {
    if (this.connections.has(relay.url) || this.skipped.has(relay.url) || this.pending.has(relay.url)) {
      return this.connections.has(relay.url);
    }
    this.pending.add(relay.url);
    try {
      const connection = await this.connect(relay.url, {
        onMessage: (text) => this.handleMessage(text),
        onClose: () => this.handleClose(relay.url),
      });
      this.connections.set(relay.url, connection);
      return true;
    } catch {
      // Refused, unreachable or malformed relay: remember and move on quietly.
      this.skipped.add(relay.url);
      return false;
    } finally {
      this.pending.delete(relay.url);
    }
  }

  nextCandidate() {
    return this.relays.find(
      (relay) => !this.connections.has(relay.url) && !this.skipped.has(relay.url) && !this.pending.has(relay.url),
    );
  }

  /** Fill up to `minActive`, falling back in declared order only as needed. */
  ensureCapacity() {
    // A close handler and an explicit call can race; share one in-flight fill
    // so the pool never opens more relays than it needs.
    if (!this.filling) {
      this.filling = this.fillCapacity().finally(() => {
        this.filling = null;
      });
    }
    return this.filling;
  }

  async fillCapacity() {
    while (this.connections.size < this.minActive) {
      const candidate = this.nextCandidate();
      if (!candidate) return;
      await this.open(candidate);
    }
  }

  /** Connect the primaries eagerly; fallbacks stay dormant. */
  async start() {
    this.started = true;
    for (const relay of this.relays.filter((entry) => entry.role === 'primary')) {
      await this.open(relay);
    }
    await this.ensureCapacity();
  }

  handleClose(url) {
    this.connections.delete(url);
    // Do not hammer a relay that just dropped: move on to the next candidate.
    this.skipped.add(url);
    if (this.started) void this.ensureCapacity();
  }

  drop(url) {
    const connection = this.connections.get(url);
    this.connections.delete(url);
    try {
      connection?.close?.();
    } catch {
      // Already gone.
    }
    this.skipped.add(url);
  }

  /** Send one protocol message to every live relay. Returns the deliveries. */
  async publish(message) {
    await this.ensureCapacity();
    const text = JSON.stringify(message);
    let delivered = 0;
    for (const [url, connection] of [...this.connections]) {
      try {
        connection.send(text);
        delivered += 1;
      } catch {
        this.drop(url);
      }
    }
    return delivered;
  }

  /** Register a REQ; the handler receives raw events for that subscription. */
  async subscribe(filter, handler) {
    const id = `rudiment-${++this.nextSubscription}`;
    this.subscriptions.set(id, handler);
    await this.ensureCapacity();
    const text = JSON.stringify(['REQ', id, filter]);
    for (const [url, connection] of [...this.connections]) {
      try {
        connection.send(text);
      } catch {
        this.drop(url);
      }
    }
    return id;
  }

  async closeSubscription(id) {
    this.subscriptions.delete(id);
    const text = JSON.stringify(['CLOSE', id]);
    for (const connection of this.connections.values()) {
      try {
        connection.send(text);
      } catch {
        // A relay that cannot take CLOSE will age out on its own.
      }
    }
  }

  handleMessage(text) {
    let message;
    try {
      message = JSON.parse(text);
    } catch {
      return;
    }
    if (!Array.isArray(message) || message[0] !== 'EVENT') return;
    const [, subscriptionId, event] = message;
    const handler = this.subscriptions.get(subscriptionId);
    if (handler && event && typeof event === 'object') handler(event);
  }

  close() {
    this.started = false;
    for (const connection of this.connections.values()) {
      try {
        connection.close?.();
      } catch {
        // Nothing left to release.
      }
    }
    this.connections.clear();
    this.subscriptions.clear();
  }
}

// ---- Nostr events --------------------------------------------------------

const sha256 = async (data, crypto) => new Uint8Array(await crypto.subtle.digest('SHA-256', data));

/** NIP-01 event id: sha256 of the canonical six-element array. */
export async function eventId(event, { crypto = globalThis.crypto } = {}) {
  const serialised = JSON.stringify([0, event.pubkey, event.created_at, event.kind, event.tags ?? [], event.content]);
  return bytesToHex(await sha256(textEncoder.encode(serialised), crypto));
}

/** Build, hash and Schnorr-sign an event. */
export async function createNostrEvent({
  kind = 30078,
  content = '',
  tags = [],
  createdAt = Math.floor(Date.now() / 1000),
  secretKey,
  crypto = globalThis.crypto,
}) {
  if (!Number.isInteger(kind) || kind < 0 || !Number.isInteger(createdAt)) {
    throw new NostrTransportError('invalid-event', 'An event needs an integer kind and timestamp.');
  }
  if (!Array.isArray(tags) || tags.some((tag) => !Array.isArray(tag))) {
    throw new NostrTransportError('invalid-event', 'Event tags are arrays of strings.');
  }
  const identity = nostrIdentity(secretKey);
  const unsigned = {
    pubkey: identity.publicKey,
    created_at: createdAt,
    kind,
    tags,
    content,
  };
  const id = await eventId(unsigned, { crypto });
  const signature = await schnorrSign(secretKey, hexToBytes(id), { crypto });
  return { ...unsigned, id, sig: bytesToHex(signature) };
}

// ---- NIP-44 v2 -----------------------------------------------------------

const NIP44_VERSION = 2;
const CONVERSATION_SALT = textEncoder.encode('nip44-v2');
const NONCE_BYTES = 32;
const CHACHA_KEY_BYTES = 32;
const CHACHA_NONCE_BYTES = 12;
const HMAC_KEY_BYTES = 32;
const MAC_BYTES = 32;
const MAX_PLAINTEXT = 65535;

const importHmacKey = (key, crypto) =>
  crypto.subtle.importKey('raw', key, { name: 'HMAC', hash: 'SHA-256' }, false, ['sign']);

const hmacSha256 = async (key, message, crypto) => {
  const imported = await importHmacKey(key, crypto);
  return new Uint8Array(await crypto.subtle.sign('HMAC', imported, message));
};

/** HKDF-Expand only; NIP-44 already supplies the extracted conversation key. */
async function hkdfExpand(prk, info, length, crypto) {
  const blocks = [];
  let previous = new Uint8Array(0);
  for (let counter = 1; blocks.length * 32 < length; counter += 1) {
    previous = await hmacSha256(prk, concatBytes(previous, info, Uint8Array.of(counter)), crypto);
    blocks.push(previous);
  }
  return concatBytes(...blocks).slice(0, length);
}

/**
 * Conversation key: HKDF-Extract(salt = "nip44-v2", ikm = x-only ECDH).
 * Both keys produce the same value, which is why a device can decrypt what it
 * wrote to itself.
 */
export async function nip44ConversationKey(secretKey, publicKey, { crypto = globalThis.crypto } = {}) {
  const shared = nostrSharedSecret(secretKey, publicKey);
  return hmacSha256(CONVERSATION_SALT, shared, crypto);
}

async function messageKeys(conversationKey, nonce, crypto) {
  const keys = await hkdfExpand(conversationKey, nonce, CHACHA_KEY_BYTES + CHACHA_NONCE_BYTES + HMAC_KEY_BYTES, crypto);
  return {
    chachaKey: keys.slice(0, CHACHA_KEY_BYTES),
    chachaNonce: keys.slice(CHACHA_KEY_BYTES, CHACHA_KEY_BYTES + CHACHA_NONCE_BYTES),
    hmacKey: keys.slice(CHACHA_KEY_BYTES + CHACHA_NONCE_BYTES),
  };
}

// NIP-44 pads to a small set of buckets so ciphertext length leaks little
// about the plaintext length.
export function nip44PaddedLength(length) {
  if (!Number.isInteger(length) || length < 0 || length > MAX_PLAINTEXT) {
    throw new NostrTransportError('invalid-plaintext', `NIP-44 plaintext is 0-${MAX_PLAINTEXT} bytes.`);
  }
  if (length <= 32) return 32;
  const nextPower = 2 ** (Math.floor(Math.log2(length - 1)) + 1);
  const chunk = nextPower <= 256 ? 32 : nextPower / 8;
  return chunk * (Math.floor((length - 1) / chunk) + 1);
}

const pad = (bytes) => {
  const padded = new Uint8Array(nip44PaddedLength(bytes.length) + 2);
  padded[0] = (bytes.length >> 8) & 0xff;
  padded[1] = bytes.length & 0xff;
  padded.set(bytes, 2);
  return padded;
};

const unpad = (bytes) => {
  if (bytes.length < 2) throw new NostrTransportError('invalid-payload', 'The padded plaintext is too short.');
  const length = (bytes[0] << 8) | bytes[1];
  if (length < 1 || length > MAX_PLAINTEXT || length + 2 > bytes.length) {
    throw new NostrTransportError('invalid-payload', 'The padded plaintext length is invalid.');
  }
  return bytes.slice(2, 2 + length);
};

const rotl = (value, shift) => ((value << shift) | (value >>> (32 - shift))) >>> 0;

const quarterRound = (state, a, b, c, d) => {
  state[a] = (state[a] + state[b]) >>> 0;
  state[d] = rotl(state[d] ^ state[a], 16);
  state[c] = (state[c] + state[d]) >>> 0;
  state[b] = rotl(state[b] ^ state[c], 12);
  state[a] = (state[a] + state[b]) >>> 0;
  state[d] = rotl(state[d] ^ state[a], 8);
  state[c] = (state[c] + state[d]) >>> 0;
  state[b] = rotl(state[b] ^ state[c], 7);
};

const readLittleEndian32 = (bytes, offset) =>
  (bytes[offset] | (bytes[offset + 1] << 8) | (bytes[offset + 2] << 16) | (bytes[offset + 3] << 24)) >>> 0;

/** ChaCha20 (RFC 8439, 32-bit counter, 96-bit nonce) used by NIP-44 v2. */
export function chacha20(key, nonce, input) {
  if (key.length !== 32 || nonce.length !== 12) {
    throw new NostrTransportError('invalid-chacha-input', 'ChaCha20 needs a 32-byte key and a 12-byte nonce.');
  }
  const state = new Uint32Array(16);
  state.set([0x61707865, 0x3320646e, 0x79622d32, 0x6b206574], 0);
  for (let index = 0; index < 8; index += 1) state[4 + index] = readLittleEndian32(key, index * 4);
  for (let index = 0; index < 3; index += 1) state[13 + index] = readLittleEndian32(nonce, index * 4);

  const output = new Uint8Array(input.length);
  const working = new Uint32Array(16);
  for (let offset = 0; offset < input.length; offset += 64) {
    working.set(state);
    for (let round = 0; round < 10; round += 1) {
      quarterRound(working, 0, 4, 8, 12);
      quarterRound(working, 1, 5, 9, 13);
      quarterRound(working, 2, 6, 10, 14);
      quarterRound(working, 3, 7, 11, 15);
      quarterRound(working, 0, 5, 10, 15);
      quarterRound(working, 1, 6, 11, 12);
      quarterRound(working, 2, 7, 8, 13);
      quarterRound(working, 3, 4, 9, 14);
    }
    for (let index = 0; index < 16; index += 1) working[index] = (working[index] + state[index]) >>> 0;
    state[12] = (state[12] + 1) >>> 0;
    for (let index = 0; index < 64 && offset + index < input.length; index += 1) {
      output[offset + index] = input[offset + index] ^ ((working[index >> 2] >>> (8 * (index & 3))) & 0xff);
    }
  }
  return output;
}

const constantTimeEqual = (left, right) => {
  if (left.length !== right.length) return false;
  let difference = 0;
  for (let index = 0; index < left.length; index += 1) difference |= left[index] ^ right[index];
  return difference === 0;
};

export function bytesToBase64(bytes) {
  let binary = '';
  for (const byte of bytes) binary += String.fromCharCode(byte);
  return btoa(binary);
}

export function base64ToBytes(value) {
  if (typeof value !== 'string' || !/^[A-Za-z0-9+/]*={0,2}$/.test(value) || value.length % 4 !== 0) {
    throw new NostrTransportError('invalid-base64', 'Expected padded standard base64.');
  }
  const binary = atob(value);
  return Uint8Array.from(binary, (character) => character.charCodeAt(0));
}

/** Encrypt to a recipient public key. Output is the NIP-44 payload (v2). */
export async function nip44Encrypt(secretKey, publicKey, plaintext, { crypto = globalThis.crypto, nonce } = {}) {
  const bytes = textEncoder.encode(String(plaintext ?? ''));
  if (bytes.length < 1) throw new NostrTransportError('invalid-plaintext', 'NIP-44 cannot encrypt empty text.');
  const conversationKey = await nip44ConversationKey(secretKey, publicKey, { crypto });
  const nonceBytes = nonce ?? crypto.getRandomValues(new Uint8Array(NONCE_BYTES));
  if (nonceBytes.length !== NONCE_BYTES)
    throw new NostrTransportError('invalid-nonce', 'NIP-44 needs a 32-byte nonce.');
  const keys = await messageKeys(conversationKey, nonceBytes, crypto);
  const ciphertext = chacha20(keys.chachaKey, keys.chachaNonce, pad(bytes));
  const mac = await hmacSha256(keys.hmacKey, concatBytes(nonceBytes, ciphertext), crypto);
  return bytesToBase64(concatBytes(Uint8Array.of(NIP44_VERSION), nonceBytes, ciphertext, mac));
}

/** Decrypt a NIP-44 payload. Wrong keys and tampered data fail closed. */
export async function nip44Decrypt(secretKey, publicKey, payload, { crypto = globalThis.crypto } = {}) {
  const raw = base64ToBytes(payload);
  if (raw.length < 1 + NONCE_BYTES + 32 + MAC_BYTES) {
    throw new NostrTransportError('invalid-payload', 'The NIP-44 payload is truncated.');
  }
  if (raw[0] !== NIP44_VERSION) {
    throw new NostrTransportError('unsupported-version', `Unsupported NIP-44 version ${raw[0]}.`);
  }
  const nonce = raw.slice(1, 1 + NONCE_BYTES);
  const ciphertext = raw.slice(1 + NONCE_BYTES, raw.length - MAC_BYTES);
  const mac = raw.slice(raw.length - MAC_BYTES);
  const conversationKey = await nip44ConversationKey(secretKey, publicKey, { crypto });
  const keys = await messageKeys(conversationKey, nonce, crypto);
  const expected = await hmacSha256(keys.hmacKey, concatBytes(nonce, ciphertext), crypto);
  if (!constantTimeEqual(mac, expected)) {
    throw new NostrTransportError('invalid-mac', 'The NIP-44 payload could not be authenticated.');
  }
  const padded = chacha20(keys.chachaKey, keys.chachaNonce, ciphertext);
  return textDecoder.decode(unpad(padded));
}

// ---- Transport -----------------------------------------------------------

/**
 * Ties identity, encryption and the relay pool together. Content is always
 * encrypted before an event is built, so no code path can publish plaintext.
 */
export class NostrTransport {
  constructor({ pool, secretKey, recipientPubkey, crypto = globalThis.crypto } = {}) {
    if (!pool) throw new NostrTransportError('invalid-pool', 'A relay pool is required.');
    const identity = nostrIdentity(secretKey);
    this.pool = pool;
    this.secretKey = identity.secretKey;
    this.identity = identity;
    this.recipientPubkey = recipientPubkey ?? identity.publicKey;
    this.crypto = crypto;
  }

  /** Encrypt, sign and publish. Returns the (ciphertext-only) event and deliveries. */
  async publish({ kind = 30078, content = '', tags = [], createdAt } = {}) {
    const ciphertext = await nip44Encrypt(this.secretKey, this.recipientPubkey, content, { crypto: this.crypto });
    const event = await createNostrEvent({
      kind,
      content: ciphertext,
      tags,
      createdAt,
      secretKey: this.secretKey,
      crypto: this.crypto,
    });
    const delivered = await this.pool.publish(['EVENT', event]);
    return { event, delivered };
  }

  /**
   * Subscribe and decrypt incoming events. Events that cannot be decrypted
   * (another account's traffic on a shared relay) are ignored rather than
   * surfaced as errors.
   */
  async subscribe(filter, handler) {
    return this.pool.subscribe(filter, async (event) => {
      try {
        const content = await nip44Decrypt(this.secretKey, event.pubkey, event.content, { crypto: this.crypto });
        await handler({ ...event, content });
      } catch {
        // Not for this key, or damaged: a relay is untrusted input.
      }
    });
  }
}
