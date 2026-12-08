"""Say what the licences of everything we bring in mean for a release.

A summary from a small table, not legal advice. It knows only the licences below
and treats the whole program as one work.
"""

import re

from upstream import Failure

# What we could release the program under, freest first.
ANY, SOURCE, GPL2, GPL3, AGPL3 = range(5)

VERDICTS = {
    ANY: "Any licence would do, with the notices file.",
    SOURCE: "Any licence would do, with the notices file, if we also give out the source of the parts below "
            "and let people put their own versions of them in.",
    GPL2: "A release would have to be GPL-2.0.",
    GPL3: "A release would have to be GPL-3.0.",
    AGPL3: "A release would have to be AGPL-3.0.",
}

# Which of those each licence allows its code to be part of.
PERMISSIVE = {ANY, SOURCE, GPL2, GPL3, AGPL3}
ALLOWS = {
    **dict.fromkeys(["MIT", "MIT-0", "BSD-2-Clause", "BSD-3-Clause", "0BSD", "ISC", "Zlib", "BSL-1.0", "Unicode-3.0",
                     "Unicode-DFS-2016", "SunPro", "Unlicense", "CC0-1.0", "Apache-2.0 WITH LLVM-exception"],
                    PERMISSIVE),
    "Apache-2.0": PERMISSIVE - {GPL2},
    # Attribution only. Its one use here is an example that no build compiles (see the crossbeam-channel notice).
    "CC-BY-3.0": PERMISSIVE,
    **dict.fromkeys(["MPL-2.0", "LGPL-2.1-only", "LGPL-2.1-or-later"], {SOURCE, GPL2, GPL3, AGPL3}),
    **dict.fromkeys(["LGPL-3.0-only", "LGPL-3.0-or-later"], {SOURCE, GPL3, AGPL3}),
    "GPL-2.0-only": {GPL2},
    "GPL-2.0-or-later": {GPL2, GPL3, AGPL3},
    **dict.fromkeys(["GPL-3.0-only", "GPL-3.0-or-later"], {GPL3, AGPL3}),
    **dict.fromkeys(["AGPL-3.0-only", "AGPL-3.0-or-later"], {AGPL3}),
}


def choices(expression):
    """Turn an SPDX expression into the sets of licences that would each satisfy it."""
    tokens = re.findall(r"[()]|[^\s()]+", expression.replace("/", " OR "))

    def either():
        found = both()
        while tokens and tokens[0] == "OR":
            tokens.pop(0)
            found = found + both()
        return found

    def both():
        found = one()
        while tokens and tokens[0] == "AND":
            tokens.pop(0)
            right = one()
            found = [a | b for a in found for b in right]
        return found

    def one():
        token = tokens.pop(0) if tokens else ""
        if token == "(":
            found = either()
            if not tokens or tokens.pop(0) != ")":
                raise Failure(f"{expression!r} lacks a closing bracket")
            return found
        if token in ("", ")", "AND", "OR", "WITH"):
            raise Failure(f"{expression!r} is not an SPDX expression")
        if tokens[:1] == ["WITH"] and len(tokens) > 1:
            tokens.pop(0)
            token += " WITH " + tokens.pop(0)
        return [frozenset([token])]

    found = either()
    if tokens:
        raise Failure(f"{expression!r} is not an SPDX expression")
    return found


def allowed(expression, licences):
    """Whether some choice in the expression uses only these licences."""
    return any(choice <= set(licences) for choice in choices(expression))


def release(parts):
    """Take (name, SPDX expression) pairs. Return (whether a release is possible, lines to print)."""
    fits, unknown = [], []
    for name, expression in parts:
        known = [choice for choice in choices(expression) if choice <= ALLOWS.keys()]
        if known:
            ways = set().union(*(set.intersection(*(ALLOWS[licence] for licence in choice)) for choice in known))
            fits.append((name, expression, ways))
        else:
            unknown.append(f"{name}: we have no rule for {expression}. Ask the maintainer, then add it to lib/release.py.")
    if unknown:
        return False, unknown

    alone = [f"{name}: {expression} asks for things that no one release can meet. Ask the maintainer."
             for name, expression, ways in fits if not ways]
    if alone:
        return False, alone

    possible = PERMISSIVE.intersection(*(ways for _, _, ways in fits))
    if not possible:
        # The table has no set of licences that clash only as three or more.
        clashes = {f"{name} ({expression})": [f"{n} ({e})" for n, e, other in fits if not ways & other]
                   for name, expression, ways in fits}
        worst = max(clashes, key=lambda part: len(clashes[part]))
        return False, [f"No release is possible: {worst} cannot go together with {', '.join(clashes[worst])}. "
                       "Replace one side, or ask the maintainer."]
    best = min(possible)
    lines = [VERDICTS[best]]
    if best != ANY:
        lines += [f"  because of {name} ({expression})" for name, expression, ways in fits if ANY not in ways]
    return True, lines
