#!/usr/bin/env node
// board-server.mjs — zero-dependency live server for the SHAUGHV task board.
//
// Ships inside `.tasks/` (copied there by /tasks-start). Uses ONLY Node built-ins —
// no npm install, no build step. Serves dashboard.html on localhost, reads/writes
// TASKS.md and memory files server-side, and live-syncs the browser via SSE.
//
// Subcommands:
//   node .tasks/board-server.mjs serve [--open] [--port N]   start in foreground
//   node .tasks/board-server.mjs ensure [--open]             start detached if not already running
//   node .tasks/board-server.mjs hook <EVENT>                ensure + print a board-maintenance nudge
//   node .tasks/board-server.mjs stop                        stop a running server
//   node .tasks/board-server.mjs status                      print running state (json)
//
// Paths resolve from THIS file's directory (the `.tasks/` folder), so it works no
// matter what cwd node is invoked from (e.g. a hook fired from the repo root).

import './board-records.js';
import { archivedOnOpen, archiveCompletion, importCompleted, listArchive, readArchive } from './board-archive.mjs';
import http from 'node:http';
import https from 'node:https';
import fs from 'node:fs';
import fsp from 'node:fs/promises';
import path from 'node:path';
import { once } from 'node:events';
import os from 'node:os';
import crypto from 'node:crypto';
import { spawn } from 'node:child_process';
import { fileURLToPath } from 'node:url';

import { primaryProject, localActivity, sessionInfo } from './board-project.mjs';

const BUNDLE_DIR = path.dirname(fileURLToPath(import.meta.url));
const CHECKOUT = path.dirname(BUNDLE_DIR);
const TASKS_DIR = path.basename(BUNDLE_DIR) === '.tasks'
  ? path.join(primaryProject(CHECKOUT), '.tasks') : BUNDLE_DIR;
if (BUNDLE_DIR !== TASKS_DIR && !fs.existsSync(path.join(TASKS_DIR,'TASKS.md'))) {
  console.error('Shared task board unavailable. Run setup in this checkout to reconnect.');
  process.exit(1);
}
const TASKS_MD = path.join(TASKS_DIR, 'TASKS.md');
const MILESTONES_MD = path.join(TASKS_DIR, 'MILESTONES.md');
const CLAUDE_MD = path.join(TASKS_DIR, 'CLAUDE.md');
const MEMORY_DIR = path.join(TASKS_DIR, 'memory');
const TASK_DETAIL_DIR = path.join(TASKS_DIR, 'tasks'); // per-task detail files: tasks/<id>.md
const TASK_DETAIL_TOMBSTONE_DIR = path.join(TASKS_DIR, '.task-detail-tombstones');
const MILESTONE_DETAIL_DIR = path.join(TASKS_DIR, 'milestones'); // per-milestone detail files: milestones/<id>.md
const SECURE_DIR_NAME = 'secure'; // .tasks/secure — never served, never watched (secrets; see tasks-memory)
const CONFIG_FILE = path.join(TASKS_DIR, 'config.json'); // setup-owned; served read-only at /api/config
const BOARD_CONFIG_JS = path.join(TASKS_DIR, 'board-config.js'); // derived project title; works over http + file://
const DASHBOARD = path.join(TASKS_DIR, 'dashboard.html');
const STATE_FILE = path.join(TASKS_DIR, '.board-server.json');     // {port, pid, startedAt} — written by the server
const NUDGE_FILE = path.join(TASKS_DIR, '.board-nudge.json');      // {<event>: epochMs} — written by hook, separate to avoid contention
const LOG_FILE = path.join(TASKS_DIR, '.board-server.log');

const DEFAULT_PORT = 4317;
const PING_TOKEN = 'shaughv-task-board';
const NUDGE_COOLDOWN_MS = 30_000; // de-dupe bursty events (e.g. parallel subagent fan-out)

// --- tiered dependency system (see references/board-server.md "Tiered dependencies") ---
const VENDOR_DIR = path.join(TASKS_DIR, 'vendor');                       // provisioned offline assets, served at /vendor/*
const NODE_MODULES_DIR = path.join(TASKS_DIR, 'node_modules');           // transient: npm stage installs here, then we prune
const PACKAGE_JSON = path.join(TASKS_DIR, 'package.json');
const PACKAGE_LOCK = path.join(TASKS_DIR, 'package-lock.json');
const MANIFEST_FILE = path.join(TASKS_DIR, '.install-manifest.json');    // exhaustive record of what install did — read by /tasks-remove

const FONT_NOTE = 'Makira titles, Geist interface text, and Geist Mono metadata are bundled for offline use.';
// These directories were owned by the pre-1.1.1 installer. They are no longer runtime inputs,
// so a newer install removes them from the system-owned .tasks/vendor cache before provisioning.
const RETIRED_VENDOR_DIRS = ['fonts/ibm-plex-mono', 'fonts/unbounded', 'fonts/gail-rock'];

// Every vendored asset, keyed by its path relative to vendor/. Each declares the sources it
// can come from, in tier order: `npm` (full) → `cdn` (vendor) → shipped plugin copy (shipped).
// `sha256` is verified on every fetched/copied byte (integrity + version-pin). The pins are
// byte-exact to the files shipped under skills/tasks-start/assets/vendor/ and, where declared,
// to the CDN/npm artefacts they mirror.
const PINNED = {
  'shaughv-loader.js': {
    sha256: '9388d150e46af0bc34711bf3f03f39ff35f35d0163281ffb1b8fbc67113fdded',
    cdn: 'https://cdn.shaughv.com/js/shaughv-loader.js',
  },
  'fonts/makira/Makira-Light.woff2': {
    sha256: 'e5f82f4f4e8c7fe8fa982487dc5003bc55d87d34e4fbc05e4748555c3f0c2570',
    cdn: 'https://cdn.shaughv.com/fonts/makira/woff2/Makira-Light.woff2',
  },
  'anime.min.js': {
    sha256: 'b5ce1be3c3f530f192e0f2571d1942846096d66119cbada34bfdc912c4873f35',
    npm: { pkg: 'animejs', version: '3.2.2', file: path.join('animejs', 'lib', 'anime.min.js') },
    cdn: 'https://cdn.jsdelivr.net/npm/animejs@3.2.2/lib/anime.min.js',
  },
  'animated-brand-mark.js': {
    sha256: '5a26d999e3859459b90d0d1d172d8216b1891a7acf1fc4c568ace1f533be1721',
    cdn: 'https://cdn.shaughv.com/js/animated-brand-mark.js',
  },
  'fonts/makira/Makira-Regular.woff2': {
    sha256: 'ddc9e90daf8f3891e9deb2b37cf9010d644348fb04beb4c2ccb94080a5d7b10c',
    cdn: 'https://cdn.shaughv.com/fonts/makira/woff2/Makira-Regular-ddc9e90daf8f.woff2',
  },
  'fonts/makira/Makira-Medium.woff2': {
    sha256: 'da5b76677f36136c9a29ba0657bf410e69a9e1afadce7ea1311d2b2ec7de3198',
    cdn: 'https://cdn.shaughv.com/fonts/makira/woff2/Makira-Medium-da5b76677f36.woff2',
  },
  'fonts/makira/Makira-SemiBold.woff2': {
    sha256: '2c6dd3129c4f94ec8948af3bfbbd4f0108c31d3357ebf85c3174c43a655c2987',
    cdn: 'https://cdn.shaughv.com/fonts/makira/woff2/Makira-SemiBold-2c6dd3129c4f.woff2',
  },
  'fonts/makira/Makira-Bold.woff2': {
    sha256: 'bd6f8f7a42d18f48408f12aa347d2a7cab1d88f2949015a0c3ea4182751c17c1',
    cdn: 'https://cdn.shaughv.com/fonts/makira/woff2/Makira-Bold-bd6f8f7a42d1.woff2',
  },
  'fonts/geist/Geist-Variable.woff2': {
    sha256: '5c5588027e59e74e205b9d6c7fd877b261091cee367f6bb3a8d505da14cae512',
    cdn: 'https://cdn.shaughv.com/fonts/geist/variable/Geist-Variable.woff2',
  },
  'fonts/geist/OFL.txt': {
    sha256: 'c683bfbcc7e087f5d37a54ef628f10387c451a83ddc459b151403a164ac46c90',
    cdn: 'https://cdn.shaughv.com/fonts/geist/OFL.txt',
  },
  'fonts/geist/LICENSE.txt': {
    sha256: 'd857769f7100c5a71b51f8a9fcfab60638649ac9f5b89200d1a46be1795343b3',
    cdn: 'https://cdn.shaughv.com/fonts/geist/LICENSE.txt',
  },
  'fonts/geist-mono/GeistMono-Variable.woff2': {
    sha256: 'cf5bf55f69e043b1ecf04b0719119b7298e94add67ebcaa709a925b945b46b25',
    cdn: 'https://cdn.shaughv.com/fonts/geist-mono/variable/GeistMono-Variable.woff2',
  },
  'fonts/geist-mono/OFL.txt': {
    sha256: 'c683bfbcc7e087f5d37a54ef628f10387c451a83ddc459b151403a164ac46c90',
    cdn: 'https://cdn.shaughv.com/fonts/geist-mono/OFL.txt',
  },
  'fonts/geist-mono/LICENSE.txt': {
    sha256: 'e8bb648d25559bba6170ac9519602991c90b08aab6ec4bda3566f8d81b2168cb',
    cdn: 'https://cdn.shaughv.com/fonts/geist-mono/LICENSE.txt',
  },
  'brand/shaughv/components.css': {
    sha256: '0a014865c0ead102d9f8c243e4e607985325e54afb847cda130509e484661395',
    cdn: 'https://cdn.shaughv.com/brand/shaughv/components.css',
  },
  'brand/shaughv/favicons/SHAUGHV-Favicon-Dark.svg': {
    sha256: 'da9406c8ddb8430cf13d031f1e49f9ca81db66794d5c893047158878a107d517',
    cdn: 'https://cdn.shaughv.com/brand/shaughv/favicons/SHAUGHV-Favicon-Dark.svg',
  },
  'brand/shaughv/favicons/SHAUGHV-Favicon-Light.svg': {
    sha256: '38daa7f62cd50f000a79f89fbd39a71d6952bc95bb12d9e17c7c9e1bb3edf278',
    cdn: 'https://cdn.shaughv.com/brand/shaughv/favicons/SHAUGHV-Favicon-Light.svg',
  },
  'brand/shaughv/logos/footer-wordmark-3a434d1a6202.svg': {
    sha256: '3a434d1a620237aa3c2176e8872cce60edf87183e68799cacdc8e89d40f58846',
    cdn: 'https://cdn.shaughv.com/brand/shaughv/logos/footer-wordmark-3a434d1a6202.svg',
  },
  'brand/crests/Shaughnessy-Crest-Footer.svg': {
    sha256: '0f79a4229e82d9a0ae1906809adbfe3927692d76e680a2f6b479b93352dff1bf',
    cdn: 'https://cdn.shaughv.com/brand/crests/Shaughnessy-Crest-Footer.svg',
  },
  'js/shaughv-cursor.js': {
    sha256: '6a2a824471355378d7dd03d63fc7ff0ec9c26369b072caae44349f16b99a11a8',
    cdn: 'https://cdn.shaughv.com/js/shaughv-cursor.js?v=2026-10-21.4',
  },
  'js/shaughv-dropdown.js': {
    sha256: 'c127cc9b2246593cdcf4dfce07167c7d7d2ab08a601f82d989b13bbbab7c0b4d',
    cdn: 'https://cdn.shaughv.com/js/shaughv-dropdown.js?v=2026-10-21.2',
  },
};

const STATIC_MIME = {
  '.js': 'text/javascript; charset=utf-8',
  '.mjs': 'text/javascript; charset=utf-8',
  '.css': 'text/css; charset=utf-8',
  '.woff2': 'font/woff2',
  '.woff': 'font/woff',
  '.svg': 'image/svg+xml',
  '.json': 'application/json; charset=utf-8',
  '.map': 'application/json; charset=utf-8',
};

// ---------------------------------------------------------------------------
// small helpers
// ---------------------------------------------------------------------------

function readJsonSafe(file) {
  try { return JSON.parse(fs.readFileSync(file, 'utf8')); } catch { return null; }
}

function writeJsonSafe(file, obj) {
  try { fs.writeFileSync(file, JSON.stringify(obj, null, 2)); } catch { /* ignore */ }
}

async function fileMtimeMs(file) {
  try { return Math.floor((await fsp.stat(file)).mtimeMs); } catch { return 0; }
}

async function readOptionalUtf8(file) {
  try {
    return await fsp.readFile(file, 'utf8');
  } catch (error) {
    if (error && error.code === 'ENOENT') return '';
    throw error;
  }
}

async function unlinkOptional(file) {
  try {
    await fsp.unlink(file);
  } catch (error) {
    if (!error || error.code !== 'ENOENT') throw error;
  }
}

function taskStates(markdown) {
  const states = new Map();
  for (const line of markdown.split(/\r?\n/)) {
    const match = line.match(/^- \[([ xX])\]\s+.*#([0-9a-z]{2,8})\s*$/);
    if (match) states.set(match[2].toLowerCase(), match[1] === ' ' ? 'open' : 'checked');
  }
  return states;
}

function completionBlocker(board, id, detail) {
  const states = taskStates(board);
  const lines = board.split(/\r?\n/);
  const row = lines.findIndex(line => line.startsWith('- [') && line.trimEnd().endsWith('#' + id));
  if (row < 0) return 'Create the open task before completing it.';
  const needs = lines[row].match(/\(needs\s+([^)]+)\)/i)?.[1].match(/[0-9a-z]{2,}/gi) || [];
  if (needs.some(key => states.get(key.toLowerCase()) !== 'checked')) return 'Finish the prerequisites first.';
  for (const line of lines.slice(row + 1)) {
    if (/^(?:## |-[ \t])/.test(line)) break;
    if (/^\s+-\s+\[ \]/.test(line)) return 'Finish all open subtasks first.';
  }
  for (const part of globalThis.ShaughvTaskRecords.sections(detail)) {
    if (part.name.toLowerCase() !== 'verification') continue;
    const text = detail.slice(part.start, part.end);
    if (/^-\s+\[ \]/m.test(text)) return 'Success criteria remain open.';
    const waived = text.split(/\r?\n/).filter(line => /^-\s+\[~\]/.test(line));
    if (waived.some(line => !/\(waived\s+\d{4}-\d{2}-\d{2}\s+[—-]\s+[^:()]+:\s*[^()\s][^()]*\)\s*$/i.test(line))) return 'A waiver needs a dated decision, author and reason.';
  }
  return '';
}

function taskLineIsChecked(markdown, id) {
  return taskStates(markdown).get(id) === 'checked';
}

function pidAlive(pid) {
  if (!pid) return false;
  try { process.kill(pid, 0); return true; } catch (e) { return e.code === 'EPERM'; }
}

// The board's identity: which .tasks/ folder this server serves. Ports are shared machine-wide —
// after a restart, another repo's board may hold the port our state file remembers — so liveness
// alone is NEVER identity (see the tasks-boards skill). Realpath + case normalization keeps the
// comparison stable across symlinks and Windows casing.
function boardRoot() {
  try { return fs.realpathSync(TASKS_DIR); } catch { return TASKS_DIR; }
}
function sameRoot(a, b) {
  if (!a || !b) return false;
  const norm = (p) => (process.platform === 'win32' ? String(p).toLowerCase() : String(p));
  return norm(a) === norm(b);
}

function boardIdentity() {
  const root = boardRoot();
  const normalized = process.platform === 'win32' ? root.toLowerCase() : root;
  return {
    boardId: crypto.createHash('sha256').update(normalized).digest('hex').slice(0, 16),
    root,
    tasksPath: path.join(root, 'TASKS.md'),
  };
}

// Resolve "is OUR server already up?" — resolves with the state only when the responder on the
// recorded port is a shaughv board serving THIS .tasks/ folder. A matching token with a different
// root means another repo's board holds the port (our state file is stale): that is NOT ours, and
// callers start fresh on a free port. Legacy (pre-0.2.0) servers answer a bare token with no root;
// accept those only when the state file's pid is still alive (this repo's own older server).
function probeRunning() {
  const state = readJsonSafe(STATE_FILE);
  if (!state || !state.port) return Promise.resolve(null);
  return new Promise((resolve) => {
    const req = http.get(
      { host: '127.0.0.1', port: state.port, path: '/api/ping', timeout: 800 },
      (res) => {
        let body = '';
        res.on('data', (c) => (body += c));
        res.on('end', () => {
          const text = body.trim();
          if (text === PING_TOKEN) return resolve(pidAlive(state.pid) ? state : null); // legacy
          try {
            const info = JSON.parse(text);
            if (info && info.ok === PING_TOKEN && sameRoot(info.root, boardRoot())) {
              return resolve({ ...state, root: info.root });
            }
          } catch { /* not a board */ }
          resolve(null); // foreign board or non-board on our remembered port
        });
      }
    );
    req.on('error', () => resolve(null));
    req.on('timeout', () => { req.destroy(); resolve(null); });
  });
}

function openInBrowser(url) {
  try {
    const platform = process.platform;
    const launch = (cmd, args) => {
      const child = spawn(cmd, args, { detached: true, stdio: 'ignore' });
      child.on('error', () => {}); // Headless sessions still get a verified local URL.
      child.unref();
    };
    if (platform === 'win32') {
      // `start` is a cmd builtin; the empty "" is the window title arg.
      launch('cmd', ['/c', 'start', '', url]);
    } else if (platform === 'darwin') {
      launch('open', [url]);
    } else {
      launch('xdg-open', [url]);
    }
    return true;
  } catch {
    return false;
  }
}

// Path guard for the memory API: only allow CLAUDE.md or *.md files under memory/.
// Rejects traversal (`../`), absolute / Windows-drive paths, null bytes, non-.md files,
// and symlinks whose real parent escapes the .tasks/ tree.
function resolveMemoryPath(relPath) {
  if (!relPath || relPath.includes('\0')) return null;
  const resolved = path.resolve(TASKS_DIR, relPath);
  if (!resolved.toLowerCase().endsWith('.md')) return null;
  const isClaude = resolved === CLAUDE_MD;
  const inMemory = resolved === MEMORY_DIR || resolved.startsWith(MEMORY_DIR + path.sep);
  if (!isClaude && !inMemory) return null;
  try {
    const realRoot = fs.realpathSync(TASKS_DIR);
    const realParent = fs.realpathSync(path.dirname(resolved)); // throws if parent missing — fine on first write
    if (realParent !== realRoot && !realParent.startsWith(realRoot + path.sep)) return null;
  } catch { /* parent doesn't exist yet — path is already lexically constrained above */ }
  return resolved;
}

// ---------------------------------------------------------------------------
// serve
// ---------------------------------------------------------------------------

async function serve({ open = false, port: requested } = {}) {
  importCompleted(TASKS_DIR);
  let port = requested || DEFAULT_PORT;
  const sseClients = new Set();
  const lastSelfWrite = new Map(); // kind → {at, revision}; suppress only its watcher echo
  const watcherDebounce = new Map();
  const taskDetailWrites = new Map(); // target → serialized compare-and-write promise
  let tasksWriteTail = Promise.resolve(); // serialize TASKS.md compare-and-write operations

  function detailRevision(content) {
    return crypto.createHash('sha256').update(content, 'utf8').digest('hex');
  }

  function withTaskDetailWriteLock(target, work) {
    const previous = taskDetailWrites.get(target) || Promise.resolve();
    const run = previous.catch(() => {}).then(work);
    taskDetailWrites.set(target, run);
    run.finally(() => {
      if (taskDetailWrites.get(target) === run) taskDetailWrites.delete(target);
    }).catch(() => {});
    return run;
  }

  function withTasksWriteLock(work) {
    const run = tasksWriteTail.then(work, work);
    tasksWriteTail = run.catch(() => {});
    return run;
  }

  function broadcast(kind, writer = '') {
    const payload = `event: change\ndata: ${JSON.stringify({
      kind, at: Date.now(), boardId: boardIdentity().boardId, writer,
    })}\n\n`;
    for (const res of sseClients) { try { res.write(payload); } catch { /* dropped */ } }
  }

  // A browser write must notify every *other* tab immediately. fs.watch echoes are suppressed
  // for this kind only; the writing tab already has the state, while sibling tabs need the SSE.
  function markSelfWrite(kind, writer = '', revision = 0) {
    lastSelfWrite.set(kind, { at: Date.now(), revision: Number(revision) || 0 });
    clearTimeout(watcherDebounce.get(kind));
    watcherDebounce.delete(kind);
    broadcast(kind, writer);
  }

  function send(res, status, type, body, extra = {}) {
    res.writeHead(status, {
      'Content-Type': type,
      'Cache-Control': 'no-store',
      'X-Board-Id': boardIdentity().boardId,
      ...extra,
    });
    res.end(body);
  }

  async function documentRoute(req, res, target, kind, boardIndex = false) {
    const revisionHeader = boardIndex ? 'X-Board-Revision' : 'X-Detail-Revision';
    const content = async () => {
      try { return await fsp.readFile(target, 'utf8'); }
      catch (e) { if (e.code === 'ENOENT') return boardIndex ? '# Milestones\n' : ''; throw e; }
    };
    const headers = async body => ({ [revisionHeader]: detailRevision(body), 'X-Board-Mtime': String(await fileMtimeMs(target)) });
    if (req.method === 'GET') {
      const current = await content();
      return send(res, 200, 'text/markdown; charset=utf-8', current, await headers(current));
    }
    const body = req.method === 'DELETE' ? '' : await readBody(req);
    const mutate = async () => {
      const current = await content();
      const previous = await headers(current);
      const base = req.headers['x-base-revision'];
      if ((base && base !== previous[revisionHeader]) ||
          (!base && req.headers['x-base-mtime'] !== undefined && req.headers['x-base-mtime'] !== previous['X-Board-Mtime'])) {
        return send(res, 409, 'text/markdown; charset=utf-8', current, previous);
      }
      if (boardIndex) {
        const before = taskStates(current);
        const newlyDone = new Set([...taskStates(body)].filter(([id, state]) =>
          state === 'checked' && before.get(id) !== 'checked').map(([id]) => id));
        if (newlyDone.size) {
          const tasks = await readOptionalUtf8(TASKS_MD);
          const openChild = tasks.split(/\r?\n/).some(line => /^- \[ \]/.test(line) &&
            newlyDone.has(line.match(/\(ms\s+#?([a-z0-9]+)\)/i)?.[1].toLowerCase()));
          if (openChild) return send(res, 422, 'application/json', JSON.stringify({ error: 'Finish the open tasks in this milestone first.' }));
        }
      }
      if (req.method === 'DELETE') await unlinkOptional(target);
      else writeFileAtomic(target, Buffer.from(body));
      const updated = await headers(body);
      markSelfWrite(kind, String(req.headers['x-board-client'] || ''), kind==='milestones' && !boardIndex
        ? await fileMtimeMs(MILESTONES_MD) : updated['X-Board-Mtime']);
      return send(res, 200, 'application/json', JSON.stringify({ ok: true, revision: updated[revisionHeader] }), updated);
    };
    return withTaskDetailWriteLock(target, () => boardIndex ? withTasksWriteLock(mutate) : mutate());
  }

  async function readBody(req) {
    const chunks = [];
    for await (const c of req) chunks.push(c);
    return Buffer.concat(chunks).toString('utf8');
  }

  async function listMemory() {
    const out = { claudeMd: fs.existsSync(CLAUDE_MD), files: [], dirs: {} };
    if (fs.existsSync(MEMORY_DIR)) {
      for (const entry of await fsp.readdir(MEMORY_DIR, { withFileTypes: true })) {
        if (entry.isFile() && entry.name.endsWith('.md')) {
          out.files.push(entry.name);
        } else if (entry.isDirectory()) {
          const sub = (await fsp.readdir(path.join(MEMORY_DIR, entry.name)))
            .filter((n) => n.endsWith('.md'));
          out.dirs[entry.name] = sub;
        }
      }
    }
    return out;
  }

  const activity = localActivity(TASKS_DIR, broadcast, writeFileAtomic);
  let snapshots=new Map();
  async function highlights() {
    const files=await fsp.readdir(TASK_DETAIL_DIR,{withFileTypes:true}).catch(()=>[]);
    const records=[];
    for (const item of files) {
      if (!item.isFile() || !/^[0-9a-z]{2,8}\.md$/.test(item.name)) continue;
      const file=path.join(TASK_DETAIL_DIR,item.name);
      records.push({file,id:item.name.slice(0,-3),mtime:await fileMtimeMs(file)});
    }
    const latest=records.sort((a,b)=>b.mtime-a.mtime).slice(0,30);
    const next=new Map(), checks={}, updates=[];
    await Promise.all(latest.map(async ({id,file,mtime})=>{
      const prior=snapshots.get(id);
      const record=prior && prior.mtime===mtime ? prior :
        {mtime,...globalThis.ShaughvTaskRecords.compact(await readOptionalUtf8(file))};
      next.set(id,record);
      if(record.checks) checks[id]={total:record.checks,open:record.open};
      updates.push(...record.updates.map(e=>({...e,id})));
    }));
    snapshots=next;
    return {recent:updates.sort((a,b)=>b.at-a.at).slice(0,16),checks};
  }

  const server = http.createServer(async (req, res) => {
    try {
      const url = new URL(req.url, `http://127.0.0.1:${port}`);
      const pathname = url.pathname;
      const identity = boardIdentity();

      // A current dashboard names the board it expects on every mutation. If a long-lived
      // localhost tab's port was inherited by another board, fail closed instead of writing
      // into that other repo. Older dashboards omit the header and remain compatible.
      const expectedBoardId = String(req.headers['x-expected-board-id'] || '');
      if (req.method !== 'GET' && req.method !== 'HEAD'
          && expectedBoardId && expectedBoardId !== identity.boardId) {
        return send(res, 409, 'application/json', JSON.stringify({
          error: 'board identity mismatch', expectedBoardId, actualBoardId: identity.boardId,
        }));
      }

      if (['/api/project','/api/activity','/api/notice','/api/archive'].includes(pathname)) {
        if (expectedBoardId !== identity.boardId || req.headers.host !== '127.0.0.1:' + port)
          return send(res,403,'text/plain','Verify the local board first.');
        const reply = value => send(res,200,'application/json',JSON.stringify(value));
        if (pathname === '/api/archive') {
          if (req.method !== 'GET') return send(res,405,'text/plain','Read only');
          if (url.searchParams.has('hidden')) return reply(await archivedOnOpen(TASKS_DIR));
          const file = url.searchParams.get('file');
          return reply(file ? await readArchive(TASKS_DIR, file) : listArchive(TASKS_DIR));
        }
        if (req.method==='GET' && pathname==='/api/project') {
          const [project,notes]=await Promise.all([activity.get(),highlights()]);
          return reply({...project,...notes});
        }
        if (req.method!=='POST') return send(res,405,'text/plain','Unsupported method');
        const input=JSON.parse(await readBody(req));
        if (pathname==='/api/notice') return reply(await activity.notice(input));
        return reply(activity.update(input));
      }

      if (pathname === '/api/ping') {
        // Identity, not just liveness: multiple boards can share one machine, and a port can be
        // inherited by another repo's board. Clients must match `root` before trusting this server.
        return send(res, 200, 'application/json', JSON.stringify({
          ok: PING_TOKEN, ...identity, pid: process.pid, port, home: activity.home, autoOpen: activity.autoOpen, viewers: sseClients.size,
        }));
      }

      if (pathname === '/' || pathname === '/index.html' || pathname === '/dashboard.html') {
        const html = await fsp.readFile(DASHBOARD, 'utf8').catch(() => '<h1>dashboard.html missing</h1>');
        return send(res, 200, 'text/html; charset=utf-8', html);
      }

      if (['/board-records.js','/workspace.js'].includes(pathname) && req.method === 'GET') {
        return send(res, 200, 'text/javascript; charset=utf-8', await fsp.readFile(path.join(TASKS_DIR, pathname.slice(1))));
      }
      if (pathname === '/dashboard.css' && req.method === 'GET') {
        const css = await fsp.readFile(path.join(TASKS_DIR, 'dashboard.css'), 'utf8');
        return send(res, 200, 'text/css; charset=utf-8', css, { 'Cache-Control': 'no-store' });
      }

      if (pathname === '/board-config.js' && req.method === 'GET') {
        const body = await fsp.readFile(BOARD_CONFIG_JS, 'utf8').catch(
          () => 'window.SHAUGHV_TASKS_BOARD = {};\n'
        );
        return send(res, 200, 'application/javascript; charset=utf-8', body, {
          'Cache-Control': 'no-store',
        });
      }

      if (pathname === '/api/tasks') {
        if (req.method === 'GET') {
          const durable = await readOptionalUtf8(TASKS_MD);
          const md = durable || '# Tasks\n';
          const mtime = await fileMtimeMs(TASKS_MD);
          return send(res, 200, 'text/markdown; charset=utf-8', md, {
            'X-Board-Mtime': String(mtime),
            'X-Board-Revision': detailRevision(md),
          });
        }
        if (req.method === 'POST') {
          const body = await readBody(req);
          const completionId = String(req.headers['x-completion-task-id'] || '').toLowerCase();
          const completionRevision = String(req.headers['x-completion-detail-revision'] || '');
          const deletionId = String(req.headers['x-delete-task-id'] || '').toLowerCase();
          if (!!completionId !== !!completionRevision
              || (completionId && !/^[0-9a-z]{2,8}$/.test(completionId))
              || (deletionId && !/^[0-9a-z]{2,8}$/.test(deletionId))
              || (completionId && deletionId)) {
            return send(res, 400, 'application/json', JSON.stringify({
              error: 'invalid guarded task transition',
            }));
          }

          const writeTasks = async () => {
            // Content-hash CAS is authoritative for current clients; mtime remains a backward-
            // compatible fallback. TASKS writes are serialized so two same-base requests cannot
            // both pass their comparison, even on filesystems with coarse timestamp resolution.
            const durable = await readOptionalUtf8(TASKS_MD);
            const latest = durable || '# Tasks\n';
            const currentMtime = await fileMtimeMs(TASKS_MD);
            const currentBoardRevision = detailRevision(latest);
            const baseBoardRevision = String(req.headers['x-base-board-revision'] || '');
            const baseMtime = req.headers['x-base-mtime'];
            const stale = baseBoardRevision
              ? baseBoardRevision !== currentBoardRevision
              : baseMtime !== undefined && baseMtime !== ''
                && String(currentMtime) !== String(baseMtime);
            if (stale) {
              return send(res, 409, 'text/markdown; charset=utf-8', latest, {
                'X-Board-Mtime': String(currentMtime),
                'X-Board-Revision': currentBoardRevision,
              });
            }
            if ((completionId || deletionId) && !baseBoardRevision) {
              return send(res, 428, 'application/json', JSON.stringify({
                error: 'guarded task transition requires a board content revision',
              }), {
                'X-Board-Mtime': String(currentMtime),
                'X-Board-Revision': currentBoardRevision,
              });
            }

            const currentStates = taskStates(latest);
            const nextStates = taskStates(body);
            const activeRows = text => {
              const stage = globalThis.ShaughvTaskRecords.sections(text).find(s => s.name.replace(/^\*\*|\*\*$/g, '').toLowerCase() === 'active');
              return stage ? text.slice(stage.start, stage.end).split(/\r?\n/).filter(line => /^- \[ \]/.test(line)) : [];
            };
            const priorActive = taskStates(activeRows(latest).join('\n'));
            for (const line of activeRows(body)) {
              const id = line.match(/#([a-z0-9]{2,8})\s*$/)?.[1];
              const needs = line.match(/\(needs\s+([^)]+)\)/i)?.[1].match(/[0-9a-z]{2,}/gi) || [];
              if (id && !priorActive.has(id) && needs.some(key => nextStates.get(key.toLowerCase()) !== 'checked')) {
                return send(res, 422, 'application/json', JSON.stringify({error:'Finish prerequisites before moving into Active.'}));
              }
            }
            const newlyChecked = [...nextStates.entries()]
              .filter(([id, state]) => state === 'checked' && currentStates.get(id) !== 'checked')
              .map(([id]) => id);
            const removedIds = [...currentStates.keys()].filter(id => !nextStates.has(id));
            if (newlyChecked.length) {
              if (!completionId) {
                return send(res, 428, 'application/json', JSON.stringify({
                  error: 'new task completion requires a detail revision',
                  taskIds: newlyChecked,
                }));
              }
              if (newlyChecked.length !== 1 || newlyChecked[0] !== completionId) {
                return send(res, 400, 'application/json', JSON.stringify({
                  error: 'completion precondition does not match the checked transition',
                  taskIds: newlyChecked,
                }));
              }
            } else if (completionId) {
              return send(res, 400, 'application/json', JSON.stringify({
                error: 'completion precondition supplied without a new checked transition',
              }));
            }
            if (removedIds.length) {
              if (!deletionId) {
                return send(res, 428, 'application/json', JSON.stringify({
                  error: 'task removal requires a guarded delete transition',
                  taskIds: removedIds,
                }));
              }
              if (removedIds.length !== 1 || removedIds[0] !== deletionId) {
                return send(res, 400, 'application/json', JSON.stringify({
                  error: 'delete precondition does not match the removed task',
                  taskIds: removedIds,
                }));
              }
            } else if (deletionId) {
              return send(res, 400, 'application/json', JSON.stringify({
                error: 'delete precondition supplied without a removed task',
                taskId: deletionId,
              }));
            }

            // A completion write is coupled to the exact task-detail revision the dashboard
            // certified. The same per-task lock serializes browser detail writes with this
            // compare-and-board-write section: whichever request wins makes the other retry.
            let verifiedDetail;
            if (completionId) {
              const detailTarget = path.join(TASK_DETAIL_DIR, completionId + '.md');
              const currentDetail = await readOptionalUtf8(detailTarget);
              const currentRevision = detailRevision(currentDetail);
              if (currentRevision !== completionRevision) {
                return send(res, 412, 'application/json', JSON.stringify({
                  error: 'task detail changed before completion',
                  taskId: completionId,
                  actualRevision: currentRevision,
                }), { 'X-Detail-Revision': currentRevision });
              }
              verifiedDetail = currentDetail;
              const reason = completionBlocker(latest, completionId, currentDetail);
              if (reason) return send(res, 422, 'application/json', JSON.stringify({error:reason}));
            }

            // Guarded deletion first moves the detail out of its live id path. If the board
            // write fails, restore it; after a successful board write, cleanup can fail only
            // into the hidden tombstone directory, never into a future reused task id.
            let detailTombstone = null;
            let detailCleanupWarning = '';
            if (deletionId) {
              if (currentStates.get(deletionId) === 'checked') importCompleted(TASKS_DIR, deletionId);
              const detailTarget = path.join(TASK_DETAIL_DIR, deletionId + '.md');
              const tombstoneDir = TASK_DETAIL_TOMBSTONE_DIR;
              await fsp.mkdir(tombstoneDir, { recursive: true });
              detailTombstone = path.join(
                tombstoneDir,
                `${deletionId}-${Date.now()}-${crypto.randomBytes(4).toString('hex')}.md`
              );
              try {
                await fsp.rename(detailTarget, detailTombstone);
              } catch (error) {
                if (error && error.code === 'ENOENT') detailTombstone = null;
                else throw error;
              }
            }

            const tmp = TASKS_MD + '.tmp';
            let snapshot;
            try {
              await fsp.writeFile(tmp, body, 'utf8');
              if (completionId) snapshot = archiveCompletion(TASKS_DIR, completionId, body, verifiedDetail);
              await fsp.rename(tmp, TASKS_MD);
            } catch (error) {
              if (snapshot) await unlinkOptional(snapshot);
              await unlinkOptional(tmp).catch(() => {});
              if (detailTombstone) {
                try {
                  await fsp.rename(
                    detailTombstone,
                    path.join(TASK_DETAIL_DIR, deletionId + '.md')
                  );
                } catch (restoreError) {
                  error.detailRestoreError = restoreError.message;
                }
              }
              throw error;
            }

            if (detailTombstone) {
              try {
                await fsp.unlink(detailTombstone);
              } catch (error) {
                detailCleanupWarning = `detail tombstone retained: ${error.message}`;
              }
            }
            const mtime = await fileMtimeMs(TASKS_MD);
            const boardRevision = detailRevision(body);
            markSelfWrite('tasks', String(req.headers['x-board-client'] || ''), mtime);
            if (deletionId) {
              markSelfWrite('detail', String(req.headers['x-board-client'] || ''));
            }
            return send(res, 200, 'application/json', JSON.stringify({
              ok: true,
              mtime,
              detailCleanup: !detailCleanupWarning,
              ...(detailCleanupWarning ? { warning: detailCleanupWarning } : {}),
            }), {
              'X-Board-Mtime': String(mtime),
              'X-Board-Revision': boardRevision,
              ...(completionRevision ? { 'X-Detail-Revision': completionRevision } : {}),
            });
          };

          const guardedId = completionId || deletionId;
          if (guardedId) {
            const detailTarget = path.join(TASK_DETAIL_DIR, guardedId + '.md');
            return await withTaskDetailWriteLock(
              detailTarget,
              () => withTasksWriteLock(writeTasks)
            );
          }
          return await withTasksWriteLock(writeTasks);
        }
      }

      // MILESTONES.md — same byte-pipe + optimistic-concurrency semantics as /api/tasks.
      // GET serves the skeleton when the file doesn't exist yet; it's only created on first write.
      if (pathname === '/api/milestones' && ['GET','POST'].includes(req.method)) {
        return await documentRoute(req, res, MILESTONES_MD, 'milestones', true);
      }

      // Setup-owned config (git tracking, hooks target). Served verbatim, GET-only — the server
      // never parses, acts on, or writes it; /tasks-start owns it. secure/ has no route at all.
      if (pathname === '/api/config' && req.method === 'GET') {
        const body = await fsp.readFile(CONFIG_FILE, 'utf8').catch(() => '{}');
        return send(res, 200, 'application/json', body);
      }

      if (pathname === '/api/memory/tree' && req.method === 'GET') {
        return send(res, 200, 'application/json', JSON.stringify(await listMemory()));
      }

      if (pathname === '/api/memory/file') {
        const rel = url.searchParams.get('path') || '';
        const target = resolveMemoryPath(rel);
        if (!target) return send(res, 400, 'application/json', JSON.stringify({ error: 'bad path' }));
        if (['GET','POST'].includes(req.method)) return await documentRoute(req, res, target, 'memory');
      }

      // Per-task detail file (rich description + activity log): .tasks/tasks/<id>.md
      if (pathname === '/api/task') {
        const id = (url.searchParams.get('id') || '').toLowerCase();
        if (!/^[0-9a-z]{2,8}$/.test(id)) return send(res, 400, 'application/json', JSON.stringify({ error: 'bad id' }));
        const target = path.join(TASK_DETAIL_DIR, id + '.md');
        if (req.method === 'GET') {
          const content = await readOptionalUtf8(target);
          return send(res, 200, 'text/markdown; charset=utf-8', content, {
            'X-Detail-Revision': detailRevision(content),
          });
        }
        if (req.method === 'POST') {
          const body = await readBody(req);
          return await withTaskDetailWriteLock(
            target,
            () => withTasksWriteLock(async () => {
              const board = await readOptionalUtf8(TASKS_MD);
              const state = taskStates(board).get(id);
              if (!state) {
                return send(res, 409, 'application/json', JSON.stringify({
                  error: 'task no longer exists; stale detail write refused',
                  taskId: id,
                }));
              }
              if (state === 'checked') {
                return send(res, 423, 'application/json', JSON.stringify({
                  error: 'reopen the completed task before editing its detail',
                  taskId: id,
                }));
              }
              const current = await readOptionalUtf8(target);
              const currentRevision = detailRevision(current);
              const baseRevision = String(req.headers['x-base-revision'] || '');
              if (!baseRevision) {
                return send(res, 428, 'application/json', JSON.stringify({
                  error: 'task detail revision required',
                }), { 'X-Detail-Revision': currentRevision });
              }
              if (baseRevision !== currentRevision) {
                return send(res, 409, 'text/markdown; charset=utf-8', current, {
                  'X-Detail-Revision': currentRevision,
                });
              }
              await fsp.mkdir(TASK_DETAIL_DIR, { recursive: true });
              const tmp = target + '.tmp';
              await fsp.writeFile(tmp, body, 'utf8');
              await fsp.rename(tmp, target);
              const nextRevision = detailRevision(body);
              markSelfWrite('detail', String(req.headers['x-board-client'] || ''));
              return send(res, 200, 'application/json', JSON.stringify({
                ok: true, revision: nextRevision,
              }), { 'X-Detail-Revision': nextRevision });
            })
          );
        }
        if (req.method === 'DELETE') {
          // Direct cleanup is allowed only after TASKS.md no longer names the task. Current
          // dashboards use the guarded /api/tasks deletion transaction instead.
          return await withTaskDetailWriteLock(
            target,
            () => withTasksWriteLock(async () => {
              const board = await readOptionalUtf8(TASKS_MD);
              if (taskStates(board).has(id)) {
                return send(res, 409, 'application/json', JSON.stringify({
                  error: 'remove the task through guarded /api/tasks before deleting its detail',
                  taskId: id,
                }));
              }
              await unlinkOptional(target);
              markSelfWrite('detail', String(req.headers['x-board-client'] || ''));
              return send(res, 200, 'application/json', JSON.stringify({ ok: true }));
            })
          );
        }
      }

      // Per-milestone detail file (rich description + Completed archive + activity log):
      // .tasks/milestones/<id>.md. This older surface shares task-detail id validation, lazy
      // files, atomic replacement, revision checks and deletion. The id regex + fixed directory confine both detail routes inside
      // .tasks/; secure/ is structurally unreachable from here.
      if (pathname === '/api/milestone') {
        const id = (url.searchParams.get('id') || '').toLowerCase();
        if (!/^[0-9a-z]{2,8}$/.test(id)) return send(res, 400, 'application/json', JSON.stringify({ error: 'bad id' }));
        const target = path.join(MILESTONE_DETAIL_DIR, id + '.md');
        if (['GET','POST','DELETE'].includes(req.method)) return await documentRoute(req, res, target, 'milestones');
      }

      if (pathname === '/api/events' && req.method === 'GET') {
        res.writeHead(200, {
          'Content-Type': 'text/event-stream',
          'Cache-Control': 'no-cache',
          'X-Board-Id': identity.boardId,
          Connection: 'keep-alive',
        });
        res.write('retry: 2000\n\n');
        sseClients.add(res);
        const keepalive = setInterval(() => { try { res.write(': ping\n\n'); } catch { /* */ } }, 25_000);
        req.on('close', () => { clearInterval(keepalive); sseClients.delete(res); });
        return;
      }

      // A complete checkout never needs the network for display assets. When a file
      // is absent or corrupt, accept only the exact published bytes for that path.
      if ((req.method === 'GET' || req.method === 'HEAD') && pathname.startsWith('/vendor/')) {
        const rel = decodeURIComponent(pathname.slice('/vendor/'.length));
        if (!rel || rel.includes('\0')) return send(res, 400, 'text/plain', 'bad path');
        if (!Object.hasOwn(PINNED, rel)) return send(res, 404, 'text/plain', 'not found');
        const spec = PINNED[rel];
        const resolved = path.join(VENDOR_DIR, rel);
        let buf = await fsp.readFile(resolved).catch(() => null);
        if (!buf || sha256Buf(buf) !== spec.sha256) {
          buf = spec.cdn && await httpsGet(spec.cdn).catch(() => null);
          if (!buf || sha256Buf(buf) !== spec.sha256)
            return send(res, 503, 'text/plain', 'Asset unavailable. Run tasks-start to repair.');
        }
        const type = STATIC_MIME[path.extname(resolved).toLowerCase()] || 'application/octet-stream';
        res.writeHead(200, { 'Content-Type': type, 'Cache-Control': 'public, max-age=3600' });
        return res.end(req.method === 'HEAD' ? undefined : buf); // Buffer — binary-safe
      }

      return send(res, 404, 'text/plain', 'not found');
    } catch (err) {
      try { send(res, 500, 'text/plain', String(err && err.message || err)); } catch { /* */ }
    }
  });

  // Bind the real server directly. Another project can take a port between a probe and listen.
  for (let attempt = 0; ; attempt++) {
    try {
      server.listen(port, '127.0.0.1');
      await once(server, 'listening');
      break;
    } catch (error) {
      if (!['EADDRINUSE', 'EACCES'].includes(error.code) || attempt >= 49 || port >= 65535) throw error;
      port++;
    }
  }

  writeJsonSafe(STATE_FILE, { port, pid: process.pid, startedAt: new Date().toISOString(), root: boardRoot() });

  // Watch for external edits (e.g. an agent editing TASKS.md) and push to the browser.
  // Debounced; suppress the echo of our own POST writes.
  const onChange = (kind, revision = 0) => {
    let selfWrite = lastSelfWrite.get(kind);
    let observedRevision = Number(revision) || 0;
    if (!observedRevision && (kind === 'tasks' || kind === 'milestones') && !revision) {
      const target = kind === 'tasks' ? TASKS_MD : MILESTONES_MD;
      try { observedRevision = fs.statSync(target).mtimeMs; } catch { /* file may be between renames */ }
    }
    if (selfWrite && observedRevision && selfWrite.revision) {
      if (Math.floor(observedRevision) === Math.floor(selfWrite.revision)) {
        return; // this exact file revision was already broadcast manually
      }
      lastSelfWrite.delete(kind); // a genuinely newer external revision
      selfWrite = null;
    }
    if (selfWrite && Date.now() - selfWrite.at < 800) return; // immediate recursive-watch echo
    clearTimeout(watcherDebounce.get(kind));
    watcherDebounce.set(kind, setTimeout(() => {
      watcherDebounce.delete(kind);
      broadcast(kind);
    }, 150));
  };
  try { fs.watchFile(TASKS_MD, { interval: 600 }, (curr) => onChange('tasks', curr.mtimeMs)); } catch { /* */ }
  try { fs.watchFile(MILESTONES_MD, { interval: 600 }, (curr) => onChange('milestones', curr.mtimeMs)); } catch { /* */ }
  try { fs.watch(TASKS_DIR, { recursive: true }, (_e, name) => {
    if (!name) return onChange('memory');
    const n = String(name);
    // Ignore our own state files, anything the installer touches (vendor assets, the transient
    // npm scaffolding, the manifest, tmp files), the scoped .gitignore, and EVERYTHING under
    // secure/ — secrets must never surface over SSE, not even as write timing.
    if (n.startsWith('.board-') || n.startsWith('.install-manifest') ||
        n === 'package.json' || n === 'package-lock.json' || n.endsWith('.tmp') ||
        n === '.gitignore' ||
        n === '.task-detail-tombstones' || n.startsWith('.task-detail-tombstones' + path.sep) ||
        n === SECURE_DIR_NAME || n.startsWith(SECURE_DIR_NAME + path.sep) ||
        n === '.releases' || n.startsWith('.releases' + path.sep) ||
        n === 'vendor' || n.startsWith('vendor' + path.sep) ||
        n === 'node_modules' || n.startsWith('node_modules' + path.sep)) return;
    if (n === 'TASKS.md') return onChange('tasks');
    if (n === 'MILESTONES.md') return onChange('milestones');
    if (n === 'milestones' || n.startsWith('milestones' + path.sep)) return onChange('milestones','detail');
    if (n === 'tasks' || n.startsWith('tasks' + path.sep)) return onChange('detail');
    if (n === 'config.json' || n === 'board-config.js') return onChange('config');
    onChange('memory');
  }); } catch { /* recursive watch unsupported on some Linux — watchFile above still covers TASKS.md + MILESTONES.md */ }

  const url = `http://127.0.0.1:${port}/`;
  process.stdout.write(`SHAUGHV task board live at ${url}\n`);
  if (open) openInBrowser(url);

  const shutdown = () => { try { fs.unlinkSync(STATE_FILE); } catch { /* */ } process.exit(0); };
  process.on('SIGINT', shutdown);
  process.on('SIGTERM', shutdown);
  return url;
}

// ---------------------------------------------------------------------------
// ensure — start a detached server if one isn't already running
// ---------------------------------------------------------------------------

async function ensure({ open = false } = {}) {
  const running = await probeRunning() || await startDetached();
  const url = `http://127.0.0.1:${running.port}/`;
  if (open) openInBrowser(url);
  return url;
}

// Only one agent should spawn a server for the shared board during a cold start.
// The browser cooldown is separate so a background command never consumes an open request.
async function startDetached() {
  const dir = path.join(TASKS_DIR, SECURE_DIR_NAME);
  fs.mkdirSync(dir, { recursive: true });
  const lock = path.join(dir, '.starting');
  let owner = false;
  try {
    for (let i = 0; i < 40; i++) {
      if (!owner) {
        try {
          const prior = fs.statSync(lock, { throwIfNoEntry: false });
          if (prior && Date.now() - prior.mtimeMs > 12000) fs.rmSync(lock, { force: true });
          fs.writeFileSync(lock, '', { flag: 'wx', mode: 0o600 });
          owner = true;
        } catch (error) {
          if (error.code !== 'EEXIST') throw error;
        }
        const running = await probeRunning();
        if (running) return running;
        if (owner) spawnServer();
      }
      await new Promise(resolve => setTimeout(resolve, 100));
      const running = await probeRunning();
      if (running) return running;
    }
    throw new Error('Board startup did not pass the identity check. Inspect ' + LOG_FILE);
  } finally {
    if (owner) fs.rmSync(lock, { force: true });
  }
}

function spawnServer() {
  let out = 'ignore', err = 'ignore';
  try { const fd = fs.openSync(LOG_FILE, 'a'); out = fd; err = fd; } catch { /* */ }
  const child = spawn(process.execPath, [path.join(TASKS_DIR,'board-server.mjs'), 'serve'], {
    detached: true,
    windowsHide: true,
    stdio: ['ignore', out, err],
    cwd: path.dirname(TASKS_DIR),
  });
  child.unref();
}

// ---------------------------------------------------------------------------
// Project hooks and first-work checks can arrive together. Let one
// caller open the browser and reuse connected dashboards across linked worktrees.
async function sessionBoard() {
  const dir = path.join(TASKS_DIR, SECURE_DIR_NAME);
  fs.mkdirSync(dir, { recursive: true });
  const lock = path.join(dir, '.opening');
  let owner = false;
  try {
    const prior = fs.statSync(lock, { throwIfNoEntry: false });
    if (prior && Date.now() - prior.mtimeMs > 12000) fs.rmSync(lock, { force: true });
    fs.writeFileSync(lock, '', { flag: 'wx', mode: 0o600 });
    owner = true;
  } catch (e) {
    if (e.code !== 'EEXIST') throw e;
  }
  if (!owner) {
    for (let i = 0; i < 32; i++) {
      const running = await probeRunning();
      if (running) return `http://127.0.0.1:${running.port}/`;
      await new Promise(resolve => setTimeout(resolve, 100));
    }
  }
  try {
    const url = await ensure();
    const ping = await fetch(new URL('/api/ping', url), { redirect: 'error', signal: AbortSignal.timeout(1500) });
    const info = await ping.json();
    if (info.boardId !== boardIdentity().boardId) throw Error('Board identity mismatch');
    if (owner && info.autoOpen === true && !info.viewers && process.env.SHAUGHV_TASKS_NO_OPEN !== '1') {
      openInBrowser(url);
    } else if (owner) {
      // A quiet start must not suppress the next opted-in launch.
      fs.rmSync(lock, { force: true });
    }
    return url;
  } catch (error) {
    if (owner) fs.rmSync(lock, { force: true });
    throw error;
  }
}

// hook — board-maintenance nudges (see references/board-server.md for the wiring)
// ---------------------------------------------------------------------------

// Returns { key, text } for an event (key is the SEMANTIC nudge type used for
// per-type cooldown — so a `git commit` nudge never suppresses a later `git push`),
// or null when this event shouldn't nudge (e.g. a Bash command that isn't commit/push).
function reminderFor(event, hookInput, url) {
  switch (event) {
    case 'SessionStart':
      return { key: 'session', text: `[task board] ${url} · Work in the background. Open only on request with node .tasks/board-server.mjs ensure --open. Use node .tasks/board-server.mjs agent brief [ID] or agent checkins [ID]. Plain English throughout. Put jargon in evidence. Local checkin/checkout, durable comment. Finish with the problem, investigation, solution, changes and checks. Before a requested commit, use handoff [ID] and include relevant tracked records, even for partial work.` };
    case 'PostToolUse': {
      const cmd = (hookInput?.tool_input?.command || '').toString();
      if (/\bgit\s+push\b/.test(cmd)) return { key: 'push', text: `[task board] Update the task if the push changed its outcome.` };
      if (/\bgit\s+commit\b/.test(cmd)) return { key: 'commit', text: `[task board] Check the commit includes related tracked task notes and archive files. Keep unfinished work open.` };
      return null;
    }
    case 'ExitPlanMode':
      return { key: 'plan', text: `[task board] Track the next useful slice of the plan on the board.` };
    case 'SubagentStart':
      return { key: 'subagent-start', text: `[task board] Share the task ID with the agent. Check in for parallel work.` };
    case 'SubagentStop':
      return { key: 'subagent-stop', text: `[task board] Verify the result before closing its task.` };
    default:
      return { key: 'generic', text: `[task board] Keep .tasks/TASKS.md current so the operator has full visibility.` };
  }
}

async function readStdin() {
  if (process.stdin.isTTY) return null;
  try {
    const chunks = [];
    const timer = setTimeout(() => process.stdin.destroy(), 500);
    for await (const c of process.stdin) chunks.push(c);
    clearTimeout(timer);
    const txt = Buffer.concat(chunks).toString('utf8').trim();
    return txt ? JSON.parse(txt) : null;
  } catch { return null; }
}

function nudgeAllowed(key) {
  // Session start always nudges; other nudge types are cooled down PER TYPE so a
  // commit nudge can't swallow a later push nudge, and a subagent fan-out can't spam.
  if (key === 'session') return true;
  const state = readJsonSafe(NUDGE_FILE) || {};
  const last = state[key] || 0;
  if (Date.now() - last < NUDGE_COOLDOWN_MS) return false;
  state[key] = Date.now();
  writeJsonSafe(NUDGE_FILE, state);
  return true;
}

async function hook(event) {
  // Gate: only act when this is really a task-board repo (defensive — the relative
  // path in the hook command already scopes us, but a subagent could run elsewhere).
  if (!fs.existsSync(DASHBOARD)) { process.exit(0); }

  const input = await readStdin();
  // Send only an opaque session key, never tool arguments or a transcript.
  const session = input?.session_id || process.env.CODEX_THREAD_ID || process.env.CLAUDE_CODE_SESSION_ID;
  if (session && event==='PostToolUse') {
    try {
      const running=readJsonSafe(STATE_FILE);
      if (running?.port) await fetch('http://127.0.0.1:'+running.port+'/api/activity',{
        method:'POST', redirect:'error', signal:AbortSignal.timeout(300),
        headers:{'X-Expected-Board-Id':boardIdentity().boardId,'Content-Type':'application/json'},
        body:JSON.stringify({action:'seen',...sessionInfo(CHECKOUT,session)}),
      });
    } catch { /* hooks remain optional */ }
  }

  // A PostToolUse on the ExitPlanMode tool is the "plan approved" moment.
  let ev = event;
  if (process.env.SHAUGHV_TASKS_HOOK_HOST !== 'codex' && event === 'PostToolUse' && input?.tool_name === 'ExitPlanMode') ev = 'ExitPlanMode';

  // Decide the reminder FIRST (using a placeholder URL) — a non-commit/push Bash
  // command returns null after optional presence, without triggering startup or a nudge.
  const placeholder = `http://127.0.0.1:${DEFAULT_PORT}/`;
  const reminder = reminderFor(ev, input, placeholder);
  if (!reminder) process.exit(0);

  // Only a top-level session may open a tab. Other events stay silent.
  let url;
  try {
    const launch = event === 'SessionStart' && input?.source !== 'compact' && !input?.agent_id;
    url = launch ? await sessionBoard() : await ensure();
  } catch { return; }
  let text = reminder.text.split(placeholder).join(url);
  if (event==='SessionStart' && session && ![process.env.CODEX_THREAD_ID,process.env.CLAUDE_CODE_SESSION_ID].includes(session)
      && /^[a-zA-Z0-9_-]{1,100}$/.test(session))
    text += ' Use --session '+session+' for your updates.';

  if (!nudgeAllowed(reminder.key)) process.exit(0);

  if (event === 'SessionStart') {
    // SessionStart: plain stdout is injected as context.
    process.stdout.write(text + '\n');
  } else {
    // PostToolUse / SubagentStart / SubagentStop: agent-visible additionalContext.
    process.stdout.write(JSON.stringify({
      hookSpecificOutput: { hookEventName: event, additionalContext: text },
    }));
  }
  process.exit(0);
}

// ---------------------------------------------------------------------------
// stop / status
// ---------------------------------------------------------------------------

function stop() {
  const state = readJsonSafe(STATE_FILE);
  if (state?.pid && pidAlive(state.pid)) {
    try { process.kill(state.pid); } catch { /* */ }
  }
  try { fs.unlinkSync(STATE_FILE); } catch { /* */ }
  try { fs.unlinkSync(NUDGE_FILE); } catch { /* */ }
  process.stdout.write('stopped\n');
}

async function status() {
  const running = await probeRunning();
  process.stdout.write(JSON.stringify(running ? { ...running, root: running.root || boardRoot() } : { running: false }) + '\n');
}

// ---------------------------------------------------------------------------
// install — provision the tiered dependency assets (NOT user-invocable; run by
// /tasks-start after copying assets). Try-everything chain, first success wins,
// offline floor cannot fail. Writes an exhaustive .install-manifest.json so
// /tasks-remove can do a complete, residue-free uninstall. See references/board-server.md.
// ---------------------------------------------------------------------------

const TIER_RANK = { offline: 0, shipped: 1, vendor: 2, full: 3 };
const SOURCE_TIER = { shipped: 'shipped', cdn: 'vendor', npm: 'full' }; // achieved-tier name for a source

function sha256Buf(buf) { return crypto.createHash('sha256').update(buf).digest('hex'); }
function sha256File(file) { try { return sha256Buf(fs.readFileSync(file)); } catch { return null; } }
function statSize(file) { try { return fs.statSync(file).size; } catch { return null; } }
function relTasks(abs) { return path.relative(TASKS_DIR, abs).split(path.sep).join('/'); }

// A vendored file is "already good" when it exists and (for sha-pinned assets) matches the pin.
function alreadyGood(dest, sha) {
  if (!fs.existsSync(dest)) return false;
  if (!sha) return true;            // compatibility for any future presence-only asset
  return sha256File(dest) === sha;
}

function pruneRetiredVendorDirs() {
  const removed = [];
  for (const rel of RETIRED_VENDOR_DIRS) {
    const resolved = path.resolve(VENDOR_DIR, ...rel.split('/'));
    if (!resolved.startsWith(VENDOR_DIR + path.sep)) continue;
    if (!fs.existsSync(resolved)) continue;
    fs.rmSync(resolved, { recursive: true, force: true });
    removed.push(rel);
  }
  return removed;
}

function writeFileAtomic(dest, buf) {
  fs.mkdirSync(path.dirname(dest), { recursive: true });
  const tmp = dest + '.' + process.pid + '.tmp';
  fs.writeFileSync(tmp, buf);
  fs.renameSync(tmp, dest);
}

function readPluginVersion() {
  if (process.env.SHAUGHV_TASKS_PLUGIN_VERSION) return process.env.SHAUGHV_TASKS_PLUGIN_VERSION;
  const local = readJsonSafe(path.join(TASKS_DIR, '.board-version.json'));
  if (local?.pluginVersion) return local.pluginVersion;
  const sourceMarker = process.env.SHAUGHV_TASKS_ASSETS_DIR
    ? readJsonSafe(path.join(process.env.SHAUGHV_TASKS_ASSETS_DIR, 'board-version.json'))
    : null;
  if (sourceMarker?.pluginVersion) return sourceMarker.pluginVersion;
  for (const root of [process.env.CLAUDE_PLUGIN_ROOT, process.env.CODEX_PLUGIN_ROOT].filter(Boolean)) {
    for (const rel of [path.join('.claude-plugin', 'plugin.json'), path.join('.codex-plugin', 'plugin.json')]) {
      const j = readJsonSafe(path.join(root, rel));
      if (j?.version) return j.version;
    }
  }
  return 'unknown';
}

function shippedAssetsDir() {
  if (process.env.SHAUGHV_TASKS_ASSETS_DIR) return path.resolve(process.env.SHAUGHV_TASKS_ASSETS_DIR);
  for (const root of [process.env.CLAUDE_PLUGIN_ROOT, process.env.CODEX_PLUGIN_ROOT].filter(Boolean)) {
    const candidate = path.join(root, 'skills', 'tasks-start', 'assets');
    if (fs.existsSync(candidate)) return candidate;
  }
  return null;
}

function writeManifest(m) {
  m.updatedAt = new Date().toISOString();
  const tmp = MANIFEST_FILE + '.tmp';
  try { fs.writeFileSync(tmp, JSON.stringify(m, null, 2)); fs.renameSync(tmp, MANIFEST_FILE); } catch { /* best effort */ }
}

function trackCreatedDir(m, abs) {
  const r = relTasks(abs);
  if (r && !r.startsWith('..') && !m.created.dirs.includes(r)) m.created.dirs.push(r);
}
function trackCreatedFile(m, abs, sha, bytes, source) {
  const r = relTasks(abs);
  m.created.files = m.created.files.filter((f) => f.path !== r);
  m.created.files.push({ path: r, sha256: sha || null, bytes: bytes ?? null, source });
  trackCreatedDir(m, path.dirname(abs));
}

// HTTPS GET → Buffer, following redirects (CDNs/jsdelivr redirect). Rejects on non-200/timeout.
function httpsGet(url, redirects = 5) {
  return new Promise((resolve, reject) => {
    const req = https.get(url, { timeout: 15_000, headers: { 'user-agent': 'shaughv-task-board-installer' } }, (res) => {
      if (res.statusCode >= 300 && res.statusCode < 400 && res.headers.location && redirects > 0) {
        res.resume();
        try { return resolve(httpsGet(new URL(res.headers.location, url).toString(), redirects - 1)); }
        catch (e) { return reject(e); }
      }
      if (res.statusCode !== 200) { res.resume(); return reject(new Error('HTTP ' + res.statusCode)); }
      const chunks = [];
      res.on('error', reject);
      res.on('data', (c) => chunks.push(c));
      res.on('end', () => resolve(Buffer.concat(chunks)));
    });
    req.on('error', reject);
    req.on('timeout', () => req.destroy(new Error('timeout')));
  });
}

// Run a child process to completion; never throws — returns {code,out,err}. Negative codes:
// -1 spawn/error, -2 timeout-killed. Used for real executables (winget/sudo/brew/apt/node/where)
// with shell:false — no arg concatenation, no injection surface.
function run(cmd, args, opts = {}) {
  return new Promise((resolve) => {
    let out = '', err = '', done = false, timer = null;
    const finish = (code) => { if (done) return; done = true; if (timer) clearTimeout(timer); resolve({ code, out, err }); };
    let child;
    try {
      child = spawn(cmd, args, { windowsHide: true, ...opts });
    } catch (e) { return resolve({ code: -1, out: '', err: String((e && e.message) || e) }); }
    if (opts.timeout) timer = setTimeout(() => { try { child.kill(); } catch { /* */ } finish(-2); }, opts.timeout);
    if (child.stdout) child.stdout.on('data', (d) => { out += d; });
    if (child.stderr) child.stderr.on('data', (d) => { err += d; });
    child.on('error', (e) => { err += String((e && e.message) || e); finish(-1); });
    child.on('close', (code) => finish(code));
  });
}

// Run a fixed command LINE through the platform shell. Needed only for npm, which is a `.cmd`
// shim on Windows that Node won't spawn without a shell. Passing one pre-built string (rather than
// an args array with shell:true) sidesteps DEP0190; every interpolated value here is a hard-coded
// literal or an absolute path we control, so there is no injection surface.
function runLine(line, opts = {}) {
  return run(line, [], { shell: true, ...opts });
}

async function which(bin) {
  const r = await run(process.platform === 'win32' ? 'where' : 'which', [bin]);
  return r.code === 0;
}
async function probeNpm() {
  const r = await runLine('npm --version');
  return r.code === 0;
}
async function nodeVersionString() {
  const r = await run('node', ['--version']);
  return ((r.out || '').trim()) || process.version;
}

// npm stage: install the pinned package into the TRANSIENT .tasks/node_modules, with scripts
// disabled and nothing written to package.json/lock. Returns true on a clean exit.
async function npmInstall(npmSpec) {
  const r = await runLine(
    `npm install --prefix "${TASKS_DIR}" --no-audit --no-fund --ignore-scripts --no-save --no-package-lock ${npmSpec.pkg}@${npmSpec.version}`,
    { cwd: TASKS_DIR, timeout: 120_000 });
  return r.code === 0;
}

// Remove the transient npm scaffolding — node_modules is only ever a staging area: once the
// verified artefact is copied into vendor/, nothing under .tasks/ should reference npm. This is
// what keeps uninstall trivial (only vendor/ + manifest live under .tasks/, both wiped wholesale).
async function pruneNpmScaffolding() {
  for (const p of [NODE_MODULES_DIR, PACKAGE_JSON, PACKAGE_LOCK, path.join(TASKS_DIR, '.package-lock.json')]) {
    try { await fsp.rm(p, { recursive: true, force: true }); } catch { /* */ }
  }
}

// Best-effort global Node bootstrap so the full (npm) tier becomes reachable when npm is absent.
// Per-OS, non-interactive, gated on the manager existing; any non-zero/UAC/timeout is treated as
// failure → we fall through to a lower tier (the board still works). EVERY attempt — success or
// not — is recorded in manifest.global so /tasks-remove can offer to reverse it. Dormant in the
// common case (node/npm already present), since install runs *under* node to begin with.
async function bootstrapNodeGlobally(manifest) {
  const plat = process.platform;
  let attempt = null;
  if (plat === 'win32') {
    if (!(await which('winget'))) return false;
    attempt = { manager: 'winget', id: 'OpenJS.NodeJS.LTS',
      cmd: 'winget', args: ['install', '--id', 'OpenJS.NodeJS.LTS', '-e', '--silent', '--accept-package-agreements', '--accept-source-agreements'],
      reverse: 'winget uninstall --id OpenJS.NodeJS.LTS -e' };
  } else if (plat === 'darwin') {
    if (!(await which('brew'))) return false;
    attempt = { manager: 'brew', id: 'node', cmd: 'brew', args: ['install', 'node'], reverse: 'brew uninstall node' };
  } else {
    const sudo = await run('sudo', ['-n', 'true']);
    if (sudo.code !== 0) return false; // no passwordless sudo, and nvm is a shell fn we can't spawn — give up cleanly
    attempt = { manager: 'apt', id: 'nodejs', cmd: 'sudo', args: ['-n', 'apt-get', 'install', '-y', 'nodejs', 'npm'], reverse: 'sudo apt-get remove -y nodejs npm' };
  }
  const r = await run(attempt.cmd, attempt.args, { timeout: 180_000 });
  const ok = r.code === 0;
  manifest.global.push({
    kind: 'node', manager: attempt.manager, id: attempt.id,
    version: ok ? await nodeVersionString() : null,
    wasPreexisting: false, attempted: true, succeeded: ok,
    reverseCommand: attempt.reverse, reverseRisk: 'high',
    note: ok
      ? `Installed Node globally via ${attempt.manager} so the task board could use the full (npm) dependency tier. Reverse ONLY if nothing else on this machine relies on this Node install.`
      : `Attempted to install Node globally via ${attempt.manager} (exit ${r.code}); it did not complete, so no global change persisted and the board fell back to a lower tier.`,
  });
  writeManifest(manifest);
  return ok;
}

// Record a global Node install that /tasks-start performed BEFORE it could run this script
// (node was wholly absent). Spec: "manager:id" or "manager:id:reverse command".
function recordNodeBootstrap(manifest, spec) {
  const parts = String(spec).split(':');
  const manager = parts[0] || 'unknown';
  const id = parts[1] || '';
  const reverse = parts.length > 2 ? parts.slice(2).join(':') : defaultNodeReverse(manager, id);
  manifest.global.push({
    kind: 'node', manager, id, version: process.version,
    wasPreexisting: false, attempted: true, succeeded: true, source: 'tasks-start',
    reverseCommand: reverse, reverseRisk: 'high',
    note: 'Node was installed globally by /tasks-start because it was absent and the board requires it. Reverse ONLY if nothing else on this machine relies on this Node install.',
  });
  writeManifest(manifest);
}
function defaultNodeReverse(manager, id) {
  if (manager === 'winget') return `winget uninstall --id ${id || 'OpenJS.NodeJS.LTS'} -e`;
  if (manager === 'brew') return `brew uninstall ${id || 'node'}`;
  if (manager === 'apt') return `sudo apt-get remove -y ${id || 'nodejs npm'}`;
  if (manager === 'nvm') return `nvm uninstall ${id || 'lts/*'}`;
  return `# manually uninstall the globally-installed Node (${manager} ${id})`;
}

// Fetch one asset's bytes from a given source. Returns a Buffer or null (try next source).
async function fetchAssetFrom(source, rel, spec) {
  if (source === 'cdn') {
    if (!spec.cdn) return null;
    return await httpsGet(spec.cdn);
  }
  if (source === 'shipped') {
    const assets = shippedAssetsDir();
    if (!assets) return null; // can't locate the plugin bundle without an explicit or host-provided path
    try { return await fsp.readFile(path.join(assets, 'vendor', ...rel.split('/'))); }
    catch { return null; }
  }
  if (source === 'npm') {
    if (!spec.npm) return null;
    const ok = await npmInstall(spec.npm);
    let buf = null;
    if (ok) { try { buf = await fsp.readFile(path.join(NODE_MODULES_DIR, spec.npm.file)); } catch { /* */ } }
    await pruneNpmScaffolding(); // node_modules is transient regardless of outcome
    return buf;
  }
  return null;
}

// Provision a single asset by walking its source chain (highest allowed tier first). sha256 is
// enforced on every candidate, so version drift / corruption / a MITM'd CDN is rejected and we
// fall through. Returns a manifest asset record.
async function provisionAsset(rel, spec, dest, ctx) {
  const { cap, npmUsable, offline, priorSource } = ctx;
  if (alreadyGood(dest, spec.sha256)) {
    const prev = priorSource(rel);
    const src = (prev && SOURCE_TIER[prev]) ? prev : 'shipped'; // best-known provenance, else local≈shipped
    return { path: rel, source: src, sha256: spec.sha256 || sha256File(dest), bytes: statSize(dest), ok: true, reused: true };
  }
  const candidates = [];
  if (spec.npm && cap >= TIER_RANK.full && npmUsable) candidates.push('npm');
  if (spec.cdn && cap >= TIER_RANK.vendor && !offline) candidates.push('cdn');
  if (cap >= TIER_RANK.shipped) candidates.push('shipped');
  for (const source of candidates) {
    try {
      const buf = await fetchAssetFrom(source, rel, spec);
      if (!buf || buf.length === 0) continue;
      if (spec.sha256 && sha256Buf(buf) !== spec.sha256) continue; // integrity / pin mismatch
      writeFileAtomic(dest, buf);
      return { path: rel, source, sha256: spec.sha256 || sha256Buf(buf), bytes: buf.length, ok: true };
    } catch { /* try next source */ }
  }
  return { path: rel, source: 'absent', ok: false };
}

async function install(opts = {}) {
  let requested = opts.tier && TIER_RANK[opts.tier] !== undefined ? opts.tier : 'full';
  // --offline means "no network, no npm" → cap at shipped (use the bundled copies, which are the
  // whole point of the offline tier). To force the true floor (provision nothing) use --tier offline.
  if (opts.offline && TIER_RANK[requested] > TIER_RANK.shipped) requested = 'shipped';
  const cap = TIER_RANK[requested];

  const prior = readJsonSafe(MANIFEST_FILE);
  const priorSource = (rel) => prior?.assets?.find((a) => a.path === rel)?.source;

  const manifest = {
    schemaVersion: 1,
    pluginVersion: readPluginVersion(),
    tool: 'board-server.mjs install',
    createdAt: prior?.createdAt || new Date().toISOString(),
    updatedAt: new Date().toISOString(),
    status: 'in-progress',
    requestedTier: requested,
    tier: 'offline',
    options: { offline: !!opts.offline, noGlobal: !!opts.noGlobal },
    node: { version: process.version, execPath: process.execPath, platform: process.platform },
    assets: [],
    created: { dirs: [], files: [] },
    npm: [],                 // intentionally empty: node_modules is transient (see pruneNpmScaffolding)
    global: prior?.global?.filter((g) => g.succeeded) || [], // carry forward prior real global changes
    notes: [FONT_NOTE],
  };
  writeManifest(manifest); // eager — a crash mid-install still leaves a valid, exhaustive record

  if (opts.nodeBootstrap) recordNodeBootstrap(manifest, opts.nodeBootstrap);

  if (cap >= TIER_RANK.shipped) {
    fs.mkdirSync(VENDOR_DIR, { recursive: true });
    trackCreatedDir(manifest, VENDOR_DIR);
    const retired = pruneRetiredVendorDirs();
    if (retired.length) manifest.notes.push(`Removed retired vendored font directories: ${retired.join(', ')}.`);
    writeManifest(manifest);
  }

  // Decide whether the full (npm) tier is usable; optionally bootstrap node to make it so.
  let npmUsable = false;
  if (cap >= TIER_RANK.full) {
    npmUsable = await probeNpm();
    if (!npmUsable && !opts.noGlobal && !opts.offline) {
      if (await bootstrapNodeGlobally(manifest)) npmUsable = await probeNpm();
    }
  }

  for (const [rel, spec] of Object.entries(PINNED)) {
    const dest = path.join(VENDOR_DIR, ...rel.split('/'));
    const rec = await provisionAsset(rel, spec, dest, { cap, npmUsable, offline: !!opts.offline, priorSource });
    manifest.assets.push(rec);
    if (rec.source !== 'absent') trackCreatedFile(manifest, dest, rec.sha256, rec.bytes, rec.source);
    writeManifest(manifest); // incremental — survives a crash on any single asset
  }

  // Achieved tier tracks anime.min.js (the marquee enhancement); fonts/brandmark degrade
  // independently and are recorded per-asset. No anime → offline floor.
  const anime = manifest.assets.find((a) => a.path === 'anime.min.js');
  manifest.tier = anime && anime.source !== 'absent' ? (SOURCE_TIER[anime.source] || 'shipped') : 'offline';
  manifest.status = 'complete'; // install never fails — the offline floor is a valid outcome
  writeManifest(manifest);

  const provisioned = manifest.assets.filter((a) => a.source !== 'absent').length;
  const summary = {
    ok: true, tier: manifest.tier, requestedTier: requested,
    provisioned, total: manifest.assets.length,
    assets: manifest.assets.map((a) => ({ path: a.path, source: a.source })),
    global: manifest.global.map((g) => ({ kind: g.kind, succeeded: g.succeeded })),
  };
  if (opts.json) {
    process.stdout.write(JSON.stringify(summary) + '\n');
  } else {
    const g = manifest.global.filter((x) => x.succeeded);
    process.stdout.write(`task board install: tier=${manifest.tier} (requested ${requested}); ${provisioned}/${manifest.assets.length} assets provisioned${g.length ? `; global changes recorded: ${g.map((x) => x.kind).join(', ')}` : ''}.\n`);
  }
  return summary;
}

// ---------------------------------------------------------------------------
// cli
// ---------------------------------------------------------------------------

const argv = process.argv.slice(2);
const cmd = argv[0] || 'serve';
const open = argv.includes('--open');
const flagVal = (name) => { const i = argv.indexOf(name); return i >= 0 ? argv[i + 1] : undefined; };
const portArg = argv.includes('--port') ? Number(flagVal('--port')) : undefined;

switch (cmd) {
  case 'archive-existing':
    try { importCompleted(TASKS_DIR); } catch (error) { console.error(error.message); process.exitCode = 1; }
    break;
  case 'agent': {
    try {
      const { agent } = await import('./board-agent.mjs');
      const result = await agent(argv.slice(1), async () => ({ url: await ensure(), boardId: boardIdentity().boardId }), CHECKOUT);
      console.log(JSON.stringify(result));
    } catch (e) { console.error(e.message); process.exitCode = 1; }
    break;
  }
  case 'serve':
    serve({ open, port: portArg }).catch((e) => { console.error(e); process.exit(1); });
    break;
  case 'ensure':
    ensure({ open }).then((u) => { process.stdout.write(u + '\n'); process.exit(0); })
      .catch((e) => { console.error(e); process.exit(1); });
    break;
  case 'session':
    sessionBoard().then((url) => { console.log(url); process.exit(0); })
      .catch((e) => { console.error(e.message); process.exit(1); });
    break;
  case 'install':
    // NOT user-invocable — run by /tasks-start after copying assets. Always exits 0 (the offline
    // floor is a valid outcome); a hard crash leaves the eagerly-written manifest as the record.
    install({
      tier: flagVal('--tier'),
      offline: argv.includes('--offline'),
      noGlobal: argv.includes('--no-global'),
      json: argv.includes('--json'),
      nodeBootstrap: flagVal('--node-bootstrap'),
    }).then(() => process.exit(0)).catch((e) => { console.error(e); process.exit(0); });
    break;
  case 'hook':
    hook(argv[1] || 'SessionStart');
    break;
  case 'stop':
    stop();
    break;
  case 'status':
    status();
    break;
  default:
    process.stderr.write(`unknown command: ${cmd}\n`);
    process.exit(2);
}
