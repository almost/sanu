//! An extracted helper is a sibling of the nested function it came from.

use sanu::diff::{Options, Pair};
use sanu::language::Language;
use sanu::matcher::{GaveUp, Limits, MatchedBy};
use sanu::rows::Cell;

#[test]
fn nested_extraction_keeps_the_signature_paired() {
    let cases = [
        (
            &[Language::Python][..],
            "def outer():\n",
            "",
            "def checkout(order, request):",
            "def details(order):",
            "        account = order.shop.account\n        token = get_token(request)\n",
            "        contact = order.contact\n        contact.email = order.email\n        contact.city = order.city\n        contact.name = order.name\n",
            "        contact = details(order)\n",
            "        return respond(account, token, contact)\n",
            "        return contact\n",
        ),
        (
            &[Language::Rust][..],
            "fn outer() {\n",
            "}\n",
            "fn checkout(order: &Order, request: &Request) -> Response {",
            "fn details(order: &Order) -> Contact {",
            "        let account = &order.shop.account;\n        let token = get_token(request);\n",
            "        let mut contact = Contact::default();\n        contact.email = order.email.clone();\n        contact.city = order.city.clone();\n        contact.name = order.name.clone();\n",
            "        let contact = details(order);\n",
            "        respond(account, token, contact)\n    }\n",
            "        contact\n    }\n",
        ),
        (
            &[
                Language::JavaScript,
                Language::JavaScriptModule,
                Language::JavaScriptScript,
                Language::Jsx,
            ][..],
            "function outer() {\n",
            "}\n",
            "function checkout(order, request) {",
            "function details(order) {",
            "        const account = order.shop.account;\n        const token = getToken(request);\n",
            "        const contact = {};\n        contact.email = order.email;\n        contact.city = order.city;\n        contact.name = order.name;\n",
            "        const contact = details(order);\n",
            "        return respond(account, token, contact);\n    }\n",
            "        return contact;\n    }\n",
        ),
        (
            &[Language::TypeScript, Language::Tsx][..],
            "function outer() {\n",
            "}\n",
            "function checkout(order: Order, request: Request): Response {",
            "function details(order: Order): Contact {",
            "        const account = order.shop.account;\n        const token = getToken(request);\n",
            "        const contact = {};\n        contact.email = order.email;\n        contact.city = order.city;\n        contact.name = order.name;\n",
            "        const contact = details(order);\n",
            "        return respond(account, token, contact);\n    }\n",
            "        return contact;\n    }\n",
        ),
    ];
    for (languages, open, close, signature, helper, head, body, call, tail, helper_tail) in cases {
        let old = format!("{open}    {signature}\n{head}\n{body}\n{tail}{close}");
        let new = format!(
            "{open}    {helper}\n{body}{helper_tail}\n    {signature}\n{head}\n{call}\n{tail}{close}"
        );
        for &language in languages {
            check_extraction(language, &old, &new, signature, helper);
        }
        if languages == [Language::Python] {
            let wrap = |text: &str| {
                let mut wrapped = String::from("def middle():\n");
                for line in text.lines() {
                    if !line.is_empty() {
                        wrapped.push_str("    ");
                        wrapped.push_str(line);
                    }
                    wrapped.push('\n');
                }
                wrapped
            };
            check_extraction(
                Language::Python,
                &wrap(&old),
                &wrap(&new),
                signature,
                helper,
            );
        }
    }
}

fn check_extraction(language: Language, old: &str, new: &str, signature: &str, helper: &str) {
    let line_of =
        |text: &str, needle: &str| text.lines().position(|line| line.contains(needle)).unwrap() + 1;
    let old_signature = line_of(old, signature);
    let new_signature = line_of(new, signature);
    let new_helper = line_of(new, helper);
    let line = |cell: &Option<Cell>| Some(cell.as_ref()?.lines?.first);

    for (steps, matcher) in [
        (1_000_000, MatchedBy::Difftastic),
        (1, MatchedBy::PlainTokens(GaveUp::TooManySteps)),
    ] {
        let options = Options {
            limits: Limits {
                bytes: 500_000,
                steps,
                depth: 500,
            },
            ..Options::default()
        };
        let pair = Pair::new(old, new, Some(language), options);
        for width in [40, 160] {
            let diff = pair.at(width);
            let case = format!("{language:?}, {matcher:?}, width {width}");
            assert_eq!(diff.matched_by, Some(matcher), "{case}");
            assert!(!diff.formatting_only && !diff.used_safety_net, "{case}");
            let mut context = 0;
            let mut added = 0;
            for row in &diff.rows {
                let (a, b) = (line(&row.old), line(&row.new));
                if a == Some(old_signature) || b == Some(new_signature) {
                    assert_eq!((a, b), (Some(old_signature), Some(new_signature)), "{case}");
                    for cell in [&row.old, &row.new] {
                        let cell = cell.as_ref().unwrap();
                        assert!(!cell.changed && cell.moved.is_none(), "{case}");
                    }
                    context += 1;
                }
                if b == Some(new_helper) {
                    assert!(row.old.is_none(), "{case}");
                    let cell = row.new.as_ref().unwrap();
                    assert!(cell.changed && cell.moved.is_none(), "{case}");
                    added += 1;
                }
            }
            assert!(context > 0 && added > 0, "{case}");
        }
    }
}
