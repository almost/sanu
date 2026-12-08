use std::ops::Range;

/// How to read what is between the quotes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rules {
    /// A backslash is only a backslash.
    raw: bool,
    /// A brace is written twice.
    format: bool,
    hex: HexEscapes,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum HexEscapes {
    #[default]
    None,
    Bytes,
    Unicode,
}

/// How long the prefix with the opening quotes is, how long the closing quotes
/// are, and how to read what is between them.
pub fn marks(string: &str, python_literals: bool) -> (usize, usize, Rules) {
    let prefix = prefix(string);
    let quoted = &string[prefix.len()..];
    let quotes = if quoted.starts_with("\"\"\"") || quoted.starts_with("'''") {
        3
    } else {
        1
    };
    let rules = Rules {
        raw: prefix.contains(['r', 'R']),
        format: prefix.contains(['f', 'F', 't', 'T']),
        hex: if !python_literals {
            HexEscapes::None
        } else if prefix.contains(['b', 'B']) {
            HexEscapes::Bytes
        } else {
            HexEscapes::Unicode
        },
    };
    (prefix.len() + quotes, quotes, rules)
}

fn prefix(string: &str) -> &str {
    let letters = string.bytes().take_while(u8::is_ascii_alphabetic).count();
    &string[..letters]
}

/// Whether two strings may start the same string. Joining `"a" f"{b}"` gives
/// `f"a{b}"`, so an `f` may come or go here. The syntax tree sees it if it matters.
pub fn same_prefix(a: &str, b: &str, python_literals: bool) -> bool {
    let [a, b] = [a, b].map(|text| {
        let prefix = prefix(text);
        if python_literals && matches!(prefix, "u" | "U") {
            ""
        } else {
            prefix
        }
    });
    let without_f = |prefix: &str| prefix.replace(['f', 'F'], "");
    let one_has_f = a.contains(['f', 'F']) != b.contains(['f', 'F']);
    a == b || one_has_f && without_f(a) == without_f(b)
}

/// Ruff adds a zero when a decimal point has no fraction.
pub fn same_number(a: &str, b: &str, python_literals: bool) -> bool {
    a.eq_ignore_ascii_case(b) || python_literals && (fills_fraction(a, b) || fills_fraction(b, a))
}

fn fills_fraction(short: &str, long: &str) -> bool {
    if short.len() + 1 != long.len() {
        return false;
    }
    let Some(dot) = short.find('.') else {
        return false;
    };
    let after = dot + 1;
    let suffix = &short[after..];
    (suffix.is_empty() || suffix.starts_with(['e', 'E', 'j', 'J']))
        && long
            .get(..after)
            .is_some_and(|head| short[..after].eq_ignore_ascii_case(head))
        && long[after..]
            .strip_prefix('0')
            .is_some_and(|tail| suffix.eq_ignore_ascii_case(tail))
}

/// Pairs up the name of a property with itself, where either may have quotes.
pub fn shared_property(a: &str, b: &str) -> Option<Vec<(Range<usize>, Range<usize>)>> {
    let inside = |text: &str| {
        let quotes = usize::from(text.starts_with(['"', '\'']));
        quotes..text.len() - quotes
    };
    let (x, y) = (inside(a), inside(b));
    if x.start != y.start {
        return (a[x.clone()] == b[y.clone()]).then(|| vec![(x, y)]);
    }
    let rules = Rules::default();
    let shared = shared(&a[x.clone()], rules, &b[y.clone()], rules)?;
    let mut pairs = vec![(0..x.start, 0..y.start)];
    for (i, j) in shared {
        pairs.push((
            x.start + i.start..x.start + i.end,
            y.start + j.start..y.start + j.end,
        ));
    }
    let ends = pairs.last().map(|(i, j)| (i.end, j.end));
    pairs.push((x.end..a.len(), y.end..b.len()));
    pairs.retain(|(i, _)| !i.is_empty());
    (ends == Some((x.end, y.end))).then_some(pairs)
}

/// Pairs up the start of two texts until one of them ends. None when they differ.
pub fn shared(
    a: &str,
    a_rules: Rules,
    b: &str,
    b_rules: Rules,
) -> Option<Vec<(Range<usize>, Range<usize>)>> {
    let mut pairs: Vec<(Range<usize>, Range<usize>)> = vec![];
    let (mut i, mut j) = (0, 0);
    let mut last_is_same = false;
    while i < a.len() && j < b.len() {
        let (a_length, a_unit) = unit(&a[i..], a_rules);
        let (b_length, b_unit) = unit(&b[j..], b_rules);
        if a_unit != b_unit {
            return None;
        }
        let is_same = a[i..i + a_length] == b[j..j + b_length];
        match pairs.last_mut() {
            Some((x, y)) if is_same && last_is_same => {
                x.end += a_length;
                y.end += b_length;
            }
            _ => pairs.push((i..i + a_length, j..j + b_length)),
        }
        last_is_same = is_same;
        i += a_length;
        j += b_length;
    }
    Some(pairs)
}

/// A quote and an escaped quote are the same unit, and so are a brace and a
/// doubled one. Python hex escapes may change the case of their digits.
#[derive(PartialEq, Eq)]
enum Unit<'a> {
    Char(char),
    Escape(&'a str),
    HexEscape(char, u32),
}

fn unit(text: &str, rules: Rules) -> (usize, Unit<'_>) {
    let mut chars = text.chars();
    let first = chars.next().unwrap_or_default();
    let next = chars.next();
    match (first, next) {
        ('\\', _) if rules.raw => (1, Unit::Char('\\')),
        ('\\', Some(quote @ ('"' | '\''))) => (2, Unit::Char(quote)),
        ('\\', Some('N')) if text[2..].starts_with('{') => {
            let length = text.find('}').map_or(text.len(), |end| end + 1);
            (length, Unit::Escape(&text[..length]))
        }
        // The brace is a unit of its own, as joining may double it.
        ('\\', None | Some('{' | '}')) => (1, Unit::Escape("\\")),
        ('\\', Some(next)) => {
            if let Some((length, value)) = hex_escape(text, next, rules.hex) {
                return (length, Unit::HexEscape(next, value));
            }
            let length = 1 + next.len_utf8();
            (length, Unit::Escape(&text[..length]))
        }
        ('{', Some('{')) | ('}', Some('}')) if rules.format => (2, Unit::Char(first)),
        _ => (first.len_utf8(), Unit::Char(first)),
    }
}

fn hex_escape(text: &str, kind: char, escapes: HexEscapes) -> Option<(usize, u32)> {
    let digits = match (kind, escapes) {
        ('x', HexEscapes::Bytes | HexEscapes::Unicode) => 2,
        ('u', HexEscapes::Unicode) => 4,
        ('U', HexEscapes::Unicode) => 8,
        _ => return None,
    };
    let length = 2 + digits;
    let digits = text.get(2..length)?;
    if !digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    u32::from_str_radix(digits, 16)
        .ok()
        .map(|value| (length, value))
}
