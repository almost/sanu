// Draws what `sanu --json` gives as two aligned panes, and lays it out again
// when the room for code changes. Every piece of text goes in with textContent.

import { explain } from './sanu.js';

// Šanû's command keeps lines within these, however wide the terminal is.
const NARROWEST = 10;
const WIDEST = 128;
// How long the width must hold still before Šanû lays the code out again.
const SETTLE_MS = 180;
// The fixed widths the reader can pick instead of fitting the pane.
const FIXED_WIDTHS = [40, 60, 80, 100];
// A run of unchanged rows folds away, but for this many rows of context next to
// each change, as git's patch keeps. Fewer hidden rows than FOLD_LEAST are not
// worth the row that stands for them.
const CONTEXT = 3;
const FOLD_LEAST = 2;

function el(tag, className, text) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text != null) node.textContent = text;
  return node;
}

// ---- reading the rows (as crates/cli/src/hunks.rs does) ----------------------

const LAYOUT_KINDS = new Set(['open', 'close', 'comma', 'space']);
const isBlank = (cell) => cell.text.trim() === '';

/** Whether some of this line is the same at the other end of a move. */
function hasMoved(cell) {
  return cell.moved != null && (cell.tokens.length === 0 || cell.tokens.some((t) => t.mark === 'moved'));
}

/** Whether all of this line changed. Brackets and commas may be there for the layout. */
function isWhole(cell) {
  return cell.tokens.every((t) => t.mark !== 'unchanged' || LAYOUT_KINDS.has(t.kind));
}

const rowChanged = (row) => [row.old, row.new].some((cell) => cell?.changed);

/** For each row, whether this side's line gets a sign. */
function signs(rows, side) {
  const signed = rows.map((row) => {
    const cell = row[side];
    if (!cell) return false;
    // A line that only lost something has no mark of its own.
    return cell.changed || (row.old != null && row.new != null && rowChanged(row));
  });
  // The formatter chooses blank lines, so they have no marks. Without a sign they
  // would cut a new function into pieces.
  const blankAlone = (row) => (row.old == null || row.new == null) && row[side] != null && isBlank(row[side]);
  let at = 0;
  while (at < rows.length) {
    if (!blankAlone(rows[at])) { at++; continue; }
    let end = at;
    while (end < rows.length && blankAlone(rows[end])) end++;
    if (signed[at - 1] && signed[end]) signed.fill(true, at, end);
    at = end;
  }
  return signed;
}

const sameLines = (a, b) => a?.first_line === b?.first_line && a?.last_line === b?.last_line;

/** For each row, the other end of the move that starts there on this side, or null. */
function startsOfMoves(rows, side) {
  let last = null;
  return rows.map((row) => {
    const moved = row[side]?.moved ?? null;
    if (!row[side]) return null;
    const start = moved && !sameLines(moved, last) ? moved : null;
    last = moved;
    return start;
  });
}

function range(lines) {
  return lines.first_line === lines.last_line
    ? `line ${lines.first_line}`
    : `lines ${lines.first_line}–${lines.last_line}`;
}

// ---- drawing one line ----------------------------------------------------------

/** The stretches to mark, as the command paints them: [{start, end, mark, space}]. */
function markedStretches(cell, side) {
  const moved = hasMoved(cell);
  if (cell.changed && isWhole(cell) && !moved && !isBlank(cell)) return null; // the whole line
  const stretches = [];
  for (const token of cell.tokens) {
    if (token.mark === 'unchanged') continue;
    const isMoved = token.mark === 'moved';
    const last = stretches.at(-1);
    // The space between two tokens that changed goes with them.
    if (last && last.isMoved === isMoved && cell.text.slice(last.end, token.start).trim() === '') {
      last.end = token.end;
    } else {
      stretches.push({ start: token.start, end: token.end, isMoved });
    }
  }
  return stretches
    .filter((s) => !s.isMoved)
    .map((s) => ({ ...s, mark: side === 'old' ? 'del' : 'ins', space: cell.text.slice(s.start, s.end).trim() === '' }));
}

/** The code of one line: tokens coloured by kind, and ins or del around what changed. */
function drawCode(cell, side, signed) {
  const code = el('span', 'code');
  const text = cell.text;
  // A line that moved in or out of a block has a quiet band over its leading whitespace.
  const indent = text.length - text.trimStart().length;
  const band = cell.indent_change ? indent : 0;
  // A wrapped line goes on under its own code, not under its indentation.
  if (indent) code.style.setProperty('--indent', indent);
  const stretches = signed ? markedStretches(cell, side) : [];
  const kinds = [];
  for (const token of cell.tokens) kinds.push(token);
  const cuts = new Set([0, text.length]);
  for (const t of kinds) { cuts.add(t.start); cuts.add(t.end); }
  for (const s of stretches ?? []) { cuts.add(s.start); cuts.add(s.end); }
  if (band > 0) cuts.add(band);
  const points = [...cuts].filter((n) => n >= 0 && n <= text.length).sort((a, b) => a - b);

  let holder = null;
  let holderStretch = null;
  for (let i = 0; i + 1 < points.length; i++) {
    const [from, to] = [points[i], points[i + 1]];
    if (from === to) continue;
    const stretch = stretches?.find((s) => s.start <= from && to <= s.end) ?? null;
    if (stretch !== holderStretch) {
      holderStretch = stretch;
      holder = stretch ? el(stretch.mark, stretch.space ? 'part space' : 'part') : null;
      if (holder) code.append(holder);
    }
    const token = kinds.find((t) => t.start <= from && to <= t.end);
    const piece = token && token.kind !== 'space' && token.kind !== 'text'
      ? el('span', `k-${token.kind}`, text.slice(from, to))
      : document.createTextNode(text.slice(from, to));
    if (to <= band) {
      const banded = el('span', 'depth-band');
      banded.append(piece);
      (holder ?? code).append(banded);
    } else {
      (holder ?? code).append(piece);
    }
  }
  return code;
}

function drawGutter(number, sign, depth) {
  const gutter = el('span', 'gutter');
  const mark = el('span', 'sign', sign ?? '');
  gutter.append(el('span', 'num', number ?? ''), mark);
  if (depth) {
    // The arrow takes the sign's place, unless an edit already has it. Screen readers get the words.
    const arrow = el('span', 'depth-sign', depth.arrow);
    arrow.title = depth.words;
    arrow.setAttribute('role', 'img');
    arrow.setAttribute('aria-label', depth.words);
    if (sign) arrow.classList.add('beside');
    (sign ? gutter : mark).append(arrow);
  }
  return gutter;
}

const COUNTS = ['', 'One level', 'Two levels', 'Three levels'];

/** The arrow, the words and the direction for a change of indentation level, or null. */
function depthOf(cell) {
  const change = cell?.indent_change;
  if (!change) return null;
  const more = change > 0;
  const count = Math.abs(change);
  const how = COUNTS[count] ?? `${count} levels`;
  return { arrow: more ? '→' : '←', cls: more ? 'deeper' : 'shallower', words: `${how} ${more ? 'deeper' : 'shallower'}` };
}

const SIGNS = {
  old: { plain: '−', moved: '<', cls: 'del', words: 'removed' },
  new: { plain: '+', moved: '>', cls: 'add', words: 'added' },
};

function drawLine(cell, side, signed, number) {
  if (!cell) {
    const line = el('div', 'line empty');
    line.append(drawGutter('', ''), el('span', 'code'));
    return line;
  }
  const kind = SIGNS[side];
  const moved = signed && hasMoved(cell);
  const line = el('div', 'line');
  let sign = '';
  if (signed) {
    line.classList.add(moved ? 'mov' : kind.cls);
    sign = moved ? kind.moved : kind.plain;
    if (!moved && cell.changed && isWhole(cell) && !isBlank(cell)) line.classList.add('whole');
    if (cell.changed && isBlank(cell)) {
      line.classList.add('blank');
      line.title = moved ? 'A blank line that moved' : `A blank line, ${kind.words}`;
    }
  }
  if (cell.first_line != null) line.dataset.line = cell.first_line;
  const depth = depthOf(cell);
  if (depth) line.classList.add(depth.cls);
  line.append(drawGutter(number, sign, depth), drawCode(cell, side, signed));
  return line;
}

function drawMoveNote(side, other, onFollow) {
  const line = el('div', 'line move-note');
  const link = el('button', 'move-link', `${side === 'old' ? 'To' : 'From'} ${range(other)}`);
  link.type = 'button';
  link.addEventListener('click', () => onFollow(side === 'old' ? 'new' : 'old', other.first_line));
  const code = el('span', 'code');
  code.append(link);
  line.append(drawGutter('', SIGNS[side].moved), code);
  return line;
}

function fillerLine() {
  const line = el('div', 'line');
  line.append(drawGutter('', ''), el('span', 'code'));
  return line;
}

/**
 * The lines of both panes, the same number in each so that rows stay level.
 * Returns {old, new} as arrays of elements, and for each place in them `plain`,
 * whether nothing on that row changed or moved, and `at`, the line it shows.
 */
function drawRows(rows, onFollow) {
  const out = { old: [], new: [], plain: [], at: [] };
  const signed = { old: signs(rows, 'old'), new: signs(rows, 'new') };
  const starts = { old: startsOfMoves(rows, 'old'), new: startsOfMoves(rows, 'new') };
  const lastNumber = { old: null, new: null };
  rows.forEach((row, at) => {
    if (starts.old[at] || starts.new[at]) {
      for (const side of ['old', 'new']) {
        out[side].push(starts[side][at] ? drawMoveNote(side, starts[side][at], onFollow) : fillerLine());
      }
      out.plain.push(false);
      out.at.push(null);
    }
    out.plain.push(!signed.old[at] && !signed.new[at]
      && ![row.old, row.new].some((cell) => cell?.changed || cell?.moved || cell?.indent_change));
    out.at.push(row.old?.first_line ?? row.new?.first_line ?? null);
    for (const side of ['old', 'new']) {
      const cell = row[side];
      // A line that the formatter broke over several rows has its number once.
      let number = null;
      if (cell?.first_line != null && cell.first_line !== lastNumber[side]) number = String(cell.first_line);
      if (cell) lastNumber[side] = cell.first_line ?? lastNumber[side];
      out[side].push(drawLine(cell, side, signed[side][at], number));
    }
  });
  return out;
}

// ---- folding unchanged lines -------------------------------------------------------

/**
 * The runs of plain rows to fold, as [{from, to, lines}], where rows from..to-1 hide
 * and `lines` is the first and last line they show. A result with no change folds
 * nothing, so that the reader still sees the file.
 */
function foldsFor(plain, at) {
  if (plain.every(Boolean)) return [];
  const folds = [];
  let start = 0;
  while (start < plain.length) {
    if (!plain[start]) { start++; continue; }
    let end = start;
    while (end < plain.length && plain[end]) end++;
    // No context at the top or bottom of the file, where there is no change to see.
    const from = start === 0 ? 0 : start + CONTEXT;
    const to = end === plain.length ? end : end - CONTEXT;
    if (to - from >= FOLD_LEAST) {
      const shown = at.slice(from, to).filter((n) => n != null);
      folds.push({ from, to, lines: shown.length ? [Math.min(...shown), Math.max(...shown)] : null });
    }
    start = end;
  }
  return folds;
}

function drawFold(count, onOpen, label) {
  const button = el('button', 'line fold');
  button.type = 'button';
  const words = `${count} unchanged lines`;
  button.append(drawGutter('', ''), el('span', 'code', `⋯ ${words}`));
  if (label) {
    button.setAttribute('aria-label', `Show ${words}`);
    button.setAttribute('aria-expanded', 'false');
  } else {
    // The other pane has the same button, so screen readers and the keyboard need only one.
    button.setAttribute('aria-hidden', 'true');
    button.tabIndex = -1;
  }
  button.addEventListener('click', onOpen);
  return button;
}

/**
 * Hides each long run of plain rows in both panes behind a row that opens it. The
 * same row goes in each pane, so rows stay level. `opened` holds the line ranges the
 * reader opened, which stay open when the panes are drawn again at another width.
 */
function fold(lines, opened, onOpen) {
  const overlaps = (range) => range && opened.some(([a, b]) => range[0] <= b && a <= range[1]);
  // Take the rows of every fold before any button goes in and moves them along.
  const folds = foldsFor(lines.plain, lines.at)
    .filter(({ lines: range }) => !overlaps(range))
    .map(({ from, to, lines: range }) => ({ range, hidden: { old: lines.old.slice(from, to), new: lines.new.slice(from, to) } }));
  for (const { range, hidden } of folds) {
    const buttons = [];
    const open = () => {
      if (range) opened.push(range);
      for (const side of ['old', 'new']) for (const line of hidden[side]) line.classList.remove('folded');
      for (const button of buttons) button.remove();
      onOpen();
    };
    for (const side of ['old', 'new']) {
      for (const line of hidden[side]) line.classList.add('folded');
      const button = drawFold(hidden[side].length, open, side === 'old');
      buttons.push(button);
      lines[side].splice(lines[side].indexOf(hidden[side][0]), 0, button);
    }
  }
}

// ---- the view ----------------------------------------------------------------------

/** The sentence above an unchanged result, or null when something changed. */
function verdict(result, identical) {
  if (result.not_shown) return null;
  const changed = result.rows.some(rowChanged);
  if (identical) return 'No changes';
  if (result.formatting_only && !changed) return 'Formatting only';
  if (!changed) return 'No changes';
  return null;
}

/**
 * Šanû's result for two texts, laid out to fit. Call show() with the texts; it
 * measures, asks the worker, and draws. A resize that changes the code columns
 * asks again. When the input has `layouts` (see loadLayouts in examples-data.js),
 * it draws those instead, and `sanu` may be null.
 *
 * A switch above the panes lets the reader pick a fixed width instead. The view
 * keeps that choice for every later show(), and a resize leaves it alone. A phone
 * has no room for one, so there the view always fits. `onPicked` hears the width
 * in force (null for Fit) whenever it may have changed.
 *
 * Lines too long for the pane wrap, and each row is as tall as its taller side.
 */
export class DiffView {
  constructor(host, sanu, { onStatus = () => {}, onError = null, onPicked = () => {} } = {}) {
    this.sanu = sanu;
    this.onStatus = onStatus;
    this.onError = onError;
    this.onPicked = onPicked;
    this.input = null;
    this.width = null;
    this.asked = 0;
    // null to fit the pane, or the columns a side the reader picked.
    this.fixed = null;
    // The fixed width the drawn layout has, or null when it fits.
    this.drawnFixed = null;
    this.narrow = matchMedia('(max-width: 640px)');

    this.root = el('div', 'sanu');
    this.notes = el('div', 'sanu-notes');
    this.panes = el('div', 'panes');
    this.pane = {};
    for (const [side, title] of [['old', 'Before'], ['new', 'After']]) {
      const pane = el('section', `pane ${side}`);
      pane.setAttribute('aria-label', title);
      const scroll = el('div', 'pane-scroll');
      const lines = el('div', 'lines');
      scroll.append(lines);
      pane.append(el('div', 'pane-head', title), scroll);
      this.panes.append(pane);
      this.pane[side] = { scroll, lines };
    }
    // One character of the code font, to turn pixels into columns.
    // It sits in a box of no size, so that it never widens the page.
    const probeBox = el('div', 'probe');
    this.probe = el('span', '', 'x'.repeat(100));
    probeBox.append(this.probe);
    this.columnsNote = el('span', 'columns-note');
    this.switch = el('div', 'width-switch');
    this.switch.setAttribute('role', 'group');
    this.switch.setAttribute('aria-label', 'Columns a side');
    this.buttons = [null, ...FIXED_WIDTHS].map((width) => {
      const button = el('button', '', width == null ? 'Fit' : String(width));
      button.type = 'button';
      button.dataset.width = width ?? 'fit';
      if (width != null) button.setAttribute('aria-label', `${width} columns a side`);
      button.setAttribute('aria-pressed', String(width === this.fixed));
      button.addEventListener('click', () => this.#choose(width));
      this.switch.append(button);
      return { width, button };
    });
    this.widthControl = el('div', 'width-control');
    this.widthControl.append(this.columnsNote, this.switch);
    this.root.append(this.notes, this.panes, probeBox);
    host.replaceChildren(this.root);

    // A new width wraps lines afresh, so rows are levelled at once, and laid out
    // again once the width holds still. A change of height alone does nothing.
    let timer = 0;
    let seen = 0;
    this.observer = new ResizeObserver(() => {
      const width = this.panes.clientWidth;
      if (width === seen) return;
      seen = width;
      requestAnimationFrame(() => this.#level());
      clearTimeout(timer);
      timer = setTimeout(() => this.#relayout(), SETTLE_MS);
    });
    this.observer.observe(this.panes);
  }

  /** The fixed width in force: the one picked, or null to fit, as on a phone. */
  get picked() {
    return this.narrow.matches ? null : this.fixed;
  }

  /** The width in pixels the panes need to show `columns` a side without wrapping. */
  roomFor(columns) {
    const charWidth = this.probe.getBoundingClientRect().width / 100 || 8;
    const digits = this.input?.digits ?? 2;
    // Each pane: its gutter, the code and a free column. Three borders.
    return 2 * (digits + 3 + columns + 1) * charWidth + 3;
  }

  /**
   * Makes each row as tall as its taller side, so that rows stay level where a line
   * wraps. Rows that match in both panes by place: drawRows and fold see to that.
   */
  #level() {
    const old = [...this.pane.old.lines.children];
    const new_ = [...this.pane.new.lines.children];
    // A wrapped line hangs at most a third of the code's width in, so that a deep line
    // in a narrow pane still has room.
    const scroll = this.pane.old.scroll;
    const gutter = scroll.querySelector('.gutter')?.getBoundingClientRect().width ?? 0;
    this.root.style.setProperty('--hang-most', `${Math.max(0, (scroll.clientWidth - gutter) / 3)}px`);
    for (const line of [...old, ...new_]) line.style.minHeight = '';
    const heights = [old, new_].map((lines) => lines.map((line) => line.getBoundingClientRect().height));
    old.forEach((line, at) => {
      const [a, b] = [heights[0][at], heights[1][at]];
      if (a < b) line.style.minHeight = `${b}px`;
      else if (b < a) new_[at].style.minHeight = `${a}px`;
    });
  }

  /** The code columns each pane has room for now. */
  measure(digits) {
    const charWidth = this.probe.getBoundingClientRect().width / 100 || 8;
    const room = this.pane.old.scroll.clientWidth / charWidth;
    // The gutter takes digits + 3 characters and the code keeps one free at its end.
    const columns = Math.floor(room - (digits + 3) - 1);
    return Math.max(NARROWEST, Math.min(WIDEST, columns));
  }

  /**
   * Compares `old` and `new` (null for a missing file) as `pathOrLanguage`.
   * Resolves to the result, or rejects with the worker's error.
   */
  show(input) {
    const count = (text) => (text == null ? 0 : text.split('\n').length);
    const digits = Math.max(2, String(Math.max(count(input.old), count(input.new))).length);
    this.input = { ...input, digits };
    this.opened = [];
    this.root.style.setProperty('--digits', digits);
    this.#offerWidths(this.input);
    return this.#run();
  }

  /** Picks a fixed width, or null to fit the pane, and lays the input out again. */
  #choose(width) {
    if (width === this.fixed) return;
    this.fixed = width;
    for (const { width: each, button } of this.buttons) button.setAttribute('aria-pressed', String(each === width));
    this.onPicked(this.picked);
    if (this.input) this.#run().catch(() => {});
  }

  /**
   * With Fit, names the room the pane has, not the width of a precomputed layout,
   * which may be narrower but gives the same rows.
   */
  #sayColumns() {
    if (!this.input || !this.width) return;
    if (this.drawnFixed != null) {
      this.columnsNote.textContent = `${this.drawnFixed} columns a side`;
      return;
    }
    const columns = this.input.layouts ? Math.max(this.width, this.measure(this.input.digits)) : this.width;
    this.columnsNote.textContent = `Fits the pane: ${columns} columns a side`;
  }

  /**
   * The width to lay the input out at: the one picked, or what fits. For precomputed
   * layouts, the widest one at or below that, which has the same rows.
   */
  #widthFor(input) {
    const columns = this.picked ?? this.measure(input.digits);
    return input.layouts ? input.layouts.fit(columns) : columns;
  }

  /** Offers only the fixed widths the input can be laid out at. */
  #offerWidths(input) {
    const widest = input.layouts?.widest ?? WIDEST;
    for (const { width, button } of this.buttons) button.hidden = width != null && width > widest;
  }

  #relayout() {
    if (!this.input) return;
    if (this.picked !== this.drawnFixed) this.onPicked(this.picked);
    if (this.picked !== this.drawnFixed || this.#widthFor(this.input) !== this.width) {
      this.#run().catch(() => {});
    } else {
      this.#level();
      this.#sayColumns();
    }
  }

  async #run() {
    const input = this.input;
    const picked = this.picked;
    const width = this.#widthFor(input);
    const asked = ++this.asked;
    let words = 'Loading…';
    if (!input.layouts) words = this.sanu.ready ? 'Comparing…' : 'Loading Šanû…';
    this.onStatus(words);
    if (!this.width) this.notes.replaceChildren(el('span', 'loading', words));
    let result;
    try {
      result = await (input.layouts
        ? input.layouts.load(width)
        : this.sanu.diff(input.old, input.new, input.pathOrLanguage, width));
    } catch (error) {
      if (asked === this.asked) {
        this.onStatus('');
        if (this.onError) this.onError(error);
        else this.notes.replaceChildren(el('span', 'note', explain(error)));
      }
      throw error;
    }
    if (asked !== this.asked) return result;
    this.width = width;
    this.drawnFixed = picked;
    this.#draw(result, input);
    this.onPicked(picked);
    this.onStatus('');
    return result;
  }

  #draw(result, input) {
    const notes = [];
    const said = verdict(result, input.old === input.new);
    if (said) notes.push(el('span', 'verdict', said));
    if (result.not_shown) notes.push(el('span', 'note', result.not_shown));
    if (result.as_written) notes.push(el('span', 'note as-written', `Shown as written: ${result.as_written.reason}`));
    else if (result.matched_by?.reason) notes.push(el('span', 'note', `Matched by a plain token diff: ${result.matched_by.reason}`));
    notes.push(this.widthControl);
    this.notes.replaceChildren(...notes);
    this.#sayColumns();
    // A fixed width names itself: a precomputed layout for a narrower width has the same rows.
    this.root.dataset.width = this.drawnFixed ?? result.width;

    const lines = drawRows(result.rows, (side, line) => this.#follow(side, line));
    fold(lines, this.opened, () => this.#level());
    for (const side of ['old', 'new']) this.pane[side].lines.replaceChildren(...lines[side]);
    this.#level();
  }

  #follow(side, line) {
    const target = this.pane[side].lines.querySelector(`.line[data-line="${Number(line)}"]`);
    if (!target) return;
    if (target.classList.contains('folded')) {
      let before = target.previousElementSibling;
      while (before && !before.classList.contains('fold')) before = before.previousElementSibling;
      before?.click();
    }
    target.scrollIntoView({ block: 'center', behavior: 'smooth' });
    target.classList.remove('flash');
    void target.offsetWidth;
    target.classList.add('flash');
  }
}

/**
 * The key to the signs and marks, listing only those the result in `view` uses.
 * It follows the result as it is drawn again: on a relayout, or a new comparison.
 */
export function legend(view) {
  const list = el('ul', 'legend');
  const swatch = (cls, sign, text) => {
    const span = el('span', `swatch ${cls}`);
    span.append(el('b', '', sign), document.createTextNode(text));
    return span;
  };
  const items = [
    ['.line.del', swatch('s-del', '−', ' old'), 'removed, struck through'],
    ['.line.add', swatch('s-add', '+', ' new'), 'added, underlined'],
    ['.line.mov', swatch('s-mov', '< >', ' moved'), 'moved: < where it was, > where it went'],
    ['.line.deeper', swatch('s-depth', '→', ''), 'Deeper indentation'],
    ['.line.shallower', swatch('s-depth', '←', ''), 'Shallower indentation'],
    ['.line.blank', el('span', 'swatch s-blank'), 'a blank line that changed'],
  ].map(([selector, mark, words]) => {
    const li = el('li');
    li.append(mark, document.createTextNode(words));
    list.append(li);
    return { selector, li };
  });
  const update = () => {
    let any = false;
    for (const { selector, li } of items) {
      li.hidden = !view.querySelector(selector);
      any ||= !li.hidden;
    }
    list.hidden = !any;
  };
  update();
  new MutationObserver(update).observe(view, { childList: true, subtree: true });
  return list;
}
