//! The functions and scopes a text declares, from its syntax tree, for the step
//! that keeps a function paired with the function of the same name.

use super::Rules;
use super::read::{body, parse};
use crate::declarations::{Declaration, Kind};
use crate::source::{Kind as Token, Source};
use difftastic_matching::tree_sitter::Node;
use std::ops::Range;

/// What one node declares.
pub struct Named {
    pub kind: Kind,
    pub name: String,
    /// Tells apart declarations of one name in one scope, such as Go methods of
    /// two receiver types.
    pub key: Option<String>,
}

/// For `Rules::declared`: the text of the node's `name` field, and the kind it
/// was given. None when it has no name.
pub fn by_name(node: Node<'_>, text: &str, kind: Kind) -> Option<Named> {
    let name = node.child_by_field_name("name")?;
    Some(Named {
        kind,
        name: text[name.byte_range()].to_string(),
        key: None,
    })
}

/// The name of a C or C++ function, from the identifier inside its declarator. A
/// qualified name such as `A::f` is `f`, keyed by `A`, and a method.
pub fn c_function(node: Node<'_>, text: &str, kind: Kind) -> Option<Named> {
    let mut declarator = node.child_by_field_name("declarator")?;
    // Through pointers and references to the function declarator, then to its name.
    while !matches!(
        declarator.kind(),
        "identifier"
            | "field_identifier"
            | "qualified_identifier"
            | "destructor_name"
            | "operator_name"
            | "template_function"
            | "template_method"
    ) {
        declarator = declarator
            .child_by_field_name("declarator")
            .or_else(|| declarator.named_child(0))?;
    }
    let mut name = declarator;
    while name.kind() == "qualified_identifier" {
        name = name.child_by_field_name("name")?;
    }
    let key = (name.id() != declarator.id()).then(|| {
        let scope = &text[declarator.start_byte()..name.start_byte()];
        scope
            .trim_end()
            .trim_end_matches("::")
            .trim_end()
            .to_string()
    });
    Some(Named {
        kind: if key.is_some() { Kind::Method } else { kind },
        name: text[name.byte_range()].to_string(),
        key,
    })
}

/// The declarations of a text, in source order, a parent before what it holds.
/// Empty when the text has a syntax error.
pub fn find(rules: &Rules, source: &Source) -> Vec<Declaration> {
    let tree = parse(rules, &source.text);
    if tree.root_node().has_error() {
        return vec![];
    }
    let mut list: Vec<Declaration> = vec![];
    // The declarations we are in, by node id, with their index in the list.
    let mut open: Vec<(usize, usize)> = vec![];
    // A loop, not recursion, so that deep nesting cannot use up the stack.
    let mut cursor = tree.walk();
    'tree: loop {
        let node = cursor.node();
        let parent = open.last().map(|(_, index)| *index);
        if let Some(found) = declaration(rules, source, node, parent, &list) {
            list.push(found);
            open.push((node.id(), list.len() - 1));
        }
        if cursor.goto_first_child() {
            continue;
        }
        loop {
            if cursor.goto_next_sibling() {
                continue 'tree;
            }
            if !cursor.goto_parent() {
                break 'tree;
            }
            let id = cursor.node().id();
            if open.last().is_some_and(|(open, _)| *open == id) {
                open.pop();
            }
        }
    }
    list
}

/// What this node declares, if it is a scope or routine with a name and a body.
fn declaration(
    rules: &Rules,
    source: &Source,
    node: Node<'_>,
    parent: Option<usize>,
    list: &[Declaration],
) -> Option<Declaration> {
    let kind = node.kind();
    let kind = match rules.scopes.iter().find(|(it, _)| *it == kind) {
        Some((_, scope)) => *scope,
        None if rules.routines.contains(&kind) => {
            let held = parent.map(|parent| list[parent].kind);
            match held {
                Some(Kind::Class | Kind::Impl | Kind::Trait | Kind::Object) => Kind::Method,
                _ => Kind::Function,
            }
        }
        None => return None,
    };
    let body = body(rules, node)?;
    let Named { kind, name, key } = (rules.declared)(node, &source.text, kind)?;
    let whole = tokens(source, node.byte_range())?;
    let inside = tokens(source, body.byte_range())?;
    if inside.start < whole.start || inside.end > whole.end {
        return None;
    }
    // A body in brackets is what is between them, and the opening one ends the header.
    let first = &source.tokens[inside.start];
    let last = inside.end - 1;
    let (header, body) = match first.kind == Token::Open && first.mate == Some(last) {
        true => (whole.start..inside.start + 1, inside.start + 1..last),
        false => (whole.start..inside.start, inside),
    };
    Some(Declaration {
        kind,
        name,
        key,
        parent,
        whole,
        header,
        body,
    })
}

/// The tokens of these bytes, when a token starts where they do. Not when the
/// bytes start inside a token, as one of `Rules::spans` can hold a node.
fn tokens(source: &Source, bytes: Range<usize>) -> Option<Range<usize>> {
    let start = source.token_at(bytes.start);
    let found = source.tokens.get(start)?;
    let end = source.token_at(bytes.end);
    (found.range.start == bytes.start && end > start).then_some(start..end)
}
