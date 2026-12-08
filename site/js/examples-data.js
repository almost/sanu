// The built-in examples: site/examples/examples.json, the two files of each, and the
// git patches that bin/examples made.

const BASE = new URL('../examples/', import.meta.url);

async function fetchText(path) {
  const response = await fetch(new URL(path, BASE));
  if (!response.ok) throw new Error(`${path}: ${response.status} ${response.statusText}`);
  return response.text();
}

let manifest = null;

/** {first, front, examples: [...]} */
export function loadManifest() {
  manifest ??= fetchText('examples.json').then(JSON.parse);
  return manifest;
}

let layoutIndex = null;

/**
 * Šanû's results for the example, laid out at build time by bin/examples, so that
 * these pages need not load the WebAssembly module. Each file holds one width,
 * and stands for every width up to the next one in layouts.json, which has the
 * same rows. Gives {widest, fit(columns), load(width)}: widest is the widest
 * width the layouts stand for, fit is the widest layout that fits in `columns`,
 * and load fetches it once.
 */
export async function loadLayouts(example) {
  layoutIndex ??= fetchText('layouts.json').then(JSON.parse);
  const widths = (await layoutIndex).examples[example.slug];
  if (!widths?.length) throw new Error(`no layouts for ${example.slug}`);
  const loaded = new Map();
  return {
    widest: (await layoutIndex).widths[1],
    fit: (columns) => widths.findLast((width) => width <= columns) ?? widths[0],
    load(width) {
      if (!loaded.has(width)) {
        const result = fetchText(`layouts/${example.slug}/${width}.json`).then(JSON.parse);
        // A failed fetch may work next time.
        result.catch(() => loaded.delete(width));
        loaded.set(width, result);
      }
      return loaded.get(width);
    },
  };
}

/** The example's two texts and its git patch. */
export async function loadExample(example) {
  const [old, new_, patch] = await Promise.all([
    fetchText(`${example.slug}/${example.before}`),
    fetchText(`${example.slug}/${example.after}`),
    fetchText(`${example.slug}.patch`),
  ]);
  return { old, new: new_, patch };
}

/**
 * A line that says where the example comes from: the project, a link to the
 * commit, the file, and a link to SOURCE.md, which has the licence beside it.
 */
export function sourceLine(example) {
  const source = example.source;
  const link = (href, text) => {
    const a = document.createElement('a');
    a.href = href;
    a.textContent = text;
    return a;
  };
  const line = document.createDocumentFragment();
  const file = document.createElement('code');
  file.textContent = source.path;
  line.append(
    `From ${source.project}, `,
    link(`${source.repository}/commit/${source.commit}`, `commit ${source.commit.slice(0, 7)}`),
    ', ', file, `, under the ${source.licence} licence. `,
    link(new URL(`${example.slug}/SOURCE.md`, BASE).href, 'Source and licence'),
  );
  return line;
}
