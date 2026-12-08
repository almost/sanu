// The demo site as bin/site builds it, served under /sanu/ (see playwright.config.js).
import { test, expect } from '@playwright/test';

// Every request the page makes, with what it sent, to check that compared text never leaves.
function recordRequests(page) {
  const sent = [];
  page.on('request', (request) => sent.push({ url: request.url(), body: request.postData() ?? '' }));
  return sent;
}

/** Whether a request is for the WebAssembly module or the worker that runs it. */
const loadsModule = (url) => /\/wasm\/|worker\.js$/.test(new URL(url).pathname);

const panes = (scope) => ({
  before: scope.locator('.pane.old .lines'),
  after: scope.locator('.pane.new .lines'),
});

test('the front page shows Šanû beside git diff, and links work under /sanu/', async ({ page }) => {
  await page.goto('./');
  const example = page.locator('#front-example');
  const { before, after } = panes(example);
  await expect(before.locator('.line[data-line="1"]')).toContainText('import { publish }');
  await expect(after.locator('ins')).toHaveText(['rolldown-']);
  await expect(before.locator('del')).toHaveCount(0);
  await expect(example.locator('.patch')).toContainText('+++ b/publishCI.ts');
  // It reads as an example of a change in another project, with a link to the commit.
  await expect(page.locator('#front-label')).toHaveText('Example: a real change from Vite');
  await expect(page.locator('#front-title')).toHaveText('A package name changed, and the call was split over lines');
  await expect(page.locator('#front-source a').first()).toHaveAttribute('href', /^https:\/\/github\.com\/vitejs\/vite\/commit\/[0-9a-f]{40}$/);
  const notes = await page.request.get(await page.locator('#front-source a').nth(1).getAttribute('href'));
  expect(await notes.text()).toContain('MIT');
  await expect(page.locator('a[data-github="releases"]').first()).toHaveAttribute('href', /github\.com\/.+\/sanu\/releases$/);
  await expect(page.locator('a', { hasText: 'Compare your files' }).first()).toHaveAttribute('href', 'compare.html');
});

test('the Examples page opens on Werkzeug, shows the new guard and how far it reaches', async ({ page }) => {
  await page.goto('examples.html');
  await expect(page.locator('#example-picker')).toHaveValue('wrapped-in-if');
  await expect(page.locator('#example-picker option:checked')).toHaveText('Werkzeug · A new guard');
  const example = page.locator('#example');
  const { before, after } = panes(example);
  await expect(page.locator('#example-source')).toContainText('From Werkzeug, ');
  await expect(after.locator('.line.add')).toHaveCount(1);
  await expect(after.locator('.line.add')).toContainText('if not t.TYPE_CHECKING:');
  await expect(before.locator('.line.del, del')).toHaveCount(0);
  // git shows the whole function taken out and put back.
  expect(await example.locator('.patch .p-add, .patch .p-del').count()).toBeGreaterThan(60);

  // The function header, and every line to the raise, is one level deeper. The tokens are not marked.
  const header = after.locator('.line[data-line="32"]');
  await expect(header).toContainText('def __getattr__');
  await expect(header.locator('.depth-sign')).toHaveAttribute('aria-label', 'One level deeper');
  await expect(header.locator('.depth-sign')).toHaveText('→');
  await expect(header.locator('.depth-band')).toHaveCount(1);
  await expect(header.locator('ins, del')).toHaveCount(0);
  await expect(after.locator('.line[data-line="72"] .depth-sign')).toHaveAttribute('aria-label', 'One level deeper');
  await expect(after.locator('.line[data-line="72"]')).toContainText('raise AttributeError(name)');
  await expect(before.locator('.line[data-line="31"] .depth-sign')).toHaveText('→');
  // The imports above the guard have no sign.
  await expect(after.locator('.line[data-line="28"] .depth-sign')).toHaveCount(0);
  await expect(after.locator('.line[data-line="28"] .depth-band')).toHaveCount(0);
  // Rows stay visible and level.
  expect(await before.locator('.line:not(.folded)').count()).toBe(await after.locator('.line:not(.folded)').count());

  // The key names the deeper sign and not the shallower one.
  await expect(example.locator('xpath=..').locator('.legend li', { hasText: 'Deeper indentation' })).toBeVisible();
  await expect(page.locator('.legend li', { hasText: 'Shallower indentation' })).toBeHidden();

  await page.locator('#example-picker').selectOption('moved-and-edited');
  await expect(page).toHaveURL(/#moved-and-edited$/);
  await expect(page.locator('#example-picker')).toHaveValue('moved-and-edited');
});

test('the Examples page shows the move and the edit inside it', async ({ page }) => {
  await page.goto('examples.html#moved-and-edited');
  await expect(page.locator('#example-picker')).toHaveValue('moved-and-edited');
  const example = page.locator('#example');
  const { before, after } = panes(example);
  await expect(page.locator('#example-source')).toContainText('From Click, ');
  await expect(before.locator('.move-link')).toHaveText('To lines 90–95');
  await expect(after.locator('.move-link')).toHaveText('From lines 85–87');
  await expect(before.locator('.line.mov .sign').first()).toHaveText('<');
  await expect(after.locator('.line.mov .sign').first()).toHaveText('>');
  // The edit inside the move keeps its marks, and the new lines inside it are added.
  await expect(before.locator('.line.mov del')).toHaveText(['count and']);
  await expect(after.locator('.line.add', { hasText: 'if default_is_missing:' })).toHaveCount(1);
  // The blank lines that went are the formatter's, so they are not marked.
  await expect(before.locator('.line.blank')).toHaveCount(0);
  // Rows stay level: both panes have as many lines.
  expect(await before.locator('.line').count()).toBe(await after.locator('.line').count());

  // Following a move link brings its other end into view.
  await before.locator('.move-link').click();
  await expect(after.locator('.line[data-line="90"]').first()).toBeInViewport();
});

/** The code columns each pane of the view has room for, as render.js measures them. */
const columnsOf = (view) => view.evaluate((root) => {
  const probe = root.querySelector('.probe span');
  const room = root.querySelector('.pane.old .pane-scroll').clientWidth / (probe.getBoundingClientRect().width / 100);
  return Math.floor(room - (Number(getComputedStyle(root).getPropertyValue('--digits')) + 3) - 1);
});

/** The number of rows each pane shows. */
const shownRows = (lines) => lines.locator('.line:not(.folded)').count();

test('long runs of unchanged lines fold, open on a click, and rows stay level', async ({ page }) => {
  await page.goto('examples.html#moved-and-edited');
  const { before, after } = panes(page.locator('#example'));
  await expect(before.locator('.move-link')).toHaveCount(1);
  const folds = before.locator('.line.fold');
  const count = await folds.count();
  expect(count).toBeGreaterThanOrEqual(2);
  await expect(after.locator('.line.fold')).toHaveCount(count);
  await expect(folds.first()).toHaveText(/^⋯ \d+ unchanged lines$/);
  expect(await shownRows(before)).toBe(await shownRows(after));
  // Line 1 is far from any change, so it is folded away. The moved and changed lines are not.
  await expect(before.locator('.line[data-line="1"]')).toBeHidden();
  await expect(before.locator('.line.mov').first()).toBeVisible();
  await expect(before.locator('.line.mov del').first()).toBeVisible();
  const hidden = Number((await folds.first().textContent()).match(/\d+/)[0]);
  const shownBefore = await shownRows(before);

  await folds.first().click();
  await expect(before.locator('.line.fold')).toHaveCount(count - 1);
  await expect(after.locator('.line.fold')).toHaveCount(count - 1);
  await expect(before.locator('.line[data-line="1"]')).toBeVisible();
  expect(await shownRows(before)).toBe(shownBefore - 1 + hidden);
  expect(await shownRows(before)).toBe(await shownRows(after));
});

test('a short run of unchanged lines does not fold, and a result with no change folds nothing', async ({ page }) => {
  await page.goto('compare.html');
  await expect(page.locator('#language option[value="python"]')).toHaveCount(1);
  const long = Array.from({ length: 30 }, (_, i) => `x${i} = [${i},${i}]`).join('\n') + '\n';
  await page.locator('#old-text').fill(long);
  await page.locator('#new-text').fill(long.replace('[3,3]', '[3, 3]'));
  await page.locator('#language').selectOption('python');
  await page.locator('#compare').click();
  const result = page.locator('#result');
  await expect(result.locator('.verdict')).toHaveText('Formatting only');
  await expect(result.locator('.line.fold')).toHaveCount(0);
  await expect(result.locator('.pane.old .line[data-line="30"]')).toBeVisible();

  // A change near the end: the run above it folds, and the four lines below it do not.
  await page.locator('#new-text').fill(long.replace('x25 = [25,25]', 'x25 = [25,26]'));
  await page.locator('#compare').click();
  await expect(result.locator('.pane.new ins')).toHaveText(['26']);
  await expect(result.locator('.pane.old .line.fold')).toHaveCount(1);
  await expect(result.locator('.pane.old .line.fold')).toHaveText('⋯ 22 unchanged lines');
  for (const line of [23, 24, 25, 26, 27, 28, 29, 30]) await expect(result.locator(`.pane.old .line[data-line="${line}"]`)).toBeVisible();

  // One change in the middle: a fold above it and one below it.
  await page.locator('#new-text').fill(long.replace('x15 = [15,15]', 'x15 = [15,16]'));
  await page.locator('#compare').click();
  await expect(result.locator('.pane.new ins')).toHaveText(['16']);
  await expect(result.locator('.pane.old .line.fold')).toHaveCount(2);
  await expect(result.locator('.pane.old .line.fold').first()).toHaveText('⋯ 12 unchanged lines');
  for (const line of [13, 14, 15, 16, 17, 18, 19]) await expect(result.locator(`.pane.old .line[data-line="${line}"]`)).toBeVisible();
  await expect(result.locator('.pane.old .line[data-line="12"]')).toBeHidden();
});

test('folds survive a new layout at another width, and an opened fold stays open', async ({ page }) => {
  await page.setViewportSize({ width: 1400, height: 900 });
  await page.goto('examples.html#moved-and-edited');
  const view = page.locator('#example .sanu');
  const { before, after } = panes(page.locator('#example'));
  await expect(before.locator('.move-link')).toHaveCount(1);
  const wide = Number(await view.getAttribute('data-width'));
  const count = await before.locator('.line.fold').count();
  await before.locator('.line.fold').first().click();
  await expect(before.locator('.line.fold')).toHaveCount(count - 1);

  await page.setViewportSize({ width: 411, height: 900 });
  await expect.poll(async () => Number(await view.getAttribute('data-width'))).toBeLessThan(wide);
  await expect(before.locator('.line[data-line="1"]')).toBeVisible();
  await expect(before.locator('.line.fold')).toHaveCount(count - 1);
  await expect(after.locator('.line.fold')).toHaveCount(count - 1);
  expect(await shownRows(before)).toBe(await shownRows(after));
  await before.locator('.line.fold').first().click();
  await expect(before.locator('.line.fold')).toHaveCount(count - 2);
});

test('the layout follows the width of the window', async ({ page }) => {
  await page.setViewportSize({ width: 1400, height: 900 });
  await page.goto('examples.html#front');
  const view = page.locator('#example .sanu');
  await expect(view).toHaveAttribute('data-width', /\d+/);
  const wide = Number(await view.getAttribute('data-width'));

  await page.setViewportSize({ width: 411, height: 900 });
  await expect.poll(async () => Number(await view.getAttribute('data-width'))).not.toBe(wide);
  const narrow = Number(await view.getAttribute('data-width'));
  expect(narrow).toBeLessThan(wide);
  // The note names the room the pane has, which is at least the stored layout's width.
  const said = Number((await view.locator('.columns-note').textContent()).match(/(\d+) columns/)[1]);
  expect(said).toBeGreaterThanOrEqual(narrow);
  expect(said).toBeLessThan(wide);
  // No code line is wider than the pane has room for, but for a token that cannot break.
  // The formatter keeps comments and strings as they are written, so lines with one do not count.
  // The layout is the one made for the widest width that fits, and has the same rows as one
  // made for the room the pane has.
  const { before } = panes(page.locator('#example'));
  const longest = await before.locator('.code').evaluateAll((codes) => Math.max(...codes
    .filter((c) => !c.querySelector('.k-comment, .k-docstring, [class^="k-string"]'))
    .map((c) => c.textContent.length)));
  expect(longest).toBeLessThanOrEqual(await columnsOf(view) + 10);

  // On a narrow window git's patch comes below Šanû's panes.
  const panesBox = await page.locator('#example .panes').boundingBox();
  const patchBox = await page.locator('#example .patch').boundingBox();
  expect(patchBox.y).toBeGreaterThan(panesBox.y + panesBox.height);
});

test('the front page and the Examples page draw layouts made at build time, and never load the module', async ({ page }) => {
  const sent = recordRequests(page);
  await page.goto('./');
  await expect(page.locator('#front-example .pane.new ins')).toHaveText(['rolldown-']);
  await page.goto('examples.html');
  await expect(page.locator('#example .depth-sign').first()).toBeVisible();
  await page.goto('examples.html#moved-and-edited');
  await expect(page.locator('#example .move-link').first()).toBeVisible();
  for (const slug of ['rewrap-token', 'tsx-component', 'front']) {
    await page.goto(`examples.html#${slug}`);
    await expect(page.locator('#example .pane.old .line').first()).toBeVisible();
  }
  await page.setViewportSize({ width: 411, height: 900 });
  await page.waitForTimeout(500);
  expect(sent.filter((request) => loadsModule(request.url))).toEqual([]);
  expect(sent.some((request) => /\/examples\/layouts\/moved-and-edited\/\d+\.json$/.test(request.url))).toBe(true);
});

test('resizing the Examples page switches to another layout made at build time, and rows stay level', async ({ page }) => {
  const sent = recordRequests(page);
  await page.setViewportSize({ width: 1280, height: 900 });
  await page.goto('examples.html#moved-and-edited');
  const view = page.locator('#example .sanu');
  const { before, after } = panes(page.locator('#example'));
  await expect(before.locator('.move-link')).toHaveCount(1);
  const index = await (await page.request.get('examples/layouts.json')).json();
  const widths = index.examples['moved-and-edited'];
  const layoutsFetched = () => sent.filter((request) => request.url.includes('/examples/layouts/moved-and-edited/')).map((request) => request.url);

  const seen = new Set();
  for (const width of [1280, 900, 600, 411, 360]) {
    await page.setViewportSize({ width, height: 900 });
    // The width it draws is one made at build time, and the widest that fits the panes.
    await expect.poll(async () => {
      const drawn = Number(await view.getAttribute('data-width'));
      const columns = await columnsOf(view);
      return widths.findLast((w) => w <= columns) === drawn;
    }).toBe(true);
    const drawn = Number(await view.getAttribute('data-width'));
    expect(widths).toContain(drawn);
    expect(layoutsFetched()).toContain(new URL(`examples/layouts/moved-and-edited/${drawn}.json`, page.url()).href);
    seen.add(drawn);
    await expect(before.locator('.move-link')).toHaveCount(1);
    expect(await before.locator('.line').count()).toBe(await after.locator('.line').count());
    expect(await shownRows(before)).toBe(await shownRows(after));
    // Nothing is wider than the page.
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(width);
  }
  expect(seen.size).toBeGreaterThanOrEqual(3);
  // Each layout came once.
  expect(new Set(layoutsFetched()).size).toBe(layoutsFetched().length);
});

test('Compare shows how far Šanû has loaded, says it is waiting, then compares', async ({ page }) => {
  const sent = recordRequests(page);
  // Send the module slowly, so that the bar is there to see.
  const client = await page.context().newCDPSession(page);
  await client.send('Network.enable');
  await client.send('Network.emulateNetworkConditions', {
    offline: false, latency: 20, downloadThroughput: 4_000_000, uploadThroughput: 4_000_000,
  });
  await page.goto('compare.html');
  const loader = page.locator('#loader');
  await expect(loader).toBeVisible();
  await expect(page.locator('#loader-text')).toHaveText(/^Loading Šanû: \d+\.\d of \d+\.\d MB$/);
  const fraction = Number(await page.locator('#loader-bar').getAttribute('value'));
  expect(fraction).toBeGreaterThanOrEqual(0);
  expect(fraction).toBeLessThan(1);

  await page.locator('#old-text').fill('def f(a,b):\n    return a+b\n');
  await page.locator('#new-text').fill('def f(a, b):\n    return a + b + 1\n');
  await page.locator('#compare').click();
  await expect(page.locator('#compare')).toHaveText('Waiting for Šanû…');
  await expect(page.locator('#result .pane.new ins')).toContainText(['+ 1'], { timeout: 30_000 });
  await expect(page.locator('#compare')).toHaveText('Compare');
  // It waited for the list of languages too, so it guessed Python rather than compare plain text.
  await expect(page.locator('#language')).toHaveValue('python');
  await expect(page.locator('#result .as-written')).toHaveCount(0);
  await expect(loader).toBeHidden();
  expect(sent.filter((request) => request.url.endsWith('/sanu_wasm_bg.wasm'))).toHaveLength(1);
});

test('Compare lists every language the module knows, and file names pick the new ones', async ({ page }) => {
  await page.goto('compare.html');
  const language = page.locator('#language');
  await expect(language.locator('option[value="python"]')).toHaveCount(1);
  const known = await page.evaluate(async () => {
    const sanu = await import(new URL('wasm/sanu_wasm.js', document.baseURI).href);
    await sanu.default();
    return JSON.parse(sanu.languages());
  });
  const options = language.locator('option');
  await expect(options).toHaveCount(known.length + 1);
  expect(await options.evaluateAll((all) => all.map((option) => option.value))).toEqual([...known.map((entry) => entry.name), '']);
  // Each has a reader's name, such as JSON, and not json.
  for (const text of await options.allTextContents()) expect(text).toMatch(/^[A-Z]/);

  const file = (name, text) => ({ name, mimeType: 'text/plain', buffer: Buffer.from(text) });
  for (const entry of known) {
    for (const extension of entry.extensions) {
      await page.locator('#new-file').setInputFiles(file(`after${extension.toUpperCase()}`, 'x\n'));
      await expect(language).toHaveValue(entry.name);
    }
  }
});

test('Compare offers the ten core languages and plain text, and a file of a language left out is plain text', async ({ page }) => {
  await page.goto('compare.html');
  const language = page.locator('#language');
  const hint = page.locator('#language-hint');
  await expect(language.locator('option[value="python"]')).toHaveCount(1);
  const options = await language.locator('option').evaluateAll((all) => all.map((o) => [o.value, o.textContent]));
  expect(options).toEqual([['rust', 'Rust'], ['python', 'Python'], ['typescript', 'TypeScript'], ['tsx', 'TSX'],
    ['html', 'HTML'], ['javascript', 'JavaScript'], ['jsx', 'JSX'], ['toml', 'TOML'], ['css', 'CSS'], ['json', 'JSON'],
    ['', 'Plain text']]);

  const file = (name, text) => ({ name, mimeType: 'text/plain', buffer: Buffer.from(text) });
  for (const name of ['a.go', 'notes.md', 'Mail.cs', 'a.kts']) {
    await page.locator('#new-file').setInputFiles(file(name, 'one two\n'));
    await expect(language).toHaveValue('');
    await expect(hint).toHaveText('No file name suggests a language. Choose one, or compare as plain text.');
  }
  await page.locator('#old-file').setInputFiles(file('old.go', 'package main\n\nfunc f() { a(1) }\n'));
  await page.locator('#new-file').setInputFiles(file('new.go', 'package main\n\nfunc f() { a(2) }\n'));
  await page.locator('#compare').click();
  await expect(page.locator('#result .pane.new ins')).toContainText(['2']);
  await expect(language).toHaveValue('');
});

test('Compare: pasted text, the language cases, an override, an error and recovery, and no text sent', async ({ page }) => {
  const sent = recordRequests(page);
  await page.goto('compare.html');
  const language = page.locator('#language');
  const hint = page.locator('#language-hint');
  await expect(language.locator('option[value="python"]')).toHaveCount(1);
  await expect(page.locator('#status')).toHaveText('');

  // Nothing yet: the hint asks for a language.
  await expect(language).toHaveValue('');
  await expect(hint).toContainText('Choose the language');

  // Text it cannot read stays plain text, and the hint asks.
  await page.locator('#old-text').fill('zxqv plorb, wint fluvy\n');
  await expect(hint).toContainText('cannot tell the language');
  await expect(language).toHaveValue('');

  // Pasted Python with no file names: a guess from the text.
  const marker = 'secret_marker_7f3a';
  await page.locator('#old-text').fill(`def ${marker}(a,b):\n    return a+b\n`);
  await page.locator('#new-text').fill(`def ${marker}(a, b):\n    return a + b + 1\n`);
  await expect(language).toHaveValue('python');
  await expect(hint).toHaveText('(guessed from the text)');
  await page.locator('#compare').click();
  const result = page.locator('#result');
  await expect(result.locator('.pane.new ins')).toContainText(['+ 1']);
  await expect(result.locator('.pane.new .line').first()).toContainText(`def ${marker}(a, b):`);

  // A pasted wrap shows the depth cue, and unwrapping shows the other way.
  await page.locator('#old-text').fill('x = 1\nsend()\ny = 2\n');
  await page.locator('#new-text').fill('x = 1\nif ready:\n    send()\ny = 2\n');
  await page.locator('#compare').click();
  await expect(result.locator('.pane.new .line[data-line="3"] .depth-sign')).toHaveAttribute('aria-label', 'One level deeper');
  await expect(result.locator('.pane.old .line[data-line="2"] .depth-sign')).toHaveText('→');
  await expect(result.locator('.pane.new .line[data-line="3"] ins, .pane.new .line[data-line="3"] del')).toHaveCount(0);
  await expect(result.locator('.legend li', { hasText: 'Deeper indentation' })).toBeVisible();
  await expect(result.locator('.legend li', { hasText: 'Shallower indentation' })).toBeHidden();
  await page.locator('#old-text').fill('x = 1\nif ready:\n    send()\ny = 2\n');
  await page.locator('#new-text').fill('x = 1\nsend()\ny = 2\n');
  await page.locator('#compare').click();
  await expect(result.locator('.pane.new .line[data-line="2"] .depth-sign')).toHaveText('←');
  await expect(result.locator('.legend li', { hasText: 'Shallower indentation' })).toBeVisible();
  await page.locator('#old-text').fill(`def ${marker}(a,b):\n    return a+b\n`);
  await page.locator('#new-text').fill(`def ${marker}(a, b):\n    return a + b + 1\n`);
  await page.locator('#compare').click();

  // A choice by hand wins over the guess, until the reader asks to detect again.
  await language.selectOption('');
  await expect(hint).toHaveText('(your choice)');
  await page.locator('#new-text').fill(`def ${marker}(a, b):\n    return a - b\n`);
  await page.waitForTimeout(500);
  await expect(language).toHaveValue('');
  await expect(page.locator('#language-reset')).toHaveText('Detect automatically');
  await page.locator('#language-reset').click();
  await expect(language).toHaveValue('python');
  await expect(hint).toHaveText('(guessed from the text)');

  // A file chosen after a choice by hand goes by its name.
  await language.selectOption('typescript');
  await expect(hint).toHaveText('(your choice)');

  // Only one side's name suggests a language.
  const file = (name, text) => ({ name, mimeType: 'text/plain', buffer: Buffer.from(text) });
  await page.locator('#new-file').setInputFiles(file('after.py', `def ${marker}(a, b):\n    return a - b\n`));
  await expect(page.locator('#new-name')).toHaveText('after.py');
  await expect(page.locator('#new-text')).toHaveValue(/return a - b/);
  await expect(language).toHaveValue('python');
  await expect(hint).toHaveText('(from file)');

  // Both suggest the same language.
  await page.locator('#old-file').setInputFiles(file('before.py', `def ${marker}(a,b):\n    return a+b\n`));
  await expect(language).toHaveValue('python');
  await expect(hint).toHaveText('(from file)');

  // They disagree.
  await page.locator('#old-file').setInputFiles(file('before.ts', 'const a = 1;\n'));
  await expect(language).toHaveValue('');
  await expect(hint).toContainText('Python');
  await expect(hint).toContainText('TypeScript');

  // Neither suggests one.
  await page.locator('#old-file').setInputFiles(file('notes.txt', 'one\n'));
  await page.locator('#new-file').setInputFiles(file('notes.log', 'two\n'));
  await expect(language).toHaveValue('');
  await expect(hint).toContainText('No file name suggests a language');
  await page.locator('#compare').click();
  await expect(result.locator('.pane.old .line').first()).toContainText('one');
  await expect(result.locator('.as-written')).toBeVisible();

  // A file that is not UTF-8: an error under Compare, and the inputs stay.
  await page.locator('#new-file').setInputFiles({ name: 'broken.py', mimeType: 'text/plain', buffer: Buffer.from([0x61, 0xff, 0xfe, 0x0a]) });
  await expect(page.locator('#error')).toContainText('could not be read as UTF-8');
  await expect(page.locator('#new-text')).toHaveValue('two\n');
  await expect(page.locator('#new-name')).toHaveText('notes.log');

  // The next comparison works.
  await page.locator('#old-file').setInputFiles(file('before.py', 'x = [1,2]\n'));
  await page.locator('#new-file').setInputFiles(file('after.py', 'x = [\n    1,\n    2,\n]\n'));
  await expect(page.locator('#error')).toBeHidden();
  await page.locator('#compare').click();
  await expect(result.locator('.verdict')).toHaveText('Formatting only');

  const leaked = sent.filter((request) => request.url.includes(marker) || request.body.includes(marker)
    || request.url.includes('return a') || request.body.includes('return a'));
  expect(leaked).toEqual([]);
  expect(sent.every((request) => request.url.startsWith('http://127.0.0.1:'))).toBe(true);
});

test('Compare on a phone: pasted JSON is laid out, and Rust is laid out with its changes marked', async ({ page }) => {
  await page.setViewportSize({ width: 411, height: 900 });
  await page.goto('compare.html');
  const language = page.locator('#language');
  const result = page.locator('#result');
  await expect(language.locator('option[value="rust"]')).toHaveText('Rust');

  await page.locator('#old-text').fill('{"notes": ["one", "see the guide for more words here"], "link": "https://example.com/guide"}\n');
  await page.locator('#new-text').fill('{"notes": ["one", "see the guide for more words here"], "link": "https://example.com/manual"}\n');
  await expect(language).toHaveValue('json');
  await page.locator('#compare').click();
  await expect(result.locator('.pane.new ins')).toContainText(['manual']);
  await expect(result.locator('.as-written')).toHaveCount(0);

  await page.locator('#old-text').fill('fn main() {\n    let x = 5;\n    println!("{x}");\n}\n');
  await page.locator('#new-text').fill('fn main() {\n    let x = 6;\n    println!("{x}");\n}\n');
  await expect(language).toHaveValue('rust');
  await page.locator('#compare').click();
  await expect(result.locator('.pane.new ins')).toContainText(['6']);
  await expect(result.locator('.as-written')).toHaveCount(0);
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(411);
});

test('Compare on a phone: Šanû lays out Rust, refuses what it cannot, and the next comparison works', async ({ page }) => {
  await page.setViewportSize({ width: 411, height: 900 });
  await page.goto('compare.html');
  const language = page.locator('#language');
  const result = page.locator('#result');
  const compare = async (before, after) => {
    await page.locator('#old-text').fill(before);
    await page.locator('#new-text').fill(after);
    await expect(language).toHaveValue('rust');
    await page.locator('#compare').click();
  };

  // The formatter joins the call's arguments on one line and marks the edited token.
  await compare(
    'fn main() {\n    let total = add(\n        1,\n        2,\n    );\n    println!("{total}");\n}\n',
    'fn main() {\n    let total = add(\n        1,\n        3,\n    );\n    println!("{total}");\n}\n',
  );
  await expect(result.locator('.pane.new ins')).toContainText(['3']);
  await expect(result.locator('.as-written')).toHaveCount(0);
  await expect(result.locator('.pane.new .lines')).toContainText('add(1, 3);');
  await expect(result.locator('.pane.new .lines')).not.toContainText('3,');
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(411);

  // A change in layout alone is formatting only.
  await compare(
    'fn main() { let x = [1, 2]; println!("{x:?}"); }\n',
    'fn main() {\n    let x = [\n        1,\n        2,\n    ];\n    println!("{x:?}");\n}\n',
  );
  await expect(result.locator('.verdict')).toHaveText('Formatting only');

  // The formatter cannot read a default field value, which Šanû's parser accepts:
  // the code is shown as written.
  await compare(
    'struct S {\n    a: u8 = 1,\n}\n',
    'struct S {\n    a: u8 = 1,\n    b: u8,\n}\n',
  );
  await expect(result.locator('.as-written')).toBeVisible();
  await expect(result.locator('.pane.old .lines')).toContainText('a: u8 = 1,');
  await expect(result.locator('.pane.new .lines')).toContainText('b: u8,');

  // The next comparison in the same page is laid out again.
  await compare(
    'fn main() { let x = 5; }\n',
    'fn main() { let x = 6; }\n',
  );
  await expect(result.locator('.as-written')).toHaveCount(0);
  await expect(result.locator('.pane.new ins')).toContainText(['6']);
  await expect(page.locator('#error')).toBeHidden();
});

test('Compare shows an error when Šanû cannot load, and keeps the inputs', async ({ page }) => {
  await page.route('**/sanu_wasm_bg.wasm', (route) => route.fulfill({ status: 404, body: 'gone' }));
  await page.goto('compare.html');
  await expect(page.locator('#error')).toContainText('could not load');
  await expect(page.locator('#loader')).toBeHidden();
  await page.locator('#old-text').fill('a = 1\n');
  await page.locator('#new-text').fill('a = 2\n');
  await page.unroute('**/sanu_wasm_bg.wasm');
  await page.locator('#compare').click();
  await expect(page.locator('#result .pane.new ins')).toHaveText(['2']);
  await expect(page.locator('#error')).toBeHidden();
});

test('the licence and notices links work', async ({ page }) => {
  await page.goto('./');
  await page.locator('footer a', { hasText: 'MIT licence' }).click();
  await expect(page).toHaveURL(/\/sanu\/LICENSE\.txt$/);
  await expect(page.locator('body')).toContainText('MIT License');

  await page.goto('./');
  await page.locator('footer a', { hasText: 'Third-party notices' }).click();
  await expect(page).toHaveURL(/\/sanu\/THIRD-PARTY-NOTICES\.txt$/);
  expect((await page.locator('body').textContent()).length).toBeGreaterThan(1000);
});

test('each page has an icon under /sanu/, so nothing asks for /favicon.ico', async ({ page }) => {
  const sent = recordRequests(page);
  for (const path of ['./', 'examples.html', 'compare.html']) {
    await page.goto(path);
    const href = await page.locator('link[rel="icon"]').getAttribute('href');
    const icon = await page.request.get(new URL(href, page.url()).href);
    expect(icon.status()).toBe(200);
    expect(icon.headers()['content-type']).toContain('image/svg+xml');
  }
  expect(sent.filter((request) => request.url.endsWith('/favicon.ico'))).toEqual([]);
});

test('the key lists only the marks the diff above it uses', async ({ page }) => {
  await page.goto('./');
  const key = page.locator('#front-example .legend');
  await expect(key.locator('li:has(.s-del)')).toBeVisible();
  await expect(key.locator('li:has(.s-add)')).toBeVisible();
  await expect(key.locator('li:has(.s-mov)')).toBeHidden();
  await expect(key.locator('li:has(.s-blank)')).toBeHidden();

  await page.goto('examples.html#moved-and-edited');
  await expect(page.locator('.legend li:has(.s-mov)').first()).toBeVisible();
});

// ---- the width switch, and lines that wrap rather than scroll ----------------------

/** The panes of the view that scroll sideways, and the rows whose sides are not level. */
const wrapProblems = (view) => view.evaluate((root) => {
  const scrolls = [...root.querySelectorAll('.pane-scroll')].filter((s) => s.scrollWidth > s.clientWidth).length;
  const old = [...root.querySelectorAll('.pane.old .lines > *')];
  const new_ = [...root.querySelectorAll('.pane.new .lines > *')];
  const uneven = old.filter((line, at) => {
    const [a, b] = [line.getBoundingClientRect(), new_[at].getBoundingClientRect()];
    return Math.abs(a.top - b.top) > 0.5 || Math.abs(a.height - b.height) > 0.5;
  }).length;
  return { scrolls, uneven, rows: old.length === new_.length };
});
const WRAPS_WELL = { scrolls: 0, uneven: 0, rows: true };

test('an example can be laid out at a fixed width, which holds through a resize and a new example', async ({ page }) => {
  await page.setViewportSize({ width: 1600, height: 900 });
  await page.goto('examples.html#moved-and-edited');
  const view = page.locator('#example .sanu');
  const note = view.locator('.columns-note');
  const button = (name) => view.getByRole('button', { name, exact: true });
  await expect(view.locator('.pane.old .move-link')).toHaveCount(1);
  await expect(note).toHaveText(/^Fits the pane: \d+ columns a side$/);
  await expect(button('Fit')).toHaveAttribute('aria-pressed', 'true');
  await expect(view.getByRole('group', { name: 'Columns a side' })).toBeVisible();

  await button('80 columns a side').click();
  await expect(view).toHaveAttribute('data-width', '80');
  await expect(note).toHaveText('80 columns a side');
  await expect(button('80 columns a side')).toHaveAttribute('aria-pressed', 'true');
  await expect(button('Fit')).toHaveAttribute('aria-pressed', 'false');
  expect(await wrapProblems(view)).toEqual(WRAPS_WELL);

  // A resize leaves a fixed width alone.
  await page.setViewportSize({ width: 1200, height: 900 });
  await page.waitForTimeout(500);
  await expect(view).toHaveAttribute('data-width', '80');
  expect(await wrapProblems(view)).toEqual(WRAPS_WELL);

  // So does another example.
  await page.locator('#example-picker').selectOption('wrapped-in-if');
  await expect(view.locator('.pane.new .line.add')).toHaveCount(1);
  await expect(view.locator('.pane.new .line.add')).toContainText('if not t.TYPE_CHECKING:');
  await expect(view).toHaveAttribute('data-width', '80');
  await expect(note).toHaveText('80 columns a side');
  await expect(button('80 columns a side')).toHaveAttribute('aria-pressed', 'true');

  // Fit comes back, and follows the window again.
  await button('Fit').focus();
  await page.keyboard.press('Enter');
  await expect(note).toHaveText(/^Fits the pane: \d+ columns a side$/);
  await expect(button('Fit')).toHaveAttribute('aria-pressed', 'true');
  const wide = Number(await view.getAttribute('data-width'));
  await page.setViewportSize({ width: 700, height: 900 });
  await expect.poll(async () => Number(await view.getAttribute('data-width'))).toBeLessThan(wide);
  await expect(note).toHaveText(/^Fits the pane: \d+ columns a side$/);
});

test('a fixed width too wide to sit beside git diff puts git diff below the panes', async ({ page }) => {
  await page.setViewportSize({ width: 1600, height: 900 });
  await page.goto('examples.html#wrapped-in-if');
  const view = page.locator('#example .sanu');
  await expect(view.locator('.pane.new .line.add')).toHaveCount(1);
  const patchBeside = await page.locator('#example .patch').boundingBox();
  const panesBeside = await page.locator('#example .panes').boundingBox();
  expect(patchBeside.x).toBeGreaterThan(panesBeside.x + panesBeside.width);

  await view.getByRole('button', { name: '100 columns a side' }).click();
  await expect(view).toHaveAttribute('data-width', '100');
  await expect.poll(async () => {
    const panesBox = await page.locator('#example .panes').boundingBox();
    const patchBox = await page.locator('#example .patch').boundingBox();
    return patchBox.y > panesBox.y + panesBox.height;
  }).toBe(true);
  await page.waitForTimeout(400);
  // What still does not fit wraps, and rows stay level.
  expect(await wrapProblems(view)).toEqual(WRAPS_WELL);
  expect(await page.locator('#example .patch-lines').evaluate((p) => p.scrollWidth <= p.clientWidth)).toBe(true);

  // Back to a width that fits beside it, git diff comes back up.
  await view.getByRole('button', { name: '40 columns a side' }).click();
  await expect(view).toHaveAttribute('data-width', '40');
  await expect.poll(async () => (await page.locator('#example .patch').boundingBox()).x).toBeGreaterThan(panesBeside.x + panesBeside.width);
});

test('no example scrolls sideways, at Fit or a fixed width, on a desktop or a phone', async ({ page }) => {
  const index = await (await page.request.get('examples/layouts.json')).json();
  const view = page.locator('#example .sanu');
  for (const [width, picks] of [[1600, ['Fit', '100 columns a side']], [411, ['Fit']]]) {
    await page.setViewportSize({ width, height: 900 });
    for (const slug of Object.keys(index.examples)) {
      await page.goto(`examples.html#${slug}`);
      await expect(view.locator('.pane.old .line').first()).toBeVisible();
      for (const pick of picks) {
        if (pick !== 'Fit') {
          await view.getByRole('button', { name: pick }).click();
          await expect(view).toHaveAttribute('data-width', pick.split(' ')[0]);
        }
        await page.waitForTimeout(300);
        expect(await wrapProblems(view), `${slug} at ${width}px, ${pick}`).toEqual(WRAPS_WELL);
        expect(await page.locator('#example .patch-lines').evaluate((p) => p.scrollWidth <= p.clientWidth)).toBe(true);
        expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(width);
      }
    }
  }
});

test('a phone has no width switch, and fits the panes', async ({ page }) => {
  await page.setViewportSize({ width: 411, height: 900 });
  await page.goto('examples.html#front');
  const view = page.locator('#example .sanu');
  await expect(view.locator('.pane.new ins')).toHaveText(['rolldown-']);
  await expect(view.locator('.width-switch')).toBeHidden();
  await expect(view.locator('.columns-note')).toHaveText(/^Fits the pane: \d+ columns a side$/);
});

test('Compare lays out at a fixed width, keeps it for the next comparison, and wraps a long line', async ({ page }) => {
  await page.setViewportSize({ width: 1600, height: 900 });
  await page.goto('compare.html');
  const result = page.locator('#result');
  const view = result.locator('.sanu');
  await expect(page.locator('#language option[value="python"]')).toHaveCount(1);
  await page.locator('#language').selectOption('python');
  await page.locator('#old-text').fill('def f(a, b):\n    return a + b\n');
  await page.locator('#new-text').fill('def f(a, b, c):\n    return a + b + c\n');
  await page.locator('#compare').click();
  await expect(view.locator('.columns-note')).toHaveText(/^Fits the pane: \d+ columns a side$/);

  await view.getByRole('button', { name: '60 columns a side' }).click();
  await expect(view).toHaveAttribute('data-width', '60');
  await expect(view.locator('.columns-note')).toHaveText('60 columns a side');

  // The next comparison keeps the width. A token too long for any width wraps, and rows stay level.
  const long = 'x'.repeat(400);
  await page.locator('#old-text').fill(`name = "${long}"\nother = 1\n`);
  await page.locator('#new-text').fill(`name = "${long}y"\nother = 2\n`);
  await page.locator('#compare').click();
  await expect(view.locator('.pane.new ins').last()).toContainText('2');
  await expect(view).toHaveAttribute('data-width', '60');
  await expect(view.locator('.columns-note')).toHaveText('60 columns a side');
  expect(await wrapProblems(view)).toEqual(WRAPS_WELL);
  expect((await view.locator('.pane.old .lines > *').first().boundingBox()).height).toBeGreaterThan(40);

  // Fit comes back after a resize.
  await view.getByRole('button', { name: 'Fit', exact: true }).click();
  await expect(view.locator('.columns-note')).toHaveText(/^Fits the pane: \d+ columns a side$/);
  const wide = Number(await view.getAttribute('data-width'));
  await page.setViewportSize({ width: 800, height: 900 });
  await expect.poll(async () => Number(await view.getAttribute('data-width'))).toBeLessThan(wide);
  expect(await wrapProblems(view)).toEqual(WRAPS_WELL);
});
