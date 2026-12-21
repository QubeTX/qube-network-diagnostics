// Only loaded from the user installation. Never discover executable code in a project
// to decide whether it needs repair.
import fs from 'node:fs';
import path from 'node:path';
import { versionOrder } from './updates.mjs';

const stat = (file) => fs.lstatSync(file, { throwIfNoEntry: false });
const regular = (file) => !!stat(file)?.isFile();
const matches = (file, bytes) => regular(file) && fs.readFileSync(file).equals(bytes);
function markerVersion(file) {
  if (!regular(file)) return;
  try {
    const v = JSON.parse(fs.readFileSync(file, 'utf8')).pluginVersion;
    return /^\d+\.\d+\.\d+$/.test(v) ? v : undefined;
  } catch {
    return;
  }
}

function checkPath(root, relative) {
  let dir = root;
  for (const part of relative.split(path.sep)) {
    dir = path.join(dir, part);
    if (stat(dir)?.isSymbolicLink()) throw Error('Linked path left untouched: ' + dir);
  }
  return dir;
}

export function inspectBoard(dir, runtime, assets, version, primary) {
  checkPath(path.dirname(dir), '.tasks');
  if (!fs.existsSync(dir)) return { fresh: true };
  const names = fs.readdirSync(dir);
  if (
    names.length &&
    ![
      'TASKS.md',
      '.board-version.json',
      'board-server.mjs',
      'board-project.mjs',
      '.install-manifest.json',
    ].some((name) => names.includes(name)) &&
    !markerVersion(path.join(dir, 'config.json'))
  )
    throw Error('Unrecognized .tasks folder left untouched: ' + dir);
  for (const rel of [
    'config.json',
    'board-config.js',
    '.gitignore',
    '.board-version.json',
    '.install-manifest.json',
    '.board-server.json',
    '.board-server.log',
    '.gitattributes',
    'secure',
    'tasks',
    'archive',
    'milestones',
    'memory',
    'memory/context',
    'memory/projects',
    'memory/people',
    'TASKS.md',
    'MILESTONES.md',
    'CLAUDE.md',
    ...runtime.keys(),
  ])
    checkPath(dir, path.normalize(rel));
  const marker = path.join(dir, '.board-version.json');
  const stored = markerVersion(marker);
  if (stored && versionOrder(stored, version) > 0)
    throw Error('Keep the newer board. Refresh the user installation.');
  let ready = stored === version && regular(path.join(dir, '.gitignore'));
  for (const [name, bytes] of runtime) if (!matches(path.join(dir, name), bytes)) ready = false;
  if (primary) {
    for (const name of [
      'config.json',
      'board-config.js',
      'TASKS.md',
      'MILESTONES.md',
      'CLAUDE.md',
      'memory/glossary.md',
    ])
      if (!regular(path.join(dir, name))) ready = false;
    for (const name of [
      'tasks',
      'milestones',
      'memory',
      'memory/people',
      'memory/projects',
      'memory/context',
      'secure',
    ])
      if (!stat(path.join(dir, name))?.isDirectory()) ready = false;
    const vendor = path.join(assets, 'vendor');
    for (const name of fs.readdirSync(vendor, { recursive: true })) {
      const src = path.join(vendor, name);
      if (regular(src) && !matches(checkPath(dir, path.join('vendor', name)), fs.readFileSync(src)))
        ready = false;
    }
  }
  return { ready, fresh: !names.length };
}

// Update only identifiable project copies. Keep unrelated skills and back up the
// replaced files privately, outside the set of distributable files.
export function refreshSkills(project, assets, version, write) {
  const source = path.resolve(assets, '../..');
  const names = ['boards', 'create', 'management', 'memory', 'remove', 'start', 'update'].map(
    (n) => 'tasks-' + n,
  );
  let changed = 0;
  const stamp = Date.now() + '-' + process.pid;
  for (const host of ['.agents', '.codex', '.claude']) {
    const root = path.join(project, host, 'skills');
    if (!fs.existsSync(root) || fs.realpathSync(root) !== root) continue;
    const owned = new Set();
    for (const name of names) {
      const dir = path.join(root, name);
      const doc = path.join(dir, 'SKILL.md');
      if (!stat(dir)?.isDirectory()) continue;
      if (regular(doc) && /shaughv-tasks/i.test(fs.readFileSync(doc, 'utf8').split('\n---')[0]))
        owned.add(name);
    }
    const prior = markerVersion(path.join(root, 'tasks-start', 'assets', 'board-version.json'));
    if (!owned.size && !prior) continue;
    if (prior && versionOrder(prior, version) > 0) continue;
    for (const name of names) {
      const to = path.join(root, name);
      if (stat(to) && (!stat(to).isDirectory() || (!owned.has(name) && stat(path.join(to, 'SKILL.md')))))
        continue;
      const from = path.join(source, name);
      for (const rel of fs.readdirSync(from, { recursive: true })) {
        const src = path.join(from, rel);
        if (!regular(src)) continue;
        const dest = checkPath(root, path.join(name, rel));
        const bytes = fs.readFileSync(src);
        if (matches(dest, bytes)) continue;
        if (regular(dest)) {
          const backup = checkPath(
            project,
            path.join('.tasks', 'secure', 'upgrades', stamp, host, name, rel),
          );
          fs.mkdirSync(path.dirname(backup), { recursive: true, mode: 0o700 });
          write(backup, fs.readFileSync(dest), 0o600);
        }
        fs.mkdirSync(path.dirname(dest), { recursive: true });
        write(dest, bytes);
        changed++;
      }
    }
  }
  return changed;
}
