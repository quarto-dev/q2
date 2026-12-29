/*
 * normalize.rs
 * Copyright (c) 2026 Posit, PBC
 */

//! CST → [`MathAst`](crate::ast) normalization.
//!
//! Walks mitex's tree with the reader's span side table and the spec's
//! semantics and produces the writer-facing tree. Every rule here has a
//! fixture snapshot and a structural test in
//! `tests/integration/normalize.rs`; the rules themselves are listed in the
//! plan's Phase 1 design section. Nothing in this pass aborts: unknown or
//! malformed input becomes an [`NodeKind::Error`] plus a [`Problem`], and the
//! seam decides whether to emit the partial tree or fall back to verbatim TeX.

use std::collections::HashMap;
use std::ops::Range;

use mitex_parser::syntax::{SyntaxKind, SyntaxNode, SyntaxToken};
use rowan::NodeOrToken;

use crate::ast::{Node, NodeKind};
use crate::reader::{Parsed, parse};
use crate::spec::{Class, EnvLayout, LimLoc, ScriptsOp, Semantics, Spec, Variant};
use crate::split::split_run;

/// Space on each side of a [`Semantics::BinOp`]: TeX's 5mu, the width the
/// spec gives `\;`.
const BIN_OP_SPACE_EM: f32 = 0.2778;

/// amsmath's spaces around the `\mod` family: before it in display and in
/// other styles, and 6mu after the word.
const MOD_DISPLAY_EM: f32 = 1.0;
const MOD_TEXT_EM: f32 = 0.6667;
const POD_TEXT_EM: f32 = 0.4444;
const MOD_AFTER_EM: f32 = 0.3333;

/// Inline or display math. Only the space before `\mod` depends on it here
/// (limit placement is resolved by the writers), but the seam always knows the
/// mode and the writers need it, so it travels with the tree.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Inline,
    Display,
}

/// Categories of things the normalizer could not fully accept. The seam
/// maps each to a `Q-22-*` code.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProblemKind {
    UnknownCommand,
    UnknownEnvironment,
    EnvironmentMismatch,
    ArityMismatch,
    UnbalancedBrace,
    UnbalancedDelimiter,
    DoubleScript,
    ExpansionLimit,
    Unsupported,
    RaggedRows,
    IgnoredLimits,
    Dropped,
    Syntax,
}

/// One thing worth telling the author, with its span in the math text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    pub kind: ProblemKind,
    pub message: String,
    pub span: Option<Range<usize>>,
}

/// Result of [`normalize`].
#[derive(Debug, Clone)]
pub struct Normalized {
    pub mode: Mode,
    /// The math text the tree was built from; every node span indexes it.
    /// Writers that annotate their output with the source (MathML's
    /// `<annotation encoding="application/x-tex">`) read it from here.
    pub text: String,
    /// Always a `Row` spanning the whole text.
    pub root: Node,
    pub problems: Vec<Problem>,
}

/// Parse and normalize the body of a math node.
pub fn normalize(text: &str, mode: Mode, spec: &Spec) -> Normalized {
    let parsed = parse(text, spec);
    let mut n = Normalizer::new(text, mode, &parsed, spec);
    let mut items = Vec::new();
    n.items_into(parsed.root.children_with_tokens(), &mut items);
    let root = Node::new(NodeKind::Row(items), Some(0..text.len()));
    Normalized {
        mode,
        text: text.to_string(),
        root,
        problems: n.problems,
    }
}

struct Normalizer<'a> {
    text: &'a str,
    mode: Mode,
    spec: &'a Spec,
    /// Leaf index by the token's start offset in the (macro-expanded) tree
    /// text; see [`Parsed::spans`].
    leaf_index: HashMap<u32, usize>,
    spans: &'a [Option<Range<usize>>],
    problems: Vec<Problem>,
}

/// Union of two optional spans.
fn join(a: Option<Range<usize>>, b: Option<Range<usize>>) -> Option<Range<usize>> {
    match (a, b) {
        (Some(a), Some(b)) => Some(a.start.min(b.start)..a.end.max(b.end)),
        (Some(a), None) | (None, Some(a)) => Some(a),
        (None, None) => None,
    }
}

/// A `Sym` made only of prime marks (`′`, `″`, `‴`, `⁗`).
fn is_prime(node: &Node) -> bool {
    matches!(&node.kind, NodeKind::Sym(t) if !t.is_empty() && t.chars().all(|c| matches!(c, '′' | '″' | '‴' | '⁗')))
}

/// How many primes a prime `Sym` stands for.
fn prime_count(node: &Node) -> usize {
    match &node.kind {
        NodeKind::Sym(t) => t
            .chars()
            .map(|c| match c {
                '′' => 1,
                '″' => 2,
                '‴' => 3,
                '⁗' => 4,
                _ => 0,
            })
            .sum(),
        _ => 0,
    }
}

/// The glyph for `n` primes: Unicode has single to quadruple, longer runs
/// spell out the rest.
fn prime_glyph(n: usize) -> String {
    match n {
        0 => String::new(),
        1 => "′".to_string(),
        2 => "″".to_string(),
        3 => "‴".to_string(),
        4 => "⁗".to_string(),
        more => "⁗".to_string() + &prime_glyph(more - 4),
    }
}

fn span_of_nodes(nodes: &[Node]) -> Option<Range<usize>> {
    nodes.iter().fold(None, |acc, n| join(acc, n.span.clone()))
}

fn is_whitespace_kind(kind: SyntaxKind) -> bool {
    matches!(
        kind,
        SyntaxKind::TokenWhiteSpace | SyntaxKind::TokenLineBreak | SyntaxKind::TokenComment
    )
}

impl<'a> Normalizer<'a> {
    fn new(text: &'a str, mode: Mode, parsed: &'a Parsed, spec: &'a Spec) -> Self {
        let mut leaf_index = HashMap::new();
        let mut i = 0usize;
        index_tokens(&parsed.root, &mut leaf_index, &mut i);
        Normalizer {
            text,
            mode,
            spec,
            leaf_index,
            spans: &parsed.spans,
            problems: Vec::new(),
        }
    }

    fn problem(
        &mut self,
        kind: ProblemKind,
        message: impl Into<String>,
        span: Option<Range<usize>>,
    ) {
        self.problems.push(Problem {
            kind,
            message: message.into(),
            span,
        });
    }

    // -- spans ---------------------------------------------------------------

    fn token_span(&self, tok: &SyntaxToken) -> Option<Range<usize>> {
        let start: u32 = tok.text_range().start().into();
        self.leaf_index
            .get(&start)
            .and_then(|i| self.spans.get(*i).cloned().flatten())
    }

    /// Union of the spans of every token under `node`.
    fn node_span(&self, node: &SyntaxNode) -> Option<Range<usize>> {
        let mut acc = None;
        for el in node.descendants_with_tokens() {
            if let NodeOrToken::Token(t) = el {
                acc = join(acc, self.token_span(&t));
            }
        }
        acc
    }

    /// Extend a span over syntax mitex drops around it: `\begin{`/`\end{`
    /// before, `}` after.
    fn extend_over_env_syntax(&self, span: Option<Range<usize>>) -> Option<Range<usize>> {
        let mut r = span?;
        for prefix in ["\\begin{", "\\end{"] {
            if self.text[..r.start].ends_with(prefix) {
                r.start -= prefix.len();
                break;
            }
        }
        if self.text[r.end..].starts_with('}') {
            r.end += 1;
        }
        Some(r)
    }

    fn verbatim(&self, span: &Option<Range<usize>>, fallback: &str) -> String {
        match span {
            Some(r) => self.text[r.clone()].to_string(),
            None => fallback.to_string(),
        }
    }

    fn error(
        &mut self,
        kind: ProblemKind,
        message: &str,
        span: Option<Range<usize>>,
        verbatim: String,
    ) -> Node {
        self.problem(kind, message, span.clone());
        Node::new(
            NodeKind::Error {
                message: message.to_string(),
                verbatim,
            },
            span,
        )
    }

    /// A `{` group that mitex closed at end of input: keep its content and
    /// append an error so the seam falls back to verbatim TeX.
    fn unclosed_group(&mut self, row: Node, span: Option<Range<usize>>) -> Node {
        let verbatim = self.verbatim(&span, "{");
        let err = self.error(
            ProblemKind::UnbalancedBrace,
            "unclosed `{`",
            span.clone(),
            verbatim,
        );
        let mut items = match row.kind {
            NodeKind::Row(items) => items,
            other => vec![Node::new(other, row.span)],
        };
        items.push(err);
        Node::new(NodeKind::Row(items), span)
    }

    // -- sequences -----------------------------------------------------------

    /// Normalize a sequence of siblings into `out`, flattening nested rows
    /// that only exist for grouping.
    fn items_into(
        &mut self,
        children: impl Iterator<Item = NodeOrToken<SyntaxNode, SyntaxToken>>,
        out: &mut Vec<Node>,
    ) {
        for child in children {
            match child {
                NodeOrToken::Token(t) => {
                    if let Some(node) = self.token(&t) {
                        out.push(node);
                    }
                }
                NodeOrToken::Node(n) if n.kind() == SyntaxKind::ItemText => {
                    // A lexical grouping of words and spaces, not a scope.
                    self.items_into(n.children_with_tokens(), out);
                }
                NodeOrToken::Node(n) if n.kind() == SyntaxKind::ItemAttachComponent => {
                    self.attach(&n, out);
                }
                NodeOrToken::Node(n) => {
                    if let Some(node) = self.node(&n) {
                        out.push(node);
                    }
                }
            }
        }
    }

    /// A row from a sequence of siblings, spanning `span` (or its items).
    fn row_from(
        &mut self,
        children: impl Iterator<Item = NodeOrToken<SyntaxNode, SyntaxToken>>,
        span: Option<Range<usize>>,
    ) -> Node {
        let mut items = Vec::new();
        self.items_into(children, &mut items);
        let span = span.or_else(|| span_of_nodes(&items));
        Node::new(NodeKind::Row(items), span)
    }

    /// A single node for an argument-like syntax node: a brace group becomes
    /// a `Row` of its content, anything else its own normalized form.
    fn operand(&mut self, node: &SyntaxNode) -> Node {
        match node.kind() {
            SyntaxKind::ClauseArgument => {
                // An argument clause wraps exactly one item (or a bare token).
                // A brace/bracket group loses its delimiters here.
                // A greedy command's clause (`\color{blue} x`) holds the
                // group *and* everything after it; only a lone group is
                // unwrapped.
                let span = self.node_span(node);
                let mut nodes = node.children();
                let sole_group = match (nodes.next(), nodes.next()) {
                    (Some(g), None)
                        if matches!(
                            g.kind(),
                            SyntaxKind::ItemCurly | SyntaxKind::ItemBracket | SyntaxKind::ItemParen
                        ) =>
                    {
                        Some(g)
                    }
                    _ => None,
                };
                if let Some(group) = sole_group {
                    let inner = self.operand(&group);
                    return Node::new(inner.kind, span);
                }
                let mut items = Vec::new();
                self.items_into(node.children_with_tokens(), &mut items);
                unwrap_single(items, span)
            }
            SyntaxKind::ItemCurly | SyntaxKind::ItemBracket | SyntaxKind::ItemParen => {
                let span = self.node_span(node);
                let inner = node
                    .children_with_tokens()
                    .filter(|c| !is_brace_token(c, node.kind()));
                let row = self.row_from(inner, None);
                if node.kind() == SyntaxKind::ItemCurly && !has_closing_brace(node) {
                    return self.unclosed_group(row, span);
                }
                Node::new(row.kind, span)
            }
            _ => self
                .node(node)
                .unwrap_or_else(|| Node::new(NodeKind::Row(vec![]), self.node_span(node))),
        }
    }

    // -- tokens --------------------------------------------------------------

    fn token(&mut self, t: &SyntaxToken) -> Option<Node> {
        use SyntaxKind::*;
        let span = self.token_span(t);
        let text = t.text();
        let node = match t.kind() {
            TokenWhiteSpace | TokenLineBreak | TokenComment => return None,
            TokenWord | TokenComma | TokenSlash | TokenAsterisk | TokenAtSign | TokenHash
            | TokenSemicolon | TokenDitto | TokenLBracket | TokenRBracket | TokenLParen
            | TokenRParen => Node::new(NodeKind::Run(text.to_string()), span),
            TokenTilde => Node::new(NodeKind::Sym("\u{a0}".to_string()), span),
            TokenApostrophe => Node::new(NodeKind::Sym("′".to_string()), span),
            TokenCaret | TokenUnderscore => {
                // A script operator that did not attach to anything.
                Node::new(NodeKind::Run(text.to_string()), span)
            }
            TokenLBrace | TokenRBrace => {
                let verbatim = text.to_string();
                return Some(self.error(
                    ProblemKind::UnbalancedBrace,
                    "unbalanced brace",
                    span,
                    verbatim,
                ));
            }
            TokenAmpersand => {
                // Only meaningful inside an environment, where `env` consumes
                // it before we get here.
                let verbatim = text.to_string();
                return Some(self.error(
                    ProblemKind::Syntax,
                    "alignment `&` outside an environment",
                    span,
                    verbatim,
                ));
            }
            TokenDollar | TokenBeginMath | TokenEndMath => return None,
            // mitex emits `\\` as a *token* of kind ItemNewLine.
            ItemNewLine => Node::new(NodeKind::Break, span),
            TokenCommandSym => return self.command(&text[1..], span.clone(), &[], span),
            TokenError => {
                let message = text.to_string();
                let kind = match message.as_str() {
                    "invalid number of arguments" => ProblemKind::ArityMismatch,
                    "macro expansion limit exceeded" => ProblemKind::ExpansionLimit,
                    "unmatched environment" | "invalid environment" => {
                        ProblemKind::EnvironmentMismatch
                    }
                    _ => ProblemKind::Syntax,
                };
                let verbatim = self.verbatim(&span, &message);
                return Some(self.error(kind, &message, span, verbatim));
            }
            ClauseCommandName => {
                // Handled by the enclosing ItemCmd; a bare one is a command
                // without arguments that mitex left at this level.
                return self.command(&text[1..], span.clone(), &[], span);
            }
            _ => Node::new(NodeKind::Run(text.to_string()), span),
        };
        Some(node)
    }

    // -- nodes ---------------------------------------------------------------

    fn node(&mut self, n: &SyntaxNode) -> Option<Node> {
        use SyntaxKind::*;
        match n.kind() {
            ItemText | ItemFormula | ScopeRoot => {
                let span = self.node_span(n);
                let mut items = Vec::new();
                self.items_into(n.children_with_tokens(), &mut items);
                Some(unwrap_single(items, span))
            }
            ItemCurly => {
                let span = self.node_span(n);
                let inner = n
                    .children_with_tokens()
                    .filter(|c| !is_brace_token(c, ItemCurly));
                let row = self.row_from(inner, None);
                if !has_closing_brace(n) {
                    return Some(self.unclosed_group(row, span));
                }
                Some(Node::new(row.kind, span))
            }
            ItemBracket | ItemParen => {
                // Bare `[…]` / `(…)`: keep the brackets as runs.
                let span = self.node_span(n);
                let mut items = Vec::new();
                self.items_into(n.children_with_tokens(), &mut items);
                Some(Node::new(NodeKind::Row(items), span))
            }
            ItemCmd => Some(self.cmd(n)),
            ItemAttachComponent => {
                let mut items = Vec::new();
                self.attach(n, &mut items);
                Some(unwrap_single(items, self.node_span(n)))
            }
            ItemLR => Some(self.left_right(n)),
            ItemEnv => Some(self.env(n)),
            ItemNewLine => Some(Node::new(NodeKind::Break, self.node_span(n))),
            ItemBegin | ItemEnd => {
                // A stray `\begin`/`\end` outside a well-formed environment.
                let span = self.extend_over_env_syntax(self.node_span(n));
                let verbatim = self.verbatim(&span, "");
                Some(self.error(
                    ProblemKind::EnvironmentMismatch,
                    "stray environment delimiter",
                    span,
                    verbatim,
                ))
            }
            ItemBlockComment | ItemTypstCode => None,
            ClauseArgument | ClauseLR => {
                let span = self.node_span(n);
                let mut items = Vec::new();
                self.items_into(n.children_with_tokens(), &mut items);
                Some(unwrap_single(items, span))
            }
            _ => {
                let span = self.node_span(n);
                let mut items = Vec::new();
                self.items_into(n.children_with_tokens(), &mut items);
                Some(unwrap_single(items, span))
            }
        }
    }

    // -- commands ------------------------------------------------------------

    fn cmd(&mut self, n: &SyntaxNode) -> Node {
        let name_tok = n
            .children_with_tokens()
            .filter_map(|c| c.into_token())
            .find(|t| t.kind() == SyntaxKind::ClauseCommandName);
        let span = self.node_span(n);
        let Some(name_tok) = name_tok else {
            let verbatim = self.verbatim(&span, "");
            return self.error(
                ProblemKind::Syntax,
                "command without a name",
                span,
                verbatim,
            );
        };
        let name = name_tok.text()[1..].to_string();
        let name_span = self.token_span(&name_tok);
        let args: Vec<SyntaxNode> = n
            .children()
            .filter(|c| c.kind() == SyntaxKind::ClauseArgument)
            .collect();
        self.command(&name, name_span, &args, span)
            .unwrap_or_else(|| Node::new(NodeKind::Row(vec![]), None))
    }

    /// Interpret command `name` with its argument clauses.
    fn command(
        &mut self,
        name: &str,
        name_span: Option<Range<usize>>,
        args: &[SyntaxNode],
        span: Option<Range<usize>>,
    ) -> Option<Node> {
        let Some(sem) = self.spec.semantics(name).cloned() else {
            let verbatim = self.verbatim(&name_span, name);
            let err = self.error(
                ProblemKind::UnknownCommand,
                &format!("unknown command `\\{name}`"),
                name_span,
                verbatim,
            );
            // Lenient parse: any argument mitex bound stays as content.
            let mut items = vec![err];
            for a in args {
                items.push(self.operand(a));
            }
            return Some(unwrap_single(items, span));
        };
        let mut operands: Vec<Node> = args.iter().map(|a| self.operand(a)).collect();
        let full_span = join(span.clone(), span_of_nodes(&operands));
        let node = match sem {
            Semantics::Sym { text, class } => {
                let sym = Node::new(NodeKind::Sym(text), name_span.clone());
                match class {
                    None => sym,
                    Some(class) => class_node(class, sym, name_span),
                }
            }
            Semantics::Class { class } => {
                let Some(body) = take_op(&mut operands, 0) else {
                    return Some(self.arity_error(name, full_span));
                };
                // The writers set an operator's name upright.
                let body = if class == Class::Op {
                    let span = body.span.clone();
                    let kind = NodeKind::Style {
                        variant: Variant::Roman,
                        body: Box::new(body),
                    };
                    Node::new(kind, span)
                } else {
                    body
                };
                class_node(class, body, full_span)
            }
            Semantics::Mod { word, parens } => {
                let before = match (self.mode, parens) {
                    (Mode::Display, _) => MOD_DISPLAY_EM,
                    (Mode::Inline, true) => POD_TEXT_EM,
                    (Mode::Inline, false) => MOD_TEXT_EM,
                };
                let at_name = |kind| Node::new(kind, name_span.clone());
                let mut parts = vec![at_name(NodeKind::Space(before))];
                if parens {
                    parts.push(at_name(NodeKind::Sym("(".to_string())));
                }
                if word {
                    parts.push(at_name(NodeKind::Text {
                        variant: Variant::Roman,
                        text: "mod".to_string(),
                    }));
                    parts.push(at_name(NodeKind::Space(MOD_AFTER_EM)));
                }
                if parens {
                    let Some(arg) = take_op(&mut operands, 0) else {
                        return Some(self.arity_error(name, full_span));
                    };
                    match arg.kind {
                        NodeKind::Row(items) => parts.extend(items),
                        kind => parts.push(Node::new(kind, arg.span)),
                    }
                    parts.push(at_name(NodeKind::Sym(")".to_string())));
                }
                Node::new(NodeKind::Row(parts), full_span)
            }
            Semantics::Nary { text, limits } => {
                Node::new(NodeKind::Nary { text, limits }, name_span)
            }
            Semantics::Func {
                name: fname,
                limits,
            } => Node::new(
                NodeKind::Func {
                    name: fname,
                    limits,
                },
                name_span,
            ),
            Semantics::BinOp { name: op } => {
                // Explicit space, since the writers don't space a word the
                // way they space an operator character.
                let space = || Node::new(NodeKind::Space(BIN_OP_SPACE_EM), name_span.clone());
                let word = Node::new(
                    NodeKind::Text {
                        variant: Variant::Roman,
                        text: op,
                    },
                    name_span.clone(),
                );
                let parts = vec![space(), word, space()];
                Node::new(NodeKind::Row(parts), name_span)
            }
            Semantics::Frac { style } => {
                let (Some(num), Some(den)) = (take_op(&mut operands, 0), take_op(&mut operands, 1))
                else {
                    return Some(self.arity_error(name, full_span));
                };
                Node::new(
                    NodeKind::Frac {
                        style,
                        num: Box::new(num),
                        den: Box::new(den),
                    },
                    full_span,
                )
            }
            Semantics::Sqrt | Semantics::XArrow { .. } => {
                // Glob `{,b}t`: an optional bracket argument before the body.
                let (optional, body) = split_optional(args, &mut operands);
                let Some(body) = body else {
                    return Some(self.arity_error(name, full_span));
                };
                match sem {
                    Semantics::Sqrt => Node::new(
                        NodeKind::Sqrt {
                            degree: optional.map(Box::new),
                            body: Box::new(body),
                        },
                        full_span,
                    ),
                    Semantics::XArrow { text } => Node::new(
                        NodeKind::XArrow {
                            text,
                            above: Some(Box::new(body)),
                            below: optional.map(Box::new),
                        },
                        full_span,
                    ),
                    _ => unreachable!(),
                }
            }
            Semantics::Accent { text } => {
                let Some(body) = take_op(&mut operands, 0) else {
                    return Some(self.arity_error(name, full_span));
                };
                Node::new(
                    NodeKind::Accent {
                        text,
                        body: Box::new(body),
                    },
                    full_span,
                )
            }
            Semantics::Bar { pos } => {
                let Some(body) = take_op(&mut operands, 0) else {
                    return Some(self.arity_error(name, full_span));
                };
                Node::new(
                    NodeKind::Bar {
                        pos,
                        body: Box::new(body),
                    },
                    full_span,
                )
            }
            Semantics::GroupChr { text, pos } => {
                let Some(body) = take_op(&mut operands, 0) else {
                    return Some(self.arity_error(name, full_span));
                };
                Node::new(
                    NodeKind::GroupChr {
                        text,
                        pos,
                        body: Box::new(body),
                    },
                    full_span,
                )
            }
            Semantics::LimPos { pos } => {
                let (Some(annotation), Some(body)) =
                    (take_op(&mut operands, 0), take_op(&mut operands, 1))
                else {
                    return Some(self.arity_error(name, full_span));
                };
                Node::new(
                    NodeKind::LimPos {
                        pos,
                        annotation: Box::new(annotation),
                        body: Box::new(body),
                    },
                    full_span,
                )
            }
            Semantics::Style { variant } => {
                // Fixed-arity styles take one operand; greedy ones (`\bf`)
                // take everything mitex bound to them.
                let body = match operands.len() {
                    0 => return Some(self.arity_error(name, full_span)),
                    1 => take_op(&mut operands, 0).unwrap(),
                    _ => {
                        let items = std::mem::take(&mut operands);
                        let s = span_of_nodes(&items);
                        Node::new(NodeKind::Row(items), s)
                    }
                };
                Node::new(
                    NodeKind::Style {
                        variant,
                        body: Box::new(body),
                    },
                    full_span,
                )
            }
            Semantics::Text { variant } => {
                let Some(arg) = args.first() else {
                    return Some(self.arity_error(name, full_span));
                };
                let text = argument_text(arg);
                if name.starts_with("operatorname") {
                    // `\operatorname{argmax}`: an operator named by its
                    // argument (upright, function spacing) with its scripts
                    // beside it; the starred and `withlimits` forms put
                    // limits under and over.
                    let limits = if name == "operatorname" {
                        LimLoc::SubSup
                    } else {
                        LimLoc::UndOvr
                    };
                    return Some(Node::new(
                        NodeKind::Func {
                            name: text.trim().to_string(),
                            limits,
                        },
                        full_span,
                    ));
                }
                Node::new(NodeKind::Text { variant, text }, full_span)
            }
            Semantics::Space { em } => {
                // `\hspace{1em}`-style arguments override the default width.
                let em = args
                    .first()
                    .and_then(|a| parse_em(&argument_text(a)))
                    .unwrap_or(em);
                Node::new(NodeKind::Space(em), full_span)
            }
            Semantics::Phantom { h, v } => {
                let Some(body) = take_op(&mut operands, 0) else {
                    return Some(self.arity_error(name, full_span));
                };
                Node::new(
                    NodeKind::Phantom {
                        h,
                        v,
                        body: Box::new(body),
                    },
                    full_span,
                )
            }
            Semantics::Cancel => {
                let Some(body) = take_op(&mut operands, 0) else {
                    return Some(self.arity_error(name, full_span));
                };
                Node::new(NodeKind::Cancel(Box::new(body)), full_span)
            }
            Semantics::Not => {
                let Some(arg) = take_op(&mut operands, 0) else {
                    return Some(self.arity_error(name, full_span));
                };
                let negated = match single_text(&arg) {
                    Some(t) => format!("{t}\u{338}"),
                    None => {
                        let verbatim = self.verbatim(&full_span, name);
                        return Some(self.error(
                            ProblemKind::Unsupported,
                            "`\\not` applies to a single symbol",
                            full_span,
                            verbatim,
                        ));
                    }
                };
                Node::new(NodeKind::Sym(negated), full_span)
            }
            Semantics::Color => {
                let Some(color_arg) = args.first() else {
                    return Some(self.arity_error(name, full_span));
                };
                // `\textcolor{c}{x}` binds two clauses; greedy `\color{c} x`
                // binds one clause holding the color group and the rest.
                let color = argument_text(color_arg).trim().to_string();
                let mut body_items: Vec<Node> = if args.len() > 1 {
                    operands.drain(1..).collect()
                } else {
                    let rest = color_arg
                        .children_with_tokens()
                        .skip_while(|c| !matches!(c, NodeOrToken::Node(n) if n.kind() == SyntaxKind::ItemCurly))
                        .skip(1);
                    let mut items = Vec::new();
                    self.items_into(rest, &mut items);
                    items
                };
                let body_span = span_of_nodes(&body_items);
                let body = unwrap_single(std::mem::take(&mut body_items), body_span);
                Node::new(
                    NodeKind::Color {
                        color,
                        body: Box::new(body),
                    },
                    full_span,
                )
            }
            Semantics::Scripts { which } => {
                // `\limits` / `\nolimits`: the operand is the operator.
                let Some(base) = take_op(&mut operands, 0) else {
                    return Some(self.arity_error(name, full_span));
                };
                let target = match which {
                    ScriptsOp::Limits => LimLoc::UndOvr,
                    ScriptsOp::NoLimits => LimLoc::SubSup,
                    ScriptsOp::Sup | ScriptsOp::Sub => {
                        return Some(base);
                    }
                };
                let mut base = base;
                if !set_limits(&mut base, target) {
                    self.problem(
                        ProblemKind::IgnoredLimits,
                        format!("`\\{name}` applies to a big operator or function; ignored"),
                        name_span,
                    );
                }
                base.span = full_span;
                base
            }
            Semantics::Env { layout, delims, .. } => {
                // A command with environment semantics (`\substack{a \\ b}`):
                // its one argument holds the rows.
                let Some(arg) = take_op(&mut operands, 0) else {
                    return Some(self.arity_error(name, full_span));
                };
                let items = match arg.kind {
                    NodeKind::Row(items) => items,
                    other => vec![Node::new(other, arg.span)],
                };
                let rows = rows_from_breaks(items);
                let delims = match layout {
                    EnvLayout::Matrix => delims,
                    _ => None,
                };
                Node::new(
                    NodeKind::Matrix {
                        layout,
                        delims,
                        rows,
                    },
                    full_span,
                )
            }
            Semantics::Ignore => {
                if matches!(name, "hline" | "cline") {
                    self.problem(
                        ProblemKind::Dropped,
                        format!("`\\{name}` has no equivalent in a matrix; dropped"),
                        name_span,
                    );
                    return None;
                }
                // Greedy ignorables (`\displaystyle`) keep their content.
                if operands.is_empty() {
                    return None;
                }
                let items = std::mem::take(&mut operands);
                let s = span_of_nodes(&items);
                unwrap_single(items, s)
            }
            Semantics::Unsupported { why } => {
                let verbatim = self.verbatim(&full_span, name);
                self.error(
                    ProblemKind::Unsupported,
                    &format!("`\\{name}` is not supported: {why}"),
                    full_span,
                    verbatim,
                )
            }
        };
        Some(node)
    }

    fn arity_error(&mut self, name: &str, span: Option<Range<usize>>) -> Node {
        let verbatim = self.verbatim(&span, name);
        self.error(
            ProblemKind::ArityMismatch,
            &format!("`\\{name}` is missing an argument"),
            span,
            verbatim,
        )
    }

    // -- attachments ---------------------------------------------------------

    /// `ItemAttachComponent`: `[args(base)] (^|_) script`, nested to the
    /// left. Fold into one `Scripts`; a repeated `^` or `_` is an error that
    /// keeps the first.
    ///
    /// mitex's base is everything since the last attachable item, usually a
    /// whole run of text (`x = c` in `x = c_1`). A TeX script binds only to
    /// the symbol before it, so the last one becomes the base and the
    /// earlier ones go to `out` ahead of the `Scripts` node.
    fn attach(&mut self, n: &SyntaxNode, out: &mut Vec<Node>) {
        let mut span: Option<Range<usize>> = None;
        let mut base: Option<Node> = None;
        let mut op: Option<char> = None;
        let mut script_items: Vec<Node> = Vec::new();
        for child in n.children_with_tokens() {
            if let NodeOrToken::Node(c) = &child
                && c.kind() == SyntaxKind::ClauseArgument
                && op.is_none()
            {
                let mut items = Vec::new();
                self.items_into(c.children_with_tokens(), &mut items);
                base = items.pop().map(|last| {
                    let (rest, last) = split_last_symbol(last);
                    items.extend(rest);
                    last
                });
                out.append(&mut items);
                span = join(span, base.as_ref().and_then(|b| b.span.clone()));
                continue;
            }
            // The base's span is its last symbol's, not the clause's.
            span = join(
                span,
                match &child {
                    NodeOrToken::Node(c) => self.node_span(c),
                    NodeOrToken::Token(t) => self.token_span(t),
                },
            );
            match &child {
                NodeOrToken::Token(t)
                    if matches!(
                        t.kind(),
                        SyntaxKind::TokenCaret | SyntaxKind::TokenUnderscore
                    ) && op.is_none() =>
                {
                    op = Some(if t.kind() == SyntaxKind::TokenCaret {
                        '^'
                    } else {
                        '_'
                    });
                }
                NodeOrToken::Token(t) if is_whitespace_kind(t.kind()) => {}
                NodeOrToken::Node(c)
                    if matches!(c.kind(), SyntaxKind::ItemCurly | SyntaxKind::ClauseArgument) =>
                {
                    let node = self.operand(c);
                    script_items.push(node);
                }
                _ => {
                    self.items_into(std::iter::once(child.clone()), &mut script_items);
                }
            }
        }
        let script_span = span_of_nodes(&script_items);
        let base = base.unwrap_or_else(|| Node::new(NodeKind::Row(vec![]), None));
        let (op, script) = match op {
            Some(op) => (op, unwrap_single(script_items, script_span)),
            None => {
                // No `^`/`_`: this is mitex's shape for `f'`. The prime is
                // a superscript (`f'` ≡ `f^{\prime}`); several merge into
                // one glyph. Anything else here is unexpected; keep it
                // rather than drop it.
                let primes = script_items.iter().filter(|n| is_prime(n)).count();
                if primes == 0 || primes != script_items.len() {
                    let mut items = vec![base];
                    items.extend(script_items);
                    out.push(Node::new(NodeKind::Row(items), span));
                    return;
                }
                (
                    '^',
                    Node::new(NodeKind::Sym(prime_glyph(primes)), script_span),
                )
            }
        };

        // Fold onto an existing Scripts node from the inner attachment.
        let mut target = base;
        let mut rejected: Option<Node> = None;
        match &mut target.kind {
            NodeKind::Scripts { sub, sup, .. } => {
                let slot = if op == '^' { sup } else { sub };
                match slot.as_deref_mut() {
                    None => *slot = Some(Box::new(script)),
                    // `f'^2` is `f^{\prime 2}`, and `f''` folds prime onto
                    // prime: the superscript slot is shared, not doubled.
                    Some(existing) if op == '^' && is_prime(existing) => {
                        let merged_span = match (&existing.span, &script.span) {
                            (Some(a), Some(b)) => Some(a.start.min(b.start)..a.end.max(b.end)),
                            _ => None,
                        };
                        if is_prime(&script) {
                            let count = prime_count(existing) + prime_count(&script);
                            existing.kind = NodeKind::Sym(prime_glyph(count));
                            existing.span = merged_span;
                        } else {
                            let prime =
                                std::mem::replace(existing, Node::new(NodeKind::Row(vec![]), None));
                            *existing = Node::new(NodeKind::Row(vec![prime, script]), merged_span);
                        }
                    }
                    Some(_) => rejected = Some(script),
                }
                target.span = span.clone();
            }
            _ => {
                let limits = operator_limits(&target);
                let (sub, sup) = if op == '^' {
                    (None, Some(Box::new(script)))
                } else {
                    (Some(Box::new(script)), None)
                };
                target = Node::new(
                    NodeKind::Scripts {
                        base: Box::new(target),
                        sub,
                        sup,
                        limits,
                    },
                    span.clone(),
                );
            }
        }
        out.push(match rejected {
            None => target,
            Some(script) => {
                let which = if op == '^' {
                    "superscript"
                } else {
                    "subscript"
                };
                let verbatim = self.verbatim(&script.span, "");
                let err = self.error(
                    ProblemKind::DoubleScript,
                    &format!("double {which}"),
                    script.span.clone(),
                    verbatim,
                );
                Node::new(NodeKind::Row(vec![target, err]), span)
            }
        });
    }

    // -- \left … \right ------------------------------------------------------

    fn left_right(&mut self, n: &SyntaxNode) -> Node {
        let span = self.node_span(n);
        let mut left: Option<Option<String>> = None;
        let mut right: Option<Option<String>> = None;
        let mut parts: Vec<Vec<Node>> = vec![Vec::new()];
        for child in n.children_with_tokens() {
            match &child {
                NodeOrToken::Node(c) if c.kind() == SyntaxKind::ClauseLR => {
                    let (is_left, sym) = self.lr_clause(c);
                    if is_left && left.is_none() {
                        left = Some(sym);
                    } else if !is_left {
                        right = Some(sym);
                    }
                }
                NodeOrToken::Node(c) if is_middle(c) => {
                    parts.push(Vec::new());
                }
                _ => {
                    let part = parts.last_mut().unwrap();
                    self.items_into(std::iter::once(child.clone()), part);
                }
            }
        }
        if right.is_none() {
            self.problem(
                ProblemKind::UnbalancedDelimiter,
                "`\\left` without a matching `\\right`",
                span.clone(),
            );
        }
        if left.is_none() {
            self.problem(
                ProblemKind::UnbalancedDelimiter,
                "`\\right` without a matching `\\left`",
                span.clone(),
            );
        }
        let parts: Vec<Node> = parts
            .into_iter()
            .map(|items| {
                let s = span_of_nodes(&items);
                Node::new(NodeKind::Row(items), s)
            })
            .collect();
        let unbalanced = left.is_none() || right.is_none();
        let node = Node::new(
            NodeKind::Delimited {
                left: left.flatten(),
                right: right.flatten(),
                parts,
            },
            span.clone(),
        );
        if unbalanced {
            let verbatim = self.verbatim(&span, "");
            return Node::new(
                NodeKind::Row(vec![
                    node,
                    Node::new(
                        NodeKind::Error {
                            message: "unbalanced \\left/\\right".to_string(),
                            verbatim,
                        },
                        span.clone(),
                    ),
                ]),
                span,
            );
        }
        node
    }

    /// `(is_left, delimiter)` for a `ClauseLR`; `.` is `None`.
    fn lr_clause(&mut self, c: &SyntaxNode) -> (bool, Option<String>) {
        let mut is_left = false;
        let mut sym: Option<String> = None;
        for t in c.children_with_tokens().filter_map(|c| c.into_token()) {
            match t.kind() {
                SyntaxKind::ClauseCommandName => is_left = t.text() == "\\left",
                k if is_whitespace_kind(k) => {}
                SyntaxKind::TokenCommandSym => {
                    sym = Some(self.delimiter_text(&t.text()[1..]));
                }
                _ => sym = Some(t.text().to_string()),
            }
        }
        let sym = sym.filter(|s| s != ".");
        (is_left, sym)
    }

    /// Delimiter text for a `\name` used after `\left`/`\right`.
    fn delimiter_text(&self, name: &str) -> String {
        match self.spec.semantics(name) {
            Some(Semantics::Sym { text, .. }) => text.clone(),
            _ => format!("\\{name}"),
        }
    }

    // -- environments --------------------------------------------------------

    fn env(&mut self, n: &SyntaxNode) -> Node {
        let raw_span = self.node_span(n);
        let span = self.extend_over_env_syntax(raw_span.clone());
        let begin = n.children().find(|c| c.kind() == SyntaxKind::ItemBegin);
        let end = n.children().find(|c| c.kind() == SyntaxKind::ItemEnd);
        let name_tok = begin
            .as_ref()
            .and_then(|b| b.first_token())
            .filter(|t| t.kind() == SyntaxKind::TokenCommandSym);
        let Some(name_tok) = name_tok else {
            let verbatim = self.verbatim(&span, "");
            return self.error(
                ProblemKind::Syntax,
                "environment without a name",
                span,
                verbatim,
            );
        };
        let name = name_tok.text().to_string();
        let name_span = self.token_span(&name_tok);
        if end.is_none() {
            // The body's extent is a guess without `\end`; keep it verbatim.
            let verbatim = self.verbatim(&span, &name);
            return self.error(
                ProblemKind::EnvironmentMismatch,
                &format!("`\\begin{{{name}}}` without `\\end{{{name}}}`"),
                span,
                verbatim,
            );
        }
        if let Some(end_name) = end
            .as_ref()
            .and_then(|e| e.first_token())
            .filter(|t| t.kind() == SyntaxKind::TokenCommandSym)
            .map(|t| t.text().to_string())
            && end_name != name
        {
            // Which environment the author meant is unknowable; keep the
            // whole thing verbatim rather than guess a layout.
            let verbatim = self.verbatim(&span, &name);
            return self.error(
                ProblemKind::EnvironmentMismatch,
                &format!("`\\begin{{{name}}}` closed by `\\end{{{end_name}}}`"),
                span,
                verbatim,
            );
        }

        let Some(Semantics::Env {
            layout,
            delims,
            cols_from_arg,
        }) = self.spec.semantics(&name).cloned()
        else {
            let verbatim = self.verbatim(&span, &name);
            let mut items = vec![self.error(
                ProblemKind::UnknownEnvironment,
                &format!("unknown environment `{name}`"),
                name_span,
                verbatim,
            )];
            // Keep the body as content so nothing is silently lost.
            for child in n.children_with_tokens() {
                match child {
                    NodeOrToken::Node(c)
                        if matches!(c.kind(), SyntaxKind::ItemBegin | SyntaxKind::ItemEnd) => {}
                    _ => self.items_into(std::iter::once(child), &mut items),
                }
            }
            return Node::new(NodeKind::Row(items), span);
        };

        // `array`'s column spec is an argument of \begin, not a cell.
        let mut column_spec: Option<String> = None;
        if cols_from_arg
            && let Some(arg) = begin.as_ref().and_then(|b| {
                b.children()
                    .find(|c| c.kind() == SyntaxKind::ClauseArgument)
            })
        {
            column_spec = Some(argument_text(&arg));
        }
        let _ = column_spec; // alignment only; not used by the writers yet

        // Split the body into rows (at `\\`) and cells (at `&`).
        let mut rows: Vec<Vec<Vec<Node>>> = vec![vec![Vec::new()]];
        let mut row_has_content = false;
        let has_nontrivia = |items: &[Node]| !items.is_empty();
        for child in n.children_with_tokens() {
            match &child {
                NodeOrToken::Node(c)
                    if matches!(c.kind(), SyntaxKind::ItemBegin | SyntaxKind::ItemEnd) => {}
                NodeOrToken::Token(t) if t.kind() == SyntaxKind::ItemNewLine => {
                    rows.push(vec![Vec::new()]);
                    row_has_content = false;
                }
                NodeOrToken::Token(t) if t.kind() == SyntaxKind::TokenAmpersand => {
                    rows.last_mut().unwrap().push(Vec::new());
                    row_has_content = true;
                }
                _ => {
                    let cell = rows.last_mut().unwrap().last_mut().unwrap();
                    let before = cell.len();
                    self.items_into(std::iter::once(child.clone()), cell);
                    if cell.len() > before {
                        row_has_content = true;
                    }
                }
            }
        }
        let _ = row_has_content;
        // Drop rows that carry nothing (a trailing `\\`, an `\hline` line).
        let mut rows: Vec<Vec<Vec<Node>>> = rows
            .into_iter()
            .filter(|cells| cells.len() > 1 || cells.iter().any(|c| has_nontrivia(c)))
            .collect();
        let width = rows.iter().map(Vec::len).max().unwrap_or(0);
        let mut ragged = false;
        for cells in &mut rows {
            if cells.len() < width {
                ragged = true;
                while cells.len() < width {
                    cells.push(Vec::new());
                }
            }
        }
        if ragged {
            self.problem(
                ProblemKind::RaggedRows,
                format!("rows of `{name}` have different numbers of cells; short rows padded"),
                name_span,
            );
        }
        let rows: Vec<Vec<Node>> = rows
            .into_iter()
            .map(|cells| {
                cells
                    .into_iter()
                    .map(|items| {
                        let s = span_of_nodes(&items);
                        Node::new(NodeKind::Row(items), s)
                    })
                    .collect()
            })
            .collect();
        let delims = match layout {
            EnvLayout::Matrix => delims,
            _ => None,
        };
        Node::new(
            NodeKind::Matrix {
                layout,
                delims,
                rows,
            },
            span,
        )
    }
}

// -- helpers ------------------------------------------------------------------

fn index_tokens(node: &SyntaxNode, index: &mut HashMap<u32, usize>, next: &mut usize) {
    for child in node.children_with_tokens() {
        match child {
            NodeOrToken::Node(n) => index_tokens(&n, index, next),
            NodeOrToken::Token(t) => {
                index.insert(t.text_range().start().into(), *next);
                *next += 1;
            }
        }
    }
}

/// A single item stands for itself; several become a `Row`.
fn unwrap_single(mut items: Vec<Node>, span: Option<Range<usize>>) -> Node {
    if items.len() == 1 {
        let mut n = items.pop().unwrap();
        if let (Some(s), Some(inner)) = (&span, &n.span)
            && (s.start < inner.start || s.end > inner.end)
        {
            // Keep the wider span (a brace group is wider than its content).
            return Node::new(NodeKind::Row(vec![n]), span);
        }
        if n.span.is_none() {
            n.span = span;
        }
        n
    } else {
        Node::new(NodeKind::Row(items), span)
    }
}

fn class_node(class: Class, body: Node, span: Option<Range<usize>>) -> Node {
    Node::new(
        NodeKind::Class {
            class,
            body: Box::new(body),
        },
        span,
    )
}

/// Split a multi-symbol run into the symbols before the last one and the
/// last one, which is what a following script binds to. A number counts as
/// one symbol, and a combining mark belongs to the character before it. Any
/// other node is returned whole.
fn split_last_symbol(node: Node) -> (Option<Node>, Node) {
    let NodeKind::Run(text) = &node.kind else {
        return (None, node);
    };
    let at = split_run(text, None)
        .iter()
        .rev()
        .scan(text.len(), |end, piece| {
            *end -= piece.text.len();
            Some((*end, piece))
        })
        .find(|(_, piece)| !piece.text.starts_with(is_combining_mark))
        .map_or(0, |(start, _)| start);
    if at == 0 {
        return (None, node);
    }
    let (rest, last) = text.split_at(at);
    let mid = node.span.as_ref().map(|s| s.start + at);
    let rest_span = node.span.as_ref().zip(mid).map(|(s, m)| s.start..m);
    let last_span = node.span.as_ref().zip(mid).map(|(s, m)| m..s.end);
    (
        Some(Node::new(NodeKind::Run(rest.to_string()), rest_span)),
        Node::new(NodeKind::Run(last.to_string()), last_span),
    )
}

/// Combining diacritics (general and for symbols) and variation selectors.
fn is_combining_mark(c: char) -> bool {
    matches!(c, '\u{300}'..='\u{36f}' | '\u{20d0}'..='\u{20ff}' | '\u{fe00}'..='\u{fe0f}')
}

fn is_brace_token(c: &NodeOrToken<SyntaxNode, SyntaxToken>, kind: SyntaxKind) -> bool {
    let NodeOrToken::Token(t) = c else {
        return false;
    };
    match kind {
        SyntaxKind::ItemCurly => {
            matches!(t.kind(), SyntaxKind::TokenLBrace | SyntaxKind::TokenRBrace)
        }
        SyntaxKind::ItemBracket => {
            matches!(
                t.kind(),
                SyntaxKind::TokenLBracket | SyntaxKind::TokenRBracket
            )
        }
        SyntaxKind::ItemParen => {
            matches!(t.kind(), SyntaxKind::TokenLParen | SyntaxKind::TokenRParen)
        }
        _ => false,
    }
}

fn has_closing_brace(curly: &SyntaxNode) -> bool {
    curly
        .last_token()
        .is_some_and(|t| t.kind() == SyntaxKind::TokenRBrace)
}

fn is_middle(c: &SyntaxNode) -> bool {
    c.kind() == SyntaxKind::ItemCmd
        && c.children_with_tokens()
            .filter_map(|c| c.into_token())
            .any(|t| t.kind() == SyntaxKind::ClauseCommandName && t.text() == "\\middle")
}

/// The literal text of an argument clause, braces stripped.
fn argument_text(arg: &SyntaxNode) -> String {
    let inner = arg
        .children()
        .find(|c| matches!(c.kind(), SyntaxKind::ItemCurly | SyntaxKind::ItemBracket));
    match inner {
        Some(group) => group
            .children_with_tokens()
            .filter(|c| !is_brace_token(c, group.kind()))
            .map(|c| match c {
                NodeOrToken::Node(n) => n.text().to_string(),
                NodeOrToken::Token(t) => t.text().to_string(),
            })
            .collect(),
        None => arg.text().to_string(),
    }
}

/// `1em`, `0.5em`, `2 em` → em; other units are left to the default.
fn parse_em(s: &str) -> Option<f32> {
    let s = s.trim();
    let num = s.strip_suffix("em")?.trim();
    num.parse::<f32>().ok()
}

/// For `\sqrt` / `\xrightarrow` (glob `{,b}t`): the operand from a bracket
/// argument, if present, and the body.
fn split_optional(args: &[SyntaxNode], operands: &mut Vec<Node>) -> (Option<Node>, Option<Node>) {
    let mut optional = None;
    let mut body = None;
    for (arg, operand) in args.iter().zip(operands.drain(..)) {
        let is_bracket = arg.children().any(|c| c.kind() == SyntaxKind::ItemBracket);
        if is_bracket && optional.is_none() && body.is_none() {
            optional = Some(operand);
        } else if body.is_none() {
            body = Some(operand);
        }
    }
    (optional, body)
}

/// Move operand `i` out, leaving an empty row behind.
fn take_op(operands: &mut [Node], i: usize) -> Option<Node> {
    if i < operands.len() {
        Some(std::mem::replace(
            &mut operands[i],
            Node::new(NodeKind::Row(vec![]), None),
        ))
    } else {
        None
    }
}

/// Split a flat item list into single-cell rows at `Break` nodes.
fn rows_from_breaks(items: Vec<Node>) -> Vec<Vec<Node>> {
    let mut rows: Vec<Vec<Node>> = vec![Vec::new()];
    for item in items {
        if matches!(item.kind, NodeKind::Break) {
            rows.push(Vec::new());
        } else {
            rows.last_mut().unwrap().push(item);
        }
    }
    rows.into_iter()
        .filter(|r| !r.is_empty())
        .map(|items| {
            let s = span_of_nodes(&items);
            vec![Node::new(NodeKind::Row(items), s)]
        })
        .collect()
}

fn single_text(node: &Node) -> Option<&str> {
    match &node.kind {
        NodeKind::Run(t) | NodeKind::Sym(t) => Some(t),
        NodeKind::Row(items) if items.len() == 1 => single_text(&items[0]),
        NodeKind::Class { body, .. } => single_text(body),
        _ => None,
    }
}

fn operator_limits(node: &Node) -> LimLoc {
    match &node.kind {
        NodeKind::Nary { limits, .. } | NodeKind::Func { limits, .. } => *limits,
        _ => LimLoc::Auto,
    }
}

/// Set explicit limits on an operator, looking through `Scripts`.
fn set_limits(node: &mut Node, target: LimLoc) -> bool {
    match &mut node.kind {
        NodeKind::Nary { limits, .. } | NodeKind::Func { limits, .. } => {
            *limits = target;
            true
        }
        NodeKind::Scripts { base, limits, .. } => {
            if set_limits(base, target) {
                *limits = target;
                true
            } else {
                false
            }
        }
        NodeKind::Row(items) if items.len() == 1 => set_limits(&mut items[0], target),
        _ => false,
    }
}
