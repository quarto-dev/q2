//! `cargo xtask gen-excluded`: writes q2's host profile's `excluded` table from
//! the pruning ledger, or checks that the committed table is up to date
//! (`--check`). The ledger schema is in `dev-docs/filter-host.md`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use anyhow::{Context, Result, bail};
use serde::Deserialize;

pub const LEDGER_REL: &str = "crates/quarto-core/filter-host/ledger.jsonl";
pub const CENSUS_REL: &str = "crates/quarto-core/filter-host/census.jsonl";
pub const OUTPUT_REL: &str =
    "crates/quarto-core/filter-host/filters/modules/quarto-host-excluded.lua";
pub const CONTRACT_REL: &str = "resources/pandoc-resources/filters/modules/profile_contract.lua";

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Row {
    entry: String,
    verdict: Verdict,
    reason: String,
    evidence: Option<String>,
    #[allow(dead_code)]
    run_id: Option<String>,
    corpus_id: String,
    #[allow(dead_code)]
    baseline_share_tree_id: String,
    #[allow(dead_code)]
    tier: Option<u8>,
    #[allow(dead_code)]
    needs_rust: Option<bool>,
    side: Option<Side>,
    #[allow(dead_code)]
    reach: Option<Reach>,
    fixture: Option<String>,
    gate: Option<Gate>,
    owner: Option<String>,
    revisit: Option<String>,
    formats: Option<Vec<String>>,
    when: Option<When>,
    members_removed: Option<Vec<String>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Verdict {
    Kept,
    Removed,
    ReviewQueue,
    ExcludedPending,
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Side {
    Rust,
    Lua,
    Undecided,
    RustReliesOnLua,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Reach {
    Q2,
    Synthetic,
    None,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Gate {
    Param(String),
    Flag(String),
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct When {
    param: String,
}

#[derive(Deserialize)]
struct Census {
    entry: String,
    fixture: String,
    ran: bool,
}

const BOOTSTRAP: &str = "bootstrap";

fn parse_rows(ledger: &str) -> Result<Vec<Row>> {
    ledger
        .lines()
        .enumerate()
        .filter(|(_, l)| !l.trim().is_empty())
        .map(|(n, l)| {
            serde_json::from_str(l).with_context(|| format!("{LEDGER_REL} line {}", n + 1))
        })
        .collect()
}

fn require<'a>(row: &str, value: &'a Option<String>, field: &str) -> Result<&'a str> {
    match value.as_deref() {
        Some(v) if !v.is_empty() => Ok(v),
        _ => bail!(
            "row '{row}' lacks {field}; an excluded entry needs owner and revisit, and a gate \
             when it is inert; add the field or keep the entry in the list"
        ),
    }
}

/// A Lua string literal.
fn quote(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            c if c.is_control() => out.push_str(&format!("\\{:03}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// The row of one excluded name, after the status mapping and its field checks.
fn excluded_row(name: &str, row: &Row) -> Result<String> {
    if row.formats.is_some() && row.when.is_some() {
        bail!("row '{name}' sets both formats and when; an excluded entry has at most one");
    }
    let dropped = row.side == Some(Side::Rust);
    let owner = require(name, &row.owner, "owner")?;
    let revisit = require(name, &row.revisit, "revisit")?;
    if dropped && row.evidence.as_deref().is_none_or(str::is_empty) {
        bail!(
            "row '{name}' is dropped and has no evidence; name a Rust test or transform path and a fixture"
        );
    }
    let gate = match (&row.gate, dropped) {
        (Some(Gate::Param(p)), _) => Some(format!("{{ param = {} }}", quote(p))),
        (Some(Gate::Flag(f)), _) => Some(format!("{{ flag = {} }}", quote(f))),
        (None, true) => None,
        (None, false) => Some(require(name, &None, "gate")?.to_string()),
    };
    let status = if dropped { "dropped" } else { "inert" };
    let mut out = format!(
        "  [{}] = {{\n    status = \"{status}\",\n    reason = {},\n",
        quote(name),
        quote(&row.reason)
    );
    if let Some(gate) = gate {
        out.push_str(&format!("    gate = {gate},\n"));
    }
    if let Some(when) = &row.when {
        out.push_str(&format!(
            "    when = {{ param = {} }},\n",
            quote(&when.param)
        ));
    }
    if let Some(formats) = &row.formats {
        let list: Vec<String> = formats.iter().map(|f| quote(f)).collect();
        out.push_str(&format!("    formats = {{ {} }},\n", list.join(", ")));
    }
    out.push_str(&format!(
        "    owner = {},\n    revisit = {},\n  }},\n",
        quote(owner),
        quote(revisit)
    ));
    Ok(out)
}

/// The generated table's text. `required` is the schema's required set and
/// `census` the text of `census.jsonl`, when there is one.
pub fn generate(ledger: &str, required: &[String], census: Option<&str>) -> Result<String> {
    let rows = parse_rows(ledger)?;
    let ran: Option<BTreeSet<(String, String)>> = census
        .map(|text| {
            text.lines()
                .filter(|l| !l.trim().is_empty())
                .map(serde_json::from_str::<Census>)
                .collect::<Result<Vec<_>, _>>()
                .with_context(|| format!("reading {CENSUS_REL}"))
        })
        .transpose()?
        .map(|lines| {
            lines
                .into_iter()
                .filter(|c| c.ran)
                .map(|c| (c.entry, c.fixture))
                .collect()
        });

    // The last row per name, with its position in the file.
    let mut last: BTreeMap<&str, (usize, &Row)> = BTreeMap::new();
    for (position, row) in rows.iter().enumerate() {
        last.insert(&row.entry, (position, row));
    }
    let latest = rows
        .iter()
        .rev()
        .map(|r| r.corpus_id.as_str())
        .find(|c| *c != BOOTSTRAP);
    let current = |row: &Row| row.corpus_id != BOOTSTRAP && Some(row.corpus_id.as_str()) == latest;
    let is_required = |name: &str| required.iter().any(|r| r == name);
    let refuse_required = |name: &str| -> Result<()> {
        if is_required(name) {
            bail!("'{name}' is required; it cannot be excluded (decision 29)");
        }
        Ok(())
    };

    let mut table: BTreeMap<String, String> = BTreeMap::new();
    for (name, (_, row)) in &last {
        if !matches!(row.verdict, Verdict::Removed | Verdict::ExcludedPending)
            || row.members_removed.is_some()
        {
            continue;
        }
        refuse_required(name)?;
        if !current(row) {
            continue;
        }
        if row.verdict == Verdict::Removed {
            table.insert(name.to_string(), excluded_row(name, row)?);
            continue;
        }
        let fixture = require(name, &row.fixture, "fixture")?;
        if let Some(ran) = &ran
            && !ran.contains(&(name.to_string(), fixture.to_string()))
        {
            bail!(
                "row '{name}' is excluded-pending, and the census has no run of it on '{fixture}'"
            );
        }
    }

    // A whole-bundle removal overrides the rows of the listed members.
    for (bundle, (position, parent)) in &last {
        let Some(members) = &parent.members_removed else {
            continue;
        };
        if parent.verdict != Verdict::Removed {
            continue;
        }
        for member in members {
            let name = format!("{bundle}/{member}");
            refuse_required(&name)?;
            if let Some((at, row)) = last.get(name.as_str())
                && row.corpus_id != BOOTSTRAP
                && (row.corpus_id == parent.corpus_id || at > position)
            {
                bail!(
                    "row '{name}' is from the same or a later corpus than the removal of its \
                     bundle '{bundle}'"
                );
            }
            table.remove(&name);
            if current(parent) {
                table.insert(name.clone(), excluded_row(&name, parent)?);
            }
        }
    }

    let header =
        format!("-- Generated by `cargo xtask gen-excluded` from\n-- {LEDGER_REL}. Do not edit.\n");
    Ok(if table.is_empty() {
        format!("{header}return {{}}\n")
    } else {
        format!(
            "{header}return {{\n{}}}\n",
            table.into_values().collect::<String>()
        )
    })
}

/// The `required = { ... }` names of the schema's source text.
pub fn required_names(contract: &str) -> Result<Vec<String>> {
    let start = contract
        .find("required = {")
        .context("the schema has no `required` table")?;
    let body = &contract[start..];
    let end = body.find('}').context("unterminated `required` table")?;
    Ok(body[..end]
        .lines()
        .filter_map(|line| {
            let line = line.trim().strip_prefix('"')?;
            Some(line.split('"').next()?.to_string())
        })
        .collect())
}

/// Equality after CRLF normalization on both sides.
fn same_text(a: &str, b: &str) -> bool {
    a.replace("\r\n", "\n") == b.replace("\r\n", "\n")
}

pub fn run(check: bool) -> Result<()> {
    run_in(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."), check)
}

fn run_in(root: &Path, check: bool) -> Result<()> {
    let read = |rel: &str| {
        std::fs::read_to_string(root.join(rel)).with_context(|| format!("reading {rel}"))
    };
    let census = root.join(CENSUS_REL);
    let census = census.is_file().then(|| read(CENSUS_REL)).transpose()?;
    let required = required_names(&read(CONTRACT_REL)?)?;
    let generated = generate(&read(LEDGER_REL)?, &required, census.as_deref())?;
    let out = root.join(OUTPUT_REL);
    if check {
        let current = std::fs::read_to_string(&out).unwrap_or_default();
        if !same_text(&current, &generated) {
            bail!(
                "generated quarto-host-excluded.lua is out of date; run cargo xtask gen-excluded"
            );
        }
        println!("{OUTPUT_REL} is up to date");
        return Ok(());
    }
    std::fs::write(&out, &generated).with_context(|| format!("writing {OUTPUT_REL}"))?;
    println!("wrote {OUTPUT_REL}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    const BOOT: &str = "bootstrap";

    fn row(entry: &str, verdict: &str, corpus: &str) -> Value {
        json!({"entry": entry, "verdict": verdict, "reason": "because", "corpus_id": corpus,
               "baseline_share_tree_id": "abc"})
    }

    fn removed(entry: &str, side: &str, corpus: &str) -> Value {
        let mut r = row(entry, "removed", corpus);
        r["side"] = json!(side);
        r["owner"] = json!("gordon");
        r["revisit"] = json!("later");
        r["evidence"] = json!("a_test with a fixture");
        r["gate"] = json!({"param": "llms-txt"});
        r
    }

    fn without(mut r: Value, key: &str) -> Value {
        r.as_object_mut().unwrap().remove(key);
        r
    }

    fn run_gen(rows: &[Value]) -> Result<String> {
        let ledger: String = rows.iter().map(|r| format!("{r}\n")).collect();
        generate(&ledger, &["flags".to_string()], None)
    }

    fn gen_ok(rows: &[Value]) -> String {
        run_gen(rows).expect("generation succeeds")
    }

    fn gen_err(rows: &[Value]) -> String {
        format!("{:#}", run_gen(rows).expect_err("generation fails"))
    }

    const EMPTY_TAIL: &str = "return {}\n";

    #[test]
    fn no_real_row_gives_an_empty_table() {
        let out = gen_ok(&[row("a", "kept", BOOT), removed("b", "lua", BOOT)]);
        assert!(out.ends_with(EMPTY_TAIL), "{out}");
        assert!(out.contains("crates/quarto-core/filter-host/ledger.jsonl"));
    }

    #[test]
    fn side_selects_the_status() {
        let out = gen_ok(&[removed("a", "rust", "c1"), removed("b", "lua", "c1")]);
        let a = out.find("[\"a\"]").unwrap();
        let b = out.find("[\"b\"]").unwrap();
        assert!(out[a..b].contains("status = \"dropped\""), "{out}");
        assert!(out[b..].contains("status = \"inert\""), "{out}");
        assert!(out.contains("gate = { param = \"llms-txt\" }"), "{out}");
        assert!(out.contains("owner = \"gordon\""), "{out}");
    }

    #[test]
    fn verdicts_other_than_removed_emit_nothing() {
        let mut pending = row("c", "excluded-pending", "c1");
        pending["fixture"] = json!("f");
        let out = gen_ok(&[
            row("a", "kept", "c1"),
            row("b", "review-queue", "c1"),
            pending,
        ]);
        assert!(out.ends_with(EMPTY_TAIL), "{out}");
    }

    #[test]
    fn the_last_row_per_name_wins() {
        let out = gen_ok(&[removed("a", "lua", "c1"), row("a", "kept", "c1")]);
        assert!(out.ends_with(EMPTY_TAIL), "{out}");
    }

    #[test]
    fn a_removal_from_an_older_corpus_emits_nothing() {
        let out = gen_ok(&[removed("a", "lua", "c1"), row("b", "kept", "c2")]);
        assert!(out.ends_with(EMPTY_TAIL), "{out}");
    }

    #[test]
    fn a_required_name_cannot_be_removed_or_pending() {
        assert!(gen_err(&[removed("flags", "lua", "c1")]).contains("'flags' is required"));
        let mut pending = row("flags", "excluded-pending", "c1");
        pending["fixture"] = json!("f");
        assert!(gen_err(&[pending]).contains("'flags' is required"));
    }

    #[test]
    fn missing_fields_fail_with_the_message() {
        for (r, field) in [
            (without(removed("a", "lua", "c1"), "gate"), "gate"),
            (without(removed("a", "lua", "c1"), "owner"), "owner"),
            (without(removed("a", "rust", "c1"), "revisit"), "revisit"),
        ] {
            assert_eq!(
                gen_err(&[r]),
                format!(
                    "row 'a' lacks {field}; an excluded entry needs owner and revisit, and a gate \
                     when it is inert; add the field or keep the entry in the list"
                )
            );
        }
        gen_ok(&[without(removed("a", "rust", "c1"), "gate")]);
    }

    #[test]
    fn a_dropped_row_needs_evidence() {
        let mut r = removed("a", "rust", "c1");
        r["evidence"] = json!("");
        assert!(gen_err(&[r]).contains("evidence"));
        assert!(gen_err(&[without(removed("a", "rust", "c1"), "evidence")]).contains("evidence"));
    }

    #[test]
    fn formats_and_when_cannot_both_be_set() {
        let mut r = removed("a", "lua", "c1");
        r["formats"] = json!(["typst"]);
        r["when"] = json!({"param": "single-file-book"});
        assert!(gen_err(&[r]).contains("both formats and when"));
    }

    #[test]
    fn a_whole_bundle_removal_expands_to_members() {
        let mut parent = removed("bundle", "lua", "c1");
        parent["members_removed"] = json!(["x", "y"]);
        let out = gen_ok(&[row("bundle/x", "kept", BOOT), parent]);
        assert!(out.contains("[\"bundle/x\"]"), "{out}");
        assert!(out.contains("[\"bundle/y\"]"), "{out}");
        assert!(!out.contains("[\"bundle\"]"), "{out}");
    }

    #[test]
    fn a_member_row_of_the_same_or_a_later_corpus_is_an_error() {
        let mut parent = removed("bundle", "lua", "c1");
        parent["members_removed"] = json!(["x"]);
        let same = [row("bundle/x", "kept", "c1"), parent.clone()];
        assert!(gen_err(&same).contains("bundle/x"));
        let later = [parent, row("bundle/x", "kept", "c2")];
        assert!(gen_err(&later).contains("bundle/x"));
    }

    #[test]
    fn a_required_member_cannot_be_removed_with_its_bundle() {
        let mut parent = removed("bundle", "lua", "c1");
        parent["members_removed"] = json!(["x"]);
        let ledger = format!("{parent}\n");
        let err = generate(&ledger, &["bundle/x".to_string()], None).unwrap_err();
        assert!(format!("{err:#}").contains("'bundle/x' is required"));
    }

    #[test]
    fn excluded_pending_needs_a_fixture_that_ran() {
        let pending = row("a", "excluded-pending", "c1");
        assert!(gen_err(&[pending.clone()]).contains("fixture"));
        let mut with = pending;
        with["fixture"] = json!("f");
        let ledger = format!("{with}\n");
        let ran = |ran: bool| format!("{}\n", json!({"entry": "a", "fixture": "f", "ran": ran}));
        generate(&ledger, &[], Some(&ran(true))).expect("the fixture ran");
        assert!(generate(&ledger, &[], Some(&ran(false))).is_err());
    }

    #[test]
    fn output_is_sorted_and_escaped() {
        let mut b = removed("b", "lua", "c1");
        b["reason"] = json!("a \"quoted\"\nline \\ here");
        let out = gen_ok(&[b, removed("a", "lua", "c1")]);
        assert!(out.find("[\"a\"]").unwrap() < out.find("[\"b\"]").unwrap());
        assert!(
            out.contains("reason = \"a \\\"quoted\\\"\\nline \\\\ here\""),
            "{out}"
        );
        assert_eq!(
            out,
            gen_ok(&[
                {
                    let mut b = removed("b", "lua", "c1");
                    b["reason"] = json!("a \"quoted\"\nline \\ here");
                    b
                },
                removed("a", "lua", "c1")
            ])
        );
    }

    #[test]
    fn the_schema_required_names_are_read() {
        let text = "return {\n  required = {\n    -- why\n    \"a\",\n    \"b\",\n  },\n}\n";
        assert_eq!(required_names(text).unwrap(), ["a", "b"]);
    }

    /// The drift test.
    #[test]
    fn the_checked_in_table_is_current() {
        run(true).expect(
            "generated quarto-host-excluded.lua is out of date; run cargo xtask gen-excluded",
        );
    }

    #[test]
    fn crlf_does_not_count_as_drift() {
        assert!(same_text("a\r\nb\r\n", "a\nb\n"));
        assert!(!same_text("a\n", "b\n"));
    }
}
