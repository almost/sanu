use super::syntax::parse;
use crate::declarations::{Declaration, Kind};
use crate::source::Source;
use ra_ap_syntax::{AstNode, SyntaxKind as K, SyntaxNode, ast, ast::HasName};

/// The modules, impls, traits, functions and methods of a text. The reader keeps
/// no tree, so this parses again. Empty when the text has a syntax error.
///
/// A function's whole range and header start at its first attribute or doc
/// comment, as the parser attaches them to the item, so they move with it. A
/// signature without a body and a closure are left out.
pub fn find(source: &Source) -> Vec<Declaration> {
    let Ok(root) = parse(&source.text) else {
        return vec![];
    };
    let mut found = Finder {
        source,
        list: vec![],
    };
    found.walk(&root, None);
    found.list
}

struct Finder<'a> {
    source: &'a Source,
    list: Vec<Declaration>,
}

impl Finder<'_> {
    fn walk(&mut self, node: &SyntaxNode, parent: Option<usize>) {
        for child in node.children() {
            let own = self.declare(&child, parent);
            self.walk(&child, own.or(parent));
        }
    }

    /// Adds the declaration this node makes, if it makes one.
    fn declare(&mut self, node: &SyntaxNode, parent: Option<usize>) -> Option<usize> {
        let (kind, name, key, body) = match node.kind() {
            K::FN => {
                let function = ast::Fn::cast(node.clone())?;
                let list = function.body()?.stmt_list()?;
                let in_type = parent
                    .is_some_and(|own| matches!(self.list[own].kind, Kind::Impl | Kind::Trait));
                let kind = if in_type {
                    Kind::Method
                } else {
                    Kind::Function
                };
                (kind, function.name()?.text().to_string(), None, list)
            }
            K::MODULE => {
                let module = ast::Module::cast(node.clone())?;
                let list = module.item_list()?;
                let name = module.name()?.text().to_string();
                return Some(self.push(Kind::Module, name, None, parent, node, list.syntax()));
            }
            K::TRAIT => {
                let item = ast::Trait::cast(node.clone())?;
                let list = item.assoc_item_list()?;
                let name = item.name()?.text().to_string();
                return Some(self.push(Kind::Trait, name, None, parent, node, list.syntax()));
            }
            K::IMPL => {
                let item = ast::Impl::cast(node.clone())?;
                let list = item.assoc_item_list()?;
                let target = words(item.self_ty()?.syntax());
                let key = match item.trait_() {
                    Some(own) => format!("{} for {target}", words(own.syntax())),
                    None => target.clone(),
                };
                return Some(self.push(Kind::Impl, target, Some(key), parent, node, list.syntax()));
            }
            _ => return None,
        };
        Some(self.push(kind, name, key, parent, node, body.syntax()))
    }

    /// `body` is a node in braces. The body range is what lies between them.
    fn push(
        &mut self,
        kind: Kind,
        name: String,
        key: Option<String>,
        parent: Option<usize>,
        node: &SyntaxNode,
        body: &SyntaxNode,
    ) -> usize {
        let whole = self.token(node.text_range().start())..self.token(node.text_range().end());
        let open = body
            .first_token()
            .map_or(0, |t| usize::from(t.text_range().end()));
        let close = body
            .last_token()
            .map_or(0, |t| usize::from(t.text_range().start()));
        let inner = self.source.token_at(open)..self.source.token_at(close);
        self.list.push(Declaration {
            kind,
            name,
            key,
            parent,
            header: whole.start..inner.start,
            whole,
            body: inner,
        });
        self.list.len() - 1
    }

    fn token(&self, offset: ra_ap_syntax::TextSize) -> usize {
        self.source.token_at(usize::from(offset))
    }
}

/// The text of a node with its white space made one space.
fn words(node: &SyntaxNode) -> String {
    let text = node.text().to_string();
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::language::{Language, Plugin};

    fn list(text: &str) -> (Source, Vec<Declaration>) {
        let source = super::super::Rust.read(text);
        let found = Language::Rust.plugin().unwrap().declarations(&source);
        (source, found)
    }

    type Row = (Kind, String, Option<String>, Option<usize>);

    fn summary(text: &str) -> Vec<Row> {
        let (_, found) = list(text);
        let each = found.iter();
        each.map(|d| (d.kind, d.name.clone(), d.key.clone(), d.parent))
            .collect()
    }

    fn words_of(source: &Source, range: std::ops::Range<usize>) -> String {
        let each = range.map(|token| source.token_text(token));
        each.collect::<Vec<_>>().join(" ")
    }

    fn row(kind: Kind, name: &str, key: Option<&str>, parent: Option<usize>) -> Row {
        (kind, name.into(), key.map(String::from), parent)
    }

    #[test]
    fn impl_keys_keep_targets_and_traits_apart() {
        let text = "impl A { fn run(&self) {} }\n\
                    impl Display for A { fn run(&self) {} }\n\
                    impl Debug for A { fn run(&self) {} }\n\
                    impl<T> From<T> for B<T> { fn run(&self) {} }\n";
        assert_eq!(
            summary(text),
            [
                row(Kind::Impl, "A", Some("A"), None),
                row(Kind::Method, "run", None, Some(0)),
                row(Kind::Impl, "A", Some("Display for A"), None),
                row(Kind::Method, "run", None, Some(2)),
                row(Kind::Impl, "A", Some("Debug for A"), None),
                row(Kind::Method, "run", None, Some(4)),
                row(Kind::Impl, "B<T>", Some("From<T> for B<T>"), None),
                row(Kind::Method, "run", None, Some(6)),
            ]
        );
    }

    #[test]
    fn trait_methods_count_only_with_a_default_body() {
        let text = "trait Shape { fn area(&self) -> f64; fn name(&self) -> String { todo!() } }\n";
        assert_eq!(
            summary(text),
            [
                row(Kind::Trait, "Shape", None, None),
                row(Kind::Method, "name", None, Some(0)),
            ]
        );
    }

    #[test]
    fn modules_functions_and_nested_functions() {
        let text = "mod a { pub fn f() { fn g() {} let h = |x| x; } }\nmod b;\nfn top() {}\n";
        assert_eq!(
            summary(text),
            [
                row(Kind::Module, "a", None, None),
                row(Kind::Function, "f", None, Some(0)),
                row(Kind::Function, "g", None, Some(1)),
                row(Kind::Function, "top", None, None),
            ]
        );
    }

    #[test]
    fn attributes_and_doc_comments_belong_to_the_whole_and_the_header() {
        let text = "/// Adds.\n#[test]\nfn add(a: i32) -> i32 {\n    a + 1\n}\n";
        let (source, found) = list(text);
        let add = &found[0];
        assert_eq!(
            words_of(&source, add.whole.clone()),
            "/// Adds. # [ test ] fn add ( a : i32 ) -> i32 { a + 1 }"
        );
        assert_eq!(
            words_of(&source, add.header.clone()),
            "/// Adds. # [ test ] fn add ( a : i32 ) -> i32 {"
        );
        assert_eq!(words_of(&source, add.body.clone()), "a + 1");
    }

    #[test]
    fn a_syntax_error_gives_an_empty_list() {
        assert!(summary("fn f( { }\nfn g() {}\n").is_empty());
    }
}
