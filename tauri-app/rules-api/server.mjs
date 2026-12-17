import { createHash } from 'node:crypto';
import { readFile } from 'node:fs/promises';
import { createServer } from 'node:http';
import { resolve } from 'node:path';

const root = process.argv[2];
if (!root) throw Error('Usage: node rules-api/server.mjs <public-directory> [port]');
const port = Number(process.env.PORT || process.argv[3] || 8787);
const prefix = '/v1/rules/windows/stable/';
const publicDir = resolve(root, 'v1', 'rules', 'windows', 'stable');

createServer(async (req, res) => {
  const route = req.url?.split('?')[0] || '';
  const relative = route.startsWith(prefix) ? route.slice(prefix.length) : '';
  if (relative !== 'manifest.json' && !/^revisions\/[1-9][0-9]*\.json$/.test(relative)) {
    res.writeHead(404).end();
    return;
  }
  if (req.method !== 'GET' && req.method !== 'HEAD') {
    res.writeHead(405, { Allow: 'GET, HEAD' }).end();
    return;
  }
  try {
    const bytes = await readFile(resolve(publicDir, relative));
    const etag = '"sha256-' + createHash('sha256').update(bytes).digest('hex') + '"';
    const headers = {
      'Content-Type': 'application/json; charset=utf-8',
      'Cache-Control': relative === 'manifest.json' ? 'public, max-age=60, must-revalidate' : 'public, max-age=31536000, immutable',
      ETag: etag,
    };
    if (req.headers['if-none-match']?.split(',').some((tag) => ['*', etag, 'W/' + etag].includes(tag.trim()))) {
      res.writeHead(304, headers).end();
      return;
    }
    res.writeHead(200, { ...headers, 'Content-Length': bytes.length }).end(req.method === 'HEAD' ? undefined : bytes);
  } catch (error) {
    res.writeHead(error.code === 'ENOENT' ? 404 : 500).end();
  }
}).listen(port, process.env.HOST || '127.0.0.1', () => console.log('Rules API listening on port ' + port));

