//! C++, laid out by the shared engine in `code`. Strings, raw strings and
//! characters stay whole, and the preprocessor rules C shares in
//! `code::preprocessor` keep every directive whole and alone on its lines and the
//! arguments of a call that may be a macro as written. Argument, parameter,
//! template and initialiser lists wrap at their commas, long expressions after
//! their operators and call chains before their `.` or `->`. The `<` and `>` of a
//! template are brackets, and no line breaks between two of them, so `>>` that
//! closes two templates stays as written. A space between two `>` counts as an
//! edit, as the grammar can read `a<b>>c` as a template where the compiler reads
//! a shift.

use super::code::{
    Code, Rules,
    declarations::{self, Named},
    not_pinned, preprocessor,
};
use crate::declarations::Kind as Declares;
use crate::source::{Kind, Source};
use difftastic_matching::tree_sitter::Node;

pub static CPP: Code = Code {
    rules: Rules {
        name: "C++",
        grammar: || tree_sitter_cpp::LANGUAGE.into(),
        formatter: super::code::Formatter::Own,
        lays_out: true,
        comments: &["comment"],
        protected: &[
            ("string_literal", Kind::String),
            ("raw_string_literal", Kind::String),
            ("char_literal", Kind::String),
            ("system_lib_string", Kind::String),
        ],
        spans: preprocessor::spans,
        lists: &[
            "argument_list",
            "parameter_list",
            "initializer_list",
            "enumerator_list",
            "template_argument_list",
            "template_parameter_list",
            "field_initializer_list",
            "base_class_clause",
            "lambda_capture_specifier",
            "subscript_argument_list",
        ],
        binary: &["binary_expression"],
        assignments: &["init_declarator", "assignment_expression"],
        chains: &["field_expression"],
        chain_signs: &[".", "->"],
        chain_objects: &["call_expression"],
        chain_suffixes: &[],
        angle_brackets: &["template_argument_list", "template_parameter_list"],
        newline_ends_statements: false,
        newline_free_inside: &[],
        meaningful_space: closes_two,
        pinned: not_pinned,
        unbroken: &[],
        protected_spaces: false,
        routines: &[
            "function_definition",
            "class_specifier",
            "struct_specifier",
            "union_specifier",
            "namespace_definition",
        ],
        statements: &[
            "declaration",
            "field_declaration",
            "type_definition",
            "alias_declaration",
            "enum_specifier",
            "using_declaration",
            "preproc_include",
            "preproc_def",
            "preproc_function_def",
            "expression_statement",
            "return_statement",
            "if_statement",
            "for_statement",
            "for_range_loop",
            "while_statement",
            "do_statement",
            "switch_statement",
            "case_statement",
            "break_statement",
            "continue_statement",
            "goto_statement",
            "labeled_statement",
            "try_statement",
            "throw_statement",
        ],
        bodies: &[],
        scopes: &[
            ("class_specifier", Declares::Class),
            ("struct_specifier", Declares::Class),
            ("union_specifier", Declares::Class),
            ("namespace_definition", Declares::Module),
        ],
        declared,
        same_tree: false,
        continuation: "    ",
        check: preprocessor::check,
    },
};

/// Whether this token is a `>` straight after another, where `>>` and `> >`
/// can be different code.
fn closes_two(source: &Source, token: usize) -> bool {
    token > 0 && source.token_text(token) == ">" && source.token_text(token - 1) == ">"
}

/// A function by the name in its declarator, a class or namespace by its `name`.
fn declared(node: Node<'_>, text: &str, kind: Declares) -> Option<Named> {
    match node.kind() {
        "function_definition" => declarations::c_function(node, text, kind),
        _ => declarations::by_name(node, text, kind),
    }
}
