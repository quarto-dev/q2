/*
 * mathclass.rs
 * Copyright (c) 2026 Posit, PBC
 */

//! TeX atom classes, and the spacing they imply between neighbours.
//!
//! TeX decides math spacing from the class of each pair of adjacent atoms
//! (TeXbook p. 170). MathML decides it per `mo` from an operator dictionary
//! that knows no classes: a function name gets no space at all, and an
//! operator the dictionary lacks gets 5mu on both sides. The MathML writer
//! uses this module to find the places where the two disagree. Word and
//! Typst space math themselves and don't need it.
//!
//! [`char_class`] classifies by character, so a typed `∞` and `\infty`
//! agree. Where commands with different classes share a glyph (`\bot` and
//! `\perp`), the spec row carries the class instead. Sources: plain TeX and
//! amssymb as recorded in `unicode-math-table.tex`, checked against KaTeX.

use crate::ast::{EnvLayout, Node, NodeKind};
use crate::split::{PieceKind, split_run};

pub use crate::spec::Class;

/// Ordinary symbols MathML Core's dictionary lacks, or spaces like an
/// operator. As `mi` they get no space.
const ORDINARY_IDENTIFIERS: &str = "∞∅℧⊤□☐■∎▲▼▿◇◊⧫♣♡♢♠♯♭♮★☆✓✠®©¥£§¶⅁℘╱╲⋮∂√–—";

/// Ordinary characters that stay operators: the dictionary already sets
/// them tight, or (`|`, `/`, `.`) the writer has to say so.
const ORDINARY_OPERATORS: &str = "|‖/\\.@\"#$%&_^'′″‴⁗∀∃∄∇¬∠∡∢∁°";

/// Symbols some command sets as ordinary (`\bot`) and another as a relation
/// or binary operator (`\perp`); identifiers only when the spec says so.
const SHARED_WITH_ORDINARY: &str = "⊥△†‡";

/// Operators whose dictionary spacing is wrong for their class: Ord, Open
/// and Close characters that would get space, relations that get none.
const TIGHT: &str = "|/.@?#$%^\\⎰⎱⌜⌝⌞⌟";
const LOOSE_RELATIONS: &str = ":∶∴∵⌣⌢";

const BINARY: &str = "+-−*±∓×÷·⋅∗⋆∘•∙∩∪⊎⊓⊔∨∧⊕⊖⊗⊘⊙⊚⊛⊝⊞⊟⊠⊡†‡⨿∐≀∖⋄△▽◁▷⊲⊳⊴⊵◃▹◯⋉⋊⋋⋌⋏⋎⋒⋓⊺⊻⊼⋇⋖⋗∔⦵";

/// The class of a single operator-like character. Anything unlisted is a
/// relation, which is also how the dictionary spaces what it doesn't know.
pub fn char_class(c: char) -> Class {
    match c {
        '(' | '[' | '{' | '⟨' | '⌈' | '⌊' | '⟦' | '⟮' | '⌜' | '⌞' | '⎰' => {
            Class::Open
        }
        // `!` and `?` are Close in TeX.
        ')' | ']' | '}' | '⟩' | '⌉' | '⌋' | '⟧' | '⟯' | '⌝' | '⌟' | '⎱' | '!' | '?' => {
            Class::Close
        }
        ',' | ';' => Class::Punct,
        '…' | '⋯' | '⋱' => Class::Inner,
        c if c.is_alphanumeric() => Class::Ord,
        c if ORDINARY_IDENTIFIERS.contains(c) || ORDINARY_OPERATORS.contains(c) => Class::Ord,
        c if BINARY.contains(c) => Class::Bin,
        _ => Class::Rel,
    }
}

/// The class of a symbol's text; a multi-character symbol (`:=`, a negated
/// relation) goes by its first character.
pub fn text_class(text: &str) -> Class {
    text.chars().next().map_or(Class::Ord, char_class)
}

/// Whether an ordinary symbol is written as an identifier.
pub fn is_identifier(text: &str) -> bool {
    text.chars()
        .next()
        .is_some_and(|c| ORDINARY_IDENTIFIERS.contains(c))
}

/// `lspace` and `rspace`, in em.
pub type OperatorSpace = (f32, f32);

const TIGHT_SPACE: OperatorSpace = (0.0, 0.0);
/// TeX's thin, medium and thick space.
pub const THIN_EM: f32 = 0.1667;
pub const MEDIUM_EM: f32 = 0.2222;
pub const THICK_EM: f32 = 0.2778;

/// The explicit space an operator needs, or `None` when the dictionary's is
/// right for the class its character has anyway.
pub fn natural_space(text: &str, script: bool) -> Option<OperatorSpace> {
    let c = text.chars().next()?;
    let single = text.chars().nth(1).is_none();
    if char_class(c) == Class::Inner || (single && TIGHT.contains(c)) {
        Some(TIGHT_SPACE)
    } else if single && LOOSE_RELATIONS.contains(c) {
        Some(class_space(Class::Rel, script))
    } else {
        None
    }
}

/// The space around an operator whose class was set by the author or the
/// spec. In script style TeX drops all of it.
pub fn class_space(class: Class, script: bool) -> OperatorSpace {
    match class {
        _ if script => TIGHT_SPACE,
        Class::Bin => (MEDIUM_EM, MEDIUM_EM),
        Class::Rel => (THICK_EM, THICK_EM),
        Class::Punct => (0.0, THIN_EM),
        // The neighbours decide; see `needs_thin_space`.
        Class::Ord | Class::Op | Class::Open | Class::Close | Class::Inner => TIGHT_SPACE,
    }
}

/// Whether a symbol the spec marks ordinary is an identifier even though its
/// character is usually an operator.
pub fn is_shared_identifier(text: &str) -> bool {
    is_identifier(text)
        || text
            .chars()
            .next()
            .is_some_and(|c| SHARED_WITH_ORDINARY.contains(c))
}

/// What one side of a node shows to its neighbour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edge {
    Atom(Class),
    /// The node brings its own space: a big operator (from the dictionary),
    /// or a word like `\bmod` (explicit).
    Spaced,
}

/// Space commands are transparent: TeX looks past them for the neighbour.
pub fn is_transparent(node: &Node) -> bool {
    matches!(node.kind, NodeKind::Space(_))
}

fn both(class: Class) -> (Edge, Edge) {
    (Edge::Atom(class), Edge::Atom(class))
}

/// The left and right edges of a node.
pub fn edges(node: &Node) -> (Edge, Edge) {
    match &node.kind {
        NodeKind::Row(items) => row_edges(items),
        NodeKind::Run(text) => {
            let pieces = split_run(text, None);
            let edge = |piece: Option<&crate::split::Piece>| {
                Edge::Atom(piece.map_or(Class::Ord, |p| match p.kind {
                    PieceKind::Operator => text_class(&p.text),
                    _ => Class::Ord,
                }))
            };
            (edge(pieces.first()), edge(pieces.last()))
        }
        NodeKind::Sym(text) => both(text_class(text)),
        NodeKind::Class { class, body } => match edges(strip(body)) {
            // `\mathop{\sum}` is still a dictionary operator.
            (Edge::Spaced, right) if *class == Class::Op => (Edge::Spaced, right),
            _ => both(*class),
        },
        NodeKind::Nary { .. } => (Edge::Spaced, Edge::Spaced),
        NodeKind::Func { .. } => both(Class::Op),
        // A nucleus keeps its class under scripts, and a lone symbol keeps
        // its class under styling (the element is an "embellished
        // operator" in MathML).
        NodeKind::Scripts { base, .. } => edges(strip(base)),
        NodeKind::Style { body, .. } | NodeKind::Color { body, .. } => match strip(body) {
            Node {
                kind: NodeKind::Row(_),
                ..
            } => both(Class::Ord),
            single => edges(single),
        },
        NodeKind::LimPos { body, .. } => match edges(strip(body)) {
            e @ (Edge::Atom(Class::Rel | Class::Bin), _) => e,
            _ => both(Class::Ord),
        },
        NodeKind::XArrow { .. } => both(Class::Rel),
        NodeKind::Delimited { .. } => both(Class::Inner),
        NodeKind::Matrix { layout, delims, .. } => {
            if delims.is_some() || matches!(layout, EnvLayout::Cases | EnvLayout::Rcases) {
                both(Class::Inner)
            } else {
                both(Class::Ord)
            }
        }
        NodeKind::Space(_)
        | NodeKind::Frac { .. }
        | NodeKind::Sqrt { .. }
        | NodeKind::Accent { .. }
        | NodeKind::Bar { .. }
        | NodeKind::GroupChr { .. }
        | NodeKind::Text { .. }
        | NodeKind::Phantom { .. }
        | NodeKind::Cancel(_)
        | NodeKind::Break
        | NodeKind::Error { .. } => both(Class::Ord),
    }
}

/// A brace group is one Ord atom. Two kinds of row are not brace groups:
/// parentheses the parser grouped, and the spaced words normalization
/// builds.
fn row_edges(items: &[Node]) -> (Edge, Edge) {
    let ord = Edge::Atom(Class::Ord);
    let (Some(first), Some(last)) = (items.first(), items.last()) else {
        return (ord, ord);
    };
    let left = match edges(first).0 {
        _ if is_transparent(first) => Edge::Spaced,
        e @ Edge::Atom(Class::Open) => e,
        _ => ord,
    };
    let right = match edges(last).1 {
        _ if is_transparent(last) => Edge::Spaced,
        e @ Edge::Atom(Class::Close) => e,
        _ => ord,
    };
    (left, right)
}

/// Look through single-item rows.
pub fn strip(node: &Node) -> &Node {
    match &node.kind {
        NodeKind::Row(items) if items.len() == 1 => strip(&items[0]),
        _ => node,
    }
}

/// TeX turns a Bin atom into Ord when it has no operand on one side: the
/// sign in `= -x`, the last `+` in `0^{a+}`. `None` is the end of the row.
pub fn bin_is_ordinary(left: Option<Edge>, right: Option<Edge>) -> bool {
    use Class::*;
    let no_left = match left {
        None | Some(Edge::Spaced) => true,
        Some(Edge::Atom(c)) => matches!(c, Bin | Op | Rel | Open | Punct),
    };
    let no_right = match right {
        None => true,
        Some(Edge::Spaced) => false,
        Some(Edge::Atom(c)) => matches!(c, Rel | Close | Punct),
    };
    no_left || no_right
}

/// The text of a node that is exactly one operator-like symbol.
pub fn lone_operator(node: &Node) -> Option<&str> {
    match &strip(node).kind {
        NodeKind::Sym(text) if !text.chars().all(char::is_alphabetic) => Some(text),
        NodeKind::Run(text) => match split_run(text, None).as_slice() {
            [piece] if piece.kind == PieceKind::Operator => Some(text),
            _ => None,
        },
        _ => None,
    }
}

/// Whether TeX puts a thin space between two atoms that MathML does not
/// supply. Bin, Rel and Punct get theirs from the dictionary. `script` is
/// script style, where TeX keeps only the space around Op atoms.
pub fn needs_thin_space(left: Edge, right: Edge, script: bool) -> bool {
    use Class::*;
    let (Edge::Atom(left), Edge::Atom(right)) = (left, right) else {
        return false;
    };
    match (left, right) {
        (Op, Ord | Op) | (Ord | Close | Inner, Op) => true,
        (Op | Ord | Close | Inner, Inner) | (Inner, Ord | Open | Punct) => !script,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_character_is_in_one_list() {
        let all: Vec<char> = [ORDINARY_IDENTIFIERS, ORDINARY_OPERATORS, BINARY]
            .iter()
            .flat_map(|s| s.chars())
            .collect();
        for (i, c) in all.iter().enumerate() {
            assert!(!all[..i].contains(c), "{c:?} is listed twice");
        }
    }

    #[test]
    fn unknown_operators_are_relations() {
        assert_eq!(char_class('≤'), Class::Rel);
        assert_eq!(char_class('→'), Class::Rel);
        assert_eq!(text_class(":="), Class::Rel);
        assert_eq!(text_class("=\u{338}"), Class::Rel);
    }

    #[test]
    fn a_minus_needs_two_operands_to_be_binary() {
        let ord = Some(Edge::Atom(Class::Ord));
        let rel = Some(Edge::Atom(Class::Rel));
        assert!(!bin_is_ordinary(ord, ord));
        assert!(bin_is_ordinary(rel, ord));
        assert!(bin_is_ordinary(None, ord));
        assert!(bin_is_ordinary(ord, None));
        assert!(bin_is_ordinary(ord, rel));
    }
}
