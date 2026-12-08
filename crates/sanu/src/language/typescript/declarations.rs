use super::bytes;
use crate::declarations::{Declaration, Kind};
use crate::source::Source;
use biome_js_syntax::{JsSyntaxKind as K, JsSyntaxNode};

/// The named functions, classes and methods of a text, and the object literals
/// that hold methods and have a clear counterpart. The reader keeps no tree, so
/// the plugin parses again and passes the tree here. Empty when it has errors.
///
/// Getters and setters of one name, and a static and an instance method of one
/// name, get no key. The shared step sees two declarations of one name in one
/// scope and leaves them to the matcher, which is the safe choice: a key would
/// pair them by name, and a getter turned into a method would then be lost.
pub fn find(source: &Source, root: &JsSyntaxNode, has_errors: bool) -> Vec<Declaration> {
    if has_errors {
        return vec![];
    }
    let mut finder = Finder {
        source,
        list: vec![],
    };
    finder.visit(root, None, None);
    finder.list
}

struct Finder<'a> {
    source: &'a Source,
    list: Vec<Declaration>,
}

impl Finder<'_> {
    /// `name` is set when this node is the value of a named variable or of a
    /// named property of a scope, which is what lets an object literal count.
    fn visit(&mut self, node: &JsSyntaxNode, parent: Option<usize>, name: Option<&str>) {
        match node.kind() {
            K::JS_FUNCTION_DECLARATION | K::JS_FUNCTION_EXPORT_DEFAULT_DECLARATION => {
                self.function(node, parent);
            }
            K::JS_CLASS_DECLARATION | K::JS_CLASS_EXPORT_DEFAULT_DECLARATION => {
                self.class(node, parent);
            }
            K::JS_OBJECT_EXPRESSION => match name {
                Some(name) => self.object(node, name, parent),
                None => self.children(node, parent),
            },
            K::JS_VARIABLE_DECLARATOR => {
                let own = node
                    .children()
                    .find(|child| child.kind() == K::JS_IDENTIFIER_BINDING)
                    .map(|binding| text(&binding));
                for child in node.children() {
                    let is_value = child.kind() == K::JS_INITIALIZER_CLAUSE;
                    self.visit(&child, parent, own.as_deref().filter(|_| is_value));
                }
            }
            K::JS_INITIALIZER_CLAUSE => {
                for child in node.children() {
                    self.visit(&child, parent, name);
                }
            }
            _ => self.children(node, parent),
        }
    }

    fn children(&mut self, node: &JsSyntaxNode, parent: Option<usize>) {
        for child in node.children() {
            self.visit(&child, parent, None);
        }
    }

    fn function(&mut self, node: &JsSyntaxNode, parent: Option<usize>) {
        let name = node
            .children()
            .find(|child| child.kind() == K::JS_IDENTIFIER_BINDING);
        let body = node
            .children()
            .find(|child| child.kind() == K::JS_FUNCTION_BODY);
        let (Some(name), Some(body)) = (name, body) else {
            return self.children(node, parent);
        };
        // `export` is part of what the declaration is.
        let mut whole = node.clone();
        while let Some(up) = whole.parent().filter(|up| {
            matches!(
                up.kind(),
                K::JS_EXPORT | K::JS_EXPORT_DEFAULT_DECLARATION_CLAUSE
            )
        }) {
            whole = up;
        }
        let Some(own) = self.declare(Kind::Function, &text(&name), parent, &whole, &body) else {
            return self.children(node, parent);
        };
        self.children(node, Some(own));
    }

    fn class(&mut self, node: &JsSyntaxNode, parent: Option<usize>) {
        let name = node
            .children()
            .find(|child| child.kind() == K::JS_IDENTIFIER_BINDING);
        let Some(name) = name else {
            return self.children(node, parent);
        };
        let mut whole = node.clone();
        while let Some(up) = whole.parent().filter(|up| {
            matches!(
                up.kind(),
                K::JS_EXPORT | K::JS_EXPORT_DEFAULT_DECLARATION_CLAUSE
            )
        }) {
            whole = up;
        }
        let Some(own) = self.declare(Kind::Class, &text(&name), parent, &whole, node) else {
            return self.children(node, parent);
        };
        for child in node.children() {
            if child.kind() == K::JS_CLASS_MEMBER_LIST {
                for member in child.children() {
                    self.member(&member, own);
                }
            } else {
                self.visit(&child, Some(own), None);
            }
        }
    }

    fn object(&mut self, node: &JsSyntaxNode, name: &str, parent: Option<usize>) {
        let Some(own) = self.declare(Kind::Object, name, parent, node, node) else {
            return self.children(node, parent);
        };
        for list in node.children() {
            for member in list.children() {
                self.member(&member, own);
            }
        }
        // An object with no method has nothing to pair.
        if self.list.len() == own + 1 {
            self.list.pop();
        }
    }

    /// A member of a class or of an object literal that counts as a scope.
    fn member(&mut self, member: &JsSyntaxNode, scope: usize) {
        let own_name = || {
            let name = member.children().find(|child| {
                matches!(
                    child.kind(),
                    K::JS_LITERAL_MEMBER_NAME | K::JS_PRIVATE_CLASS_MEMBER_NAME
                )
            });
            name.map(|name| text(&name))
        };
        match member.kind() {
            K::JS_METHOD_CLASS_MEMBER
            | K::JS_GETTER_CLASS_MEMBER
            | K::JS_SETTER_CLASS_MEMBER
            | K::JS_METHOD_OBJECT_MEMBER
            | K::JS_GETTER_OBJECT_MEMBER
            | K::JS_SETTER_OBJECT_MEMBER
            | K::JS_CONSTRUCTOR_CLASS_MEMBER => {
                let body = member
                    .children()
                    .find(|child| child.kind() == K::JS_FUNCTION_BODY);
                let name = match member.kind() {
                    K::JS_CONSTRUCTOR_CLASS_MEMBER => Some("constructor".to_string()),
                    _ => own_name(),
                };
                let own = match (name, body) {
                    (Some(name), Some(body)) => {
                        self.declare(Kind::Method, &name, Some(scope), member, &body)
                    }
                    _ => None,
                };
                self.children(member, own.or(Some(scope)));
            }
            K::JS_PROPERTY_CLASS_MEMBER | K::JS_PROPERTY_OBJECT_MEMBER => {
                let name = own_name();
                for child in member.children() {
                    let is_value = matches!(
                        child.kind(),
                        K::JS_INITIALIZER_CLAUSE | K::JS_OBJECT_EXPRESSION
                    );
                    self.visit(&child, Some(scope), name.as_deref().filter(|_| is_value));
                }
            }
            _ => self.children(member, Some(scope)),
        }
    }

    /// Adds a declaration whose braces are the first and last direct tokens
    /// that are `{` and `}` of `braces`. None when they are missing.
    fn declare(
        &mut self,
        kind: Kind,
        name: &str,
        parent: Option<usize>,
        whole: &JsSyntaxNode,
        braces: &JsSyntaxNode,
    ) -> Option<usize> {
        let direct = |kind: K| {
            let tokens = braces
                .children_with_tokens()
                .filter_map(|it| it.into_token());
            let mut tokens = tokens.filter(|token| token.kind() == kind);
            match kind {
                K::L_CURLY => tokens.next(),
                _ => tokens.last(),
            }
        };
        let (open, close) = (direct(K::L_CURLY)?, direct(K::R_CURLY)?);
        let at = |offset: usize| self.source.token_at(offset);
        let whole = bytes(whole.text_trimmed_range());
        let whole = at(whole.start)..at(whole.end);
        let open = at(bytes(open.text_trimmed_range()).start);
        let close = at(bytes(close.text_trimmed_range()).start);
        if open >= close || open < whole.start {
            return None;
        }
        self.list.push(Declaration {
            kind,
            name: name.to_string(),
            key: None,
            parent,
            header: whole.start..open + 1,
            body: open + 1..close,
            whole,
        });
        Some(self.list.len() - 1)
    }
}

fn text(node: &JsSyntaxNode) -> String {
    node.text_trimmed().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::language::Language;

    type Row = (Kind, String, Option<usize>);

    fn summary_in(language: Language, text: &str) -> Vec<Row> {
        let plugin = language.plugin().unwrap();
        let found = plugin.declarations(&plugin.read(text));
        found
            .iter()
            .map(|d| (d.kind, d.name.clone(), d.parent))
            .collect()
    }

    fn summary(text: &str) -> Vec<Row> {
        summary_in(Language::TypeScript, text)
    }

    fn row(kind: Kind, name: &str, parent: Option<usize>) -> Row {
        (kind, name.to_string(), parent)
    }

    #[test]
    fn functions_in_all_forms_and_nested_ones() {
        let text = "function a() { function inner() { return 1; } return inner; }\n\
            export function b() { return 2; }\n\
            export default function c() { return 3; }\n\
            async function d() { return 4; }\n\
            function* e() { yield 5; }\n\
            export async function* f() { yield 6; }\n";
        assert_eq!(
            summary(text),
            [
                row(Kind::Function, "a", None),
                row(Kind::Function, "inner", Some(0)),
                row(Kind::Function, "b", None),
                row(Kind::Function, "c", None),
                row(Kind::Function, "d", None),
                row(Kind::Function, "e", None),
                row(Kind::Function, "f", None),
            ]
        );
    }

    #[test]
    fn every_language_has_a_finder() {
        let text = "function a() { return 1; }\nclass B { m() { return 2; } }\n";
        for language in [
            Language::JavaScript,
            Language::JavaScriptModule,
            Language::JavaScriptScript,
            Language::Jsx,
            Language::TypeScript,
            Language::Tsx,
        ] {
            assert_eq!(summary_in(language, text).len(), 3, "{language:?}");
        }
    }

    #[test]
    fn classes_hold_methods_getters_setters_and_the_constructor() {
        let text = "export class A {\n  constructor() { this.x = 1; }\n  run() { return 1; }\n  get x() { return 2; }\n  set x(v) { this.y = v; }\n  static make() { return new A(); }\n  #secret() { return 3; }\n}\n";
        assert_eq!(
            summary(text),
            [
                row(Kind::Class, "A", None),
                row(Kind::Method, "constructor", Some(0)),
                row(Kind::Method, "run", Some(0)),
                row(Kind::Method, "x", Some(0)),
                row(Kind::Method, "x", Some(0)),
                row(Kind::Method, "make", Some(0)),
                row(Kind::Method, "#secret", Some(0)),
            ]
        );
    }

    #[test]
    fn a_function_in_a_method_has_the_method_as_parent() {
        let text = "class A { run() { function help() { return 1; } return help(); } }";
        assert_eq!(
            summary(text),
            [
                row(Kind::Class, "A", None),
                row(Kind::Method, "run", Some(0)),
                row(Kind::Function, "help", Some(1)),
            ]
        );
    }

    #[test]
    fn what_has_no_name_or_no_body_is_left_out() {
        let text = "const f = () => { return 1; };\n\
            const g = function () { return 2; };\n\
            const h = function named() { return 3; };\n\
            export default function () { return 4; }\n\
            const K = class { m() { return 6; } };\n\
            function over(a: number): number;\n\
            function over(a: string): string;\n\
            function over(a: any) { return a; }\n\
            declare function ambient(): void;\n\
            abstract class Base {\n  abstract run(): void;\n  m(a: number): void;\n  m(a: any) { return a; }\n  [computed]() { return 7; }\n}\n";
        assert_eq!(
            summary(text),
            [
                // Only the implementation of `over` is left, and `Base` has its `m`.
                row(Kind::Function, "over", None),
                row(Kind::Class, "Base", None),
                row(Kind::Method, "m", Some(1)),
            ]
        );
    }

    #[test]
    fn a_default_export_without_a_name_is_left_out() {
        let text = "export default class { m() { return 5; } }\n";
        assert!(summary(text).is_empty());
    }

    #[test]
    fn an_object_literal_counts_when_a_named_variable_holds_it() {
        let text = "const api = {\n  load() { return 1; },\n  get size() { return 2; },\n  value: 3,\n  inner: { save() { return 4; } },\n  plain: { count: 5 },\n  arrow: () => 6,\n  [dyn]() { return 7; },\n};\n";
        assert_eq!(
            summary(text),
            [
                row(Kind::Object, "api", None),
                row(Kind::Method, "load", Some(0)),
                row(Kind::Method, "size", Some(0)),
                row(Kind::Object, "inner", Some(0)),
                row(Kind::Method, "save", Some(3)),
            ]
        );
    }

    #[test]
    fn an_object_literal_with_no_name_or_scope_is_left_out() {
        let text = "run({ go() { return 1; } });\n\
            export default { go() { return 2; } };\n\
            function f() { return { go() { return 3; } }; }\n\
            class A { static opts = { go() { return 4; } }; m() { return { go() { return 5; } }; } }\n\
            const { a } = { go() { return 6; } };\n\
            const o = { x: { y: { go() { return 7; } } } };\n";
        assert_eq!(
            summary(text),
            [
                row(Kind::Function, "f", None),
                row(Kind::Class, "A", None),
                row(Kind::Object, "opts", Some(1)),
                row(Kind::Method, "go", Some(2)),
                row(Kind::Method, "m", Some(1)),
                row(Kind::Object, "o", None),
                row(Kind::Object, "x", Some(5)),
                row(Kind::Object, "y", Some(6)),
                row(Kind::Method, "go", Some(7)),
            ]
        );
    }

    #[test]
    fn ranges_cover_header_and_body() {
        let text = "export function f(a, b) {\n  return a + b;\n}\n";
        let plugin = Language::TypeScript.plugin().unwrap();
        let source = plugin.read(text);
        let found = plugin.declarations(&source);
        let words = |range: std::ops::Range<usize>| {
            let each = range.map(|token| source.token_text(token));
            each.collect::<Vec<_>>().join(" ")
        };
        assert_eq!(
            words(found[0].header.clone()),
            "export function f ( a , b ) {"
        );
        assert_eq!(words(found[0].body.clone()), "return a + b ;");
        assert_eq!(found[0].whole.end, source.tokens.len());
    }

    #[test]
    fn a_syntax_error_gives_an_empty_list() {
        assert!(summary("function f( { return 1; }\nfunction g() { return 2; }\n").is_empty());
    }
}
