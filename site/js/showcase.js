// One example: Šanû's panes beside git's patch.

import { DiffView, legend } from './render.js';
import { drawPatch } from './patch.js';
import { loadExample, loadLayouts } from './examples-data.js';

/**
 * Fills `host` with the example, drawn from the layouts bin/examples made, so the
 * page never loads the WebAssembly module.
 */
export class Showcase {
  constructor(host) {
    const grid = document.createElement('div');
    grid.className = 'side-by-side';
    const left = document.createElement('div');
    const right = document.createElement('div');
    left.className = 'sanu-column';
    right.className = 'git-column';
    const title = (words, aside) => {
      const h = document.createElement('h3');
      h.className = 'column-title';
      const span = document.createElement('span');
      span.className = 'aside';
      span.textContent = aside;
      h.textContent = words;
      h.append(span);
      return h;
    };
    const viewHost = document.createElement('div');
    left.append(title('Šanû', 'both sides, row by row'), viewHost, legend(viewHost));

    this.patchHost = document.createElement('div');
    right.append(title('git diff', 'the same two files'), this.patchHost);
    grid.append(left, right);
    host.replaceChildren(grid);
    // A fixed width too wide to sit beside git's patch puts the patch below, which
    // gives the panes the whole row. What still does not fit wraps.
    const stack = () => {
      const picked = this.view?.picked;
      const gap = parseFloat(getComputedStyle(grid).columnGap) || 0;
      const beside = (grid.clientWidth - gap) * 2 / 3;
      grid.classList.toggle('stacked', picked != null && this.view.roomFor(picked) > beside);
    };
    this.view = new DiffView(viewHost, null, { onPicked: stack });
    new ResizeObserver(stack).observe(grid);
  }

  async show(example) {
    const [{ old, new: new_, patch }, layouts] = await Promise.all([loadExample(example), loadLayouts(example)]);
    this.patchHost.replaceChildren(drawPatch(patch));
    await this.view.show({ old, new: new_, pathOrLanguage: example.file, layouts });
  }
}
