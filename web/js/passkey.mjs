// Passkey (WebAuthn) integration for Rudiment sync (issue 463).
//
// The passkey is used only for its PRF extension: its output wraps the Nostr
// secret (see sync-crypto.mjs). Rudiment never sees a password, and the
// credential id plus PRF salt are the only identity metadata stored locally.
// Platforms without PRF fall back to the recovery code; this module reports
// that honestly instead of pretending a passkey was enough.

import { base64UrlToBytes, bytesToBase64Url, randomBytes } from './sync-crypto.mjs';

export function passkeySupported() {
  return typeof globalThis.navigator?.credentials?.create === 'function'
    && typeof globalThis.navigator?.credentials?.get === 'function'
    && typeof globalThis.PublicKeyCredential !== 'undefined';
}

function relyingPartyId() {
  return globalThis.location?.hostname || 'localhost';
}

function randomChallenge() {
  return randomBytes(32);
}

function prfResults(credential) {
  const results = credential?.getClientExtensionResults?.()?.prf?.results;
  const first = results?.first;
  if (!first) return null;
  return new Uint8Array(first);
}

async function getPrf({ credentialId, prfSalt, rpId = relyingPartyId() }) {
  const publicKey = {
    challenge: randomChallenge(),
    rpId,
    userVerification: 'required',
    extensions: { prf: { eval: { first: base64UrlToBytes(prfSalt) } } },
  };
  if (credentialId) publicKey.allowCredentials = [{ type: 'public-key', id: base64UrlToBytes(credentialId) }];
  const credential = await navigator.credentials.get({ publicKey });
  return credential ? prfResults(credential) : null;
}

/**
 * Create a passkey and evaluate its PRF. Some platforms only return PRF on a
 * subsequent assertion, so that is attempted once before reporting a fallback.
 */
export async function createPasskey({ prfSalt, displayName = 'Rudiment sync' }) {
  if (!passkeySupported()) throw new Error('This browser does not support passkeys.');
  const userId = randomBytes(16);
  const credential = await navigator.credentials.create({
    publicKey: {
      challenge: randomChallenge(),
      rp: { id: relyingPartyId(), name: 'Rudiment' },
      user: { id: userId, name: displayName, displayName },
      pubKeyCredParams: [
        { type: 'public-key', alg: -7 },
        { type: 'public-key', alg: -257 },
      ],
      authenticatorSelection: { residentKey: 'preferred', userVerification: 'required' },
      timeout: 60000,
      attestation: 'none',
      extensions: { prf: { eval: { first: base64UrlToBytes(prfSalt) } } },
    },
  });
  if (!credential) throw new Error('No passkey was created.');
  const credentialId = bytesToBase64Url(new Uint8Array(credential.rawId));
  const prfOutput = prfResults(credential) ?? (await getPrf({ credentialId, prfSalt }));
  return { credentialId, prfOutput };
}

/** Ask for an existing passkey (synced or discoverable) and evaluate its PRF. */
export async function getPasskey({ credentialId, prfSalt }) {
  if (!passkeySupported()) throw new Error('This browser does not support passkeys.');
  return { credentialId, prfOutput: await getPrf({ credentialId, prfSalt }) };
}

export function passkeyErrorMessage(error) {
  const name = error?.name ?? '';
  if (name === 'NotAllowedError') return 'The passkey prompt was dismissed. Try again when you are ready.';
  if (name === 'SecurityError') return 'This site is not allowed to use passkeys.';
  if (name === 'InvalidStateError') return 'That passkey is already registered on this device.';
  return error?.message || String(error);
}
