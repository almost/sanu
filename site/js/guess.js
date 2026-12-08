// Guesses the language of pasted text, for the Compare page when a side has no file
// name. It looks for a few plain signs of each language and gives up, with null,
// when the signs are weak or point two ways. It never runs Šanû, so it is cheap
// enough to run as the reader types.

// The languages it may answer: the ten the demo's build of Šanû has. It still
// knows the signs of Markdown and of the languages Šanû lays out with Tree-sitter,
// which are Cargo features and off by default, so that their text gives null
// rather than passing for one of these.
export const LANGUAGES = ['rust', 'python', 'typescript', 'tsx', 'html', 'javascript', 'jsx', 'toml', 'css', 'json'];

const SCRIPT = ['javascript', 'jsx', 'typescript', 'tsx'];

// Lines that only JavaScript and its kin write.
const SCRIPT_SIGNS = [
  /\b(const|let|var)\s+[\w${[]/,
  /(^|[^\w.])function\s*\*?\s*[\w$]*\s*\(/,
  /=>/,
  /^\s*import\b.*\bfrom\s*['"]/,
  /^\s*import\s*['"{*]/,
  /^\s*export\s/,
  /\brequire\(\s*['"]/,
  /\bmodule\.exports\b/,
  /\bconsole\.\w+\(/,
  /^\s*(export\s+)?(abstract\s+)?class\s+[\w$]+[^:]*\{\s*$/,
  /^\s*(export\s+)?interface\s+\w+/,
  /^\s*(export\s+)?type\s+\w+(<[^>]*>)?\s*=/,
  /^\s*(export\s+)?(const\s+)?enum\s+\w+\s*\{/,
];

// Signs of TypeScript: annotations, interfaces, type aliases and the like.
const TYPE_SIGNS = [
  /^\s*(export\s+)?interface\s+\w+/m,
  /^\s*(export\s+)?type\s+\w+(<[^>]*>)?\s*=/m,
  /^\s*(export\s+)?(const\s+)?enum\s+\w+\s*\{/m,
  /\b(private|public|protected|readonly)\s+\w+/,
  /\bas\s+(const|string|number|[A-Z]\w*)\b/,
  /:\s*(string|number|boolean|void|any|unknown|never)\b/,
  /[(,]\s*[\w$]+\??\s*:\s*[A-Za-z_$][\w.$]*(\[\])?(<[^>()]*>)?\s*[,)=]/,
  /\}\s*:\s*(\{|[A-Z])/,
  /\)\s*:\s*[A-Za-z_$][\w.$]*(<[^>()]*>)?(\[\])?\s*(\{|=>)/,
  /\b(const|let|var)\s+[\w$]+\s*:\s*[A-Za-z_$]/,
  /<[A-Z]\w*(\s*,\s*\w+)*\s*,?>\s*\(/,
];

// Signs of JSX: closing tags, tags that close themselves, fragments, and a tag
// straight after `return (` or `=>`.
const JSX_SIGNS = [
  /<\/[A-Za-z][\w.-]*\s*>/,
  /<[A-Za-z][\w.]*(\s[^<>]*)?\/>/,
  /<>|<\/>/,
  /(\breturn|=>)\s*\(?\s*<[A-Za-z]/,
];

// Lines that only Python writes.
const PYTHON_SIGNS = [
  /^\s*(async\s+)?def\s+\w+\s*\(.*:\s*(#.*)?$/,
  /^\s*class\s+\w+(\(.*\))?\s*:\s*(#.*)?$/,
  /^\s*from\s+[\w.]+\s+import\s+/,
  /^\s*import\s+[\w.]+(\s+as\s+\w+)?(\s*,\s*[\w.]+)*\s*$/,
  /^\s*(if|elif|while|with|for)\s.*:\s*(#.*)?$/,
  /^\s*(else|try|finally)\s*:\s*(#.*)?$/,
  /^\s*except(\s.*)?:\s*(#.*)?$/,
  /^\s*"""|"""\s*$/,
  /\b(self|None|True|False|elif|lambda)\b/,
];

// The Python signs that Rust never writes: all but the last, as Rust has self.
const PYTHON_ONLY = PYTHON_SIGNS.slice(0, -1);

// Lines that only Rust writes.
const RUST_SIGNS = [
  /^\s*(pub(\([\w:\s]+\))?\s+)?(const\s+)?(async\s+)?(unsafe\s+)?(extern\s+"\w+"\s+)?fn\s+\w+\s*[<(]/,
  /^\s*(pub(\([\w:\s]+\))?\s+)?(struct|trait|mod)\s+\w+/,
  /^\s*pub(\([\w:\s]+\))?\s+(enum|type|const|static)\s+\w+/,
  /^\s*(unsafe\s+)?impl\b/,
  /^\s*macro_rules!/,
  /^\s*(pub(\([\w:\s]+\))?\s+)?use\s+[\w:{}*, ]+;/,
  /^\s*#!?\[\w+/,
  /\blet\s+mut\b|&mut\s|&'\w+\b/,
  /\b[A-Za-z_]\w*::[A-Za-z_]\w*\s*[(!<;]/,
  /\b(println|eprintln|print|format|vec|assert|assert_eq|assert_ne|panic|write|writeln|matches|todo|unimplemented|unreachable)!\s*[([{]/,
];

// The Rust signs that C, C++, Swift and the like never write: not a struct, nor a
// path such as `std::move(`.
const RUST_ONLY = [
  RUST_SIGNS[0],
  /^\s*(pub(\([\w:\s]+\))?\s+(struct|trait|mod)|trait|mod)\s+\w+/,
  RUST_SIGNS[2],
  /^\s*(unsafe\s+)?impl\s*(<|[A-Z])/,
  ...RUST_SIGNS.slice(4, 8),
  RUST_SIGNS[9],
];

// Lines that JavaScript and its kin write and Rust never does.
const SCRIPT_ONLY = [
  /(^|[^\w.])function\s*\*?\s*[\w$]*\s*\(/,
  /^\s*import\b/,
  /^\s*export\s/,
  /\brequire\(\s*['"]/,
  /\bmodule\.exports\b/,
  /\bconsole\.\w+\(/,
  /\b(var|const)\s+[\w$]+\s*=/,
  /^\s*(export\s+)?(abstract\s+)?class\s+[\w$]+(\s+extends\s+[\w$.]+)?\s*\{/,
  /^\s*(export\s+)?interface\s+[\w$]+\s*(<[^>]*>\s*)?(extends\s[^{]*)?\{/,
];

// Lines of Markdown: headings, list items, quotes, fences and links.
const MARKDOWN_SIGNS = {
  heading: /^#{1,6}\s+\S/,
  list: /^\s{0,3}([-*+]|\d{1,3}[.)])\s+\S/,
  quote: /^\s{0,3}>\s?\S/,
  link: /!?\[[^\]\n]+\]\((https?:\/\/|\.{0,2}\/|#|mailto:)[^)\s]*\)/,
  emphasis: /(^|\s)(\*\*|__)\S[^*_]*\S\2(\s|[.,;:!?]|$)|(^|\s)`[^`\n]+`(\s|[.,;:!?]|$)/,
};

// The languages Šanû lays out with Tree-sitter: Go, PHP, Ruby, C, C++, Java, C#,
// Swift and Kotlin. Each has signs of its own, and the guess looks for these
// before the older languages, as many of their lines would pass for JavaScript,
// TypeScript, Python or Rust.

// The interpreter a script's first line names.
const SHEBANG = /^#!\S*(?:\s+-\S+)*\s*(?:\S*\/)?(?:env\s+(?:-\S+\s+)*)?(python[\d.]*|ruby|kotlin|php|swift|node)\b/;
const SHEBANG_LANGUAGES = { python: 'python', ruby: 'ruby', kotlin: 'kotlin', php: 'php', swift: 'swift', node: 'javascript' };

// `<?php` starting a line, or `<?= ... ?>` in a template.
const PHP_START = /^\s*<\?php\b|<\?=.*\?>/;
const PHP_SIGNS = [
  PHP_START,
  /\$\w+->\w/,
  /^\s*((public|private|protected|static|final|abstract)\s+)*function\s+&?\w+\s*\(\s*\??[\w\\]+\s+&?\$\w+/,
];

const RUBY_DEF = /^\s*def\s+(self\.)?\w+[?!=]?\s*(\([^()]*\))?\s*$/;
const RUBY_SIGNS = [
  RUBY_DEF,
  /^\s*(class|module)\s+[A-Z][\w:]*(\s*<\s*[A-Z][\w:]*)?\s*$/,
  /^\s*require(_relative)?\s+['"]/,
  /^\s*attr_(reader|writer|accessor)\s+:/,
  /^#\s*frozen_string_literal:/,
  /\bdo\s*(\|[^|]*\|)?\s*$/,
  /^\s*(elsif|unless)\b/,
];

const GO_PACKAGE = /^package\s+\w+\s*$/;
const GO_IMPORT = /^import\s+(\(\s*$|"[\w./-]+"\s*$)/;
// `func`, and its parameters: Swift's have labels with colons, Go's do not.
const FUNC = /^\s*((public|private|internal|fileprivate|open|static|class|override|mutating|final|@\w+(\([^)]*\))?)\s+)*func\s+(?<receiver>\([^)]*\)\s*)?\w+\s*(<[^>]*>)?\s*\((?<parameters>[^()]*)\)?(?<rest>.*)$/;

const KOTLIN_SIGNS = [
  /^\s*((public|private|internal|protected|override|open|abstract|suspend|inline|operator|infix|tailrec|external|data|private\s+inline)\s+)*fun\s+(<[^>]*>\s*)?([\w.]+\.)?\w+\s*\(/,
  /\bval\s+\w+\s*[:=]/,
  /^\s*(data|sealed|enum|open|abstract|inner)\s+class\s+\w+/,
  /^\s*companion\s+object\b/,
];

const SWIFT_SIGNS = [
  /^\s*import\s+(Foundation|UIKit|SwiftUI|AppKit|Combine|XCTest|Dispatch)\s*$/,
  /\bguard\s+(let|var)\s+\w+/,
  /\bif\s+let\s+\w+\s*=/,
  /^\s*(public\s+|private\s+|final\s+)*(protocol|extension)\s+[A-Z]\w*.*\{\s*$/,
];

// What a modifier, a type and a function name look like in C, C++, Java and C#.
const MODIFIERS = '(?:(?:public|private|protected|internal|static|final|abstract|virtual|override|sealed|async|inline|extern|constexpr|unsafe|synchronized|native|explicit|partial|readonly)\\s+)*';
const PRIMITIVE = 'void|int|long|short|char|byte|float|double|bool|boolean|string|String|decimal|object|auto|size_t|Task';
const TYPE = `(?:const\\s+)?(?:unsigned\\s+|signed\\s+)?(?:struct\\s+\\w+|enum\\s+\\w+|${PRIMITIVE}|[A-Z]\\w*|\\w+_t|(?:\\w+::)+\\w+)(?:\\s*<[^()]*>)?(?:\\[\\])*\\??`;
// A function or method with a return type: `int area(int width, int height) {`.
const SIGNATURE = new RegExp(`^\\s*${MODIFIERS}(${TYPE})[\\s*&]+((?:\\w+::)*~?\\w+)\\s*\\(([^()]*(?:\\([^()]*\\)[^()]*)*)\\)\\s*(?:const\\s*)?(?:throws\\s+[\\w., ]+)?(\\{.*|=>.*|;)?$`);
const PARAMETER = new RegExp(`^\\s*(?:(?:final|const|ref|out|in|params|this)\\s+)*${TYPE}[\\s*&]+\\w+(\\s*\\[\\])?(\\s*=.*)?\\s*$`);
const POINTER_PARAMETER = /^\s*(const\s+)?(struct\s+)?\w+(\s+const)?\s*\*+\s*(const\s+)?\w+\s*$/;

// Lines only JavaScript and its kin write, of those C, Java and C# might pass for.
const JS_ONLY = [
  /(^|[^\w.])function\s*\*?\s*[\w$]*\s*\(/,
  /\brequire\(\s*['"]/,
  /\bmodule\.exports\b/,
  /\bconsole\.\w+\(/,
  /^\s*export\s/,
  /^\s*import\b.*\bfrom\s*['"]/,
];

// Lines only C or C++ write.
const C_SIGNS = [
  /^\s*#\s*(include|define|undef|ifdef|ifndef|pragma)\b/,
  /\bstruct\s+\w+\s*\*/,
  /^\s*typedef\s/,
  /\b(malloc|calloc|printf|fprintf|sizeof|memcpy|strcmp)\s*\(/,
  /\bNULL\b/,
];

const CPP_SIGNS = [
  /\bstd::\w/,
  /^\s*template\s*</,
  /^\s*namespace\s*(\w+\s*)?\{/,
  /^\s*(public|private|protected)\s*:\s*$/,
  /\bnullptr\b/,
  /^\s*#\s*include\s*<[a-z_]+>/,
  /^\s*using\s+namespace\s/,
  /\bR"\w*\(/,
  /^\s*\};\s*$/,
  /\bvirtual\s/,
  /\bthis->/,
  /^\s*template\b|\btypename\b/,
  /\b(static|dynamic|const|reinterpret)_cast</,
  /\b(constexpr|noexcept|operator\s*\S+\s*\(|delete\s+\w)/,
  /^\s*extern\s+"C"/,
  /^\s*#\s*include\s*[<"][\w/]+\.(hpp|hh|hxx)[>"]/,
];

// A path such as `std::move`, which Java writes too, for a method.
const CPP_PATH = /\w::(~?\w|\s*$)/;

const JAVA_SIGNS = [
  /^\s*package\s+[\w.]+\s*;/,
  /^\s*import\s+(static\s+)?[\w.]+(\.\*)?\s*;/,
  /\bSystem\.(out|err)\./,
  /^\s*@(Override|FunctionalInterface|Test|Deprecated|SuppressWarnings)\b/,
  /\)\s*throws\s+[A-Z]/,
  /\bString(\[\])?\s+\w+\s*[(=;,)]/,
  /^\s*(public\s+)?(final\s+|abstract\s+)?class\s+\w+(<[^>]*>)?\s+(extends\s+\w+\s+)?implements\s/,
];

// A namespace with its brace on the next line: C#, unless C++ shows.
const CSHARP_NAMESPACE = /^\s*namespace\s+[A-Z]\w*\s*$/;

const CSHARP_SIGNS = [
  /^\s*using\s+(static\s+)?[A-Z][\w.]*\s*;/,
  /^\s*namespace\s+[\w.]+\s*;/,
  /^\s*namespace\s+[A-Z]\w*(\.\w+)+\s*\{?\s*$/,
  /\{\s*get\s*;/,
  /^\s*(get|set|init)\s*(\{|=>)/,
  /^\s*#\s*(region|endregion|nullable)\b/,
  /\bConsole\.\w+\(/,
  /(^|[^:\w])string\s+\w+\s*[(=;,)]/,
  /\basync\s+Task\b/,
  /\bforeach\s*\(\s*var\s/,
  /^\s*\[[A-Z]\w*(\(.*\))?\]\s*$/,
];

/** The functions and methods with return types, and what each looks like. */
function signatures(lines) {
  const found = [];
  for (const line of lines) {
    const match = line.match(SIGNATURE);
    if (!match) continue;
    const [, type, name, list, end] = match;
    const parameters = list.trim() ? list.split(',') : [];
    if (!parameters.every((part) => PARAMETER.test(part))) continue;
    found.push({
      type: type.trim(),
      name: name.replace(/^.*::/, ''),
      pointers: /\*/.test(line.slice(0, line.indexOf('('))) || parameters.some((part) => POINTER_PARAMETER.test(part)),
      arrow: /^=>/.test(end ?? ''),
      primitive: new RegExp(`^(${PRIMITIVE})$`).test(type.trim()),
    });
  }
  return found;
}

/** C, C++, Java or C#; 'unsure' when the signs point two ways; null when none show. */
function cFamily(all) {
  // Comments may hold any words, and JavaScript may call a function `sizeof`.
  const lines = all.filter((line) => !/^\s*(\*|\/\*)/.test(line)).map((line) => line.replace(/\/\*.*?\*\/|(^|\s)\/\/.*$/g, ''));
  if (count(lines, JS_ONLY) > 0) return null;
  const found = signatures(lines);
  const c = count(lines, C_SIGNS) + found.filter((each) => each.pointers).length;
  const cpp = count(lines, [...CPP_SIGNS, CPP_PATH]);
  // A class rules out C, but Java and C# have classes too.
  const classes = count(lines, [/^\s*((public|private|internal|static|sealed|final|abstract|partial)\s+)*class\s+\w+/]);
  let java = count(lines, JAVA_SIGNS);
  let csharp = count(lines, CSHARP_SIGNS)
    + found.filter((each) => each.arrow || (each.primitive && /^[A-Z][a-z]/.test(each.name))).length;
  // The first signs of each settle it, over the rest: C# may write `String[] args`.
  const javaSure = count(lines, JAVA_SIGNS.slice(0, 5));
  const csharpSure = count(lines, CSHARP_SIGNS.slice(0, 7));
  if (javaSure && !csharpSure) csharp = 0;
  if (csharpSure && !javaSure) java = 0;
  // C# may write `sizeof` and `operator` too, and Java `Type::method`.
  if (!count(lines, [/^\s*#\s*include\b/, /\bstd::/])) {
    if (csharpSure && !javaSure) return 'csharp';
    if (javaSure && !csharpSure) return 'java';
  }
  // Signs that need a C-like function, #include or the like beside them to count.
  if (!c && !java && !found.length && !csharpSure && !count(lines, [CSHARP_NAMESPACE, /\bstd::\w/])) return null;
  if (c > 0) {
    if (java > 0 || csharp > 0) return 'unsure';
    if (cpp > 0 || classes > 0) return 'cpp';
    // Only #include and the like could be either.
    return found.length || count(lines, C_SIGNS.slice(1)) > 0 ? 'c' : 'unsure';
  }
  csharp += count(lines, [CSHARP_NAMESPACE]);
  if (java > 0 && csharp > 0) return 'unsure';
  if (csharp > 0) return cpp > 0 ? 'unsure' : 'csharp';
  if (java > 0) return count(lines, CPP_SIGNS) > 0 ? 'unsure' : 'java';
  // Rust writes `std::` too.
  if (!found.length) return count(lines, [/\bstd::\w/]) ? 'unsure' : null;
  // Methods in a class that ends without a semicolon, as C++ would need, and named
  // as Java names them.
  const inClass = count(lines, [/^\s*((public|final|abstract)\s+)*class\s+\w+\s*\{?\s*$/]) > 0;
  if (inClass && cpp === 0 && found.every((each) => /^[a-z]/.test(each.name))) return 'java';
  return 'unsure';
}

/** A line, with the lines after it while its brackets stay open, as one. */
function joined(lines, index) {
  let text = lines[index];
  let depth = 0;
  for (let next = index; next < lines.length && next < index + 20; next += 1) {
    if (next > index) text += ` ${lines[next].trim()}`;
    depth += (lines[next].match(/\(/g) ?? []).length - (lines[next].match(/\)/g) ?? []).length;
    if (depth <= 0) break;
  }
  return text;
}

/**
 * Go, Swift or Kotlin, from `func`, `fun` and their kin; 'unsure' when the signs
 * point two ways; null when none show.
 */
function funcFamily(lines) {
  // JavaScript may hold Go or Swift in a string, but has no package line.
  if (count(lines, JS_ONLY) > 0 && !count(lines, [GO_PACKAGE])) return null;
  const funcs = lines.map((line, index) => joined(lines, index).match(FUNC)).filter(Boolean);
  const go = count(lines, [GO_PACKAGE, GO_IMPORT, /\w\s*:=\s*\S/]);
  let swift = count(lines, SWIFT_SIGNS);
  const kotlin = count(lines, KOTLIN_SIGNS);
  let goFuncs = 0;
  for (const match of funcs) {
    const { receiver, parameters = '', rest } = match.groups;
    if (/:/.test(parameters) || /->/.test(rest)) swift += 1;
    else if (receiver || parameters.trim()) goFuncs += 1;
  }
  if ((funcs.length || count(lines, [GO_PACKAGE]) > 0) && go > 0 && swift === 0 && kotlin === 0) return 'go';
  if (goFuncs > 0 && swift === 0 && kotlin === 0) return 'go';
  if (swift > 0 && go === 0 && kotlin === 0 && funcs.length + count(lines, SWIFT_SIGNS) > 0) return 'swift';
  if (kotlin > 0 && go === 0 && swift === 0 && funcs.length === 0) return 'kotlin';
  return funcs.length || kotlin > 0 ? 'unsure' : null;
}

/**
 * One of the languages Šanû lays out with Tree-sitter; 'unsure' when signs of one
 * of them show but do not settle it; null when none show.
 */
function treeSitter(lines) {
  // Python may hold C in its strings, but never writes these.
  if (count(lines, [PYTHON_SIGNS[0], PYTHON_SIGNS[2], PYTHON_SIGNS[6]]) > 0) return null;
  if (count(lines, PHP_SIGNS) > 0) return count(lines, SCRIPT_ONLY) > 0 ? 'unsure' : 'php';
  const ruby = count(lines, RUBY_SIGNS);
  const ends = count(lines, [/^\s*end\s*$/]);
  if (ruby > 0 && ends > 0) {
    // Ruby opens blocks with braces too, but seldom ends a line with a semicolon.
    return count(lines, [/;\s*$/]) < ends ? 'ruby' : 'unsure';
  }
  const family = cFamily(lines);
  const func = funcFamily(lines);
  // Go may hold C in a comment, for cgo.
  if (func === 'go' && count(lines, [GO_PACKAGE]) > 0) return 'go';
  if (family && func) return 'unsure';
  return family ?? func;
}

function count(lines, signs) {
  return lines.filter((line) => signs.some((sign) => sign.test(line))).length;
}

function isJson(text) {
  if (!/^[[{]/.test(text)) return false;
  try {
    const value = JSON.parse(text);
    return value !== null && typeof value === 'object';
  } catch {
    return false;
  }
}

function isHtml(text) {
  return /^(<!doctype\s+html|<!--|<[a-zA-Z][\w-]*(\s[^<>]*)?\/?>|\{%|\{\{)/i.test(text);
}

/**
 * Rust when some line has a sign only Rust writes, and no line has a sign only
 * JavaScript or Python writes.
 */
function isRust(lines) {
  return count(lines, RUST_SIGNS) > 0 && count(lines, SCRIPT_ONLY) === 0 && count(lines, PYTHON_ONLY) === 0;
}

/**
 * Markdown when it has at least two kinds of Markdown sign, and no line of code
 * outside its code blocks, and does not look like YAML. A heading alone could be
 * a comment in Python or TOML.
 */
function isMarkdown(lines) {
  const kinds = new Set();
  const prose = [];
  let fence = null;
  for (const line of lines) {
    const opens = line.match(/^\s{0,3}(`{3,}|~{3,})/);
    if (fence) {
      if (opens && opens[1][0] === fence[0] && opens[1].length >= fence.length && !line.slice(opens[0].length).trim()) {
        fence = null;
        kinds.add('fence');
      }
      continue;
    }
    if (opens) {
      fence = opens[1];
      continue;
    }
    prose.push(line);
    for (const [kind, sign] of Object.entries(MARKDOWN_SIGNS)) if (sign.test(line)) kinds.add(kind);
  }
  if (kinds.size < 2) return false;
  if (count(prose, [/^[\w-]+:(\s+\S+)?\s*$/]) > 1) return false;
  // Lines indented four spaces may be code that the Markdown shows.
  const outer = prose.filter((line) => !/^( {4}|\t)/.test(line));
  const code = [RUST_SIGNS, SCRIPT_ONLY, PYTHON_ONLY, [/[{};]\s*$/, C_SIGNS[0], RUBY_DEF, /^\s*end\s*$/, /^\s*require(_relative)?\s+['"]/]];
  return !code.some((signs) => count(outer, signs) > 0);
}

function script(text) {
  const types = TYPE_SIGNS.some((sign) => sign.test(text));
  const jsx = JSX_SIGNS.some((sign) => sign.test(text));
  if (types) return jsx ? 'tsx' : 'typescript';
  return jsx ? 'jsx' : 'javascript';
}

/** Every rule of a style sheet holds declarations, `name: value`. */
function isCss(text) {
  const plain = text.replace(/\/\*[\s\S]*?\*\//g, '');
  // The innermost blocks only, so that @media and the like do not get in the way.
  const blocks = [...plain.matchAll(/([^{}]*)\{([^{}]*)\}/g)];
  if (!blocks.length) return false;
  return blocks.every(([, selector, body]) => {
    if (!/^[\s\w.#\-:>*+~[\]="'(),@%^$|!]+$/.test(selector) || !selector.trim()) return false;
    const declarations = body.split(';').map((part) => part.trim()).filter(Boolean);
    return declarations.length > 0 && declarations.every((part) => /^(--)?[\w-]+\s*:\s*[^:]+|^[\w-]+\s*:\s*[^;]*$/.test(part));
  });
}

/**
 * TOML when every line outside arrays and long strings is a [table] or a
 * `key = value`, and something rules out Python: a table, a key Python could not
 * write, or a lower-case true or false.
 */
function isToml(lines) {
  let tables = 0;
  let pairs = 0;
  let sure = false;
  let depth = 0;
  let longString = false;
  for (const raw of lines) {
    const line = raw.replace(/\s+#.*$|^#.*$/, '').trim();
    if (longString) {
      if ((line.match(/"""|'''/g) ?? []).length % 2) longString = false;
      continue;
    }
    if (depth > 0) {
      depth += (line.match(/[[{]/g) ?? []).length - (line.match(/[\]}]/g) ?? []).length;
      continue;
    }
    if (!line) continue;
    if (/^\[\[?\s*[\w.\-"' ]+\s*\]\]?$/.test(line)) {
      tables += 1;
      continue;
    }
    const pair = line.match(/^([\w\-."' ]+?)\s*=\s*(.+)$/);
    if (!pair) return false;
    pairs += 1;
    const [, key, value] = pair;
    if (/-|^["']/.test(key) || /^(true|false)\b/.test(value) || /^\d{4}-\d\d-\d\d/.test(value)) sure = true;
    if ((value.match(/"""|'''/g) ?? []).length % 2) longString = true;
    depth = Math.max(0, (value.match(/[[{]/g) ?? []).length - (value.match(/[\]}]/g) ?? []).length);
  }
  return pairs > 0 && (tables > 0 || sure);
}

/** The language of one text, or null when it cannot tell. */
export function guessLanguage(text, known = null) {
  const guess = guessAny(text.trim());
  return guess && LANGUAGES.includes(guess) && (!known || known.includes(guess)) ? guess : null;
}

function guessAny(text) {
  if (!text) return null;
  if (isJson(text)) return 'json';
  const lines = text.split('\n');
  const shebang = lines[0].match(SHEBANG);
  if (shebang) return SHEBANG_LANGUAGES[shebang[1].replace(/[\d.]+$/, '')];
  if (isMarkdown(lines)) return 'markdown';
  if (/^<\?php\b/.test(text)) return 'php';
  // Rust may hold C or PHP in its strings, or call a function named `free`.
  const rust = count(lines, RUST_ONLY) > 0;
  if (count(lines, [PHP_START]) > 0) {
    // A page with PHP in it, or PHP alone; a script may hold `<?php` in a string.
    if (isHtml(text) || (!rust && count(lines, SCRIPT_ONLY) === 0)) return 'php';
    return null;
  }
  if (isHtml(text)) return 'html';
  if (rust && isRust(lines)) return 'rust';
  // Signs of a Tree-sitter language, when they do not settle which, rule out the
  // older languages too.
  const other = rust ? null : treeSitter(lines);
  if (other) return other === 'unsure' ? null : other;
  if (isRust(lines)) return 'rust';
  // Signs of Rust beside signs of another language point two ways.
  if (count(lines, RUST_SIGNS) > 0) return null;
  const scriptLines = count(lines, SCRIPT_SIGNS);
  const pythonLines = count(lines, PYTHON_SIGNS);
  if (scriptLines > pythonLines) return script(text);
  if (pythonLines > scriptLines) return 'python';
  if (scriptLines > 0) return null;
  if (isCss(text)) return 'css';
  if (isToml(lines)) return 'toml';
  return null;
}

/**
 * One language for several texts, such as the two sides of a comparison, or null.
 * Texts it cannot read do not count. JavaScript and its kin agree on the widest:
 * TypeScript and JSX make TSX.
 */
export function guessLanguages(texts, known = null) {
  const guesses = [...new Set(texts.map((text) => guessLanguage(text)).filter(Boolean))];
  let guess = null;
  if (guesses.length === 1) {
    guess = guesses[0];
  } else if (guesses.length > 1 && guesses.every((each) => SCRIPT.includes(each))) {
    const types = guesses.some((each) => each === 'typescript' || each === 'tsx');
    const jsx = guesses.some((each) => each === 'jsx' || each === 'tsx');
    guess = types ? (jsx ? 'tsx' : 'typescript') : 'jsx';
  }
  return guess && (!known || known.includes(guess)) ? guess : null;
}
