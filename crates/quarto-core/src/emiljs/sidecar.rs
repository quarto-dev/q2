/*
 * emiljs/sidecar.rs
 * Copyright (c) 2026 Posit, PBC
 */

//! The sidecar: where each byte of the intermediate came from.
//!
//! The intermediate file is what emil.js's editor changes. To turn such a
//! change into an edit of the qmd, Quarto has to know, for every range of
//! the intermediate, which range of the qmd produced it and how. The sidecar
//! is that record: a flat list of [`Segment`]s that tiles the intermediate
//! in order, with no gaps and no overlaps.
//!
//! | Kind | Meaning |
//! |---|---|
//! | `verbatim` | The bytes are a copy of `src`. An edit inside maps by offset arithmetic. |
//! | `derived` | Produced from `src` by the named *lens*. An edit goes through the lens's inverse, when it has one. |
//! | `opaque` | Produced by something Quarto ran or read from elsewhere (a code cell's output, an included file). It can be moved or deleted as a whole; its inside cannot be edited. |
//! | `glue` | Separators the writer added. No source. |
//!
//! Lenses: `document-config` (the front matter), `slide-config` (a slide's
//! options block), `slide-break` (a `***` line, from a rule or from the
//! heading that opens the slide), `div-open` and `div-close` (a fence line of
//! a div whose children are mapped one by one), and `written` (a block the
//! dialect writer rewrote, such as a callout; it has no inverse).
//!
//! Offsets are UTF-8 byte offsets, into the intermediate (`out`) and into
//! the main source file (`src`). The hashes bind a sidecar to exact texts:
//! a sidecar is useless for any other pair.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// The sidecar format's version.
pub const SIDECAR_VERSION: u32 = 1;

/// A half-open byte range, serialized as `[start, end]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Span(pub usize, pub usize);

impl Span {
    pub fn len(&self) -> usize {
        self.1 - self.0
    }

    pub fn is_empty(&self) -> bool {
        self.1 == self.0
    }
}

/// How a range of the intermediate relates to the source.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SegmentKind {
    Verbatim,
    Derived,
    Opaque,
    Glue,
}

/// One range of the intermediate.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Segment {
    /// The range in the intermediate.
    pub out: Span,
    pub kind: SegmentKind,
    /// The range of the main source file this came from. Always present for
    /// `verbatim`; absent for `glue` and for text with no place in the main
    /// file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub src: Option<Span>,
    /// For `derived`: the lens.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lens: Option<String>,
    /// For `opaque`: what produced it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
    /// The slide this is part of, counted from 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slide: Option<usize>,
    /// The index of the slide's top-level block this is part of.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub block: Option<usize>,
}

/// A file a sidecar is bound to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileRef {
    pub path: String,
    pub sha256: String,
}

/// The sidecar as written to disk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sidecar {
    pub version: u32,
    pub source: FileRef,
    pub output: FileRef,
    /// Always `utf8-bytes`.
    pub units: String,
    /// The document's `slide-level`: a heading at this level or above
    /// starts a slide. The reverse pass needs it to write slide structure
    /// the way the document does.
    #[serde(rename = "slide-level", default = "default_slide_level")]
    pub slide_level: usize,
    pub segments: Vec<Segment>,
}

fn default_slide_level() -> usize {
    2
}

/// SHA-256 of `text`, in hex.
pub fn sha256_hex(text: &str) -> String {
    hex::encode(Sha256::digest(text.as_bytes()))
}

impl Sidecar {
    pub fn new(
        source_path: &str,
        source: &str,
        output_path: &str,
        output: &str,
        segments: Vec<Segment>,
    ) -> Self {
        Self {
            version: SIDECAR_VERSION,
            source: FileRef {
                path: source_path.to_string(),
                sha256: sha256_hex(source),
            },
            output: FileRef {
                path: output_path.to_string(),
                sha256: sha256_hex(output),
            },
            units: "utf8-bytes".to_string(),
            slide_level: default_slide_level(),
            segments,
        }
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }

    pub fn from_json(json: &str) -> Result<Self, String> {
        serde_json::from_str(json).map_err(|e| e.to_string())
    }

    /// Check the sidecar against the texts it claims to describe: the hashes
    /// match, the segments tile `output`, every range lies on character
    /// boundaries, and every `verbatim` segment holds its source's bytes.
    pub fn check(&self, source: &str, output: &str) -> Result<(), String> {
        if self.version != SIDECAR_VERSION {
            return Err(format!("unknown sidecar version {}", self.version));
        }
        if self.source.sha256 != sha256_hex(source) {
            return Err("the source file changed since the sidecar was written".to_string());
        }
        if self.output.sha256 != sha256_hex(output) {
            return Err("the deck changed since the sidecar was written".to_string());
        }
        check_segments(&self.segments, source, output)
    }

    /// The share of the intermediate's bytes that are verbatim copies of the
    /// source, from 0 to 1.
    pub fn verbatim_share(&self) -> f64 {
        let total: usize = self.segments.iter().map(|s| s.out.len()).sum();
        if total == 0 {
            return 0.0;
        }
        let verbatim: usize = self
            .segments
            .iter()
            .filter(|s| s.kind == SegmentKind::Verbatim)
            .map(|s| s.out.len())
            .sum();
        verbatim as f64 / total as f64
    }
}

/// The invariants of a segment list over `output`, given the main `source`.
pub fn check_segments(segments: &[Segment], source: &str, output: &str) -> Result<(), String> {
    let mut at = 0;
    for (i, segment) in segments.iter().enumerate() {
        let Span(start, end) = segment.out;
        if start != at {
            return Err(format!(
                "segment {i} starts at {start}, expected {at} (segments must tile the deck)"
            ));
        }
        if end <= start {
            return Err(format!("segment {i} is empty"));
        }
        if output.get(start..end).is_none() {
            return Err(format!("segment {i} is not a range of the deck"));
        }
        if let Some(Span(s, e)) = segment.src
            && (e < s || source.get(s..e).is_none())
        {
            return Err(format!("segment {i}'s source is not a range of the source"));
        }
        match segment.kind {
            SegmentKind::Verbatim => {
                let Some(Span(s, e)) = segment.src else {
                    return Err(format!("verbatim segment {i} has no source"));
                };
                if source[s..e] != output[start..end] {
                    return Err(format!(
                        "verbatim segment {i} differs from its source: {:?} vs {:?}",
                        &output[start..end],
                        &source[s..e]
                    ));
                }
            }
            SegmentKind::Derived => {
                if segment.lens.is_none() {
                    return Err(format!("derived segment {i} names no lens"));
                }
            }
            SegmentKind::Glue => {
                if segment.src.is_some() {
                    return Err(format!("glue segment {i} has a source"));
                }
            }
            SegmentKind::Opaque => {}
        }
        at = end;
    }
    if at != output.len() {
        return Err(format!(
            "segments end at {at}, the deck has {} bytes",
            output.len()
        ));
    }
    Ok(())
}

/// Text under construction, with the segments that describe it. Offsets are
/// relative to the piece's own text until it is appended to another.
#[derive(Debug, Clone, Default)]
pub struct Piece {
    pub text: String,
    pub segments: Vec<Segment>,
}

impl Piece {
    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    fn of(
        text: &str,
        kind: SegmentKind,
        src: Option<Span>,
        lens: Option<&str>,
        by: Option<&str>,
    ) -> Self {
        let mut piece = Self::default();
        if !text.is_empty() {
            piece.text.push_str(text);
            piece.segments.push(Segment {
                out: Span(0, text.len()),
                kind,
                src,
                lens: lens.map(str::to_string),
                by: by.map(str::to_string),
                slide: None,
                block: None,
            });
        }
        piece
    }

    pub fn glue(text: &str) -> Self {
        Self::of(text, SegmentKind::Glue, None, None, None)
    }

    pub fn verbatim(text: &str, src: Span) -> Self {
        Self::of(text, SegmentKind::Verbatim, Some(src), None, None)
    }

    pub fn derived(text: &str, lens: &str, src: Option<Span>) -> Self {
        Self::of(text, SegmentKind::Derived, src, Some(lens), None)
    }

    pub fn opaque(text: &str, by: &str, src: Option<Span>) -> Self {
        Self::of(text, SegmentKind::Opaque, src, None, Some(by))
    }

    /// Append `other`, moving its segments to their place in this text.
    pub fn push(&mut self, other: Piece) {
        let base = self.text.len();
        self.text.push_str(&other.text);
        for mut segment in other.segments {
            segment.out = Span(segment.out.0 + base, segment.out.1 + base);
            // Adjacent glue is one segment.
            if segment.kind == SegmentKind::Glue
                && let Some(last) = self.segments.last_mut()
                && last.kind == SegmentKind::Glue
                && last.slide == segment.slide
                && last.block == segment.block
            {
                last.out.1 = segment.out.1;
                continue;
            }
            self.segments.push(segment);
        }
    }

    pub fn push_glue(&mut self, text: &str) {
        self.push(Piece::glue(text));
    }

    /// Mark every segment that has no slide yet as part of `slide`, and of
    /// its top-level block `block` when given.
    pub fn locate(&mut self, slide: usize, block: Option<usize>) {
        for segment in &mut self.segments {
            if segment.slide.is_none() {
                segment.slide = Some(slide);
                segment.block = block;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pieces_append_and_merge_glue() {
        let mut piece = Piece::verbatim("abc", Span(10, 13));
        piece.push_glue("\n");
        piece.push_glue("\n");
        piece.push(Piece::derived("***", "slide-break", Some(Span(15, 15))));
        assert_eq!(piece.text, "abc\n\n***");
        let outs: Vec<Span> = piece.segments.iter().map(|s| s.out).collect();
        assert_eq!(outs, vec![Span(0, 3), Span(3, 5), Span(5, 8)]);
        let source = "0123456789abc\n\nxyz";
        check_segments(&piece.segments, source, &piece.text).unwrap();
    }

    #[test]
    fn check_rejects_a_gap_and_a_false_verbatim() {
        let source = "hello world";
        let mut piece = Piece::verbatim("hello", Span(0, 5));
        piece.push_glue(" ");
        // Claims to be a copy of "world" but is not.
        piece.push(Piece::verbatim("WORLD", Span(6, 11)));
        let err = check_segments(&piece.segments, source, &piece.text).unwrap_err();
        assert!(err.contains("differs from its source"), "{err}");

        let mut gap = Piece::verbatim("hello", Span(0, 5)).segments;
        gap.push(Segment {
            out: Span(6, 11),
            ..Piece::verbatim("world", Span(6, 11)).segments.remove(0)
        });
        let err = check_segments(&gap, source, "hello world").unwrap_err();
        assert!(err.contains("must tile"), "{err}");
    }

    #[test]
    fn sidecar_round_trips_through_json_and_checks_hashes() {
        let source = "# Hi\n";
        let output = "# Hi\n";
        let mut piece = Piece::verbatim("# Hi", Span(0, 4));
        piece.push_glue("\n");
        let sidecar = Sidecar::new("deck.qmd", source, "deck-emiljs.md", output, piece.segments);
        let json = sidecar.to_json();
        assert!(json.contains("\"units\": \"utf8-bytes\""));
        assert!(json.contains("\"kind\": \"verbatim\""));
        let back = Sidecar::from_json(&json).unwrap();
        assert_eq!(back, sidecar);
        back.check(source, output).unwrap();
        assert!(back.check("# Changed\n", output).is_err());
        assert!((back.verbatim_share() - 0.8).abs() < 1e-9);
    }
}
