//! Check the reference and edge fixtures at the three comparison widths.
//! `differences/csharp.md` records the width-100 exceptions and parse refusals.

#![cfg(feature = "csharp")]

use sanu_format::{Language, check::same_meaning};
use std::{
    fs,
    path::{Path, PathBuf},
};
fn fixtures(set: &str, ext: &str) -> Vec<(PathBuf, PathBuf)> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/csharp")
        .join(set);
    let mut pairs = Vec::new();
    for entry in fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_str().unwrap();
        let Some(stem) = name.strip_suffix(ext) else {
            continue;
        };
        if stem.ends_with(".expected") || stem.ends_with(".actual") || stem.ends_with("_Tabs") {
            continue;
        }
        let expected = path.with_file_name(format!("{stem}.expected{ext}"));
        pairs.push((
            path.clone(),
            if expected.exists() { expected } else { path },
        ));
    }
    pairs.sort();
    assert!(!pairs.is_empty());
    pairs
}
// These are known parser gaps, except syntax_error, which CSharpier also
// refuses. Keep the line and message pinned so new failures cannot hide here.
const REFUSALS: &[(&str, &str)] = &[
    (
        "reference/AllowsRefStruct.test",
        "line 2: the parser cannot read this",
    ),
    (
        "reference/BinaryExpressions.test",
        "line 50: the parser cannot read this",
    ),
    (
        "reference/CheckedStatements.test",
        "line 7: the parser expected `!` here",
    ),
    (
        "reference/CompilationUnitIfDirectiveEdgeCase.test",
        "line 6: the parser expected `;` here",
    ),
    (
        "reference/CompilationUnitIfDirectiveEdgeCase2.test",
        "line 8: the parser expected `;` here",
    ),
    (
        "reference/Directives.test",
        "line 23: the parser cannot read this",
    ),
    (
        "reference/Directives_Lists.test",
        "line 2: the parser cannot read this",
    ),
    (
        "reference/Directives_MemberChain.test",
        "line 7: the parser cannot read this",
    ),
    (
        "reference/ExtensionDeclarations.test",
        "line 6: the parser cannot read this",
    ),
    (
        "reference/IfStatements.test",
        "line 19: the parser cannot read this",
    ),
    (
        "reference/InitializerExpressions.test",
        "line 87: the parser cannot read this",
    ),
    (
        "reference/LabeledBreakContinueStatements.test",
        "line 12: the parser cannot read this",
    ),
    (
        "reference/MemberAccessExpressions.test",
        "line 7: the parser expected `!` here",
    ),
    (
        "reference/MemberLines.test",
        "line 26: the parser cannot read this",
    ),
    (
        "reference/Modifiers_Sort_Preprocessors.test",
        "line 6: the parser cannot read this",
    ),
    (
        "reference/ParenthesizedLambdaExpressions.test",
        "line 119: the parser cannot read this",
    ),
    (
        "reference/RecordDeclarations.test",
        "line 55: the parser cannot read this",
    ),
    (
        "reference/TrailingComma.test",
        "line 91: the parser cannot read this",
    ),
    (
        "reference/TrailingComma_Directives.test",
        "line 3: the parser cannot read this",
    ),
    (
        "reference/UncheckedStatements.test",
        "line 7: the parser expected `!` here",
    ),
    (
        "reference/Unions.test",
        "line 1: the parser cannot read this",
    ),
    (
        "edge/allows_ref_struct.cs",
        "line 1: the parser cannot read this",
    ),
    (
        "edge/if_around_enum_members.cs",
        "line 5: the parser cannot read this",
    ),
    (
        "edge/if_around_parameter_list.cs",
        "line 5: the parser expected `#endif` here",
    ),
    (
        "edge/syntax_error.cs",
        "line 1: the parser cannot read this",
    ),
];

// Known byte differences from CSharpier at width 100. Each has an exact
// expected result in the test below.
const DIFFERENCES: &[&str] = &[
    "reference/AttributeListNewLines.test",
    "reference/Comments_RemoveLinesAfterDocumentation.test",
    "reference/EmptyLines.test",
    "reference/FileEncoding_UTF8BOM.test",
    "reference/RawStringLiterals_MovesIndent.test",
    "reference/RawStringLiterals_TrimExtra.test",
    "reference/UsingDirectives_CSharpierIgnore3.test",
    "reference/UsingDirectives_CSharpierIgnore4.test",
    "reference/UsingDirectives_CSharpierIgnore5.test",
    "reference/UsingDirectives_CSharpierIgnore6.test",
    "reference/UsingDirectives_CSharpierIgnore7.test",
    "edge/crlf.cs",
];

#[test]
fn reference_and_edge_regressions() {
    let mut seen_refusals = Vec::new();
    let mut seen_differences = Vec::new();
    let mut saw_encoding = false;
    for (set, ext) in [("reference", ".test"), ("edge", ".cs")] {
        for (input, expected) in fixtures(set, ext) {
            let name = input.file_name().unwrap().to_str().unwrap();
            let key = format!("{set}/{name}");
            let bytes = fs::read(&input).unwrap();
            if key == "reference/FileEncoding_USC2LEBOM.test" {
                assert!(bytes.starts_with(&[0xff, 0xfe]));
                assert!(
                    String::from_utf8(bytes).is_err(),
                    "{key} must stay non-UTF-8"
                );
                saw_encoding = true;
                continue;
            }
            let source = String::from_utf8(bytes).unwrap_or_else(|e| panic!("{key}: {e}"));
            let want = fs::read_to_string(expected).unwrap();
            let refusal = REFUSALS.iter().find(|(name, _)| *name == key);
            if refusal.is_some() {
                seen_refusals.push(key.clone());
            }
            for width in [40, 80, 100] {
                let result = sanu_format::csharp(&source, width);
                if let Some((_, message)) = refusal {
                    assert_eq!(
                        result
                            .expect_err(&format!("{key} at {width} now formats"))
                            .to_string(),
                        *message,
                        "{key} at {width}"
                    );
                    continue;
                }
                let got =
                    result.unwrap_or_else(|e| panic!("{key} at {width}: unexpected refusal: {e}"));
                same_meaning(Language::CSharp, &source, &got)
                    .unwrap_or_else(|e| panic!("{key} at {width}: meaning changed: {e}"));
                let second = sanu_format::csharp(&got, width)
                    .unwrap_or_else(|e| panic!("{key} at {width}: second format refused: {e}"));
                assert_eq!(got, second, "{key} at {width}: second format changed");
                if width == 100 {
                    if DIFFERENCES.contains(&key.as_str()) {
                        seen_differences.push(key.clone());
                        let pinned = match key.as_str() {
                            "reference/EmptyLines.test" | "reference/FileEncoding_UTF8BOM.test" => {
                                want.strip_prefix('\u{feff}').unwrap().to_owned()
                            }
                            "edge/crlf.cs" => want.replace("\r\n", "\n"),
                            "reference/RawStringLiterals_TrimExtra.test" => source.clone(),
                            _ => {
                                let snapshot = Path::new(env!("CARGO_MANIFEST_DIR"))
                                    .join("tests/csharp/snapshots")
                                    .join(format!("{set}-{name}.snap"));
                                fs::read_to_string(snapshot).unwrap()
                            }
                        };
                        assert_ne!(pinned, want, "{key}: remove resolved difference");
                        assert_eq!(got, pinned, "{key}: known difference changed");
                    } else {
                        assert_eq!(got, want, "{key}: lost CSharpier parity");
                    }
                }
            }
        }
    }
    assert!(saw_encoding, "missing UTF-16 fixture");
    assert_eq!(
        seen_refusals.len(),
        REFUSALS.len(),
        "missing refusal fixture"
    );
    assert_eq!(
        seen_differences.len(),
        DIFFERENCES.len(),
        "missing difference fixture"
    );
}
