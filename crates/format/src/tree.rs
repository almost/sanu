//! Reading the tree: parsing, refusing broken source, and walking a node's
//! children by field and kind.

use tree_sitter::{Node, Parser, Tree};

use crate::{Refusal, Spec};

/// How many parses [`parse`] keeps: a layout reads the same text several
/// times (each pass, and the check of its output).
const KEPT_PARSES: usize = 16;

thread_local! {
    /// The last few parses, by the language's name and the text, latest
    /// last.
    static PARSED: std::cell::RefCell<Vec<(&'static str, String, Tree)>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// Parses SOURCE with the language's grammar.
pub fn parse(spec: &Spec, source: &str) -> Result<Tree, Refusal> {
    let kept = PARSED.with(|parsed| {
        let mut parsed = parsed.borrow_mut();
        let at = parsed.iter().position(|(name, text, _)| *name == spec.name && text == source)?;
        let hit = parsed.remove(at);
        let tree = hit.2.clone();
        parsed.push(hit);
        Some(tree)
    });
    if let Some(tree) = kept {
        return Ok(tree);
    }
    let mut parser = Parser::new();
    parser.set_language(&(spec.grammar)()).map_err(|error| {
        Refusal::new(format!("cannot load the {} grammar: {error}", spec.name), 1)
    })?;
    let tree = parser
        .parse(source, None)
        .ok_or_else(|| Refusal::new(format!("the {} parser gave up", spec.name), 1))?;
    PARSED.with(|parsed| {
        let mut parsed = parsed.borrow_mut();
        if parsed.len() == KEPT_PARSES {
            parsed.remove(0);
        }
        parsed.push((spec.name, source.to_string(), tree.clone()));
    });
    Ok(tree)
}

/// Visits ROOT and the nodes under it in source order, going into a node's
/// children only where VISIT returns true for it. A cursor walks the tree,
/// so no list of children is made.
pub fn visit<'a>(root: Node<'a>, mut visit: impl FnMut(Node<'a>) -> bool) {
    let mut cursor = root.walk();
    loop {
        if visit(cursor.node()) && cursor.goto_first_child() {
            continue;
        }
        loop {
            if cursor.node() == root {
                return;
            }
            if cursor.goto_next_sibling() {
                break;
            }
            if !cursor.goto_parent() {
                return;
            }
        }
    }
}

/// A hasher for keys made of node ids and offsets, which need no defence
/// against chosen keys: much faster than the standard one, and maps keyed
/// so are only looked up, never walked in order.
#[derive(Default, Clone, Copy)]
pub struct IdHasher(u64);

impl std::hash::Hasher for IdHasher {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.write_u64(u64::from(byte));
        }
    }

    fn write_u8(&mut self, value: u8) {
        self.write_u64(u64::from(value));
    }

    fn write_usize(&mut self, value: usize) {
        self.write_u64(value as u64);
    }

    fn write_u64(&mut self, value: u64) {
        self.0 = (self.0.rotate_left(5) ^ value).wrapping_mul(0x51_7c_c1_b7_27_22_0a_95);
    }
}

/// A map from node ids or offsets (see [`IdHasher`]).
pub type IdMap<K, V> = std::collections::HashMap<K, V, std::hash::BuildHasherDefault<IdHasher>>;

/// Whether a node under NODE (not NODE itself) is one that WANTED picks.
pub fn any_below(node: Node<'_>, mut wanted: impl FnMut(Node<'_>) -> bool) -> bool {
    let mut found = false;
    visit(node, |below| {
        found = found || (below.id() != node.id() && wanted(below));
        !found
    });
    found
}

/// Refuses a tree that holds an error or a missing node, giving the line of
/// the first one.
pub fn refuse_errors(root: Node<'_>) -> Result<(), Refusal> {
    if !root.has_error() {
        return Ok(());
    }
    let mut cursor = root.walk();
    loop {
        let node = cursor.node();
        if node.is_error() {
            return Err(Refusal::new("the parser cannot read this", line(node)));
        }
        if node.is_missing() {
            return Err(Refusal::new(
                format!("the parser expected `{}` here", node.kind()),
                line(node),
            ));
        }
        // Only step into nodes that hold an error.
        if node.has_error() && cursor.goto_first_child() {
            continue;
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                // `has_error` said there was one, so this is not reached in
                // practice, but refuse rather than format a broken tree.
                return Err(Refusal::new("the parser cannot read this", 1));
            }
        }
    }
}

/// The line NODE starts on, counted from 1.
pub fn line(node: Node<'_>) -> usize {
    node.start_position().row + 1
}

/// Every child of NODE, named or not, comments included.
pub fn children<'a>(node: Node<'a>) -> Vec<Node<'a>> {
    let mut cursor = node.walk();
    node.children(&mut cursor).collect()
}

/// The named children of NODE, comments included.
pub fn named<'a>(node: Node<'a>) -> Vec<Node<'a>> {
    let mut cursor = node.walk();
    node.named_children(&mut cursor).collect()
}

/// The child in FIELD, if there is one.
pub fn field<'a>(node: Node<'a>, field: &str) -> Option<Node<'a>> {
    node.child_by_field_name(field)
}

/// Every child in FIELD, in order.
pub fn fields<'a>(node: Node<'a>, field: &str) -> Vec<Node<'a>> {
    let mut cursor = node.walk();
    node.children_by_field_name(field, &mut cursor).collect()
}

/// The first child of KIND.
pub fn of_kind<'a>(node: Node<'a>, kind: &str) -> Option<Node<'a>> {
    let mut cursor = node.walk();
    node.children(&mut cursor).find(|child| child.kind() == kind)
}

/// Every child of KIND, in order.
pub fn all_of_kind<'a>(node: Node<'a>, kind: &str) -> Vec<Node<'a>> {
    children(node)
        .into_iter()
        .filter(|child| child.kind() == kind)
        .collect()
}
