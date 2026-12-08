// What every page shares: where the source lives, and the links to it.

// The public repository. Fill in the owner before publishing.
export const GITHUB = 'https://github.com/almost/sanu';

const LINKS = {
  '': GITHUB,
  releases: `${GITHUB}/releases`,
  readme: `${GITHUB}#readme`,
};

/** Points every [data-github] link at the repository, or at the part it names. */
export function fillLinks(root = document) {
  for (const link of root.querySelectorAll('a[data-github]')) {
    link.href = LINKS[link.dataset.github] ?? GITHUB;
  }
}

fillLinks();
