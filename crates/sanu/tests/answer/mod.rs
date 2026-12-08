//! Writes the library's result in the form that bin/parity gives to difft's JSON.

use std::fmt::Write;
use std::path::Path;

use sanu::matching::{
    Comparison, Fallback, Kind, Language, Method, Options, Status, Token, compare,
};

pub fn answer(path: &Path, old: &str, new: &str) -> String {
    let result = compare(path, old, new, &Options::default());
    let status = if !result.old.iter().chain(&result.new).any(in_json) {
        "unchanged"
    } else if old.is_empty() {
        "created"
    } else if new.is_empty() {
        "deleted"
    } else {
        "changed"
    };

    let mut text = String::new();
    if let Some(language) = language(&result) {
        writeln!(text, "language: {language}").unwrap();
    }
    writeln!(text, "status: {status}").unwrap();
    if status == "changed" {
        write_tokens(&mut text, "old", old, &result.old);
        write_tokens(&mut text, "new", new, &result.new);
    }
    text
}

/// The same as `MatchKind::is_novel` in upstream's `syntax.rs`.
fn in_json(token: &Token) -> bool {
    match token.status {
        Status::New | Status::NewWord | Status::UnchangedPart { .. } => true,
        Status::Unchanged { .. } | Status::Ignored => false,
    }
}

/// The same as `FileFormat` in upstream's `summary.rs`, as far as our samples need.
fn language(result: &Comparison) -> Option<String> {
    let reason = match &result.method {
        // We do not look at the language of equal texts.
        Method::Equal => return None,
        Method::Structural(language) => return Some(name(*language).to_string()),
        Method::Lines(reason) => reason,
    };
    Some(match reason {
        Fallback::PlainText => "Text".to_string(),
        Fallback::GraphLimit => "Text (exceeded DFT_GRAPH_LIMIT)".to_string(),
        Fallback::ParseErrors {
            language,
            count,
            first,
        } => {
            let plural = if *count == 1 { "" } else { "s" };
            let place = first.map_or(String::new(), |error| {
                let side = if error.in_old { " in initial file" } else { "" };
                format!(", first at {}:{}{side}", error.line + 1, error.column)
            });
            format!(
                "Text ({count} {} parse error{plural}, exceeded DFT_PARSE_ERROR_LIMIT{place})",
                name(*language)
            )
        }
        Fallback::TooLarge { bytes } => {
            format!("Text ({} exceeded DFT_BYTE_LIMIT)", binary_size(*bytes))
        }
        Fallback::UnsupportedLanguage(_) | Fallback::TotalLimit | Fallback::TooDeep => {
            format!("Text ({reason:?})")
        }
    })
}

/// The size as upstream's `humansize` writes it with binary units and one decimal
/// place, which it leaves off when it is 0.
fn binary_size(bytes: usize) -> String {
    let mut size = bytes as f64;
    let mut unit = 0;
    while size >= 1024.0 && unit < 4 {
        size /= 1024.0;
        unit += 1;
    }
    let units = ["B", "KiB", "MiB", "GiB", "TiB"];
    let number = format!("{size:.1}");
    let number = number.strip_suffix(".0").unwrap_or(&number);
    format!("{number} {}", units[unit])
}

fn name(language: Language) -> &'static str {
    match language {
        Language::Python => "Python",
        Language::JavaScript => "JavaScript",
        Language::Jsx => "JavaScript JSX",
        Language::TypeScript => "TypeScript",
        Language::Tsx => "TypeScript TSX",
        Language::Json => "JSON",
        Language::Toml => "TOML",
        Language::Rust => "Rust",
        Language::Css => "CSS",
        #[cfg(feature = "lang-go")]
        Language::Go => "Go",
        #[cfg(feature = "lang-php")]
        Language::Php => "PHP",
        #[cfg(feature = "lang-ruby")]
        Language::Ruby => "Ruby",
        #[cfg(feature = "lang-c")]
        Language::C => "C",
        #[cfg(feature = "lang-cpp")]
        Language::Cpp => "C++",
        #[cfg(feature = "lang-java")]
        Language::Java => "Java",
        #[cfg(feature = "lang-csharp")]
        Language::CSharp => "C#",
        #[cfg(feature = "lang-swift")]
        Language::Swift => "Swift",
        #[cfg(feature = "lang-kotlin")]
        Language::Kotlin => "Kotlin",
    }
}

fn write_tokens(out: &mut String, side: &str, text: &str, tokens: &[Token]) {
    let lines: Vec<&str> = text.split('\n').collect();
    for token in tokens.iter().filter(|token| in_json(token)) {
        let span = token.span;
        let kind = match token.kind {
            Kind::Delimiter => "delimiter",
            Kind::Normal => "normal",
            Kind::String => "string",
            Kind::Type => "type",
            Kind::Comment => "comment",
            Kind::Keyword => "keyword",
            Kind::TreeSitterError => "tree_sitter_error",
        };
        let content = &lines[span.line as usize][span.start as usize..span.end as usize];
        writeln!(
            out,
            "{side} {}:{}-{} {kind} \"{content}\"",
            span.line, span.start, span.end
        )
        .unwrap();
    }
}
