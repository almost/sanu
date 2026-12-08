use super::docstring;
use crate::blocks::{self, Node};
use crate::source::{BlockKind, Kind, Source};
use ruff_python_ast::{ExceptHandler, Stmt};
use ruff_text_size::Ranged;
use std::ops::Range;

/// The statements inside another, and where the clause that holds them starts.
pub struct Body<'a> {
    pub statements: &'a [Stmt],
    clause: Clause,
}

enum Clause {
    /// The statement itself, as for the body of an `if`.
    Own,
    At(usize),
    /// Ruff does not say where an `else` or `finally` starts. It is the first
    /// code after the body before it.
    AfterLast,
}

/// The bodies of a compound statement, in order.
pub fn bodies(statement: &Stmt) -> Vec<Body<'_>> {
    let mut bodies = match statement {
        Stmt::FunctionDef(function) => vec![Body::new(Clause::Own, &function.body)],
        Stmt::ClassDef(class) => vec![Body::new(Clause::Own, &class.body)],
        Stmt::With(with) => vec![Body::new(Clause::Own, &with.body)],
        Stmt::For(each) => vec![
            Body::new(Clause::Own, &each.body),
            Body::new(Clause::AfterLast, &each.orelse),
        ],
        Stmt::While(each) => vec![
            Body::new(Clause::Own, &each.body),
            Body::new(Clause::AfterLast, &each.orelse),
        ],
        Stmt::If(choice) => {
            let mut bodies = vec![Body::new(Clause::Own, &choice.body)];
            for clause in &choice.elif_else_clauses {
                bodies.push(Body::new(Clause::at(clause), &clause.body));
            }
            bodies
        }
        Stmt::Match(choice) => {
            let cases = choice.cases.iter();
            cases
                .map(|case| Body::new(Clause::at(case), &case.body))
                .collect()
        }
        Stmt::Try(attempt) => {
            let mut bodies = vec![Body::new(Clause::Own, &attempt.body)];
            for ExceptHandler::ExceptHandler(clause) in &attempt.handlers {
                bodies.push(Body::new(Clause::at(clause), &clause.body));
            }
            bodies.push(Body::new(Clause::AfterLast, &attempt.orelse));
            bodies.push(Body::new(Clause::AfterLast, &attempt.finalbody));
            bodies
        }
        _ => vec![],
    };
    // There may be no `else`, and a syntax error can leave any body empty.
    bodies.retain(|body| !body.statements.is_empty());
    bodies
}

impl Body<'_> {
    fn new(clause: Clause, statements: &[Stmt]) -> Body<'_> {
        Body { statements, clause }
    }
}

impl Clause {
    fn at(node: &impl Ranged) -> Clause {
        Clause::At(node.start().to_usize())
    }
}

/// Adds the blocks, and marks the docstrings, which only the tree can tell.
pub fn add(source: &mut Source, module: &[Stmt]) {
    let mut found = Found {
        source,
        nodes: vec![],
        docstrings: docstring(module).into_iter().collect(),
    };
    found.statements(module, None);
    let Found {
        nodes, docstrings, ..
    } = found;
    blocks::build(source, nodes);
    for start in docstrings {
        let token = source.token_at(start);
        source.tokens[token].kind = Kind::Docstring;
    }
}

struct Found<'a> {
    source: &'a Source,
    nodes: Vec<Node>,
    docstrings: Vec<usize>,
}

impl Found<'_> {
    fn statements(&mut self, statements: &[Stmt], parent: Option<usize>) {
        for statement in statements {
            self.statement(statement, parent);
        }
    }

    fn statement(&mut self, statement: &Stmt, parent: Option<usize>) {
        let bodies = bodies(statement);
        if let Stmt::FunctionDef(_) | Stmt::ClassDef(_) = statement {
            let start = bodies.first().and_then(|body| docstring(body.statements));
            self.docstrings.extend(start);
        }

        let tokens = self.start(statement)..self.end(statement);
        let inside = match bodies.first() {
            None => tokens.end,
            Some(body) => match body.clause {
                Clause::At(start) => self.source.token_at(start),
                _ => self.start(&body.statements[0]),
            },
        };
        let own = self.push(BlockKind::Statement, tokens.clone(), inside, parent);

        let mut last_end = tokens.start;
        for body in &bodies {
            let first = self.start(&body.statements[0]);
            let end = self.end(&body.statements[body.statements.len() - 1]);
            let clause = match body.clause {
                Clause::Own => None,
                Clause::At(start) => Some(self.source.token_at(start)),
                Clause::AfterLast => Some(self.code_after(last_end)),
            };
            let holder = match clause {
                None => own,
                Some(start) => self.push(BlockKind::Clause, start..end, first, Some(own)),
            };
            self.statements(body.statements, Some(holder));
            last_end = end;
        }
    }

    /// Adds a node over these tokens, whose body starts at the token `body`.
    fn push(
        &mut self,
        kind: BlockKind,
        tokens: Range<usize>,
        body: usize,
        parent: Option<usize>,
    ) -> usize {
        let bytes = self.byte(tokens.start)..self.byte(tokens.end);
        let body = self.byte(body);
        self.nodes.push(Node {
            kind,
            bytes,
            body,
            parent,
        });
        self.nodes.len() - 1
    }

    /// Where a token starts, or the end of the text for the token after the last.
    fn byte(&self, token: usize) -> usize {
        match self.source.tokens.get(token) {
            Some(token) => token.range.start,
            None => self.source.text.len(),
        }
    }

    fn start(&self, node: &impl Ranged) -> usize {
        self.source.token_at(node.start().to_usize())
    }

    fn end(&self, node: &impl Ranged) -> usize {
        self.source.token_at(node.end().to_usize())
    }

    fn code_after(&self, mut token: usize) -> usize {
        while token < self.source.tokens.len()
            && (self.source.tokens[token].kind == Kind::Comment
                || self.source.token_text(token) == ";")
        {
            token += 1;
        }
        token
    }
}
