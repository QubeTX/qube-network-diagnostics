// One install per host. Keep a stable launcher even if the host rotates its plugin cache.
// During work only the selected project is passed to the verified setup helper.
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { execFileSync } from 'node:child_process';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { parseArgs } from 'node:util';
import { resolveUpdate, versionOrder } from './updates.mjs';

const here = path.dirname(fileURLToPath(import.meta.url));
const tools = ['boards', 'create', 'management', 'memory', 'remove', 'start', 'update'];
const begin = '<!-- shaughv-tasks:begin -->';
const end = '<!-- shaughv-tasks:end -->';
const read = (file) => (fs.existsSync(file) ? fs.readFileSync(file, 'utf8') : '');
function save(file, bytes) {
  if (fs.lstatSync(file, { throwIfNoEntry: false })?.isSymbolicLink())
    throw Error('Linked file left untouched: ' + file);
  if (fs.existsSync(file) && fs.readFileSync(file).equals(Buffer.from(bytes))) return;
  const tmp = file + '.' + process.pid + '.tmp';
  fs.writeFileSync(tmp, bytes, { flag: 'wx', mode: fs.existsSync(file) ? fs.statSync(file).mode : 0o600 });
  try {
    fs.renameSync(tmp, file);
  } finally {
    fs.rmSync(tmp, { force: true });
  }
}
function current(base) {
  const v = read(path.join(base, 'version')).trim();
  if (v && !/^\d+\.\d+\.\d+$/.test(v)) throw Error('Re-enable user setup to repair the version marker.');
  return v;
}

// Install only a SessionStart entry in the selected host. Leave all unrelated
// commands, permissions and plugin settings in place.
function sessionHook(root, host, launcher, remove) {
  const file = path.join(root, host === 'codex' ? 'hooks.json' : 'settings.json');
  const before = read(file);
  const settings = JSON.parse(before.replace(/^\uFEFF/, '') || '{}');
  const prior = settings.hooks?.SessionStart ?? [];
  if (!Array.isArray(prior) || !prior.every((group) => Array.isArray(group.hooks)))
    throw Error('Review existing SessionStart configuration: ' + file);
  const command = 'node "' + launcher + '" --session-start';
  const entries = prior.flatMap((group) => {
    const hooks = group.hooks.filter((h) => h.command !== command);
    return hooks.length === group.hooks.length ? [group] : hooks.length ? [{ ...group, hooks }] : [];
  });
  if (!remove) entries.push({ hooks: [{ type: 'command', command, timeout: 10 }] });
  if (JSON.stringify(entries) !== JSON.stringify(prior)) {
    settings.hooks ??= {};
    if (entries.length) settings.hooks.SessionStart = entries;
    else delete settings.hooks.SessionStart;
    if (!Object.keys(settings.hooks).length) delete settings.hooks;
    save(file, JSON.stringify(settings, null, 2) + '\n');
  }
  return file;
}

// Opening a session alone never installs or downloads anything. Only run an
// existing board whose executable files match the user installation.
async function onSessionStart() {
  const input = JSON.parse(fs.readFileSync(0, 'utf8') || '{}');
  if (
    input.source === 'compact' ||
    input.agent_id ||
    typeof input.cwd !== 'string' ||
    !path.isAbsolute(input.cwd)
  )
    return;
  let project = fs.realpathSync(input.cwd);
  while (!fs.existsSync(path.join(project, '.tasks'))) {
    if (fs.existsSync(path.join(project, '.git')) || project === path.dirname(project)) return;
    project = path.dirname(project);
  }
  if (project === os.homedir() || project === path.dirname(project)) return;
  const assets = path.join(here, '.releases', current(here), 'skills', 'tasks-start', 'assets');
  const { primaryProject } = await import(pathToFileURL(path.join(assets, 'board-project.mjs')));
  const board = path.join(primaryProject(project), '.tasks');
  if (!fs.existsSync(path.join(board, 'TASKS.md')) || fs.realpathSync(board) !== board) return;
  // Only open an initialized local board. Cloning a repo alone should not launch it.
  const manifest = path.join(board, '.install-manifest.json');
  if (
    !fs.lstatSync(manifest, { throwIfNoEntry: false })?.isFile() ||
    JSON.parse(read(manifest)).status !== 'complete'
  )
    return;
  for (const name of [
    'board-server.mjs',
    'board-project.mjs',
    'board-archive.mjs',
    'board-agent.mjs',
    'board-records.js',
    'dashboard.html',
    'workspace.js',
  ]) {
    const file = path.join(board, name);
    if (
      !fs.lstatSync(file, { throwIfNoEntry: false })?.isFile() ||
      !fs.readFileSync(file).equals(fs.readFileSync(path.join(assets, name)))
    )
      return;
  }
  for (const name of ['secure', '.board-server.log', '.board-server.json', '.board-local.json'])
    if (fs.lstatSync(path.join(board, name), { throwIfNoEntry: false })?.isSymbolicLink()) return;
  launch(board);
}

function launch(board) {
  return execFileSync(process.execPath, [path.join(board, 'board-server.mjs'), 'session'], {
    encoding: 'utf8',
    windowsHide: true,
    timeout: 8500,
    stdio: ['ignore', 'pipe', 'pipe'],
  }).trim();
}

function configure(host, remove) {
  if (!['codex', 'claude'].includes(host)) throw Error('Use node user.mjs codex|claude [--remove]');
  const root = path.resolve(
    host === 'codex'
      ? process.env.CODEX_HOME || path.join(os.homedir(), '.codex')
      : process.env.CLAUDE_CONFIG_DIR || path.join(os.homedir(), '.claude'),
  );
  const base = path.join(root, 'shaughv-tasks');
  const launcher = path.join(base, 'work.mjs');
  if (/["`$%\r\n]/.test(launcher)) throw Error('Use a host configuration path without shell metacharacters.');
  const override = path.join(root, 'AGENTS.override.md');
  const instructions =
    host === 'claude'
      ? path.join(root, 'CLAUDE.md')
      : read(override).trim()
        ? override
        : path.join(root, 'AGENTS.md');
  const before = read(instructions);
  const start = before.indexOf(begin),
    stop = before.indexOf(end);
  if (
    start < 0 !== stop < 0 ||
    start > stop ||
    start !== before.lastIndexOf(begin) ||
    stop !== before.lastIndexOf(end)
  )
    throw Error('Review the existing SHAUGHV Tasks block in ' + instructions);
  const rest =
    stop < 0 ? before : before.slice(0, start) + before.slice(stop + end.length).replace(/^\r?\n/, '');
  if (remove) {
    sessionHook(root, host, launcher, true);
    if (start >= 0) save(instructions, rest);
    return { host, instructions, enabled: false };
  }

  const version = JSON.parse(read(path.join(here, 'board-version.json'))).pluginVersion;
  if (!/^\d+\.\d+\.\d+$/.test(version)) throw Error('Invalid skill version.');
  const source = path.resolve(here, '../..');
  const dest = path.join(base, '.releases', version, 'skills');
  const prior = current(base);
  if (prior && versionOrder(prior, version) > 0)
    throw Error('Refresh the host plugin before replacing a newer user install.');
  for (const name of tools) {
    const dir = 'tasks-' + name;
    const from = path.join(source, dir);
    if (!read(path.join(from, 'SKILL.md')).includes('name: ' + dir)) throw Error('Missing skill: ' + dir);
    for (const item of fs.readdirSync(from, { recursive: true })) {
      const file = path.join(from, item);
      if (!fs.lstatSync(file).isFile()) continue;
      const to = path.join(dest, dir, item);
      fs.mkdirSync(path.dirname(to), { recursive: true, mode: 0o700 });
      save(to, fs.readFileSync(file));
    }
  }
  save(path.join(base, 'updates.mjs'), fs.readFileSync(path.join(here, 'updates.mjs')));
  save(launcher, fs.readFileSync(fileURLToPath(import.meta.url)));
  save(path.join(base, 'version'), version + '\n');
  const rule = [
    begin,
    'In a trusted project, run ' +
      '\x60node "' +
      launcher +
      '"\x60 once at session start if .tasks exists, otherwise before edits or multi-step work. Respect opt-outs. ' +
      'For SHAUGHV Tasks use \x60node .tasks/board-server.mjs agent\x60 to reuse or create one task, ' +
      'write descriptions, comments, results and local checkins/checkouts in plain English. Put code and logs in evidence. ' +
      'Comment discoveries, setbacks and resolutions. Finish verified work with the problem, how you investigated, why and what changed and what passed. ' +
      'Use home [overview|tasks|agents] for defaults. When resuming tracked work from another device, fast-forward the clean upstream branch first, then brief [ID]. ' +
      'For requested commits, use handoff [ID], leave unfinished tasks open with next steps and include related tracked board records, notes and archive files. Keep setup and local state out. Push only when authorized.',
    end,
    '',
  ].join('\n');
  const after =
    start < 0
      ? before + (before && !before.endsWith('\n') ? '\n' : '') + rule
      : before.slice(0, start) + rule + before.slice(stop + end.length).replace(/^\r?\n/, '');
  const hook = sessionHook(root, host, launcher, false);
  save(instructions, after);
  return { host, instructions, launcher, hook, enabled: true, version };
}

async function prepare(values) {
  const version = current(here);
  if (!version) throw Error('Enable user setup first.');
  const { setup, update } = await resolveUpdate(here, version, version, values.offline);
  if (!setup || !update.skills)
    throw Error('Incomplete user installation. Run user.mjs again from the installed plugin.');
  const selected = path.basename(path.dirname(update.skills));
  if (versionOrder(selected, version) > 0) save(path.join(here, 'version'), selected + '\n');
  const output = execFileSync(
    process.execPath,
    [setup, '--auto', '--repair', '--offline', '--project', values.project || '.'],
    { encoding: 'utf8', windowsHide: true, stdio: ['ignore', 'pipe', 'pipe'] },
  );
  const result = JSON.parse(output);
  const message = { status: result.status, version: result.version, records: result.records };
  if (result.sharedFrom) message.sharedFrom = result.sharedFrom;
  if (result.preservedSnapshot) message.preservedSnapshot = result.preservedSnapshot;
  if (!values['no-open']) message.url = launch(path.join(result.project, '.tasks'));
  if (result.project !== fs.realpathSync(values.project || '.')) message.project = result.project;
  if (update.reason) message.updateUnavailable = update.reason;
  if (result.skills) message.skillFilesUpdated = result.skills;
  return message;
}

try {
  const work = path.basename(fileURLToPath(import.meta.url)) === 'work.mjs';
  const { values, positionals } = parseArgs({
    allowPositionals: !work,
    options: work
      ? {
          project: { type: 'string' },
          offline: { type: 'boolean' },
          'session-start': { type: 'boolean' },
          'no-open': { type: 'boolean' },
        }
      : { remove: { type: 'boolean' } },
  });
  if (values['session-start']) await onSessionStart();
  else console.log(JSON.stringify(work ? await prepare(values) : configure(positionals[0], values.remove)));
} catch (error) {
  console.error(error.stderr?.trim() || error.message);
  process.exitCode = 1;
}
