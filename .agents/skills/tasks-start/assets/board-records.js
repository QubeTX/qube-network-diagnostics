// Shared by the direct-file dashboard and the Node agent client.
(() => {
  function sections(markdown) {
    const result = [];
    let fence = '';
    for (const match of markdown.matchAll(/^([^\r\n]+)\r?$/gm)) {
      const line = match[1];
      const delimiter = line.match(/^\s*(`{3,}|~{3,})/);
      if (delimiter) {
        if (!fence) fence = delimiter[1];
        else if (delimiter[1][0] === fence[0] && delimiter[1].length >= fence.length) fence = '';
        continue;
      }
      const heading = !fence && line.match(/^##\s+(.+?)\s*$/);
      if (heading) {
        if (result.length) result.at(-1).end = match.index;
        result.push({ name: heading[1], start: match.index, end: markdown.length });
      }
    }
    return result;
  }

  // Keep technical notes available to agents, including when a human edits the record.
  const agentOnly = name => /^(?:(?:(?:agent|technical) )?(?:evidence|metadata)|technical details|details for agents)$/i.test(name.trim());
  function splitRecord(markdown) {
    let visible = '', hidden = '', offset = 0;
    for (const part of sections(markdown)) {
      if (!agentOnly(part.name)) continue;
      visible += markdown.slice(offset, part.start);
      hidden += markdown.slice(part.start, part.end);
      offset = part.end;
    }
    return { visible: visible + markdown.slice(offset), hidden };
  }

  function editVisible(markdown, draft) {
    const { visible, hidden } = splitRecord(markdown);
    if (splitRecord(draft).hidden) throw Error('Choose a different heading. That heading is reserved for agent notes.');
    if (!hidden) return draft;
    if (visible.replace(/\r\n/g, '\n') === draft) return markdown;
    const combined = draft.trimEnd() + (draft.trim() ? '\n\n' : '') + hidden;
    if (splitRecord(combined).hidden !== hidden) throw Error('Close the open code block before saving.');
    return combined;
  }

  function append(markdown, kind, message, author) {
    const heading = { comment: 'Comments', result: 'Results', evidence: 'Evidence', criterion: 'Verification' }[kind];
    if (!heading || !message.trim()) throw Error('Enter a message.');
    const nl = markdown.includes('\r\n') ? '\r\n' : '\n';
    const line = kind === 'criterion' ? message.trim().replace(/\s+/g, ' ')
      : message.trim().split(/\r?\n|\r/).map((s, i) => (i && s.trim() ? '  ' : '') + s.trimEnd()).join(nl);
    const by = String(author || '')
      .trim()
      .replace(/\s+/g, ' ');
    if (kind !== 'criterion' && !by) throw Error('Supply the human or agent name.');
    const entry =
      kind === 'criterion' ? '- [ ] ' + line : '- ' + new Date().toISOString() + ' — ' + by + ' — ' + line;
    const block = sections(markdown).find((s) => s.name.toLowerCase() === heading.toLowerCase());
    const end = block?.end ?? markdown.length;
    const prefix = markdown.slice(0, end).replace(/(?:\r?\n)+$/, '');
    const tail = markdown.slice(end);
    return (
      prefix + (block ? nl : (prefix ? nl + nl : '') + '## ' + heading + nl) + entry + nl + (tail ? nl + tail : '')
    );
  }

  // A small default handoff for agents and the browser. Never rewrite the source.
  function compact(markdown) {
    const blocks = sections(markdown);
    const lines = (name) =>
      blocks
        .filter((s) => s.name.toLowerCase() === name)
        .flatMap((s) => markdown.slice(s.start, s.end).trim().split(/\r?\n/).slice(1).filter(Boolean));
    const updates = ['comments', 'results']
      .flatMap((kind) =>
        lines(kind).join('\n').replace(/\n[ \t]+/g, ' ').split('\n').flatMap((line) => {
          const match = line.match(/^- (\S+) — (.+?) — (.+)$/);
          const at = match && Date.parse(match[1]);
          return at ? [{ at, by: match[2].slice(0, 80), text: match[3].slice(0, 300), kind }] : [];
        }),
      )
      .sort((a, b) => b.at - a.at);
    const checks = lines('verification').filter((l) => /^- \[[ xX~]\]/.test(l));
    const open = checks.filter((l) => l.startsWith('- [ ]'));
    const status = lines('status').join(' ').slice(0, 360);
    const next = [...lines('next action'), ...lines('next steps')].join(' ').slice(0, 200);
    const activity = lines('activity').at(-1)?.slice(0, 200);
    const outcome = updates.find((e) => e.kind === 'results');
    const summary = [
      status,
      next,
      updates[0]?.text,
      outcome !== updates[0] && outcome?.text,
      !status &&
        !updates.length &&
        (activity ||
          markdown
            .slice(0, blocks[0]?.start ?? 200)
            .trim()
            .slice(0, 200)),
      ...open.slice(0, 3).map((l) => l.slice(0, 140)),
      open.length > 3 && '+' + (open.length - 3) + ' more open checks',
      lines('evidence').at(-1)?.slice(0, 180),
    ].filter(Boolean);
    return {
      updates: updates.slice(0, 4),
      checks: checks.length,
      open: open.length,
      summary: [...new Set(summary)].join('\n'),
    };
  }
  globalThis.ShaughvTaskRecords = Object.freeze({ sections, append, compact, agentOnly, splitRecord, editVisible });
})();
