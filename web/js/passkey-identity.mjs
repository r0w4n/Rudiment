// Passkey identity and key wrapping (issue 502, sync sequence 3/6).
//
// A WebAuthn passkey protects a Nostr identity. The authenticator's PRF
// extension derives a stable secret; HKDF turns it into an AES-GCM wrapping
// key that encrypts the Nostr secret key. Only the wrapped key is stored, so a
// database copy alone never reveals the identity secret.
//
// PRF is not available everywhere. In that case the identity is created once
// and handed back as a recovery code (an `nsec`) plus a pairing payload for a
// QR code. Nothing is stored: the caller must show it once and the user must
// keep it. Losing both the passkey and that code loses the identity - there is
// no server-side reset, and the wording in `lostPasskeyMessage` says so.
//
// This module has no DOM or storage dependencies. `browserAuthenticator`
// supplies the real WebAuthn object in the app; tests pass a mock.

export const PRF_EVAL_SALT = new TextEncoder().encode('rudiment-passkey-identity-v1');
export const IDENTITY_RP_NAME = 'Rudiment';
export const RECOVERY_SHOWN_ONCE_NOTICE =
  'Save this recovery code now. It is shown once, cannot be retrieved later, and is the only way back if your passkey is lost.';
export const QR_PAIRING_PREFIX = 'rudiment-identity:';

const WRAP_SALT = new TextEncoder().encode('rudiment-passkey-wrap-v1');
const WRAP_INFO = new TextEncoder().encode('nostr-secret-key/aes-256-gcm');
const PRF_BYTES = 32;
const AES_KEY_BITS = 256;
const GCM_IV_BYTES = 12;

export class PasskeyIdentityError extends Error {
  constructor(code, message, options) {
    super(message, options);
    this.name = 'PasskeyIdentityError';
    this.code = code;
  }
}

// ---- Byte and text helpers -------------------------------------------------

export function bytesToHex(bytes) {
  return Array.from(bytes, (byte) => byte.toString(16).padStart(2, '0')).join('');
}

export function hexToBytes(hex) {
  if (typeof hex !== 'string' || hex.length % 2 !== 0 || !/^[0-9a-f]*$/i.test(hex)) {
    throw new PasskeyIdentityError('invalid-hex', 'Expected an even-length hexadecimal string.');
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

export function base64UrlToBytes(value) {
  if (typeof value !== 'string' || !/^[A-Za-z0-9_-]*$/.test(value)) {
    throw new PasskeyIdentityError('invalid-base64url', 'Expected an unpadded base64url string.');
  }
  const padded = value
    .replace(/-/g, '+')
    .replace(/_/g, '/')
    .padEnd(Math.ceil(value.length / 4) * 4, '=');
  const binary = atob(padded);
  return Uint8Array.from(binary, (character) => character.charCodeAt(0));
}

const requireSubtle = (crypto) => {
  if (!crypto?.subtle || typeof crypto.getRandomValues !== 'function') {
    throw new PasskeyIdentityError('crypto-unavailable', 'This browser has no Web Crypto support.');
  }
  return crypto;
};

// ---- Wrapping key ---------------------------------------------------------

/** Turn a 32-byte WebAuthn PRF result into a non-extractable AES-GCM key. */
export async function deriveWrappingKey(prfOutput, { crypto = globalThis.crypto } = {}) {
  const webCrypto = requireSubtle(crypto);
  const output = prfOutput instanceof Uint8Array ? prfOutput : new Uint8Array(prfOutput ?? []);
  if (output.length !== PRF_BYTES) {
    throw new PasskeyIdentityError(
      'invalid-prf-output',
      `Expected ${PRF_BYTES} bytes from the authenticator PRF extension.`,
    );
  }
  const material = await webCrypto.subtle.importKey('raw', output, 'HKDF', false, ['deriveKey']);
  return webCrypto.subtle.deriveKey(
    { name: 'HKDF', hash: 'SHA-256', salt: WRAP_SALT, info: WRAP_INFO },
    material,
    { name: 'AES-GCM', length: AES_KEY_BITS },
    false,
    ['encrypt', 'decrypt'],
  );
}

/** Encrypt a 32-byte Nostr secret key with the derived wrapping key. */
export async function wrapSecretKey(secretKey, wrappingKey, { crypto = globalThis.crypto, iv } = {}) {
  const webCrypto = requireSubtle(crypto);
  const secret = secretKey instanceof Uint8Array ? secretKey : hexToBytes(secretKey);
  if (secret.length !== 32) throw new PasskeyIdentityError('invalid-secret-key', 'A Nostr secret key is 32 bytes.');
  const ivBytes = iv ?? webCrypto.getRandomValues(new Uint8Array(GCM_IV_BYTES));
  if (ivBytes.length !== GCM_IV_BYTES) throw new PasskeyIdentityError('invalid-iv', 'AES-GCM needs a 12-byte IV.');
  const ciphertext = new Uint8Array(
    await webCrypto.subtle.encrypt({ name: 'AES-GCM', iv: ivBytes }, wrappingKey, secret),
  );
  return { iv: bytesToBase64Url(ivBytes), ciphertext: bytesToBase64Url(ciphertext) };
}

/** Decrypt a wrapped secret. A wrong passkey or tampered data fails closed. */
export async function unwrapSecretKey(wrapped, wrappingKey, { crypto = globalThis.crypto } = {}) {
  const webCrypto = requireSubtle(crypto);
  try {
    const plaintext = await webCrypto.subtle.decrypt(
      { name: 'AES-GCM', iv: base64UrlToBytes(wrapped?.iv) },
      wrappingKey,
      base64UrlToBytes(wrapped?.ciphertext),
    );
    return new Uint8Array(plaintext);
  } catch (error) {
    throw new PasskeyIdentityError(
      'unwrap-failed',
      'This passkey could not unlock the saved identity. The passkey may belong to another account or the saved data may be damaged.',
      { cause: error },
    );
  }
}

// ---- Nostr identity -------------------------------------------------------

const SECP_P = 2n ** 256n - 2n ** 32n - 977n;
const SECP_N = 0xfffffffffffffffffffffffffffffffebaaedce6af48a03bbfd25e8cd0364141n;
const SECP_GX = 0x79be667ef9dcbbac55a06295ce870b07029bfcdb2dce28d959f2815b16f81798n;
const SECP_GY = 0x483ada7726a3c4655da4fbfc0e1108a8fd17b448a68554199c47d08ffb10d4b8n;

const mod = (value, modulus) => {
  const result = value % modulus;
  return result >= 0n ? result : result + modulus;
};

const modInverse = (value, modulus) => {
  let [oldR, r] = [mod(value, modulus), modulus];
  let [oldS, s] = [1n, 0n];
  while (r !== 0n) {
    const quotient = oldR / r;
    [oldR, r] = [r, oldR - quotient * r];
    [oldS, s] = [s, oldS - quotient * s];
  }
  return mod(oldS, modulus);
};

const pointDouble = (point) => {
  if (!point || point[1] === 0n) return null;
  const slope = mod(3n * point[0] * point[0] * modInverse(2n * point[1], SECP_P), SECP_P);
  const x = mod(slope * slope - 2n * point[0], SECP_P);
  return [x, mod(slope * (point[0] - x) - point[1], SECP_P)];
};

const pointAdd = (left, right) => {
  if (!left) return right;
  if (!right) return left;
  if (left[0] === right[0]) {
    return mod(left[1] + right[1], SECP_P) === 0n ? null : pointDouble(left);
  }
  const slope = mod((right[1] - left[1]) * modInverse(right[0] - left[0], SECP_P), SECP_P);
  const x = mod(slope * slope - left[0] - right[0], SECP_P);
  return [x, mod(slope * (left[0] - x) - left[1], SECP_P)];
};

const pointMultiply = (scalar, point) => {
  let result = null;
  let addend = point;
  let remaining = scalar;
  while (remaining > 0n) {
    if (remaining & 1n) result = pointAdd(result, addend);
    addend = pointDouble(addend);
    remaining >>= 1n;
  }
  return result;
};

const modPow = (base, exponent, modulus) => {
  let result = 1n;
  let factor = mod(base, modulus);
  let remaining = exponent;
  while (remaining > 0n) {
    if (remaining & 1n) result = mod(result * factor, modulus);
    factor = mod(factor * factor, modulus);
    remaining >>= 1n;
  }
  return result;
};

const bytesToBigInt = (bytes) => bytes.reduce((value, byte) => (value << 8n) | BigInt(byte), 0n);

const bigIntTo32Bytes = (value) => hexToBytes(value.toString(16).padStart(64, '0'));

/** Decode a 32-byte x-only public key to the even-y curve point. */
const liftX = (publicKey) => {
  const bytes = publicKey instanceof Uint8Array ? publicKey : hexToBytes(publicKey);
  if (bytes.length !== 32) throw new PasskeyIdentityError('invalid-public-key', 'A Nostr public key is 32 bytes.');
  const x = bytesToBigInt(bytes);
  if (x >= SECP_P) throw new PasskeyIdentityError('invalid-public-key', 'The public key is outside the field.');
  const ySquared = mod(x * x * x + 7n, SECP_P);
  const y = modPow(ySquared, (SECP_P + 1n) / 4n, SECP_P);
  if (mod(y * y, SECP_P) !== ySquared) {
    throw new PasskeyIdentityError('invalid-public-key', 'The public key is not on secp256k1.');
  }
  return [x, y & 1n ? SECP_P - y : y];
};

const validateSecretScalar = (secretKey) => {
  const scalar = bytesToBigInt(secretKey);
  if (scalar === 0n || scalar >= SECP_N) {
    throw new PasskeyIdentityError('invalid-secret-key', 'The Nostr secret key is outside the secp256k1 range.');
  }
  return scalar;
};

/** Identity (secret key, x-only public key and `npub`) for a 32-byte secret. */
export function nostrIdentity(secretKey) {
  const secret = secretKey instanceof Uint8Array ? secretKey : hexToBytes(secretKey);
  if (secret.length !== 32) throw new PasskeyIdentityError('invalid-secret-key', 'A Nostr secret key is 32 bytes.');
  const point = pointMultiply(validateSecretScalar(secret), [SECP_GX, SECP_GY]);
  const publicKey = bigIntTo32Bytes(point[0]);
  return {
    secretKey: bytesToHex(secret),
    publicKey: bytesToHex(publicKey),
    npub: bech32Encode('npub', publicKey),
  };
}

/**
 * X-only ECDH shared secret: the x coordinate of `secret * publicKey`.
 * NIP-44 derives its conversation key from exactly these 32 bytes.
 */
export function nostrSharedSecret(secretKey, publicKey) {
  const secret = secretKey instanceof Uint8Array ? secretKey : hexToBytes(secretKey);
  if (secret.length !== 32) throw new PasskeyIdentityError('invalid-secret-key', 'A Nostr secret key is 32 bytes.');
  const shared = pointMultiply(validateSecretScalar(secret), liftX(publicKey));
  if (!shared) throw new PasskeyIdentityError('invalid-public-key', 'The shared point is at infinity.');
  return bigIntTo32Bytes(shared[0]);
}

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

const sha256 = async (data, crypto) => new Uint8Array(await crypto.subtle.digest('SHA-256', data));

const taggedHash = async (tag, message, crypto) => {
  const tagHash = await sha256(new TextEncoder().encode(tag), crypto);
  return sha256(concatBytes(tagHash, tagHash, message), crypto);
};

/**
 * BIP340 Schnorr signature over a 32-byte message hash (the Nostr event id).
 * Returns the 64-byte `r || s` signature.
 */
export async function schnorrSign(secretKey, message, { crypto = globalThis.crypto, aux } = {}) {
  requireSubtle(crypto);
  const secret = secretKey instanceof Uint8Array ? secretKey : hexToBytes(secretKey);
  const digest = message instanceof Uint8Array ? message : hexToBytes(message);
  if (digest.length !== 32) throw new PasskeyIdentityError('invalid-message', 'Schnorr signs a 32-byte digest.');
  const d0 = validateSecretScalar(secret);
  const point = pointMultiply(d0, [SECP_GX, SECP_GY]);
  const d = point[1] & 1n ? SECP_N - d0 : d0;
  const px = bigIntTo32Bytes(point[0]);
  const auxBytes = aux ?? crypto.getRandomValues(new Uint8Array(32));
  const auxHash = await taggedHash('BIP0340/aux', auxBytes, crypto);
  const secretBytes = bigIntTo32Bytes(d);
  const masked = secretBytes.map((byte, index) => byte ^ auxHash[index]);
  const nonce = mod(bytesToBigInt(await taggedHash('BIP0340/nonce', concatBytes(masked, px, digest), crypto)), SECP_N);
  if (nonce === 0n) throw new PasskeyIdentityError('invalid-nonce', 'The Schnorr nonce is zero.');
  const noncePoint = pointMultiply(nonce, [SECP_GX, SECP_GY]);
  const k = noncePoint[1] & 1n ? SECP_N - nonce : nonce;
  const rx = bigIntTo32Bytes(noncePoint[0]);
  const challenge = mod(bytesToBigInt(await taggedHash('BIP0340/challenge', concatBytes(rx, px, digest), crypto)), SECP_N);
  return concatBytes(rx, bigIntTo32Bytes(mod(k + challenge * d, SECP_N)));
}

/** Verify a BIP340 signature. Used by tests and by peers before trusting an event. */
export async function schnorrVerify(publicKey, message, signature, { crypto = globalThis.crypto } = {}) {
  requireSubtle(crypto);
  const sig = signature instanceof Uint8Array ? signature : hexToBytes(signature);
  const digest = message instanceof Uint8Array ? message : hexToBytes(message);
  if (sig.length !== 64 || digest.length !== 32) return false;
  try {
    const point = liftX(publicKey);
    const r = bytesToBigInt(sig.slice(0, 32));
    const s = bytesToBigInt(sig.slice(32));
    if (r >= SECP_P || s >= SECP_N) return false;
    const challenge = mod(
      bytesToBigInt(await taggedHash('BIP0340/challenge', concatBytes(sig.slice(0, 32), bigIntTo32Bytes(point[0]), digest), crypto)),
      SECP_N,
    );
    const candidate = pointAdd(pointMultiply(s, [SECP_GX, SECP_GY]), pointMultiply(SECP_N - challenge, point));
    return Boolean(candidate) && !(candidate[1] & 1n) && candidate[0] === r;
  } catch {
    return false;
  }
}

/** Generate a fresh secret. Rejection sampling keeps it inside the curve order. */
export function generateNostrSecret({ crypto = globalThis.crypto } = {}) {
  const webCrypto = requireSubtle(crypto);
  for (;;) {
    const candidate = webCrypto.getRandomValues(new Uint8Array(32));
    const scalar = bytesToBigInt(candidate);
    if (scalar !== 0n && scalar < SECP_N) return candidate;
  }
}

/** The `nsec` recovery code for a secret. Treat it as the secret itself. */
export function recoveryCodeFor(secretKey) {
  const secret = secretKey instanceof Uint8Array ? secretKey : hexToBytes(secretKey);
  validateSecretScalar(secret);
  return bech32Encode('nsec', secret);
}

/** Restore an identity from a saved `nsec` (or 64-character hex) code. */
export function identityFromRecoveryCode(code) {
  const value = String(code ?? '').trim();
  let secret;
  if (value.toLowerCase().startsWith('nsec1')) {
    const decoded = bech32Decode(value);
    if (decoded.hrp !== 'nsec')
      throw new PasskeyIdentityError('invalid-recovery-code', 'That is not a Nostr recovery code.');
    secret = decoded.bytes;
  } else {
    secret = hexToBytes(value);
  }
  if (secret.length !== 32)
    throw new PasskeyIdentityError('invalid-recovery-code', 'A recovery code carries a 32-byte secret.');
  return nostrIdentity(secret);
}

// ---- WebAuthn -------------------------------------------------------------

const clientExtensions = (credential) => {
  try {
    return credential?.getClientExtensionResults?.() ?? {};
  } catch {
    return {};
  }
};

/** The PRF result attached to a create/assertion response, when present. */
export function prfOutputFromCredential(credential) {
  const first = clientExtensions(credential)?.prf?.results?.first;
  return first ? new Uint8Array(first) : null;
}

const credentialIdFor = (credential) =>
  credential?.rawId ? bytesToBase64Url(new Uint8Array(credential.rawId)) : String(credential?.id ?? '');

/** The real WebAuthn surface, kept behind the same small interface as tests. */
export function browserAuthenticator() {
  const credentials = globalThis.navigator?.credentials;
  if (!credentials) {
    throw new PasskeyIdentityError('webauthn-unavailable', 'This browser does not support passkeys.');
  }
  return {
    create: (options) => credentials.create(options),
    get: (options) => credentials.get(options),
  };
}

/**
 * Register a passkey and wrap a new Nostr identity with its PRF key.
 *
 * Returns `mode: 'passkey'` with the wrapped secret, or `mode: 'recovery'`
 * when the authenticator has no PRF. The recovery result deliberately carries
 * no wrapped key: the code is the only copy and is shown once.
 */
export async function createPasskeyIdentity({
  authenticator,
  rpId,
  user,
  crypto = globalThis.crypto,
  prfSalt = PRF_EVAL_SALT,
}) {
  const webCrypto = requireSubtle(crypto);
  if (!authenticator?.create || !rpId || !user?.id || !user?.name) {
    throw new PasskeyIdentityError('invalid-input', 'A passkey needs an authenticator, a relying-party id and a user.');
  }
  const challenge = webCrypto.getRandomValues(new Uint8Array(32));
  const credential = await authenticator.create({
    publicKey: {
      rp: { id: rpId, name: IDENTITY_RP_NAME },
      user: { id: user.id, name: user.name, displayName: user.displayName ?? user.name },
      challenge,
      pubKeyCredParams: [
        { type: 'public-key', alg: -7 },
        { type: 'public-key', alg: -257 },
      ],
      authenticatorSelection: { residentKey: 'preferred', userVerification: 'preferred' },
      extensions: { prf: { eval: { first: prfSalt } } },
    },
  });

  let prfOutput = prfOutputFromCredential(credential);
  // Some browsers only return PRF results on an assertion, even when the
  // credential was created with `prf.enabled`. Ask once, using the new
  // credential, before declaring PRF unavailable.
  if (!prfOutput && clientExtensions(credential)?.prf?.enabled && credential?.rawId && authenticator.get) {
    try {
      const assertion = await authenticator.get({
        publicKey: {
          challenge: webCrypto.getRandomValues(new Uint8Array(32)),
          rpId,
          allowCredentials: [{ type: 'public-key', id: credential.rawId }],
          userVerification: 'preferred',
          extensions: { prf: { eval: { first: prfSalt } } },
        },
      });
      prfOutput = prfOutputFromCredential(assertion);
    } catch {
      prfOutput = null;
    }
  }

  const secretKey = generateNostrSecret({ crypto: webCrypto });
  const identity = nostrIdentity(secretKey);

  if (!prfOutput) {
    const recoveryCode = recoveryCodeFor(secretKey);
    return {
      mode: 'recovery',
      prfAvailable: false,
      credentialId: credentialIdFor(credential),
      identity: { publicKey: identity.publicKey, npub: identity.npub },
      recoveryCode,
      qrPayload: `${QR_PAIRING_PREFIX}${recoveryCode}`,
      notice: RECOVERY_SHOWN_ONCE_NOTICE,
    };
  }

  const wrappingKey = await deriveWrappingKey(prfOutput, { crypto: webCrypto });
  return {
    mode: 'passkey',
    prfAvailable: true,
    credentialId: credentialIdFor(credential),
    identity: { publicKey: identity.publicKey, npub: identity.npub },
    wrappedKey: await wrapSecretKey(secretKey, wrappingKey, { crypto: webCrypto }),
  };
}

/**
 * Ask the passkey for its PRF result and unwrap the saved Nostr secret.
 * Throws `prf-unavailable` rather than silently falling back to weaker data.
 */
export async function unlockPasskeyIdentity({
  authenticator,
  credentialId,
  wrappedKey,
  rpId,
  crypto = globalThis.crypto,
  prfSalt = PRF_EVAL_SALT,
}) {
  const webCrypto = requireSubtle(crypto);
  if (!authenticator?.get || !credentialId || !wrappedKey || !rpId) {
    throw new PasskeyIdentityError(
      'invalid-input',
      'Unlocking needs an authenticator, credential, wrapped key and relying-party id.',
    );
  }
  const assertion = await authenticator.get({
    publicKey: {
      challenge: webCrypto.getRandomValues(new Uint8Array(32)),
      rpId,
      allowCredentials: [{ type: 'public-key', id: base64UrlToBytes(credentialId) }],
      userVerification: 'preferred',
      extensions: { prf: { eval: { first: prfSalt } } },
    },
  });
  const prfOutput = prfOutputFromCredential(assertion);
  if (!prfOutput) {
    throw new PasskeyIdentityError('prf-unavailable', lostPasskeyMessage({ hasRecovery: false }));
  }
  const wrappingKey = await deriveWrappingKey(prfOutput, { crypto: webCrypto });
  const secretKey = await unwrapSecretKey(wrappedKey, wrappingKey, { crypto: webCrypto });
  return nostrIdentity(secretKey);
}

/** Honest, non-reassuring wording about what losing the passkey means. */
export function lostPasskeyMessage({ hasRecovery = false } = {}) {
  if (hasRecovery) {
    return 'This passkey can no longer unlock your identity. Restore it with the recovery code you saved when you set it up. Rudiment cannot reset the passkey for you, and if the recovery code is also lost the identity cannot be recovered.';
  }
  return 'This passkey is the only key to your identity. Rudiment cannot reset or recover it. If it is lost, the identity and everything synced with it are lost too - save a recovery code while you still can.';
}

// ---- Bech32 (NIP-19 npub/nsec) --------------------------------------------

const BECH32_CHARSET = 'qpzry9x8gf2tvdw0s3jn54khce6mua7l';
const BECH32_GENERATORS = [0x3b6a57b2, 0x26508e6d, 0x1ea119fa, 0x3d4233dd, 0x2a1462b3];

const bech32Polymod = (values) => {
  let checksum = 1;
  for (const value of values) {
    const top = checksum >> 25;
    checksum = ((checksum & 0x1ffffff) << 5) ^ value;
    for (let bit = 0; bit < 5; bit += 1) {
      if ((top >> bit) & 1) checksum ^= BECH32_GENERATORS[bit];
    }
  }
  return checksum;
};

const bech32HrpExpand = (hrp) => [
  ...Array.from(hrp, (character) => character.charCodeAt(0) >> 5),
  0,
  ...Array.from(hrp, (character) => character.charCodeAt(0) & 31),
];

const convertBits = (data, from, to, pad) => {
  let accumulator = 0;
  let bits = 0;
  const result = [];
  const maxValue = (1 << to) - 1;
  for (const value of data) {
    if (value < 0 || value >> from) throw new PasskeyIdentityError('invalid-bech32', 'Bech32 data is out of range.');
    accumulator = (accumulator << from) | value;
    bits += from;
    while (bits >= to) {
      bits -= to;
      result.push((accumulator >> bits) & maxValue);
    }
  }
  if (pad) {
    if (bits) result.push((accumulator << (to - bits)) & maxValue);
  } else if (bits >= from || (accumulator << (to - bits)) & maxValue) {
    throw new PasskeyIdentityError('invalid-bech32', 'Bech32 padding is invalid.');
  }
  return result;
};

export function bech32Encode(hrp, bytes) {
  const data = convertBits(bytes, 8, 5, true);
  const checksum = bech32Polymod([...bech32HrpExpand(hrp), ...data, 0, 0, 0, 0, 0, 0]) ^ 1;
  const checksumWords = Array.from({ length: 6 }, (_, index) => (checksum >> (5 * (5 - index))) & 31);
  return `${hrp}1${[...data, ...checksumWords].map((value) => BECH32_CHARSET[value]).join('')}`;
}

export function bech32Decode(value) {
  const text = String(value ?? '');
  if (!text || (text !== text.toLowerCase() && text !== text.toUpperCase())) {
    throw new PasskeyIdentityError('invalid-bech32', 'Bech32 must not mix letter cases.');
  }
  const normalised = text.toLowerCase();
  const separator = normalised.lastIndexOf('1');
  if (separator < 1 || separator + 7 > normalised.length) {
    throw new PasskeyIdentityError('invalid-bech32', 'Bech32 is missing its separator or checksum.');
  }
  const hrp = normalised.slice(0, separator);
  const words = Array.from(normalised.slice(separator + 1), (character) => {
    const index = BECH32_CHARSET.indexOf(character);
    if (index === -1) throw new PasskeyIdentityError('invalid-bech32', 'Bech32 contains an unknown character.');
    return index;
  });
  if (bech32Polymod([...bech32HrpExpand(hrp), ...words]) !== 1) {
    throw new PasskeyIdentityError('invalid-bech32', 'Bech32 checksum does not match.');
  }
  return { hrp, bytes: Uint8Array.from(convertBits(words.slice(0, -6), 5, 8, false)) };
}
