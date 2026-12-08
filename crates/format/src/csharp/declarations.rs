//! C# declarations: the file, namespaces, using directives, types, members,
//! attributes, modifiers, parameters, type parameters and constraints.
//!
//! Each rule follows the CSharpier printer named in its comment, under
//! `Src/CSharpier.Core/CSharp/SyntaxPrinter/` at 1.4.2.

use std::cmp::Ordering;

use ruff_formatter::{Buffer, FormatContext, write};
use tree_sitter::Node;

use super::parts::{
    after_token, blank_before, child_after, code_parts, has_token, items, leading, named_of, part,
    token_of, token_with, trailing,
};
use crate::comments::{Comments, dangling_comments};
use crate::doc::{
    self, Doc, child, concat, group, group_with_id, hard_line, if_break, indent, indent_if,
    indent_if_break, join, leaf, line, soft_line,
};
use crate::shared::{braced, lines, list_items, separated};
use crate::{Formatter, tree};

pub fn doc<'a>(node: Node<'a>, f: &mut Formatter<'_, '_, 'a>) -> Option<Doc<'a>> {
    let doc = match node.kind() {
        "compilation_unit" => compilation_unit(node, f),
        "namespace_declaration" => namespace(node, f),
        "file_scoped_namespace_declaration" => file_scoped_namespace(node, f),
        "declaration_list" => declaration_list(node, f),
        "extension_body" => {
            concat(vec![declaration_list(node, f), token_with(node, ";", Doc::Null)])
        }
        "extension_declaration" => {
            let receiver = tree::of_kind(node, "receiver_parameter")?;
            let body = tree::of_kind(node, "extension_body")?;
            concat(vec![
                member_attributes(node),
                "extension".into(),
                doc::child_or_null(tree::of_kind(node, "type_parameter_list")),
                group(vec![
                    "(".into(),
                    indent(vec![soft_line(), child(receiver)]),
                    soft_line(),
                    ")".into(),
                ]),
                constraint_clauses(node),
                if body_is_empty(body, &comments(f)) { " ".into() } else { hard_line() },
                child(body),
            ])
        }
        "enum_member_declaration_list" => enum_member_list(node, f),
        "class_declaration" | "struct_declaration" | "interface_declaration"
        | "record_declaration" | "enum_declaration" => type_declaration(node, f),
        "using_directive" => using_directive(node),
        "extern_alias_directive" => extern_alias(node),
        "global_attribute" | "attribute_list" => attribute_list(node, f),
        "attribute" => attribute(node),
        "attribute_argument_list" => attribute_arguments(node, f),
        "attribute_argument" => attribute_argument(node, f),
        "method_declaration" | "constructor_declaration" | "destructor_declaration"
        | "operator_declaration" | "conversion_operator_declaration"
        | "local_function_statement" => method(node, f),
        "constructor_initializer" => constructor_initializer(node),
        "property_declaration" | "indexer_declaration" | "event_declaration" => {
            property(node, f)
        }
        "accessor_list" => accessor_list(node, f),
        "accessor_declaration" => accessor(node, f),
        "arrow_expression_clause" => arrow_expression_clause(node, f),
        "field_declaration" | "event_field_declaration" => field(node, f),
        "variable_declaration" => variable_declaration(node, f),
        "variable_declarator" => variable_declarator(node, f),
        "delegate_declaration" => delegate(node, f),
        "enum_member_declaration" => enum_member(node, f),
        "parameter_list" | "bracketed_parameter_list" => parameter_list(node, f),
        "parameter" | "receiver_parameter" => parameter(node, f),
        "type_parameter_list" => type_parameter_list(node, f),
        "type_parameter" => type_parameter(node, f),
        "type_parameter_constraints_clause" => constraint_clause(node, f),
        "base_list" => base_list(node, f),
        "primary_constructor_base_type" => primary_constructor_base_type(node, f),
        "explicit_interface_specifier" => explicit_interface_specifier(node, f),
        _ => return None,
    };
    Some(doc)
}

fn comments<'a>(f: &Formatter<'_, '_, 'a>) -> Comments<'a> {
    f.context().comments().clone()
}

// ------------------------------------------------------------ the file

/// `CompilationUnit` and `NamespaceLikePrinter`. The members of a file-scoped
/// namespace follow it in Tree-sitter's tree; its rule prints them.
fn compilation_unit<'a>(node: Node<'a>, f: &mut Formatter<'_, '_, 'a>) -> Doc<'a> {
    let comments = comments(f);
    let mut items = items(node, &comments);
    if keeps_source_order(&items, &comments, f.context().source()) {
        return doc::format(move |f| {
            write!(f, [lines(&items), dangling_comments(node)])
        });
    }
    if let Some(at) = items
        .iter()
        .position(|item| item.kind() == "file_scoped_namespace_declaration")
    {
        items.truncate(at + 1);
    }
    let mut docs = namespace_like(node, &items, f);
    // A file of nothing but comments has them all dangling on it.
    docs.push(doc::format(move |f| write!(f, [dangling_comments(node)])));
    concat(docs)
}

pub fn is_preprocessor(node: Node<'_>) -> bool {
    node.kind().starts_with("preproc")
}

/// Whether NODE holds a node of one of KINDS, at any depth.
fn holds(node: Node<'_>, kinds: &[&str]) -> bool {
    let mut cursor = node.walk();
    let mut stack = vec![node];
    while let Some(current) = stack.pop() {
        if current != node && kinds.contains(&current.kind()) {
            return true;
        }
        stack.extend(current.children(&mut cursor));
    }
    false
}

/// Whether ITEM can sit among a file's using directives: a using, an extern
/// alias, or a preprocessor line or block that holds no declarations.
fn is_head_item(item: Node<'_>) -> bool {
    match item.kind() {
        "using_directive" | "extern_alias_directive" => true,
        _ if is_preprocessor(item) => !holds(
            item,
            &[
                "class_declaration",
                "struct_declaration",
                "interface_declaration",
                "record_declaration",
                "enum_declaration",
                "delegate_declaration",
                "namespace_declaration",
                "file_scoped_namespace_declaration",
                "global_statement",
                "global_attribute",
            ],
        ),
        _ => false,
    }
}

/// Whether a leading comment of ITEM names an off switch.
fn has_off_switch(item: Node<'_>, comments: &Comments<'_>, source: &str) -> bool {
    comments.leading(item).any(|comment| {
        comments.starts_off(comment, source) || comments.ends_off(comment, source)
    })
}

/// Whether the using directives of a file or namespace need
/// [`usings_with_directives`]: preprocessor lines or off switches among them.
fn usings_need_care(head: &[Node<'_>], comments: &Comments<'_>, source: &str) -> bool {
    head.iter()
        .any(|&item| is_preprocessor(item) || has_off_switch(item, comments, source))
}

/// Whether a file's or namespace's ITEMS stay in the author's order, with
/// the author's blank lines: when preprocessor lines or off
/// switches sit among extern aliases or the file's attributes, which
/// CSharpier's rules here leave out.
fn keeps_source_order(items: &[Node<'_>], comments: &Comments<'_>, source: &str) -> bool {
    let head_len = items.iter().position(|&item| !is_head_item(item)).unwrap_or(items.len());
    let head = &items[..head_len];
    let externs = head.iter().any(|&item| {
        item.kind() == "extern_alias_directive"
            || (is_preprocessor(item) && holds(item, &["extern_alias_directive"]))
    });
    let preprocessor = items.iter().any(|&item| is_preprocessor(item));
    let attributes = items.iter().any(|item| item.kind() == "global_attribute");
    (usings_need_care(head, comments, source) && externs) || (preprocessor && attributes)
}

/// `NamespaceLikePrinter.Print`: extern aliases, then using directives,
/// then the file's attributes, then the members, for PARENT, a file or a
/// namespace.
fn namespace_like<'a>(
    parent: Node<'a>,
    items: &[Node<'a>],
    f: &mut Formatter<'_, '_, 'a>,
) -> Vec<Doc<'a>> {
    let comments = comments(f);
    let source = f.context().source();
    let externs: Vec<Node<'a>> = items
        .iter()
        .copied()
        .filter(|item| item.kind() == "extern_alias_directive")
        .collect();
    let usings: Vec<Node<'a>> = items
        .iter()
        .copied()
        .filter(|item| item.kind() == "using_directive")
        .collect();
    let attributes: Vec<Node<'a>> = items
        .iter()
        .copied()
        .filter(|item| item.kind() == "global_attribute")
        .collect();
    let members: Vec<Node<'a>> = items
        .iter()
        .copied()
        .filter(|item| {
            !matches!(
                item.kind(),
                "extern_alias_directive" | "using_directive" | "global_attribute"
            )
        })
        .collect();

    if keeps_source_order(items, &comments, source) {
        let items = items.to_vec();
        return vec![doc::format(move |f| write!(f, [lines(&items)]))];
    }
    let head_len = items.iter().position(|&item| !is_head_item(item)).unwrap_or(items.len());
    if usings_need_care(&items[..head_len], &comments, source) {
        let head = &items[..head_len];
        let rest = &items[head_len..];
        let attributes: Vec<Node<'a>> = rest
            .iter()
            .copied()
            .filter(|item| item.kind() == "global_attribute")
            .collect();
        let members: Vec<Node<'a>> = rest
            .iter()
            .copied()
            .filter(|item| item.kind() != "global_attribute")
            .collect();
        let mut docs = vec![usings_with_directives(parent, head, &comments, source)];
        let directive_leads_members = head.last().is_some_and(|n| matches!(n.kind(), "preproc_region" | "preproc_pragma"))
            && !rest.first().is_some_and(|&n| blank_before(n, &comments, source));
        if directive_leads_members {
            docs.push(hard_line());
        }
        docs.extend(attributes_and_members(parent, &attributes, members, !directive_leads_members, &comments, source));
        return docs;
    }
    let mut docs = Vec::new();
    if !externs.is_empty() {
        docs.push(join(
            hard_line(),
            externs.iter().enumerate().map(|(index, &extern_)| {
                let extra = index > 0 && blank_before(extern_, &comments, source);
                concat(vec![
                    if extra { hard_line() } else { Doc::Null },
                    child(extern_),
                ])
            }),
        ));
    }
    if !usings.is_empty() {
        if !externs.is_empty() {
            docs.push(hard_line());
        }
        docs.push(sorted_usings(&usings, !externs.is_empty(), &comments, source));
    }
    let has_head = !externs.is_empty() || !usings.is_empty();
    docs.extend(attributes_and_members(parent, &attributes, members, has_head, &comments, source));
    docs
}

/// The end of `NamespaceLikePrinter.Print`: the file's attributes, then the
/// members, after HAS_HEAD (whether extern aliases or usings came first).
fn attributes_and_members<'a>(
    parent: Node<'a>,
    attributes: &[Node<'a>],
    members: Vec<Node<'a>>,
    has_head: bool,
    comments: &Comments<'a>,
    source: &str,
) -> Vec<Doc<'a>> {
    let mut docs = Vec::new();
    if !attributes.is_empty() {
        if has_head {
            docs.push(hard_line());
        }
        docs.push(hard_line());
        docs.push(join(
            hard_line(),
            attributes.iter().enumerate().map(|(index, &attribute)| {
                let extra = index > 0 && blank_before(attribute, comments, source);
                concat(vec![
                    if extra { hard_line() } else { Doc::Null },
                    child(attribute),
                ])
            }),
        ));
        docs.push(hard_line());
    }
    if members.is_empty() {
        return docs;
    }
    let skip_first_hard_line = !has_head && attributes.is_empty();
    if attributes.is_empty() && has_head {
        docs.push(hard_line());
    }
    docs.push(members_with_forced_lines(parent, members, skip_first_hard_line));
    docs
}

/// `UsingDirectives.PrintWithSorting` when preprocessor lines or off
/// switches sit among the usings (HEAD, the items before the first member):
/// preprocessor lines before the first using that hold no using stay first,
/// then sorted usings and the preprocessor blocks that hold usings.
/// Off regions stay between the using runs they separated in the source.
fn usings_with_directives<'a>(
    parent: Node<'a>,
    head: &[Node<'a>],
    comments: &Comments<'a>,
    source: &'a str,
) -> Doc<'a> {
    // The off regions: the items they hold whole, and their text.
    let mut inside = vec![false; head.len()];
    let mut after = vec![0usize; head.len()];
    let mut regions = Vec::new();
    let mut open = None;
    for (index, &item) in head.iter().enumerate() {
        if let Some(start) = open {
            let end = comments
                .leading(item)
                .find(|comment| comment.start() > start && comments.ends_off(comment, source));
            if let Some(end) = end {
                regions.push(start..end.end());
                after[index] = end.end();
                open = None;
            } else {
                inside[index] = true;
                continue;
            }
        }
        let start = comments
            .leading(item)
            .find(|comment| comments.starts_off(comment, source) && comment.start() >= after[index]);
        if let Some(start) = start {
            open = Some(start.start());
            inside[index] = true;
        }
    }
    if let Some(start) = open {
        let last = head[head.len() - 1];
        regions.push(start..comments.end_with_trailing(last));
    }

    let first_using = (0..head.len())
        .find(|&index| !inside[index] && head[index].kind() == "using_directive")
        .unwrap_or(head.len());
    let holds_using = |item: Node<'a>| holds(item, &["using_directive"]);
    let mut first_docs: Vec<Doc<'a>> = Vec::new();
    let mut usings: Vec<(Node<'a>, usize)> = Vec::new();
    // Kept blocks, by where they start: a preprocessor block or a region.
    let mut kept: Vec<(usize, Kept<'a>)> = Vec::new();
    for (index, &item) in head.iter().enumerate() {
        if inside[index] {
            continue;
        }
        if item.kind() == "using_directive" {
            usings.push((item, after[index]));
        } else if index < first_using && !holds_using(item) {
            if !first_docs.is_empty() {
                first_docs.push(hard_line());
                if blank_before(item, comments, source) {
                    first_docs.push(hard_line());
                }
            }
            first_docs.push(child(item));
        } else {
            // CSharpier keeps a line after an `#endif` that a sorted using
            // followed.
            let using_follows = head
                .get(index + 1)
                .is_some_and(|next| next.kind() == "using_directive");
            kept.push((
                comments.start_with_leading(item, after[index]),
                Kept::Block(item, using_follows),
            ));
        }
    }
    // Sort within each run between off regions. Moving a later using
    // ahead of the region moves the switch comments across code.
    for range in regions.iter().rev() {
        let at = usings.partition_point(|(using, _)| using.start_byte() < range.end);
        let later = usings.split_off(at);
        if let Some(&(first, offset)) = later.first() {
            kept.push((
                comments.start_with_leading(first, offset),
                Kept::Usings(sorted_usings_after(&later, comments, source)),
            ));
        }
        kept.push((range.start, Kept::Region(range.clone())));
    }
    kept.sort_by_key(|(start, _)| *start);

    let mut docs = first_docs;
    if !usings.is_empty() {
        if !docs.is_empty() {
            docs.push(hard_line());
            if blank_before(usings[0].0, comments, source) {
                docs.push(hard_line());
            }
        }
        docs.push(sorted_usings_after(&usings, comments, source));
    }
    let mut line_after_previous = false;
    for (start, block) in kept {
        if !docs.is_empty() {
            docs.push(hard_line());
            let before = source[..start].trim_end().len();
            let left = crate::source::newlines_between(source, before, start) >= 2;
            let blank = match block {
                // CSharpier keeps a line after an `#endif` before more.
                Kept::Block(..) => line_after_previous || left,
                Kept::Region(_) | Kept::Usings(_) => left,
            };
            if blank {
                docs.push(hard_line());
            }
        }
        match block {
            Kept::Usings(group) => {
                line_after_previous = false;
                docs.push(group);
            }
            Kept::Block(item, using_follows) => {
                line_after_previous = using_follows;
                docs.push(child(item));
            }
            Kept::Region(range) => {
                line_after_previous = false;
                docs.push(doc::format(move |f| {
                    write!(f, [crate::source::as_written_range(parent, range.clone()).raw()])
                }));
            }
        }
    }
    concat(docs)
}

enum Kept<'a> {
    /// A preprocessor block, and whether a using followed it.
    Block(Node<'a>, bool),
    Usings(Doc<'a>),
    Region(std::ops::Range<usize>),
}

/// `MembersWithForcedLines.Print`: the members of PARENT one to a line, with
/// a blank line before and after methods, constructors, types and the like,
/// before a member with attributes or comments, and where the author left
/// one. Starts with a line break unless SKIP_FIRST_HARD_LINE.
pub(super) fn members_with_forced_lines<'a>(
    parent: Node<'a>,
    members: Vec<Node<'a>>,
    skip_first_hard_line: bool,
) -> Doc<'a> {
    let owner = if is_preprocessor(parent) {
        std::iter::successors(parent.parent(), |node| node.parent())
            .find(|node| node.kind() == "declaration_list")
            .map_or(parent, owner_of)
    } else {
        owner_of(parent)
    };
    doc::format(move |f| {
        let comments = f.context().comments().clone();
        if !skip_first_hard_line {
            write!(f, [hard_line()])?;
        }
        let forced = |member: Node<'a>| blank_line_is_forced(owner, member);
        let blank = |previous: Node<'a>, next: Node<'a>, left: bool| {
            if is_preprocessor(parent) && matches!(next.kind(), "preproc_elif" | "preproc_else") {
                return is_preprocessor(previous) && left;
            }
            // Roslyn attaches the conditional to the adjacent members. Use
            // the first or last declaration of a branch for their spacing.
            if previous.kind() == "preproc_if" && !is_preprocessor(next) {
                return left || forced(next) || comments.leading(next).next().is_some()
                    || super::directives::last_member(previous).is_some_and(forced);
            }
            if next.kind() == "preproc_if" && !is_preprocessor(previous) {
                return left || forced(previous);
            }
            if is_preprocessor(previous) || is_preprocessor(next) {
                return left;
            }
            forced(next)
                || forced(previous)
                || !named_of(next, "attribute_list").is_empty()
                || comments.leading(next).next().is_some()
                || left
        };
        if owner.kind() == "enum_declaration" {
            let after = |member: Node<'a>, last: bool| enum_separator(member, last);
            write!(
                f,
                [lines(&members).blank_lines(&blank).after_each(&after)]
            )
        } else {
            write!(f, [lines(&members).blank_lines(&blank)])
        }
    })
}

/// The declaration that holds a member list: the type or namespace around a
/// `declaration_list`, or the file.
fn owner_of(list: Node<'_>) -> Node<'_> {
    match list.kind() {
        "declaration_list" | "enum_member_declaration_list" | "extension_body" => list.parent().unwrap_or(list),
        _ => list,
    }
}

fn blank_line_is_forced(owner: Node<'_>, member: Node<'_>) -> bool {
    let abstract_ = |node: Node<'_>| {
        named_of(node, "modifier")
            .iter()
            .any(|modifier| is_modifier(*modifier, "abstract"))
    };
    match member.kind() {
        "method_declaration" => {
            owner.kind() != "interface_declaration"
                && !(owner.kind() == "class_declaration" && abstract_(owner) && abstract_(member))
        }
        "class_declaration"
        | "constructor_declaration"
        | "conversion_operator_declaration"
        | "destructor_declaration"
        | "enum_declaration"
        | "extension_declaration"
        | "file_scoped_namespace_declaration"
        | "interface_declaration"
        | "namespace_declaration"
        | "operator_declaration"
        | "record_declaration"
        | "struct_declaration" => true,
        _ => false,
    }
}

fn is_modifier(modifier: Node<'_>, keyword: &str) -> bool {
    tree::children(modifier)
        .first()
        .is_some_and(|token| token.kind() == keyword)
        || (modifier.child_count() == 0 && modifier.kind() == keyword)
}

/// The comma after an enum member: the one in the source, or one CSharpier
/// adds after the last member.
fn enum_separator<'a>(member: Node<'a>, last: bool) -> Doc<'a> {
    match member.next_sibling() {
        Some(comma) if comma.kind() == "," => leaf(comma),
        _ if last => Doc::Token(","),
        _ => Doc::Null,
    }
}

// ------------------------------------------------------------ usings

/// `UsingDirectives.PrintWithSorting`: the usings in CSharpier's groups
/// (global, `System`, aliases, `static` and so on), each sorted by name. The
/// comments before the first using stay at the top.
fn sorted_usings<'a>(
    usings: &[Node<'a>],
    print_extra_lines: bool,
    comments: &Comments<'a>,
    source: &'a str,
) -> Doc<'a> {
    let first = usings[0];
    let mut groups: [Vec<UsingData<'a>>; 9] = Default::default();
    for &using in usings {
        let data = UsingData::new(using, source);
        groups[data.group()].push(data);
    }
    sorted_groups(groups, first, print_extra_lines, comments, source, &|_| 0)
}

/// [`sorted_usings`] for usings whose leading comments before an offset
/// (the end of an off region) are written already, with no blank lines kept.
fn sorted_usings_after<'a>(
    usings: &[(Node<'a>, usize)],
    comments: &Comments<'a>,
    source: &'a str,
) -> Doc<'a> {
    let first = usings[0].0;
    let mut groups: [Vec<UsingData<'a>>; 9] = Default::default();
    for &(using, _) in usings {
        let data = UsingData::new(using, source);
        groups[data.group()].push(data);
    }
    let after = |node: Node<'a>| {
        usings
            .iter()
            .find(|(using, _)| *using == node)
            .map_or(0, |(_, after)| *after)
    };
    sorted_groups(groups, first, false, comments, source, &after)
}

fn sorted_groups<'a>(
    groups: [Vec<UsingData<'a>>; 9],
    first: Node<'a>,
    print_extra_lines: bool,
    comments: &Comments<'a>,
    source: &'a str,
    after: &dyn Fn(Node<'a>) -> usize,
) -> Doc<'a> {
    let mut docs = vec![if after(first) == 0 { leading(first) } else { Doc::Null }];
    let mut is_first = true;
    for mut group in groups {
        group.sort_by(compare_usings);
        for data in group {
            if !is_first {
                docs.push(hard_line());
            }
            is_first = false;
            if print_extra_lines && blank_before(data.node, comments, source) {
                docs.push(hard_line());
            }
            let offset = after(data.node);
            if data.node == first && offset == 0 {
                docs.push(child_after(first, first.start_byte()));
            } else if offset > 0 {
                docs.push(child_after(data.node, offset));
            } else {
                docs.push(child(data.node));
            }
        }
    }
    concat(docs)
}

struct UsingData<'a> {
    node: Node<'a>,
    global: bool,
    static_: bool,
    alias: Option<&'a str>,
    /// The name used, when it is a name rather than another kind of type.
    name: Option<Node<'a>>,
    source: &'a str,
}

impl<'a> UsingData<'a> {
    fn new(node: Node<'a>, source: &'a str) -> Self {
        let alias = tree::field(node, "name").map(|alias| &source[alias.byte_range()]);
        let alias_node = tree::field(node, "name");
        let name = tree::named(node).into_iter().find(|child| {
            Some(*child) != alias_node
                && matches!(
                    child.kind(),
                    "identifier" | "qualified_name" | "alias_qualified_name" | "generic_name"
                )
        });
        UsingData {
            node,
            global: has_token(node, "global"),
            static_: has_token(node, "static"),
            alias,
            name,
            source,
        }
    }

    fn is_system(&self) -> bool {
        let mut name = match self.name {
            Some(name) => name,
            None => return false,
        };
        while name.kind() == "qualified_name" {
            match tree::field(name, "qualifier") {
                Some(qualifier) => name = qualifier,
                None => break,
            }
        }
        name.kind() == "identifier" && &self.source[name.byte_range()] == "System"
    }

    /// The index of the group the using sorts into.
    fn group(&self) -> usize {
        if self.global {
            if self.alias.is_some() {
                2
            } else if self.is_system() {
                0
            } else {
                1
            }
        } else if self.static_ {
            if self.is_system() { 6 } else { 7 }
        } else if self.alias.is_some() {
            8
        } else if self.name.is_some_and(|name| name.kind() == "alias_qualified_name") {
            4
        } else if self.is_system() {
            3
        } else {
            5
        }
    }

    fn name_text(&self) -> Option<&'a str> {
        // CSharpier sorts an alias using by what it names only against
        // another alias; then it uses the alias.
        self.name.map(|name| self.source[name.byte_range()].trim())
    }
}

/// CSharpier's `UsingDirectives.DefaultOrder`.
fn compare_usings(x: &UsingData<'_>, y: &UsingData<'_>) -> Ordering {
    let (x_name, y_name) = (x.name_text(), y.name_text());
    match (x_name, y_name) {
        (None, Some(_)) => return Ordering::Less,
        (Some(_), None) => return Ordering::Greater,
        _ => {}
    }
    if let (Some(x_alias), Some(y_alias)) = (x.alias, y.alias) {
        return collate(x_alias.trim(), y_alias.trim());
    }
    collate(&using_name_key(x_name.unwrap_or("")), &using_name_key(y_name.unwrap_or("")))
}

/// Ignore whitespace around qualified-name separators, including line breaks
/// inserted by the formatter, while retaining whitespace inside generic types.
fn using_name_key(name: &str) -> String {
    let chars: Vec<_> = name.chars().collect();
    let mut key = String::with_capacity(name.len());
    let mut i = 0;
    while i < chars.len() {
        if chars[i].is_whitespace() {
            let start = i;
            while i < chars.len() && chars[i].is_whitespace() {
                i += 1;
            }
            let separator = |c| matches!(c, '.' | ':');
            if !start.checked_sub(1).is_some_and(|at| separator(chars[at]))
                && !chars.get(i).is_some_and(|c| separator(*c))
            {
                key.extend(&chars[start..i]);
            }
        } else {
            key.push(chars[i]);
            i += 1;
        }
    }
    key
}

/// Compares as .NET's `InvariantCultureIgnoreCase` does for the text of a
/// name: by the Unicode collation's order, where white space and punctuation
/// come before digits and digits before letters, ignoring case.
fn collate(x: &str, y: &str) -> Ordering {
    let key = |text: &str| -> Vec<u32> { text.chars().map(collation_weight).collect() };
    key(x).cmp(&key(y))
}

fn collation_weight(c: char) -> u32 {
    const PUNCTUATION: &str = "_-,;:!?.'\"()[]{}@*/\\&#%`^+<=>|~$";
    if c.is_whitespace() {
        return 1;
    }
    if let Some(at) = PUNCTUATION.find(c) {
        return 10 + at as u32;
    }
    if c.is_ascii_digit() {
        return 100 + (c as u32 - '0' as u32);
    }
    if c.is_alphabetic() {
        let lower = c.to_lowercase().next().unwrap_or(c);
        return 1000 + lower as u32;
    }
    500 + c as u32
}

/// `UsingDirective`.
fn using_directive(node: Node<'_>) -> Doc<'_> {
    let alias = tree::field(node, "name");
    let target = tree::named(node)
        .into_iter()
        .rfind(|child| Some(*child) != alias && child.kind() != "comment");
    concat(vec![
        token_with(node, "global", " ".into()),
        token_with(node, "using", " ".into()),
        token_with(node, "unsafe", " ".into()),
        token_with(node, "static", " ".into()),
        match alias {
            Some(alias) => concat(vec![child(alias), " ".into(), "=".into(), " ".into()]),
            None => Doc::Null,
        },
        doc::child_or_null(target),
        token_with(node, ";", Doc::Null),
    ])
}

/// `ExternAliasDirective`.
fn extern_alias(node: Node<'_>) -> Doc<'_> {
    concat(vec![
        token_with(node, "extern", " ".into()),
        token_with(node, "alias", " ".into()),
        doc::child_or_null(tree::field(node, "name")),
        token_with(node, ";", Doc::Null),
    ])
}

// ------------------------------------------------------------ namespaces

/// `NamespaceDeclaration`.
fn namespace<'a>(node: Node<'a>, f: &mut Formatter<'_, '_, 'a>) -> Doc<'a> {
    let body = tree::field(node, "body");
    concat(vec![
        member_attributes(node),
        modifiers(node),
        token_with(node, "namespace", " ".into()),
        doc::child_or_null(tree::field(node, "name")),
        group(vec![line(), doc::child_or_null(body), declaration_semicolon(node, f)]),
    ])
}

/// `FileScopedNamespaceDeclaration`, with the members that follow it.
fn file_scoped_namespace<'a>(node: Node<'a>, f: &mut Formatter<'_, '_, 'a>) -> Doc<'a> {
    let comments = comments(f);
    let mut docs = vec![
        member_attributes(node),
        modifiers(node),
        token_with(node, "namespace", " ".into()),
        doc::child_or_null(tree::field(node, "name")),
        token_with(node, ";", Doc::Null),
    ];
    let mut following = Vec::new();
    let mut next = node.next_named_sibling();
    while let Some(item) = next {
        if !comments.is_comment(item) {
            following.push(item);
        }
        next = item.next_named_sibling();
    }
    let source = f.context().source();
    let in_order = node
        .parent()
        .is_some_and(|parent| keeps_source_order(&items(parent, &comments), &comments, source));
    if !following.is_empty() && !in_order && node.parent().is_some_and(|p| p.kind() == "compilation_unit") {
        docs.push(hard_line());
        docs.push(hard_line());
        docs.extend(namespace_like(node, &following, f));
    }
    concat(docs)
}

/// The braces and members of a type or namespace.
fn declaration_list<'a>(node: Node<'a>, f: &mut Formatter<'_, '_, 'a>) -> Doc<'a> {
    let comments = comments(f);
    let items = items(node, &comments);
    let owner = owner_of(node);
    if items.is_empty() {
        return empty_braces(node, &comments);
    }
    let mut inner = if owner.kind() == "namespace_declaration" {
        let mut docs = vec![hard_line()];
        docs.extend(namespace_like(node, &items, f));
        docs
    } else {
        vec![members_with_forced_lines(node, items, false)]
    };
    doc::remove_initial_double_hard_line(&mut inner);
    concat(vec![
        "{".into(),
        same_line_comments(node),
        indent(concat(inner)),
        hard_line(),
        "}".into(),
    ])
}

/// The braces of an enum and its members.
fn enum_member_list<'a>(node: Node<'a>, f: &mut Formatter<'_, '_, 'a>) -> Doc<'a> {
    let comments = comments(f);
    let items = items(node, &comments);
    if items.is_empty() {
        return empty_braces(node, &comments);
    }
    concat(vec![
        "{".into(),
        same_line_comments(node),
        indent(members_with_forced_lines(node, items, false)),
        hard_line(),
        "}".into(),
    ])
}

/// `{ }`, or the braces with the comments inside them.
fn empty_braces<'a>(node: Node<'a>, comments: &Comments<'a>) -> Doc<'a> {
    if comments.has_dangling(node) {
        doc::format(move |f| write!(f, [braced(node, lines(&[]))]))
    } else {
        concat(vec!["{".into(), " ".into(), "}".into()])
    }
}

/// The comments at the end of the line of an opening brace: `{ // why`.
fn same_line_comments(node: Node<'_>) -> Doc<'_> {
    doc::format(move |f| write!(f, [dangling_comments(node).same_line()]))
}

/// Whether a member list holds no members and only comments on lines of
/// their own, which go inside braces on lines of their own.
fn body_is_empty(body: Node<'_>, comments: &Comments<'_>) -> bool {
    items(body, comments).is_empty()
}

// ------------------------------------------------------------ types

/// `BaseTypeDeclaration`: classes, structs, interfaces, records and enums.
fn type_declaration<'a>(node: Node<'a>, f: &mut Formatter<'_, '_, 'a>) -> Doc<'a> {
    let comments = comments(f);
    let mut docs = vec![member_attributes(node), sorted_modifiers(node, &comments)];
    if node.kind() == "record_declaration" {
        docs.push(token_with(node, "record", " ".into()));
        docs.push(token_with(node, "class", " ".into()));
        docs.push(token_with(node, "struct", " ".into()));
    } else {
        if node.kind() == "struct_declaration" {
            docs.push(token_with(node, "ref", " ".into()));
            docs.push(token_with(node, "partial", " ".into()));
        }
        let keyword = match node.kind() {
            "class_declaration" => "class",
            "struct_declaration" => "struct",
            "interface_declaration" => "interface",
            _ => "enum",
        };
        docs.push(token_with(node, keyword, " ".into()));
    }
    docs.push(doc::child_or_null(tree::field(node, "name")));
    for kind in ["type_parameter_list", "parameter_list", "base_list"] {
        docs.extend(named_of(node, kind).into_iter().map(child));
    }
    docs.push(constraint_clauses(node));
    if let Some(body) = tree::field(node, "body") {
        if !body_is_empty(body, &comments) {
            docs.push(hard_line());
        } else if comments.dangling(body).any(|comment| comment.lines_before > 0) {
            docs.push(line());
        } else {
            docs.push(" ".into());
        }
        docs.push(child(body));
    }
    docs.push(declaration_semicolon(node, f));
    concat(docs)
}

/// The grammar gives a bodyless declaration a semicolon child. After a
/// braced body its scanner consumes the semicolon without emitting a child.
fn declaration_semicolon<'a>(node: Node<'a>, f: &Formatter<'_, '_, 'a>) -> Doc<'a> {
    if let Some(body) = tree::field(node, "body")
        && &f.context().source()[body.end_byte()..node.end_byte()] == ";"
    {
        ";".into()
    } else {
        token_with(node, ";", Doc::Null)
    }
}

/// The base list: `: Base, IOne, ITwo`, on the next line when it does not
/// fit, then one type to a line.
fn base_list<'a>(node: Node<'a>, f: &mut Formatter<'_, '_, 'a>) -> Doc<'a> {
    let comments = comments(f);
    let (entries, _) = list_items(node, &comments);
    let mut bases = entries.into_iter()
        .map(|entry| concat(entry.into_iter().map(part).collect()));
    let first = bases.next().unwrap_or(Doc::Null);
    let rest: Vec<_> = bases.collect();
    let rest_doc = if rest.is_empty() {
        Doc::Null
    } else {
        indent(vec![",".into(), line(), separated(rest, line(), false)])
    };
    group(indent(vec![
        line(),
        token_with(node, ":", Doc::Null),
        " ".into(),
        first,
        rest_doc,
    ]))
}

/// `PrimaryConstructorBaseType`: `Base(a, b)` in a record's base list.
fn primary_constructor_base_type<'a>(node: Node<'a>, f: &mut Formatter<'_, '_, 'a>) -> Doc<'a> {
    let comments = comments(f);
    concat(items(node, &comments).into_iter().map(child).collect())
}

/// `ConstraintClauses`: each `where` clause on a line of its own, indented.
fn constraint_clauses(node: Node<'_>) -> Doc<'_> {
    let clauses = named_of(node, "type_parameter_constraints_clause");
    if clauses.is_empty() {
        return Doc::Null;
    }
    group(indent(vec![
        hard_line(),
        join(hard_line(), clauses.into_iter().map(child)),
    ]))
}

/// `TypeParameterConstraintClause`: `where T : class, new()`.
fn constraint_clause<'a>(node: Node<'a>, f: &mut Formatter<'_, '_, 'a>) -> Doc<'a> {
    let comments = comments(f);
    let parts = items(node, &comments);
    let Some((&target, constraints)) = parts.split_first() else {
        return doc::format(move |f| write!(f, [crate::source::as_written(node)]));
    };
    group(vec![
        token_with(node, "where", " ".into()),
        child(target),
        " ".into(),
        token_with(node, ":", " ".into()),
        indent(separated(
            constraints.iter().copied().map(child).collect(),
            line(),
            false,
        )),
    ])
}

/// `TypeParameterList`: `<T, U>`.
fn type_parameter_list<'a>(node: Node<'a>, f: &mut Formatter<'_, '_, 'a>) -> Doc<'a> {
    let comments = comments(f);
    let parameters = items(node, &comments);
    if parameters.is_empty() {
        return concat(vec!["<".into(), ">".into()]);
    }
    let break_more =
        parameters.len() > 1 || !named_of(parameters[0], "attribute_list").is_empty();
    let soft = || if break_more { soft_line() } else { Doc::Null };
    group(vec![
        "<".into(),
        indent(vec![
            soft(),
            separated(parameters.into_iter().map(child).collect(), line(), false),
        ]),
        soft(),
        ">".into(),
    ])
}

/// `TypeParameter`: `[Attr] out T`.
fn type_parameter<'a>(node: Node<'a>, f: &mut Formatter<'_, '_, 'a>) -> Doc<'a> {
    let attributes = named_of(node, "attribute_list");
    let variance = token_of(node, "in").or_else(|| token_of(node, "out"));
    let rest = concat(vec![
        match variance {
            Some(token) => concat(vec![leaf(token), " ".into()]),
            None => Doc::Null,
        },
        doc::child_or_null(tree::field(node, "name")),
    ]);
    if attributes.is_empty() {
        return rest;
    }
    let id = f.group_id("type_parameter");
    group_with_id(
        id,
        vec![
            join(line(), attributes.into_iter().map(child)),
            indent_if_break(line(), id),
            rest,
        ],
    )
}

// ------------------------------------------------------------ attributes

/// `AttributeLists.Print` for a member or type: each list on its own line,
/// then a line break.
fn member_attributes(node: Node<'_>) -> Doc<'_> {
    let lists = named_of(node, "attribute_list");
    if lists.is_empty() {
        return Doc::Null;
    }
    concat(vec![join(hard_line(), lists.into_iter().map(child)), hard_line()])
}

/// `AttributeList`: `[A, B(1)]`, and the file's `[assembly: A]`.
fn attribute_list<'a>(node: Node<'a>, f: &mut Formatter<'_, '_, 'a>) -> Doc<'a> {
    let comments = comments(f);
    let attributes: Vec<Node<'a>> = items(node, &comments)
        .into_iter()
        .filter(|item| item.kind() == "attribute")
        .collect();
    let target = if node.kind() == "global_attribute" {
        // `assembly` or `module`, then `:`.
        let keyword = tree::children(node)
            .into_iter()
            .find(|child| !child.is_named() && matches!(child.kind(), "assembly" | "module"));
        match keyword {
            Some(keyword) => concat(vec![leaf(keyword), token_with(node, ":", " ".into())]),
            None => Doc::Null,
        }
    } else {
        match named_of(node, "attribute_target_specifier").first() {
            Some(&target) => concat(vec![child(target), " ".into()]),
            None => Doc::Null,
        }
    };
    let many = attributes.len() > 1;
    let trailing_comma = tree::children(node)
        .iter()
        .rev()
        .find(|child| !comments.is_comment(**child) && child.kind() != "]")
        .is_some_and(|child| child.kind() == ",");
    let list = separated(
        attributes.into_iter().map(child).collect(),
        line(),
        trailing_comma,
    );
    group(vec![
        "[".into(),
        target,
        if many {
            indent(vec![soft_line(), list])
        } else {
            list
        },
        if many { soft_line() } else { Doc::Null },
        "]".into(),
    ])
}

/// One attribute: its name, then its arguments in the same group.
fn attribute(node: Node<'_>) -> Doc<'_> {
    group(
        tree::named(node)
            .into_iter()
            .filter(|child| child.kind() != "comment")
            .map(child)
            .collect::<Vec<_>>(),
    )
}

/// An attribute's arguments: `(1, Name = 2)`.
fn attribute_arguments<'a>(node: Node<'a>, f: &mut Formatter<'_, '_, 'a>) -> Doc<'a> {
    let comments = comments(f);
    if let Some(body) = super::parts::block_commented_body(node, &comments, f.context().source(), false) {
        return concat(vec!["(".into(), body, ")".into()]);
    }
    let arguments = items(node, &comments);
    let single_collection = arguments.len() == 1
        && arguments[0].named_child_count() == 1
        && arguments[0]
            .named_child(0)
            .is_some_and(|value| value.kind() == "collection_expression");
    concat(vec![
        "(".into(),
        dangling(node),
        indent_if(
            !single_collection,
            vec![
                if single_collection {
                    Doc::Null
                } else {
                    soft_line()
                },
                separated(arguments.into_iter().map(child).collect(), line(), false),
            ],
        ),
        if single_collection {
            Doc::Null
        } else {
            soft_line()
        },
        ")".into(),
    ])
}

/// One attribute argument: a value, `Name = value` or `name: value`.
fn attribute_argument<'a>(node: Node<'a>, f: &mut Formatter<'_, '_, 'a>) -> Doc<'a> {
    let comments = comments(f);
    if let Some(doc) = super::parts::commented_named_argument(node, &comments) {
        return doc;
    }
    let parts = code_parts(node, &comments);
    match parts.as_slice() {
        [name, op, value] if op.kind() == ":" => {
            concat(vec![part(*name), part(*op), " ".into(), part(*value)])
        }
        _ => join(" ".into(), parts.into_iter().map(part)),
    }
}

/// The dangling comments inside an empty bracket pair.
fn dangling(node: Node<'_>) -> Doc<'_> {
    doc::format(move |f| write!(f, [dangling_comments(node).soft_block_indent()]))
}

// ------------------------------------------------------------ modifiers

/// `Modifiers.Print`: the modifiers as written, each followed by a space.
pub(super) fn modifiers(node: Node<'_>) -> Doc<'_> {
    let modifiers = named_of(node, "modifier");
    if modifiers.is_empty() {
        return Doc::Null;
    }
    group(vec![join(" ".into(), modifiers.into_iter().map(child)), " ".into()])
}

/// `Modifiers.PrintSorted`: the modifiers in .NET's default order (IDE0036),
/// unless a comment sits among them. Comments before the first stay first.
pub(super) fn sorted_modifiers<'a>(node: Node<'a>, comments: &Comments<'a>) -> Doc<'a> {
    let first_parameter = tree::field(node, "parameters").map_or(usize::MAX, |p| p.start_byte());
    let modifiers: Vec<_> = tree::named(node).into_iter()
        .take_while(|m| m.start_byte() < first_parameter)
        .filter(|m| m.kind() == "modifier")
        .collect();
    if modifiers.is_empty() {
        return Doc::Null;
    }
    let order = |modifier: &Node<'a>| modifier_order(modifier_text(*modifier));
    let can_reorder = !directive_before(modifiers[0], comments)
        && modifiers[1..].iter().all(|&modifier| comments.leading(modifier).next().is_none());
    let sorted_already = modifiers.windows(2).all(|pair| order(&pair[0]) <= order(&pair[1]));
    if modifiers.len() <= 1 || !can_reorder || sorted_already {
        return group(vec![
            join(" ".into(), modifiers.into_iter().map(child)),
            " ".into(),
        ]);
    }
    let first = modifiers[0];
    let mut sorted = modifiers.clone();
    sorted.sort_by_key(order);
    let docs = sorted.into_iter().map(|modifier| {
        if modifier == first {
            child_after(first, first.start_byte())
        } else {
            child(modifier)
        }
    });
    group(vec![leading(first), join(" ".into(), docs), " ".into()])
}

/// Find directive trivia immediately before a modifier. Tree-sitter puts a
/// conditional header and its first declaration in the same branch node.
fn directive_before(mut node: Node<'_>, comments: &Comments<'_>) -> bool {
    while let Some(parent) = node.parent() {
        if let Some(previous) = std::iter::successors(node.prev_sibling(), |n| n.prev_sibling())
            .find(|&n| !comments.is_comment(n))
        {
            return previous.kind().starts_with("preproc_")
                || previous.kind() == "#else"
                || parent.kind().starts_with("preproc_")
                    && tree::field(parent, "condition") == Some(previous);
        }
        node = parent;
    }
    false
}

fn modifier_text(modifier: Node<'_>) -> &'static str {
    modifier.child(0).unwrap_or(modifier).grammar_name()
}

/// The default order from IDE0036, as CSharpier's `Modifiers.DefaultOrder`.
fn modifier_order(keyword: &str) -> u32 {
    match keyword {
        "public" => 0,
        "private" => 1,
        "protected" => 2,
        "internal" => 3,
        "file" => 4,
        "static" => 5,
        "extern" => 6,
        "new" => 7,
        "virtual" => 8,
        "closed" => 9,
        "abstract" => 10,
        "sealed" => 11,
        "override" => 12,
        "readonly" => 13,
        "unsafe" => 14,
        "required" => 15,
        "volatile" => 16,
        "async" => 17,
        _ => u32::MAX,
    }
}

// ------------------------------------------------------------ members

/// `BaseMethodDeclaration`: methods, local functions, constructors, destructors, operators and
/// conversion operators.
fn method<'a>(node: Node<'a>, f: &mut Formatter<'_, '_, 'a>) -> Doc<'a> {
    let comments = comments(f);
    // `csharpier-ignore` after the attributes leaves the rest as written.
    let first = named_of(node, "modifier")
        .first()
        .copied()
        .or_else(|| tree::field(node, "returns").or_else(|| tree::field(node, "type")));
    if let Some(first) = first
        && !named_of(node, "attribute_list").is_empty()
        && comments.is_off(first, f.context().source())
    {
        let start = comments.start_with_leading(first, 0);
        return concat(vec![
            member_attributes(node),
            doc::format(move |f| {
                write!(f, [crate::source::as_written_range(node, start..node.end_byte()).raw()])
            }),
        ]);
    }
    let mut declaration = vec![sorted_modifiers(node, &comments)];
    let mut name_break = None;
    match node.kind() {
        "method_declaration" => {
            declaration.push(doc::child_or_null(tree::field(node, "returns")));
            // Keep CSharpier's width-100 layout, including overlong names.
            if f.context().options().line_width.value() < 100 {
                name_break = Some(declaration.len());
            }
            declaration.push(" ".into());
            declaration.extend(named_of(node, "explicit_interface_specifier").into_iter().map(child));
            declaration.push(doc::child_or_null(tree::field(node, "name")));
        }
        "local_function_statement" => {
            declaration.push(doc::child_or_null(tree::field(node, "type")));
            declaration.push(" ".into());
            declaration.push(doc::child_or_null(tree::field(node, "name")));
        }
        "destructor_declaration" => {
            declaration.push(token_with(node, "~", Doc::Null));
            declaration.push(doc::child_or_null(tree::field(node, "name")));
        }
        "constructor_declaration" => {
            declaration.push(doc::child_or_null(tree::field(node, "name")));
        }
        "conversion_operator_declaration" => {
            let ty = tree::field(node, "type");
            for token in code_parts(node, &comments).into_iter()
                .skip_while(|n| !matches!(n.kind(), "implicit" | "explicit"))
                .take_while(|n| Some(*n) != ty)
            {
                declaration.push(part(token));
                if token.kind() != "explicit_interface_specifier" {
                    declaration.push(" ".into());
                }
            }
            declaration.push(doc::child_or_null(ty));
        }
        _ => {
            // An operator.
            declaration.push(doc::child_or_null(tree::field(node, "type")));
            declaration.push(" ".into());
            declaration.extend(named_of(node, "explicit_interface_specifier").into_iter().map(child));
            declaration.push(token_with(node, "operator", " ".into()));
            declaration.push(token_with(node, "checked", " ".into()));
            if let Some(operator) = tree::field(node, "operator") {
                declaration.push(leaf(operator));
            }
        }
    }
    if let Some(type_parameters) = tree::field(node, "type_parameters") {
        declaration.push(child(type_parameters));
    }
    if let Some(parameters) = tree::field(node, "parameters") {
        declaration.push(child(parameters));
        declaration.push(if_break(Doc::Null, soft_line(), None));
    }
    // CSharpier's initializer starts with its line break; it goes before the
    // child here, so that the initializer's comments follow the break.
    for initializer in named_of(node, "constructor_initializer") {
        declaration.push(indent(hard_line()));
        declaration.push(child(initializer));
    }

    let declaration = if let Some(index) = name_break {
        let usual = group(declaration.clone());
        let continued = concat(vec![
            concat(declaration[..index].to_vec()),
            indent(concat([vec![hard_line()], declaration[index + 1..].to_vec()].concat())),
        ]);
        doc::conditional_group(vec![usual.clone(), usual.clone(), continued, usual])
    } else {
        group(declaration)
    };
    let mut docs = vec![member_attributes(node), declaration, constraint_clauses(node)];
    docs.push(doc::child_or_null(tree::field(node, "body")));
    docs.push(token_with(node, ";", Doc::Null));
    group(docs)
}

/// `: base(x)` or `: this(x)`, which the constructor puts on the next line.
fn constructor_initializer(node: Node<'_>) -> Doc<'_> {
    let keyword = token_of(node, "base").or_else(|| token_of(node, "this"));
    let arguments = named_of(node, "argument_list");
    group(vec![
        indent(token_with(node, ":", " ".into())),
        keyword.map_or(Doc::Null, leaf),
        indent(group(concat(arguments.into_iter().map(child).collect()))),
    ])
}

/// `BasePropertyDeclaration`: properties, indexers and events with
/// accessors.
fn property<'a>(node: Node<'a>, f: &mut Formatter<'_, '_, 'a>) -> Doc<'a> {
    let comments = comments(f);
    let value = tree::field(node, "value");
    let identifier = if node.kind() == "indexer_declaration" {
        concat(vec![
            token_with(node, "this", Doc::Null),
            doc::child_or_null(tree::field(node, "parameters")),
        ])
    } else {
        doc::child_or_null(tree::field(node, "name"))
    };
    let contents = match (tree::field(node, "accessors"), value) {
        (Some(accessors), _) => child(accessors),
        (None, Some(arrow)) if arrow.kind() == "arrow_expression_clause" => child(arrow),
        _ => Doc::Null,
    };
    let initializer = match value {
        Some(value) if value.kind() != "arrow_expression_clause" => {
            equals_value(node, value, &comments)
        }
        _ => Doc::Null,
    };
    group(vec![
        member_attributes(node),
        sorted_modifiers(node, &comments),
        token_with(node, "event", " ".into()),
        doc::child_or_null(tree::field(node, "type")),
        " ".into(),
        concat(named_of(node, "explicit_interface_specifier").into_iter().map(child).collect()),
        identifier,
        contents,
        initializer,
        token_with(node, ";", Doc::Null),
    ])
}

/// The space or line between the accessors of a property: a line when any
/// accessor has a body, modifiers or attributes.
fn accessor_separator<'a>(list: Node<'a>) -> Doc<'a> {
    let full = named_of(list, "accessor_declaration").into_iter().any(|accessor| {
        tree::field(accessor, "body").is_some()
            || !named_of(accessor, "modifier").is_empty()
            || !named_of(accessor, "attribute_list").is_empty()
    });
    if full { line() } else { " ".into() }
}

/// `BasePropertyDeclaration.Contents` for accessors: ` { get; set; }`, or one
/// accessor to a line.
fn accessor_list<'a>(node: Node<'a>, f: &mut Formatter<'_, '_, 'a>) -> Doc<'a> {
    let comments = comments(f);
    let separator = accessor_separator(node);
    let accessors = items(node, &comments).into_iter().map(|accessor| {
        let attributes = named_of(accessor, "attribute_list");
        let has_arguments = attributes.first().is_some_and(|list| {
            named_of(*list, "attribute").first().is_some_and(|attribute| {
                named_of(*attribute, "attribute_argument_list")
                    .first()
                    .is_some_and(|arguments| !items(*arguments, &comments).is_empty())
            })
        });
        let hard =
            attributes.len() > 1 || tree::field(accessor, "body").is_some() || has_arguments;
        concat(vec![
            if hard { hard_line() } else { separator.clone() },
            child(accessor),
        ])
    });
    group(vec![
        separator.clone(),
        "{".into(),
        same_line_comments(node),
        indent(concat(accessors.collect())),
        separator,
        "}".into(),
    ])
}

/// `BasePropertyDeclaration.PrintAccessorDeclarationSyntax`, without the
/// separator before it, which the accessor list writes.
fn accessor<'a>(node: Node<'a>, f: &mut Formatter<'_, '_, 'a>) -> Doc<'a> {
    let comments = comments(f);
    let attributes = named_of(node, "attribute_list");
    let keyword = tree::field(node, "name");
    concat(vec![
        if attributes.is_empty() {
            Doc::Null
        } else {
            concat(vec![join(line(), attributes.into_iter().map(child)), line()])
        },
        sorted_modifiers(node, &comments),
        keyword.map_or(Doc::Null, leaf),
        doc::child_or_null(tree::field(node, "body")),
        token_with(node, ";", Doc::Null),
    ])
}

/// `ArrowExpressionClause`: ` => value`, the value on the next line when it
/// does not fit.
fn arrow_expression_clause<'a>(node: Node<'a>, f: &mut Formatter<'_, '_, 'a>) -> Doc<'a> {
    let comments = comments(f);
    let value = after_token(node, "=>", &comments);
    if let Some(arrow) = token_of(node, "=>")
        && comments.trailing(arrow).next().is_some()
    {
        return concat(vec![
            " ".into(),
            leaf(arrow),
            trailing(arrow),
            indent(vec![line(), value.map_or(Doc::Null, part)]),
        ]);
    }
    if value.is_some_and(keeps_raw_string_after_operator) {
        return concat(vec![
            " ".into(),
            token_with(node, "=>", " ".into()),
            value.map_or(Doc::Null, part),
        ]);
    }
    group(indent(vec![
        " ".into(),
        token_with(node, "=>", line()),
        value.map_or(Doc::Null, part),
    ]))
}

/// `BaseFieldDeclaration`: fields and events without accessors.
fn field<'a>(node: Node<'a>, f: &mut Formatter<'_, '_, 'a>) -> Doc<'a> {
    let comments = comments(f);
    concat(vec![
        member_attributes(node),
        sorted_modifiers(node, &comments),
        token_with(node, "event", " ".into()),
        concat(named_of(node, "variable_declaration").into_iter().map(child).collect()),
        token_with(node, ";", Doc::Null),
    ])
}

/// `VariableDeclaration`: `int a = 1` or `int a, b`.
fn variable_declaration<'a>(node: Node<'a>, f: &mut Formatter<'_, '_, 'a>) -> Doc<'a> {
    let comments = comments(f);
    let declarators = named_of(node, "variable_declarator");
    let type_ = doc::child_or_null(tree::field(node, "type"));
    if declarators.len() != 1 {
        let in_for = node.parent().is_some_and(|parent| parent.kind() == "for_statement");
        return concat(vec![
            type_,
            " ".into(),
            indent(separated(
                declarators.into_iter().map(child).collect(),
                if in_for { line() } else { hard_line() },
                false,
            )),
        ]);
    }
    let variable = declarators[0];
    let left = concat(vec![
        type_,
        " ".into(),
        leading(variable),
        doc::child_or_null(declarator_name(variable)),
        concat(named_of(variable, "bracketed_argument_list").into_iter().map(child).collect()),
    ]);
    let value = after_token(variable, "=", &comments);
    let doc = match value {
        None => group(left),
        Some(value) => {
            let operator = token_with(variable, "=", Doc::Null);
            let usual = right_hand_side(
                f,
                concat(vec![left.clone(), " ".into()]),
                operator.clone(),
                value,
                &comments,
            );
            if node.parent().is_some_and(|parent| parent.kind() == "field_declaration")
                && value.kind() == "implicit_object_creation_expression"
                && named_of(value, "initializer_expression").is_empty()
                && tree::of_kind(value, "argument_list").is_some_and(|args| items(args, &comments).is_empty())
            {
                // Try the ordinary assignment layouts before breaking ahead
                // of `=`. A field name may fit without the operator beside it.
                let continued = right_hand_side(f, Doc::Null, operator, value, &comments);
                doc::conditional_group(vec![
                    usual.clone(),
                    usual.clone(),
                    concat(vec![left, indent(vec![hard_line(), continued])]),
                    usual,
                ])
            } else {
                usual
            }
        }
    };
    concat(vec![doc, trailing(variable)])
}

/// The name of a variable declarator, or the `(a, b)` it deconstructs into.
fn declarator_name(declarator: Node<'_>) -> Option<Node<'_>> {
    tree::field(declarator, "name").or_else(|| tree::of_kind(declarator, "tuple_pattern"))
}

/// `VariableDeclarator`, one of several in a declaration.
fn variable_declarator<'a>(node: Node<'a>, f: &mut Formatter<'_, '_, 'a>) -> Doc<'a> {
    let comments = comments(f);
    let value = after_token(node, "=", &comments);
    concat(vec![
        doc::child_or_null(declarator_name(node)),
        concat(named_of(node, "bracketed_argument_list").into_iter().map(child).collect()),
        value.map_or(Doc::Null, |value| equals_value(node, value, &comments)),
    ])
}

/// `DelegateDeclaration`.
fn delegate<'a>(node: Node<'a>, f: &mut Formatter<'_, '_, 'a>) -> Doc<'a> {
    let comments = comments(f);
    concat(vec![
        member_attributes(node),
        sorted_modifiers(node, &comments),
        token_with(node, "delegate", " ".into()),
        doc::child_or_null(tree::field(node, "type")),
        " ".into(),
        doc::child_or_null(tree::field(node, "name")),
        doc::child_or_null(tree::field(node, "type_parameters")),
        doc::child_or_null(tree::field(node, "parameters")),
        constraint_clauses(node),
        token_with(node, ";", Doc::Null),
    ])
}

/// `EnumMemberDeclaration`; the comma after it is the member list's.
fn enum_member<'a>(node: Node<'a>, f: &mut Formatter<'_, '_, 'a>) -> Doc<'a> {
    let comments = comments(f);
    let value = tree::field(node, "value");
    concat(vec![
        member_attributes(node),
        modifiers(node),
        doc::child_or_null(tree::field(node, "name")),
        value.map_or(Doc::Null, |value| equals_value(node, value, &comments)),
    ])
}

/// `ExplicitInterfaceSpecifier`: `IFoo.`.
fn explicit_interface_specifier<'a>(node: Node<'a>, f: &mut Formatter<'_, '_, 'a>) -> Doc<'a> {
    let comments = comments(f);
    concat(vec![
        concat(items(node, &comments).into_iter().map(child).collect()),
        token_with(node, ".", Doc::Null),
    ])
}

// ------------------------------------------------------------ parameters

/// `ParameterList`: `(int a, int b)`, or `[int i]` for an indexer, one
/// parameter to a line when they do not fit.
fn parameter_list<'a>(node: Node<'a>, f: &mut Formatter<'_, '_, 'a>) -> Doc<'a> {
    let comments = comments(f);
    let (open, close) = if node.kind() == "bracketed_parameter_list" {
        ("[", "]")
    } else {
        ("(", ")")
    };
    let (parameters, trailing_comma) = list_items(node, &comments);
    let parameters = parameters
        .into_iter()
        .map(|parts| match parts.as_slice() {
            [single] => child(*single),
            // `params int[] values`, whose parts the grammar leaves loose.
            _ => join(
                " ".into(),
                parts.into_iter().map(|part| if part.is_named() { child(part) } else { leaf(part) }),
            ),
        })
        .collect();
    crate::shared::argument_list(node, open, close, parameters, trailing_comma)
}

/// `Parameter`: `[Attr] ref int value = 1`.
fn parameter<'a>(node: Node<'a>, f: &mut Formatter<'_, '_, 'a>) -> Doc<'a> {
    let comments = comments(f);
    let attributes = named_of(node, "attribute_list");
    let mut docs = Vec::new();
    let has_attributes = !attributes.is_empty();
    if has_attributes {
        let count = attributes.len();
        docs.push(join(line(), attributes.into_iter().map(child)));
        if count < 2 && comments.leading(node).next().is_some() {
            docs.push(" ".into());
        } else {
            docs.push(indent(line()));
        }
    }
    docs.push(modifiers(node));
    let name = tree::field(node, "name");
    if let Some(type_) = tree::field(node, "type") {
        docs.push(child(type_));
        if name.is_some() {
            docs.push(" ".into());
        }
    }
    docs.push(doc::child_or_null(name));
    if let Some(value) = after_token(node, "=", &comments) {
        docs.push(equals_value(node, value, &comments));
    }
    if has_attributes {
        // In CSharpier a comment before the parameter belongs to its first
        // attribute and breaks the parameter's group.
        if comments.leading(node).next().is_some() {
            doc::expanded_group(docs)
        } else {
            group(docs)
        }
    } else {
        concat(docs)
    }
}

// ------------------------------------------------------------ values

/// `EqualsValueClause`: ` = value` after a property, enum member, parameter
/// or one of several variables, OWNER being the node that holds the `=`.
fn equals_value<'a>(owner: Node<'a>, value: Node<'a>, comments: &Comments<'a>) -> Doc<'a> {
    let _ = comments;
    let kind = value.kind();
    let separator = if keeps_raw_string_after_operator(value) {
        Separator::Space
    } else if owner.kind() == "property_declaration" && kind != "anonymous_object_creation_expression"
    {
        Separator::Line
    } else if kind == "query_expression" {
        Separator::None
    } else if matches!(
        kind,
        "anonymous_object_creation_expression"
            | "anonymous_method_expression"
            | "conditional_expression"
            | "object_creation_expression"
            | "initializer_expression"
            | "invocation_expression"
            | "switch_expression"
    ) || is_parenthesized_lambda(value)
    {
        Separator::Space
    } else {
        Separator::Line
    };
    let result = group(vec![
        " ".into(),
        token_with(owner, "=", separator.doc()),
        part(value),
    ]);
    if separator == Separator::Line && kind != "collection_expression" {
        indent(result)
    } else {
        result
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Separator {
    None,
    Space,
    Line,
}

impl Separator {
    fn doc<'a>(self) -> Doc<'a> {
        match self {
            Separator::None => Doc::Null,
            Separator::Space => " ".into(),
            Separator::Line => line(),
        }
    }
}

pub(super) fn is_parenthesized_lambda(node: Node<'_>) -> bool {
    node.kind() == "lambda_expression"
        && (has_token(node, ")")
            || tree::field(node, "parameters").is_some_and(|p| p.kind() == "parameter_list"))
}

/// A multiline interpolation keeps its source layout and can start on a new
/// line after an arrow or property assignment. Other raw strings stay beside it.
pub(super) fn keeps_raw_string_after_operator(node: Node<'_>) -> bool {
    is_multi_line_raw_string(node)
        && !tree::all_of_kind(node, "interpolation")
            .iter()
            .any(|hole| hole.start_position().row != hole.end_position().row)
}

/// Whether NODE opens with a multiline raw string delimiter.
pub fn is_multi_line_raw_string(node: Node<'_>) -> bool {
    let multi_line = node.start_position().row != node.end_position().row;
    match node.kind() {
        "raw_string_literal" => multi_line,
        "interpolated_string_expression" => {
            // A raw string opens with three quotes or more, after the `$`s.
            multi_line
                && tree::children(node).get(1).is_some_and(|quote| {
                    quote.kind() == "interpolation_quote" && quote.byte_range().len() >= 3
                })
        }
        _ => false,
    }
}

/// CSharpier's `RightHandSide.Print`, for a declaration's `= value`: the
/// layout depends on the kind of value.
pub(super) fn right_hand_side<'a>(
    f: &mut Formatter<'_, '_, 'a>,
    left: Doc<'a>,
    operator: Doc<'a>,
    right: Node<'a>,
    comments: &Comments<'a>,
) -> Doc<'a> {
    match right_hand_layout(right, comments) {
        Layout::Chain | Layout::ChainTail => {
            let tail = vec![line(), part(right)];
            concat(vec![group(left), operator, indent_if(right.kind() != "assignment_expression", tail)])
        }
        Layout::BreakBeforeCoalesce => {
            let id = f.group_id("coalesce");
            let (first, rest) = super::expressions::binary_parts(right, comments)
                .expect("a coalesce expression has two operands");
            group(vec![
                group(left), operator,
                group_with_id(id, indent(line())),
                group(vec![indent_if_break(first, id), indent(rest)]),
            ])
        }
        Layout::BasicConcatWithoutLine => concat(vec![left, operator, part(right)]),
        Layout::BasicConcatWithSpace => concat(vec![left, operator, " ".into(), part(right)]),
        Layout::BreakAfterOperator => group(vec![
            group(left),
            operator,
            group(indent(vec![line(), part(right)])),
        ]),
        Layout::Fluid => {
            let id = f.group_id("fluid");
            group(vec![
                group(left),
                operator,
                group_with_id(id, indent(line())),
                indent_if_break(part(right), id),
            ])
        }
    }
}

enum Layout {
    Chain,
    ChainTail,
    BreakBeforeCoalesce,
    BasicConcatWithoutLine,
    BasicConcatWithSpace,
    BreakAfterOperator,
    Fluid,
}

/// `RightHandSide.DetermineLayout`, for the layouts a declaration can take.
fn right_hand_layout(right: Node<'_>, comments: &Comments<'_>) -> Layout {
    if comments.leading(right).next().is_some() {
        return Layout::BreakAfterOperator;
    }
    let kind = right.kind();
    let assignment = right.parent().filter(|parent| parent.kind() == "assignment_expression");
    if let Some(parent) = assignment.and_then(|node| node.parent())
        && matches!(parent.kind(), "assignment_expression" | "variable_declarator")
        && (kind == "assignment_expression"
            || parent.kind() != "variable_declarator"
                && parent.parent().is_none_or(|n| !matches!(n.kind(),
                    "expression_statement" | "arrow_expression_clause")))
    {
        return if kind == "assignment_expression" { Layout::Chain } else { Layout::ChainTail };
    }
    if kind == "assignment_expression"
        && tree::field(right, "right").is_some_and(|v| v.kind() == "assignment_expression")
    {
        return Layout::BreakAfterOperator;
    }
    if super::expressions::simple_coalesce(right) && super::expressions::can_flatten(right, comments) {
        return Layout::BreakBeforeCoalesce;
    }
    if kind == "object_creation_expression"
        && tree::field(right, "type").is_some_and(|type_| type_.kind() == "generic_name")
        && tree::field(right, "arguments").is_none_or(|arguments| items(arguments, comments).is_empty())
        && tree::field(right, "initializer").is_none()
    {
        return Layout::BreakAfterOperator;
    }
    if right.kind() == "collection_expression" {
        return Layout::BasicConcatWithoutLine;
    }
    if is_multi_line_raw_string(right) {
        return Layout::BasicConcatWithSpace;
    }
    if kind == "initializer_expression" {
        return Layout::BasicConcatWithoutLine;
    }
    let conditional_breaks = kind == "conditional_expression" && {
        let condition = tree::field(right, "condition").map(|node| node.kind());
        let when_true = tree::field(right, "consequence").map(|node| node.kind());
        let when_false = tree::field(right, "alternative").map(|node| node.kind());
        matches!(condition, Some("binary_expression" | "parenthesized_expression"))
            || (when_false == Some("conditional_expression")
                && when_true != Some("conditional_expression"))
    };
    let cast_to_generic = kind == "cast_expression"
        && tree::field(right, "type").is_some_and(|type_| type_.kind() == "generic_name");
    let stackalloc_without_initializer =
        kind == "stackalloc_expression" && named_of(right, "initializer_expression").is_empty();
    if matches!(
        kind,
        "binary_expression"
            | "as_expression"
            | "is_expression"
            | "interpolated_string_expression"
            | "is_pattern_expression"
            | "integer_literal"
            | "real_literal"
            | "string_literal"
            | "verbatim_string_literal"
            | "raw_string_literal"
            | "character_literal"
            | "boolean_literal"
            | "null_literal"
            | "query_expression"
    ) || conditional_breaks
        || cast_to_generic
        || stackalloc_without_initializer
    {
        return Layout::BreakAfterOperator;
    }
    Layout::Fluid
}
