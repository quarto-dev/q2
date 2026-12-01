//! Bundle writer: a gzipped tar of the published files plus
//! `manifest.json` at the root (what `POST content/{guid}/bundles`
//! expects).
//!
//! Entry names and manifest keys are forward-slash relative paths on
//! every platform — they are wire format.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;

use md5::{Digest, Md5};

use super::manifest::{FileEntry, Manifest};

/// MD5 checksums of `files` (relative to `base_dir`), keyed by the
/// forward-slash relative path.
pub fn checksum_files(
    base_dir: &Path,
    files: &[String],
) -> std::io::Result<BTreeMap<String, FileEntry>> {
    checksum_files_with(base_dir, files, &Overrides::new())
}

/// Bundle-only replacement contents, keyed by forward-slash relative
/// path: the bundle carries these bytes instead of the file on disk
/// (e.g. an `.Rprofile` with renv activation commented out). The user's
/// file is never modified.
pub type Overrides = BTreeMap<String, Vec<u8>>;

/// [`checksum_files`], hashing override contents where given.
pub fn checksum_files_with(
    base_dir: &Path,
    files: &[String],
    overrides: &Overrides,
) -> std::io::Result<BTreeMap<String, FileEntry>> {
    let mut out = BTreeMap::new();
    for rel in files {
        if let Some(bytes) = overrides.get(&to_wire_path(rel)) {
            let mut hasher = Md5::new();
            hasher.update(bytes);
            out.insert(
                to_wire_path(rel),
                FileEntry {
                    checksum: format!("{:x}", hasher.finalize()),
                },
            );
            continue;
        }
        let path = base_dir.join(rel);
        let mut file = File::open(&path)
            .map_err(|e| std::io::Error::new(e.kind(), format!("{}: {e}", path.display())))?;
        let mut hasher = Md5::new();
        std::io::copy(&mut file, &mut hasher)?;
        out.insert(
            to_wire_path(rel),
            FileEntry {
                checksum: format!("{:x}", hasher.finalize()),
            },
        );
    }
    Ok(out)
}

/// Size summary of a written bundle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BundleSummary {
    /// Published files (excluding `manifest.json`).
    pub file_count: usize,
    /// Uncompressed bytes of the published files.
    pub bytes: u64,
    /// Size of the `.tar.gz` itself.
    pub bundle_bytes: u64,
}

/// Write `out` as a `.tar.gz` holding every file in `manifest.files`
/// (read from `base_dir`) followed by `manifest.json`.
pub fn write_bundle(
    base_dir: &Path,
    manifest: &Manifest,
    out: &Path,
) -> std::io::Result<BundleSummary> {
    write_bundle_with(base_dir, manifest, &Overrides::new(), out)
}

/// [`write_bundle`], taking override contents where given.
pub fn write_bundle_with(
    base_dir: &Path,
    manifest: &Manifest,
    overrides: &Overrides,
    out: &Path,
) -> std::io::Result<BundleSummary> {
    let gz = flate2::write::GzEncoder::new(
        BufWriter::new(File::create(out)?),
        flate2::Compression::default(),
    );
    let mut tar = tar::Builder::new(gz);
    tar.mode(tar::HeaderMode::Deterministic);
    let mut bytes = 0u64;
    for rel in manifest.files.keys() {
        if let Some(data) = overrides.get(rel) {
            bytes += data.len() as u64;
            let mut header = tar::Header::new_gnu();
            header.set_size(data.len() as u64);
            header.set_mode(0o644);
            header.set_cksum();
            tar.append_data(&mut header, rel, data.as_slice())?;
            continue;
        }
        let path = base_dir.join(rel);
        bytes += std::fs::metadata(&path)?.len();
        tar.append_path_with_name(&path, rel)?;
    }
    let manifest_json = serde_json::to_vec_pretty(manifest)?;
    let mut header = tar::Header::new_gnu();
    header.set_size(manifest_json.len() as u64);
    header.set_mode(0o644);
    header.set_cksum();
    tar.append_data(&mut header, "manifest.json", manifest_json.as_slice())?;
    let mut writer = tar.into_inner()?.finish()?;
    writer.flush()?;
    drop(writer);
    Ok(BundleSummary {
        file_count: manifest.files.len(),
        bytes,
        bundle_bytes: std::fs::metadata(out)?.len(),
    })
}

fn to_wire_path(rel: &str) -> String {
    rel.replace('\\', "/")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::posit_connect::manifest::static_manifest;
    use crate::types::PublishKind;
    use std::io::Read;

    #[test]
    fn bundle_holds_files_and_manifest_with_md5s() {
        let dir = tempfile::TempDir::new().unwrap();
        let base = dir.path().join("site");
        std::fs::create_dir_all(base.join("site_libs")).unwrap();
        std::fs::write(base.join("index.html"), "<p>hi</p>").unwrap();
        std::fs::write(base.join("site_libs").join("a.css"), "").unwrap();
        let files = vec!["index.html".to_string(), "site_libs/a.css".to_string()];

        let sums = checksum_files(&base, &files).unwrap();
        // md5("") is well known.
        assert_eq!(
            sums["site_libs/a.css"].checksum,
            "d41d8cd98f00b204e9800998ecf8427e"
        );
        let manifest = static_manifest("index.html", PublishKind::Site, sums);

        let out = dir.path().join("bundle.tar.gz");
        let summary = write_bundle(&base, &manifest, &out).unwrap();
        assert_eq!(summary.file_count, 2);
        assert_eq!(summary.bytes, 9);

        let mut archive =
            tar::Archive::new(flate2::read::GzDecoder::new(File::open(&out).unwrap()));
        let mut seen = BTreeMap::new();
        for entry in archive.entries().unwrap() {
            let mut entry = entry.unwrap();
            let name = entry.path().unwrap().to_string_lossy().into_owned();
            let mut body = String::new();
            entry.read_to_string(&mut body).unwrap();
            seen.insert(name, body);
        }
        assert_eq!(
            seen.keys().cloned().collect::<Vec<_>>(),
            vec!["index.html", "manifest.json", "site_libs/a.css"]
        );
        let parsed: Manifest = serde_json::from_str(&seen["manifest.json"]).unwrap();
        assert_eq!(parsed, manifest);
        assert!(!parsed.files.contains_key("manifest.json"));
    }

    #[test]
    fn overrides_replace_file_contents_in_checksums_and_archive() {
        let dir = tempfile::TempDir::new().unwrap();
        std::fs::write(
            dir.path().join(".Rprofile"),
            "source(\"renv/activate.R\")\n",
        )
        .unwrap();
        let files = vec![".Rprofile".to_string()];
        let mut overrides = Overrides::new();
        overrides.insert(".Rprofile".into(), b"# neutralized\n".to_vec());
        let sums = checksum_files_with(dir.path(), &files, &overrides).unwrap();
        // md5("# neutralized\n")
        let expected = format!("{:x}", Md5::digest(b"# neutralized\n"));
        assert_eq!(sums[".Rprofile"].checksum, expected);
        let manifest = static_manifest("x", PublishKind::Site, sums);
        let out = dir.path().join("b.tar.gz");
        write_bundle_with(dir.path(), &manifest, &overrides, &out).unwrap();
        let mut archive =
            tar::Archive::new(flate2::read::GzDecoder::new(File::open(&out).unwrap()));
        let mut found = None;
        for e in archive.entries().unwrap() {
            let mut e = e.unwrap();
            if e.path().unwrap().to_string_lossy() == ".Rprofile" {
                let mut body = String::new();
                e.read_to_string(&mut body).unwrap();
                found = Some(body);
            }
        }
        assert_eq!(found.as_deref(), Some("# neutralized\n"));
        // The user's file is untouched.
        assert_eq!(
            std::fs::read_to_string(dir.path().join(".Rprofile")).unwrap(),
            "source(\"renv/activate.R\")\n"
        );
    }

    #[test]
    fn missing_file_is_an_error_naming_it() {
        let dir = tempfile::TempDir::new().unwrap();
        let err = checksum_files(dir.path(), &["nope.html".to_string()]).unwrap_err();
        assert!(err.to_string().contains("nope.html"), "{err}");
    }
}
