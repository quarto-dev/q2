use quarto_git_epochs::arrival::normalize_text;

#[test]
fn text_normalizes_crlf_binary_compares_as_given() {
    assert_eq!(normalize_text("a\r\nb\rc\n"), "a\nb\nc\n");
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// A CRLF checkout of text attaches silently after normalization: the normalized disk equals the blob and the
/// document, so the arrival is an `Attach`.
#[test]
fn crlf_checkout_text_attaches_silently_after_normalization() {
    use quarto_git_epochs::arrival::{
        ArrivalAction, ArrivalCaseInput, ArrivalCaseKind, Attached, Kind, Peer, Policy,
        arrival_case,
    };
    use quarto_git_epochs::decide::Role;
    let (_t, dir) = crate::support::temp_dir();
    let blob = "title: a\n\nline two\n";
    let disk = crate::support::crlf_checkout(&dir, "a.qmd", blob.as_bytes());
    let disk = String::from_utf8(disk).unwrap();
    assert!(disk.contains("\r\n"), "autocrlf=true wrote CRLF");

    let input = |disk: String| ArrivalCaseInput {
        peer: Peer::Hub,
        role: Role::Owner,
        policy: Some(Policy::WriteBack),
        kind: Kind::Text,
        disk,
        doc: Some(blob.into()),
        attached: Attached::None,
        canonical_unavailable: false,
        live_under_other_path: false,
        fork_syncs: None,
        case_collision: false,
    };
    let out = arrival_case(&input(normalize_text(&disk)));
    assert_eq!(out.case, ArrivalCaseKind::Attach);
    assert_eq!(out.action, ArrivalAction::AttachSilently);

    // Without normalization the same file would look edited: the raw comparison is what the rule prevents.
    assert_ne!(
        arrival_case(&input(disk)).action,
        ArrivalAction::AttachSilently
    );
}

#[test]
fn crlf_checkout_binary_compares_by_bytes() {
    use quarto_git_epochs::arrival::{
        ArrivalAction, ArrivalCaseInput, Attached, Kind, Peer, Policy, arrival_case,
    };
    use quarto_git_epochs::decide::Role;
    let (_t, dir) = crate::support::temp_dir();
    // A NUL byte makes git treat the file as binary: no conversion, bytes survive unchanged.
    let blob: &[u8] = b"\x89PNG\r\n\x1a\n\0\0data\r\nmore\n";
    let disk = crate::support::crlf_checkout(&dir, "img.png", blob);
    assert_eq!(disk, blob);

    let out = arrival_case(&ArrivalCaseInput {
        peer: Peer::Hub,
        role: Role::Owner,
        policy: Some(Policy::WriteBack),
        kind: Kind::Binary,
        disk: hex(&disk),
        doc: Some(hex(blob)),
        attached: Attached::None,
        canonical_unavailable: false,
        live_under_other_path: false,
        fork_syncs: None,
        case_collision: false,
    });
    assert_eq!(out.action, ArrivalAction::AttachSilently);
}
