import { spawnSync } from 'node:child_process';
import { existsSync, readFileSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const root = fileURLToPath(new URL('../..', import.meta.url));
const configPath = path.join(root, 'scripts', 'qa', 'ratchets.json');

function fail(message) {
  console.error(message);
  process.exit(1);
}

function execute(command, args) {
  const result = spawnSync(command, args, {
    cwd: root,
    encoding: 'utf8',
    maxBuffer: 64 << 20,
  });
  if (result.error) fail(`Could not run ${command}: ${result.error.message}`);
  return result;
}

function report(gateName, gate, violations) {
  if (!['ratchet', 'blocking'].includes(gate.mode)) {
    fail(`Quality ratchet ${gateName} has invalid mode ${JSON.stringify(gate.mode)}; expected ratchet or blocking.`);
  }
  if (!Number.isInteger(gate.baseline) || gate.baseline < 0) {
    fail(`Quality ratchet ${gateName} has invalid baseline ${JSON.stringify(gate.baseline)}.`);
  }
  const allowed = gate.mode === 'blocking' ? 0 : gate.baseline;
  const count = violations.length;
  const over = count > allowed;
  const detail = `${count} violation(s); baseline ${gate.baseline}; mode ${gate.mode}`;
  if (over) {
    console.log(`::error title=Quality ratchet (${gateName})::${detail}; allowed ${allowed}.`);
  } else if (count > 0) {
    console.log(`::warning title=Quality ratchet (${gateName})::${detail}; existing findings pass in ratchet mode.`);
  }
  console.log(`Quality ratchet [${gateName}]: ${detail} — ${over ? 'FAIL' : 'PASS'}`);
  if (count > 0) {
    const byRule = new Map();
    for (const violation of violations) {
      byRule.set(violation.rule, (byRule.get(violation.rule) ?? 0) + 1);
    }
    const top = [...byRule.entries()].sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0]));
    console.log(
      `  Top rules: ${top
        .slice(0, 8)
        .map(([rule, total]) => `${rule} (${total})`)
        .join(', ')}`,
    );
    for (const violation of violations.slice(0, 20)) console.log(`  ${violation.text}`);
    if (count > 20) console.log(`  ... ${count - 20} more violation(s); see the full command output.`);
  }
  if (over) process.exitCode = 1;
}

function measureClippy() {
  const result = execute('cargo', [
    'clippy',
    '--workspace',
    '--all-targets',
    '--all-features',
    '--locked',
    '--message-format=json',
  ]);
  const diagnostics = new Map();
  const errors = [];
  for (const line of result.stdout.split('\n')) {
    if (!line.trim()) continue;
    let record;
    try {
      record = JSON.parse(line);
    } catch {
      continue;
    }
    if (record.reason !== 'compiler-message' || !record.message) continue;
    const diagnostic = record.message;
    const span = diagnostic.spans?.[0];
    const location = span ? `${span.file_name}:${span.line_start}` : '<unknown>';
    const code = diagnostic.code?.code ?? 'warning';
    const text = `${location}: ${code}: ${diagnostic.message}`;
    if (diagnostic.level === 'error') {
      errors.push(text);
      continue;
    }
    if (diagnostic.level !== 'warning') continue;
    const key = `${code}|${diagnostic.message}|${span ? `${span.file_name}:${span.line_start}:${span.column_start}` : ''}`;
    if (!diagnostics.has(key)) diagnostics.set(key, { rule: code, text });
  }
  if (errors.length > 0 || result.status !== 0) {
    for (const error of errors.slice(0, 20)) console.error(`  ${error}`);
    if (result.stderr.trim()) console.error(result.stderr.trim().split('\n').slice(-20).join('\n'));
    fail('cargo clippy did not complete cleanly; compiler errors are always blocking.');
  }
  return [...diagnostics.values()];
}

const eslintLimitRules = new Set(['complexity', 'max-lines', 'max-params']);

function measureEslint() {
  const result = execute('npx', ['eslint', '.', '--format', 'json']);
  if (result.status !== 0 && result.status !== 1) {
    if (result.stderr.trim()) console.error(result.stderr.trim().split('\n').slice(-20).join('\n'));
    fail('ESLint did not complete cleanly.');
  }
  let results;
  try {
    results = JSON.parse(result.stdout);
  } catch {
    if (result.stderr.trim()) console.error(result.stderr.trim().split('\n').slice(-20).join('\n'));
    fail('ESLint did not return JSON diagnostics.');
  }
  const violations = [];
  const otherFindings = [];
  for (const fileResult of results) {
    const file = path.relative(root, fileResult.filePath);
    for (const message of fileResult.messages) {
      const rule = message.ruleId ?? 'fatal';
      const finding = {
        rule,
        text: `${file}:${message.line ?? 0}:${message.column ?? 0}: ${rule}: ${message.message}`,
      };
      if (eslintLimitRules.has(rule)) violations.push(finding);
      else otherFindings.push(finding);
    }
  }
  if (otherFindings.length > 0) {
    for (const finding of otherFindings.slice(0, 20)) console.error(`  ${finding.text}`);
    if (otherFindings.length > 20) console.error(`  ... ${otherFindings.length - 20} more finding(s).`);
    fail('ESLint reported findings outside the eslint-limits rules; other lint findings are always blocking.');
  }
  if (result.status !== 0 && violations.length === 0) fail('ESLint exited with an error but reported no diagnostics.');
  return violations;
}

function measureTypecheck() {
  const result = execute('npx', ['tsc', '--noEmit', '--pretty', 'false']);
  const output = `${result.stdout}\n${result.stderr}`;
  const violations = [];
  for (const line of output.split('\n')) {
    const match = line.match(/error (TS\d+):/);
    if (!match) continue;
    violations.push({ rule: match[1], text: line.trim() });
  }
  if (result.status !== 0 && violations.length === 0) {
    if (output.trim()) console.error(output.trim().split('\n').slice(-20).join('\n'));
    fail('TypeScript did not complete cleanly.');
  }
  return violations;
}

const sourceRoots = ['crates/core/src', 'web/src', 'web/js'];
const sourcePattern = /\.(rs|js|mjs|mts|ts)$/;

function discoverSourceFiles() {
  const result = execute('git', ['ls-files', '-z', '--', ...sourceRoots]);
  if (result.status !== 0) {
    fail(`Could not list tracked source files: ${result.stderr.trim() || 'git ls-files failed'}`);
  }
  return result.stdout
    .split('\0')
    .filter((file) => file && sourcePattern.test(file))
    .sort();
}

function countLines(content) {
  if (content === '') return 0;
  return content.split('\n').length - (content.endsWith('\n') ? 1 : 0);
}

function measureFileSize(gate) {
  const ceilings = gate.ceilings;
  if (!ceilings || typeof ceilings !== 'object' || Array.isArray(ceilings)) {
    fail('Quality ratchet file-size is missing its ceilings map.');
  }
  for (const [file, ceiling] of Object.entries(ceilings)) {
    if (!Number.isInteger(ceiling) || ceiling < 0) {
      fail(`Quality ratchet file-size has invalid ceiling ${JSON.stringify(ceiling)} for ${file}.`);
    }
  }
  const tracked = discoverSourceFiles();
  const trackedSet = new Set(tracked);
  const existing = new Set(tracked.filter((file) => existsSync(path.join(root, file))));
  const violations = [];
  for (const file of tracked) {
    if (!existing.has(file)) {
      violations.push({
        rule: 'missing',
        text: `${file}: tracked source file not found in the working tree`,
      });
    } else if (!Object.hasOwn(ceilings, file)) {
      violations.push({
        rule: 'unlisted',
        text: `${file}: missing from file-size ceilings; add its current line count`,
      });
    }
  }
  for (const file of Object.keys(ceilings).sort()) {
    if (!existing.has(file)) {
      if (!trackedSet.has(file)) {
        violations.push({
          rule: 'missing',
          text: `${file}: listed in file-size ceilings but not tracked; remove the stale entry`,
        });
      }
      continue;
    }
    const content = readFileSync(path.join(root, file), 'utf8');
    const lines = countLines(content);
    if (lines > ceilings[file]) {
      violations.push({ rule: 'file-size', text: `${file}: ${lines} lines exceeds ceiling ${ceilings[file]}` });
    }
  }
  return violations;
}

function loadGate(name) {
  let config;
  try {
    config = JSON.parse(readFileSync(configPath, 'utf8'));
  } catch (error) {
    fail(`Could not read quality ratchet configuration: ${error.message}`);
  }
  if (config.schemaVersion !== 1 || !config.gates?.[name]) {
    fail(`Unknown or missing quality ratchet gate: ${name}`);
  }
  return config.gates[name];
}

const gateName = process.argv[2];
if (!gateName) fail('Usage: node scripts/qa/ratchet.mjs <gate-name>');
const gate = loadGate(gateName);

switch (gateName) {
  case 'clippy-pedantic':
    report(gateName, gate, measureClippy());
    break;
  case 'eslint-limits':
    report(gateName, gate, measureEslint());
    break;
  case 'typecheck':
    report(gateName, gate, measureTypecheck());
    break;
  case 'file-size':
    report(gateName, gate, measureFileSize(gate));
    break;
  default:
    fail(`Unsupported quality ratchet gate: ${gateName}`);
}
