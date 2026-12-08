// Compare your files: two texts, chosen from files or pasted, compared by Šanû in a
// worker. Nothing here sends the texts anywhere.

import { Sanu, explain } from './sanu.js';
import { DiffView, legend } from './render.js';
import { guessLanguages } from './guess.js';

const sanu = new Sanu();
const $ = (id) => document.getElementById(id);
const form = $('compare-form');
const select = $('language');
const hint = $('language-hint');
const reset = $('language-reset');
const status = $('status');
const errorBox = $('error');
const resultHost = $('result');
const button = $('compare');
const loader = $('loader');
const bar = $('loader-bar');
const loaderText = $('loader-text');

const SIDES = {
  old: { text: $('old-text'), file: $('old-file'), name: $('old-name'), words: 'before', fileName: '' },
  new: { text: $('new-text'), file: $('new-file'), name: $('new-name'), words: 'after', fileName: '' },
};

// What a reader calls each language. A language Šanû adds later shows its own name.
const NAMES = {
  python: 'Python', typescript: 'TypeScript', tsx: 'TSX', html: 'HTML', javascript: 'JavaScript',
  jsx: 'JSX', toml: 'TOML', css: 'CSS', json: 'JSON', markdown: 'Markdown', rust: 'Rust',
  go: 'Go', php: 'PHP', ruby: 'Ruby',
  c: 'C', cpp: 'C++', java: 'Java', csharp: 'C#', swift: 'Swift', kotlin: 'Kotlin',
};
const display = (name) => NAMES[name] ?? name.charAt(0).toUpperCase() + name.slice(1);
// A file name with no language, so that Šanû compares the texts as plain text.
const PLAIN = 'plain.txt';
const NOTHING = 'There is nothing to compare yet. Paste text or choose a file on either side.';

let languages = [];
let manual = false;
// The language the file names suggest, when they suggest one.
let suggested = null;
let view = null;

function setStatus(text) { status.textContent = text; }

const megabytes = (bytes) => (bytes / 1e6).toFixed(1);

/** Shows how far the module has come, from what sanu.onStatus says. */
function showLoading(state, { loaded, fraction, total } = {}) {
  loader.hidden = state === 'ready' || state === 'failed';
  if (state === 'progress' && fraction != null) {
    bar.value = fraction;
    loaderText.textContent = total
      ? `Loading Šanû: ${megabytes(fraction * total)} of ${megabytes(total)} MB`
      : `Loading Šanû: ${Math.round(fraction * 100)}%`;
  } else if (state === 'progress') {
    // A bar with no value moves to and fro, as the size is not known.
    bar.removeAttribute('value');
    loaderText.textContent = `Loading Šanû: ${megabytes(loaded)} MB so far`;
  } else if (state === 'starting') {
    bar.value = 1;
    loaderText.textContent = 'Starting Šanû…';
  } else if (state === 'loading') {
    bar.removeAttribute('value');
    loaderText.textContent = 'Loading Šanû…';
  }
}

function showError(text) {
  errorBox.textContent = text;
  errorBox.hidden = !text;
}

/** The language a file name suggests, or null. */
function suggests(fileName) {
  const dot = fileName.lastIndexOf('.');
  if (dot < 0) return null;
  const extension = fileName.slice(dot).toLowerCase();
  return languages.find((language) => language.extensions.includes(extension))?.name ?? null;
}

/**
 * Chooses the language from the file names, or else guesses it from the text of
 * each side that has no file name, unless the reader chose one.
 */
function chooseLanguage() {
  reset.hidden = !manual;
  if (manual) {
    hint.textContent = '(your choice)';
    return;
  }
  const names = [SIDES.old.fileName, SIDES.new.fileName].filter(Boolean);
  const found = [...new Set(names.map(suggests).filter(Boolean))];
  suggested = found.length === 1 ? found[0] : null;
  if (found.length === 1) {
    select.value = found[0];
    hint.textContent = '(from file)';
  } else if (found.length > 1) {
    select.value = '';
    hint.textContent = `The file names suggest ${found.map(display).join(' and ')}. Choose one, or compare as plain text.`;
  } else {
    const texts = Object.values(SIDES).filter((side) => !side.fileName).map((side) => side.text.value);
    const guess = guessLanguages(texts, languages.map((language) => language.name));
    select.value = guess ?? '';
    if (guess) hint.textContent = '(guessed from the text)';
    else if (names.length) hint.textContent = 'No file name suggests a language. Choose one, or compare as plain text.';
    else if (texts.some((text) => text.trim())) hint.textContent = 'Šanû cannot tell the language of the text. Choose one, or compare as plain text.';
    else hint.textContent = 'Choose the language of the text, or compare it as plain text.';
  }
}

/**
 * What Šanû is given. From the file names: a file name that suggests the language,
 * so that .mjs and .cjs read JavaScript in their own modes and Šanû may read a .h
 * as C. A choice by hand: the language's name, which always wins, except that a
 * JavaScript file keeps its name for its mode.
 */
function pathOrLanguage() {
  if (!select.value) return PLAIN;
  const want = manual ? (select.value === 'javascript' ? 'javascript' : null) : suggested;
  const named = want && [SIDES.new.fileName, SIDES.old.fileName].find((name) => name && suggests(name) === want);
  return named ?? select.value;
}

/** Shows the language Šanû used, when it is not the one the file names suggest. */
function showUsed(result) {
  const used = result?.language;
  if (manual || !suggested || !used || used === suggested) return;
  if (![...select.options].some((option) => option.value === used)) return;
  select.value = used;
  hint.textContent = `(from file, read as ${display(used)})`;
}

function fillLanguages(list) {
  languages = list;
  const options = list.map((language) => {
    const option = document.createElement('option');
    option.value = language.name;
    option.textContent = display(language.name);
    return option;
  });
  const plain = document.createElement('option');
  plain.value = '';
  plain.textContent = 'Plain text';
  select.replaceChildren(...options, plain);
  chooseLanguage();
}

async function readFile(side, file) {
  let text;
  try {
    text = new TextDecoder('utf-8', { fatal: true }).decode(await file.arrayBuffer());
  } catch {
    showError(`The ${side.words} file, ${file.name}, could not be read as UTF-8 text. Your text is as it was.`);
    return;
  } finally {
    side.file.value = '';
  }
  showError('');
  side.text.value = text;
  side.fileName = file.name;
  side.name.textContent = file.name;
  // A new file goes by its name, even after the reader chose a language.
  manual = false;
  chooseLanguage();
}

let typing = 0;
for (const side of Object.values(SIDES)) {
  side.file.addEventListener('change', () => {
    const file = side.file.files?.[0];
    if (file) readFile(side, file);
  });
  // Guess again once the reader stops typing or pasting.
  side.text.addEventListener('input', () => {
    clearTimeout(typing);
    typing = setTimeout(chooseLanguage, 300);
  });
}

select.addEventListener('change', () => {
  manual = true;
  chooseLanguage();
});
reset.addEventListener('click', () => {
  manual = false;
  chooseLanguage();
});

/** Compares the two texts, once the module has loaded and the language is known. */
async function compare() {
  // The language list comes from the module. Until it has loaded, the language
  // cannot be chosen, so wait for it. This also tries again after a failed load.
  if (!languages.length) {
    try {
      fillLanguages(await sanu.languages());
    } catch (error) {
      showError(explain(error));
      return;
    }
  }
  // A guess still waiting for typing to stop runs now, so it sees the latest text.
  if (typing) {
    clearTimeout(typing);
    typing = null;
    chooseLanguage();
  }
  const old = SIDES.old.text.value;
  const new_ = SIDES.new.text.value;
  if (old === '' && new_ === '') {
    showError(NOTHING);
    return;
  }
  if (!view) {
    const viewHost = document.createElement('div');
    resultHost.replaceChildren(viewHost, legend(viewHost));
    view = new DiffView(viewHost, sanu, {
      // While the module loads, the bar says so.
      onStatus: (text) => setStatus(sanu.ready ? text : ''),
      onError: (error) => { showError(explain(error)); resultHost.hidden = true; },
    });
  }
  resultHost.hidden = false;
  try {
    const result = await view.show({ old, new: new_, pathOrLanguage: pathOrLanguage() });
    showUsed(result);
  } catch {
    // onError has said what went wrong. The inputs are as they were.
  }
}

form.addEventListener('submit', async (event) => {
  event.preventDefault();
  showError('');
  if (SIDES.old.text.value === '' && SIDES.new.text.value === '') {
    showError(NOTHING);
    return;
  }
  // Pressed before the module has loaded, the button says it is waiting, and the
  // comparison runs once the module is ready.
  if (!sanu.ready) {
    button.textContent = 'Waiting for Šanû…';
    button.setAttribute('aria-busy', 'true');
  }
  try {
    await compare();
  } finally {
    button.textContent = 'Compare';
    button.removeAttribute('aria-busy');
  }
});

// Load the module as the page opens, so that it is often ready by the time the
// reader presses Compare.
sanu.onStatus(showLoading);
showLoading('loading');
sanu.languages().then(fillLanguages, (error) => { showError(explain(error)); chooseLanguage(); });
chooseLanguage();
