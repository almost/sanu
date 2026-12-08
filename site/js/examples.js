// The Examples page: a picker, and the chosen example beside git's patch.
// The address keeps the choice after a #, so that a link can open any example.

import { explain } from './sanu.js';
import { Showcase } from './showcase.js';
import { loadManifest, sourceLine } from './examples-data.js';

const picker = document.getElementById('example-picker');
const title = document.getElementById('example-title');
const description = document.getElementById('example-description');
const source = document.getElementById('example-source');

async function main() {
  const manifest = await loadManifest();
  const examples = manifest.examples;
  const showcase = new Showcase(document.getElementById('example'));

  picker.replaceChildren(...examples.map((example) => {
    const option = document.createElement('option');
    option.value = example.slug;
    option.textContent = example.title;
    return option;
  }));
  picker.disabled = false;

  const chosen = () => {
    const slug = decodeURIComponent(location.hash.slice(1));
    return examples.find((e) => e.slug === slug) ?? examples.find((e) => e.slug === manifest.first);
  };
  const show = async () => {
    const example = chosen();
    picker.value = example.slug;
    title.textContent = example.title;
    description.textContent = example.description;
    source.replaceChildren(sourceLine(example));
    try {
      await showcase.show(example);
    } catch (error) {
      description.textContent = explain(error);
    }
  };
  picker.addEventListener('change', () => { location.hash = picker.value; });
  addEventListener('hashchange', show);
  await show();
}

main().catch((error) => { description.textContent = explain(error); });
