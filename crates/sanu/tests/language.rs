//! The table of languages: lookups by extension and name, and the matcher each
//! row names.

#[cfg(feature = "lang-cpp")]
use sanu::diff::Present;
use sanu::language::{Entry, LANGUAGES, Language, MatcherKind, Viewers, by_name};
use sanu::matcher::{
    Limits, MatchedBy, Matcher, PlainTokens, match_entry, match_sources, match_words,
};
use std::path::Path;

#[test]
fn an_extension_matches_in_any_case() {
    for (path, language) in [
        ("a.py", Language::Python),
        ("a.PY", Language::Python),
        ("a.Pyi", Language::Python),
        ("a.mts", Language::TypeScript),
        ("dir/a.CTS", Language::TypeScript),
        ("a.TsX", Language::Tsx),
        ("a.Js", Language::JavaScript),
        ("a.MJS", Language::JavaScriptModule),
        ("a.CjS", Language::JavaScriptScript),
        ("a.JSX", Language::Jsx),
        ("Cargo.ToMl", Language::Toml),
        ("a.json", Language::Json),
        ("dir/A.JSON", Language::Json),
        ("a.RS", Language::Rust),
    ] {
        assert_eq!(
            Language::from_path(Path::new(path)),
            Some(language),
            "{path}"
        );
    }
    for path in ["a.zig", "a", "a.py.txt", "a.jsonc", "a.jsonl"] {
        assert_eq!(Language::from_path(Path::new(path)), None, "{path}");
    }
}

#[cfg(feature = "all-languages")]
#[test]
fn an_optional_extension_matches_in_any_case() {
    for (path, language) in [
        ("A.Java", Language::Java),
        ("a.RB", Language::Ruby),
        ("a.C++", Language::Cpp),
        ("a.KTS", Language::Kotlin),
        ("a.GO", Language::Go),
        ("a.PhTmL", Language::Php),
        ("a.GemSpec", Language::Ruby),
        ("a.C", Language::C),
        ("a.H", Language::Cpp),
        ("a.CS", Language::CSharp),
        ("a.SWIFT", Language::Swift),
        ("a.MD", Language::Markdown),
    ] {
        assert_eq!(
            Language::from_path(Path::new(path)),
            Some(language),
            "{path}"
        );
    }
}

/// The names of the ten languages a build has with no features.
const CORE: [&str; 10] = [
    "rust",
    "python",
    "typescript",
    "tsx",
    "html",
    "javascript",
    "jsx",
    "toml",
    "css",
    "json",
];

#[test]
fn the_core_languages_are_always_there_and_on_for_the_viewers() {
    for name in CORE {
        let entry = by_name(name).expect("the language has a row");
        assert_eq!(entry.viewers, Viewers::On, "{name}");
    }
}

#[cfg(not(any(
    feature = "lang-c",
    feature = "lang-cpp",
    feature = "lang-csharp",
    feature = "lang-go",
    feature = "lang-java",
    feature = "lang-kotlin",
    feature = "lang-markdown",
    feature = "lang-php",
    feature = "lang-ruby",
    feature = "lang-swift"
)))]
#[test]
fn with_no_features_only_the_core_languages_are_there() {
    let names: Vec<&str> = LANGUAGES.iter().map(|entry| entry.name).collect();
    assert_eq!(names, CORE);
    for path in ["a.go", "a.md", "a.markdown", "a.java", "a.h", "a.cs", "a.kt"] {
        assert_eq!(Language::from_path(Path::new(path)), None, "{path}");
    }
    for name in ["go", "markdown", "c", "cpp", "csharp", "kotlin", "swift"] {
        assert!(by_name(name).is_none(), "{name}");
    }
}

#[test]
fn a_name_gives_back_its_language() {
    for entry in LANGUAGES {
        assert_eq!(
            by_name(entry.name).map(|it| it.language),
            Some(entry.language)
        );
        assert_eq!(Language::from_name(entry.name), Some(entry.language));
        assert_eq!(entry.language.name(), entry.name);
        assert_eq!(entry.language.entry().name, entry.name);
    }
    assert!(by_name("cobol").is_none());
    assert!(by_name("Python").is_none());
}

#[test]
fn the_code_languages_are_on_with_a_grammar() {
    for name in [
        "rust",
        "python",
        "typescript",
        "tsx",
        "javascript",
        "jsx",
        "toml",
    ] {
        let entry = by_name(name).expect("the language has a row");
        assert_eq!(entry.viewers, Viewers::On);
        assert!(matches!(entry.matcher, MatcherKind::Grammar(_)));
    }
}

#[cfg(feature = "all-languages")]
#[test]
fn the_tree_sitter_languages_have_a_grammar_and_are_off_for_the_viewers() {
    let names = [
        "go", "php", "ruby", "c", "cpp", "java", "csharp", "swift", "kotlin",
    ];
    for name in names {
        let entry = by_name(name).expect("the language has a row");
        assert_eq!(entry.viewers, Viewers::Off, "{name}");
        assert!(matches!(entry.matcher, MatcherKind::Grammar(_)), "{name}");
    }
}

#[test]
fn json_has_a_grammar_and_is_on_for_the_viewers() {
    let entry = by_name("json").expect("json has a row");
    assert_eq!(entry.viewers, Viewers::On);
    assert!(matches!(entry.matcher, MatcherKind::Grammar(_)));
}

fn made_up(matcher: MatcherKind) -> Entry {
    Entry {
        matcher,
        ..Entry {
            language: Language::Python,
            name: "made up",
            extensions: &["mu"],
            plugin: Language::Python.plugin().unwrap(),
            matcher: MatcherKind::Tokens,
            viewers: Viewers::Off,
        }
    }
}

const OLD: &str = "a = f(x, y)\nb = 2\n";
const NEW: &str = "a = f(x, z)\nb = 3\n";

#[test]
fn a_tokens_row_gives_the_plain_token_diff() {
    let plugin = Language::Python.plugin().unwrap();
    let (old, new) = (plugin.read(OLD), plugin.read(NEW));
    let matched = match_entry(&made_up(MatcherKind::Tokens), Limits::default(), &old, &new);
    assert_eq!(matched.by, MatchedBy::Tokens);
    assert_eq!(matched.matches, PlainTokens.compare(&old, &new).unwrap());
}

#[test]
fn a_words_row_gives_the_diff_joined_over_spaces() {
    let plugin = Language::Python.plugin().unwrap();
    let (old, new) = (plugin.read(OLD), plugin.read(NEW));
    let matched = match_entry(&made_up(MatcherKind::Words), Limits::default(), &old, &new);
    assert_eq!(matched.by, MatchedBy::Words);
    assert_eq!(matched.matches, match_words(&old, &new).matches);
}

#[test]
fn a_grammar_row_tries_difftastic() {
    let plugin = Language::Python.plugin().unwrap();
    let (old, new) = (plugin.read(OLD), plugin.read(NEW));
    let matched = match_sources(Language::Python, Limits::default(), &old, &new);
    assert_eq!(matched.by, MatchedBy::Difftastic);
}

#[test]
fn css_is_on_in_the_viewers_with_a_grammar() {
    let entry = by_name("css").expect("css has a row");
    assert_eq!(entry.viewers, Viewers::On);
    assert!(matches!(entry.matcher, MatcherKind::Grammar(_)));
}

#[cfg(feature = "lang-cpp")]
const C_ONLY: &str = "int f(int new) { return new; }\n";
#[cfg(feature = "lang-cpp")]
const C_ONLY_NEXT: &str = "int f(int new) { return new + 1; }\n";
#[cfg(feature = "lang-cpp")]
const CPP_ONLY: &str = "template <typename T>\nclass Box { T value; };\n";
#[cfg(feature = "lang-cpp")]
const NEITHER: &str = "struct node { int a;\n";

#[cfg(feature = "lang-cpp")]
fn header(old: Option<&str>, new: Option<&str>) -> Option<Language> {
    let path = Path::new("value.h");
    let present = Present {
        old: Some(old.is_some()),
        new: Some(new.is_some()),
    };
    let (old, new) = (old.unwrap_or_default(), new.unwrap_or_default());
    Language::of_pair(Language::from_path(path), path, old, new, present)
}

#[cfg(feature = "lang-cpp")]
#[test]
fn a_header_only_c_accepts_is_c() {
    assert_eq!(header(Some(C_ONLY), Some(C_ONLY_NEXT)), Some(Language::C));
    // One grammar for both sides, even when the old side suits C++ too.
    assert_eq!(header(Some("int a;\n"), Some(C_ONLY)), Some(Language::C));
}

#[cfg(feature = "lang-cpp")]
#[test]
fn a_header_c_plus_plus_accepts_stays_c_plus_plus() {
    assert_eq!(header(Some(CPP_ONLY), Some(CPP_ONLY)), Some(Language::Cpp));
    assert_eq!(
        header(Some("int a;\n"), Some("int b;\n")),
        Some(Language::Cpp)
    );
}

#[cfg(feature = "lang-cpp")]
#[test]
fn a_header_neither_grammar_accepts_stays_c_plus_plus() {
    assert_eq!(header(Some(NEITHER), Some(NEITHER)), Some(Language::Cpp));
    assert_eq!(header(Some(C_ONLY), Some(CPP_ONLY)), Some(Language::Cpp));
}

#[cfg(feature = "lang-cpp")]
#[test]
fn a_one_sided_header_decides_from_the_side_there() {
    assert_eq!(header(None, Some(C_ONLY)), Some(Language::C));
    assert_eq!(header(Some(C_ONLY), None), Some(Language::C));
    assert_eq!(header(None, Some(CPP_ONLY)), Some(Language::Cpp));
    assert_eq!(header(Some(CPP_ONLY), None), Some(Language::Cpp));
    assert_eq!(header(None, Some(NEITHER)), Some(Language::Cpp));
}

#[cfg(feature = "lang-cpp")]
#[test]
fn only_a_dot_h_path_looks_at_the_texts() {
    for path in ["a.hpp", "a.hh", "a.c", "a.cpp", "a.py"] {
        let path = Path::new(path);
        let inferred = Language::from_path(path);
        let present = Present::default();
        let chosen = Language::of_pair(inferred, path, C_ONLY, C_ONLY, present);
        assert_eq!(chosen, inferred, "{path:?}");
    }
    let upper = Path::new("A.H");
    let inferred = Language::from_path(upper);
    let present = Present::default();
    let chosen = Language::of_pair(inferred, upper, C_ONLY, C_ONLY, present);
    assert_eq!(chosen, Some(Language::C));
}

#[cfg(feature = "lang-cpp")]
#[test]
fn an_explicit_language_is_not_a_header_guess() {
    // The callers pass an explicit language on and never ask `of_pair`.
    assert_eq!(Language::from_name("c"), Some(Language::C));
    assert_eq!(Language::from_name("cpp"), Some(Language::Cpp));
}

#[test]
fn rust_meaning_check_is_public() {
    use sanu::language::rust_keeps_meaning;
    assert!(rust_keeps_meaning("fn a(){b(1,2)}", "fn a() {\n    b(1, 2)\n}\n").is_ok());
    let refusal = rust_keeps_meaning("fn a() { b(1) }", "fn a() {\n    b(2)\n}\n").unwrap_err();
    assert_eq!(refusal.to_line, Some(2));
}
