// Client-side cryptography for Rudiment sync (issue 463).
//
// Everything here runs in the browser (or Node's Web Crypto when unit tested):
// the passkey PRF output derives a wrapping key, that key encrypts the
// generated Nostr secret, and the Nostr secret in turn derives the payload
// encryption key. Relays therefore only ever see ciphertext plus the public
// Nostr metadata; the passkey and the recovery code are the only ways back to
// the secret.
//
// The module is free of DOM and storage access so it can be tested directly.
import { hashes, schnorr } from '@noble/secp256k1';
import { hmac } from '@noble/hashes/hmac.js';
import { sha256 } from '@noble/hashes/sha2.js';

// @noble/secp256k1 leaves hashing to the caller. Wiring the standard SHA-256
// implementations here keeps signing/verification synchronous and identical
// in the browser bundle and in Node tests.
hashes.sha256 = sha256;
hashes.hmacSha256 = (key, message) => hmac(sha256, key, message);

const encoder = new TextEncoder();
const decoder = new TextDecoder();
const HEX_ALPHABET = '0123456789abcdef';
// Crockford base32 omits I, L, O and U, so a handwritten recovery code cannot
// confuse them with 1, 1, 0 and V.
const BASE32_ALPHABET = '0123456789ABCDEFGHJKMNPQRSTVWXYZ';
const RECOVERY_CHECKSUM_LENGTH = 5;
const HKDF_SALT = 'rudiment-sync-v1';

export const NOSTR_SYNC_KIND = 30078;
export const NOSTR_SYNC_TAG = 'rudiment-sync';

export function randomBytes(length) {
  const bytes = new Uint8Array(length);
  globalThis.crypto.getRandomValues(bytes);
  return bytes;
}

export function bytesToHex(bytes) {
  let text = '';
  for (const byte of bytes) text += HEX_ALPHABET[byte >> 4] + HEX_ALPHABET[byte & 15];
  return text;
}

export function hexToBytes(hex) {
  if (typeof hex !== 'string' || hex.length % 2 !== 0 || /[^0-9a-f]/i.test(hex)) {
    throw new Error('Invalid hexadecimal value.');
  }
  const bytes = new Uint8Array(hex.length / 2);
  for (let index = 0; index < bytes.length; index += 1) {
    bytes[index] = Number.parseInt(hex.slice(index * 2, index * 2 + 2), 16);
  }
  return bytes;
}

export function bytesToBase64Url(bytes) {
  let binary = '';
  for (const byte of bytes) binary += String.fromCharCode(byte);
  return btoa(binary).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '');
}

export function base64UrlToBytes(text) {
  const padded = String(text).replace(/-/g, '+').replace(/_/g, '/');
  const binary = atob(padded + '='.repeat((4 - (padded.length % 4)) % 4));
  const bytes = new Uint8Array(binary.length);
  for (let index = 0; index < binary.length; index += 1) bytes[index] = binary.charCodeAt(index);
  return bytes;
}

export function utf8ToBytes(text) {
  return encoder.encode(text);
}

export function bytesToUtf8(bytes) {
  return decoder.decode(bytes);
}

// ---- Nostr identity --------------------------------------------------------

/** Generate a Nostr keypair. Returns the secret as hex and the x-only pubkey. */
export function generateNostrKeypair() {
  const { secretKey, publicKey } = schnorr.keygen();
  return { secretKey: bytesToHex(secretKey), publicKey: bytesToHex(publicKey) };
}

export function nostrPublicKey(secretKey) {
  return bytesToHex(schnorr.getPublicKey(hexToBytes(secretKey)));
}

/**
 * Build and sign a Nostr event (NIP-01). The id is the SHA-256 of the canonical
 * serialisation and the signature is BIP-340 Schnorr over that id.
 */
export function buildNostrEvent({ secretKey, kind = NOSTR_SYNC_KIND, tags = [], content = '', createdAt = Math.floor(Date.now() / 1000) }) {
  const pubkey = nostrPublicKey(secretKey);
  const serialised = JSON.stringify([0, pubkey, createdAt, kind, tags, content]);
  const id = bytesToHex(sha256(encoder.encode(serialised)));
  const sig = bytesToHex(schnorr.sign(hexToBytes(id), hexToBytes(secretKey)));
  return { id, pubkey, created_at: createdAt, kind, tags, content, sig };
}

/** Verify a relay event before trusting its content. */
export function verifyNostrEvent(event) {
  try {
    if (!event || typeof event !== 'object') return false;
    const serialised = JSON.stringify([0, event.pubkey, event.created_at, event.kind, event.tags, event.content]);
    if (bytesToHex(sha256(encoder.encode(serialised))) !== event.id) return false;
    return schnorr.verify(hexToBytes(event.sig), hexToBytes(event.id), hexToBytes(event.pubkey));
  } catch {
    return false;
  }
}

// ---- Key derivation and encryption -----------------------------------------

async function hkdfBytes(ikm, { salt = HKDF_SALT, info }) {
  const base = await globalThis.crypto.subtle.importKey('raw', ikm, 'HKDF', false, ['deriveBits']);
  const bits = await globalThis.crypto.subtle.deriveBits(
    { name: 'HKDF', hash: 'SHA-256', salt: encoder.encode(salt), info: encoder.encode(info) },
    base,
    256,
  );
  return new Uint8Array(bits);
}

async function aesKey(raw, usage) {
  return globalThis.crypto.subtle.importKey('raw', raw, 'AES-GCM', false, usage);
}

async function encryptBytes(keyBytes, bytes, iv = randomBytes(12)) {
  const key = await aesKey(keyBytes, ['encrypt']);
  const ciphertext = new Uint8Array(await globalThis.crypto.subtle.encrypt({ name: 'AES-GCM', iv }, key, bytes));
  const combined = new Uint8Array(iv.length + ciphertext.length);
  combined.set(iv);
  combined.set(ciphertext, iv.length);
  return combined;
}

async function decryptBytes(keyBytes, combined) {
  const iv = combined.slice(0, 12);
  const ciphertext = combined.slice(12);
  const key = await aesKey(keyBytes, ['decrypt']);
  return new Uint8Array(await globalThis.crypto.subtle.decrypt({ name: 'AES-GCM', iv }, key, ciphertext));
}

/**
 * Wrap the Nostr secret with a key derived from the passkey PRF output. The
 * random `prfSalt` is stored with the credential id; a different installation
 * therefore derives a different key even with the same passkey.
 */
export async function wrapSecretKey(secretKey, prfOutput, prfSalt) {
  const keyBytes = await hkdfBytes(prfOutput, {
    salt: base64UrlToBytes(prfSalt),
    info: 'rudiment-passkey-wrap-v1',
  });
  return bytesToBase64Url(await encryptBytes(keyBytes, hexToBytes(secretKey)));
}

export async function unwrapSecretKey(wrapped, prfOutput, prfSalt) {
  const keyBytes = await hkdfBytes(prfOutput, {
    salt: base64UrlToBytes(prfSalt),
    info: 'rudiment-passkey-wrap-v1',
  });
  return bytesToHex(await decryptBytes(keyBytes, base64UrlToBytes(wrapped)));
}

/** Encrypt one payload for relay storage. A fresh IV is used every time. */
export async function encryptPayload(secretKey, value) {
  const keyBytes = await hkdfBytes(hexToBytes(secretKey), { info: 'rudiment-payload-v1' });
  return bytesToBase64Url(await encryptBytes(keyBytes, encoder.encode(JSON.stringify(value))));
}

export async function decryptPayload(secretKey, content) {
  const keyBytes = await hkdfBytes(hexToBytes(secretKey), { info: 'rudiment-payload-v1' });
  const plaintext = await decryptBytes(keyBytes, base64UrlToBytes(content));
  return JSON.parse(decoder.decode(plaintext));
}

/**
 * Stable lookup tag for the passkey-derived identity envelope. Two devices
 * with the same synced passkey compute the same tag, so a new device can find
 * the wrapped secret on a relay without knowing the Nostr pubkey yet.
 */
export function prfLookupTag(prfOutput) {
  return bytesToBase64Url(sha256(prfOutput)).slice(0, 32);
}

// ---- Recovery code ---------------------------------------------------------

function base32Encode(bytes) {
  let bits = 0;
  let value = 0;
  let text = '';
  for (const byte of bytes) {
    value = (value << 8) | byte;
    bits += 8;
    while (bits >= 5) {
      text += BASE32_ALPHABET[(value >>> (bits - 5)) & 31];
      bits -= 5;
    }
  }
  if (bits > 0) text += BASE32_ALPHABET[(value << (5 - bits)) & 31];
  return text;
}

function base32Decode(text) {
  let bits = 0;
  let value = 0;
  const bytes = [];
  for (const character of text) {
    const index = BASE32_ALPHABET.indexOf(character);
    if (index < 0) throw new Error('Invalid recovery code character.');
    value = (value << 5) | index;
    bits += 5;
    if (bits >= 8) {
      bytes.push((value >>> (bits - 8)) & 255);
      bits -= 8;
    }
  }
  return new Uint8Array(bytes);
}

const groupCode = text => text.match(/.{1,5}/g)?.join('-') ?? text;

/**
 * Human-transferable fallback when a platform has no PRF: the Nostr secret in
 * Crockford base32 with a checksum, grouped for reading aloud. It is a
 * recovery code, not a word mnemonic; the honest trade-off is documented in
 * docs/sync-event-log.md.
 */
export function secretToRecoveryCode(secretKey) {
  const payload = base32Encode(hexToBytes(secretKey));
  const checksum = base32Encode(sha256(hexToBytes(secretKey))).slice(0, RECOVERY_CHECKSUM_LENGTH);
  return groupCode(payload + checksum);
}

export function recoveryCodeToSecret(code) {
  const normalised = String(code)
    .toUpperCase()
    .replace(/[^0-9A-Z]/g, '')
    .replace(/O/g, '0')
    .replace(/[IL]/g, '1');
  if (normalised.length <= RECOVERY_CHECKSUM_LENGTH) throw new Error('This recovery code is incomplete.');
  const payload = normalised.slice(0, -RECOVERY_CHECKSUM_LENGTH);
  const checksum = normalised.slice(-RECOVERY_CHECKSUM_LENGTH);
  const bytes = base32Decode(payload);
  if (bytes.length !== 32) throw new Error('This recovery code is not a Rudiment sync code.');
  const secretKey = bytesToHex(bytes);
  if (base32Encode(sha256(bytes)).slice(0, RECOVERY_CHECKSUM_LENGTH) !== checksum) {
    throw new Error('This recovery code has a typo. Check it and try again.');
  }
  return secretKey;
}
