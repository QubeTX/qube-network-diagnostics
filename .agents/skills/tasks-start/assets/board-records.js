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

  function append(markdown, kind, message, author) {
    const heading = { comment: 'Comments', result: 'Results', criterion: 'Verification' }[kind];
    if (!heading || !message.trim()) throw Error('Enter a message.');
    const line = message.trim().replace(/\s+/g, ' ');
    const by = String(author || '')
      .trim()
      .replace(/\s+/g, ' ');
    if (kind !== 'criterion' && !by) throw Error('Supply the human or agent name.');
    const entry =
      kind === 'criterion' ? '- [ ] ' + line : '- ' + new Date().toISOString() + ' — ' + by + ' — ' + line;
    const nl = markdown.includes('\r\n') ? '\r\n' : '\n';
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
        lines(kind).flatMap((line) => {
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
  globalThis.ShaughvTaskRecords = Object.freeze({ sections, append, compact });
})();
