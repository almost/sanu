// Serves the folder that bin/site built under /sanu/, as GitHub Pages serves a
// project's site, so that the test catches a link that is not relative.
//
//   node serve.mjs [DIR] [PORT]      DIR is ../../target/site unless given

import { createServer } from 'node:http';
import { readFile, stat } from 'node:fs/promises';
import { extname, join, normalize, resolve, sep } from 'node:path';
import { fileURLToPath } from 'node:url';

const ROOT = resolve(process.argv[2] ?? process.env.SITE_DIR ?? fileURLToPath(new URL('../../target/site', import.meta.url)));
const PORT = Number(process.argv[3] ?? process.env.SITE_PORT ?? 4510);
const BASE = '/sanu/';
const TYPES = {
  '.html': 'text/html; charset=utf-8',
  '.css': 'text/css; charset=utf-8',
  '.js': 'text/javascript; charset=utf-8',
  '.json': 'application/json; charset=utf-8',
  '.wasm': 'application/wasm',
  '.svg': 'image/svg+xml',
  '.txt': 'text/plain; charset=utf-8',
  '.patch': 'text/plain; charset=utf-8',
  '.py': 'text/plain; charset=utf-8',
  '.ts': 'text/plain; charset=utf-8',
  '.tsx': 'text/plain; charset=utf-8',
  '': 'text/plain; charset=utf-8',
};

createServer(async (request, response) => {
  const path = decodeURIComponent(new URL(request.url, 'http://x').pathname);
  if (path === '/sanu') {
    response.writeHead(301, { location: BASE }).end();
    return;
  }
  if (!path.startsWith(BASE)) {
    response.writeHead(404).end('not found');
    return;
  }
  let file = normalize(join(ROOT, path.slice(BASE.length)));
  if (file !== ROOT && !file.startsWith(ROOT + sep)) {
    response.writeHead(403).end();
    return;
  }
  try {
    if ((await stat(file)).isDirectory()) file = join(file, 'index.html');
    const body = await readFile(file);
    response.writeHead(200, { 'content-type': TYPES[extname(file)] ?? 'application/octet-stream' }).end(body);
  } catch {
    response.writeHead(404).end('not found');
  }
}).listen(PORT, '127.0.0.1', () => console.log(`Serving ${ROOT} at http://127.0.0.1:${PORT}${BASE}`));
