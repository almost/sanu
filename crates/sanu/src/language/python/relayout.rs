//! Which brackets and commas mean nothing in Python.

use super::Python;
use crate::relayout::{Place, Rules};
use crate::source::{Kind, Source};

impl Rules for Python {
    fn commas_belong_until(&self, word: &str) -> Option<&'static str> {
        match word {
            "lambda" => Some(":"),
            "for" => Some("in"),
            _ => None,
        }
    }

    fn last_comma_is_free(&self, source: &Source, open: usize, commas: &[usize]) -> bool {
        let Some(close) = source.tokens[open].mate else {
            return false;
        };
        // `[a for a in b,]` is an error.
        let mut inside = source.direct(open + 1..close);
        if open + 1 == close || inside.any(|token| source.token_text(token) == "for") {
            return false;
        }
        let before = open.checked_sub(1);
        let follows_value = before.is_some_and(|before| {
            matches!(
                source.tokens[before].kind,
                Kind::Name | Kind::Close | Kind::String | Kind::StringEnd
            )
        });
        let is_import = before.is_some_and(|before| source.token_text(before) == "import");
        // In `(a,)` and `x[a,]` the comma makes a tuple.
        let makes_tuple = match source.token_text(open) {
            "(" => !follows_value && !is_import,
            "[" => follows_value,
            _ => false,
        };
        !makes_tuple || !commas.is_empty()
    }

    fn can_wrap(&self, source: &Source, place: &Place) -> bool {
        let text = |token: Option<usize>| token.map(|token| source.token_text(token));
        let (before, after) = (text(place.before), text(place.after));
        // Not the text of an f-string.
        let mut signs: Vec<&str> = vec![];
        for token in source.direct(place.tokens.clone()) {
            if let Kind::Keyword | Kind::Punctuation | Kind::Comma = source.tokens[token].kind {
                signs.push(source.token_text(token));
            }
        }
        let has = |any: &[&str]| signs.iter().any(|sign| any.contains(sign));

        let first = place.tokens.start;
        let is_in_brackets = source.token_text(first) == "("
            && source.tokens[first].mate == Some(place.tokens.end - 1);
        // `(*a)`, `(a = b)` and the like are errors.
        if is_in_brackets
            || matches!(source.token_text(first), "*" | "**")
            || signs.iter().any(|sign| is_assignment(sign))
            || has(&["for", "as", "return", "import"])
            || has(&[":"]) && !has(&["lambda"])
        {
            return false;
        }
        let ends_header = matches!(after, None | Some(":"));
        if has(&[","]) {
            let takes_tuple = matches!(before, Some("return" | "=" | "in"));
            let is_import =
                before == Some("import") && source.token_text(place.statement.start) == "from";
            return is_import || takes_tuple && ends_header;
        }
        // A name, a call or the like, which no operator beside it can pull apart.
        if signs.iter().all(|sign| *sign == ".") {
            let is_import = matches!(source.token_text(place.statement.start), "import" | "from");
            return !is_import || before == Some("import") && place.statement.start + 1 < first;
        }
        let takes_any = match before {
            None | Some(":" | "," | "(" | "[" | "{") => true,
            Some("return" | "yield" | "assert" | "if" | "elif" | "while" | "else" | "with") => true,
            Some("in") => ends_header && source.token_text(place.statement.start) == "for",
            Some(sign) => is_assignment(sign),
        };
        takes_any
            && matches!(
                after,
                None | Some("," | ")" | "]" | "}" | ":" | "else" | "if")
            )
    }
}

/// Also the sign of a keyword argument or a default, and `+=`.
fn is_assignment(sign: &str) -> bool {
    sign.ends_with('=') && !matches!(sign, "==" | "!=" | "<=" | ">=")
}
