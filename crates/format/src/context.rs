use ruff_formatter::prelude::*;
use ruff_formatter::{FormatResult, IndentStyle, SimpleFormatOptions, SourceCode, write};
use tree_sitter::Node;

use crate::comments::{CommentSpec, Comments, leading_comments, trailing_comments};
use crate::source::as_written;

/// What a language module gives the framework.
pub struct Spec {
    /// The language's name, for messages.
    pub name: &'static str,
    /// The Tree-sitter grammar that reads it.
    pub grammar: fn() -> tree_sitter::Language,
    pub indent_style: IndentStyle,
    /// Spaces per level of indent.
    pub indent_width: u8,
    /// Writes one node. [`node`] calls it for every node, inside the comment
    /// handling, so a rule writes only the node's own tokens.
    pub rules: Rule,
    /// Whether the inside of a node of this kind must stay as written, even
    /// across lines: strings, comments and the like. Re-indenting never moves
    /// a line that starts inside one of these.
    pub keep_inside: fn(&str) -> bool,
    /// The language's comments: their kinds, placement and off switches.
    pub comments: CommentSpec,
    /// Whether the whole file stays exactly as it is, as CSharpier leaves a
    /// file alone when it says it is generated.
    pub leave_alone: fn(&str) -> bool,
}

/// A language's rules: writes NODE into the formatter.
pub type Rule =
    for<'buf, 'state, 'a> fn(Node<'a>, &mut Formatter<'buf, 'state, 'a>) -> FormatResult<()>;

/// What every rule can reach while it writes: the source, the options, the
/// language and the comments.
pub struct Context<'a> {
    spec: &'static Spec,
    source: &'a str,
    options: SimpleFormatOptions,
    comments: Comments<'a>,
}

/// The formatter that rules write into.
pub type Formatter<'buf, 'state, 'a> =
    ruff_formatter::formatter::Formatter<'buf, 'state, Context<'a>>;

impl<'a> Context<'a> {
    pub fn new(
        spec: &'static Spec,
        source: &'a str,
        options: SimpleFormatOptions,
        comments: Comments<'a>,
    ) -> Self {
        Context {
            spec,
            source,
            options,
            comments,
        }
    }

    pub fn spec(&self) -> &'static Spec {
        self.spec
    }

    /// The whole source, with `\n` line endings.
    pub fn source(&self) -> &'a str {
        self.source
    }

    /// The source text of NODE.
    pub fn text(&self, node: Node<'_>) -> &'a str {
        &self.source[node.byte_range()]
    }

    pub fn comments(&self) -> &Comments<'a> {
        &self.comments
    }
}

impl ruff_formatter::FormatContext for Context<'_> {
    type Options = SimpleFormatOptions;

    fn options(&self) -> &SimpleFormatOptions {
        &self.options
    }

    fn source_code(&self) -> SourceCode<'_> {
        SourceCode::new(self.source)
    }
}

/// Formats NODE through the language's rules, with its leading comments
/// before it and its trailing comments after it. Rules call this for every
/// child they format, never the rule itself, so that no comment is lost. A
/// node that a leading comment turns formatting off for (see
/// [`crate::comments::Off::node`]) prints as written.
pub fn node(node: Node<'_>) -> FormatNode<'_> {
    FormatNode { node, after: 0 }
}

#[derive(Clone, Copy)]
pub struct FormatNode<'a> {
    node: Node<'a>,
    after: usize,
}

impl FormatNode<'_> {
    /// Leaves out the leading comments that start before OFFSET, which
    /// something else has written, such as an off region that ends there.
    pub fn after(mut self, offset: usize) -> Self {
        self.after = offset;
        self
    }
}

impl<'a> Format<Context<'a>> for FormatNode<'a> {
    fn fmt(&self, f: &mut Formatter<'_, '_, 'a>) -> FormatResult<()> {
        write!(f, [leading_comments(self.node).after(self.after)])?;
        format_contents(self.node, f)?;
        write!(f, [trailing_comments(self.node)])
    }
}

/// The node's own rule, for a list that writes its children's surrounding
/// comments beside their original delimiters.
pub(crate) fn format_contents<'a>(node: Node<'a>, f: &mut Formatter<'_, '_, 'a>) -> FormatResult<()> {
    let context = f.context();
    if context.comments.is_off(node, context.source) {
        write!(f, [as_written(node).raw()])
    } else {
        (context.spec.rules)(node, f)
    }
}
