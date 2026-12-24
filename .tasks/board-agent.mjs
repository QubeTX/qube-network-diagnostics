import fs from 'node:fs';
import path from 'node:path';
import { listArchive, readArchive } from './board-archive.mjs';
import { execFileSync } from 'node:child_process';
import { randomBytes } from 'node:crypto';
import './board-records.js';
import { primaryProject, sessionInfo } from './board-project.mjs';

const usage = [
  'node .tasks/board-server.mjs agent <action>',
  'home [overview|tasks|agents]   show or set the default view',
  'auto-open [on|off]   show or set automatic opening for this board on this device (default off)',
  'checkins [ID]   read the latest local updates from checked-in agents',
  'archive [ID | FILE | --search WORDS]   recent completions or one full snapshot',
  'Check-ins stay local. Comments and result notes travel with tracked tasks.',
  'Use plain English for every task and update. Put technical details in evidence.',
  'Finish with the problem, how you checked it, why and what changed, and how you verified it.',
  'brief [ID] | checkin ID --by NAME --text UPDATE | checkout ID --by NAME [--text UPDATE]',
  'handoff [ID]   show open work and changed Git records to review before a commit',
  'Use --session KEY on task commands for distinct parallel sessions.',
  'read board | milestones | task ID | milestone ID | memory PATH | memory-tree',
  'delete milestone ID --revision HASH (detail record only)',
  'write <same document> --revision HASH < edited.md',
  'write board --revision HASH --complete ID --detail-revision HASH < edited.md',
  'write board --revision HASH --delete ID < edited.md',
  'create --title TITLE [--to SECTION] [--by NAME]',
  'claim ID --by NAME | move ID --to SECTION | complete ID | reopen ID',
  'comment ID --by NAME --text MESSAGE',
  'result ID --by NAME --text MESSAGE | finish ID --by NAME --text VERIFIED_RESULT',
  'evidence ID --by NAME --text TECHNICAL_DETAILS | criterion ID --text MESSAGE',
  'Use --file PATH instead of stdin for write, or for the text of a new entry.',
].join('\n');

// Read the index in the checkout that actually owns the live Markdown. The
// configured install mode alone cannot tell us whether anyone committed it.
function handoff(origin, id) {
  const root = primaryProject(origin);
  const git = (...args) => execFileSync('git', args, {
    cwd: root, encoding: 'utf8', windowsHide: true, timeout: 4000,
    stdio: ['ignore', 'pipe', 'pipe'], env: { ...process.env, GIT_OPTIONAL_LOCKS: '0' },
  });
  const info = root === origin ? {} : { sharedFrom: root };
  const index = '.tasks/TASKS.md';
  try {
    if (!git('ls-files', '-z', '--', index))
      return { ...info, records: 'local' };
    const files = [], conflicts = [];
    const status = git('status', '--porcelain=v2', '-z', '--branch', '--no-renames',
      '--untracked-files=all', '--', index, '.tasks/MILESTONES.md', '.tasks/tasks', '.tasks/milestones', '.tasks/archive');
    for (const line of status.split('\0')) {
      if (line.startsWith('# branch.head ')) info.branch = line.slice(14);
      if (line.startsWith('# branch.upstream ')) info.upstream = line.slice(18);
      const offset = { '1': 8, '?': 1, u: 10 }[line[0]];
      if (!offset) continue;
      const file = line.split(' ').slice(offset).join(' ');
      if (!/^\.tasks\/(?:TASKS|MILESTONES|(?:tasks|milestones)\/[a-z0-9]{2,32}|archive\/[a-z0-9]{2,32}--(?:[\dTZ-]+|import)--[a-f0-9]{16})\.md$/.test(file)) continue;
      if (line[0] === 'u') conflicts.push(file);
      else if (file === index || file === '.tasks/tasks/' + id + '.md' || file.startsWith('.tasks/archive/' + id + '--')) files.unshift(file);
      else files.push(file);
    }
    return {
      ...info, records: 'tracked', changed: files.slice(0, 12),
      ...(files.length > 12 && { moreChanged: files.length - 12 }),
      ...(conflicts.length && { conflicts: conflicts.slice(0, 6) }),
    };
  } catch {
    return { ...info, records: fs.existsSync(path.join(root, '.git')) ? 'unknown' : 'local' };
  }
}

export async function agent(argv, connect, origin) {
  let args = [...argv];
  const session = args.findIndex(
    (value, i) => value === '--session' && (i === 1 || !args[i - 1].startsWith('--')),
  );
  const explicit = session < 0 ? '' : args.splice(session, 2)[1];
  if (session >= 0 && !explicit) throw Error('Supply a session key.');
  const [action, id] = args;
  if (!action || action === 'help' || action === '--help') return { usage };
  if (action === 'archive') {
    const board = path.join(primaryProject(origin), '.tasks');
    if (id === '--search' ? !args[2] || args.length !== 3 : args.length > 2) throw Error(usage);
    return !id || id === '--search' ? { entries: listArchive(board, args[2], 10) } : readArchive(board, id);
  }
  const byIndex = args.findIndex((arg, i) => arg === '--by' && i % 2 === (args[0] === 'create' ? 1 : 0));
  const by = byIndex >= 0 ? args[byIndex + 1] : '';
  const identity = sessionInfo(
    origin,
    explicit || process.env.CODEX_THREAD_ID || process.env.CLAUDE_CODE_SESSION_ID || by || 'default',
  );
  const connection = await connect();
  const { url, boardId } = connection;
  const send = async (endpoint, data) => {
    const response = await fetch(new URL('/api/' + endpoint, url), {
      method: 'POST',
      headers: { 'X-Expected-Board-Id': boardId, 'Content-Type': 'application/json' },
      redirect: 'error',
      body: JSON.stringify({ ...identity, ...data }),
      signal: AbortSignal.timeout(5500),
    });
    if (!response.ok || response.headers.get('x-board-id') !== boardId)
      throw Error('Board coordination unavailable');
    return response.json();
  };
  const run = (words) => operate(words, async () => connection);
  if (action === 'auto-open') {
    if (args.length > 2 || (id !== undefined && !['on', 'off'].includes(id)))
      throw Error('Use auto-open [on|off].');
    const result = await send('activity', { action, enabled: id === undefined ? undefined : id === 'on' });
    if (typeof result.autoOpen !== 'boolean') throw Error('Update this board to use auto-open.');
    return result;
  }
  if (action === 'checkins') {
    if (args.length > 2 || (id !== undefined && !/^[a-z0-9]{2,8}$/.test(id)))
      throw Error('Use checkins [ID].');
    const result = await send('activity', { action, task: id });
    if (!Array.isArray(result.checkins)) throw Error('Update this board to read check-ins.');
    return result;
  }
  if (action === 'home') {
    const home = id?.toLowerCase();
    if (args.length > 2 || (id !== undefined && !['overview', 'tasks', 'agents'].includes(home)))
      throw Error('Use home [overview|tasks|agents].');
    return send('activity', { action: 'home', home });
  }
  let result, closureError;
  if (action === 'brief' || action === 'handoff') {
    if (id && !/^[a-z0-9]{2,8}$/.test(id)) throw Error('Supply a task ID.');
    if (args.length > 2) throw Error(usage);
    const git = action === 'handoff' ? handoff(origin, id) : undefined;
    if (git?.conflicts) return { git };
    const board = await run(['read', 'board']);
    let stage = '';
    const rows = [];
    let selected = false;
    const subtasks = [];
    for (const line of board.markdown.split(/\r?\n/)) {
      if (line.trim() && !/^\s/.test(line)) selected = false;
      if (selected && /^\s+- \[ \]/.test(line)) subtasks.push(line.trim().slice(0, 160));
      if (line.startsWith('## ')) stage = line.slice(3).replaceAll('**', '').trim();
      if (/^- \[[ xX]\]/.test(line) && (id ? line.trimEnd().endsWith('#' + id) : line.startsWith('- [ ]'))) {
        selected = !!id;
        rows.push({ stage, task: line.length > 240 ? line.slice(0, 222) + '… ' + line.slice(-12) : line });
      }
    }
    if (id) {
      if (!rows.length) throw Error('Task not found.');
      const detail = await run(['read', 'task', id]);
      result = {
        ...rows[0],
        ...(subtasks.length && { openSubtasks: subtasks.slice(0, 4), remaining: subtasks.length }),
        context: globalThis.ShaughvTaskRecords.compact(detail.markdown).summary,
      };
    } else {
      const rank = (r) => ({ review: 1, active: 2, 'to-do': 3 })[r.stage.toLowerCase()] || 4;
      result = { open: rows.length, tasks: rows.sort((a, b) => rank(a) - rank(b)).slice(0, 8) };
    }
    if (git) result.git = git;
  } else if (action === 'checkout' || action === 'checkin') {
    if (!/^[a-z0-9]{2,8}$/.test(id)) throw Error('Supply a task ID.');
    if (action === 'checkin' || args.length > 4) {
      const source = args.findIndex((arg, i) => i >= 2 && i % 2 === 0 && ['--file','--text'].includes(arg));
      if (!by?.trim() || args.length !== 6 || source < 0 || !args[source + 1]?.trim()) throw Error(usage);
      if (args[source] === '--file') args.splice(source, 2, '--text', fs.readFileSync(args[source + 1], 'utf8'));
      const board = action === 'checkin' ? await run(['read', 'board']) : null;
      if (board && !board.markdown.split(/\r?\n/).some(line => line.startsWith('- [ ]') && line.trimEnd().endsWith('#' + id)))
        throw Error('Check in on an open task.');
    }
    result = { ok: true, id, local: true };
  } else {
    if (action === 'finish') args[0] = 'result';
    if (['comment', 'result'].includes(args[0])) {
      const fileIndex = args.findIndex((arg, i) => i >= 2 && i % 2 === 0 && arg === '--file');
      if (fileIndex >= 0) args.splice(fileIndex, 2, '--text', fs.readFileSync(args[fileIndex + 1], 'utf8'));
    }
    // Only close against the task and board versions that accompanied the verified result.
    const board = action === 'finish' ? await run(['read', 'board']) : null;
    result = await run(args);
    if (board) {
      try {
        result = await operate(['complete', id], async () => connection, {
          board: board.revision,
          detail: result.revision,
        });
      } catch (error) {
        closureError = Error('Result saved. Check the task before retrying complete. ' + error.message);
      }
    }
  }
  if (['checkin', 'checkout', 'comment', 'result', 'complete', 'finish'].includes(action)) {
    const index = args.findIndex((arg, i) => i >= 2 && i % 2 === 0 && arg === '--text');
    const text = index < 0 ? '' : args[index + 1].replace(/\s+/g, ' ').trim().slice(0, 360);
    try {
      Object.assign(
        result,
        await send('activity', {
          action: closureError ? 'result' : action === 'finish' ? 'complete' : action,
          task: id,
          by,
          text,
        }),
      );
    } catch (error) {
      if (action === 'checkin' || action === 'checkout') throw error;
      result.activity = 'Session status unavailable';
    }
  }
  if (closureError) throw closureError;
  // Never fail a successful task write because a Git observation is unavailable.
  try {
    Object.assign(result, await send('notice', {}));
  } catch {
    /* optional */
  }
  return result;
}

async function operate(args, connect, certified) {
  const [action, resource, ...rest] = args;
  if (!action || action === 'help' || action === '--help') return { usage };
  const boardAction = ['claim', 'create', 'move', 'complete', 'reopen'].includes(action);
  if (action === 'create' && resource) rest.unshift(resource);
  const quick = boardAction || ['comment', 'result', 'evidence', 'criterion'].includes(action);
  if (action === 'delete' && resource !== 'milestone') throw Error(usage);
  if (!quick && !['read', 'write', 'delete'].includes(action)) throw Error(usage);
  const kind = quick ? (boardAction ? 'board' : 'task') : resource;
  let id = quick ? resource : ['task', 'milestone', 'memory'].includes(kind) ? rest.shift() : '';
  if (((quick && action !== 'create') || ['task', 'milestone'].includes(kind)) && !/^[a-z0-9]{2,8}$/.test(id))
    throw Error('Supply a task or milestone ID.');
  const endpoints = {
    board: '/api/tasks',
    milestones: '/api/milestones',
    'memory-tree': '/api/memory/tree',
    task: '/api/task?id=',
    milestone: '/api/milestone?id=',
    memory: '/api/memory/file?path=',
  };
  if (!Object.hasOwn(endpoints, kind) || (kind === 'memory-tree' && action !== 'read')) throw Error(usage);
  const allowed =
    action === 'delete'
      ? ['--revision']
      : action === 'write'
        ? ['--revision', '--file', ...(kind === 'board' ? ['--complete', '--detail-revision', '--delete'] : [])]
        : boardAction
          ? { claim: ['--by'], create: ['--by', '--title', '--to'], move: ['--to'], complete: [], reopen: [] }[
              action
            ]
          : quick
            ? ['--by', '--text', '--file']
            : [];
  const options = {};
  for (let i = 0; i < rest.length; i += 2) {
    if (!allowed.includes(rest[i]) || !rest[i + 1] || rest[i] in options) throw Error(usage);
    options[rest[i]] = rest[i + 1];
  }
  if (['write', 'delete'].includes(action) && !/^[a-f0-9]{64}$/.test(options['--revision'] || ''))
    throw Error('Read the document first and supply its revision.');
  const { url, boardId } = await connect();
  const address = new URL(
    endpoints[kind] + (['task', 'milestone', 'memory'].includes(kind) ? encodeURIComponent(id) : ''),
    url,
  );
  const request = async (options = {}, endpoint = address) => {
    const res = await fetch(endpoint, {
      ...options,
      redirect: 'error',
      headers: { 'X-Expected-Board-Id': boardId, ...options.headers },
    });
    if (res.headers.get('X-Board-Id') !== boardId) throw Error('The port is serving a different board.');
    if (res.status === 409 || res.status === 412)
      throw Error('Conflict. Re-read the current record and reconcile your edit.');
    if (!res.ok) throw Error('Board returned ' + res.status + ': ' + (await res.text()).slice(0, 400));
    return res;
  };
  const board = kind === 'board' || kind === 'milestones';
  const header = board ? 'X-Board-Revision' : 'X-Detail-Revision';
  let revision = options['--revision'];
  if (action === 'delete') {
    await request({ method: 'DELETE', headers: { 'X-Base-Revision': revision } });
    return { ok: true, resource: kind, id };
  }
  let markdown;
  if (action !== 'write') {
    const res = await request();
    if (kind === 'memory-tree') return res.json();
    markdown = await res.text();
    revision = res.headers.get(header);
    if (!revision) throw Error('Upgrade the board to enable revision-checked edits.');
    if (action === 'read') return { boardId, resource: kind, id, revision, markdown };
  }
  if (action === 'claim') {
    const owner = options['--by']?.trim();
    if (!owner || /[()\r\n]/.test(owner)) throw Error('Supply a single-line owner name.');
    const row = new RegExp('^- \\[ \\][^\\r\\n]*#' + id + '[ \\t]*(?=\\r?$)', 'gm');
    const matches = [...markdown.matchAll(row)];
    if (matches.length !== 1) throw Error('Expected one open task with this ID.');
    const current = matches[0][0].match(/\(owner\s+([^)]+)\)/i);
    if (current && current[1] !== owner) throw Error('Already assigned to ' + current[1] + '.');
    if (current) return { ok: true, id, owner, revision };
    markdown = markdown.replace(row, (line) =>
      line.replace(/#[a-z0-9]+\s*$/, () => '(owner ' + owner + ') #' + id),
    );
  } else if (boardAction) {
    const nl = markdown.includes('\r\n') ? '\r\n' : '\n';
    const lines = markdown.split(/\r?\n/);
    const headings = () =>
      lines
        .map((line, i) => ({ name: line.match(/^##\s+\*{0,2}(.+?)\*{0,2}\s*$/)?.[1], i }))
        .filter((h) => h.name);
    const stages = headings();
    const destination =
      options['--to'] ||
      (action === 'complete'
        ? stages.find((h) => /^(completed|done)$/i.test(h.name))?.name
        : stages.find((h) => /^to-do$/i.test(h.name))?.name ||
          stages.find((h) => !/^(completed|done)$/i.test(h.name))?.name);
    const target = stages.find((h) => h.name.toLowerCase() === destination?.toLowerCase());
    if (!target) throw Error('Choose an existing destination column.');
    const done = /^(completed|done)$/i.test(target.name);
    if (done && action !== 'complete') throw Error('Use complete to move a task into Completed.');
    let block;
    if (action === 'create') {
      const title = options['--title']?.trim(),
        owner = options['--by']?.trim();
      if (!title || /[\r\n]|\*\*/.test(title) || /[\r\n()]/.test(owner || ''))
        throw Error('Supply a single-line title and owner.');
      const milestones = await (await request({}, new URL('/api/milestones', url))).text();
      do {
        id = randomBytes(3).toString('hex');
      } while ((markdown + milestones).includes('#' + id));
      block = ['- [ ] **' + title + '**' + (owner ? ' (owner ' + owner + ')' : '') + ' #' + id];
    } else {
      const at = lines.findIndex((line) => /^- \[[ xX]\]/.test(line) && line.trimEnd().endsWith('#' + id));
      if (at < 0) throw Error('Task not found.');
      const checked = /^- \[[xX]\]/.test(lines[at]);
      if (checked !== (action === 'reopen'))
        throw Error(checked ? 'Reopen this task before moving it.' : 'Task is already open.');
      let end = at + 1;
      for (let cursor = end; cursor < lines.length; cursor++) {
        if (!lines[cursor].trim()) continue;
        if (!/^[ \t]+\S/.test(lines[cursor])) break;
        end = cursor + 1;
      }
      block = lines.splice(at, end - at);
      if (action === 'complete') {
        const detail = await request({}, new URL('/api/task?id=' + id, url));
        options['--complete'] = id;
        options['--detail-revision'] = detail.headers.get('X-Detail-Revision');
        if (certified && (certified.board !== revision || certified.detail !== options['--detail-revision']))
          throw Error('The board or task changed during verification.');
        block[0] = block[0].replace('- [ ]', '- [x]');
      }
      if (action === 'reopen')
        block[0] = block[0].replace(/^- \[[xX]\]/, '- [ ]').replace(/ \(done \d{4}-\d{2}-\d{2}\)/, '');
    }
    const column = headings().find((h) => h.name === target.name);
    lines.splice(column.i + 1, 0, ...block);
    markdown = lines.join(nl);
  } else if (quick) {
    const message = options['--file'] ? fs.readFileSync(options['--file'], 'utf8') : options['--text'] || '';
    markdown = globalThis.ShaughvTaskRecords.append(markdown, action, message, options['--by']);
  } else {
    if (!options['--file'] && process.stdin.isTTY) throw Error('Supply Markdown on stdin or use --file PATH.');
    markdown = fs.readFileSync(options['--file'] || 0, 'utf8');
  }
  const headers = {
    'Content-Type': 'text/markdown',
    [board && kind === 'board' ? 'X-Base-Board-Revision' : 'X-Base-Revision']: revision,
  };
  if (options['--complete']) {
    headers['X-Completion-Task-Id'] = options['--complete'];
    headers['X-Completion-Detail-Revision'] = options['--detail-revision'] || '';
  }
  if (options['--delete']) headers['X-Delete-Task-Id'] = options['--delete'];
  const res = await request({ method: 'POST', headers, body: markdown });
  return { ok: true, resource: kind, id, revision: res.headers.get(header) };
}
