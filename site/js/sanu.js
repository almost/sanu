// Talks to worker.js. One worker per page; a worker whose module crashed is
// replaced by a fresh one on the next request.

export class SanuError extends Error {
  constructor(kind, message) {
    super(message);
    this.kind = kind;
  }
}

export class Sanu {
  #worker = null;
  #pending = new Map();
  #next = 1;
  #ready = false;
  #listeners = new Set();

  /** Whether the module has loaded in the current worker. */
  get ready() { return this.#ready; }

  /**
   * Calls `listener(state, details)` as the module loads. The state is 'loading',
   * 'progress' (details has loaded, fraction and total, as worker.js says),
   * 'starting', 'ready', or 'failed' when it did not load.
   */
  onStatus(listener) { this.#listeners.add(listener); }

  #say(state, details = {}) {
    for (const listener of this.#listeners) listener(state, details);
  }

  #start() {
    const worker = new Worker(new URL('./worker.js', import.meta.url), { type: 'module' });
    worker.onmessage = ({ data }) => {
      if (data.status) {
        this.#ready = data.status === 'ready';
        this.#say(data.status, data);
        return;
      }
      const call = this.#pending.get(data.id);
      if (!call) return;
      this.#pending.delete(data.id);
      if (data.ok) call.resolve(data.value);
      else {
        if (data.kind === 'load') this.#say('failed');
        if (data.kind === 'trap') this.#stop(worker);
        call.reject(new SanuError(data.kind, data.message));
      }
    };
    // The worker script itself failed, for example when the module's JavaScript
    // is missing. Every call waiting on it fails, and the next call starts afresh.
    worker.onerror = (event) => {
      event.preventDefault();
      this.#stop(worker, new SanuError('load', event.message || 'the worker did not start'));
    };
    this.#worker = worker;
    return worker;
  }

  #stop(worker, error) {
    worker.terminate();
    if (this.#worker === worker) {
      this.#worker = null;
      this.#ready = false;
    }
    if (error) {
      this.#say('failed');
      for (const call of this.#pending.values()) call.reject(error);
      this.#pending.clear();
    }
  }

  #call(message) {
    const worker = this.#worker ?? this.#start();
    const id = this.#next++;
    return new Promise((resolve, reject) => {
      this.#pending.set(id, { resolve, reject });
      worker.postMessage({ ...message, id });
    });
  }

  /** The table of languages, as `sanu languages --json` gives it. */
  languages() { return this.#call({ op: 'languages' }); }

  /**
   * What `sanu --json --width WIDTH` gives for the two texts. A null side is a
   * missing file. `pathOrLanguage` is a language name or a file name.
   */
  diff(old, new_, pathOrLanguage, width) {
    return this.#call({ op: 'diff', old, new: new_, pathOrLanguage, width });
  }
}

/** A sentence for the reader about a failed call. */
export function explain(error) {
  if (error instanceof SanuError) {
    if (error.kind === 'load') return `Šanû could not load in this browser (${error.message}). Reload the page to try again.`;
    if (error.kind === 'trap') return 'Šanû crashed on these files and could not finish. Try again, or change the files or the language.';
    return `The comparison could not finish: ${error.message}`;
  }
  return `The comparison could not finish: ${error?.message ?? error}`;
}
