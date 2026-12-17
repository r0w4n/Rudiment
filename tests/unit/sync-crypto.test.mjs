import assert from 'node:assert/strict';
import { test } from 'node:test';
import {
  buildNostrEvent,
  decryptPayload,
  encryptPayload,
  generateNostrKeypair,
  nostrPublicKey,
  prfLookupTag,
  randomBytes,
  recoveryCodeToSecret,
  secretToRecoveryCode,
  unwrapSecretKey,
  verifyNostrEvent,
  wrapSecretKey,
} from '../../web/js/sync-crypto.mjs';

test('a passkey-derived wrap round-trips and rejects the wrong PRF output', async () => {
  const { secretKey } = generateNostrKeypair();
  const prf = randomBytes(32);
  const salt = 'rudiment-sync-prf-v1';
  const wrapped = await wrapSecretKey(secretKey, prf, salt);

  assert.equal(await unwrapSecretKey(wrapped, prf, salt), secretKey);
  await assert.rejects(() => unwrapSecretKey(wrapped, randomBytes(32), salt));
});

test('payload encryption hides the event log and survives a round trip', async () => {
  const { secretKey } = generateNostrKeypair();
  const value = [{ id: 'e1', type: 'settings.changed', payload: { value: 60 } }];
  const content = await encryptPayload(secretKey, value);

  assert.ok(!content.includes('settings.changed'));
  assert.deepEqual(await decryptPayload(secretKey, content), value);
  await assert.rejects(() => decryptPayload(generateNostrKeypair().secretKey, content));
});

test('recovery code round-trips and detects a typo', () => {
  const { secretKey } = generateNostrKeypair();
  const code = secretToRecoveryCode(secretKey);
  assert.equal(recoveryCodeToSecret(code), secretKey);
  assert.equal(recoveryCodeToSecret(code.toLowerCase().replace(/-/g, ' ')), secretKey);

  const typo = `${code.slice(0, -1)}${code.endsWith('0') ? '1' : '0'}`;
  assert.throws(() => recoveryCodeToSecret(typo), /typo/);
});

test('Nostr events are signed, verifiable and tamper evident', () => {
  const { secretKey, publicKey } = generateNostrKeypair();
  const event = buildNostrEvent({ secretKey, tags: [['d', 'batch']], content: 'ciphertext', createdAt: 1700 });

  assert.equal(event.pubkey, publicKey);
  assert.equal(event.pubkey, nostrPublicKey(secretKey));
  assert.equal(verifyNostrEvent(event), true);
  assert.equal(verifyNostrEvent({ ...event, content: 'changed' }), false);
  assert.equal(verifyNostrEvent({ ...event, sig: event.sig.replace(/^./, event.sig[0] === '0' ? '1' : '0') }), false);
});

test('the passkey lookup tag is stable for the same PRF output', () => {
  const prf = randomBytes(32);
  assert.equal(prfLookupTag(prf), prfLookupTag(new Uint8Array(prf)));
  assert.notEqual(prfLookupTag(prf), prfLookupTag(randomBytes(32)));
});
