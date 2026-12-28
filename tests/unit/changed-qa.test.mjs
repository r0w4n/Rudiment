import { test } from 'node:test';
import assert from 'node:assert/strict';
import { mkdtempSync, rmSync, unlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { execFileSync } from 'node:child_process';
import { selectStagedChecks, stagedFiles } from '../../scripts/qa/changed.mjs';

function git(root, args) {
  const env = Object.fromEntries(Object.entries(process.env).filter(([key]) => !key.startsWith('GIT_')));
  execFileSync('git', args, { cwd: root, stdio: 'ignore', env });
}

test('staged-file selection covers TSX, JSX, CSS, HTML and deletions', () => {
  const root = mkdtempSync(path.join(tmpdir(), 'rudiment-changed-qa-'));
  git(root, ['init', '-q']);
  git(root, ['config', 'user.email', 'qa@example.com']);
  git(root, ['config', 'user.name', 'QA']);
  writeFileSync(path.join(root, 'deleted.css'), 'a {}\n');
  writeFileSync(path.join(root, 'baseline.ts'), 'export const x = 1;\n');
  git(root, ['add', '-A']);
  git(root, ['commit', '-qm', 'baseline']);

  unlinkSync(path.join(root, 'deleted.css'));
  writeFileSync(path.join(root, 'component.tsx'), 'export default () => null;\n');
  writeFileSync(path.join(root, 'component.jsx'), 'export default () => null;\n');
  writeFileSync(path.join(root, 'page.html'), '<p>ok</p>\n');
  writeFileSync(path.join(root, 'styles.css'), 'p { color: red; }\n');
  writeFileSync(path.join(root, 'lib.rs'), 'fn main() {}\n');
  git(root, ['add', '-A']);

  const files = stagedFiles(root);
  const selected = selectStagedChecks(files, root);
  assert.ok(files.includes('deleted.css'));
  assert.equal(selected.rustFmt, true);
  assert.ok(selected.eslint.includes('component.tsx'));
  assert.ok(selected.eslint.includes('component.jsx'));
  assert.ok(selected.prettier.includes('component.tsx'));
  assert.ok(selected.prettier.includes('styles.css'));
  assert.ok(selected.prettier.includes('page.html'));
  assert.ok(!selected.existing.includes('deleted.css'));
  rmSync(root, { recursive: true, force: true });
});
