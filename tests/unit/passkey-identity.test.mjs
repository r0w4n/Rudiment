import assert from 'node:assert/strict';
import test from 'node:test';
import {
  PasskeyIdentityError,
  QR_PAIRING_PREFIX,
  RECOVERY_SHOWN_ONCE_NOTICE,
  bech32Decode,
  createPasskeyIdentity,
  deriveWrappingKey,
  identityFromRecoveryCode,
  lostPasskeyMessage,
  nostrIdentity,
  prfOutputFromCredential,
  recoveryCodeFor,
  unlockPasskeyIdentity,
  unwrapSecretKey,
  wrapSecretKey,
} from '../../web/js/passkey-identity.mjs';

const PRF = new Uint8Array(32).fill(7);
const OTHER_PRF = new Uint8Array(32).fill(9);
const RP_ID = 'rudiment.example';
const USER = { id: new Uint8Array([1, 2, 3, 4]), name: 'player@example.com' };

function mockAuthenticator({ createPrf = PRF, getPrf = createPrf, prfEnabled = createPrf !== null } = {}) {
  const calls = [];
  const prfResults = (output) => (output ? { prf: { results: { first: output } } } : { prf: {} });
  return {
    calls,
    async create(options) {
      calls.push({ type: 'create', options });
      return {
        id: 'credential-1',
        rawId: new Uint8Array([10, 20, 30, 40]).buffer,
        type: 'public-key',
        getClientExtensionResults: () =>
          prfEnabled ? { prf: { enabled: true, ...prfResults(createPrf) } } : { prf: { enabled: false } },
      };
    },
    async get(options) {
      calls.push({ type: 'get', options });
      return {
        id: 'credential-1',
        rawId: new Uint8Array([10, 20, 30, 40]).buffer,
        type: 'public-key',
        getClientExtensionResults: () => prfResults(getPrf),
      };
    },
  };
}

test('a PRF-derived key wraps and unwraps the Nostr secret', async () => {
  const secret = new Uint8Array(32).fill(3);
  const wrappingKey = await deriveWrappingKey(PRF);
  const wrapped = await wrapSecretKey(secret, wrappingKey);
  assert.notEqual(wrapped.ciphertext, Buffer.from(secret).toString('base64url'));
  const unwrapped = await unwrapSecretKey(wrapped, await deriveWrappingKey(PRF));
  assert.deepEqual(unwrapped, secret);
});

test('a different PRF or tampered ciphertext fails closed', async () => {
  const wrappingKey = await deriveWrappingKey(PRF);
  const wrapped = await wrapSecretKey(new Uint8Array(32).fill(3), wrappingKey);
  await assert.rejects(
    unwrapSecretKey(wrapped, await deriveWrappingKey(OTHER_PRF)),
    (error) => error instanceof PasskeyIdentityError && error.code === 'unwrap-failed',
  );
  const tampered = { ...wrapped, ciphertext: `${wrapped.ciphertext.slice(0, -2)}AA` };
  await assert.rejects(
    unwrapSecretKey(tampered, wrappingKey),
    (error) => error instanceof PasskeyIdentityError && error.code === 'unwrap-failed',
  );
});

test('creating with PRF stores only a wrapped key and can be unlocked again', async () => {
  const authenticator = mockAuthenticator();
  const created = await createPasskeyIdentity({ authenticator, rpId: RP_ID, user: USER });

  assert.equal(created.mode, 'passkey');
  assert.equal(created.prfAvailable, true);
  assert.equal(created.recoveryCode, undefined);
  assert.equal(created.notice, undefined);
  assert.ok(created.wrappedKey.iv);
  assert.ok(created.wrappedKey.ciphertext);
  assert.equal(created.credentialId, Buffer.from([10, 20, 30, 40]).toString('base64url'));

  const createOptions = authenticator.calls[0].options.publicKey;
  assert.equal(createOptions.rp.id, RP_ID);
  assert.deepEqual(createOptions.extensions.prf.eval.first, new TextEncoder().encode('rudiment-passkey-identity-v1'));

  const unlocked = await unlockPasskeyIdentity({
    authenticator,
    rpId: RP_ID,
    credentialId: created.credentialId,
    wrappedKey: created.wrappedKey,
  });
  assert.equal(unlocked.npub, created.identity.npub);
  assert.equal(unlocked.publicKey, created.identity.publicKey);
});

test('PRF unavailable falls back to a once-only recovery code and pairing payload', async () => {
  const authenticator = mockAuthenticator({ createPrf: null });
  const created = await createPasskeyIdentity({ authenticator, rpId: RP_ID, user: USER });

  assert.equal(created.mode, 'recovery');
  assert.equal(created.prfAvailable, false);
  assert.equal(created.wrappedKey, undefined);
  assert.equal(created.notice, RECOVERY_SHOWN_ONCE_NOTICE);
  assert.match(created.recoveryCode, /^nsec1/);
  assert.equal(created.qrPayload, `${QR_PAIRING_PREFIX}${created.recoveryCode}`);

  const restored = identityFromRecoveryCode(created.recoveryCode);
  assert.equal(restored.npub, created.identity.npub);
  assert.equal(restored.publicKey, created.identity.publicKey);
});

test('unlocking without PRF reports the lost-passkey truth instead of pretending', async () => {
  const authenticator = mockAuthenticator({ getPrf: null });
  await assert.rejects(
    unlockPasskeyIdentity({
      authenticator,
      rpId: RP_ID,
      credentialId: 'credential-1',
      wrappedKey: { iv: 'aXY', ciphertext: 'Y2lwaGVy' },
    }),
    (error) => {
      assert.ok(error instanceof PasskeyIdentityError);
      assert.equal(error.code, 'prf-unavailable');
      assert.match(error.message, /cannot reset or recover/);
      return true;
    },
  );
});

test('lost-passkey wording never promises recovery', () => {
  const withRecovery = lostPasskeyMessage({ hasRecovery: true });
  const withoutRecovery = lostPasskeyMessage();
  assert.match(withRecovery, /recovery code/);
  assert.match(withRecovery, /cannot reset/);
  assert.match(withoutRecovery, /cannot reset or recover/);
  assert.match(withoutRecovery, /are lost too/);
  assert.notEqual(withRecovery, withoutRecovery);
});

test('the identity is a real secp256k1 point and npub round-trips', () => {
  const one = new Uint8Array(32);
  one[31] = 1;
  const identity = nostrIdentity(one);
  assert.equal(identity.publicKey, '79be667ef9dcbbac55a06295ce870b07029bfcdb2dce28d959f2815b16f81798');
  const decoded = bech32Decode(identity.npub);
  assert.equal(decoded.hrp, 'npub');
  assert.equal(Buffer.from(decoded.bytes).toString('hex'), identity.publicKey);
  assert.deepEqual(bech32Decode(recoveryCodeFor(one)).bytes, one);
});

test('recovery code parsing rejects a malformed checksum', () => {
  const code = recoveryCodeFor(new Uint8Array(32).fill(4));
  const damaged = `${code.slice(0, -1)}${code.endsWith('q') ? 'p' : 'q'}`;
  assert.throws(() => identityFromRecoveryCode(damaged), /checksum/);
});

test('PRF extraction ignores credentials without the extension result', () => {
  assert.equal(prfOutputFromCredential({ getClientExtensionResults: () => ({}) }), null);
  assert.deepEqual(
    prfOutputFromCredential({ getClientExtensionResults: () => ({ prf: { results: { first: PRF } } }) }),
    PRF,
  );
});
