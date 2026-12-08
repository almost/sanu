//! Each grammar the vendored matcher keeps parses one small valid file with no
//! error nodes. `parse_error_limit: 0` makes the matcher give up on a single one. They are the
//! nine optional grammars, so the test needs them all.

#![cfg(feature = "all-languages")]

use std::path::Path;

use difftastic_matching::{Language, Method, Options, compare};

/// A file name, the language it must pick, and a small valid file in which the
/// word `old` becomes `new`.
const SAMPLES: [(&str, Language, &str); 9] = [
    (
        "example.go",
        Language::Go,
        "package main\n\nimport \"fmt\"\n\nfunc main() {\n\tfmt.Println(\"old\", 1)\n}\n",
    ),
    (
        "example.php",
        Language::Php,
        "Text before.\n<?php\nfunction f($a) {\n    return \"old\" . $a;\n}\n?>\nText after.\n",
    ),
    (
        "example.rb",
        Language::Ruby,
        "class Greeter\n  def hello(name)\n    puts \"old #{name}\"\n  end\nend\n",
    ),
    (
        "example.c",
        Language::C,
        "#include <stdio.h>\n\nint main(void) {\n    printf(\"old\\n\");\n    return 0;\n}\n",
    ),
    (
        "example.cpp",
        Language::Cpp,
        "#include <string>\n\nstd::string f(const std::string &s) {\n    return s + \"old\";\n}\n",
    ),
    (
        "Example.java",
        Language::Java,
        "public class Example {\n    public static void main(String[] args) {\n        System.out.println(\"old\");\n    }\n}\n",
    ),
    (
        "Example.cs",
        Language::CSharp,
        "class Example {\n    static void Main() {\n        System.Console.WriteLine(\"old\");\n    }\n}\n",
    ),
    (
        "example.swift",
        Language::Swift,
        "func greet(name: String) -> String {\n    return \"old \\(name)\"\n}\n",
    ),
    (
        "example.kt",
        Language::Kotlin,
        "fun main() {\n    println(\"old\")\n}\n",
    ),
];

#[test]
fn every_grammar_parses_without_errors() {
    let options = Options {
        parse_error_limit: 0,
        ..Options::default()
    };
    for (path, language, old) in SAMPLES {
        let new = old.replace("old", "new");
        let comparison = compare(Path::new(path), old, &new, &options);
        assert_eq!(
            comparison.method,
            Method::Structural(language),
            "{path} should parse with no error nodes"
        );
        assert!(!comparison.same_syntax, "{path}: the word changed");
        assert!(
            !comparison.old.is_empty() && !comparison.new.is_empty(),
            "{path} should give tokens"
        );
    }
}

#[test]
fn a_broken_file_is_an_error_in_every_grammar() {
    let options = Options {
        parse_error_limit: 0,
        ..Options::default()
    };
    for (path, _, old) in SAMPLES {
        // PHP takes any text outside its tags, so the junk goes inside them.
        let junk = "\n)))) {{{{ @@@@ ]]]]\n";
        let broken = match old.find("?>") {
            Some(end) => format!("{}{junk}{}", &old[..end], &old[end..]),
            None => format!("{old}{junk}"),
        };
        let comparison = compare(Path::new(path), old, &broken, &options);
        assert!(
            matches!(comparison.method, Method::Lines(_)),
            "{path} should reject a broken file"
        );
    }
}
