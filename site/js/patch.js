// Draws a patch from `git diff` as plain lines, each with textContent.

/** A box that shows the patch, with git's own signs. */
export function drawPatch(text) {
  const box = document.createElement('section');
  box.className = 'patch';
  box.setAttribute('aria-label', 'git diff');
  const head = document.createElement('div');
  head.className = 'pane-head';
  head.textContent = 'git diff';
  const lines = document.createElement('div');
  lines.className = 'patch-lines';
  let inHeader = true;
  for (const line of text.replace(/\n$/, '').split('\n')) {
    const div = document.createElement('div');
    if (line.startsWith('@@')) { inHeader = false; div.className = 'p-hunk'; }
    else if (inHeader) div.className = 'p-meta';
    else if (line.startsWith('+')) div.className = 'p-add';
    else if (line.startsWith('-')) div.className = 'p-del';
    else if (line.startsWith('\\')) div.className = 'p-meta';
    div.textContent = line === '' ? ' ' : line;
    lines.append(div);
  }
  box.append(head, lines);
  return box;
}
