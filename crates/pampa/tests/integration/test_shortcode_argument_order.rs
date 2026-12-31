//! Q-2-69: a shortcode's positional arguments must come before its named
//! ones. The grammar requires that order on purpose (GH #1837); these tests
//! are about *diagnosing* the other order, not about accepting it.

use quarto_error_reporting::DiagnosticMessage;

fn diagnostics_for(input: &str) -> Vec<DiagnosticMessage> {
    match pampa::readers::qmd::read(
        input.as_bytes(),
        false,
        "test.qmd",
        &mut std::io::sink(),
        true,
        None,
    ) {
        Ok(_) => panic!("expected a parse failure for:\n{input}"),
        Err(diagnostics) => diagnostics,
    }
}

fn codes(diagnostics: &[DiagnosticMessage]) -> Vec<Option<&str>> {
    diagnostics.iter().map(|d| d.code.as_deref()).collect()
}

/// Asserts that `input` has exactly one error, Q-2-69, at `offset`.
fn assert_order_error_at(input: &str, offset: usize) {
    let diagnostics = diagnostics_for(input);
    assert_eq!(
        codes(&diagnostics),
        vec![Some("Q-2-69")],
        "{input:?}: {diagnostics:#?}"
    );
    let start = diagnostics[0]
        .location
        .as_ref()
        .expect("the diagnostic has a location")
        .start_offset();
    assert_eq!(start, offset, "{input:?}");
}

/// Every kind of positional argument gets the code, pointed at the argument.
/// Quoted and digit-initial ones used to be reported as Q-2-27 ("Line Break
/// Before Shortcode Close"), with no line break in sight.
#[test]
fn positional_after_named_is_diagnosed_for_every_argument_kind() {
    for arg in [
        "pos",
        "p.q",
        "\"p\"",
        "'p'",
        "3",
        "a/b.png",
        "./a",
        "https://example.com/?a=b",
        "é",
        "{{< b >}}",
    ] {
        for (open, close) in [("{{< echo k=val", ">}}"), ("{{{< echo k=val", ">}}}")] {
            assert_order_error_at(&format!("{open} {arg} {close}\n"), open.len() + 1);
        }
    }
}

/// A shortcode may wrap between arguments; the argument at the start of the
/// next line fails in a parser state of its own.
#[test]
fn positional_on_the_next_line_is_diagnosed() {
    let open = "{{< echo k=val";
    for arg in ["pos", "\"p\"", "'p'", "3", "a/b.png", "{{< b >}}"] {
        assert_order_error_at(&format!("{open}\n{arg} >}}}}\n"), open.len() + 1);
    }
}

#[test]
fn the_kind_of_the_preceding_named_argument_does_not_matter() {
    for open in [
        "{{< echo k=\"v\"",
        "{{< echo k='v'",
        "{{< echo k=3",
        "{{< echo k = v",
        "{{< echo first k=v",
        "{{< echo k=v j=w",
    ] {
        assert_order_error_at(&format!("{open} pos >}}}}\n"), open.len() + 1);
        assert_order_error_at(&format!("{open} \"p\" >}}}}\n"), open.len() + 1);
    }
}

/// The message states the order, and the hint shows it.
#[test]
fn the_diagnostic_states_the_required_order() {
    let rendered = diagnostics_for("{{< echo k=val pos >}}\n")[0].to_text(None);
    assert!(
        rendered.contains("positional arguments must come before its named (`key=value`) ones"),
        "{rendered}"
    );
    assert!(
        rendered.contains("{{< name value key=value >}}"),
        "{rendered}"
    );
}

/// The line-break codes share a parser state with a quoted or numeric
/// positional argument, and must keep the cases that really are theirs.
#[test]
fn line_break_before_the_close_keeps_its_own_code() {
    for (input, code) in [
        ("{{< echo k=val \n>}}\n", "Q-2-27"),
        ("{{< echo k=val\n>}}\n", "Q-2-27"),
        ("{{{< echo k=val \n>}}}\n", "Q-2-28"),
    ] {
        let diagnostics = diagnostics_for(input);
        assert_eq!(codes(&diagnostics), vec![Some(code)], "{input:?}");
    }
}

/// `{x}` is not an argument of any kind, so moving it would not help.
#[test]
fn a_brace_that_is_not_an_argument_is_not_diagnosed_as_one() {
    for input in ["{{< echo k=val {x} >}}\n", "{{< echo k=val\n{x} >}}\n"] {
        let diagnostics = diagnostics_for(input);
        assert!(
            !codes(&diagnostics).contains(&Some("Q-2-69")),
            "{input:?}: {diagnostics:#?}"
        );
    }
}

/// Recovery from the misplaced argument can lose track of the divs around and
/// after it, so their closing `:::`, which are fine, used to be reported too.
#[test]
fn the_error_does_not_cascade_into_later_divs() {
    let before = "::: {.x}\n\nA {{< echo k=v ";
    let after = " >}}.\n\n:::\n\n::: {.z}\n\nhi\n\n:::\n\nend\n";
    assert_order_error_at(&format!("{before}a/b{after}"), before.len());
}
