// Checks that the WebAssembly build gives the JSON the command gives. Needs Node 20
// or newer and nothing from npm.
//
//   node crates/wasm/test/parity.mjs [PKG] [--pair OLD NEW]...
//
// PKG is bin/wasm's output, target/wasm-pkg by default. SANU names the command,
// target/release/sanu by default. Every sample pair and every site example goes
// through both at widths 24 and 120, and so do a few pairs made for the edge cases.
// Rust goes through at 40 and 100 as well, and the C# formatter has checks at
// widths 40 and 80. Each --pair adds two files of your own, at the widths their
// language gets. Only the languages the WebAssembly build has take part, so the
// command must be built with the same Cargo features (none, for the demo).
// The two parsed objects must be deeply equal, and the first difference is shown
// with its path in the JSON.
//
// Rust goes through Šanû's own formatter (crates/format) on both sides, and must be
// deeply equal too.
//
// The command is given two files, so they cannot have one path. It reads them from
// old/NAME and new/NAME in a temporary folder, and we check that `old_path` and
// `path` are exactly those before we put NAME in their place, which is the one path
// the WebAssembly build gets.

import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const home = resolve(dirname(fileURLToPath(import.meta.url)), "../../..");
const args = process.argv.slice(2);
const pairsGiven = [];
for (let at = args.indexOf("--pair"); at >= 0; at = args.indexOf("--pair")) {
  if (args.length < at + 3) {
    console.error("parity: --pair takes two files, OLD and NEW");
    process.exit(2);
  }
  pairsGiven.push(args.splice(at, 3).slice(1).map((path) => resolve(path)));
}
const pkg = resolve(args[0] ?? join(home, "target/wasm-pkg"));
const command = resolve(process.env.SANU ?? join(home, "target/release/sanu"));
const WIDTHS = [24, 120];
const RUST_WIDTHS = [24, 40, 100, 120];

for (const [what, path] of [["the command", command], ["the WebAssembly build", join(pkg, "sanu_wasm.js")]]) {
  if (!existsSync(path)) {
    console.error(`parity: ${what} is not at ${path}; build it (cargo build --release --locked -p sanu-cli, bin/wasm)`);
    process.exit(2);
  }
}
const wasm = await import(join(pkg, "sanu_wasm.js"));
wasm.initSync({ module: readFileSync(join(pkg, "sanu_wasm_bg.wasm")) });

// The languages this build has. The newer ones are Cargo features, off by default.
const built = new Set(JSON.parse(wasm.languages()).map((language) => language.name));

const work = mkdtempSync(join(tmpdir(), "sanu-parity-"));
for (const side of ["old", "new"]) mkdirSync(join(work, side));

/** The first place two parsed values differ, as a path such as rows[3].new.text, or null. */
function firstDifference(a, b, path = "$") {
  if (Object.is(a, b)) return null;
  const isObject = (value) => value !== null && typeof value === "object";
  if (!isObject(a) || !isObject(b) || Array.isArray(a) !== Array.isArray(b)) {
    return `${path}: native ${JSON.stringify(a)?.slice(0, 120)}, wasm ${JSON.stringify(b)?.slice(0, 120)}`;
  }
  if (Array.isArray(a)) {
    for (let i = 0; i < Math.max(a.length, b.length); i++) {
      if (i >= a.length || i >= b.length) {
        return `${path}[${i}]: ${i >= a.length ? "missing from native" : "missing from wasm"} (lengths ${a.length} and ${b.length})`;
      }
      const found = firstDifference(a[i], b[i], `${path}[${i}]`);
      if (found) return found;
    }
    return null;
  }
  for (const key of [...new Set([...Object.keys(a), ...Object.keys(b)])].sort()) {
    if (!(key in a) || !(key in b)) return `${path}.${key}: ${key in a ? "missing from wasm" : "missing from native"}`;
    const found = firstDifference(a[key], b[key], `${path}.${key}`);
    if (found) return found;
  }
  return null;
}

/**
 * The command's JSON for two texts under one logical name. A text of null is
 * /dev/null. `native` is the name the command sees, for a language override.
 */
function nativeDiff(old, now, name, width) {
  const args = ["--json", "--width", String(width)];
  for (const [side, text] of [["old", old], ["new", now]]) {
    if (text === null) {
      args.push("/dev/null");
      continue;
    }
    mkdirSync(join(work, side, dirname(name)), { recursive: true });
    writeFileSync(join(work, side, name), text);
    args.push(`${side}/${name}`);
  }
  const json = JSON.parse(execFileSync(command, args, { cwd: work, encoding: "utf8", maxBuffer: 1 << 28 }));
  const expected = { old_path: old === null ? null : `old/${name}`, path: now === null ? `/dev/null` : `new/${name}` };
  // A deleted file shows its old path as `path`.
  if (now === null) expected.path = `old/${name}`;
  for (const key of ["old_path", "path"]) {
    if (json[key] !== expected[key]) throw new Error(`the command gave ${key} ${JSON.stringify(json[key])}, not ${JSON.stringify(expected[key])}`);
    if (json[key] !== null) json[key] = name;
  }
  return json;
}

const isRust = (name) => name.toLowerCase().endsWith(".rs");
const FORMATTER = "the formatter failed";

let pairs = 0;
const failures = [];

/** One pair at every width. `wasmName` is what the WebAssembly build is given. */
function compare(label, old, now, name, { wasmName = name, widths = isRust(name) ? RUST_WIDTHS : WIDTHS, expect } = {}) {
  for (const width of widths) {
    pairs += 1;
    try {
      const native = nativeDiff(old, now, name, width);
      const wasmJson = JSON.parse(wasm.diff(old, now, wasmName, width));
      const found = firstDifference(native, wasmJson);
      if (found) throw new Error(found);
      if (expect) expect(native, width);
    } catch (error) {
      failures.push(`${label} (width ${width}): ${error.message}`);
    }
  }
}

const text = (path) => readFileSync(path, "utf8");

// Every sample pair, under the name sample.EXT.
const samples = join(home, "samples");
for (const language of readdirSync(samples, { withFileTypes: true })) {
  if (!language.isDirectory() || !built.has(language.name)) continue;
  for (const name of readdirSync(join(samples, language.name))) {
    const folder = join(samples, language.name, name);
    const pick = (side) => readdirSync(folder).find((file) => file.startsWith(`${side}.`));
    const [oldFile, newFile] = [pick("old"), pick("new")];
    const extension = newFile.slice(newFile.lastIndexOf("."));
    compare(`sample ${language.name}/${name}`, text(join(folder, oldFile)), text(join(folder, newFile)), `sample${extension}`);
  }
}

// Every example on the site, under the file name examples.json gives it.
const examples = join(home, "site/examples");
for (const example of JSON.parse(text(join(examples, "examples.json"))).examples) {
  const folder = join(examples, example.slug);
  compare(`example ${example.slug}`, text(join(folder, example.before)), text(join(folder, example.after)), example.file);
}

// Edge cases.
const python = (name, side) => text(join(samples, "python", name, `${side}.py`));
const byFile = (name) => [python(name, "old"), python(name, "new")];
const claims = (label, test) => (json, width) => {
  if (!test(json, width)) throw new Error(`the pair no longer shows ${label}`);
};
const anyRow = (json, test) => json.rows.some((row) => test(row));

compare("unknown extension", "one two\nthree\n", "one 2\nthree\n", "notes.unknown",
  { expect: claims("plain text", (json) => json.language === null && json.rows.length > 0) });
compare("no extension", "a\n", "b\n", "Makefile");
compare("absent old side", null, "x = 1\n", "a.py", { expect: claims("an added file", (json) => json.old_path === null) });
compare("absent new side", "x = 1\n", null, "a.py", { expect: claims("a deleted file", (json) => json.status === "deleted") });
compare("empty old side", "", "x = 1\n", "a.py", { expect: claims("a changed file", (json) => json.status === "changed") });
compare("empty new side", "x = 1\n", "", "a.py");
compare("both sides empty", "", "", "a.py");
compare("multi-byte text", "name = 'café \u{1F600} 日本'\nprint(name)\n",
  "name = 'café \u{1F601} 日本語'\nprint(name, 1)\n", "wide.py");
compare("syntax error", ...byFile("syntax-error"), "broken.py",
  { expect: claims("a fallback reason", (json) => json.as_written !== null || json.not_shown !== null || json.matched_by?.reason) });
compare("formatting only", ...byFile("layout-only"), "bookings.py",
  { expect: claims("formatting only", (json) => json.formatting_only === true) });
const moved = join(examples, "moved-and-edited");
compare("move with edits", text(join(moved, "before.py")), text(join(moved, "after.py")), "core.py",
  { expect: claims("a move", (json) => anyRow(json, (row) => row.old?.moved || row.new?.moved)) });
for (const [language, file, old, now] of [
  ["python", "example.py", "x = 1\nprint(x)\n", "x = 2\nprint( x )\n"],
  ["typescript", "example.ts", "const a = 1;\nlet b: number = a;\n", "const a = 2;\nlet b: number = a;\n"],
  ["tsx", "example.tsx", "const a = <div>1</div>;\n", "const a = <div>2</div>;\n"],
  ["html", "example.html", "<p class=\"a\">One</p>\n", "<p class=\"b\">One</p>\n"],
  ["javascript", "example.js", "const a = 1;\n", "const a = 2;\n"],
  ["jsx", "example.jsx", "const a = <div>1</div>;\n", "const a = <div>2</div>;\n"],
  ["toml", "example.toml", "[a]\nb = 1\n", "[a]\nb = 2\n"],
  ["css", "example.css", "a { color: red; }\n", "a { color: blue; }\n"],
  ["json", "example.json", "{\"a\": 1}\n", "{\"a\": 2}\n"],
  ["markdown", "example.md", "# Title\n\nOne two.\n", "# Title\n\nOne three.\n"],
  ["rust", "example.rs", "fn a() -> u8 { 1 }\n", "fn a() -> u8 { 2 }\n"],
]) {
  if (!built.has(language)) continue;
  // The language name overrides a path that would pick plain text or another language.
  compare(`language override ${language}`, old, now, file, {
    wasmName: language,
    expect: claims(`language ${language}`, (json) => json.language === language),
  });
}

// C# runs in the main module without a page hook.
if (built.has("csharp")) {
  const widths = [40, 80];
  const old = "using Zebra;\nusing Aardvark;\nclass Mail { void Send() { Deliver(limits, standard, requestId, retryPolicy, deadline); } }\n";
  const now = old.replace("standard", "priority");
  compare("C# sorts usings and wraps a call", old, now, "Mail.cs", {
    widths,
    expect: claims("sorted usings with their original lines, wrapping and an edit", (json, width) => {
      const cells = json.rows.flatMap((row) => row.new ? [row.new] : []);
      const usings = cells.filter((cell) => cell.text.startsWith("using "));
      const wrapsCall = cells.some((cell) => cell.text.trim() === "Deliver(");
      return json.as_written === null && json.formatting_only === false
        && usings.length === 2
        && usings[0].text === "using Aardvark;" && usings[0].first_line === 2
        && usings[1].text === "using Zebra;" && usings[1].first_line === 1
        && wrapsCall === (width === 40)
        && cells.some((cell) => cell.tokens.some((token) =>
          token.mark === "added" && token.line === 3 && cell.text.slice(token.start, token.end) === "priority"));
    }),
  });
  const invalid = "class Mail { void Send( { } }";
  compare("C# leaves a syntax error as written", old, invalid, "broken.cs", {
    widths,
    expect: claims("a C# syntax refusal and the original line", (json) =>
      json.as_written?.side === "new" && typeof json.as_written.reason === "string"
        && anyRow(json, (row) => row.new?.text === invalid)),
  });
}

// Rust edge cases that need the formatter.
{
  const rust = (name, side) => text(join(samples, "rust", name, `${side}.rs`));
  const refuses = (label) => claims(label, (json) => typeof json.as_written?.reason === "string");
  const formatterFails = claims("a formatter failure", (json) => json.as_written?.reason?.includes(FORMATTER));
  const sample = "fn a() -> u8 {\n    let x = 1;\n    x\n}\n";
  compare("rust added file", null, sample, "added.rs", { expect: claims("an added file", (json) => json.old_path === null) });
  compare("rust deleted file", sample, null, "deleted.rs", { expect: claims("a deleted file", (json) => json.status === "deleted") });
  compare("rust empty old side", "", sample, "e.rs");
  compare("rust empty new side", sample, "", "e.rs");
  compare("rust both sides empty", "", "", "e.rs");
  compare("rust formatting only", "fn f(){ let a = 1 ;\n}\n", "fn f() {\n    let a = 1;\n}\n", "f.rs",
    { expect: claims("formatting only", (json) => json.formatting_only === true) });
  compare("rust formatting only, spaces in an expression", "fn f(x:i32){ x as i32; }\n", "fn f(x: i32) { x   as   i32; }\n", "g.rs",
    { expect: claims("formatting only", (json) => json.formatting_only === true) });
  // Šanû's own parser refuses these two before the formatter runs, with the same text on both sides.
  compare("rust syntax check refuses an unclosed paren", "fn main() {\n    let x = (1;\n}\n", "fn main() {\n    let x = (2;\n}\n", "bad.rs",
    { expect: refuses("a refusal") });
  compare("rust syntax check refuses an unterminated comment", "fn main() {}\n", "fn main() {}\n/* never closed\n", "open.rs",
    { expect: refuses("a refusal") });
  // Šanû's parser accepts a default field value, and the formatter cannot read it: a
  // genuine formatter failure.
  compare("rust formatter refuses a default field value", "struct S { a: u8 }\n", "struct S { a: u8 = 1 }\n", "field.rs",
    { expect: formatterFails });
  compare("rust formatter refuses a default field value, then a valid pair", "struct S { a: u8 = 1 }\n", "struct S { a: u8 }\n", "field2.rs",
    { expect: formatterFails });
  // A macro body and a doubled semicolon, which rustfmt changed and Šanû's check refused,
  // now stay as written.
  compare("rust macro_rules body",
    "macro_rules! m { ($a:expr) => { $a + 1 } }\nfn f(){ m!(1) }\n", "macro_rules! m { ($a:expr) => { $a  +  2 } }\nfn f(){ m!(1) }\n", "mac.rs",
    { expect: claims("no refusal", (json) => json.as_written === null) });
  compare("rust doubled semicolon", "fn f(){ let a = 1;; }\n", "fn f(){ let a = 2;; }\n", "semi.rs",
    { expect: claims("no refusal", (json) => json.as_written === null) });
  compare("rust external module", "mod foo;\nfn main(){ foo::run(); }\n", "mod foo;\nfn main(){ foo::run(1); }\n", "ext.rs");
  // A refusal does not spoil the next request in the same session.
  compare("rust valid pair after a trap", rust("layout", "old"), rust("layout", "new"), "after.rs");
}

// Markdown has no samples, so a few pairs here.
if (built.has("markdown")) {
  const markdownOld = [
    "# Notes", "",
    "Šanû wraps a paragraph to fit the width, and marks only the words that changed in it.", "",
    "- a list item that is long enough to wrap at the narrow width",
    "- see [the guide](https://example.com/guide) for more", "",
    "> a quote that also runs on long enough to need a wrap", "",
    "```", "let  x = 1;", "```", "",
    "| a | b |", "|---|---|", "| 1 | 2 |", "",
  ].join("\n");
  const markdownNew = markdownOld
    .replace("marks only the words", "marks just the words")
    .replace("example.com/guide", "example.com/manual")
    .replace("| 1 | 2 |", "| 1 | 3 |");
  compare("markdown edits", markdownOld, markdownNew, "notes.md",
    { expect: claims("markdown", (json) => json.language === "markdown" && json.as_written === null) });
  compare("markdown rewrap only", "One two three four five.\n", "One two\nthree four\nfive.\n", "wrap.md",
    { expect: claims("formatting only", (json) => json.formatting_only === true) });
  compare("markdown code change", "```\na b\n```\n", "```\na  b\n```\n", "code.MARKDOWN");
}

// A file of a language the build leaves out is plain text, as an unknown one is.
for (const [language, file] of [["go", "main.go"], ["markdown", "notes.md"], ["csharp", "Mail.cs"]]) {
  if (built.has(language)) continue;
  compare(`left out ${language}`, "one two\nthree\n", "one 2\nthree\n", file,
    { expect: claims("plain text", (json) => json.language === null && json.rows.length > 0) });
}

// The pairs given with --pair, under their new file's name.
for (const [old, now] of pairsGiven) {
  compare(`pair ${old} ${now}`, text(old), text(now), now.slice(now.lastIndexOf("/") + 1));
}

// languages() against `sanu languages --json`.
pairs += 1;
{
  const native = JSON.parse(execFileSync(command, ["languages", "--json"], { encoding: "utf8" }));
  const found = firstDifference(native, JSON.parse(wasm.languages()));
  if (found) failures.push(`languages(): ${found}`);
}

rmSync(work, { recursive: true, force: true });
for (const failure of failures) console.error(`differs: ${failure}`);
const csharp = built.has("csharp") ? ", C# at 40 and 80" : "";
console.log(`parity: ${pairs} checks of ${built.size} languages (widths ${WIDTHS.join(" and ")}, Rust at ${RUST_WIDTHS.join(", ")}${csharp}, and languages), ${failures.length} differ`);
process.exit(failures.length ? 1 : 0);
