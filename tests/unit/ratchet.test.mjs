import { test } from 'node:test';
import assert from 'node:assert/strict';
import {
  analyzeFileSizes,
  assertValidGate,
  countLines,
  evaluateGate,
  parseClippyJson,
  parseEslintJson,
  parseTypecheckOutput,
} from '../../scripts/qa/ratchet.mjs';
import { eslintLimitRuleSettings, eslintLimitRules } from '../../scripts/qa/ratchet-rules.mjs';

test('countLines handles trailing newlines and empty content', () => {
  assert.equal(countLines(''), 0);
  assert.equal(countLines('a'), 1);
  assert.equal(countLines('a\n'), 1);
  assert.equal(countLines('a\nb\n'), 2);
  assert.equal(countLines('a\nb'), 2);
});

test('evaluateGate passes at baseline and fails above it', () => {
  const gate = { mode: 'ratchet', baseline: 2 };
  assert.equal(evaluateGate(gate, [{}, {}]).over, false);
  assert.equal(evaluateGate(gate, [{}, {}, {}]).over, true);
});

test('evaluateGate blocking mode allows zero only', () => {
  const gate = { mode: 'blocking', baseline: 0 };
  assert.equal(evaluateGate(gate, []).over, false);
  assert.equal(evaluateGate(gate, [{}]).over, true);
});

test('assertValidGate rejects invalid mode, baseline and ceilings', () => {
  assert.throws(() => assertValidGate('g', { mode: 'nope', baseline: 0 }), /invalid mode/);
  assert.throws(() => assertValidGate('g', { mode: 'ratchet', baseline: -1 }), /invalid baseline/);
  assert.throws(() => assertValidGate('g', { mode: 'ratchet', baseline: 1.5 }), /invalid baseline/);
  assert.throws(() => assertValidGate('file-size', { mode: 'ratchet', baseline: 0 }), /ceilings map/);
  assert.throws(
    () => assertValidGate('file-size', { mode: 'ratchet', baseline: 0, ceilings: { 'a.js': -1 } }),
    /invalid ceiling/,
  );
});

test('parseClippyJson reports compiler errors and non-pedantic warnings', () => {
  const errorLine = JSON.stringify({
    reason: 'compiler-message',
    message: {
      level: 'error',
      message: 'boom',
      spans: [{ file_name: 'a.rs', line_start: 1, column_start: 1, is_primary: true }],
      code: { code: 'E0308' },
    },
  });
  const nonPedanticLine = JSON.stringify({
    reason: 'compiler-message',
    message: {
      level: 'warning',
      message: 'unused',
      spans: [{ file_name: 'a.rs', line_start: 2, column_start: 1, is_primary: true }],
      code: { code: 'unused_variables' },
    },
  });
  const pedanticLine = JSON.stringify({
    reason: 'compiler-message',
    message: {
      level: 'warning',
      message: 'pedantic thing',
      spans: [{ file_name: 'a.rs', line_start: 3, column_start: 1, is_primary: true }],
      code: { code: 'clippy::must_use_candidate' },
    },
  });
  const parsed = parseClippyJson([errorLine, nonPedanticLine, pedanticLine].join('\n'));
  assert.equal(parsed.errors.length, 1);
  assert.equal(parsed.nonPedantic.length, 1);
  assert.equal(parsed.warnings.length, 2);
  assert.ok(parsed.warnings.some((v) => v.rule === 'clippy::must_use_candidate'));
});

test('parseClippyJson preserves default Clippy lints as blocking errors under strict flags', () => {
  const line = JSON.stringify({
    reason: 'compiler-message',
    message: {
      level: 'error',
      message: 'single character pattern',
      spans: [{ file_name: 'a.rs', line_start: 4, column_start: 1, is_primary: true }],
      code: { code: 'clippy::single_char_pattern' },
    },
  });
  const parsed = parseClippyJson(line);
  assert.equal(parsed.errors.length, 1);
  assert.match(parsed.errors[0], /clippy::single_char_pattern/);
  assert.equal(parsed.warnings.length, 0);
});

test('parseClippyJson deduplicates by primary span location', () => {
  const make = (col) =>
    JSON.stringify({
      reason: 'compiler-message',
      message: {
        level: 'warning',
        message: 'msg',
        spans: [
          { file_name: 'x.rs', line_start: 5, column_start: 9, is_primary: false },
          { file_name: 'x.rs', line_start: 5, column_start: col, is_primary: true },
        ],
        code: { code: 'clippy::cast_lossless' },
      },
    });
  const parsed = parseClippyJson([make(1), make(1)].join('\n'));
  assert.equal(parsed.warnings.length, 1);
});

test('parseEslintJson separates limit findings from other findings', () => {
  const text = JSON.stringify([
    {
      filePath: '/repo/a.js',
      messages: [
        { ruleId: 'complexity', line: 1, column: 1, message: 'too complex' },
        { ruleId: 'no-unused-vars', line: 2, column: 1, message: 'unused' },
        { ruleId: 'max-lines', line: 3, column: 1, message: 'too long' },
      ],
    },
  ]);
  const parsed = parseEslintJson(text);
  assert.equal(parsed.violations.length, 2);
  assert.equal(parsed.otherFindings.length, 1);
  assert.equal(parsed.otherFindings[0].rule, 'no-unused-vars');
});

test('shared ESLint limit settings define the ratcheted rule names', () => {
  assert.deepEqual(eslintLimitRules, Object.keys(eslintLimitRuleSettings));
  assert.deepEqual(eslintLimitRules, ['complexity', 'max-lines', 'max-params']);
});

test('parseTypecheckOutput flags config errors and strict-file errors', () => {
  const output = [
    'web/js/bridge.js(10,5): error TS2322: Type mismatch.',
    'tsconfig.json(19,5): error TS5023: Unknown compiler option.',
    `tsconfig.json(2,1): error TS1005: '}' expected.`,
    'web/js/highway-controller.mjs(3,1): error TS2304: Cannot find name.',
    'some unanchored error TS2304: oops',
  ].join('\n');
  const parsed = parseTypecheckOutput(output, {
    strictFiles: ['web/js/highway-controller.mjs'],
  });
  assert.equal(parsed.violations.length, 1);
  assert.equal(parsed.violations[0].rule, 'TS2322');
  assert.equal(parsed.configErrors.length, 3);
  assert.equal(parsed.strictViolations.length, 1);
});

test('analyzeFileSizes reports unlisted, missing, stale and oversized files', () => {
  const ceilings = {
    'a.js': 5,
    'gone.js': 3,
    'shrank.js': 10,
  };
  const tracked = ['a.js', 'new.js', 'deleted.js', 'shrank.js'];
  const exists = new Set(['a.js', 'new.js', 'shrank.js']);
  const lines = { 'a.js': 6, 'shrank.js': 7 };
  const violations = analyzeFileSizes({
    ceilings,
    tracked,
    fileExists: (file) => exists.has(file),
    readLines: (file) => lines[file] ?? 0,
  });
  const rules = violations.map((v) => v.rule).sort();
  assert.deepEqual(rules, ['file-size', 'missing', 'missing', 'stale-ceiling', 'unlisted']);
  // shrank.js is tracked? no, so stale (not tracked) missing; ensure unlisted for new.js
  assert.ok(violations.some((v) => v.text.includes('new.js') && v.rule === 'unlisted'));
  assert.ok(violations.some((v) => v.text.includes('deleted.js') && v.rule === 'missing'));
  assert.ok(violations.some((v) => v.text.includes('gone.js') && v.rule === 'missing'));
  assert.ok(violations.some((v) => v.text.includes('shrank.js') && v.rule === 'stale-ceiling'));
});

test('analyzeFileSizes passes when ceilings exactly match', () => {
  const ceilings = { 'a.js': 3 };
  const violations = analyzeFileSizes({
    ceilings,
    tracked: ['a.js'],
    fileExists: () => true,
    readLines: () => 3,
  });
  assert.equal(violations.length, 0);
});
