// Controlled local deployment fixture for PWA lifecycle tests.
//
// Cross-version update, interrupted-install and scope-isolation behaviour need
// two distinguishable deployments of the same built app. This clones `dist`
// into temporary release directories, relabels a release, and serves them from
// one local origin so tests never touch production hosting.
import { cp, mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import http from 'node:http';
import type { AddressInfo } from 'node:net';
import os from 'node:os';
import path from 'node:path';

const CONTENT_TYPES: Record<string, string> = {
  '.css': 'text/css',
  '.html': 'text/html',
  '.js': 'text/javascript',
  '.json': 'application/json',
  '.m4a': 'audio/mp4',
  '.mid': 'audio/midi',
  '.png': 'image/png',
  '.svg': 'image/svg+xml',
  '.wasm': 'application/wasm',
  '.wav': 'audio/wav',
};

interface Mount {
  prefix: string;
  root: string;
  missing: Set<string>;
}

export async function cloneRelease(source: string, label: string) {
  const directory = await mkdtemp(path.join(os.tmpdir(), `rudiment-pwa-${label}-`));
  await cp(source, directory, { recursive: true });
  return directory;
}

export async function relabelRelease(directory: string, label: string) {
  const indexPath = path.join(directory, 'index.html');
  const html = await readFile(indexPath, 'utf8');
  if (!html.includes('</head>')) throw new Error(`${indexPath} has no head`);
  await writeFile(
    indexPath,
    html.replace('</head>', `  <meta name="rudiment-test-release" content="${label}" />\n  </head>`),
  );
  const workerPath = path.join(directory, 'sw.js');
  const worker = await readFile(workerPath, 'utf8');
  const assignment = /const RELEASE = '[^']+';/;
  if (!assignment.test(worker)) throw new Error(`${workerPath} is not stamped`);
  await writeFile(workerPath, worker.replace(assignment, `const RELEASE = '${label}';`));
}

export async function removeRelease(directory: string) {
  await rm(directory, { recursive: true, force: true });
}

export async function startPwaServer(initial: Array<{ prefix: string; root: string; missing?: string[] }>) {
  const mounts: Mount[] = initial.map((mount) => ({
    ...mount,
    missing: new Set(mount.missing ?? []),
  }));
  const server = http.createServer(async (request, response) => {
    try {
      const pathname = decodeURIComponent(new URL(request.url ?? '/', 'http://127.0.0.1').pathname);
      const mount = [...mounts]
        .sort((left, right) => right.prefix.length - left.prefix.length)
        .find((candidate) => pathname.startsWith(candidate.prefix));
      if (!mount) {
        response.writeHead(404).end('no deployment mounted here');
        return;
      }
      let relative = pathname.slice(mount.prefix.length);
      if (!relative || relative.endsWith('/')) relative += 'index.html';
      if (mount.missing.has(relative)) {
        response.writeHead(404).end('fixture asset intentionally missing');
        return;
      }
      const root = path.resolve(mount.root);
      const file = path.resolve(root, relative);
      if (!file.startsWith(`${root}${path.sep}`)) {
        response.writeHead(403).end('outside deployment root');
        return;
      }
      const body = await readFile(file);
      response.writeHead(200, {
        'content-type': CONTENT_TYPES[path.extname(file)] ?? 'application/octet-stream',
        // Keep update checks deterministic: the browser must always re-read
        // the worker and document from this fixture.
        'cache-control': relative === 'sw.js' || relative === 'index.html' ? 'no-store' : 'no-cache',
      });
      response.end(body);
    } catch {
      response.writeHead(404).end('not found');
    }
  });
  await new Promise<void>((resolve) => server.listen(0, '127.0.0.1', resolve));
  const { port } = server.address() as AddressInfo;
  const mount = (prefix: string) => {
    const found = mounts.find((candidate) => candidate.prefix === prefix);
    if (!found) throw new Error(`No mount ${prefix}`);
    return found;
  };
  return {
    origin: `http://127.0.0.1:${port}`,
    setRoot(prefix: string, root: string) {
      mount(prefix).root = root;
    },
    setMissing(prefix: string, missing: string[]) {
      mount(prefix).missing = new Set(missing);
    },
    async close() {
      await new Promise<void>((resolve, reject) =>
        server.close((error) => (error ? reject(error) : resolve())),
      );
    },
  };
}
