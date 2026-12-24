#!/usr/bin/env node
// Run from the loaded skill or extracted release, with the target project as cwd.
import fs from 'node:fs';
import path from 'node:path';
import os from 'node:os';
import net from 'node:net';
import crypto from 'node:crypto';
import { execFileSync, spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { parseArgs } from 'node:util';
import { resolveUpdate, versionOrder } from './updates.mjs';
import { primaryProject } from './board-project.mjs';
import { installProjectHooks } from './project-hooks.mjs';

const assets = path.dirname(fileURLToPath(import.meta.url));
const files = [
  'setup.mjs',
  'updates.mjs',
  'project-hooks.mjs',
  'dashboard.html',
  'workspace.js',
  'board-project.mjs',
  'dashboard.css',
  'board-server.mjs',
  'board-hooks.mjs',
  'board-agent.mjs',
  'board-archive.mjs',
  'board-records.js',
];
const { values } = parseArgs({
  options: {
    project: { type: 'string' },
    title: { type: 'string' },
    local: { type: 'boolean' },
    tracked: { type: 'boolean' },
    hooks: { type: 'string' },
    repair: { type: 'boolean' },
    auto: { type: 'boolean' },
    offline: { type: 'boolean' },
    help: { type: 'boolean' },
  },
});
if (values.help) {
  console.log(
    'node setup.mjs [--project PATH] [--title NAME] [--local | --tracked] [--hooks codex|claude] [--repair] [--offline]',
  );
  process.exit(0);
}
function optional(file) {
  try {
    return fs.readFileSync(file, 'utf8');
  } catch (e) {
    if (e.code === 'ENOENT') return '';
    throw e;
  }
}
function json(file) {
  return JSON.parse(optional(file) || '{}');
}
function write(file, data, mode) {
  if (fs.existsSync(file) && fs.readFileSync(file).equals(Buffer.from(data))) return;
  const tmp = file + '.' + process.pid + '.tmp';
  fs.writeFileSync(tmp, data, { mode, flag: 'wx' });
  try {
    fs.renameSync(tmp, file);
  } finally {
    fs.rmSync(tmp, { force: true });
  }
}
function seed(file, data) {
  try {
    fs.writeFileSync(file, data, { flag: 'wx' });
  } catch (e) {
    if (e.code !== 'EEXIST') throw e;
  }
}
function git(dir, ...args) {
  return spawnSync('git', ['-C', dir, ...args], { encoding: 'utf8', windowsHide: true });
}
async function setup() {
  if (values.local && values.tracked) throw Error('Choose either --local or --tracked.');
  const host = values.hooks === 'claude-code' ? 'claude' : values.hooks;
  if (host !== undefined && !['codex', 'claude'].includes(host))
    throw Error('Choose --hooks codex or --hooks claude.');
  const start = fs.realpathSync(values.project || '.');
  if (values.auto && (values.hooks || values.local || values.tracked || !values.repair || !values.offline))
    throw Error('Use the user launcher for automatic setup.');
  const repo = git(start, 'rev-parse', '--show-toplevel');
  const boundary = repo.status === 0 ? fs.realpathSync(repo.stdout.trim()) : start;
  let project = start;
  while (!fs.existsSync(path.join(project, '.tasks')) && project !== boundary) project = path.dirname(project);
  if (values.auto && repo.status !== 0) {
    // Outside Git, reuse the nearest existing project, but don't turn a home
    // directory or the filesystem root into a catch-all workspace.
    for (let dir = start; dir !== path.dirname(dir) && dir !== os.homedir(); dir = path.dirname(dir)) {
      if (fs.existsSync(path.join(dir, '.tasks'))) { project = dir; break; }
    }
  }
  const checkout = project;
  if (project === boundary && repo.status === 0) project = primaryProject(project);
  const board = path.join(project, '.tasks');
  if (values.auto && (project === path.parse(project).root || project === fs.realpathSync(os.homedir())))
    throw Error('Choose a project folder, not the home or filesystem root.');
  const linked = checkout !== project;
  const localDir = path.join(checkout, '.tasks');
  if (
    linked &&
    fs.existsSync(path.join(localDir, '.board-server.json')) &&
    !fs.existsSync(path.join(localDir, 'board-project.mjs'))
  )
    throw Error(
      'Stop the older checkout board before reconnecting. Its existing records will stay in this checkout.',
    );
  const separateRecords =
    linked &&
    fs.existsSync(path.join(localDir, 'TASKS.md')) &&
    optional(path.join(localDir, 'TASKS.md')) !== optional(path.join(board, 'TASKS.md'));
  const launcher = path.basename(assets) === '.tasks';
  const sourceMarker = path.join(assets, launcher ? '.board-version.json' : 'board-version.json');
  const sourceVersion = json(sourceMarker).pluginVersion;
  const installed = jsonIfValid(path.join(board, '.board-version.json')).pluginVersion;
  // A user launch already checked for updates in its own cache. Never bootstrap
  // from the target repository's release cache during an automatic check.
  const { setup: newer, update } = values.auto ? {} : await resolveUpdate(board, sourceVersion, installed, values.offline);
  if (newer && fs.realpathSync(newer) !== fs.realpathSync(fileURLToPath(import.meta.url))) {
    const args = process.argv.slice(2);
    if (!values.offline) args.push('--offline');
    const result = execFileSync(process.execPath, [newer, ...args], { encoding: 'utf8', windowsHide: true });
    return { ...JSON.parse(result), update };
  }
  const lock = net.createServer();
  const key = crypto
    .createHash('sha256')
    .update(process.platform === 'win32' ? board.toLowerCase() : board)
    .digest('hex')
    .slice(0, 24);
  const socket =
    process.platform === 'linux' && Number(process.versions.node.split('.')[0]) >= 22
      ? '\0shaughv-setup-' + key
      : process.platform === 'win32'
        ? '\\\\.\\pipe\\shaughv-setup-' + key
        : path.join(os.tmpdir(), 'shaughv-setup-' + key + '.sock');
  // Two worktrees can be opened together. Serialize the short install in the shared root.
  const deadline = Date.now() + 12000;
  for (;;) {
    try {
      await new Promise((resolve, reject) => {
        const ready = () => {
          lock.off('error', failed);
          resolve();
        };
        const failed = (error) => {
          lock.off('listening', ready);
          reject(error);
        };
        lock.once('error', failed);
        lock.once('listening', ready);
        lock.listen(socket);
      });
      break;
    } catch (error) {
      if (!['EADDRINUSE', 'EEXIST'].includes(error.code) || Date.now() >= deadline) throw error;
      await new Promise((resolve) => setTimeout(resolve, 150));
    }
  }
  try {
    // Never repair over a merge in progress, including a conflict in the primary worktree.
    if (repo.status === 0) for (const root of new Set([project, checkout])) {
      const merged = git(root, 'ls-files', '-u', '--', '.tasks', '.agents/skills/tasks-*',
        '.codex/skills/tasks-*', '.claude/skills/tasks-*');
      if (merged.stdout?.length) throw Error('Resolve Tasks merge conflicts before updating this board.');
    }
    const bundled = new Map(files.map((file) => [file, fs.readFileSync(path.join(assets, file))]));
    let automatic, state, skills;
    if (values.auto) {
      automatic = await import('./automatic.mjs');
      state = automatic.inspectBoard(board, bundled, assets, sourceVersion, true);
      if (linked) {
        const client = automatic.inspectBoard(localDir, bundled, assets, sourceVersion, false);
        state.ready &&= client.ready;
      }
    }
    fs.mkdirSync(board, { recursive: true });
    const at = (name) => path.join(board, name);
    const config = json(at('config.json'));
    const records = repo.status !== 0 ? 'local' :
      git(project, 'ls-files', '--error-unmatch', '--', '.tasks/TASKS.md').status === 0 ? 'tracked' : 'local';
    const location = { records, ...(linked && { sharedFrom: project }), ...(separateRecords && { preservedSnapshot: localDir }) };
    const manifest = jsonIfValid(at('.install-manifest.json'));
    const stored = [
      jsonIfValid(at('.board-version.json')).pluginVersion,
      config.pluginVersion,
      manifest.pluginVersion,
    ].filter((v) => typeof v === 'string' && /^\d+\.\d+\.\d+$/.test(v)).sort(versionOrder).at(-1);
    if (stored && versionOrder(stored, sourceVersion) > 0)
      throw Error('This board uses ' + stored + '. Update the installed skills before running setup.');
    if (automatic && state.ready && config.pluginVersion === sourceVersion &&
        manifest.pluginVersion === sourceVersion && manifest.status === 'complete') {
      skills = automatic.refreshSkills(checkout, assets, sourceVersion, write);
      return { project: checkout, status: skills ? 'repaired' : 'current', version: sourceVersion, skills, ...location };
    }
    const server = (...args) =>
      execFileSync(process.execPath, [at('board-server.mjs'), ...args], {
        cwd: project,
        encoding: 'utf8',
        windowsHide: true,
        env: { ...process.env, SHAUGHV_TASKS_ASSETS_DIR: assets, SHAUGHV_TASKS_PLUGIN_VERSION: sourceVersion },
      }).trim();
    const marker = at('.board-version.json');
    const upgrading = !stored || versionOrder(stored, sourceVersion) < 0;
    // A damaged bundle may be missing an imported module. Restore missing runtime files before probing it.
    for (const [file, data] of bundled) if (automatic || !fs.existsSync(at(file))) write(at(file), data);
    const running = JSON.parse(server('status')).port;
    const restart = running && (upgrading || automatic);
    const insideGit = repo.status === 0;
    const trackedFiles = insideGit && git(project, 'ls-files', '--', '.tasks').stdout.trim();
    const ignored = insideGit && git(project, 'check-ignore', '-q', '--', '.tasks/TASKS.md').status === 0;
    const privateBoard = !trackedFiles && (config.automatic === true ||
      (values.auto && !config.git && config.hooks !== 'shared'));
    const tracking =
      config.git ||
      (!insideGit ? 'none' : trackedFiles ? 'tracked' : ignored || values.local || privateBoard ? 'ignored' : 'tracked');
    if ((values.tracked && tracking !== 'tracked') || (values.local && tracking === 'tracked')) {
      throw Error(
        'Existing Git tracking differs from the requested setting. Preserve it or change it explicitly in the project.',
      );
    }
    const generic = /^(tasks|task board|shaughv tasks)$/i;
    const title =
      [
        config.boardTitle,
        values.title,
        optional(path.join(project, 'README.md')).match(/^#\s+(.+)/m)?.[1],
        jsonIfValid(path.join(project, 'package.json')).name,
        path.basename(project).replace(/[-_]+/g, ' '),
      ].find((v) => typeof v === 'string' && v.trim() && !generic.test(v.trim())) ||
      path.basename(project) + ' workspace';
    const ignoreLines = [
      'secure/',
      '.task-detail-tombstones/',
      '.board-server.json',
      '.board-nudge.json',
      '.board-local.json',
      '.board-server.log',
      'vendor/',
      '.releases/',
      'node_modules/',
      'package.json',
      'package-lock.json',
      '.package-lock.json',
      '.install-manifest.json',
      '*.tmp',
    ];
    const appendLines = (file, lines) => {
      const before = optional(file),
        present = new Set(before.split(/\r?\n/));
      const missing = lines.filter((line) => !present.has(line));
      if (missing.length)
        fs.appendFileSync(file, (before && !before.endsWith('\n') ? '\n' : '') + missing.join('\n') + '\n');
    };
    if (privateBoard) config.automatic = true;
    const exclusions = privateBoard ? ['*'] : ignoreLines;
    appendLines(at('.gitignore'), exclusions);
    if (!privateBoard && !automatic && tracking === 'ignored' && !ignored) appendLines(path.join(project, '.gitignore'), ['.tasks/']);
    for (const dir of ['tasks', 'milestones', 'secure', 'memory/people', 'memory/projects', 'memory/context'])
      fs.mkdirSync(at(dir), { recursive: true });
    for (const dir of ['people', 'projects', 'context']) seed(at('memory/' + dir + '/.gitkeep'), '');
    seed(at('TASKS.md'), '# Tasks\n\n## Backlog\n\n## To-Do\n\n## Active\n\n## Review\n\n## Completed\n');
    seed(at('MILESTONES.md'), '# Milestones\n');
    seed(
      at('CLAUDE.md'),
      '<!-- tasks-bootstrap: pending -->\n> Secrets belong in the OS keychain, environment, or ignored secure/ folder.\n\n# Workplace memory\n\n## Me\n\n## People\n\n| Name | Role |\n| --- | --- |\n\n## Terms\n\n| Term | Meaning |\n| --- | --- |\n\n## Projects\n\n| Project | Context |\n| --- | --- |\n\n## Preferences\n',
    );
    seed(at('memory/glossary.md'), '# Glossary\n\n## Terms\n\n## People\n\n## Projects\n');
    seed(
      at('secure/README.md'),
      '# Private local material\n\nThis directory is ignored by Git and excluded from the board.\n',
    );
    if (upgrading) for (const [file, data] of bundled) write(at(file), data);
    if (linked) {
      // Local commands route to the primary board. Never copy or replace task records.
      fs.mkdirSync(localDir, { recursive: true });
      for (const [file, data] of bundled) write(path.join(localDir, file), data);
      appendLines(path.join(localDir, '.gitignore'), exclusions);
      if (!privateBoard && !automatic && tracking === 'ignored') appendLines(path.join(checkout, '.gitignore'), ['.tasks/']);
    }
    write(at('board-config.js'), 'window.SHAUGHV_TASKS_BOARD = ' + JSON.stringify({ boardTitle: title }) + ';\n');
    const tier = launcher && !values.offline ? ['--tier', 'vendor'] : ['--offline'];
    const install = JSON.parse(server('install', ...tier, '--no-global', '--json'));
    server('archive-existing');
    if (!install.ok || !install.total || install.provisioned !== install.total)
      throw Error('Incomplete board assets. Restore the full skill bundle and rerun setup.');
    // Track only the verified distribution. A clone must render with no network,
    // even when the project ignores vendor directories or normalizes line endings.
    if (tracking === 'tracked') {
      const allow = ['!/archive/', '!/archive/*.md', '!/vendor/', '/vendor/**', '!/vendor/**/', ...install.assets.map(({ path }) => '!/vendor/' + path)];
      appendLines(at('.gitignore'), allow);
      appendLines(at('.gitattributes'), ['vendor/** binary']);
    }
    Object.assign(config, {
      schemaVersion: config.schemaVersion || 1,
      git: tracking,
      hooks: config.hooks || (tracking === 'tracked' ? 'shared' : 'local'),
      boardTitle: title,
      createdAt: config.createdAt || new Date().toISOString().slice(0, 10),
      pluginVersion: sourceVersion,
    });
    let hooks;
    if (host) {
      const generated = execFileSync(process.execPath, [at('board-hooks.mjs'), host], {
        encoding: 'utf8',
        windowsHide: true,
      });
      hooks = installProjectHooks({
        project: checkout,
        config,
        host,
        generated: JSON.parse(generated).hooks,
        git,
        write,
      });
    }
    write(at('config.json'), JSON.stringify(config, null, 2) + '\n');
    const startup = 'Keep tasks and check-ins in the background. Without a project hook or account launcher, run `node .tasks/board-server.mjs session` once when work starts. Only on request, open once with `node .tasks/board-server.mjs ensure --open` or change this repo’s default with `node .tasks/board-server.mjs agent auto-open on|off` (default off). Use `node .tasks/setup.mjs` for updates.';
    const oldStartup = /^Run `node \.tasks\/setup\.mjs` to update and open the board\./m;
    const instruction =
      '\n## Task management system\n\n' + startup + ' Use \x60node .tasks/board-server.mjs agent brief\x60 (or \x60brief ID\x60) for shared tasks across worktrees. Track edits on a task. Write titles, descriptions, comments, results and local checkins/checkouts in plain English. Keep technical details in Evidence. Comment discoveries, setbacks and fixes. Use finish ID --by NAME --text RESULT with the problem, investigation, fix, changes and test evidence. For requested commits use handoff [ID], leave partial work open and include related tracked task notes and archive files. On another device, fast-forward the clean upstream branch before resuming. See \x60agent help\x60 for commands. Setup and operating guide: https://github.com/RealEmmettS/shaughv-tasks/blob/main/AGENT-QUICKSTART.md\n';
    for (const name of automatic || privateBoard ? [] : [
      fs.existsSync(path.join(checkout, 'AGENTS.override.md')) ? 'AGENTS.override.md' : 'AGENTS.md',
      'CLAUDE.md',
    ]) {
      const file = path.join(checkout, name);
      const previous = optional(file);
      if (!/^## Task management system\s*$/im.test(previous))
        fs.appendFileSync(file, (previous ? '\n' : '') + instruction.trimStart());
      else if (oldStartup.test(previous)) {
        write(file, previous.replace(oldStartup, startup));
      } else if (
        previous.includes(
          'Work from .tasks/TASKS.md, .tasks/MILESTONES.md and .tasks/CLAUDE.md. Read the active task',
        )
      ) {
        write(
          file,
          previous.replace(
            /^Work from \.tasks\/TASKS\.md, .*?\.md\. Humans and agents share the board,.*?AGENT-QUICKSTART\.md$/m,
            instruction.trim().split('\n').at(-1),
          ),
        );
      } else if (previous.includes('Use `node .tasks/board-server.mjs agent brief` (or `brief ID`) for shared tasks across worktrees.') &&
                 !previous.includes('node .tasks/setup.mjs')) {
        write(file, previous.replace(/^Use `node \.tasks\/board-server\.mjs agent brief`/m,
          startup + ' $&'));
      } else if (!previous.includes('shaughv-tasks/blob/main/AGENT-QUICKSTART.md')) {
        const heading = /^(## Task management system[^\S\r\n]*\r?$)/im;
        write(
          file,
          previous.replace(
            heading,
            '$1\n\n' + startup + ' [Agent guide](https://github.com/RealEmmettS/shaughv-tasks/blob/main/AGENT-QUICKSTART.md)',
          ),
        );
      }
    }
    write(marker, fs.readFileSync(sourceMarker));
    if (linked) write(path.join(localDir, '.board-version.json'), fs.readFileSync(sourceMarker));
    if (restart) server('stop');
    let url = null;
    if (!values.repair || running) {
      url = server('ensure');
      const identity = await (await fetch(new URL('/api/ping', url), { redirect: 'error' })).json();
      if (identity.ok !== 'shaughv-task-board' || fs.realpathSync(identity.root) !== fs.realpathSync(board))
        throw Error('Board identity check failed.');
    }
    if (automatic) skills = automatic.refreshSkills(checkout, assets, sourceVersion, write);
    return {
      project: checkout,
      ...(automatic && { status: state.fresh ? 'installed' : upgrading ? 'updated' : 'repaired', skills }),
      board,
      ...location,
      title,
      version: sourceVersion,
      update,
      tracking,
      assets: install.provisioned,
      ...(hooks && { hooks }),
      url,
    };
  } finally {
    lock.close();
  }
}
function jsonIfValid(file) {
  try {
    return json(file);
  } catch {
    return {};
  }
}
try {
  console.log(JSON.stringify(await setup()));
} catch (e) {
  console.error(e.message);
  process.exitCode = 1;
}
