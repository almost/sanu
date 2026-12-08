//! What the HTML reader finds in plain HTML and in Django templates, and which gaps
//! in start tags are safe separators.

use sanu::language::html::{Gap, safe_separators, tags};
use sanu::language::{Language, Plugin};
use sanu::source::{Kind, Source};
use std::path::Path;

use Kind::{Comment, Keyword, Name, Number, Punctuation as P, Space, String as Str, Text};

fn html() -> &'static dyn Plugin {
    Language::Html.plugin().unwrap()
}

fn read(text: &str) -> Source {
    let source = html().read(text);
    assert_covered(&source);
    source
}

/// The tokens that are not spaces, with their kinds.
fn parts(text: &str) -> Vec<(String, Kind)> {
    let source = read(text);
    let tokens = source.tokens.iter().filter(|token| token.kind != Space);
    tokens
        .map(|token| (text[token.range.clone()].to_string(), token.kind))
        .collect()
}

#[track_caller]
fn assert_parts(text: &str, expected: &[(&str, Kind)]) {
    let expected: Vec<(String, Kind)> = expected
        .iter()
        .map(|(part, kind)| (part.to_string(), *kind))
        .collect();
    assert_eq!(parts(text), expected, "in {text:?}");
}

/// Tokens are in order, not empty, apart, at character boundaries, and with the
/// gaps of start tags they hold every byte. A space token is one line ending or a run
/// of other whitespace, and nothing else holds whitespace but strings and names.
#[track_caller]
fn assert_covered(source: &Source) {
    let text = &source.text;
    let mut pieces: Vec<_> = source.tokens.iter().map(|t| t.range.clone()).collect();
    pieces.extend(
        tags(text)
            .into_iter()
            .flat_map(|tag| tag.gaps)
            .map(|gap| gap.range),
    );
    pieces.sort_by_key(|piece| piece.start);
    let mut at = 0;
    for piece in pieces {
        assert_eq!(piece.start, at, "a gap or overlap at {at} in {text:?}");
        assert!(piece.start < piece.end, "an empty piece in {text:?}");
        assert!(text.is_char_boundary(piece.end));
        at = piece.end;
    }
    assert_eq!(at, text.len(), "the end is missing in {text:?}");
    for token in &source.tokens {
        let part = &text[token.range.clone()];
        if token.kind == Space {
            assert!(part == "\n" || !part.contains('\n'), "{part:?} in {text:?}");
            assert!(part.trim().is_empty(), "{part:?} in {text:?}");
        }
        assert_eq!(token.mate, None, "a mate for {part:?} in {text:?}");
    }
}

/// The safe separators as the text round them, with `|` where each is.
fn marked(text: &str) -> String {
    let mut out = String::new();
    let mut at = 0;
    for range in safe_separators(text) {
        out += &text[at..range.start];
        out.push('|');
        at = range.end;
    }
    out + &text[at..]
}

#[test]
fn paths() {
    for path in ["a.html", "b/c.htm"] {
        assert_eq!(Language::from_path(Path::new(path)), Some(Language::Html));
    }
}

#[test]
fn tags_and_attributes() {
    assert_parts(
        "<a class=\"x y\" href=z data-on>hi</a>",
        &[
            ("<", P),
            ("a", Name),
            ("class", Name),
            ("=", P),
            ("\"", P),
            ("x", Text),
            ("y", Text),
            ("\"", P),
            ("href", Name),
            ("=", P),
            ("z", Text),
            ("data-on", Name),
            (">", P),
            ("hi", Text),
            ("</", P),
            ("a", Name),
            (">", P),
        ],
    );
    assert_parts(
        "<br/><img src='a' />",
        &[
            ("<", P),
            ("br", Name),
            ("/>", P),
            ("<", P),
            ("img", Name),
            ("src", Name),
            ("=", P),
            ("'", P),
            ("a", Text),
            ("'", P),
            ("/>", P),
        ],
    );
}

#[test]
fn django_quotes_inside_an_attribute() {
    assert_parts(
        "<a href=\"{% url 'a' x %}\" title=\"{% trans \"Hi\" %}\">",
        &[
            ("<", P),
            ("a", Name),
            ("href", Name),
            ("=", P),
            ("\"", P),
            ("{%", P),
            ("url", Name),
            ("'a'", Str),
            ("x", Name),
            ("%}", P),
            ("\"", P),
            ("title", Name),
            ("=", P),
            ("\"", P),
            ("{%", P),
            ("trans", Name),
            ("\"Hi\"", Str),
            ("%}", P),
            ("\"", P),
            (">", P),
        ],
    );
    assert_eq!(
        tags("<a href=\"{% url 'a' x %}\" title=\"t\">")[0]
            .gaps
            .len(),
        2
    );
}

#[test]
fn filters_and_dotted_names() {
    assert_parts(
        "{{ order.user.name|default:\"none\"|upper }}",
        &[
            ("{{", P),
            ("order", Name),
            (".", P),
            ("user", Name),
            (".", P),
            ("name", Name),
            ("|", P),
            ("default", Name),
            (":", P),
            ("\"none\"", Str),
            ("|", P),
            ("upper", Name),
            ("}}", P),
        ],
    );
    assert_parts(
        "<b title=\"{{ a.0|add:2 }}\">",
        &[
            ("<", P),
            ("b", Name),
            ("title", Name),
            ("=", P),
            ("\"", P),
            ("{{", P),
            ("a", Name),
            (".", P),
            ("0", Number),
            ("|", P),
            ("add", Name),
            (":", P),
            ("2", Number),
            ("}}", P),
            ("\"", P),
            (">", P),
        ],
    );
}

#[test]
fn operators() {
    assert_parts(
        "{% if a < b and not c == 'x' %}a < b{% endif %}",
        &[
            ("{%", P),
            ("if", Name),
            ("a", Name),
            ("<", P),
            ("b", Name),
            ("and", Keyword),
            ("not", Keyword),
            ("c", Name),
            ("==", P),
            ("'x'", Str),
            ("%}", P),
            ("a", Text),
            ("<", Text),
            ("b", Text),
            ("{%", P),
            ("endif", Name),
            ("%}", P),
        ],
    );
    assert!(tags("{% if a <b %}").is_empty());
}

#[test]
fn a_construct_ends_on_its_line() {
    assert_parts(
        "{{ a\n}}",
        &[
            ("{", Text),
            ("{", Text),
            ("a", Text),
            ("}", Text),
            ("}", Text),
        ],
    );
}

#[test]
fn comments() {
    assert_parts(
        "{# a <b c=\"d\"> #}<!-- e {{ f }} -->",
        &[
            ("{#", Comment),
            ("a", Comment),
            ("<", Comment),
            ("b", Comment),
            ("c", Comment),
            ("=", Comment),
            ("\"", Comment),
            ("d", Comment),
            ("\"", Comment),
            (">", Comment),
            ("#}", Comment),
            ("<!--", Comment),
            ("e", Comment),
            ("{", Comment),
            ("{", Comment),
            ("f", Comment),
            ("}", Comment),
            ("}", Comment),
            ("-->", Comment),
        ],
    );
    let text = "{% comment \"why\" %}<a  href=\"x\">\n{{ y }}{% endcomment %}<p>";
    assert_parts(
        text,
        &[
            ("{%", P),
            ("comment", Name),
            ("\"why\"", Str),
            ("%}", P),
            ("<", Comment),
            ("a", Comment),
            ("href", Comment),
            ("=", Comment),
            ("\"", Comment),
            ("x", Comment),
            ("\"", Comment),
            (">", Comment),
            ("{", Comment),
            ("{", Comment),
            ("y", Comment),
            ("}", Comment),
            ("}", Comment),
            ("{%", P),
            ("endcomment", Name),
            ("%}", P),
            ("<", P),
            ("p", Name),
            (">", P),
        ],
    );
    assert_eq!(tags(text).len(), 1);
}

#[test]
fn verbatim() {
    let text = "{% verbatim js %}{{ x }}<b  c=d>{% endverbatim %}{% endverbatim js %}";
    let found = parts(text);
    let body: Vec<_> = found[4..found.len() - 4].iter().collect();
    assert!(body.iter().all(|(_, kind)| *kind == Text), "{found:?}");
    assert_eq!(body.len(), 16, "{found:?}");
    assert!(tags(text).is_empty());
    // With no end, it is an ordinary tag.
    assert_eq!(tags("{% verbatim %}<b  c=d>").len(), 1);
}

#[test]
fn raw_bodies() {
    for name in ["pre", "textarea", "script", "style", "SCRIPT"] {
        let text = format!("<{name}>if (a<b  c=d) {{{{ x }}}}</{name}x></{name} ><p>");
        let found = tags(&text);
        assert_eq!(found.len(), 2, "{text}");
        assert_eq!(&text[found[1].name.clone()], "p");
        let tokens = parts(&text);
        assert!(tokens.contains(&("{{".to_string(), P)), "{tokens:?}");
        assert!(tokens.contains(&("<".to_string(), Text)), "{tokens:?}");
    }
    // A raw body with no end runs to the end of the text.
    assert_eq!(tags("<style>a { b: c }<p  q>").len(), 1);
}

#[test]
fn entities() {
    assert_parts(
        "a&amp;b &#38; &#x26; &nope &; <i title=\"&quot;\">",
        &[
            ("a", Text),
            ("&amp;", Text),
            ("b", Text),
            ("&#38;", Text),
            ("&#x26;", Text),
            ("&", Text),
            ("nope", Text),
            ("&", Text),
            (";", Text),
            ("<", P),
            ("i", Name),
            ("title", Name),
            ("=", P),
            ("\"", P),
            ("&quot;", Text),
            ("\"", P),
            (">", P),
        ],
    );
}

#[test]
fn doctype() {
    assert_parts(
        "<!DOCTYPE html>",
        &[("<!", P), ("DOCTYPE", Text), ("html", Text), (">", P)],
    );
}

#[test]
fn line_endings_are_tokens_of_their_own() {
    let source = read("a\n\n  b <p\n  class=x>");
    let spaces: Vec<_> = (0..source.tokens.len())
        .filter(|token| source.tokens[*token].kind == Space)
        .map(|token| source.token_text(token))
        .collect();
    assert_eq!(spaces, ["\n", "\n", "  ", " "]);
}

#[test]
fn an_omitted_closing_tag() {
    let text = "<ul><li>one<li>two</ul></div>";
    assert_eq!(tags(text).len(), 3);
    assert_eq!(parts(text).len(), 17);
}

#[test]
fn a_form_opened_inside_if() {
    let text = "{% if a %}<form action=\"/x\">{% else %}<form  action=\"/y\"  method=post>{% endif %}{{ form }}</form>";
    let found = tags(text);
    assert_eq!(found.len(), 2);
    assert!(found.iter().all(|tag| tag.finished && !tag.conditional));
    assert_eq!(
        marked(text),
        "{% if a %}<form|action=\"/x\">{% else %}<form|action=\"/y\"|method=post>{% endif %}{{ form }}</form>"
    );
}

#[test]
fn conditional_attributes_are_found() {
    let text = "<p>\n<input  type=\"checkbox\" {% if on %}checked{% endif %}  name=x>";
    assert!(safe_separators(text).is_empty());
    assert!(tags(text)[1].conditional);
    // A `{% %}` in a value is not one.
    let text = "<a  class=\"{% if x %}on{% endif %}\" id={% firstof a b %}>";
    assert!(!tags(text)[0].conditional);
    assert_eq!(
        marked(text),
        "<a|class=\"{% if x %}on{% endif %}\"|id={% firstof a b %}>"
    );
}

/// A tag has the same tokens whether or not its gaps are safe, so a conditional
/// attribute that comes or goes does not turn the other gaps into tokens.
#[test]
fn a_gap_is_no_token_safe_or_not() {
    let plain = read("<button  type=\"button\"\n  class=\"b\">");
    let conditional =
        read("<button  type=\"button\"\n  class=\"b\" {% if x %}disabled{% endif %}>");
    assert!(!safe_separators(&plain.text).is_empty());
    assert!(safe_separators(&conditional.text).is_empty());
    let first = |source: &Source| {
        let tokens = source.tokens.iter().take(12);
        tokens
            .map(|token| source.text[token.range.clone()].to_string())
            .collect::<Vec<_>>()
    };
    // `<`, `button`, `type`, `=`, the quoted `button`, `class`, `=` and the quoted `b`.
    assert_eq!(first(&plain), first(&conditional));
    assert_eq!(plain.tokens.len(), 13);
}

#[test]
fn expected_attribute_name() {
    let text = "<a <b  c=d>x";
    let found = tags(text);
    assert_eq!(found.len(), 2);
    assert!(!found[0].finished);
    assert_eq!(found[0].range, 0..3);
    assert!(found[1].finished);
    assert_eq!(marked(text), "<a <b|c=d>x");
}

#[test]
fn safe_separators_are_between_complete_attributes() {
    assert_eq!(
        marked("<a  href=\"x\"\n   class='y' hidden  id=z >t u</a >"),
        "<a|href=\"x\"|class='y'|hidden|id=z >t u</a >"
    );
    // A `{{ }}` that touches a gap, or stands between attributes, makes it unsafe.
    assert_eq!(
        marked("<a href=x {{ attrs }} id=z data-{{ k }} title=t lang={{ l }} dir=d>"),
        "<a|href=x {{ attrs }} id=z|data-{{ k }} title=t|lang={{ l }} dir=d>"
    );
    assert_eq!(marked("<h{{ n }} id=a>"), "<h{{ n }} id=a>");
    assert_eq!(marked("<a {# c #} id=a>"), "<a {# c #} id=a>");
    // An attribute with no value, or a stray slash, is not complete.
    assert_eq!(marked("<a x= y=1 / z>"), "<a|x= y=1 / z>");
    assert_eq!(marked("<a b=  c d>"), "<a|b=  c|d>");
    // A tag that is not finished has none.
    assert_eq!(marked("<a b=c d"), "<a b=c d");
    assert_eq!(marked("<a b=\"c d>"), "<a b=\"c d>");
    let gaps = &tags("<a  b  c>")[0].gaps;
    assert_eq!(
        gaps,
        &[
            Gap {
                range: 2..4,
                safe: true
            },
            Gap {
                range: 5..7,
                safe: true
            }
        ]
    );
}

#[test]
fn unicode() {
    let text = "<p tïtle=\"héllo wörld\" ✓>ünïcode — text&nbsp;</p>";
    assert_eq!(
        marked(text),
        "<p|tïtle=\"héllo wörld\"|✓>ünïcode — text&nbsp;</p>"
    );
}

/// Every cut of a template still reads, with every byte in a token or a separator.
#[test]
fn never_fails() {
    let text = "<!DOCTYPE html>\n<!-- c --><html lang=\"en\"><head>\
        <script>var a = \"{{ data|safe }}\";</script><style>p { b: c }</style></head>\n\
        <body class=\"{% block cls %}{% endblock %}\" {{ attrs }}>{# n #}{% comment %}x{% endcomment %}\n\
        {% verbatim %}{{ raw }}{% endverbatim %}<a href=\"{% url 'a' x=\"y\" %}\" title='{{ t|default:\"é\" }}'>\
        <input {% if on %}checked{% endif %} value={{ v }}><pre> a\n  b</pre><textarea>&amp;</textarea>\
        <a <b x=1 y='2' z=\"3\"/>&#x26; ✓ {{ a.b.c|f:'g' }}</body></html>";
    for (cut, _) in text.char_indices() {
        read(&text[..cut]);
        read(&text[cut..]);
    }
    for odd in [
        "",
        "<",
        "</",
        "<a",
        "<a ",
        "<a b",
        "<a b=",
        "<a b='",
        "{",
        "{{",
        "{%",
        "{#",
        "{{}}",
        "{%%}",
        "{##}",
        "&",
        "&#",
        "&#x",
        "<!",
        "<!--",
        "<!-->",
        "<!--->",
        "<?x",
        "<a/",
        "<a =b>",
        "</ a>",
        "{% verbatim %}",
        "{% comment %}",
        "{{ '",
        "{{ \"\\",
        "\r\n<a\r\nb>",
    ] {
        read(odd);
    }
}

#[test]
fn reads_formats_and_compares() {
    let text = "<a  b=c>\n";
    assert_eq!(html().format(text, 40).unwrap(), "<a b=c>\n");
    let (a, b) = (read(text), read(text));
    assert!(html().same_meaning(&a, &b).is_ok());
    assert!(html().same_meaning(&a, &read("<a b=c>\n")).is_ok());
    assert!(html().same_meaning(&a, &read("<a  b=c >\n")).is_err());
    let paren = read("{{ _(\"x\") }}");
    assert!((0..paren.tokens.len()).all(|token| !html().optional(&paren, token)));
}
