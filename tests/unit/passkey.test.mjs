// Reading a new passkey's key where the browser can't.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { generateKeyPairSync, randomBytes } from 'node:crypto';
import { answerPasskey } from '../../web/passkey.js';

const { publicKey } = generateKeyPairSync('ec', { namedCurve: 'P-256' });
const spki = publicKey.export({ type: 'spki', format: 'der' });
const [x, y] = [spki.subarray(-64, -32), spki.subarray(-32)];
const bytes = (hex) => Buffer.from(hex, 'hex');
const ES256 = Buffer.concat([bytes('a5010203262001215820'), x, bytes('225820'), y]);

// rpIdHash (32) | flags (1) | signCount (4) | aaguid (16) | id's length (2) | id | key | extensions
const authData = (key, extensions = Buffer.alloc(0)) => {
  const id = randomBytes(20);
  return Buffer.concat([randomBytes(32), bytes('dd00000000'), randomBytes(16), bytes('0014'), id, key, extensions]);
};

async function create(response) {
  Object.defineProperty(globalThis, 'navigator', {
    configurable: true,
    value: { credentials: { create: async () => ({ id: 'AA', getClientExtensionResults: () => ({}), response: { clientDataJSON: new Uint8Array(2), ...response } }) } },
  });
  return answerPasskey({ mode: 'create', challenge: 'AA', user: 'x' });
}

const unread = (data) => ({ getPublicKeyAlgorithm: () => 0, getPublicKey: () => null, getAuthenticatorData: () => new Uint8Array(data).buffer });

test('the key is read from the authenticator data when Safari gives none', async () => {
  // {"hmac-secret": true}, as a passkey asked for its secret adds.
  const made = await create(unread(authData(ES256, bytes('a16b686d61632d736563726574f5'))));
  assert.equal(made.mode, 'create');
  assert.equal(made.algorithm, -7);
  assert.equal(made.public_key, spki.toString('base64url'));
});

test('another kind of key, or cut-off data, is still turned down', async () => {
  const ed25519 = Buffer.concat([bytes('a4010103272006215820'), randomBytes(32)]);
  for (const data of [authData(ed25519), authData(ES256).subarray(0, -1), Buffer.alloc(37)]) {
    assert.notEqual((await create(unread(data))).algorithm, -7);
  }
});

test('what the browser says of the key is used when it can read it', async () => {
  const made = await create({ getPublicKeyAlgorithm: () => -7, getPublicKey: () => new Uint8Array(spki).buffer });
  assert.equal(made.algorithm, -7);
  assert.equal(made.public_key, spki.toString('base64url'));
});
