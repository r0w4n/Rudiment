// Deterministic release identity for the offline service worker.
//
// The identity is a digest of every deployed output except the build
// provenance marker. `web/sw.js` itself participates (with its release
// placeholder normalised), so a caching-strategy change also produces a new
// release instead of reusing an existing cache. `dist/sw.js` is stamped last;
// its stamped value is excluded from its own digest.
import { createHash } from 'node:crypto';
import { readFile, readdir, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

export const RELEASE_MARKER = '__RUDIMENT_RELEASE__';
const PROVENANCE_MARKER = '.rudiment-build.json';
const RELEASE_ASSIGNMENT = /const RELEASE = '[^']*';/;
const UNSTAMPED_ASSIGNMENT = /const RELEASE = '__RUDIMENT_RELEASE__';/g;

async function outputFiles(directory, root = directory) {
  const files = [];
  for (const entry of await readdir(directory, { withFileTypes: true })) {
    const file = path.join(directory, entry.name);
    if (entry.isDirectory()) files.push(...(await outputFiles(file, root)));
    else if (entry.isFile()) files.push(path.relative(root, file).split(path.sep).join('/'));
  }
  return files;
}

export async function releaseDigest(directory) {
  const files = (await outputFiles(directory))
    .filter((file) => file !== PROVENANCE_MARKER)
    .sort();
  if (!files.includes('index.html') || !files.includes('sw.js')) {
    throw new Error(`Expected dist/index.html and dist/sw.js in ${directory}`);
  }
  const hash = createHash('sha256');
  for (const file of files) {
    hash.update(`path:${file}`).update('\0');
    let content = await readFile(path.join(directory, file));
    if (file === 'sw.js') {
      // Stamped or unstamped input yields the same identity.
      content = Buffer.from(content.toString('utf8').replace(RELEASE_ASSIGNMENT, "const RELEASE = '__RUDIMENT_RELEASE__';"));
    }
    hash.update(content.length.toString(16)).update('\0').update(content);
  }
  return hash.digest('hex').slice(0, 20);
}

export async function stampServiceWorker(directory) {
  const release = await releaseDigest(directory);
  const worker = path.join(directory, 'sw.js');
  const source = await readFile(worker, 'utf8');
  const occurrences = [...source.matchAll(UNSTAMPED_ASSIGNMENT)].length;
  if (occurrences !== 1) {
    throw new Error(`Expected exactly one unstamped RELEASE assignment in ${worker}, found ${occurrences}`);
  }
  await writeFile(worker, source.replace(UNSTAMPED_ASSIGNMENT, `const RELEASE = '${release}';`));
  return release;
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const release = await stampServiceWorker(path.resolve('dist'));
  console.log(`Stamped service worker release ${release}`);
}
