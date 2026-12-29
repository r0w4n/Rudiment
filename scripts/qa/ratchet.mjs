import { spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { eslintLimitRules as eslintLimitRuleNames } from './ratchet-rules.mjs';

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

// Pure validators (throw on invalid input; CLI wraps via fail).
export function assertValidGate(gateName, gate) {
  if (!gate || typeof gate !== 'object' || Array.isArray(gate)) {
    throw new Error(`Quality ratchet ${gateName} is not a valid gate object.`);
  }
  if (!['ratchet', 'blocking'].includes(gate.mode)) {
    throw new Error(
      `Quality ratchet ${gateName} has invalid mode ${JSON.stringify(gate.mode)}; expected ratchet or blocking.`,
    );
  }
  if (!Number.isInteger(gate.baseline) || gate.baseline < 0) {
    throw new Error(`Quality ratchet ${gateName} has invalid baseline ${JSON.stringify(gate.baseline)}.`);
  }
  if (gateName === 'file-size') {
    const ceilings = gate.ceilings;
    if (!ceilings || typeof ceilings !== 'object' || Array.isArray(ceilings)) {
      throw new Error('Quality ratchet file-size is missing its ceilings map.');
    }
    for (const [file, ceiling] of Object.entries(ceilings)) {
      if (!Number.isInteger(ceiling) || ceiling < 0) {
        throw new Error(`Quality ratchet file-size has invalid ceiling ${JSON.stringify(ceiling)} for ${file}.`);
      }
    }
  }
}

export function evaluateGate(gate, violations) {
  assertValidGate('gate', gate);
  const allowed = gate.mode === 'blocking' ? 0 : gate.baseline;
  const count = violations.length;
  return { allowed, count, over: count > allowed };
}

function writeDiagnosticLog(gateName, findings) {
  const logPath = path.join(root, 'quality-results', 'logs', `ratchet-${gateName}-blocking.log`);
  try {
    mkdirSync(path.dirname(logPath), { recursive: true });
    writeFileSync(logPath, findings.map((finding) => finding.text ?? String(finding)).join('\n') + '\n');
  } catch (error) {
    console.error(`Could not persist blocking diagnostics to ${logPath}: ${error.message}`);
    return null;
  }
  return path.relative(root, logPath);
}

function report(gateName, gate, violations) {
  try {
    assertValidGate(gateName, gate);
  } catch (error) {
    fail(error.message);
  }
  const { allowed, count, over } = evaluateGate(gate, violations);
  const detail = `${count} violation(s); baseline ${gate.baseline}; mode ${gate.mode}`;
  if (over) {
    console.log(`::error title=Quality ratchet (${gateName})::${detail}; allowed ${allowed}.`);
  } else if (count > 0) {
    console.log(`::warning title=Quality ratchet (${gateName})::${detail}; existing findings pass in ratchet mode.`);
  }
  console.log(`Quality ratchet [${gateName}]: ${detail} — ${over ? 'FAIL' : 'PASS'}`);
  if (count > 0) {
    try {
      mkdirSync(path.join(root, 'quality-results', 'logs'), { recursive: true });
      writeFileSync(
        path.join(root, 'quality-results', 'logs', `ratchet-${gateName}.log`),
        violations.map((violation) => violation.text).join('\n') + '\n',
      );
    } catch {
      // Best effort; the summary below is still printed.
    }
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
    if (count > 20) {
      console.log(`  ... ${count - 20} more violation(s); full list: quality-results/logs/ratchet-${gateName}.log`);
    }
  }
  if (over) process.exitCode = 1;
}

// --- Clippy ---

export function parseClippyJson(text) {
  const diagnostics = new Map();
  const errors = [];
  const nonPedantic = [];
  for (const line of text.split('\n')) {
    if (!line.trim()) continue;
    let record;
    try {
      record = JSON.parse(line);
    } catch {
      continue;
    }
    if (record.reason !== 'compiler-message' || !record.message) continue;
    const diagnostic = record.message;
    const spans = diagnostic.spans || [];
    const span = spans.find((entry) => entry && entry.is_primary) || spans[0];
    const location = span ? `${span.file_name}:${span.line_start}` : '<unknown>';
    const code = diagnostic.code?.code ?? 'warning';
    const rendered = `${location}: ${code}: ${diagnostic.message}`;
    if (diagnostic.level === 'error') {
      errors.push(rendered);
      continue;
    }
    if (diagnostic.level !== 'warning') continue;
    if (!code.startsWith('clippy::')) nonPedantic.push(rendered);
    const key = `${code}|${diagnostic.message}|${
      span ? `${span.file_name}:${span.line_start}:${span.column_start}` : ''
    }`;
    if (!diagnostics.has(key)) diagnostics.set(key, { rule: code, text: rendered });
  }
  return { warnings: [...diagnostics.values()], errors, nonPedantic };
}

function measureClippy() {
  // Keep the former `-D warnings` behavior for rustc/default Clippy lints,
  // while allowing only the explicitly enabled pedantic group to be ratcheted.
  const strictResult = execute('cargo', [
    'clippy',
    '--workspace',
    '--all-targets',
    '--all-features',
    '--locked',
    '--message-format=json',
    '--',
    '-A',
    'clippy::pedantic',
    '-D',
    'warnings',
  ]);
  const strictDiagnostics = parseClippyJson(strictResult.stdout);
  const strictFindings = [...strictDiagnostics.errors, ...strictDiagnostics.nonPedantic].map((text) => ({ text }));
  if (strictFindings.length > 0 || strictResult.status !== 0) {
    const log = writeDiagnosticLog('clippy-pedantic', strictFindings);
    for (const finding of strictFindings.slice(0, 20)) console.error(`  ${finding.text}`);
    if (strictFindings.length > 20) console.error(`  ... ${strictFindings.length - 20} more; full list: ${log}`);
    if (strictResult.stderr.trim()) console.error(strictResult.stderr.trim().split('\n').slice(-20).join('\n'));
    fail(`cargo clippy reported blocking diagnostics${log ? `; full list: ${log}` : ''}.`);
  }

  const pedanticResult = execute('cargo', [
    'clippy',
    '--workspace',
    '--all-targets',
    '--all-features',
    '--locked',
    '--message-format=json',
    '--',
    '-A',
    'clippy::all',
    '-W',
    'clippy::pedantic',
  ]);
  const { warnings, errors, nonPedantic } = parseClippyJson(pedanticResult.stdout);
  const blocking = [...errors, ...nonPedantic].map((text) => ({ text }));
  if (blocking.length > 0 || pedanticResult.status !== 0) {
    const log = writeDiagnosticLog('clippy-pedantic', blocking);
    for (const finding of blocking.slice(0, 20)) console.error(`  ${finding.text}`);
    if (blocking.length > 20) console.error(`  ... ${blocking.length - 20} more; full list: ${log}`);
    if (pedanticResult.stderr.trim()) console.error(pedanticResult.stderr.trim().split('\n').slice(-20).join('\n'));
    fail(`cargo clippy did not complete cleanly${log ? `; full list: ${log}` : ''}.`);
  }
  return warnings;
}

// --- ESLint ---
const eslintLimitRules = new Set(eslintLimitRuleNames);

export function parseEslintJson(text) {
  const results = JSON.parse(text);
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
  return { violations, otherFindings };
}

function measureEslint() {
  const result = execute('npx', ['--no-install', 'eslint', '.', '--format', 'json']);
  if (result.status !== 0 && result.status !== 1) {
    if (result.stderr.trim()) console.error(result.stderr.trim().split('\n').slice(-20).join('\n'));
    fail('ESLint did not complete cleanly.');
  }
  let parsed;
  try {
    parsed = parseEslintJson(result.stdout);
  } catch {
    if (result.stderr.trim()) console.error(result.stderr.trim().split('\n').slice(-20).join('\n'));
    fail('ESLint did not return JSON diagnostics.');
  }
  const { violations, otherFindings } = parsed;
  if (otherFindings.length > 0) {
    const log = writeDiagnosticLog('eslint-limits', otherFindings);
    for (const finding of otherFindings.slice(0, 20)) console.error(`  ${finding.text}`);
    if (otherFindings.length > 20) {
      console.error(`  ... ${otherFindings.length - 20} more finding(s); full list: ${log}`);
    }
    fail(`ESLint reported findings outside the eslint-limits rules${log ? `; full list: ${log}` : ''}.`);
  }
  if (result.status !== 0 && violations.length === 0) fail('ESLint exited with an error but reported no diagnostics.');
  return violations;
}

// --- Typecheck ---

export function parseTypecheckOutput(text, options = {}) {
  const strictFiles = new Set(options.strictFiles || []);
  const violations = [];
  const configErrors = [];
  const strictViolations = [];
  for (const rawLine of text.split('\n')) {
    const line = rawLine.trim();
    if (!line) continue;
    const anchored = line.match(/^(.+?)\((\d+),(\d+)\): error (TS\d+):/);
    if (anchored) {
      const file = anchored[1];
      const code = anchored[4];
      const finding = { rule: code, text: line, file };
      if (/^TS[56]\d{3}$/.test(code) || /(^|[/\\])tsconfig(?:\.[^/\\]+)?$/i.test(file)) {
        configErrors.push(finding);
      } else if (strictFiles.has(file)) {
        strictViolations.push(finding);
      } else {
        violations.push(finding);
      }
      continue;
    }
    const loose = line.match(/error (TS\d+):/);
    if (loose) {
      const code = loose[1];
      const finding = { rule: code, text: line, file: null };
      configErrors.push(finding);
    }
  }
  return { violations, configErrors, strictViolations };
}

function measureTypecheck(gate) {
  const result = execute('npx', ['--no-install', 'tsc', '--noEmit', '--pretty', 'false']);
  const output = `${result.stdout}\n${result.stderr}`;
  const { violations, configErrors, strictViolations } = parseTypecheckOutput(output, {
    strictFiles: gate.strictFiles || [],
  });
  if (configErrors.length > 0 || strictViolations.length > 0) {
    const findings = [...configErrors, ...strictViolations];
    const log = writeDiagnosticLog('typecheck', findings);
    for (const finding of findings.slice(0, 20)) console.error(`  ${finding.text}`);
    if (findings.length > 20) console.error(`  ... ${findings.length - 20} more; full list: ${log}`);
    fail(`TypeScript reported blocking diagnostics${log ? `; full list: ${log}` : ''}.`);
  }
  if (result.status !== 0 && violations.length === 0) {
    if (output.trim()) console.error(output.trim().split('\n').slice(-20).join('\n'));
    fail('TypeScript did not complete cleanly.');
  }
  return violations;
}

// --- File size ---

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

export function countLines(content) {
  if (content === '') return 0;
  return content.split('\n').length - (content.endsWith('\n') ? 1 : 0);
}

export function analyzeFileSizes({ ceilings, tracked, fileExists, readLines }) {
  const trackedSet = new Set(tracked);
  const violations = [];
  for (const file of tracked) {
    if (!fileExists(file)) {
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
    if (!fileExists(file)) {
      if (!trackedSet.has(file)) {
        violations.push({
          rule: 'missing',
          text: `${file}: listed in file-size ceilings but not tracked; remove the stale entry`,
        });
      }
      continue;
    }
    if (!trackedSet.has(file)) continue;
    const lines = readLines(file);
    if (lines > ceilings[file]) {
      violations.push({ rule: 'file-size', text: `${file}: ${lines} lines exceeds ceiling ${ceilings[file]}` });
    } else if (lines < ceilings[file]) {
      violations.push({
        rule: 'stale-ceiling',
        text: `${file}: ${lines} lines is below ceiling ${ceilings[file]}; lower the ceiling`,
      });
    }
  }
  return violations;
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
  const violations = analyzeFileSizes({
    ceilings,
    tracked,
    fileExists: (file) => existsSync(path.join(root, file)),
    readLines: (file) => countLines(readFileSync(path.join(root, file), 'utf8')),
  });
  return violations;
}

// --- Config loading ---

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

function main() {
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
      report(gateName, gate, measureTypecheck(gate));
      break;
    case 'file-size':
      report(gateName, gate, measureFileSize(gate));
      break;
    default:
      fail(`Unsupported quality ratchet gate: ${gateName}`);
  }
}

const isMain = Boolean(process.argv[1]) && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url);
if (isMain) main();
