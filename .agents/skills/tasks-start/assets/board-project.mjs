// Local observations never gate edits. GitHub data is scoped to each checkout's HEAD.
import fs from 'node:fs';
import path from 'node:path';
import { createHash } from 'node:crypto';
import { execFile, execFileSync } from 'node:child_process';
import { promisify } from 'node:util';

const execute = promisify(execFile);
const real = (dir) => fs.realpathSync(dir);
const digest = (value) => createHash('sha256').update(value).digest('hex').slice(0, 24);
const projectKey = (dir) => digest(process.platform === 'win32' ? dir.toLowerCase() : dir);
const clean = (text, max) => String(text).replace(/\s+/g, ' ').trim().slice(0, max);
const list = ['worktree', 'list', '--porcelain', '-z'];
const options = (cwd) => ({
  cwd,
  encoding: 'utf8',
  timeout: 3500,
  windowsHide: true,
  maxBuffer: 8 * 1024 * 1024,
  env: { ...process.env, GIT_OPTIONAL_LOCKS: '0', GIT_TERMINAL_PROMPT: '0', GH_PROMPT_DISABLED: '1' },
});
const roots = (text) =>
  text
    .split('\0')
    .filter((s) => s.startsWith('worktree '))
    .map((s) => s.slice(9));
export function primaryProject(dir) {
  const dot = path.join(dir, '.git');
  if (!fs.existsSync(dot) || !fs.statSync(dot).isFile()) return dir;
  // A submodule has a gitfile too. Only a linked worktree has a commondir.
  const pointer = fs
    .readFileSync(dot, 'utf8')
    .trim()
    .replace(/^gitdir:\s*/, '');
  if (!fs.existsSync(path.resolve(dir, pointer, 'commondir'))) return dir;
  const [primary] = roots(execFileSync('git', list, options(dir)));
  if (!primary || !fs.existsSync(path.join(primary, '.git')))
    throw Error('Primary worktree unavailable. Restore it before opening the shared board.');
  return real(primary);
}

async function git(dir, ...args) {
  return (await execute('git', args, options(dir))).stdout;
}
async function checkout(dir) {
  const root = real(dir);
  const changes = (
    await git(
      root,
      'status',
      '--porcelain=v2',
      '--branch',
      '-z',
      '--untracked-files=all',
      '--',
      '.',
      ':(exclude).tasks',
    )
  ).split('\0');
  let sha = '',
    branch = '';
  const files = new Set();
  for (let i = 0; i < changes.length; i++) {
    const line = changes[i];
    if (line.startsWith('# branch.oid ')) sha = line.slice(13);
    if (line.startsWith('# branch.head ')) branch = line.slice(14);
    const offset = { 1: 8, 2: 9, u: 10, '?': 1 }[line[0]];
    if (!offset) continue;
    files.add(line.split(' ').slice(offset).join(' '));
    if (line[0] === '2') files.add(changes[++i]);
  }
  return { id: projectKey(root), name: path.basename(root), branch, sha, files: [...files], count: files.size };
}

async function github(dir, repo, tree, previous) {
  const { sha, branch } = tree;
  const api = async (endpoint, query) => {
    const { stdout } = await execute(
      'gh',
      ['api', '--hostname', 'github.com', 'repos/' + repo + '/' + endpoint, '--jq', query],
      { ...options(dir), timeout: 7500 },
    );
    return stdout.trim() ? JSON.parse(stdout) : null;
  };
  const remote = {};
  async function read(key, request) {
    try {
      const value = await request();
      if (value) remote[key] = { ...value, at: Date.now() };
    } catch {
      if (previous?.[key]) remote[key] = { ...previous[key], stale: true };
    }
  }
  await Promise.all([
    read('pr', async () => {
      if (branch === '(detached)') return;
      const pr = await api(
        'pulls?state=open&head=' + encodeURIComponent(repo.split('/')[0] + ':' + branch),
        '.[0] | select(. != null) | {number,html_url,sha:.head.sha,draft}',
      );
      if (pr?.sha === sha) return { text: (pr.draft ? 'Draft PR #' : 'PR #') + pr.number, url: pr.html_url };
    }),
    read('ci', async () => {
      const runs = await api(
        'actions/runs?head_sha=' + sha + '&per_page=50',
        '[.workflow_runs[] | {workflow_id,head_branch,status,conclusion,html_url}]',
      );
      const latest = new Map();
      for (const r of runs)
        if ((branch === '(detached)' || r.head_branch === branch) && !latest.has(r.workflow_id))
          latest.set(r.workflow_id, r);
      const items = [...latest.values()];
      if (!items.length) return;
      const failed = items.find((r) =>
        ['failure', 'timed_out', 'action_required', 'startup_failure'].includes(r.conclusion),
      );
      const other = items.find((r) => r.conclusion !== 'success');
      return {
        text:
          'Actions · ' +
          (failed ? 'failed' : other ? other.conclusion || other.status.replaceAll('_', ' ') : 'passed'),
        failed: !!failed,
        url: (failed || other || items[0]).html_url,
      };
    }),
    read('deployment', async () => {
      const dep = await api(
        'deployments?sha=' + sha + '&per_page=1',
        '.[0] | select(. != null) | {id,environment,ref}',
      );
      if (!dep?.id || (branch !== '(detached)' && ![sha, branch, 'refs/heads/' + branch].includes(dep.ref)))
        return;
      const status = await api('deployments/' + dep.id + '/statuses?per_page=1', '.[0].state | @json');
      return {
        text: clean(dep.environment, 64) + ' · ' + (status || 'pending'),
        failed: ['failure', 'error'].includes(status),
        url: 'https://github.com/' + repo + '/deployments',
      };
    }),
  ]);
  return remote;
}

function projectMonitor(board, broadcast) {
  const dir = path.dirname(board);
  let cached = { trees: [], overlaps: [] },
    refreshed = 0,
    pending;
  const remotes = new Map();
  // Setup may write identical guidance in several checkouts. Keep real differences visible.
  function identicalSetupFile(file, dirs) {
    const setupFiles = [
      'AGENTS.md',
      'AGENTS.override.md',
      'CLAUDE.md',
      '.gitignore',
      '.codex/hooks.json',
      '.claude/settings.json',
      '.claude/settings.local.json',
    ];
    if (!setupFiles.includes(file)) return false;
    try {
      const values = dirs.map((root) => {
        const name = path.join(root, file);
        if (real(path.dirname(name)) !== path.dirname(name)) return null;
        const stat = fs.lstatSync(name);
        if (!stat.isFile() || stat.size > 262144) return null;
        return fs.readFileSync(name);
      });
      return values.every((value) => value && value.equals(values[0]));
    } catch {
      return false;
    }
  }
  async function inspect() {
    const paths = roots(await git(dir, ...list)).filter((root) => fs.existsSync(path.join(root, '.git')));
    const observed = await Promise.allSettled(paths.map(checkout));
    const trees = observed.filter((t) => t.status === 'fulfilled').map((t) => t.value);
    if (!trees.length) throw Error('No readable checkout');
    const owners = new Map();
    for (const tree of trees) {
      for (const file of tree.files) {
        if (!owners.has(file)) owners.set(file, []);
        owners.get(file).push(tree.id);
      }
      tree.files = tree.files.slice(0, 80);
    }
    const pathsById = new Map(paths.flatMap((dir, i) => (observed[i].value ? [[observed[i].value.id, dir]] : [])));
    const overlaps = [...owners]
      .filter(
        ([file, ids]) =>
          ids.length > 1 &&
          !identicalSetupFile(
            file,
            ids.map((id) => pathsById.get(id)),
          ),
      )
      .map(([file, ids]) => ({ file, ids }));
    const origin = await git(dir, 'remote', 'get-url', 'origin').catch(() => '');
    const repo = origin
      .trim()
      .match(
        /^(?:https:\/\/github\.com\/|git@github\.com:|ssh:\/\/git@github\.com\/)([\w.-]+\/[\w.-]+?)(?:\.git)?$/i,
      )?.[1];
    cached = { trees, overlaps, stale: trees.length !== paths.length, repo };
  }
  return async (localOnly = false) => {
    // A single checkout has no other worker paths to compare. Leave status to the visible dashboard.
    if (
      localOnly &&
      !fs.existsSync(path.join(dir, '.git', 'worktrees')) &&
      fs.statSync(path.join(dir, '.git'), { throwIfNoEntry: false })?.isDirectory()
    )
      return { trees: [], overlaps: [] };
    if (!fs.existsSync(path.join(dir, '.git'))) return { trees: [], overlaps: [] };
    if (Date.now() - refreshed > (localOnly ? 1000 : 10000)) {
      pending ||= inspect()
        .catch(() => {
          cached.stale = true;
        })
        .finally(() => {
          refreshed = Date.now();
          pending = null;
        });
      await pending;
    }
    const { repo, trees, ...rest } = cached;
    if (localOnly || !repo || rest.stale) return { trees, ...rest };
    const enriched = trees.map((tree) => {
      if (!/^[0-9a-f]{40,64}$/.test(tree.sha)) return tree;
      const key = [repo, tree.branch, tree.sha].join(':');
      const entry = remotes.get(key) || {};
      if (!entry.at || Date.now() - entry.at >= 120000) {
        entry.at = Date.now();
        remotes.set(key, entry);
        github(dir, repo, tree, entry.data).then((data) => {
          entry.data = data;
          if (Object.keys(data).length) broadcast('activity');
        });
      }
      return { ...tree, remote: entry.data };
    });
    for (const key of remotes.keys()) if (Date.now() - remotes.get(key).at > 600000) remotes.delete(key);
    return { trees: enriched, ...rest };
  };
}

// Host events prove only when a session was seen. They never create a task report.
export function sessionKey(dir, session) {
  return digest(projectKey(dir) + ':' + session);
}

export function localActivity(board, broadcast, save) {
  const legacy = path.join(board, '.board-local.json');
  let file = legacy;
  let source = legacy;
  // Keep new presence data outside the worktree, even during a broad git add.
  try {
    const git = (...args) => execFileSync('git', args, { ...options(board), stdio: ['ignore', 'pipe', 'pipe'] });
    const dir = git('rev-parse', '--absolute-git-dir').trim();
    file = path.join(dir, 'shaughv-tasks-' + projectKey(real(board)) + '.json');
    source = file;
    if (!fs.existsSync(file) && fs.lstatSync(legacy, { throwIfNoEntry: false })?.isFile() &&
        !git('ls-files', '--', '.board-local.json').trim()) source = legacy;
  } catch { /* Non-Git boards use their ignored local file. */ }
  let state = { sessions: {}, delivered: {} };
  try {
    const stored = JSON.parse(fs.readFileSync(source, 'utf8'));
    if (stored.sessions && stored.delivered) state = stored;
  } catch {
    /* local cache is optional */
  }
  const monitor = projectMonitor(board, broadcast);
  const persist = () => save(file, Buffer.from(JSON.stringify(state)));
  function update(input) {
    const { key, task, tree, action } = input;
    if (action === 'auto-open') {
      if (input.enabled !== undefined) {
        if (typeof input.enabled !== 'boolean') throw Error('Invalid automatic opening preference');
        save(file, Buffer.from(JSON.stringify({ ...state, autoOpen: input.enabled })));
        state.autoOpen = input.enabled;
      }
      return { autoOpen: state.autoOpen === true };
    }
    if (action === 'checkins') {
      const checkins = Object.values(state.sessions)
        .filter((s) => !s.ended && (!task || s.task === task))
        .map((s) => ({
          task: s.task, by: s.by, update: s.history[0]?.entry, at: s.at, seen: s.seen,
          self: s.key === key, sameCheckout: s.tree === tree,
        }));
      return { checkins };
    }
    if (action === 'home') {
      if (input.home === undefined) return { home: state.home || 'overview' };
      if (!['overview', 'tasks', 'agents'].includes(input.home)) throw Error('Invalid starting view');
      save(file, Buffer.from(JSON.stringify({ ...state, home: input.home })));
      state.home = input.home;
      broadcast('home');
      return { home: state.home };
    }
    if (!/^[a-f0-9]{24}$/.test(key) || !/^[a-f0-9]{24}$/.test(tree)) throw Error('Invalid session');
    const now = Date.now();
    const prev = state.sessions[key];
    if (action === 'seen') {
      if (!prev || prev.ended || now - (prev.seen || 0) < 15000) return {};
      prev.seen = now;
    } else if (action === 'checkout' || action === 'complete') {
      if (action === 'complete') {
        if (prev && !prev.ended && prev.task === task && input.text) {
          prev.at = now;
          prev.history = [{ at: now, entry: clean(input.text, 360) }, ...prev.history].slice(0, 8);
        }
        for (const session of Object.values(state.sessions))
          if (session.task === task && !session.ended) session.ended = now;
      } else if (prev && !prev.ended && prev.task === task) {
        prev.ended = now;
        if (input.text) {
          prev.at = now;
          prev.history = [{ at: now, entry: clean(input.text, 360) }, ...prev.history].slice(0, 8);
        }
      } else return { ended: false };
    } else if (
      action === 'checkin' ||
      (prev && !prev.ended && prev.task === task && ['comment', 'result'].includes(action))
    ) {
      if (!/^[a-z0-9]{2,8}$/.test(task) || !input.by || !input.text) throw Error('Supply task, author and update');
      const entry = clean(input.text, 360);
      const history = prev?.task === task ? [...prev.history] : [];
      history.unshift({ at: now, entry });
      state.sessions[key] = {
        key,
        task,
        tree,
        by: clean(input.by, 64),
        seen: prev?.seen,
        at: now,
        history: history.slice(0, 8),
      };
    } else return {};
    state.sessions = Object.fromEntries(
      Object.entries(state.sessions)
        .sort((a, b) => b[1].at - a[1].at)
        .slice(0, 100),
    );
    persist();
    broadcast('activity');
    return action === 'checkout' ? { ended: true } : {};
  }
  async function notice({ key, tree }) {
    if (!/^[a-f0-9]{24}$/.test(key) || !/^[a-f0-9]{24}$/.test(tree)) return {};
    const { overlaps, trees, stale } = await monitor(true);
    if (stale) return {};
    const notes = [];
    const current = new Set();
    for (const { file, ids } of overlaps) {
      const event = digest(JSON.stringify([file, ids]));
      current.add(event);
      if (!ids.includes(tree)) continue;
      const delivered = (state.delivered[event] ||= []);
      if (delivered.includes(key)) continue;
      delivered.push(key);
      if (delivered.length > 100) delivered.shift();
      const others = trees.filter((t) => t.id !== tree && ids.includes(t.id)).map((t) => t.branch);
      notes.push(clean(file, 120) + ' also changed on ' + clean(others.join(', '), 100));
    }
    let changed = notes.length > 0;
    for (const event of Object.keys(state.delivered))
      if (!current.has(event)) {
        delete state.delivered[event];
        changed = true;
      }
    if (changed) persist();
    return notes.length ? { overlap: notes.slice(0, 3), ...(notes.length > 3 && { more: notes.length - 3 }) } : {};
  }
  return {
    get autoOpen() {
      return state.autoOpen === true;
    },
    get home() {
      return state.home;
    },
    update,
    notice,
    async get() {
      const project = await monitor();
      return { ...project, home: state.home, sessions: Object.values(state.sessions) };
    },
  };
}

export function sessionInfo(origin, name) {
  const dir = real(origin);
  return { tree: projectKey(dir), key: sessionKey(dir, name) };
}
