// Passkeys for links made with `glass link --passkey`: the host asks this browser to create
// one when the link is opened, then to sign a fresh challenge every time it signs in. Also
// for unlocking a Mac (unlock.js).

const b64 = (bytes) => btoa(String.fromCharCode(...new Uint8Array(bytes))).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '');
const unb64 = (s) => Uint8Array.from(atob(s.replace(/-/g, '+').replace(/_/g, '/')), (c) => c.charCodeAt(0));

// A P-256 key as ES256 passkeys keep it (COSE, always in this order), and what comes before
// its point in the form `getPublicKey()` gives (SubjectPublicKeyInfo).
const COSE_X = [0xa5, 1, 2, 3, 0x26, 0x20, 1, 0x21, 0x58, 32];
const COSE_Y = [0x22, 0x58, 32];
const SPKI = [0x30, 0x59, 0x30, 0x13, 6, 7, 0x2a, 0x86, 0x48, 0xce, 0x3d, 2, 1, 6, 8, 0x2a, 0x86, 0x48, 0xce, 0x3d, 3, 1, 7, 3, 0x42, 0, 4];

/**
 * A new passkey's key and algorithm. Safari can't read them when extensions such as `prf`
 * follow the key in the authenticator data (it says algorithm 0, and no key), so they're
 * read from there: rpIdHash (32) | flags (1) | signCount (4) | aaguid (16) | idLength (2) | id | key.
 */
function publicKey(response) {
  const algorithm = response.getPublicKeyAlgorithm();
  const key = response.getPublicKey();
  if (algorithm !== 0 || key) return { public_key: b64(key), algorithm };
  const data = new Uint8Array(response.getAuthenticatorData());
  const cose = data.subarray(55 + data[53] * 256 + data[54]);
  const x = COSE_X.length, y = x + 32 + COSE_Y.length;
  const is = (part, at) => part.every((byte, i) => cose[at + i] === byte);
  if (cose.length < y + 32 || !is(COSE_X, 0) || !is(COSE_Y, x + 32)) return { public_key: '', algorithm };
  return { public_key: b64([...SPKI, ...cose.subarray(x, x + 32), ...cose.subarray(y, y + 32)]), algorithm: -7 };
}

/**
 * Answers a host `passkey` message; `{ mode: 'error' }` if the browser declines.
 * `credentials`: any of these would do. `prf`: also get the passkey's own secret for these
 * bytes, always the same (`secret`; not every passkey has one, and some only in `get`).
 */
export async function answerPasskey({ mode, challenge, user, credential, credentials = [credential], uv = false, prf }) {
  // The host may require Face ID / Touch ID / a PIN (device posture), not just a tap.
  const userVerification = uv ? 'required' : 'preferred';
  const extensions = prf && { prf: { eval: { first: prf } } };
  const secret = (cred) => {
    const made = cred.getClientExtensionResults().prf?.results?.first;
    return made && { secret: b64(made) };
  };
  try {
    if (mode === 'create') {
      const cred = await navigator.credentials.create({
        publicKey: {
          challenge: unb64(challenge),
          rp: { name: 'Glass' },
          user: { id: crypto.getRandomValues(new Uint8Array(16)), name: user, displayName: user },
          pubKeyCredParams: [{ type: 'public-key', alg: -7 }],
          authenticatorSelection: { residentKey: prf ? 'required' : 'preferred', userVerification },
          timeout: 120_000,
          extensions,
        },
      });
      return {
        mode,
        id: cred.id,
        client_data: b64(cred.response.clientDataJSON),
        ...publicKey(cred.response),
        ...secret(cred),
      };
    }
    const cred = await navigator.credentials.get({
      publicKey: {
        challenge: unb64(challenge),
        allowCredentials: credentials.map((id) => ({ type: 'public-key', id: unb64(id) })),
        userVerification,
        timeout: 120_000,
        extensions,
      },
    });
    return {
      mode,
      id: cred.id,
      client_data: b64(cred.response.clientDataJSON),
      authenticator_data: b64(cred.response.authenticatorData),
      signature: b64(cred.response.signature),
      ...secret(cred),
    };
  } catch (e) {
    return { mode: 'error', error: `${e.name ?? 'Error'}: ${e.message ?? e}` };
  }
}
