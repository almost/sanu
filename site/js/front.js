// The front page: the `front` example, drawn by Šanû beside git's patch.

import { explain } from './sanu.js';
import { Showcase } from './showcase.js';
import { loadManifest, sourceLine } from './examples-data.js';

const description = document.getElementById('front-description');

async function main() {
  const manifest = await loadManifest();
  const example = manifest.examples.find((e) => e.slug === manifest.front);
  const project = example.source.project;
  document.getElementById('front-label').textContent = `Example: a real change from ${project}`;
  // The label names the project, so the heading need not.
  const title = example.title.replace(`${project}: `, '');
  document.getElementById('front-title').textContent = title[0].toUpperCase() + title.slice(1);
  description.textContent = example.description;
  document.getElementById('front-source').replaceChildren(sourceLine(example));
  await new Showcase(document.getElementById('front-example')).show(example);
}

main().catch((error) => { description.textContent = explain(error); });
