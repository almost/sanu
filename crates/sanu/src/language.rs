#[cfg(feature = "lang-c")]
mod c;
#[cfg(any(
    feature = "lang-c",
    feature = "lang-cpp",
    feature = "lang-csharp",
    feature = "lang-go",
    feature = "lang-java",
    feature = "lang-kotlin",
    feature = "lang-php",
    feature = "lang-ruby",
    feature = "lang-swift"
))]
pub mod code;
#[cfg(feature = "lang-cpp")]
mod cpp;
#[cfg(feature = "lang-csharp")]
mod csharp;
pub mod css;
#[cfg(feature = "lang-go")]
mod go;
pub mod html;
#[cfg(feature = "lang-java")]
mod java;
pub mod json;
#[cfg(feature = "lang-markdown")]
mod markdown;
#[cfg(feature = "lang-markdown")]
pub(crate) use markdown::changed_paragraphs;
#[cfg(feature = "lang-kotlin")]
mod kotlin;
#[cfg(feature = "lang-php")]
mod php;
mod python;
#[cfg(feature = "lang-ruby")]
mod ruby;
mod rust;
#[cfg(feature = "lang-swift")]
mod swift;
mod toml;
pub mod typescript;

pub use rust::keeps_meaning as rust_keeps_meaning;

use crate::declarations::Declaration;
use crate::diff::Present;
use crate::marks::Marks;
use crate::source::Source;
use std::fmt;
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Language {
    Python,
    TypeScript,
    Tsx,
    Css,
    Html,
    JavaScript,
    JavaScriptModule,
    JavaScriptScript,
    Jsx,
    Toml,
    Json,
    Rust,
    #[cfg(feature = "lang-markdown")]
    Markdown,
    #[cfg(feature = "lang-go")]
    Go,
    #[cfg(feature = "lang-php")]
    Php,
    #[cfg(feature = "lang-ruby")]
    Ruby,
    #[cfg(feature = "lang-c")]
    C,
    #[cfg(feature = "lang-cpp")]
    Cpp,
    #[cfg(feature = "lang-java")]
    Java,
    #[cfg(feature = "lang-csharp")]
    CSharp,
    #[cfg(feature = "lang-swift")]
    Swift,
    #[cfg(feature = "lang-kotlin")]
    Kotlin,
}

/// One row for each language: everything the rest of the code needs to know.
pub struct Entry {
    pub language: Language,
    /// In JSON output, the serve `language` override and `--help`.
    pub name: &'static str,
    /// Without the dot, matched in any case.
    pub extensions: &'static [&'static str],
    pub plugin: &'static dyn Plugin,
    pub matcher: MatcherKind,
    pub viewers: Viewers,
}

/// How `match_sources` compares two texts of a language.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MatcherKind {
    /// Difftastic with this grammar, then the plain token diff when it gives up.
    Grammar(difftastic_matching::Language),
    /// The plain token diff over the plug-in's own tokens.
    Tokens,
    /// The plain token diff joined over spaces.
    Words,
}

/// Whether a program that embeds Šanû, such as a web diff viewer, shows this language through it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Viewers {
    On,
    AsWritten,
    Off,
}

pub static LANGUAGES: &[Entry] = &[
    Entry {
        language: Language::Rust,
        name: "rust",
        extensions: &["rs"],
        plugin: &rust::Rust,
        matcher: MatcherKind::Grammar(difftastic_matching::Language::Rust),
        viewers: Viewers::On,
    },
    Entry {
        language: Language::Python,
        name: "python",
        extensions: &["py", "pyi"],
        plugin: &python::Python,
        matcher: MatcherKind::Grammar(difftastic_matching::Language::Python),
        viewers: Viewers::On,
    },
    Entry {
        language: Language::TypeScript,
        name: "typescript",
        extensions: &["ts", "mts", "cts"],
        plugin: &typescript::TYPESCRIPT,
        matcher: MatcherKind::Grammar(difftastic_matching::Language::TypeScript),
        viewers: Viewers::On,
    },
    Entry {
        language: Language::Tsx,
        name: "tsx",
        extensions: &["tsx"],
        plugin: &typescript::TSX,
        matcher: MatcherKind::Grammar(difftastic_matching::Language::Tsx),
        viewers: Viewers::On,
    },
    Entry {
        language: Language::Html,
        name: "html",
        extensions: &["html", "htm"],
        plugin: &html::Html,
        matcher: MatcherKind::Words,
        viewers: Viewers::On,
    },
    Entry {
        language: Language::JavaScript,
        name: "javascript",
        extensions: &["js", "mjs", "cjs"],
        plugin: &typescript::JAVASCRIPT,
        matcher: MatcherKind::Grammar(difftastic_matching::Language::JavaScript),
        viewers: Viewers::On,
    },
    Entry {
        language: Language::Jsx,
        name: "jsx",
        extensions: &["jsx"],
        plugin: &typescript::JAVASCRIPT,
        matcher: MatcherKind::Grammar(difftastic_matching::Language::Jsx),
        viewers: Viewers::On,
    },
    Entry {
        language: Language::Toml,
        name: "toml",
        extensions: &["toml"],
        plugin: &toml::Toml,
        matcher: MatcherKind::Grammar(difftastic_matching::Language::Toml),
        viewers: Viewers::On,
    },
    Entry {
        language: Language::Css,
        name: "css",
        extensions: &["css"],
        plugin: &css::CSS,
        matcher: MatcherKind::Grammar(difftastic_matching::Language::Css),
        viewers: Viewers::On,
    },
    Entry {
        language: Language::Json,
        name: "json",
        extensions: &["json"],
        plugin: &json::JSON,
        matcher: MatcherKind::Grammar(difftastic_matching::Language::Json),
        viewers: Viewers::On,
    },
    #[cfg(feature = "lang-markdown")]
    Entry {
        language: Language::Markdown,
        name: "markdown",
        extensions: &["md", "markdown"],
        plugin: &markdown::Markdown,
        matcher: MatcherKind::Tokens,
        viewers: Viewers::AsWritten,
    },
    #[cfg(feature = "lang-go")]
    Entry {
        language: Language::Go,
        name: "go",
        extensions: &["go"],
        plugin: &go::GO,
        matcher: MatcherKind::Grammar(difftastic_matching::Language::Go),
        viewers: Viewers::Off,
    },
    #[cfg(feature = "lang-php")]
    Entry {
        language: Language::Php,
        name: "php",
        extensions: &["php", "phtml"],
        plugin: &php::PHP,
        matcher: MatcherKind::Grammar(difftastic_matching::Language::Php),
        viewers: Viewers::Off,
    },
    #[cfg(feature = "lang-ruby")]
    Entry {
        language: Language::Ruby,
        name: "ruby",
        extensions: &["rb", "rake", "gemspec"],
        plugin: &ruby::RUBY,
        matcher: MatcherKind::Grammar(difftastic_matching::Language::Ruby),
        viewers: Viewers::Off,
    },
    #[cfg(feature = "lang-c")]
    Entry {
        language: Language::C,
        name: "c",
        extensions: &["c"],
        plugin: &c::C,
        matcher: MatcherKind::Grammar(difftastic_matching::Language::C),
        viewers: Viewers::Off,
    },
    #[cfg(feature = "lang-cpp")]
    Entry {
        language: Language::Cpp,
        name: "cpp",
        extensions: &[
            "cpp", "cc", "cxx", "c++", "h", "hpp", "hh", "hxx", "ipp", "tcc",
        ],
        plugin: &cpp::CPP,
        matcher: MatcherKind::Grammar(difftastic_matching::Language::Cpp),
        viewers: Viewers::Off,
    },
    #[cfg(feature = "lang-java")]
    Entry {
        language: Language::Java,
        name: "java",
        extensions: &["java"],
        plugin: &java::JAVA,
        matcher: MatcherKind::Grammar(difftastic_matching::Language::Java),
        viewers: Viewers::Off,
    },
    #[cfg(feature = "lang-csharp")]
    Entry {
        language: Language::CSharp,
        name: "csharp",
        extensions: &["cs"],
        plugin: &csharp::CSHARP,
        matcher: MatcherKind::Grammar(difftastic_matching::Language::CSharp),
        viewers: Viewers::Off,
    },
    #[cfg(feature = "lang-swift")]
    Entry {
        language: Language::Swift,
        name: "swift",
        extensions: &["swift"],
        plugin: &swift::SWIFT,
        matcher: MatcherKind::Grammar(difftastic_matching::Language::Swift),
        viewers: Viewers::Off,
    },
    #[cfg(feature = "lang-kotlin")]
    Entry {
        language: Language::Kotlin,
        name: "kotlin",
        extensions: &["kt", "kts"],
        plugin: &kotlin::KOTLIN,
        matcher: MatcherKind::Grammar(difftastic_matching::Language::Kotlin),
        viewers: Viewers::Off,
    },
];

impl Entry {
    fn has_extension(&self, extension: &str) -> bool {
        self.extensions
            .iter()
            .any(|own| own.eq_ignore_ascii_case(extension))
    }
}

/// The entry that has this name.
pub fn by_name(name: &str) -> Option<&'static Entry> {
    LANGUAGES.iter().find(|entry| entry.name == name)
}

/// The names of all languages, as the `--help` text lists them.
pub fn names() -> Vec<&'static str> {
    LANGUAGES.iter().map(|entry| entry.name).collect()
}

impl Language {
    pub fn entry(self) -> &'static Entry {
        let public = match self {
            Language::JavaScriptModule | Language::JavaScriptScript => Language::JavaScript,
            other => other,
        };
        let entry = LANGUAGES.iter().find(|entry| entry.language == public);
        entry.expect("every language has a row in LANGUAGES")
    }

    pub fn name(self) -> &'static str {
        self.entry().name
    }

    pub fn from_name(name: &str) -> Option<Language> {
        by_name(name).map(|entry| entry.language)
    }

    pub fn from_path(path: &Path) -> Option<Language> {
        let extension = path.extension()?.to_str()?;
        let entry = LANGUAGES
            .iter()
            .find(|entry| entry.has_extension(extension));
        entry.map(|entry| match entry.language {
            Language::JavaScript if extension.eq_ignore_ascii_case("mjs") => {
                Language::JavaScriptModule
            }
            Language::JavaScript if extension.eq_ignore_ascii_case("cjs") => {
                Language::JavaScriptScript
            }
            language => language,
        })
    }

    /// The language of a pair that the path names, which for an inferred `.h` file
    /// also looks at the texts. Every caller that has no explicit language asks this.
    /// `inferred` is what `from_path` gave. A header starts as C++ and becomes C when
    /// the C++ grammar rejects a present side and the C grammar accepts every present
    /// side. When neither accepts the pair it stays C++, and shows as written.
    #[cfg_attr(not(feature = "lang-cpp"), allow(unused_variables))]
    pub fn of_pair(
        inferred: Option<Language>,
        path: &Path,
        old: &str,
        new: &str,
        present: Present,
    ) -> Option<Language> {
        #[cfg(feature = "lang-cpp")]
        {
            let is_header = path
                .extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("h"));
            if inferred == Some(Language::Cpp) && is_header {
                return Some(header_language(old, new, present));
            }
        }
        inferred
    }
    /// None for a language we cannot format yet.
    pub fn plugin(self) -> Option<&'static dyn Plugin> {
        Some(match self {
            Language::JavaScriptModule => &typescript::JAVASCRIPT_MODULE,
            Language::JavaScriptScript => &typescript::JAVASCRIPT_SCRIPT,
            _ => self.entry().plugin,
        })
    }
}

/// C++ for a header that the C++ grammar reads, or that the C grammar cannot
/// read either, else C. The `lang-cpp` feature turns on `lang-c` for this.
#[cfg(feature = "lang-cpp")]
fn header_language(old: &str, new: &str, present: Present) -> Language {
    let there = |present: Option<bool>, text: &str| present.unwrap_or(!text.is_empty());
    let sides: Vec<&str> = [(present.old, old), (present.new, new)]
        .into_iter()
        .filter(|(present, text)| there(*present, text))
        .map(|(_, text)| text)
        .collect();
    let accepts =
        |code: &code::Code, text: &str| !code::parse(&code.rules, text).root_node().has_error();
    let cpp_rejects = sides.iter().any(|text| !accepts(&cpp::CPP, text));
    let c_accepts = sides.iter().all(|text| accepts(&c::C, text));
    match cpp_rejects && c_accepts {
        true => Language::C,
        false => Language::Cpp,
    }
}

/// What we must know about a language.
pub trait Plugin: Sync {
    /// Whether CRLF inside a token must survive layout.
    fn keep_crlf(&self) -> bool {
        false
    }

    /// Whether a short table or three key lines can form a move.
    fn table_moves(&self) -> bool {
        false
    }

    /// Whether different checked layouts contain the same tokens and comment placement.
    fn equivalent_layouts(&self, old: &Source, new: &Source) -> bool {
        self.map_layout(old, new).is_some_and(|map| map.is_ok())
    }

    /// Whether to show the old side as written if copying breaks changes its code.
    fn require_checked_breaks(&self) -> bool {
        false
    }

    /// Adjust the matcher's token marks for this language.
    fn finish_matches(&self, _matches: &mut crate::matcher::Matches, _old: &Source, _new: &Source) {
    }

    /// Never fails: a text with a syntax error gives the tokens it can.
    fn read(&self, text: &str) -> Source;

    /// Lays out a text by its code and the width alone, as far as the formatter can.
    fn format(&self, text: &str, width: u16) -> Result<String, Refusal>;

    /// Like `format`, with 2 or 4 spaces to an indent level. Only Python uses it.
    fn format_indented(&self, text: &str, width: u16, _indent: u8) -> Result<String, Refusal> {
        self.format(text, width)
    }

    /// Compares the syntax trees, which settles whether a bracket or a comma
    /// means something. It need not look at what the walk compares: the spelling
    /// of tokens, the contents of strings and the comments.
    fn same_meaning(&self, from: &Source, to: &Source) -> Result<(), Refusal>;

    /// A syntax-aware token map for languages that verify and pair tokens together.
    fn map_layout(
        &self,
        _from: &Source,
        _to: &Source,
    ) -> Option<Result<Vec<crate::walk::Piece>, Refusal>> {
        None
    }

    /// Whether the shared mark cleanup may hide layout brackets and commas.
    fn settle_punctuation(&self) -> bool {
        true
    }

    /// Adjusts layout punctuation after carrying marks to a verified width.
    fn settle_layout_marks(&self, _old: &Source, _new: &Source, _marks: &mut Marks) {}

    /// Whether the formatter may add or drop this token. The walk then lets it,
    /// and only `same_meaning` can still refuse. Nothing is by default.
    fn optional(&self, _source: &Source, _token: usize) -> bool {
        false
    }

    /// Whether a blank line that no token covers is a real change. When false, two
    /// texts that differ only there are formatting only.
    fn blank_lines_count(&self) -> bool {
        true
    }

    /// Whether the grammar of the matcher reads a syntax error as our reader does.
    /// When it does not, a pair shown as written for a syntax error is matched by
    /// the plain token diff. By default it does.
    fn grammar_reads_syntax_errors(&self) -> bool {
        true
    }

    /// Whether a diff with a side shown as written can still be formatting only.
    /// By default it never is.
    fn as_written_folds(&self) -> bool {
        false
    }

    /// Whether two code tokens of whitespace alone are the same, as the descendant
    /// combinator of CSS is, which may be a line break as written and a space once
    /// formatted. By default the walk compares them byte for byte.
    fn blank_tokens_match(&self) -> bool {
        false
    }

    /// Keep the other side formatted when this side's layout fails.
    fn independent_layouts(&self) -> bool {
        false
    }

    // Code only: the hooks below suit programming languages.

    /// The functions and scopes of a text this plug-in read into `source`, in
    /// source order, a parent before what it holds. Empty by default, and empty
    /// when the text has a syntax error, so that syntax sets the boundaries.
    fn declarations(&self, _source: &Source) -> Vec<Declaration> {
        vec![]
    }

    /// Whether a statement can leave the one round it by its indentation alone.
    fn nests_by_indent(&self) -> bool {
        false
    }

    /// For each token in a statement's or clause's header, how many blocks hold that
    /// header: none at module level, one more for each body round it. Other tokens,
    /// such as comments between statements, have none. None for a language that does
    /// not show when code goes deeper or shallower, and for a text with a syntax error.
    fn suite_depths(&self, _source: &Source) -> Option<Vec<Option<u32>>> {
        None
    }

    /// Whether strings with nothing between them are one string, as in Python.
    fn joins_strings(&self) -> bool {
        false
    }

    /// Whether a literal uses Python's rules for prefixes, escapes and floats.
    fn python_literals(&self) -> bool {
        false
    }

    /// Whether the stars of a `/** */` comment may move on their own, and not only
    /// with the code round them.
    fn stars_move(&self) -> bool {
        false
    }

    /// The old text with the new side's line breaks. The marks must be those of these
    /// two texts, before `loose::settle`. None when the old side keeps its own.
    fn relayout(
        &self,
        _old: &Source,
        _new: &Source,
        _marks: &Marks,
        _width: u16,
    ) -> Option<String> {
        None
    }

    /// How much of a comment is its sign and the spaces after it, which the
    /// formatter may change.
    fn comment_sign(&self, _comment: &str) -> usize {
        0
    }
}

/// Why two texts are not the same code, or why a text has no formatted version.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refusal {
    pub problem: Problem,
    pub detail: String,
    /// The line in the first text, or the only one.
    pub from_line: Option<usize>,
    /// The line in the second text.
    pub to_line: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Problem {
    NoPlugin,
    Syntax,
    Formatter,
    Code,
    String,
    Comment,
    Meaning,
    /// Šanû cannot tell whether a layout keeps the meaning, as with Java's
    /// Unicode escapes outside strings.
    Unchecked,
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Problem::NoPlugin => "we cannot format this language",
            Problem::Syntax => "syntax error",
            Problem::Formatter => "the formatter failed",
            Problem::Code => "the code changed",
            Problem::String => "a string changed",
            Problem::Comment => "a comment changed",
            Problem::Meaning => "the meaning changed",
            Problem::Unchecked => "the layout cannot be checked",
        })
    }
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.problem)?;
        match (self.from_line, self.to_line) {
            (Some(from), Some(to)) => write!(f, " at line {from} (line {to} once formatted)")?,
            (Some(from), None) => write!(f, " at line {from}")?,
            (None, Some(to)) => write!(f, " at line {to} once formatted")?,
            (None, None) => {}
        }
        if !self.detail.is_empty() {
            write!(f, ": {}", self.detail)?;
        }
        Ok(())
    }
}
