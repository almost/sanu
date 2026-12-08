//! C, laid out by the shared engine in `code`. Strings and characters stay whole,
//! and the preprocessor rules in `code::preprocessor` keep every directive whole
//! and alone on its lines and the arguments of a call that may be a macro as
//! written. Argument, parameter and initialiser lists wrap at their commas, and
//! long expressions after their operators. Code in every `#if` branch is read as
//! code, so where the grammar cannot read a branch the file shows as written.

use super::code::{Code, Rules, declarations, no_meaningful_space, not_pinned, preprocessor};
use crate::source::Kind;

pub static C: Code = Code {
    rules: Rules {
        name: "C",
        grammar: || tree_sitter_c::LANGUAGE.into(),
        formatter: super::code::Formatter::Own,
        lays_out: true,
        comments: &["comment"],
        protected: &[
            ("string_literal", Kind::String),
            ("char_literal", Kind::String),
            ("system_lib_string", Kind::String),
        ],
        spans: preprocessor::spans,
        lists: &[
            "argument_list",
            "parameter_list",
            "initializer_list",
            "enumerator_list",
        ],
        binary: &["binary_expression"],
        assignments: &["init_declarator", "assignment_expression"],
        // A field taken from a call is rare in C, and its grammar has no `object`.
        chains: &[],
        chain_signs: &[],
        chain_objects: &[],
        chain_suffixes: &[],
        angle_brackets: &[],
        newline_ends_statements: false,
        newline_free_inside: &[],
        meaningful_space: no_meaningful_space,
        pinned: not_pinned,
        unbroken: &[],
        protected_spaces: false,
        routines: &["function_definition"],
        statements: &[
            "declaration",
            "type_definition",
            "struct_specifier",
            "union_specifier",
            "enum_specifier",
            "preproc_include",
            "preproc_def",
            "preproc_function_def",
            "expression_statement",
            "return_statement",
            "if_statement",
            "for_statement",
            "while_statement",
            "do_statement",
            "switch_statement",
            "case_statement",
            "break_statement",
            "continue_statement",
            "goto_statement",
            "labeled_statement",
        ],
        bodies: &[],
        scopes: &[],
        declared: declarations::c_function,
        same_tree: false,
        continuation: "    ",
        check: preprocessor::check,
    },
};
