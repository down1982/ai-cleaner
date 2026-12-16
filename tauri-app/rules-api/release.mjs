import { execFile } from 'node:child_process';
import { createPrivateKey, createPublicKey } from 'node:crypto';
import { lstat, mkdtemp, readFile, realpath, rm, writeFile } from 'node:fs/promises';
import { homedir, tmpdir } from 'node:os';
import { basename, dirname, join, resolve } from 'node:path';
import { setTimeout as wait } from 'node:timers/promises';
import { pathToFileURL } from 'node:url';
import { promisify } from 'node:util';
import { hash, publish, validateBundle, verifyBundle, verifyManifest } from './publish.mjs';

const exec = promisify(execFile);
const route = 'v1/rules/windows/stable';
const manifestPath = route + '/manifest.json';
const bundlePath = (revision) => route + '/revisions/' + revision + '.json';

async function fetchBytes(url, maximum) {
  const response = await fetch(url, {
    redirect: 'error', cache: 'no-cache', signal: AbortSignal.timeout(12000),
  });
  if (response.status !== 200) throw Error('HTTP ' + response.status + ' from ' + url);
  const chunks = [];
  let size = 0;
  for await (const chunk of response.body) {
    size += chunk.length;
    if (size > maximum) throw Error('Online response exceeds the rule size limit.');
    chunks.push(chunk);
  }
  return Buffer.concat(chunks);
}

export async function checkOnline(base, key, expected) {
  const envelope = JSON.parse(await fetchBytes(base + '/manifest.json', 16384));
  const metadata = verifyManifest(envelope, key);
  const now = Math.floor(Date.now() / 1000);
  if (metadata.issuedAt > now || metadata.expiresAt <= now) throw Error('The online signature is outside its validity period.');
  if (expected && (envelope.signed !== expected.signed || envelope.signature !== expected.signature)) {
    throw Error('The online published manifest has not caught up to this release.');
  }
  const bytes = await fetchBytes(base + '/revisions/' + metadata.revision + '.json', metadata.bytes);
  verifyBundle(bytes, metadata);
  return metadata;
}

async function waitForDeployment(base, key, expected, timeout, interval) {
  const deadline = Date.now() + timeout;
  for (;;) {
    try {
      return await checkOnline(base, key, expected);
    } catch (error) {
      if (Date.now() >= deadline) {
        throw Error('Git publication finished, but HTTPS verification timed out. ' +
          'Check Pages and rerun with --verify-only. Last check: ' + error.message);
      }
    }
    await wait(interval);
  }
}

async function ensurePlainCheckout(checkout, revision) {
  for (const relative of ['v1', 'v1/rules', 'v1/rules/windows', route, route + '/revisions']) {
    if (!(await lstat(join(checkout, relative))).isDirectory()) throw Error('Unexpected directory in the rule checkout.');
  }
  for (const relative of [manifestPath, bundlePath(revision)]) {
    if (!(await lstat(join(checkout, relative))).isFile()) throw Error('Unexpected rule asset type in the checkout.');
  }
}

export async function release({
  base, key, keyPath, remote, author, catalogPath,
  timeout = 660000, interval = 8000,
}) {
  const selected = catalogPath ? await readFile(catalogPath) : null;
  if (selected) validateBundle(selected);
  const actualKey = createPublicKey(createPrivateKey(await readFile(keyPath)));
  if (!actualKey.equals(key)) throw Error('The local private key does not match the pinned public key.');

  const tempRoot = await realpath(tmpdir());
  const workspace = await mkdtemp(join(tempRoot, 'aicleaner-publish-'));
  const checkout = join(workspace, 'public');
  const env = { ...process.env, GIT_TERMINAL_PROMPT: '0', GIT_NO_REPLACE_OBJECTS: '1' };
  const git = (args) => exec('git', args, { cwd: checkout, env, maxBuffer: 1024 * 1024 });
  try {
    await exec('git', ['clone', '--quiet', '--depth', '1', '--single-branch', '--branch', 'main', '--', remote, checkout],
      { cwd: workspace, env });

    const latest = JSON.parse(await readFile(join(checkout, manifestPath), 'utf8'));
    const prior = verifyManifest(latest, key);
    await ensurePlainCheckout(checkout, prior.revision);
    const previous = await readFile(join(checkout, bundlePath(prior.revision)));
    verifyBundle(previous, prior);

    const input = join(workspace, 'catalog.json');
    const bytes = selected ?? previous;
    const revision = hash(bytes) === prior.sha256 ? prior.revision : prior.revision + 1;
    await writeFile(input, bytes, { flag: 'wx' });
    await publish(input, revision, checkout, keyPath, 30);

    const next = JSON.parse(await readFile(join(checkout, manifestPath), 'utf8'));
    verifyBundle(await readFile(join(checkout, bundlePath(revision))), verifyManifest(next, key));
    const files = [manifestPath, bundlePath(revision)];
    await git(['add', '--', ...files]);
    const { stdout } = await git(['diff', '--cached', '--name-only', '-z']);
    const staged = stdout.split('\0').filter(Boolean);
    if (staged.some((file) => !files.includes(file)) ||
      (staged.length > 0 && !staged.includes(manifestPath)) ||
      (revision !== prior.revision && !staged.includes(bundlePath(revision)))) {
      throw Error('Staged files differ from the signed publication.');
    }
    for (const file of files) {
      const { stdout: raw } = await git(['hash-object', '--no-filters', '--', file]);
      const { stdout: index } = await git(['rev-parse', ':' + file]);
      if (raw.trim() !== index.trim()) throw Error('Git changed the signed bytes for ' + file);
    }
    if (staged.length) {
      await git(['-c', 'user.name=' + author.name, '-c', 'user.email=' + author.email, '-c', 'commit.gpgsign=false',
        'commit', '-m', (revision === prior.revision ? 'Renew' : 'Publish') + ' signed Windows catalog revision ' + revision]);
      await git(['-c', 'credential.helper=', '-c', 'credential.helper=!gh auth git-credential',
        'push', 'origin', 'HEAD:refs/heads/main']);
    }
    console.log('Git publication verified. Waiting for the HTTPS endpoint.');
    return await waitForDeployment(base, key, next, timeout, interval);
  } finally {
    const actual = await realpath(workspace).catch(() => null);
    if (actual && dirname(actual) === tempRoot && basename(actual).startsWith('aicleaner-publish-')) {
      await rm(actual, { recursive: true, force: true }).catch((error) => console.error(error.message));
    }
  }
}

async function main() {
  const args = process.argv.slice(2);
  if (args.length > 1 || args[0]?.startsWith('-') && args[0] !== '--verify-only') {
    throw Error('Usage: node rules-api/release.mjs [catalog.json | --verify-only]');
  }
  const config = JSON.parse(await readFile(new URL('../src-tauri/rules/production.json', import.meta.url), 'utf8'));
  const base = new URL(config.baseUrl);
  const owner = /^([a-z0-9-]+)\.github\.io$/.exec(base.hostname)?.[1];
  const repo = /^\/([a-z0-9._-]+)\/v1\/rules\/windows\/stable$/.exec(base.pathname)?.[1];
  if (base.protocol !== 'https:' || base.username || base.password || base.port || base.search || base.hash || !owner || !repo) {
    throw Error('The pinned endpoint is not a GitHub Pages project URL.');
  }
  if (!/^[0-9a-f]{64}$/i.test(config.publicKey ?? '')) throw Error('The pinned public key is invalid.');
  const key = createPublicKey({
    key: { kty: 'OKP', crv: 'Ed25519', x: Buffer.from(config.publicKey, 'hex').toString('base64url') },
    format: 'jwk',
  });

  let result;
  if (args[0] === '--verify-only') {
    result = await checkOnline(base.href, key);
  } else {
    const { stdout } = await exec('gh', ['api', 'user', '--jq', '{login,id}']);
    const account = JSON.parse(stdout);
    if (!/^[a-z0-9-]+$/i.test(account.login ?? '') || !Number.isSafeInteger(account.id)) throw Error('Invalid GitHub login.');
    result = await release({
      base: base.href, key, keyPath: join(homedir(), '.ai-cleaner-release', 'signing', 'rules-ed25519.pem'),
      remote: 'https://github.com/' + owner + '/' + repo + '.git',
      author: { name: account.login, email: account.id + '+' + account.login + '@users.noreply.github.com' },
      catalogPath: args[0] ? resolve(args[0]) : undefined,
    });
  }
  console.log('HTTPS verified revision ' + result.revision + ', expires ' + new Date(result.expiresAt * 1000).toISOString());
}

if (process.argv[1] && pathToFileURL(resolve(process.argv[1])).href === import.meta.url) {
  try { await main(); }
  catch (error) {
    console.error(error.message);
    process.exitCode = 1;
  }
}

