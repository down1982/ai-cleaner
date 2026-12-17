import { createHash, createPrivateKey, createPublicKey, generateKeyPairSync, sign, verify } from 'node:crypto';
import { mkdir, open, readFile, rename, unlink, writeFile } from 'node:fs/promises';
import { join, resolve } from 'node:path';
import { pathToFileURL } from 'node:url';

const domain = Buffer.from('AI Cleaner Windows catalog v1\0');
const apiPath = ['v1', 'rules', 'windows', 'stable'];
export const hash = (input) => createHash('sha256').update(input).digest('hex');

async function generate(keyPath) {
  if (!keyPath) throw Error('Provide the path for a new private key outside the repository.');
  const { privateKey, publicKey } = generateKeyPairSync('ed25519');
  await writeFile(resolve(keyPath), privateKey.export({ type: 'pkcs8', format: 'pem' }), { flag: 'wx', mode: 0o600 });
  console.log(Buffer.from(publicKey.export({ format: 'jwk' }).x, 'base64url').toString('hex'));
}

function validate(bundle) {
  const catalog = JSON.parse(bundle);
  const ownKeys = (value, allowed) => value && typeof value === 'object' && !Array.isArray(value)
    && Object.keys(value).every((key) => allowed.includes(key));
  if (!ownKeys(catalog, ['schema', 'profiles']) || catalog.schema !== 1
    || !Array.isArray(catalog.profiles) || catalog.profiles.length > 1024) throw Error('Invalid catalog schema.');
  const npm = /^(?:@[a-z\d][a-z\d._-]*\/)?[a-z\d][a-z\d._-]*$/i;
  const msix = /^[a-z\d._-]+$/i;
  const ids = new Set();
  const selectors = new Set();
  const unique = (key) => {
    if (selectors.has(key)) throw Error('A catalog selector is duplicated.');
    selectors.add(key);
  };
  for (const profile of catalog.profiles) {
    if (!ownKeys(profile, ['id', 'npm', 'msix', 'win32']) || typeof profile.id !== 'string'
      || !/^[a-z\d-]{1,64}$/.test(profile.id) || ids.has(profile.id)) throw Error('Invalid or duplicate profile ID.');
    ids.add(profile.id);
    for (const [kind, format] of [['npm', npm], ['msix', msix]]) {
      const values = profile[kind] === undefined ? [] : profile[kind];
      if (!Array.isArray(values) || values.some((value) => typeof value !== 'string' || !format.test(value))) {
        throw Error('Invalid ' + kind + ' selector.');
      }
      for (const value of values) unique(kind + ':' + value.toLowerCase());
    }
    const win32 = profile.win32 === undefined ? [] : profile.win32;
    if (!Array.isArray(win32)) throw Error('Win32 selectors must be an array.');
    for (const rule of win32) {
      if (!ownKeys(rule, ['name', 'publisher', 'version_suffix']) || typeof rule.name !== 'string' || !rule.name.trim()
        || typeof rule.publisher !== 'string' || !rule.publisher.trim()
        || rule.version_suffix !== undefined && typeof rule.version_suffix !== 'boolean') throw Error('Invalid Win32 selector.');
      unique(JSON.stringify(['win32', rule.name.toLowerCase(), rule.publisher.toLowerCase()]));
    }
  }
}

export function validateBundle(bytes) {
  if (bytes.length === 0 || bytes.length > 512 * 1024) throw Error('Invalid bundle size.');
  const bundle = new TextDecoder('utf-8', { fatal: true }).decode(bytes);
  if (!Buffer.from(bundle).equals(bytes)) throw Error('Use UTF-8 without a BOM.');
  validate(bundle);
}

export function verifyManifest(envelope, key) {
  if (typeof envelope?.signed !== 'string' || typeof envelope.signature !== 'string'
    || !/^[0-9a-f]{128}$/i.test(envelope.signature)
    || !verify(null, Buffer.concat([domain, Buffer.from(envelope.signed)]), key, Buffer.from(envelope.signature, 'hex'))) {
    throw Error('The manifest signature does not match the pinned public key.');
  }
  const metadata = JSON.parse(envelope.signed);
  if (metadata.schema !== 1 || !Number.isSafeInteger(metadata.revision) || metadata.revision < 1
    || !Number.isSafeInteger(metadata.issuedAt) || !Number.isSafeInteger(metadata.expiresAt)
    || metadata.expiresAt <= metadata.issuedAt || metadata.expiresAt - metadata.issuedAt > 30 * 86400
    || !Number.isSafeInteger(metadata.bytes) || metadata.bytes < 1 || metadata.bytes > 512 * 1024
    || typeof metadata.sha256 !== 'string' || !/^[0-9a-f]{64}$/.test(metadata.sha256)) {
    throw Error('The signed manifest metadata is invalid.');
  }
  return metadata;
}

export function verifyBundle(bytes, metadata) {
  if (bytes.length !== metadata.bytes || hash(bytes) !== metadata.sha256) {
    throw Error('Rule bundle bytes do not match the signed manifest.');
  }
  validateBundle(bytes);
}

export async function publish(input, revisionText, output, keyPath, daysText = '14') {
  if (!input || !output || !keyPath) throw Error('Provide a catalog, revision, public output directory and signing key.');
  const revision = Number(revisionText);
  const days = Number(daysText);
  if (!Number.isSafeInteger(revision) || revision <= 0 || !Number.isInteger(days) || days < 1 || days > 30) {
    throw Error('Revision must be a positive integer. Validity must be 1 to 30 days.');
  }
  const bytes = await readFile(input);
  validateBundle(bytes);
  const publicDir = resolve(output, ...apiPath);
  const revisions = join(publicDir, 'revisions');
  await mkdir(revisions, { recursive: true });
  const key = createPrivateKey(await readFile(keyPath));
  if (key.asymmetricKeyType !== 'ed25519') throw Error('The signing key must be Ed25519.');
  const manifest = join(publicDir, 'manifest.json');
  const lockPath = join(resolve(output), '.publish.lock');
  const lock = await open(lockPath, 'wx');
  try {
    await writeRelease({ manifest, revisions, key, revision, bytes, days });
  } finally {
    await lock.close();
    await unlink(lockPath);
  }
  console.log('Published revision ' + revision + ' to ' + publicDir);
}

async function writeRelease({ manifest, revisions, key, revision, bytes, days }) {
  const previous = await readFile(manifest, 'utf8').catch((error) => {
    if (error.code === 'ENOENT') return null;
    throw error;
  });
  const sha256 = hash(bytes);
  if (previous) {
    const old = JSON.parse(previous);
    const current = verifyManifest(old, createPublicKey(key));
    if (revision < current.revision || revision === current.revision && sha256 !== current.sha256) {
      throw Error('Publish changed rules with a higher revision.');
    }
  }
  const immutable = join(revisions, String(revision) + '.json');
  try {
    await writeFile(immutable, bytes, { flag: 'wx' });
  } catch (error) {
    if (error.code !== 'EEXIST' || !(await readFile(immutable)).equals(bytes)) throw error;
  }
  const issuedAt = Math.floor(Date.now() / 1000);
  const signed = JSON.stringify({ schema: 1, revision, issuedAt, expiresAt: issuedAt + days * 86400, sha256, bytes: bytes.length });
  const signature = sign(null, Buffer.concat([domain, Buffer.from(signed)]), key).toString('hex');
  const pending = manifest + '.' + process.pid + '.tmp';
  await writeFile(pending, JSON.stringify({ signed, signature }), { flag: 'wx' });
  try {
    await rename(pending, manifest);
  } catch (error) {
    await unlink(pending).catch(() => {});
    throw error;
  }
}

if (process.argv[1] && pathToFileURL(resolve(process.argv[1])).href === import.meta.url) {
  const [action, ...args] = process.argv.slice(2);
  try {
    if (action === 'keygen') await generate(...args);
    else if (action === 'publish') await publish(...args);
    else throw Error('Usage: publish.mjs keygen <private.pem> | publish <catalog.json> <revision> <public-directory> <private.pem> [valid-days]');
  } catch (error) {
    console.error(error.message);
    process.exitCode = 1;
  }
}

