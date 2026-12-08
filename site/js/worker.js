// Runs Šanû's WebAssembly module off the page's main thread. It loads the module
// once, on the first request, and answers requests in order.
//
// Asked:    {id, op: 'diff', old, new, pathOrLanguage, width} or {id, op: 'languages'}
// Answers:  {id, ok: true, value} or {id, ok: false, kind, message}, where kind is
//           'load' (the module did not load), 'error' (a bad request) or 'trap'
//           (the module crashed and this worker is no good any more).
// Also says {status: 'loading'}, then {status: 'progress', loaded, fraction, total}
// as the module downloads, {status: 'starting'} once it has, and {status: 'ready'}.
// `loaded` counts bytes of the module, `fraction` is how much of it came (or null
// when that is not known), and `total` is the size of the download (or null).

import init, * as sanu from '../wasm/sanu_wasm.js';

const { diff, languages } = sanu;

let ready = null;
let broken = false;

const MODULE = new URL('../wasm/sanu_wasm_bg.wasm', import.meta.url);
// bin/site writes the size of the module here. A server that compresses it gives
// the size of what it sends, if anything, and the body counts bytes of the module,
// so this is what tells how far it has come.
const SIZE = new URL('../wasm/size.json', import.meta.url);
// How often, in bytes, to say how far the download has come.
const STEP = 64 * 1024;

/**
 * Fetches Šanû's module, saying how far it has come as it arrives. Gives a
 * Response, which can compile as it streams in.
 */
async function fetchModule() {
  const [response, size] = await Promise.all([
    fetch(MODULE),
    fetch(SIZE).then((r) => (r.ok ? r.json() : null)).catch(() => null),
  ]);
  if (!response.ok || !response.body) return response;
  const encoded = (response.headers.get('content-encoding') ?? 'identity') !== 'identity';
  const length = Number(response.headers.get('content-length')) || null;
  const bytes = size?.bytes || (encoded ? null : length);
  const total = length ?? (encoded ? null : bytes);
  let loaded = 0;
  let said = -STEP;
  const say = () => {
    said = loaded;
    postMessage({ status: 'progress', loaded, fraction: bytes ? Math.min(1, loaded / bytes) : null, total });
  };
  say();
  const counter = new TransformStream({
    transform(chunk, controller) {
      loaded += chunk.byteLength;
      if (loaded - said >= STEP) say();
      controller.enqueue(chunk);
    },
    flush() {
      say();
      postMessage({ status: 'starting' });
    },
  });
  return new Response(response.body.pipeThrough(counter), { headers: { 'content-type': 'application/wasm' } });
}

function load() {
  if (!ready) {
    postMessage({ status: 'loading' });
    ready = fetchModule()
      .then((module) => init({ module_or_path: module }))
      .then(() => postMessage({ status: 'ready' }))
      .catch((error) => {
        // Let the next request try again.
        ready = null;
        throw error;
      });
  }
  return ready;
}

onmessage = async ({ data }) => {
  const { id, op } = data;
  if (broken) {
    postMessage({ id, ok: false, kind: 'trap', message: 'Šanû stopped after an earlier crash' });
    return;
  }
  try {
    await load();
  } catch (error) {
    postMessage({ id, ok: false, kind: 'load', message: String(error?.message ?? error) });
    return;
  }
  try {
    const value = op === 'languages'
      ? JSON.parse(languages())
      : JSON.parse(diff(data.old, data.new, data.pathOrLanguage, data.width));
    postMessage({ id, ok: true, value });
  } catch (error) {
    // A Rust panic aborts the instance, which then throws a RuntimeError. Its stack
    // and heap may be half way through a change, so it must not run again.
    const trap = error instanceof WebAssembly.RuntimeError;
    if (trap) broken = true;
    postMessage({ id, ok: false, kind: trap ? 'trap' : 'error', message: String(error?.message ?? error) });
  }
};
