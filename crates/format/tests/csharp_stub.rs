#![cfg(feature = "csharp")]

use sanu_format::{Language, Refusal, csharp, format};

fn check(source: &str, expected: &str) {
    check_at_width(source, 100, expected);
}

fn check_at_width(source: &str, width: u16, expected: &str) {
    let out = csharp(source, width).unwrap_or_else(|refusal| panic!("refused: {refusal}"));
    assert_eq!(
        out, expected,
        "\n--- got ---\n{out}--- expected ---\n{expected}"
    );
    // Formatting twice changes nothing.
    assert_eq!(
        csharp(&out, width).unwrap(),
        out,
        "second pass changed the output"
    );
}

#[test]
fn class_members_go_one_to_a_line() {
    check(
        "namespace N { class C { int a; int b; void M() { a = 1; b = 2; } } }",
        "namespace N\n{\n    class C\n    {\n        int a;\n        int b;\n\n        void M()\n        {\n            a = 1;\n            b = 2;\n        }\n    }\n}\n",
    );
}

#[test]
fn keeps_type_and_namespace_semicolons_beside_the_brace() {
    check(
        "enum E { };\nstruct S { };\n",
        "enum E { };\n\nstruct S { };\n",
    );
    check(
        "namespace N{class C{}; /* after ; */ interface I{}; record R{}; record P;};",
        "namespace N\n{\n    class C { }; /* after ; */\n\n    interface I { };\n\n    record R { };\n\n    record P;\n};\n",
    );
    check(
        "class A{} /* only ; */\nnamespace N {} // only ;",
        "class A { } /* only ; */\n\nnamespace N { } // only ;\n",
    );
    check(
        "class C{} // before\n; // after",
        "class C { } // before\n\n; // after\n",
    );
}

#[test]
fn blank_lines_stay_where_the_author_left_them_and_at_most_one() {
    check(
        "using System;\n\n\n\nclass C\n{\n    int a;\n\n\n    int b;\n    int c;\n}\n",
        "using System;\n\nclass C\n{\n    int a;\n\n    int b;\n    int c;\n}\n",
    );
}

#[test]
fn indents_nested_statements_with_four_spaces() {
    check(
        "class C {\n  void M() {\n    if (x)\n      y();\n  }\n}",
        "class C\n{\n    void M()\n    {\n        if (x)\n            y();\n    }\n}\n",
    );
}

#[test]
fn multi_line_strings_and_comments_keep_their_inside() {
    let source =
        "class C\n{\n  string s = @\"a\n  b  \n c\";\n  /* one\n     two */\n  int x; // end\n}\n";
    // CSharpier also moves the comment's second line along with the first.
    check(
        source,
        "class C\n{\n    string s =\n        @\"a\n  b  \n c\";\n\n    /* one\n       two */\n    int x; // end\n}\n",
    );
}

#[test]
fn block_comment_keeps_blank_lines_when_its_opening_moves() {
    let source = "class C\n{\n  /* one\n\n     two */\n  int x;\n}\n";
    let expected = "class C\n{\n    /* one\n\n     two */\n    int x;\n}\n";
    check(source, expected);
    sanu_format::check::same_meaning(Language::CSharp, source, expected).unwrap();
}

#[test]
fn line_endings_and_the_final_newline() {
    // CSharpier keeps CRLF; sanu-format writes LF.
    check("class C\r\n{\r\n}\r\n\r\n\r\n", "class C { }\n");
    assert_eq!(csharp("", 80).unwrap(), "");
    assert_eq!(csharp(" \n\n", 80).unwrap(), "");
}

#[test]
fn top_level_statements() {
    check(
        "var x = 1;\nConsole.WriteLine(x);   \n",
        "var x = 1;\nConsole.WriteLine(x);\n",
    );
}

#[test]
fn refuses_errors_with_their_line() {
    let refusal = format(
        Language::CSharp,
        "class C\n{\n    void M() { int = ; }\n}\n",
        80,
    )
    .unwrap_err();
    assert_eq!(refusal.line, 3, "{refusal}");
}

#[test]
fn refuses_missing_nodes_with_their_line() {
    let refusal: Refusal = csharp("class C\n{\n    int x\n}\n", 80).unwrap_err();
    assert_eq!(refusal.line, 3, "{refusal}");
}

#[test]
fn file_scoped_namespaces_and_attributes() {
    check(
        "namespace N;\n\n  [Serializable]\n  public record R(int X) { }\n",
        "namespace N;\n\n[Serializable]\npublic record R(int X) { }\n",
    );
}

#[test]
fn calls_and_operators_format_from_unspaced_source() {
    check(
        "class C{C M(){value=F<int,string>(name:(int)x,ref y).Item??fallback;return this;}}",
        "class C\n{\n    C M()\n    {\n        value = F<int, string>(name: (int)x, ref y).Item ?? fallback;\n        return this;\n    }\n}\n",
    );
}

#[test]
fn breaks_before_field_assignment_when_the_operator_overflows() {
    let source = "class C{private readonly List<int?> _labels=new();}";
    let narrow = "class C\n{\n    private readonly List<int?> _labels\n        = new();\n}\n";
    check_at_width(source, 40, narrow);
    assert!(narrow.lines().all(|line| line.len() <= 40));
    sanu_format::check::same_meaning(Language::CSharp, source, narrow).unwrap();

    check_at_width(
        source,
        41,
        "class C\n{\n    private readonly List<int?> _labels =\n        new();\n}\n",
    );
    check(source, "class C\n{\n    private readonly List<int?> _labels = new();\n}\n");
}

#[test]
fn breaks_before_a_method_name_when_its_declaration_overflows() {
    let source = "namespace N { class C { public void VTableFixupAndExport_UseDeclaredWritableDataAndExecutableStubs() {} } }";
    let narrow = "namespace N\n{\n    class C\n    {\n        public void\n            VTableFixupAndExport_UseDeclaredWritableDataAndExecutableStubs() { }\n    }\n}\n";
    check_at_width(source, 80, narrow);
    assert!(narrow.lines().all(|line| line.len() <= 80));
    sanu_format::check::same_meaning(Language::CSharp, source, narrow).unwrap();
    check(source, "namespace N\n{\n    class C\n    {\n        public void VTableFixupAndExport_UseDeclaredWritableDataAndExecutableStubs() { }\n    }\n}\n");
    let commented = "class C { public void /* comment */ VTableFixupAndExport_UseDeclaredWritableDataAndExecutableStubs() {} }";
    let out = csharp(commented, 80).unwrap();
    assert!(out.contains("/* comment */"));
    assert_eq!(csharp(&out, 80).unwrap(), out);
    sanu_format::check::same_meaning(Language::CSharp, commented, &out).unwrap();
}

#[test]
fn a_long_named_argument_breaks_after_the_colon() {
    let source = "Check(expectedFingerprint:expectedFingerprint);";
    let narrow = "Check(\n    expectedFingerprint:\n        expectedFingerprint\n);\n";
    check_at_width(source, 40, narrow);
    assert!(narrow.lines().all(|line| line.len() <= 40));
    sanu_format::check::same_meaning(Language::CSharp, source, narrow).unwrap();
    check(source, "Check(expectedFingerprint: expectedFingerprint);\n");
}

#[test]
fn keeps_an_end_of_line_comment_after_an_expression_body_arrow() {
    let source = "class C{string M()=>// null for unset properties\nGetValue();}";
    let expected = "class C\n{\n    string M() => // null for unset properties\n        GetValue();\n}\n";
    check(source, expected);
    sanu_format::check::same_meaning(Language::CSharp, source, expected).unwrap();
}

#[test]
fn formats_signs_after_parenthesized_names_as_binary_operators() {
    check(
        "var a=((size)+OFFSET-1); var b=(size)-offset; var c=(int)-offset; var d=(T)(-offset);",
        "var a = ((size) + OFFSET - 1);\nvar b = (size) - offset;\nvar c = (int)-offset;\nvar d = (T)(-offset);\n",
    );
}

#[test]
fn formats_unspaced_lambda_initializers_queries_and_patterns() {
    check(
        "f(a:1,map:static x=>new{A=x.X,B=x.Y,C=x.Z});\n\
         f(delegate(int x){return x+1;});\n\
         var b=p is {X:>1} and not null;\n\
         var c=p with{X=1,Y=2};\n\
         var d=from x in a join t in b on x.K equals t.K into g where x.X>1 select new{x.K,g};\n\
         var s=x switch{1 when b=>2,_=>this};",
        "f(a: 1, map: static x => new\n{\n    A = x.X,\n    B = x.Y,\n    C = x.Z,\n});\n\
         f(\n    delegate(int x)\n    {\n        return x + 1;\n    }\n);\n\
         var b = p is { X: > 1 } and not null;\n\
         var c = p with { X = 1, Y = 2 };\n\
         var d = from x in a join t in b on x.K equals t.K into g where x.X > 1 select new { x.K, g };\n\
         var s = x switch\n{\n    1 when b => 2,\n    _ => this,\n};\n",
    );
}

#[test]
fn keeps_comments_in_a_lambda_body_and_at_initializer_braces() {
    check(
        "F(x=>{ // body\nreturn x;});\nvar d=new P{ // properties\nX=1,Y=2};\n",
        "F(x =>\n{ // body\n    return x;\n});\nvar d = new P\n{ // properties\n    X = 1,\n    Y = 2,\n};\n",
    );
}

#[test]
fn resumes_at_the_next_member_after_an_ignored_initializer_range() {
    check(
        "var p=new P{\n// csharpier-ignore-start\nA  =  1,B  =  2,\n// csharpier-ignore-end\nC=3};",
        "var p = new P\n{\n    // csharpier-ignore-start\nA  =  1,B  =  2,\n    // csharpier-ignore-end\n    C = 3,\n};\n",
    );
}

#[test]
fn interpolations_keep_literal_text_and_single_line_holes() {
    check(
        r#"var s=$"  {x+1,5:N2}  {new { A=1, B=2, C=3 }}  " ;"#,
        "var s = $\"  {x + 1, 5:N2}  {new { A=1, B=2, C=3 }}  \";\n",
    );
    let literal = r#"$"  {new { A=1, B=2, C=3 }}  ""#;
    let narrow = csharp(&format!("var s={literal};"), 20).unwrap();
    assert!(narrow.contains(literal));
    assert_eq!(csharp(&narrow, 20).unwrap(), narrow);

    check(
        r####"var s=$$"""{{new { A=1, B=2, C=3 } }}""";"####,
        "var s = $$\"\"\"{{new { A=1, B=2, C=3 } }}\"\"\";\n",
    );
}

#[test]
fn conditional_branches_keep_directives_and_format_each_statement() {
    check(
        "class C{\n#if A\nvoid M(){(x,y)=(y,x);}\n#else\nvoid M(){(x,y)=(1,2);}\n#endif\n}",
        "class C\n{\n#if A\n    void M()\n    {\n        (x, y) = (y, x);\n    }\n#else\n    void M()\n    {\n        (x, y) = (1, 2);\n    }\n#endif\n}\n",
    );
}

#[test]
fn conditional_arrow_expression_keeps_the_semicolon_after_the_directive_line() {
    let source = "class C { int Value { get =>\n#if FEATURE\nA.Value\n#else\nB.Value\n#endif\n;\n} }";
    for width in [40, 80, 100] {
        let output = csharp(source, width).unwrap();
        assert!(output.contains("get =>\n"), "{output}");
        assert!(
            output.lines().any(|line| line.trim() == "#endif")
                && output.lines().any(|line| line.trim() == ";"),
            "{output}"
        );
        sanu_format::check::same_meaning(Language::CSharp, source, &output).unwrap();
        assert_eq!(csharp(&output, width).unwrap(), output);
    }
}

#[test]
fn keeps_attributes_base_constructor_arguments_and_ref_struct_modifiers() {
    check(
        "[Attr(Name=true)] readonly ref partial struct S {} class D(int n):B(n),I{}",
        "[Attr(Name = true)]\nreadonly ref partial struct S { }\n\nclass D(int n) : B(n), I { }\n",
    );
}

#[test]
fn keeps_lambda_parameter_modifiers_and_list_pattern_designations() {
    check(
        "var f=static (ref x,out y)=>x; var b=v is [1,.. var rest] items;",
        "var f = static (ref x, out y) => x;\nvar b = v is [1, .. var rest] items;\n",
    );
}

#[test]
fn keeps_the_interface_of_a_conversion_operator() {
    check(
        "class C{static explicit I<C>.operator checked int(C c)=>1;}",
        "class C\n{\n    static explicit I<C>.operator checked int(C c) => 1;\n}\n",
    );
}

#[test]
fn logical_operators_break_outside_patterns_and_conditional_calls() {
    let source = r"if (first || fieldName is not null || otherName != fallbackName || lastValue) F();
var keep = someValue is FirstKind or SecondKind or ThirdKind && enabled;
return symbol.Name == name && symbol.Owner?.GetName() == name;
var type = typeof(T).IsValueType && default(T) is ISpanFormattable;
var guarded = someValue is not (true && false);
return thisVeryLongReceiver is not null && someLongBooleanExpression;
";
    let expected = r"if (
    first
    || fieldName is not null
    || otherName != fallbackName
    || lastValue
)
    F();
var keep =
    someValue
        is FirstKind
            or SecondKind
            or ThirdKind
    && enabled;
return symbol.Name == name
    && symbol.Owner?.GetName() == name;
var type =
    typeof(T).IsValueType
    && default(T) is ISpanFormattable;
var guarded =
    someValue is not (true && false);
return thisVeryLongReceiver is not null
    && someLongBooleanExpression;
";
    check_at_width(source, 40, expected);
    sanu_format::check::same_meaning(Language::CSharp, source, expected).unwrap();
}

#[test]
fn a_named_collection_breaks_after_its_colon() {
    let source = r"Call(values:[x,y]);
Call(first, values:[firstVeryLongValue,secondVeryLongValue]);
Call(values: /* note */ [firstVeryLongValue,secondVeryLongValue]);
";
    let expected = r"Call(values: [x, y]);
Call(
    first,
    values:
    [
        firstVeryLongValue,
        secondVeryLongValue,
    ]
);
Call(
    values: /* note */
    [
        firstVeryLongValue,
        secondVeryLongValue,
    ]
);
";
    check_at_width(source, 40, expected);
    sanu_format::check::same_meaning(Language::CSharp, source, expected).unwrap();
}

#[test]
fn regrouping_conditions_preserves_comments_and_ignored_operands() {
    let source = r"if (fieldName is not null &&
// csharpier-ignore
F(  one,two,three  )) F();
return symbol.Name == name && symbol.Owner /* keep */ ?.GetName() == name;
";
    let out = csharp(source, 40).unwrap();
    assert!(out.contains("F(  one,two,three  )"));
    assert_eq!(csharp(&out, 40).unwrap(), out);
    sanu_format::check::same_meaning(Language::CSharp, source, &out).unwrap();
}

#[test]
fn comments_before_chain_dots_stay_with_the_following_call() {
    let source = "Get().First()\n// select one\n.Where(x=>x.Ready).Last();\n";
    let expected = "Get()\n    .First()\n    // select one\n    .Where(x => x.Ready)\n    .Last();\n";
    check(source, expected);
    sanu_format::check::same_meaning(Language::CSharp, source, expected).unwrap();
}

#[test]
fn modifiers_after_a_directive_keep_their_order_until_the_next_declaration() {
    let source = "class C{\n#if FEATURE\nstatic internal int First;\nstatic internal int Second;\n#endif\n}";
    let expected = "class C\n{\n#if FEATURE\n    static internal int First;\n    internal static int Second;\n#endif\n}\n";
    check(source, expected);
    sanu_format::check::same_meaning(Language::CSharp, source, expected).unwrap();
}

#[test]
fn a_declarator_keeps_an_ignore_comment_before_its_equals_sign() {
    let source = "var x\n// csharpier-ignore\n       = Get(1,2);";
    let expected = "var x\n// csharpier-ignore\n= Get(1, 2);\n";
    check(source, expected);
    sanu_format::check::same_meaning(Language::CSharp, source, expected).unwrap();
}

#[test]
fn conditional_array_elements_keep_their_commas_and_comments() {
    let source = "var a=new[]{\n  #if A // A only\n// first option\nF(1),\n#elif B\nF(2),F(3),\n#else\nF(4),\n#endif\n// always\nF(5)};";
    let expected = "var a = new[]\n{\n#if A // A only\n    // first option\n    F(1),\n#elif B\n    F(2),\n    F(3),\n#else\n    F(4),\n#endif\n    // always\n    F(5),\n};\n";
    check(source, expected);
    sanu_format::check::same_meaning(Language::CSharp, source, expected).unwrap();
}

#[test]
fn pragmas_between_pattern_parts_keep_their_own_lines() {
    let source = "if(e is\n  #pragma warning disable CS0618\nT\n  #pragma warning restore CS0618\n{ Message: \"#endif\" }){}";
    let output = csharp(source, 80).unwrap();
    assert!(output.contains("e is\n#pragma warning disable CS0618\n    T\n#pragma warning restore CS0618\n"));
    assert!(output.contains("\n    { Message: \"#endif\" }\n"), "{output}");
    assert_eq!(csharp(&output, 80).unwrap(), output);
    sanu_format::check::same_meaning(Language::CSharp, source, &output).unwrap();
}

#[test]
fn line_comments_after_foreach_and_conditional_tokens_preserve_the_body() {
    let source = "foreach(var item in items) // each\n{F(item ? // choose\na : // otherwise\nb);}";
    let expected = "foreach (var item in items) // each\n{\n    F(\n        item\n            ? // choose\n            a\n            : // otherwise\n            b\n    );\n}\n";
    check(source, expected);
    sanu_format::check::same_meaning(Language::CSharp, source, expected).unwrap();
}

#[test]
fn raw_interpolation_breaks_only_inside_the_hole() {
    let source = r####"var s=$$"""
    text  {{VeryLongMethod(firstLongArgument,secondLongArgument)}}  more
    """;
"####;
    let out = csharp(source, 40).unwrap();
    assert!(out.contains("    text  {{VeryLongMethod(\n"));
    assert!(out.contains(")}}  more\n    \"\"\";"));
    assert_eq!(csharp(&out, 40).unwrap(), out);
    sanu_format::check::same_meaning(Language::CSharp, source, &out).unwrap();

    let assignment = r####"s += $$"""
    text  {{VeryLongMethod(firstLongArgument,secondLongArgument)}}  more
    """;
"####;
    let out = csharp(assignment, 40).unwrap();
    assert!(out.contains("    text  {{VeryLongMethod(\n"));
    assert!(out.contains(")}}  more\n    \"\"\";"));
    assert_eq!(csharp(&out, 40).unwrap(), out);
    sanu_format::check::same_meaning(Language::CSharp, assignment, &out).unwrap();

    check(
        r#"var s=$" {(items.Select(item=>item.Name))} ";"#,
        "var s = $\" {(items.Select(item => item.Name))} \";\n",
    );
}

#[test]
fn wrapped_using_names_keep_their_sort_order() {
    let source = "using System.Reflection.Metadata;\nusing System.Reflection.PortableExecutable;\nusing System.Reflection;\nclass C {}\n";
    let out = csharp(source, 30).unwrap();
    assert_eq!(csharp(&out, 30).unwrap(), out);
    sanu_format::check::same_meaning(Language::CSharp, source, &out).unwrap();
}

#[test]
fn conditional_type_members_use_member_spacing() {
    let source = "class C {\n#if A\nint x;\nvoid M() {}\nint y;\n#elif B\nint z;\nvoid N() {}\n#endif\n}\n";
    let expected = "class C\n{\n#if A\n    int x;\n\n    void M() { }\n\n    int y;\n#elif B\n    int z;\n\n    void N() { }\n#endif\n}\n";
    check(source, expected);
    sanu_format::check::same_meaning(Language::CSharp, source, expected).unwrap();
}
