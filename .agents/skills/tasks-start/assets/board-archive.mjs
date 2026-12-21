// Each completion is a separate Markdown snapshot. The directory is the log:
// different tasks never have to append to the same shared index.
import fs from 'node:fs';
import path from 'node:path';
import { createHash } from 'node:crypto';
import { execFile } from 'node:child_process';
import { promisify } from 'node:util';

const run = promisify(execFile);
const pattern = /^([a-z0-9]{2,32})--(\d{4}-\d\d-\d\dT\d{9}Z|import)--([a-f0-9]{16})\.md$/;
const stat = name => fs.lstatSync(name, { throwIfNoEntry: false });
const hash = s => createHash('sha256').update(s.replace(/\r\n/g, '\n')).digest('hex').slice(0, 16);
const conflicted = s => /^<{7,} /m.test(s) && /^>{7,} /m.test(s);
const git = async (cwd, ...args) => (await run('git', args, {
  cwd, encoding: 'utf8', timeout: 4000, windowsHide: true, maxBuffer: 8 * 1024 * 1024,
  env: { ...process.env, GIT_OPTIONAL_LOCKS: '0', GIT_TERMINAL_PROMPT: '0', GIT_NO_LAZY_FETCH: '1' },
})).stdout;

function directory(board, create = false) {
  const dir = path.join(board, 'archive');
  if (create) fs.mkdirSync(dir, { recursive: true });
  const info = stat(dir);
  if (info && !info.isDirectory()) throw Error('Expected a local archive directory.');
  return dir;
}

function entries(board) {
  const dir = directory(board);
  if (!stat(dir)) return [];
  return fs.readdirSync(dir, { withFileTypes: true }).flatMap(entry => {
    const match = entry.isFile() && entry.name.match(pattern);
    if (!match) return [];
    const [, id, stamp, digest] = match;
    const time = stamp === 'import' ? '' : stamp.replace(/T(..)(..)(..)(...)Z/, 'T$1:$2:$3.$4Z');
    return [{ id, time, digest, file: entry.name }];
  }).sort((a, b) => b.time.localeCompare(a.time) || a.id.localeCompare(b.id));
}

function checked(markdown) {
  if (conflicted(markdown)) throw Error('Resolve the task board merge conflict first.');
  const blocks = new Map();
  for (const match of markdown.matchAll(/^- \[[xX]\][^\r\n]*(?:\r?\n[ \t]+[^\r\n]*)*/gm)) {
    const row = match[0].split(/\r?\n/, 1)[0];
    const id = row.match(/#([a-z0-9]{2,32})\s*$/i)?.[1]?.toLowerCase() || 'legacy' + hash(row);
    blocks.set(id, match[0]);
  }
  return blocks;
}

function detail(board, id) {
  const parent = path.join(board, 'tasks');
  const file = path.join(parent, id + '.md');
  if (stat(parent) && !stat(parent).isDirectory()) throw Error('Expected local task records.');
  if (!stat(file)) return '';
  if (!stat(file).isFile()) throw Error('Expected a regular task record.');
  return fs.readFileSync(file, 'utf8');
}

function snapshot(board, id, block, record, time, known) {
  if (!block || conflicted(record)) throw Error('Check the task record before archiving.');
  const body = (block + '\n\n' + record).replace(/(?:\r?\n)*$/, '') + '\n';
  const digest = hash(body);
  if (!time && known.some(e => e.id === id && e.digest === digest)) return;
  const stamp = time ? time.replace(/[:.]/g, '') : 'import';
  const file = path.join(directory(board, true), id + '--' + stamp + '--' + digest + '.md');
  const header = '# Task #' + id + '\n\n' + (time ? 'Completed ' + time : 'Imported from Completed');
  const tmp = file + '.' + process.pid + '.tmp';
  if (stat(file)) throw Error('Archive snapshot already exists.');
  fs.writeFileSync(tmp, header + '\n\n' + body, { flag: 'wx' });
  try {
    fs.renameSync(tmp, file);
  } finally {
    fs.rmSync(tmp, { force: true });
  }
  return file;
}

// Called inside the existing task-detail and board write locks, after validation.
export function archiveCompletion(board, id, markdown, record) {
  if (detail(board, id) !== record) throw Error('The task changed during completion. Reload it and retry.');
  return snapshot(board, id, checked(markdown).get(id), record, new Date().toISOString(), []);
}

export function importCompleted(board, only) {
  const index = path.join(board, 'TASKS.md');
  if (!stat(index)?.isFile()) return 0;
  const blocks = checked(fs.readFileSync(index, 'utf8'));
  const known = entries(board);
  let added = 0;
  for (const [id, block] of blocks) {
    if (only && id !== only) continue;
    if (!only && known.some(e => e.id === id)) continue;
    if (snapshot(board, id, block, detail(board, id), '', known)) added++;
  }
  return added;
}

// Compute once per page load. Never delete checked rows needed by dependencies
// or milestones. New completions stay visible for the lifetime of that page.
export async function archivedOnOpen(board) {
  const latest = new Map();
  for (const item of entries(board)) if (!latest.has(item.id)) latest.set(item.id, item.file);
  if (!latest.size) return [];
  const config = JSON.parse(fs.readFileSync(path.join(board, 'config.json'), 'utf8'));
  const keys = ids => {
    if (!ids.some(id => id.startsWith('legacy'))) return ids;
    const rows = checked(fs.readFileSync(path.join(board, 'TASKS.md'), 'utf8'));
    return ids.map(id => id.startsWith('legacy') ? rows.get(id)?.split(/\r?\n/, 1)[0] || id : id);
  };
  if (config.git === 'ignored' || config.git === 'none') return keys([...latest.keys()]);
  try {
    const [index, tree] = await Promise.all([
      git(board, 'show', 'HEAD:./TASKS.md'),
      git(board, 'ls-tree', '-rz', '--name-only', 'HEAD', '--', 'archive'),
    ]);
    const committed = new Set(tree.split('\0'));
    return keys([...checked(index).keys()].filter(id => committed.has('archive/' + latest.get(id))));
  } catch {
    return []; // No HEAD, missing Git or unavailable history: keep the work visible.
  }
}

export function listArchive(board, search = '', limit = Infinity) {
  const dir = directory(board);
  const rows = [];
  const needle = search.toLowerCase();
  for (const item of entries(board)) {
    const fd = fs.openSync(path.join(dir, item.file), 'r');
    const bytes = Buffer.alloc(2048);
    let first;
    try {
      first = bytes.toString('utf8', 0, fs.readSync(fd, bytes));
    } finally {
      fs.closeSync(fd);
    }
    const row = first.split(/\r?\n/)[4] || '';
    const title = (row.match(/^\- \[[xX]\] \*\*(.+?)\*\*/) || [])[1] || row.slice(6, 166);
    if (needle && !('#' + item.id + ' ' + title).toLowerCase().includes(needle)) continue;
    rows.push({ id: item.id, title: title.slice(0, 180), time: item.time, file: item.file });
    if (rows.length >= limit) break;
  }
  return rows;
}

export async function readArchive(board, key) {
  const item = entries(board).find(e => e.file === key || e.id === key);
  if (!item) throw Error('Archive record not found.');
  const relative = 'archive/' + item.file;
  const markdown = fs.readFileSync(path.join(directory(board), item.file), 'utf8');
  const commit = await git(board, 'log', '-1', '--diff-filter=A', '--format=%h', '--', relative)
    .then(s => s.trim()).catch(() => '');
  return { id: item.id, file: item.file, ...(commit && { commit }), markdown };
}
