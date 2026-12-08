use biome_js_parser::{JsParserOptions, parse};
use biome_languages::javascript::JsFileSource;
use sanu::diff::diff;
use sanu::language::{Language, Problem};
use sanu::layout::lay_out;

#[test]
fn javascript_modules_commonjs_and_jsx_format() {
    for (language, text) in [
        (
            Language::JavaScript,
            "import {x} from 'pkg';\nexport const value = x + 1;\n",
        ),
        (
            Language::JavaScriptScript,
            "const fs = require('fs');\nmodule.exports = fs;\n",
        ),
        (Language::JavaScriptScript, "with (object) { value = 1; }\n"),
        (
            Language::JavaScript,
            "export const view = <div>Hello</div>;\n",
        ),
        (Language::Jsx, "export const view = <div>Hello</div>;\n"),
        (Language::JavaScriptModule, "export const value = 1;\n"),
    ] {
        let result = lay_out(text, language, 40);
        assert!(
            result.as_written.is_none(),
            "{language:?}: {:?}",
            result.as_written
        );
    }
}

#[test]
fn script_and_module_parse_modes_differ() {
    let text = "with (object) { value = 1; }\n";
    assert!(!parse(text, JsFileSource::js_script(), JsParserOptions::default()).has_errors());
    assert!(parse(text, JsFileSource::js_module(), JsParserOptions::default()).has_errors());
    let jsx = "const view = <div>Hello</div>;\n";
    assert!(!parse(jsx, JsFileSource::jsx(), JsParserOptions::default()).has_errors());
    assert!(parse(jsx, JsFileSource::js_module(), JsParserOptions::default()).has_errors());
    assert!(
        lay_out(text, Language::JavaScriptScript, 40)
            .as_written
            .is_none()
    );
    assert_eq!(
        lay_out(text, Language::JavaScriptModule, 40)
            .as_written
            .unwrap()
            .problem,
        Problem::Syntax
    );
    assert!(lay_out(jsx, Language::JavaScript, 40).as_written.is_none());
    assert!(lay_out(jsx, Language::Jsx, 40).as_written.is_none());
    assert_eq!(
        lay_out(jsx, Language::JavaScriptModule, 40)
            .as_written
            .unwrap()
            .problem,
        Problem::Syntax
    );
}

#[test]
fn layout_only_changes_fold() {
    let changed = diff(
        "const x={a:1,b:2};\n",
        "const x = { a: 1, b: 2 };\n",
        Some(Language::JavaScript),
        40,
    );
    assert!(changed.formatting_only, "{changed:?}");
}

#[test]
fn broken_syntax_is_shown_as_written() {
    let result = lay_out("const x = ;\n", Language::JavaScript, 40);
    assert_eq!(result.as_written.unwrap().problem, Problem::Syntax);
}

#[test]
fn a_moved_javascript_function_is_marked() {
    let first = "function first(input) {\n  const result = input + 1;\n  console.log(result);\n  return result;\n}\n";
    let second = "function second(value) {\n  const output = value * 2;\n  console.log(output);\n  return output;\n}\n";
    let third = "function third(item) {\n  const answer = item - 3;\n  console.log(answer);\n  return answer;\n}\n";
    let old = format!("{first}\n{second}\n{third}");
    let new = format!("{second}\n{third}\n{first}");
    let result = diff(&old, &new, Some(Language::JavaScript), 80);
    assert!(
        result
            .rows
            .iter()
            .any(|row| row.old.as_ref().is_some_and(|cell| cell.moved.is_some()))
    );
    assert!(
        result
            .rows
            .iter()
            .any(|row| row.new.as_ref().is_some_and(|cell| cell.moved.is_some()))
    );
}
