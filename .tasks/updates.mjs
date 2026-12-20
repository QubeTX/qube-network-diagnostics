// The latest *published stable release* is the only update channel. No auth or project
// information goes to GitHub. Host-managed plugins and source checkouts stay untouched.
import fs from 'node:fs';
import path from 'node:path';
import { createHash } from 'node:crypto';
import { execFileSync } from 'node:child_process';

const repo = 'RealEmmettS/shaughv-tasks';
const archive = 'shaughv-tasks.zip';
const stable = /^\d+\.\d+\.\d+$/;
const marker = (dir) => path.join(dir, 'skills', 'tasks-start', 'assets', 'board-version.json');
const sha = (bytes) => createHash('sha256').update(bytes).digest('hex');

export function versionOrder(a, b) {
  const left = a.split('.'), right = b.split('.');
  return left[0] - right[0] || left[1] - right[1] || left[2] - right[2];
}

async function latest() {
  const response = await fetch('https://api.github.com/repos/' + repo + '/releases/latest', {
    headers: { Accept: 'application/vnd.github+json', 'User-Agent': 'shaughv-tasks' },
    redirect: 'error', signal: AbortSignal.timeout(3000),
  });
  if (!response.ok) throw Error('GitHub HTTP ' + response.status);
  const release = await response.json();
  const version = release.tag_name?.match(/^v(\d+\.\d+\.\d+)$/)?.[1];
  if (!version || release.draft || release.prerelease) throw Error('Invalid release');
  const asset = release.assets.find((file) => file.name === archive);
  return { version, asset };
}

function complete(dir, version) {
  try {
    if (JSON.parse(fs.readFileSync(marker(dir), 'utf8')).pluginVersion !== version) return false;
    const root = path.join(dir, 'skills');
    return fs.statSync(path.join(root, 'tasks-start', 'assets', 'setup.mjs')).isFile() &&
      ['boards', 'create', 'management', 'memory', 'remove', 'start', 'update'].every((name) =>
        fs.statSync(path.join(root, 'tasks-' + name, 'SKILL.md')).isFile());
  } catch { return false; }
}

async function download(cache, version, asset) {
  if (!/^sha256:[a-f0-9]{64}$/.test(asset?.digest) || !(asset.size > 0 && asset.size <= 32 * 1024 * 1024))
    throw Error('Missing release checksum or invalid size');
  const url = 'https://github.com/' + repo + '/releases/download/v' + version + '/' + archive;
  // Allow a slow connection that is making progress, but fall back promptly on a stall.
  const stalled = new AbortController();
  const signal = AbortSignal.any([stalled.signal, AbortSignal.timeout(300000)]);
  const timer = setTimeout(() => stalled.abort(), 15000);
  const chunks = [];
  let length = 0;
  try {
    const response = await fetch(url, { signal });
    if (!response.ok) throw Error('Download HTTP ' + response.status);
    for await (const chunk of response.body) {
      timer.refresh();
      length += chunk.length;
      if (length > asset.size) throw Error('Unexpected release size');
      chunks.push(chunk);
    }
  } finally {
    clearTimeout(timer);
  }
  const bytes = Buffer.concat(chunks);
  if (bytes.length !== asset.size || 'sha256:' + sha(bytes) !== asset.digest)
    throw Error('Release checksum mismatch');

  fs.mkdirSync(cache, { recursive: true, mode: 0o700 });
  const temp = fs.mkdtempSync(path.join(cache, 'incoming-'));
  const destination = path.join(cache, version);
  try {
    fs.writeFileSync(path.join(temp, archive), bytes);
    const options = { cwd: temp, timeout: 15000, windowsHide: true, stdio: 'pipe' };
    // GitHub release ZIPs contain a flat root. Extract only the authoritative skills.
    if (process.platform === 'linux') execFileSync('unzip', ['-q', archive, 'skills/*'], options);
    else execFileSync('tar', ['-xf', archive, 'skills'], options);
    fs.unlinkSync(path.join(temp, archive));
    if (!complete(temp, version)) throw Error('Incomplete or mismatched release');
    // A second worktree may have finished first.
    try { fs.renameSync(temp, destination); }
    catch (error) {
      if (!complete(destination, version)) throw error;
      // Accept a concurrent install only if it is identical to the verified release.
      for (const file of fs.readdirSync(temp, { recursive: true })) {
        const src = path.join(temp, file);
        if (fs.statSync(src).isFile() && !fs.readFileSync(src).equals(fs.readFileSync(path.join(destination, file))))
          throw Error('Conflicting cached release');
      }
    }
  } finally {
    fs.rmSync(temp, { recursive: true, force: true });
  }
}

// Keep a verified local installation for offline starts and for hosts with an older
// marketplace snapshot. Never pick code from an arbitrary version directory.
export async function resolveUpdate(board, source, installed, offline) {
  const cache = path.join(board, '.releases');
  if (!stable.test(source)) throw Error('Invalid installed skill version');
  if (!stable.test(installed)) installed = undefined;
  let version = source;
  let status = 'offline';
  let reason;
  if (installed && stable.test(installed) && versionOrder(installed, source) > 0 &&
      complete(path.join(cache, installed), installed)) version = installed;
  if (!offline) {
    try {
      const release = await latest();
      status = 'current';
      if (versionOrder(release.version, version) > 0 &&
          (!installed || versionOrder(release.version, installed) >= 0)) {
        await download(cache, release.version, release.asset);
        version = release.version;
        status = 'installed';
      }
    } catch (error) {
      status = 'unavailable';
      reason = error.message.split('\n')[0].slice(0, 140);
    }
  }
  const update = { status, ...(reason && { reason }) };
  if (version !== source || (version === installed && complete(path.join(cache, version), version))) {
    const root = path.join(cache, version);
    update.skills = path.join(root, 'skills');
    return { setup: path.join(path.dirname(marker(root)), 'setup.mjs'), update };
  }
  // A tracked checkout can be newer than its host plugin even before the first
  // download. Its project launcher remains usable offline.
  if (installed && versionOrder(installed, source) > 0 && fs.existsSync(path.join(board, 'setup.mjs')))
    return { setup: path.join(board, 'setup.mjs'), update };
  return { update };
}
