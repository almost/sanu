use std::path::Path;

use sanu::matching::{
    Comparison, Fallback, Kind, Language, Method, Options, ParseError, Status, Token, compare,
};

fn run(path: &str, old: &str, new: &str) -> Comparison {
    compare(Path::new(path), old, new, &Options::default())
}

/// Write each token as its line and column, its text and its status: `=` for
/// unchanged and `~` for an unchanged part, with where the other one starts, `+`
/// for new and `+word` for a new word.
fn describe(text: &str, tokens: &[Token]) -> Vec<String> {
    let lines: Vec<&str> = text.split('\n').collect();
    tokens
        .iter()
        .map(|token| {
            let span = token.span;
            let content = &lines[span.line as usize][span.start as usize..span.end as usize];
            let status = match &token.status {
                Status::Unchanged { other, .. } => {
                    format!("= {}:{}", other[0].line, other[0].start)
                }
                Status::UnchangedPart { other } => {
                    format!("~ {}:{}", other[0].line, other[0].start)
                }
                Status::New => "+".to_string(),
                Status::NewWord => "+word".to_string(),
                Status::Ignored => "ignored".to_string(),
            };
            format!("{}:{} {content} {status}", span.line, span.start)
        })
        .collect()
}

#[test]
fn a_reformatted_call_pairs_every_token() {
    let old = "total = add(first, second)\n";
    let new = "total = add(\n    first,\n    second,\n)\n";
    let result = run("a.py", old, new);

    assert_eq!(result.method, Method::Structural(Language::Python));
    assert!(result.same_syntax);
    assert_eq!(
        describe(old, &result.old),
        [
            "0:0 total = 0:0",
            "0:6 = = 0:6",
            "0:8 add = 0:8",
            "0:11 ( = 0:11",
            "0:12 first = 1:4",
            "0:17 , = 1:9",
            "0:19 second = 2:4",
            "0:25 ) = 3:0",
        ]
    );
    // The trailing comma after `second` is not a token.
    assert_eq!(
        describe(new, &result.new),
        [
            "0:0 total = 0:0",
            "0:6 = = 0:6",
            "0:8 add = 0:8",
            "0:11 ( = 0:11",
            "1:4 first = 0:12",
            "1:9 , = 0:17",
            "2:4 second = 0:19",
            "3:0 ) = 0:25",
        ]
    );
}

#[test]
fn a_changed_name_is_the_only_new_token() {
    let old = "if (ready) { start(engine); }\n";
    let new = "if (ready) { start(motor); }\n";
    for (path, language) in [
        ("a.js", Language::JavaScript),
        ("a.jsx", Language::Jsx),
        ("a.ts", Language::TypeScript),
        ("a.tsx", Language::Tsx),
    ] {
        let result = run(path, old, new);
        assert_eq!(result.method, Method::Structural(language));
        assert!(!result.same_syntax);
        let is_new = |line: &String| line.ends_with('+');
        let mut old_tokens = describe(old, &result.old);
        let mut new_tokens = describe(new, &result.new);
        old_tokens.retain(is_new);
        new_tokens.retain(is_new);
        assert_eq!(old_tokens, ["0:19 engine +"]);
        assert_eq!(new_tokens, ["0:19 motor +"]);
        assert_eq!(result.old[0].kind, Kind::Keyword);
        assert_eq!(result.old[1].kind, Kind::Delimiter);
    }
}

#[test]
fn a_changed_word_in_a_string_keeps_the_other_words() {
    let old = "x = \"café one two\"\n";
    let new = "x = \"café one three\"\n";
    let result = run("a.py", old, new);

    // `é` is two bytes.
    assert_eq!(
        describe(new, &result.new),
        [
            "0:0 x = 0:0",
            "0:2 = = 0:2",
            "0:4 \" ~ 0:4",
            "0:5 café ~ 0:5",
            "0:10   ~ 0:10",
            "0:11 one ~ 0:11",
            "0:14   ~ 0:14",
            "0:15 three +word",
            "0:20 \" ~ 0:18",
        ]
    );
    assert!(
        result.new[2..]
            .iter()
            .all(|token| token.kind == Kind::String)
    );
}

#[test]
fn a_token_on_many_lines_has_a_span_for_each() {
    let old = "x = `a\n\nb`;\n";
    let new = "x =\n  `a\n\nb`;\n";
    let result = run("a.js", old, new);

    assert!(result.same_syntax);
    let parts: Vec<&Token> = result
        .old
        .iter()
        .filter(|t| t.kind == Kind::String)
        .collect();
    assert_eq!(parts.len(), 3);
    for part in parts {
        let Status::Unchanged { whole, other } = &part.status else {
            panic!("{part:?} should be unchanged");
        };
        assert_eq!(whole.iter().map(|s| s.line).collect::<Vec<_>>(), [0, 1, 2]);
        assert_eq!(other.iter().map(|s| s.line).collect::<Vec<_>>(), [1, 2, 3]);
    }
}

#[test]
fn created_and_deleted_files_have_only_new_tokens() {
    // Nothing but the contents says that this is Python.
    let text = "#!/usr/bin/env python3\nrun()\n";
    let tokens = [
        "0:0 #!/usr/bin/env python3 +",
        "1:0 run +",
        "1:3 ( +",
        "1:4 ) +",
    ];

    let created = run("script", "", text);
    assert_eq!(created.method, Method::Structural(Language::Python));
    assert!(!created.same_syntax);
    assert!(created.old.is_empty());
    assert_eq!(describe(text, &created.new), tokens);

    let deleted = run("script", text, "");
    assert_eq!(deleted.method, Method::Structural(Language::Python));
    assert_eq!(describe(text, &deleted.old), tokens);
    assert!(deleted.new.is_empty());
}

#[test]
fn layout_changes_differ_from_no_change_and_from_moved_code() {
    let text = "if a:\n    b()\n    c()\n";
    let equal = run("a.py", text, text.trim_end());
    assert_eq!(equal.method, Method::Equal);
    assert!(equal.same_syntax && equal.old.is_empty() && equal.new.is_empty());

    let layout = run("a.py", text, "if a:\n  b()\n\n  c()\n");
    assert_eq!(layout.method, Method::Structural(Language::Python));
    assert!(layout.same_syntax);

    let moved = run("a.py", text, "if a:\n    b()\nc()\n");
    assert_eq!(moved.method, Method::Structural(Language::Python));
    assert!(!moved.same_syntax);
}

#[test]
fn other_files_get_a_line_diff() {
    let old = "\nsame\nlet a = 1;\n";
    let new = "\nsame\nlet b = 1;\n";
    for (path, reason) in [
        ("a.lua", Fallback::UnsupportedLanguage("Lua")),
        // Upstream parses the scripts in HTML as JavaScript.
        ("a.html", Fallback::UnsupportedLanguage("HTML")),
        ("a.txt", Fallback::PlainText),
    ] {
        let result = run(path, old, new);
        assert_eq!(result.method, Method::Lines(reason));
        assert_eq!(
            describe(new, &result.new),
            [
                "0:0  = 0:0",
                "1:0 same = 1:0",
                "2:0 let ~ 2:0",
                "2:3   ~ 2:3",
                "2:4 b +word",
                "2:5   ~ 2:5",
                "2:6 = ~ 2:6",
                "2:7   ~ 2:7",
                "2:8 1 ~ 2:8",
                "2:9 ; ~ 2:9",
            ]
        );
    }
}

#[test]
fn a_line_diff_drops_the_empty_match_but_not_an_empty_line() {
    let result = run("a.txt", "one\n", "two\n");
    assert_eq!(describe("one\n", &result.old), ["0:0 one +word"]);
    assert_eq!(describe("two\n", &result.new), ["0:0 two +word"]);

    let result = run("a.txt", "\none\n", "\ntwo\n");
    assert_eq!(
        describe("\none\n", &result.old),
        ["0:0  = 0:0", "1:0 one +word"]
    );
}

#[test]
fn limits_give_a_line_diff() {
    let (old, new) = ("f(a, b)\n", "f(a, c, b)\n");
    let with = |options| compare(Path::new("a.py"), old, new, &options).method;
    let default = Options::default();

    assert_eq!(with(default), Method::Structural(Language::Python));
    assert_eq!(
        with(Options {
            graph_limit: 1,
            ..default
        }),
        Method::Lines(Fallback::GraphLimit)
    );
    assert_eq!(
        with(Options {
            byte_limit: 10,
            ..default
        }),
        Method::Lines(Fallback::TooLarge { bytes: 11 })
    );
}

#[test]
fn parse_errors_give_a_line_diff() {
    let (old, new) = ("x = 1\ny = 2\n", "x = 1\ny = = 2\n");
    let first = |in_old| {
        Some(ParseError {
            in_old,
            line: 1,
            column: 4,
        })
    };
    let errors = |in_old| {
        Method::Lines(Fallback::ParseErrors {
            language: Language::Python,
            count: 1,
            first: first(in_old),
        })
    };

    let result = run("a.py", old, new);
    assert_eq!(result.method, errors(false));
    assert!(!result.same_syntax);
    assert_eq!(describe(new, &result.new)[0], "0:0 x = 1 = 0:0");
    assert_eq!(run("a.py", new, old).method, errors(true));

    let options = Options {
        parse_error_limit: 1,
        ..Options::default()
    };
    let result = compare(Path::new("a.py"), old, new, &options);
    assert_eq!(result.method, Method::Structural(Language::Python));
}

#[test]
fn ignored_comments_come_last() {
    let (old, new) = ("# one\nx = 1\n", "# two\nx = 1\n");
    let options = Options {
        ignore_comments: true,
        ..Options::default()
    };
    let result = compare(Path::new("a.py"), old, new, &options);

    assert!(result.same_syntax);
    assert_eq!(
        describe(new, &result.new),
        [
            "1:0 x = 1:0",
            "1:2 = = 1:2",
            "1:4 1 = 1:4",
            "0:0 # two ignored"
        ]
    );
}

/// Each grammar we keep for the languages without a plug-in of their own gives
/// a structural match, not a line diff.
#[test]
fn every_kept_grammar_matches_the_syntax() {
    let pairs = [
        (
            "a.json",
            Language::Json,
            "{\"name\": \"sanu\", \"tags\": [1, 2]}\n",
            "{\"name\": \"sanu\", \"tags\": [1, 2, 3]}\n",
        ),
        (
            "a.toml",
            Language::Toml,
            "[package]\nname = \"sanu\"\nversion = \"1.0\"\n",
            "[package]\nname = \"sanu\"\nversion = \"1.1\"\n",
        ),
        (
            "a.rs",
            Language::Rust,
            "fn add(a: i32, b: i32) -> i32 {\n    a + b\n}\n",
            "fn add(a: i32, b: i32) -> i32 {\n    a + b + 1\n}\n",
        ),
        (
            "a.css",
            Language::Css,
            "a { color: red; margin: 0 }\n",
            "a { color: blue; margin: 0 }\n",
        ),
    ];
    for (path, language, old, new) in pairs {
        let result = run(path, old, new);
        assert_eq!(result.method, Method::Structural(language), "{path}");
        assert!(!result.same_syntax, "{path}");
        let unchanged = |tokens: &[Token]| {
            tokens
                .iter()
                .filter(|token| matches!(token.status, Status::Unchanged { .. }))
                .count()
        };
        assert!(unchanged(&result.old) > 0, "{path} has matches");
        assert!(unchanged(&result.new) > 0, "{path} has matches");
        assert!(
            result
                .new
                .iter()
                .any(|token| !matches!(token.status, Status::Unchanged { .. })),
            "{path} has a change"
        );
    }
}
