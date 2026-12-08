// Loads what bin/wasm built and checks that it diffs. Needs Node 20 or newer and
// nothing from npm.
//
//   node crates/wasm/test/smoke.mjs [PKG]
//
// PKG is bin/wasm's output, target/wasm-pkg by default. With SANU set to a sanu
// command, it also checks that every sample gives the same JSON as `sanu --json`,
// apart from the paths, which differ (old.py and new.py against one name here).

import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { readFileSync, readdirSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const home = resolve(dirname(fileURLToPath(import.meta.url)), "../../..");
const pkg = resolve(process.argv[2] ?? join(home, "target/wasm-pkg"));
const sanu = await import(join(pkg, "sanu_wasm.js"));
sanu.initSync({ module: readFileSync(join(pkg, "sanu_wasm_bg.wasm")) });

const samples = join(home, "samples");
const read = (language, name, side) => {
  const folder = join(samples, language, name);
  const file = readdirSync(folder).find((file) => file.startsWith(`${side}.`));
  return { path: join(folder, file), text: readFileSync(join(folder, file), "utf8") };
};
const diff = (...args) => JSON.parse(sanu.diff(...args));
// The languages this build has. The newer ones are Cargo features, off by default.
const built = new Set(JSON.parse(sanu.languages()).map((entry) => entry.name));
let checks = 0;
const check = (name, test) => {
  test();
  checks += 1;
  console.log(`ok ${name}`);
};

check("languages lists python, typescript and tsx", () => {
  const names = JSON.parse(sanu.languages()).map((entry) => entry.name);
  for (const name of ["python", "typescript", "tsx"]) assert.ok(names.includes(name), name);
});

check("a Python pair", () => {
  const [old, now] = [read("python", "comments", "old"), read("python", "comments", "new")];
  const json = diff(old.text, now.text, "lib/comments.py", 80);
  assert.equal(json.language, "python");
  assert.equal(json.path, "lib/comments.py");
  assert.equal(json.status, "changed");
  assert.equal(json.width, 80);
  assert.ok(json.rows.length > 0);
});

check("a TSX pair, twice through the same instance", () => {
  const [old, now] = [read("tsx", "comments", "old"), read("tsx", "comments", "new")];
  const first = sanu.diff(old.text, now.text, "app/view.tsx", 60);
  assert.equal(JSON.parse(first).language, "tsx");
  assert.equal(sanu.diff(old.text, now.text, "app/view.tsx", 60), first);
});

check("a missing side is /dev/null, and an empty one is a file", () => {
  const added = diff(null, "x = 1\n", "a.py", 80);
  assert.equal(added.status, "added");
  assert.equal(added.old_path, null);
  assert.equal(added.path, "a.py");
  const deleted = diff("x = 1\n", undefined, "a.py", 80);
  assert.equal(deleted.status, "deleted");
  assert.equal(deleted.path, "a.py");
  const empty = diff("", "x = 1\n", "a.py", 80);
  assert.equal(empty.status, "changed");
  assert.equal(empty.old_path, "a.py");
});

check("both sides missing is an error", () => {
  assert.throws(() => sanu.diff(null, null, "a.py", 80), /both sides are missing/);
});

check("a bare language name picks the language and an example path", () => {
  const json = diff("const a = 1\n", "const a = 2\n", "typescript", 80);
  assert.equal(json.language, "typescript");
  assert.equal(json.path, "example.ts");
});

check("a .h path picks C or C++ from the texts and a name wins", () => {
  const [old, now] = ["int f(int new) { return new; }\n", "int f(int new) { return new + 1; }\n"];
  if (!built.has("cpp")) {
    assert.equal(diff(old, now, "value.h", 80).language, null);
    return;
  }
  assert.equal(diff(old, now, "value.h", 80).language, "c");
  assert.equal(diff("class A {};\n", "class B {};\n", "value.h", 80).language, "cpp");
  assert.equal(diff(old, now, "cpp", 80).language, "cpp");
  assert.equal(diff("class A {};\n", "class B {};\n", "c", 80).language, "c");
});

check("an unknown extension is plain text", () => {
  const json = diff("one two\n", "one three\n", "notes.unknown", 80);
  assert.equal(json.language, null);
  assert.equal(json.not_shown, null);
  assert.ok(json.rows.length > 0);
});

check("widths outside 1 to 320 are errors", () => {
  assert.throws(() => sanu.diff("a\n", "b\n", "a.txt", 0), /out of range/);
  assert.throws(() => sanu.diff("a\n", "b\n", "a.txt", 321), /out of range/);
  assert.equal(diff("a\n", "b\n", "a.txt", 320).width, 320);
});

// The nine grammars of the vendored matcher are linked into the module when their
// features are on. Šanû reads each through its grammar: all but C++ are laid out,
// and C++ shows as written with a reason until its rules are written.
// crates/sanu/tests/grammars.rs does the parse. A language left out is plain text.
check("a pair in each of Go, PHP, Ruby, C, C++, Java, C#, Swift and Kotlin", () => {
  const files = {
    "example.go": 'package main\n\nfunc main() {\n\tprintln("old", 1)\n}\n',
    "example.php": "Text.\n<?php\nfunction f($a) {\n    return \"old\" . $a;\n}\n?>\nMore.\n",
    "example.rb": 'class A\n  def hello(name)\n    puts "old #{name}"\n  end\nend\n',
    "example.c": '#include <stdio.h>\n\nint main(void) {\n    printf("old\\n");\n    return 0;\n}\n',
    "example.cpp": '#include <string>\n\nstd::string f(const std::string &s) {\n    return s + "old";\n}\n',
    "Example.java": 'public class Example {\n    void f() {\n        System.out.println("old");\n    }\n}\n',
    "Example.cs": 'class Example {\n    static void Main() {\n        System.Console.WriteLine("old");\n    }\n}\n',
    "example.swift": 'func greet(name: String) -> String {\n    return "old \\(name)"\n}\n',
    "example.kt": 'fun main() {\n    println("old")\n}\n',
  };
  const names = ["go", "php", "ruby", "c", "cpp", "java", "csharp", "swift", "kotlin"];
  for (const [index, [path, old]] of Object.entries(files).entries()) {
    const json = diff(old, old.replace("old", "new"), path, 80);
    assert.ok(json.rows.length > 0, path);
    if (!built.has(names[index])) {
      assert.equal(json.language, null, path);
      continue;
    }
    assert.equal(json.language, names[index], path);
    const laid_out = path !== "example.cpp";
    assert.equal(json.as_written === null, laid_out, path);
  }
});

// Swift's scanner asks calloc for no bytes and keeps its state there, so the heap
// must give a block room for it, or one diff reads what the last one left.
check("a Swift pair parses cleanly however often it runs", () => {
  const block = (n) => `final class Stream${n}<Success>: Request {
    private let queue${n} = DispatchQueue(label: #"stream.\\#(n)"#)
    func validate(_ check: @escaping Validation) -> Self {
        let validator: () -> Void = { [unowned self] in
            guard error == nil, let response else { return }
            if case let .failure(error) = check(request, response) {
                self.error = error.asAFError(or: .failed(reason: .custom(error: error)))
            }
        }
        $validators.write { $0.append(validator) }
        return self
    }
    let message = """
        line \\(n) of "text"
        """
}
`;
  if (!built.has("swift")) return;
  const old = Array.from({ length: 30 }, (_, n) => block(n)).join("\n");
  const now = old.replace("queue7", "queue8");
  for (const width of [40, 128, 40, 62]) {
    assert.deepEqual(diff(old, now, "a.swift", width).matched_by, { name: "difftastic", reason: null });
  }
});

check("every sample diffs without a trap, in one instance", () => {
  for (const language of readdirSync(samples, { withFileTypes: true })) {
    if (!language.isDirectory() || !built.has(language.name)) continue;
    for (const name of readdirSync(join(samples, language.name))) {
      const [old, now] = [read(language.name, name, "old"), read(language.name, name, "new")];
      const extension = old.path.slice(old.path.lastIndexOf("."));
      let json;
      try {
        json = diff(old.text, now.text, `sample${extension}`, 80);
      } catch (error) {
        throw new Error(`${language.name}/${name}: ${error}`);
      }
      if (process.env.SANU) {
        const command = [process.env.SANU, ["--json", "--width", "80", old.path, now.path]];
        const native = JSON.parse(execFileSync(...command, { encoding: "utf8" }));
        for (const key of ["path", "old_path"]) delete native[key], delete json[key];
        assert.deepEqual(json, native, `${language.name}/${name} differs from sanu --json`);
      }
    }
  }
});

console.log(`${checks} checks passed${process.env.SANU ? ", with sanu" : ""}`);
