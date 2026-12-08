// Unit test of the guess at a pasted text's language (site/js/guess.js).
//   node --test site/test/guess.test.mjs
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { LANGUAGES, guessLanguage, guessLanguages } from '../js/guess.js';

const sample = (path) => readFileSync(new URL(path.endsWith('.md') ? `../../${path}` : `../../samples/${path}`, import.meta.url), 'utf8');

const SAMPLES = {
  python: ['python/library-desk/old.py', 'python/comments/old.py', 'python/wrapped-block/new.py', 'python/strings/old.py'],
  javascript: ['javascript/comments/old.js', 'javascript/commonjs/old.cjs', 'javascript/es-module/old.mjs', 'javascript/strings/old.js', 'javascript/layout-only/old.js'],
  typescript: ['typescript/comments/old.ts', 'typescript/moved-brackets/old.ts', 'typescript/trailing-commas/old.ts', 'typescript/wrapped-block/old.ts', 'typescript/syntax-error/old.ts'],
  tsx: ['tsx/comments/old.tsx', 'tsx/moved-brackets/old.tsx', 'tsx/seed-order/old.tsx', 'tsx/strings/old.tsx'],
  jsx: ['jsx/comments/old.jsx', 'jsx/component/old.jsx', 'jsx/moved-brackets/old.jsx', 'jsx/strings/old.jsx', 'javascript/jsx-component/old.js'],
  html: ['html/formatting-only/old.html', 'html/layout-change/old.html', 'html/syntax-error/old.html'],
  css: ['css/formatting-only/old.css', 'css/layout-change/old.css', 'css/token-change/new.css'],
  json: ['json/token-change/old.json', 'json/unicode-escapes/old.json', 'json/wrapped-array/new.json'],
  rust: ['rust/format/old.rs', 'rust/layout/old.rs', 'rust/macro-input/new.rs', 'rust/syntax-error/old.rs'],
};

for (const [language, paths] of Object.entries(SAMPLES)) {
  test(`samples of ${language}`, () => {
    for (const path of paths) assert.equal(guessLanguage(sample(path)), language, path);
  });
}

test('TOML with a table, and keys Python could not write', () => {
  assert.equal(guessLanguage('[project]\nname = "sanu"\nversion = "0.1.0"\ndependencies = [\n  "a",\n  "b",\n]\n\n[tool.ruff]\nline-length = 100\n'), 'toml');
  assert.equal(guessLanguage('line-length = 100\nfix = true\n'), 'toml');
});

test('Rust from a sign only Rust writes', () => {
  assert.equal(guessLanguage('fn main() {\n    let x = 5;\n    println!("{x}");\n}\n'), 'rust');
  assert.equal(guessLanguage('use std::fmt;\n'), 'rust');
  assert.equal(guessLanguage('#[derive(Debug)]\nstruct Point {\n    x: i32,\n}\n'), 'rust');
  assert.equal(guessLanguage('impl Point {\n    fn norm(&self) -> f64 {\n        self.x\n    }\n}\n'), 'rust');
});

test('code that looks a little like Rust is not taken for it', () => {
  assert.equal(guessLanguage('a::before {\n  content: "x";\n}\n'), 'css');
  assert.equal(guessLanguage('const a = 1;\nlet b = a => a;\n'), 'javascript');
  assert.equal(guessLanguage('# A comment\ndef f(self):\n    return self\n'), 'python');
  assert.equal(guessLanguage('# Settings\n[tool]\nline-length = 100\n'), 'toml');
  for (const text of [
    '# just a heading\n',
    '# comment\n# another comment\n',
    '- one\n- two\n',
    '# config\nname: sanu\nversion: 1\n- item\n',
    'Let me know: see the class notes.\n',
    'fn main() {}\nfunction f() {}\n',
  ]) assert.equal(guessLanguage(text), null, JSON.stringify(text));
  assert.equal(guessLanguage('# Title\n\n- item\nconst a = 1;\n'), 'javascript');
});

test('text it cannot tell gives null', () => {
  for (const text of [
    '',
    '   \n',
    'Hello there, this is a note about the weekend.\n',
    'lorem ipsum dolor sit amet\n',
    'x = 1\n', // Python and TOML both
    'ports = [80, 443]\n',
    'asdf qwer; zxcv {\n',
    '42\n',
    '"just a string"\n',
    '{ "broken": \n',
  ]) assert.equal(guessLanguage(text), null, JSON.stringify(text));
});

test('a language the module does not list gives null', () => {
  assert.equal(guessLanguage('{"a": 1}', ['python']), null);
  assert.equal(guessLanguage('{"a": 1}', ['json']), 'json');
});

test('both sides together', () => {
  assert.equal(guessLanguages(['def f(a):\n    return a\n', 'x = 1\n']), 'python');
  assert.equal(guessLanguages(['const a = 1;\n', 'const a: number = 1;\n']), 'typescript');
  assert.equal(guessLanguages(['const a = <b>1</b>;\n', 'const a: number = 1;\n']), 'tsx');
  assert.equal(guessLanguages(['def f(a):\n    return a\n', '{"a": 1}']), null);
  assert.equal(guessLanguages(['', '']), null);
});

// Markdown and the languages Šanû lays out with Tree-sitter are Cargo features,
// off in the demo, so the guess gives null for them. It once took most of these
// for JavaScript, TypeScript, Python or Rust.
const LEFT_OUT = [
  'README.md',
  'c/formatting-only/old.c', 'c/preprocessor/old.c', 'c/syntax-error/old.c', 'c/wrapped-call/new.c',
  'cpp/formatting-only/old.hpp', 'cpp/raw-string/old.cpp', 'cpp/wrapped-call/new.cpp',
  'csharp/conditional/old.cs', 'csharp/formatting-only/old.cs', 'csharp/raw-string/old.cs', 'csharp/wrapped-call/new.cs',
  'go/cgo-preamble/old.go', 'go/formatting-only/old.go', 'go/raw-string/old.go', 'go/wrapped-call/new.go',
  'java/formatting-only/old.java', 'java/syntax-error/old.java', 'java/text-block/old.java', 'java/wrapped-call/new.java',
  'kotlin/formatting-only/old.kt', 'kotlin/script/old.kts', 'kotlin/statement-break/old.kt', 'kotlin/wrapped-call/new.kt',
  'php/formatting-only/old.php', 'php/template/old.phtml', 'php/wrapped-call/new.php',
  'ruby/heredoc/old.rb', 'ruby/spaced-call/old.rb', 'ruby/wrapped-call/new.rb',
  'swift/formatting-only/old.swift', 'swift/operator-spacing/old.swift', 'swift/wrapped-call/new.swift',
];

test('text of a language the demo leaves out gives null', () => {
  for (const path of LEFT_OUT) assert.equal(guessLanguage(sample(path)), null, path);
  for (const text of [
    '# Notes\n\n- one\n- two\n',
    'class Area {\n    int area(int width, int height) {\n        return width * height;\n    }\n}\n',
    'package shapes\n\nfunc area(width int, height int) int {\n\treturn width * height\n}\n',
    'func area(width: Double, height: Double) -> Double {\n    return width * height\n}\n',
    '#!/usr/bin/env ruby\nputs 1\n',
    '<?php\n\nfunction total(array $items, float $tax): float\n{\n    return array_sum($items) * (1 + $tax);\n}\n',
    'def adjust(offset)\n  scale = offset * 2\nend\n',
  ]) assert.equal(guessLanguage(text), null, JSON.stringify(text));
});

test('it answers only the ten languages of the demo', () => {
  assert.deepEqual([...LANGUAGES].sort(), ['css', 'html', 'javascript', 'json', 'jsx', 'python', 'rust', 'toml', 'tsx', 'typescript']);
  assert.equal(guessLanguage('# Notes\n\n- one\n- two\n', ['markdown']), null);
});

test('the ten are not taken for the languages the demo leaves out', () => {
  // Rust that names C functions, or holds PHP in a string.
  assert.equal(guessLanguage('fn free(block: *mut u8) {\n    unsafe { libc::free(block) }\n}\n'), 'rust');
  assert.equal(guessLanguage('fn main() {\n    let text = "<?php\\necho 1;";\n    println!("{text}");\n}\n'), 'rust');
  // JavaScript with a method named like a C function, or a class that extends.
  assert.equal(guessLanguage('export function sizeof (value) {\n  return value.length\n}\n'), 'javascript');
  assert.equal(guessLanguage('class Set extends BaseCommand {\n  async exec (args) {\n    return args\n  }\n}\nmodule.exports = Set\n'), 'javascript');
  // Python with C in a string.
  assert.equal(guessLanguage('def build():\n    return """\n#include <stdio.h>\nint main(void) { return 0; }\n"""\n'), 'python');
});
