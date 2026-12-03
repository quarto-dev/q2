//! The line-ending-tolerant comparison of a disk file with the last-synced checkpoint hash.

use crate::arrival::Kind;
use sha2::{Digest, Sha256};

fn sha256_hex(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

/// Does the disk content equal the last-synced content the checkpoint hash names?
///
/// Text hashes as read (lossy UTF-8), with CRLF folded to LF, and with LF expanded to CRLF, against the hub's raw
/// `sha256:<hex>` checkpoint. Binary hashes the raw bytes and compares the bare hex digest, accepting an optional
/// `sha256:` prefix on the checkpoint (the hub's binary checkpoints are bare hex).
pub fn disk_eq_synced(disk: &[u8], kind: Kind, checkpoint_hash: &str) -> bool {
    let want = checkpoint_hash
        .strip_prefix("sha256:")
        .unwrap_or(checkpoint_hash);
    match kind {
        Kind::Binary => sha256_hex(disk) == want,
        Kind::Text => {
            let text = String::from_utf8_lossy(disk);
            let lf = text.replace("\r\n", "\n");
            let crlf = lf.replace('\n', "\r\n");
            [text.as_ref(), lf.as_str(), crlf.as_str()]
                .iter()
                .any(|t| sha256_hex(t.as_bytes()) == want)
        }
    }
}
