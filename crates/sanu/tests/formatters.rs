//! The Ruff (Python) and Biome (TypeScript and TSX) formatters, called straight
//! from their crates, with the options that make a layout depend on width alone.

use biome_formatter::{Expand, LineWidth as BiomeWidth};
use biome_js_formatter::{context::JsFormatOptions, format_node};
use biome_js_parser::{JsParserOptions, parse};
use biome_languages::javascript::JsFileSource;
use ruff_formatter::LineWidth as RuffWidth;
use ruff_python_ast::PySourceType;
use ruff_python_formatter::{MagicTrailingComma, PyFormatOptions, format_module_source};

const PYTHON: &str = "\
def total(prices, tax_rate=0.2, discount=None):
    result = compute(first_argument, second_argument, third_argument, fourth_argument,)
    return result
";

const TSX: &str = "\
export function List(props: { items: string[]; onPick: (item: string) => void }) {
  const picked = props.items.filter((item) => item.length > 3).map((item) => item.toUpperCase());
  return <ul>{picked.map((item) => <li key={item} onClick={() => props.onPick(item)}>{item}</li>)}</ul>;
}
";

fn python(width: u16) -> String {
    let options = PyFormatOptions::from_source_type(PySourceType::Python)
        .with_magic_trailing_comma(MagicTrailingComma::Ignore)
        .with_line_width(RuffWidth::try_from(width).unwrap());
    format_module_source(PYTHON, options).unwrap().into_code()
}

fn tsx(width: u16) -> String {
    let source_type = JsFileSource::tsx();
    let parsed = parse(TSX, source_type, JsParserOptions::default());
    assert!(!parsed.has_errors());
    let options = JsFormatOptions::new(source_type)
        .with_expand(Expand::Never)
        .with_line_width(BiomeWidth::try_from(width).unwrap());
    format_node(options, &parsed.syntax(), Vec::new())
        .unwrap()
        .print()
        .unwrap()
        .into_code()
}

#[test]
fn python_at_width_320_is_one_line_per_statement() {
    assert_eq!(
        python(320),
        "\
def total(prices, tax_rate=0.2, discount=None):
    result = compute(first_argument, second_argument, third_argument, fourth_argument)
    return result
"
    );
}

#[test]
fn python_at_width_40_breaks_every_list() {
    assert_eq!(
        python(40),
        "\
def total(
    prices, tax_rate=0.2, discount=None
):
    result = compute(
        first_argument,
        second_argument,
        third_argument,
        fourth_argument,
    )
    return result
"
    );
}

#[test]
fn tsx_at_width_320_is_one_line_per_statement() {
    assert_eq!(
        tsx(320),
        "\
export function List(props: { items: string[]; onPick: (item: string) => void }) {
\tconst picked = props.items.filter((item) => item.length > 3).map((item) => item.toUpperCase());
\treturn (
\t\t<ul>
\t\t\t{picked.map((item) => (
\t\t\t\t<li key={item} onClick={() => props.onPick(item)}>
\t\t\t\t\t{item}
\t\t\t\t</li>
\t\t\t))}
\t\t</ul>
\t);
}
"
    );
}

#[test]
fn tsx_at_width_40_breaks_what_does_not_fit() {
    assert_eq!(
        tsx(40),
        "\
export function List(props: {
\titems: string[];
\tonPick: (item: string) => void;
}) {
\tconst picked = props.items
\t\t.filter((item) => item.length > 3)
\t\t.map((item) => item.toUpperCase());
\treturn (
\t\t<ul>
\t\t\t{picked.map((item) => (
\t\t\t\t<li
\t\t\t\t\tkey={item}
\t\t\t\t\tonClick={() =>
\t\t\t\t\t\tprops.onPick(item)
\t\t\t\t\t}
\t\t\t\t>
\t\t\t\t\t{item}
\t\t\t\t</li>
\t\t\t))}
\t\t</ul>
\t);
}
"
    );
}
