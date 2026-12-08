use super::blocks::bodies;
use crate::declarations::{Declaration, Kind};
use crate::source::{Kind as TokenKind, Source};
use ruff_python_ast::{PySourceType, Stmt};
use ruff_python_parser::parse_unchecked_source;
use ruff_text_size::Ranged;

/// The classes, functions and methods of a text. The reader keeps no tree, so
/// this parses again. Empty when the text has a syntax error.
pub fn find(source: &Source) -> Vec<Declaration> {
    let parsed = parse_unchecked_source(&source.text, PySourceType::Python);
    if !parsed.errors().is_empty() {
        return vec![];
    }
    let mut found = Finder {
        source,
        list: vec![],
    };
    found.statements(parsed.suite(), None);
    found.list
}

struct Finder<'a> {
    source: &'a Source,
    list: Vec<Declaration>,
}

impl Finder<'_> {
    fn statements(&mut self, statements: &[Stmt], parent: Option<usize>) {
        for statement in statements {
            self.statement(statement, parent);
        }
    }

    fn statement(&mut self, statement: &Stmt, parent: Option<usize>) {
        let (name, is_class) = match statement {
            Stmt::FunctionDef(function) => (function.name.as_str(), false),
            Stmt::ClassDef(class) => (class.name.as_str(), true),
            // An `if` or `try` holds statements but is no scope of its own.
            _ => {
                for body in bodies(statement) {
                    self.statements(body.statements, parent);
                }
                return;
            }
        };
        let body = bodies(statement).into_iter().next();
        let Some(body) = body else { return };
        let (Some(first), Some(last)) = (body.statements.first(), body.statements.last()) else {
            return;
        };
        let whole = self.token(statement.start())..self.token(statement.end());
        let body_tokens = self.token(first.start())..self.token(last.end());
        let mut header_end = body_tokens.start;
        while header_end > whole.start
            && self.source.tokens[header_end - 1].kind == TokenKind::Comment
        {
            header_end -= 1;
        }
        let in_class = parent.is_some_and(|own| self.list[own].kind == Kind::Class);
        let kind = match (is_class, in_class) {
            (true, _) => Kind::Class,
            (false, true) => Kind::Method,
            (false, false) => Kind::Function,
        };
        self.list.push(Declaration {
            kind,
            name: name.to_string(),
            key: None,
            parent,
            header: whole.start..header_end,
            whole,
            body: body_tokens,
        });
        let own = self.list.len() - 1;
        self.statements(body.statements, Some(own));
    }

    fn token(&self, offset: ruff_text_size::TextSize) -> usize {
        self.source.token_at(offset.to_usize())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::language::{Language, Plugin};

    fn list(text: &str) -> (Source, Vec<Declaration>) {
        let source = super::super::Python.read(text);
        let found = Language::Python.plugin().unwrap().declarations(&source);
        (source, found)
    }

    fn summary(text: &str) -> Vec<(Kind, String, Option<usize>)> {
        let (_, found) = list(text);
        let each = found.iter();
        each.map(|d| (d.kind, d.name.clone(), d.parent)).collect()
    }

    fn words(source: &Source, range: std::ops::Range<usize>) -> String {
        let each = range.map(|token| source.token_text(token));
        each.collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn nested_functions_have_the_outer_one_as_parent() {
        let text = "def outer():\n    def inner():\n        pass\n    return inner\n\ndef other():\n    pass\n";
        assert_eq!(
            summary(text),
            [
                (Kind::Function, "outer".into(), None),
                (Kind::Function, "inner".into(), Some(0)),
                (Kind::Function, "other".into(), None),
            ]
        );
    }

    #[test]
    fn methods_of_two_classes_with_one_name() {
        let text = "class A:\n    def run(self):\n        pass\n\nclass B:\n    def run(self):\n        pass\n";
        assert_eq!(
            summary(text),
            [
                (Kind::Class, "A".into(), None),
                (Kind::Method, "run".into(), Some(0)),
                (Kind::Class, "B".into(), None),
                (Kind::Method, "run".into(), Some(2)),
            ]
        );
    }

    #[test]
    fn ranges_cover_header_and_body() {
        let text = "def f(a, b):\n    x = a\n    return x\n\ny = 1\n";
        let (source, found) = list(text);
        let f = &found[0];
        assert_eq!(words(&source, f.header.clone()), "def f ( a , b ) :");
        assert_eq!(words(&source, f.body.clone()), "x = a return x");
        assert_eq!(
            words(&source, f.whole.clone()),
            "def f ( a , b ) : x = a return x"
        );
    }

    #[test]
    fn decorators_belong_to_the_whole_and_the_header() {
        let text =
            "class A:\n    @cache\n    @route(\"/x\")\n    async def go(self):\n        return 1\n";
        let (source, found) = list(text);
        assert_eq!(found.len(), 2);
        let go = &found[1];
        assert_eq!((go.kind, go.name.as_str()), (Kind::Method, "go"));
        assert_eq!(
            words(&source, go.whole.clone()),
            "@ cache @ route ( \"/x\" ) async def go ( self ) : return 1"
        );
        assert_eq!(
            words(&source, go.header.clone()),
            "@ cache @ route ( \"/x\" ) async def go ( self ) :"
        );
        assert_eq!(words(&source, go.body.clone()), "return 1");
    }

    #[test]
    fn async_function_and_conditional_definitions() {
        let text = "async def a():\n    pass\n\nif x:\n    def b():\n        pass\n";
        assert_eq!(
            summary(text),
            [
                (Kind::Function, "a".into(), None),
                (Kind::Function, "b".into(), None),
            ]
        );
    }

    #[test]
    fn lambdas_and_assigned_functions_are_left_out() {
        assert!(summary("f = lambda x: x\ng = f\n").is_empty());
    }

    #[test]
    fn a_syntax_error_gives_an_empty_list() {
        assert!(summary("def f(:\n    pass\n\ndef g():\n    pass\n").is_empty());
    }
}
