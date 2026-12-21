// Live views share the dashboard's task model and its existing guarded editor.
function createProjectUI() {
  const el = (id) => document.getElementById(id);
  const esc = (value) => escapeHtml(String(value ?? ''));
  const homeViews = ['overview', 'tasks', 'agents'];
  const branchIcon =
    '<svg width="15" height="15" fill="none" stroke="currentColor" stroke-width="1.6" viewBox="0 0 24 24" aria-hidden="true"><path d="M6 3v12m12-6a9 9 0 0 1-9 9"/><circle cx="6" cy="18" r="3"/><circle cx="18" cy="6" r="3"/></svg>';
  let info = { sessions: [], recent: [], trees: [], overlaps: [] };
  let offline = false,
    pending = false,
    again = false,
    timer;
  const age = (time) => {
    const secs = Math.max(0, Math.round((Date.now() - time) / 1000));
    return secs < 60
      ? 'just now'
      : secs < 3600
        ? Math.floor(secs / 60) + 'm ago'
        : secs < 86400
          ? Math.floor(secs / 3600) + 'h ago'
          : Math.floor(secs / 86400) + 'd ago';
  };
  const when = (time) => '<time title="' + esc(new Date(time).toLocaleString()) + '">' + age(time) + '</time>';
  const branch = (tree) => (tree?.branch === '(detached)' ? tree.sha.slice(0, 8) : tree?.branch || tree?.name);
  function label(task) {
    if (task.checked) return 'Completed';
    if (isBlocked(task)) return 'Blocked';
    return sections.find((s) => s.id === task.section)?.name || task.section;
  }
  const link = (tab, text) => '<button class="jump" data-goto="' + tab + '">' + text + ' →</button>';
  const heading = (title, more = '') => '<div class="sum-head"><h2>' + title + '</h2>' + more + '</div>';
  const taskAttr = (t) => ' data-open="' + esc(t.id) + '"';
  function row(t, roomy) {
    const needs = unmetNeeds(t).map((id) => (taskById(id) ? '#' + id : 'missing #' + id));
    const state = isBlocked(t) && !t.checked ? 'blocked' : t.section;
    const check = info.checks?.[t.id];
    const details = [
      roomy && (t.note || t.subtasks.find(s => !s.checked)?.text),
      needs.length && !t.checked && 'Needs ' + needs.join(', '),
      check && (check.open ? check.open + ' open check' + (check.open === 1 ? '' : 's') : 'Checks resolved'),
    ].filter(Boolean);
    return (
      '<button class="work-row"' +
      taskAttr(t) +
      '><span class="mono">#' +
      esc(t.id) +
      '</span><span class="row-title">' +
      esc(t.title) +
      (details.length
        ? '<small class="' + (!needs.length ? 'neutral' : '') + '">' + esc(details.join(' · ')) + '</small>'
        : '') +
      '</span><span class="row-owner">' +
      esc(t.owner || 'Unassigned') +
      '</span><span class="stage" data-stage="' +
      esc(state) +
      '">' +
      esc(label(t)) +
      '</span></button>'
    );
  }
  function priority(all, shown) {
    const reviews = all.filter((t) => !t.checked && t.section === 'review' && !isBlocked(t));
    const waiting = (t) =>
      all.filter((other) => !other.checked && other.needs?.includes(t.id) && unmetNeeds(other).length === 1);
    const top = reviews.sort((a, b) => waiting(b).length - waiting(a).length)[0];
    if (!top) return '';
    shown.task = top;
    const downstream = waiting(top);
    const outcome = info.recent.find((e) => e.id === top.id && e.kind === 'results');
    shown.outcome = outcome;
    const why = downstream.length
      ? 'Unblocks “' +
        downstream[0].title +
        '”' +
        (downstream.length > 1 ? ' and ' + (downstream.length - 1) + ' more' : '')
      : '';
    const check = info.checks?.[top.id];
    return (
      '<section class="decision">' +
      icon('check-square', 21) +
      '<div><h2>' +
      esc(top.title) +
      '</h2>' +
      (outcome ? '<p>' + esc(outcome.text) + '</p>' : '') +
      (why ? '<p>' + esc(why) + '</p>' : '') +
      (check
        ? '<p>' +
          (check.total - check.open) +
          ' of ' +
          check.total +
          ' check' +
          (check.total === 1 ? '' : 's') +
          ' resolved</p>'
        : '') +
      '<button class="primary"' +
      taskAttr(top) +
      '>Review task →</button></div></section>'
    );
  }
  function recent(limit, shown) {
    const updates = info.recent
      .filter(
        (e) =>
          taskById(e.id) && onCurrentBoard(taskById(e.id)) &&
          e !== shown.outcome &&
          !shown.sessions.some(
            (s) => s.task === e.id && s.by === e.by && s.history.some((h) => h.entry.slice(0, 300) === e.text),
          ),
      )
      .slice(0, limit);
    if (!updates.length) return '';
    return (
      '<section>' +
      heading('Recent changes') +
      updates
        .map(
          (e) =>
            '<button class="event-row"' +
            taskAttr(taskById(e.id)) +
            '>' +
            when(e.at) +
            '<span>' +
            esc(e.by) +
            (e.kind === 'results' ? ' · ' : ' commented on ') +
            esc(taskById(e.id).title) +
            '<small>' +
            esc(e.text) +
            '</small></span></button>',
        )
        .join('') +
      '</section>'
    );
  }
  function overlaps() {
    if (!info.overlaps.length || offline) return '';
    const n = info.overlaps.length;
    return (
      '<details class="overlaps"><summary>' +
      icon('alert-triangle') +
      ' ' +
      (n === 1 ? 'Shared changes in ' + esc(info.overlaps[0].file) : n + ' files changed in multiple worktrees') +
      '</summary>' +
      info.overlaps
        .slice(0, 20)
        .map(
          ({ file, ids }) =>
            '<p>' +
            esc(file) +
            ' · ' +
            esc(
              info.trees
                .filter((t) => ids.includes(t.id))
                .map(branch)
                .join(', '),
            ) +
            '</p>',
        )
        .join('') +
      '</details>'
    );
  }
  function checkins(full, shown) {
    const sessions = info.sessions.filter(
      (s) =>
        taskById(s.task) &&
        (full || (!taskById(s.task).checked && !s.ended && Date.now() - Math.max(s.at, s.seen || 0) < 86400000)),
    );
    const collision = overlaps();
    if (!full && !sessions.length && !collision) return '';
    shown.sessions = sessions.slice(0, full ? 100 : 5);
    const cards = shown.sessions
      .map((s) => {
        const t = taskById(s.task);
        const tree = info.trees.find((tree) => tree.id === s.tree);
        const ended = s.ended || t.checked;
        const seen = ended ? 'Ended' : s.seen ? 'Seen ' + age(s.seen) : '';
        const key = sessions.some((x) => x.by === s.by && x.tree === s.tree && x.key !== s.key)
          ? ' · ' + s.key.slice(0, 5)
          : '';
        const history =
          full && s.history.length > 1
            ? '<details><summary>Earlier updates</summary>' +
              s.history
                .slice(1)
                .map((e) => '<p>' + when(e.at) + ' ' + esc(e.entry) + '</p>')
                .join('') +
              '</details>'
            : '';
        return (
          '<article class="agent-line"><div class="by"><strong>' +
          esc(s.by + key) +
          '</strong>' +
          (seen
            ? '<span class="' +
              (!ended && !offline && Date.now() - s.seen < 120000 ? 'present' : '') +
              '">' +
              seen +
              '</span>'
            : '') +
          (tree ? '<span class="mono">' + branchIcon + esc(branch(tree)) + '</span>' : '') +
          '<span class="reported">Updated ' +
          when(s.at) +
          '</span></div><button class="text-action"' +
          taskAttr(t) +
          '>#' +
          esc(t.id) +
          ' · ' +
          esc(t.title) +
          '</button>' +
          '<p>' +
          esc(s.history[0]?.entry) +
          '</p>' +
          history +
          '</article>'
        );
      })
      .join('');
    return (
      '<section class="checkins">' +
      (cards || collision ? heading('Agent check-ins', full ? '<button class="jump" data-brief>Agent brief →</button>' : link('agents', 'History')) : '') +
      collision +
      (cards || (full ? '<div class="quiet-state"><h2>No agents have checked in</h2>' +
        '<button data-brief>Prepare agent brief</button></div>' : '')) +
      '</section>'
    );
  }
  function gitPanel() {
    const menu = el('repoMenu');
    menu.hidden = !info.trees.length;
    if (menu.hidden) return;
    const t = info.trees[0],
      several = info.trees.length > 1;
    const summary = menu.querySelector('summary');
    const title = several ? info.trees.length + ' worktrees' : branch(t);
    const failed = info.trees.some((tree) => tree.remote?.ci?.failed || tree.remote?.deployment?.failed);
    summary.setAttribute('aria-label', 'Repository status, ' + title);
    summary.innerHTML =
      branchIcon +
      '<span>' +
      esc(title) +
      '</span>' +
      (offline || info.stale
        ? '<b>Stale</b>'
        : failed
          ? '<b>Check failed</b>'
          : !several && t.count
            ? '<small>' + t.count + ' changed</small>'
            : '') +
      icon('chevron-down', 12);
    el('repoInfo').innerHTML = info.trees
      .map((tree) => {
        const remote = tree.remote || {};
        const checks = ['pr', 'ci', 'deployment']
          .map((k) => remote[k])
          .filter(Boolean)
          .map((x) => {
            const text = esc(x.text) + (x.stale || offline || info.stale ? ' · stale' : '') + ' · ' + age(x.at);
            return /^https:\/\/github\.com\//.test(x.url)
              ? '<a href="' + esc(x.url) + '" target="_blank" rel="noopener noreferrer">' + text + '</a>'
              : '<p>' + text + '</p>';
          })
          .join('');
        return (
          '<div><strong>' +
          esc(branch(tree)) +
          '</strong> <span class="mono">' +
          esc(tree.sha === '(initial)' ? '' : tree.sha.slice(0, 8)) +
          '</span>' +
          (several ? '<p>' + esc(tree.name) + '</p>' : '') +
          checks +
          (tree.count
            ? '<details data-tree="' +
              esc(tree.id) +
              '"><summary>' +
              tree.count +
              ' local change' +
              (tree.count === 1 ? '' : 's') +
              '</summary>' +
              tree.files.map((f) => '<p class="mono">' + esc(f) + '</p>').join('') +
              (tree.count > tree.files.length ? '<p>Showing first 80 files</p>' : '') +
              '</details>'
            : '<p>No local changes</p>') +
          '</div>'
        );
      })
      .join('');
  }
  function connected() {
    const items = info.trees.filter(
      (tree) => Object.keys(tree.remote || {}).length || info.trees.length <= 3 || tree.count,
    );
    if (!items.length) return '';
    return (
      '<section>' +
      heading('Repository') +
      items
        .map((tree) => {
          const links = ['pr', 'ci', 'deployment']
            .map((k) => tree.remote?.[k])
            .filter(Boolean)
            .map((x) => {
              const text = esc(x.text) + (offline || x.stale || info.stale ? ' · stale' : '');
              return /^https:\/\/github\.com\//.test(x.url)
                ? '<a class="' +
                    (x.failed ? 'failure' : '') +
                    '" href="' +
                    esc(x.url) +
                    '" target="_blank" rel="noopener noreferrer">' +
                    text +
                    '</a>'
                : text;
            });
          return (
            '<div class="repo-line"><button class="text-action" data-repo>' +
            branchIcon +
            esc(branch(tree)) +
            ' <span class="mono">' +
            esc(tree.sha === '(initial)' ? '' : tree.sha.slice(0, 8)) +
            '</span></button>' +
            (tree.count
              ? '<span>' + tree.count + ' local change' + (tree.count === 1 ? '' : 's') + '</span>'
              : '<span>No local changes</span>') +
            '<div>' +
            links.join(' &nbsp; ') +
            '</div></div>'
          );
        })
        .join('') +
      '</section>'
    );
  }
  function paint() {
    if (activeMainTab === 'tasks') {
      // Update the existing cards without disturbing a drag, edit or scroll position.
      for (const card of el('board').querySelectorAll('.task-card[data-id]')) {
        const update = info.recent.find(e => e.id === card.dataset.id);
        let preview = card.querySelector('.card-update');
        if (!update || card.querySelector('.card-note')) {
          preview?.remove();
          continue;
        }
        if (!preview) {
          preview = document.createElement('p');
          preview.className = 'card-update';
          card.querySelector('.card-byline')?.before(preview);
        }
        if (preview.textContent !== update.text) preview.textContent = update.text;
      }
      return;
    }
    const full = activeMainTab === 'agents';
    if (!full && activeMainTab !== 'overview') return;
    const panel = el(activeMainTab + 'Panel');
    const all = allTasks().filter(onCurrentBoard);
    const open = all.filter((t) => !t.checked);
    const rank = (t) => (isBlocked(t) ? 2 : ({ review: 0, active: 1, 'to-do': 3, backlog: 5 }[t.section] ?? 4));
    const shown = { sessions: [] };
    const focus = priority(all, shown);
    const rows = (
      open.length ? open.filter((t) => t !== shown.task).sort((a, b) => rank(a) - rank(b)) : all
    ).slice(0, 8);
    const idle = !all.length;
    const empty = '<section class="quiet-state"><h2>' + (archivedAtOpen.size ? 'All caught up' : 'No tasks yet') +
      '</h2><div><button class="primary" data-create>New task</button>' +
      (archivedAtOpen.size ? '<button data-archive>View archive</button>' : '') + '</div></section>';
    const next = idle ? empty :
      focus && !rows.length
        ? ''
        : '<section class="task-preview">' +
          heading('Tasks', link('tasks', 'Open board')) +
          rows.map(t => row(t, rows.length <= 4)).join('') +
          '</section>';
    const reports = checkins(full, shown);
    const feed = recent(full ? 12 : 5, shown);
    const small = rows.length <= 3 && !focus && !idle;
    const left = full ? reports : focus + next + (small ? feed : '');
    const right = full ? focus + (feed || (!idle ? next : connected()))
      : reports + connected() + (small ? '' : feed);
    el('addFromHome').hidden = full || idle;
    panel.classList.toggle('quiet', full ? !shown.sessions.length && !focus && !feed && rows.length < 4 : idle && !reports);
    const html =
      (offline ? '<p role="status">Project updates unavailable. Showing saved information.</p>' : '') +
      '<div class="summary-grid' +
      (right ? '' : ' solo') +
      '"><div class="summary-stack">' +
      left +
      '</div>' +
      (right ? '<div class="summary-stack">' + right + '</div>' : '') +
      '</div>';
    if (panel.dataset.ready && panel._last === html) return;
    // Preserve open disclosures and keyboard focus across server-sent changes.
    const key = (n) =>
      n.dataset.open ||
      n.dataset.goto ||
      n.closest('.agent-line')?.querySelector('[data-open]')?.dataset.open ||
      '';
    const current = document.activeElement;
    const wanted = panel.contains(current) ? key(current) : null;
    const opened = [...panel.querySelectorAll('details[open] summary')].map(key);
    panel.innerHTML = html;
    panel.dataset.ready = 'true';
    panel._last = html;
    for (const n of panel.querySelectorAll('summary')) if (opened.includes(key(n))) n.parentElement.open = true;
    if (wanted !== null)
      [...panel.querySelectorAll('button,summary')]
        .find((n) => key(n) === wanted && n.tagName === current.tagName)
        ?.focus({ preventScroll: true });
  }
  async function refresh() {
    if (sourceMismatch) return;
    if (pending) {
      again = true;
      return;
    }
    pending = true;
    try {
      const res = await fetch('/api/project', {
        headers: serverWriteHeaders(),
        cache: 'no-store',
        signal: AbortSignal.timeout(10000),
      });
      verifyServerResponse(res);
      if (!res.ok) throw Error();
      info = await res.json();
      offline = false;
    } catch {
      offline = true;
    } finally {
      pending = false;
      if (again) {
        again = false;
        clearTimeout(timer);
        timer = setTimeout(refresh, 250);
      }
    }
    if (!el('repoMenu').open) gitPanel();
    paint();
  }
  let savingHome = false;
  async function applyHome(home) {
    if (!homeViews.includes(home)) return;
    info.home = home;
    el('homeOptions').dataset.pref = home;
    el('welcome').hidden = true;
    el('settingsMenu').open = false;
    choices();
    await switchMainTab(home);
  }
  async function syncHome() {
    if (savingHome || sourceMismatch) return;
    try {
      const response = await fetch('/api/ping', { cache: 'no-store' });
      verifyServerResponse(response);
      const { home } = await response.json();
      if (!savingHome && homeViews.includes(home)) {
        // Don't interrupt an open editor when the default changes from another client.
        if (tmTask || hasChanges || document.activeElement?.matches('input, textarea, [contenteditable]')) {
          info.home = home;
          el('welcome').hidden = true;
          choices();
        } else await applyHome(home);
      }
    } catch { /* A reconnect or reload reads the saved preference again. */ }
  }
  async function setHome(home) {
    if (savingHome) return;
    savingHome = true;
    try {
      const response = await fetch('/api/activity', {
        method: 'POST',
        headers: serverWriteHeaders('application/json'),
        body: JSON.stringify({ action: 'home', home }),
      });
      verifyServerResponse(response);
      if (!response.ok) throw Error();
      await applyHome(home);
    } catch {
      showStatus('Could not save starting view');
    } finally {
      savingHome = false;
    }
  }
  function choices() {
    for (const id of ['firstChoices', 'defaultChoices']) {
      const group = el(id);
      group.innerHTML = homeViews
        .map(
          (view) =>
            '<button data-home="' +
            view +
            '" aria-pressed="' +
            (view === (info.home || 'overview')) +
            '">' +
            el(view + 'TabBtn').textContent +
            '</button>',
        )
        .join('');
      group.onclick = (e) => {
        const home = e.target.dataset.home;
        if (!home) return;
        setHome(home);
      };
    }
  }
  async function create() {
    await switchMainTab('tasks');
    if (activeMainTab === 'tasks' && !tmTask) showTaskComposer();
  }
  function start() {
    for (const id of ['overviewTabBtn', 'agentsTabBtn', 'homeOptions', 'addMilestone']) el(id).hidden = false;
    el('keepHome').onclick = () => setHome('overview');
    el('addFromHome').onclick = create;
    el('addMilestone').onclick = async () => {
      await switchMainTab('tasks');
      if (tmTask) return;
      railCollapsed = false;
      renderMilestoneRail();
      startAddingMilestone();
    };
    for (const panel of document.querySelectorAll('.summary-panel'))
      panel.onclick = (e) => {
        const btn = e.target.closest('button');
        if (!btn) return;
        const task = taskById(btn.dataset.open);
        if (task) openTaskModal(task);
        else if (btn.dataset.goto) switchMainTab(btn.dataset.goto);
        else if (btn.hasAttribute('data-create')) create();
        else if (btn.hasAttribute('data-brief')) openRecordEditor('brief');
        else if (btn.hasAttribute('data-archive')) el('openArchive').click();
        else if (btn.hasAttribute('data-repo'))
          setTimeout(() => el('repoMenu').querySelector('summary').click(), 0);
      };
    el('repoMenu').addEventListener('toggle', () => {
      if (!el('repoMenu').open) gitPanel();
    });
    document.addEventListener('visibilitychange', () => {
      if (!document.hidden) refresh();
    });
    setInterval(() => {
      if (!document.hidden) refresh();
    }, 30000);
    const pref = el('homeOptions').dataset.pref;
    info.home = pref;
    choices();
    el('welcome').hidden = homeViews.includes(pref);
    refresh();
    return switchMainTab(homeViews.includes(pref) ? pref : 'overview');
  }
  return { start, refresh, paint, syncHome };
}

// The set of completed cards put away is fixed when this page opens. A Git
// commit or another worker's edit must never remove cards from the current tab.
async function prepareArchive() {
  const el = id => document.getElementById(id);
  const dialog = el('archiveDialog'), search = el('archiveSearch'), list = el('archiveList');
  const record = el('archiveRecord'), back = el('archiveBack'), original = el('archiveOriginal');
  let entries = [], selected = null, request = 0;
  async function read(query) {
    const response = await fetch('/api/archive' + query, { cache: 'no-store', headers: serverWriteHeaders() });
    verifyServerResponse(response);
    if (!response.ok) throw Error('Could not read the archive.');
    return response.json();
  }
  function render() {
    list.replaceChildren();
    const words = search.value.toLowerCase().trim().split(/\s+/);
    for (const entry of entries) {
      const haystack = ('#' + entry.id + ' ' + entry.title).toLowerCase();
      if (!words.every(word => haystack.includes(word))) continue;
      const button = document.createElement('button');
      const title = document.createElement('span'), date = document.createElement('span');
      title.textContent = entry.title || '#' + entry.id;
      date.textContent = (entry.time ? new Date(entry.time).toLocaleDateString() + '  ' : '') + '#' + entry.id;
      button.append(title, date);
      button.onclick = () => showRecord(entry, button);
      list.append(button);
    }
    if (!list.childElementCount) list.textContent = entries.length ? 'No matches.' : 'No completed tasks yet.';
  }
  async function showRecord(entry, button) {
    const token = ++request;
    selected = button;
    list.hidden = search.hidden = true;
    record.hidden = back.hidden = false;
    el('archiveTitle').textContent = '#' + entry.id;
    record.textContent = 'Loading…';
    back.focus();
    try {
      const item = await read('?file=' + encodeURIComponent(entry.file));
      if (token !== request) return;
      el('archiveTitle').textContent = entry.title || '#' + entry.id;
      const line = item.markdown.split(/\r?\n/, 5)[4] || '';
      const note = line.replace(/^- \[[xX]\] \*\*.*?\*\*\s*-?\s*/, '')
        .replace(/\s*\((?:owner|ms|needs|agent)\s+[^)]+\)/gi, '').replace(/\s*#[a-z0-9]+\s*$/i, '').trim();
      const body = (line.startsWith('- [') && line.includes('**') && note ? note + '\n\n' : '') +
        ShaughvTaskRecords.splitRecord(item.markdown).visible
        .replace(/^# Task #[a-z0-9]+\r?\n\r?\n[^\r\n]*\r?\n\r?\n- \[[xX]\] [^\r\n]*\r?\n?/, '')
        .replace(/^- (\d{4}-\d\d-\d\dT\S+) — /gm, (_, iso) =>
          '- ' + new Date(iso).toLocaleString(undefined, {month:'short', day:'numeric', hour:'numeric', minute:'2-digit'}) + ' · ');
      const date = document.createElement('p');
      date.className = 'archive-date';
      date.textContent = (entry.time ? 'Completed ' + new Date(entry.time).toLocaleString() : 'Previously completed') + ' · #' + entry.id;
      record.innerHTML = renderTaskMarkdown(body);
      record.prepend(date);
      record.scrollTop = 0;
      const task = taskById(entry.id);
      original.hidden = !task || entries.find(e => e.id === entry.id) !== entry;
      original.onclick = () => { dialog.close(); openTaskModal(taskById(entry.id)); };
    } catch (e) { record.textContent = e.message; }
  }
  function showList() {
    request++;
    el('archiveTitle').textContent = 'Archive';
    original.hidden = record.hidden = back.hidden = true;
    list.hidden = search.hidden = false;
    if (selected?.isConnected) selected.focus();
    else search.focus();
  }
  search.oninput = render;
  back.onclick = showList;
  el('archiveClose').onclick = () => dialog.close();
  dialog.onclose = () => { request++; el('settingsMenu').querySelector('summary').focus(); };
  el('openArchive').hidden = false;
  el('openArchive').onclick = async () => {
    selected = null;
    search.value = '';
    entries = [];
    list.textContent = 'Loading…';
    dialog.showModal();
    showList();
    const token = request;
    try {
      const items = await read('');
      if (token !== request) return;
      entries = items;
      render();
    } catch (e) { list.textContent = e.message; }
  };
  try { archivedAtOpen = new Set(await read('?hidden')); }
  catch { /* Keep all cards visible if the archive is unavailable. */ }
}
