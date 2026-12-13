//! Phase 1 source evidence, never a replay or a classification of live objects.
//!
//! Run `migration_history <full-commit-sha>` inside the repository. Join the
//! first three TSV fields to the raw SHA-256 source manifests. The Git blob ID
//! includes Git's object framing and is not a raw SQL digest. Purpose comes
//! only from the slug. Lists contain sorted, distinct lexical hints separated
//! by | with %, | and control bytes percent-escaped. Empty means no signal,
//! not absence. An insert target is a reference-data *candidate* only.
//! Validate every row against the installer, catalogue and later migrations.
#![forbid(unsafe_code)]

use std::collections::BTreeSet;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::process::{Command, Stdio};

type Result<T> = io::Result<T>;
const DIRECTORY: &str = "supabase/migrations/";
const MAX_TREE: usize = 4 << 20;
const MAX_BLOB: usize = 2 << 20;
const MAX_TOTAL: usize = 96 << 20;
const MAX_REPORT: usize = 32 << 20;
const MAX_TOKENS: usize = 200_000;
const HEADER: &str = "version\tpath\tgit_blob\tcommit\tpurpose_hint\tkind_hint\tobject_changes\tdependencies\tdata_transformations\treference_data_candidates\tsecurity_signals\treview_flags\tsuperseded\treview_status\n";

fn invalid(reason: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, reason.into())
}

fn full_id(value: &str) -> bool {
    value.len() == 40 && value.bytes().all(|b| b.is_ascii_hexdigit())
}

struct Source<'a> {
    version: &'a str,
    path: &'a str,
    blob: &'a str,
    slug: &'a str,
}

// Match the runner's 14-digit identity. The final six digits are an ordering
// suffix, and many released versions are intentionally not wall-clock times.
fn parse_tree(tree: &str) -> Result<Vec<Source<'_>>> {
    let records = tree
        .strip_suffix('\0')
        .ok_or_else(|| invalid("empty or incomplete migration tree"))?;
    let mut entries = Vec::new();
    let mut previous = "";
    for record in records.split('\0') {
        let (meta, path) = record
            .split_once('\t')
            .ok_or_else(|| invalid("invalid tree record"))?;
        let blob = meta
            .strip_prefix("100644 blob ")
            .or_else(|| meta.strip_prefix("100755 blob "))
            .filter(|s| full_id(s))
            .ok_or_else(|| invalid("expected a regular Git blob"))?;
        let (version, slug) = path
            .strip_prefix(DIRECTORY)
            .and_then(|s| s.strip_suffix(".sql"))
            .and_then(|s| s.split_once('_'))
            .ok_or_else(|| invalid("unexpected migration path"))?;
        if version.len() != 14
            || !version.bytes().all(|b| b.is_ascii_digit())
            || slug.is_empty()
            || !slug
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
            || version <= previous
        {
            return Err(invalid(
                "invalid, duplicate or unordered migration version/path",
            ));
        }
        previous = version;
        entries.push(Source {
            version,
            path,
            slug,
            blob,
        });
    }
    Ok(entries)
}

fn git(args: &[&str]) -> Command {
    let mut cmd = Command::new("git");
    cmd.args(args)
        .env("GIT_NO_LAZY_FETCH", "1")
        .env("GIT_NO_REPLACE_OBJECTS", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped());
    cmd
}

// Always close both pipes and reap Git, including on malformed or oversized
// responses. Do not publish a prefix of an unsuccessful inventory.
fn with_git<T>(
    cmd: &mut Command,
    read: impl FnOnce(&mut std::process::Child) -> Result<T>,
) -> Result<T> {
    let mut child = cmd.spawn()?;
    let result = read(&mut child);
    if result.is_err() {
        let _ = child.kill();
    }
    drop(child.stdin.take());
    drop(child.stdout.take());
    let status = child.wait()?;
    let value = result?;
    if !status.success() {
        return Err(invalid(format!("Git exited with {status}")));
    }
    Ok(value)
}

fn small_output(args: &[&str], limit: usize) -> Result<String> {
    with_git(&mut git(args), |child| {
        let mut out = String::new();
        child
            .stdout
            .take()
            .ok_or_else(|| invalid("missing Git stdout"))?
            .take(limit as u64 + 1)
            .read_to_string(&mut out)?;
        if out.len() > limit {
            return Err(invalid("Git response exceeds limit"));
        }
        Ok(out)
    })
}

fn read_blob(reader: &mut impl BufRead, oid: &str, budget: &mut usize) -> Result<String> {
    let mut header = String::new();
    reader.take(128).read_line(&mut header)?;
    let size = header
        .strip_suffix('\n')
        .and_then(|s| s.strip_prefix(oid))
        .and_then(|s| s.strip_prefix(" blob "))
        .filter(|s| s.bytes().all(|b| b.is_ascii_digit()))
        .and_then(|s| s.parse::<usize>().ok())
        .filter(|n| *n <= MAX_BLOB && *n <= *budget)
        .ok_or_else(|| invalid("missing, mismatched or oversized Git blob"))?;
    *budget -= size;
    let mut bytes = vec![0; size + 1];
    reader.read_exact(&mut bytes)?;
    if bytes.pop() != Some(b'\n') || bytes.contains(&0) {
        return Err(invalid("bad blob delimiter or binary SQL"));
    }
    String::from_utf8(bytes).map_err(|_| invalid("non-UTF-8 SQL"))
}

fn run(commit: &str) -> Result<String> {
    if !full_id(commit) || small_output(&["cat-file", "-t", commit], 64)? != "commit\n" {
        return Err(invalid("expected a full 40-digit Git commit ID"));
    }
    let tree = small_output(
        &[
            "ls-tree",
            "-r",
            "-z",
            "--full-tree",
            commit,
            "--",
            DIRECTORY,
        ],
        MAX_TREE,
    )?;
    let entries = parse_tree(&tree)?;
    with_git(
        git(&["cat-file", "--batch"]).stdin(Stdio::piped()),
        |child| {
            let mut input = child
                .stdin
                .take()
                .ok_or_else(|| invalid("missing Git stdin"))?;
            let mut reader = BufReader::new(
                child
                    .stdout
                    .take()
                    .ok_or_else(|| invalid("missing Git stdout"))?,
            );
            let mut output = String::from(HEADER);
            let mut budget = MAX_TOTAL;
            for entry in entries {
                // One outstanding request keeps both pipes bounded without a writer thread.
                writeln!(input, "{}", entry.blob)?;
                input.flush()?;
                let sql = read_blob(&mut reader, entry.blob, &mut budget)
                    .map_err(|e| invalid(format!("{}: {e}", entry.path)))?;
                let hints = inspect(&sql).map_err(|e| invalid(format!("{}: {e}", entry.path)))?;
                output.push_str(&hints.row(commit, &entry));
                if output.len() > MAX_REPORT {
                    return Err(invalid("report exceeds limit"));
                }
            }
            drop(input);
            if !reader.fill_buf()?.is_empty() {
                return Err(invalid("extra Git batch output"));
            }
            Ok(output)
        },
    )
}

fn main() -> Result<()> {
    let mut args = std::env::args_os().skip(1);
    let Some(sha) = args
        .next()
        .and_then(|s| s.into_string().ok())
        .filter(|_| args.next().is_none())
    else {
        return Err(invalid("usage: migration_history <full-commit-sha>"));
    };
    io::stdout()
        .lock()
        .write_all(run(&sha.to_ascii_lowercase())?.as_bytes())
}

type List = BTreeSet<String>;

#[derive(Default, Debug)]
struct Hints {
    changes: List,
    dependencies: List,
    data: List,
    seeds: List,
    security: List,
    flags: List,
}

fn list(items: &List) -> String {
    use std::fmt::Write as _;
    let mut out = String::new();
    for item in items {
        if !out.is_empty() {
            out.push('|');
        }
        for c in item.chars() {
            if c == '%' || c == '|' || c.is_ascii_control() {
                let _ = write!(out, "%{:02X}", c as u32);
            } else {
                out.push(c);
            }
        }
    }
    out
}

impl Hints {
    fn flag(&mut self, reason: &str) {
        self.flags.insert(reason.into());
    }

    fn row(&self, commit: &str, source: &Source<'_>) -> String {
        let kind = match (self.changes.is_empty(), self.data.is_empty()) {
            (false, false) => "mixed",
            (false, true) => "schema",
            (true, false) => "data",
            _ if !self.security.is_empty() => "security",
            _ => "unknown",
        };
        format!(
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\tunknown\trequired\n",
            source.version,
            source.path,
            source.blob,
            commit,
            source.slug.replace('_', " "),
            kind,
            list(&self.changes),
            list(&self.dependencies),
            list(&self.data),
            list(&self.seeds),
            list(&self.security),
            list(&self.flags)
        )
    }
}

fn ident_start(byte: u8) -> bool {
    byte.is_ascii_alphabetic() || byte == b'_' || !byte.is_ascii()
}

fn tag_end(bytes: &[u8]) -> Option<usize> {
    let (&first, tail) = bytes.split_first()?;
    if first != b'$' {
        return None;
    }
    if tail.first() == Some(&b'$') {
        return Some(2);
    }
    if !ident_start(*tail.first()?) {
        return None;
    }
    let i = tail
        .iter()
        .position(|&b| !ident_start(b) && !b.is_ascii_digit())?;
    (tail[i] == b'$').then_some(i + 2)
}

fn quoted_end(bytes: &[u8], quote: u8, escapes: bool) -> Option<usize> {
    let mut i = 1;
    while i < bytes.len() {
        if escapes && bytes[i] == b'\\' {
            i += 2;
        } else if bytes[i] == quote {
            if bytes.get(i + 1) != Some(&quote) {
                return Some(i + 1);
            }
            i += 2;
        } else {
            i += 1;
        }
    }
    None
}

fn comment_end(bytes: &[u8]) -> Option<usize> {
    let (mut depth, mut i) = (1, 2);
    while i + 1 < bytes.len() {
        match &bytes[i..i + 2] {
            b"/*" => {
                depth += 1;
                i += 2;
            }
            b"*/" => {
                depth -= 1;
                i += 2;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => i += 1,
        }
    }
    None
}

// Only code-bearing literals are checked one level deeper. Even a function
// that issues DML is not itself a migration-time change to the named rows.
fn body_signals(body: &str, hints: &mut Hints) -> Result<()> {
    let lower = body.to_ascii_lowercase();
    let tokens = lex(body, &lower, hints, true)?;
    dynamic_signals(&tokens, hints);
    Ok(())
}

fn dynamic_signals(tokens: &[&str], hints: &mut Hints) {
    for (i, &token) in tokens.iter().enumerate() {
        let next = tokens.get(i + 1).copied();
        if token == "execute" && !matches!(next, Some("function" | "procedure" | "on")) {
            hints.flag("dynamic-sql");
        }
        if token == "pg_get_functiondef" && next == Some("(") {
            hints.flag("function-definition-review");
        }
    }
}

// Borrow word slices from an ASCII-folded copy. Original text is used for
// quoted identifiers and case-sensitive dollar delimiters. Literals become
// opaque placeholders and never reach the TSV.
fn lex<'a>(sql: &'a str, lower: &'a str, hints: &mut Hints, body: bool) -> Result<Vec<&'a str>> {
    let mut tokens = Vec::new();
    let (mut i, mut start) = (0, 0);
    while i < sql.len() {
        let rest = &sql[i..];
        let b = rest.as_bytes();
        if b[0].is_ascii_whitespace() {
            i += 1;
            continue;
        }
        if b.starts_with(b"--") {
            i += rest.find(['\r', '\n']).unwrap_or(rest.len());
            continue;
        }
        if b.starts_with(b"/*") {
            let Some(end) = comment_end(b) else {
                hints.flag("unterminated-comment");
                break;
            };
            i += end;
            continue;
        }
        if tokens.len() >= MAX_TOKENS {
            return Err(invalid("SQL token limit exceeded"));
        }
        let statement = &tokens[start..];
        let code = !body
            && (statement.first() == Some(&"do")
                || (statement.first() == Some(&"create") && statement.last() == Some(&"as")));
        if let Some(tag) = tag_end(b) {
            let Some(n) = rest[tag..].find(&rest[..tag]) else {
                hints.flag("unterminated-dollar-quote");
                break;
            };
            if code {
                body_signals(&rest[tag..tag + n], hints)?;
            }
            tokens.push("?");
            i += tag + n + tag;
        } else if b[0] == b'\'' || b[0] == b'"' {
            let escaped = b[0] == b'\''
                && i > 0
                && lower.as_bytes()[i - 1] == b'e'
                && statement.last() == Some(&"e");
            let Some(end) = quoted_end(b, b[0], escaped) else {
                hints.flag("unterminated-quote");
                break;
            };
            if b[0] == b'"' {
                tokens.push(&rest[..end]);
            } else {
                if code {
                    body_signals(&rest[1..end - 1].replace("''", "'"), hints)?;
                }
                tokens.push("?");
            }
            i += end;
        } else if ident_start(b[0]) {
            let end = b
                .iter()
                .position(|&c| !ident_start(c) && !c.is_ascii_digit() && c != b'$')
                .unwrap_or(b.len());
            let word = &lower[i..i + end];
            // SQL-standard compound bodies and COPY payloads need a real
            // grammar. Stop before their inner semicolons can become DDL.
            if !body && word == "atomic" && statement.last() == Some(&"begin") {
                hints.flag("compound-body-remainder-unparsed");
                break;
            }
            tokens.push(word);
            i += end;
        } else {
            if !body
                && b[0] == b';'
                && statement.first() == Some(&"copy")
                && statement.windows(2).any(|p| p == ["from", "stdin"])
            {
                hints.flag("copy-payload-remainder-unparsed");
                break;
            }
            tokens.push(&sql[i..i + 1]);
            if b[0] == b';' {
                start = tokens.len();
            }
            i += 1;
        }
    }
    Ok(tokens)
}

fn identifier(s: &str) -> bool {
    s.starts_with('"') || s.as_bytes().first().is_some_and(|&b| ident_start(b))
}

fn name(tokens: &[&str]) -> Option<String> {
    let [first, rest @ ..] = tokens else {
        return None;
    };
    if !identifier(first) {
        return None;
    }
    if let [".", second, ..] = rest {
        return identifier(second).then(|| format!("{first}.{second}"));
    }
    Some((*first).into())
}

fn skip_options<'a>(mut t: &'a [&'a str]) -> &'a [&'a str] {
    while let ["concurrently" | "if" | "not" | "exists" | "only", rest @ ..] = t {
        t = rest;
    }
    t
}

fn ddl(t: &[&str], h: &mut Hints) {
    let (action, mut tail) = match t {
        ["create", "or", "replace", tail @ ..] => ("create-or-replace", tail),
        [action, tail @ ..] => (*action, tail),
        _ => return,
    };
    if let ["default", "privileges", ..] = tail {
        h.security.insert("default-privileges".into());
        return;
    }
    while let [
        "constraint" | "temporary" | "temp" | "unique" | "unlogged",
        rest @ ..,
    ] = tail
    {
        tail = rest;
    }
    let (kind, names) = match tail {
        ["materialized", "view", names @ ..] => ("materialized-view", names),
        [
            kind @ ("schema" | "extension" | "function" | "procedure" | "table" | "view" | "index"
            | "trigger" | "policy" | "sequence" | "type" | "domain" | "role"
            | "publication" | "statistics" | "rule"),
            names @ ..,
        ] => (*kind, names),
        _ => {
            h.flag("unparsed-ddl");
            return;
        }
    };
    let names = skip_options(names);
    if kind == "index" && names.first() == Some(&"on") {
        h.flag("unnamed-index");
    } else if let Some(object) = name(names) {
        h.changes.insert(format!("{action}:{kind}:{object}"));
    } else {
        h.flag("missing-object-name");
    }
    if matches!(kind, "function" | "procedure") {
        h.flag("routine-signature-and-body");
    }
    if matches!(kind, "policy" | "role") {
        h.security.insert(format!("{action}-{kind}"));
    }
    if matches!(kind, "trigger" | "policy" | "index" | "rule")
        && let Some(on) = names.iter().position(|&s| s == "on")
        && let Some(table) = name(skip_options(&names[on + 1..]))
    {
        h.dependencies.insert(format!("on:{table}"));
    }
    if action == "drop" && names.contains(&",") {
        h.flag("drop-list-or-signature");
    }
    if names.contains(&"rename") {
        h.flag("rename");
    }
}

fn data_change(t: &[&str], h: &mut Hints) {
    let (action, tail) = match t {
        ["insert", "into", tail @ ..] => ("insert", tail),
        ["merge", "into", tail @ ..] => ("merge", tail),
        ["delete", "from", tail @ ..] => ("delete", tail),
        ["update", tail @ ..] => ("update", tail),
        ["truncate", "table", tail @ ..] | ["truncate", tail @ ..] => ("truncate", tail),
        ["copy", tail @ ..] if tail.contains(&"from") => ("copy-from", tail),
        _ => {
            h.flag("unparsed-data-change");
            return;
        }
    };
    if let Some(table) = name(skip_options(tail)) {
        h.data.insert(format!("{action}:{table}"));
        if matches!(action, "insert" | "copy-from" | "merge") {
            h.seeds.insert(table);
        }
    } else {
        h.flag("missing-data-target");
    }
}

// FROM and JOIN may introduce a subquery, a set-returning function or an
// inheritance modifier. Nested SELECTs are inspected by the same token walk.
fn query_source(relation: &str, tail: &[&str], h: &mut Hints) {
    let tail = tail.strip_prefix(&["lateral"]).unwrap_or(tail);
    let tail = match tail {
        ["only", "(", rest @ ..] | ["only", rest @ ..] => rest,
        ["rows", "from", ..] => {
            h.flag("table-function");
            return;
        }
        _ => tail,
    };
    let Some(target) = name(tail) else {
        return;
    };
    if matches!(tail, [_, "(", ..] | [_, ".", _, "(", ..]) {
        h.flag("table-function");
        h.dependencies.insert(format!("calls:{target}"));
    } else {
        h.dependencies.insert(format!("{relation}:{target}"));
    }
}

fn statement(t: &[&str], h: &mut Hints) {
    let Some(&first) = t.first() else {
        return;
    };
    let mut query = false;
    match first {
        "create" | "alter" | "drop" => {
            ddl(t, h);
            query = t.contains(&"select");
        }
        "grant" | "revoke" => {
            h.security.insert(first.into());
        }
        "insert" | "merge" | "update" | "delete" | "truncate" | "copy" => {
            data_change(t, h);
            query = first != "copy";
        }
        "with" => {
            h.flag("common-table-expression");
            query = true;
            let mut depth = 0usize;
            for (i, &token) in t.iter().enumerate() {
                match token {
                    "(" => depth += 1,
                    ")" => depth = depth.saturating_sub(1),
                    "insert" | "update" | "delete" | "merge" if depth == 0 => {
                        data_change(&t[i..], h);
                        break;
                    }
                    "select" if depth == 0 => break,
                    _ => {}
                }
            }
        }
        "do" => h.flag("anonymous-block"),
        "notify" if t.get(1).is_some_and(|s| identifier(s)) => h.flag("notification"),
        "select" | "call" => {
            h.flag("possible-call-effects");
            query = true;
        }
        "begin" | "commit" | "end" | "start" | "comment" | "set" | "reset" => {}
        _ => h.flag("unparsed-statement"),
    }
    if !matches!(first, "grant" | "revoke") {
        dynamic_signals(t, h);
    }
    for i in 0..t.len() {
        let signal = match &t[i..] {
            ["security", "definer", ..] => "security-definer",
            ["security", "invoker", ..] => "security-invoker",
            ["set" | "reset", "search_path", ..]
            | ["set", "local" | "session", "search_path", ..] => "search-path",
            ["enable", "row", "level", "security", ..] => "enable-rls",
            ["disable", "row", "level", "security", ..] => "disable-rls",
            ["no", "force", "row", "level", "security", ..] => "no-force-rls",
            ["force", "row", "level", "security", ..] if i == 0 || t[i - 1] != "no" => "force-rls",
            ["owner", "to", ..] => "owner",
            ["grant" | "revoke", ..] if t.starts_with(&["alter", "default", "privileges"]) => t[i],
            _ => "",
        };
        if !signal.is_empty() {
            h.security.insert(signal.into());
        }
        let (relation, tail) = match &t[i..] {
            ["references", rest @ ..] if matches!(first, "create" | "alter") => {
                ("references", rest)
            }
            ["execute", "function" | "procedure", rest @ ..] => ("calls", rest),
            ["from", rest @ ..]
                if query && (i == 0 || !matches!(t[i - 1], "delete" | "rows" | "distinct")) =>
            {
                ("from", rest)
            }
            ["join", rest @ ..] if query => ("join", rest),
            ["call", rest @ ..] if i == 0 => ("calls", rest),
            _ => continue,
        };
        if matches!(relation, "from" | "join") {
            query_source(relation, tail, h);
        } else if let Some(target) = name(skip_options(tail)) {
            h.dependencies.insert(format!("{relation}:{target}"));
        }
    }
}

fn inspect(sql: &str) -> Result<Hints> {
    let sql = sql.trim_start_matches('\u{feff}');
    let lower = sql.to_ascii_lowercase();
    let mut h = Hints::default();
    let tokens = lex(sql, &lower, &mut h, false)?;
    for t in tokens.split(|&token| token == ";") {
        statement(t, &mut h);
    }
    if h.changes.is_empty()
        && h.security.is_empty()
        && h.data.is_empty()
        && !h.flags.contains("notification")
    {
        h.flag("no-direct-effect-identified");
    }
    Ok(h)
}

#[cfg(test)]
mod tests {
    use super::*;
    const OID: &str = "0123456789abcdef0123456789abcdef01234567";

    fn record(version: &str, slug: &str) -> String {
        format!("100644 blob {OID}\t{DIRECTORY}{version}_{slug}.sql\0")
    }

    #[test]
    fn only_a_full_commit_id_can_be_queried() {
        assert!(full_id(OID));
        for wrong in [
            "HEAD",
            "--help",
            &OID[..39],
            &format!("{OID}0"),
            &"x".repeat(40),
        ] {
            assert!(!full_id(wrong));
        }
    }

    #[test]
    fn strict_tree_retains_non_clock_suffix_and_rejects_bad_sources() {
        let first = record("20261208112761", "initial_setup");
        let later = record("20261208112762", "later");
        let good = format!("{first}{later}");
        let entries = parse_tree(&good).unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].version, "20261208112761");
        assert_eq!(entries[0].slug, "initial_setup");
        for bad in [
            String::new(),
            first.replace("100644", "120000"),
            first.replace("blob", "tree"),
            first.replace(OID, "abc"),
            first.replace(DIRECTORY, "elsewhere/"),
            first.replace('\0', ""),
            record("20261208112761", "sub/path"),
            record("1", "short"),
            record("20261208112761", "bad\tname"),
            format!("{later}{first}"),
            format!("{first}{}", record("20261208112761", "other")),
        ] {
            assert!(parse_tree(&bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn raw_batch_requires_the_expected_blob_and_exact_framing() {
        let good = format!("{OID} blob 4\nok\r\n\n");
        let mut budget = 5;
        assert_eq!(
            read_blob(&mut good.as_bytes(), OID, &mut budget).unwrap(),
            "ok\r\n"
        );
        assert_eq!(budget, 1);
        assert!(read_blob(&mut good.as_bytes(), OID, &mut budget).is_err());
        for malformed in [
            good.replace("blob", "tree"),
            good.replace(OID, "bad"),
            good.replace(" 4", " -1"),
            good.replace(" 4", " 2"),
            good.replace(" 4", " 5"),
            good.replace("ok", "o\0"),
            format!("{OID} blob {}\n", MAX_BLOB + 1),
            format!("{OID} missing\n"),
            format!("{OID} blob 2\nok!"),
        ] {
            let mut limit = usize::MAX;
            assert!(read_blob(&mut malformed.as_bytes(), OID, &mut limit).is_err());
        }
    }

    #[test]
    fn ignores_nested_comments_literals_and_runtime_changes() {
        let sql = r#"
          -- DROP TABLE nope; EXECUTE bogus;
          /* nested /* GRANT DELETE */ ALTER TABLE hidden ENABLE ROW LEVEL SECURITY; */
          CREATE OR REPLACE FUNCTION "Odd"."f""n"(text) RETURNS text
          LANGUAGE plpgsql SECURITY DEFINER SET search_path = '' AS $Body$
            BEGIN
              /* EXECUTE format('fake'); */
              DELETE FROM unseen WHERE text = 'EXECUTE x; pg_get_functiondef(0);';
              RETURN $body$DROP TABLE opaque;$body$;
            END
          $Body$;
          SELECT E'it\'s a test; DROP TABLE hidden;', 'x''; UPDATE nope SET x=0;';
          SELECT $$REVOKE ALL; execute evil;$$;
        "#;
        let h = inspect(sql).unwrap();
        assert_eq!(
            list(&h.changes),
            "create-or-replace:function:\"Odd\".\"f\"\"n\""
        );
        assert_eq!(list(&h.security), "search-path|security-definer");
        assert!(h.data.is_empty() && h.dependencies.is_empty());
        assert!(
            !h.flags.contains("dynamic-sql") && !h.flags.contains("function-definition-review")
        );
        assert!(h.flags.contains("routine-signature-and-body"));
    }

    #[test]
    fn patch_scripts_are_reviewed_without_replaying_fragments() {
        // Mirrors the DO block and nested old/new literals used by the finance patch.
        let h = inspect(
            r#"
          begin;
          do $migration$
          declare definition text := pg_catalog.pg_get_functiondef('private.f(date)'::regprocedure);
          begin
            definition := replace(definition, $old$UPDATE unrelated SET n = 0;$old$,
              $new$DELETE FROM unrelated;$new$);
            execute definition;
          end;
          $migration$;
          commit;
        "#,
        )
        .unwrap();
        for flag in [
            "anonymous-block",
            "dynamic-sql",
            "function-definition-review",
            "no-direct-effect-identified",
        ] {
            assert!(h.flags.contains(flag), "{flag}");
        }
        assert!(h.changes.is_empty() && h.data.is_empty() && h.dependencies.is_empty());
        let function = inspect(
            "create function f() returns void as 'begin execute ''fake''; end' language plpgsql;",
        )
        .unwrap();
        assert!(function.flags.contains("dynamic-sql"));
    }

    #[test]
    fn static_schema_and_security_signals_do_not_confuse_execute_privileges_with_dynamic_sql() {
        let h = inspect(
            "
            CREATE TABLE IF NOT EXISTS public.x(id integer REFERENCES auth.users(id));
            CREATE UNIQUE INDEX CONCURRENTLY IF NOT EXISTS ix ON ONLY public.x(id);
            ALTER TABLE ONLY public.x ENABLE ROW LEVEL SECURITY;
            ALTER TABLE public.x NO FORCE ROW LEVEL SECURITY;
            CREATE POLICY p ON public.x USING (true);
            CREATE CONSTRAINT TRIGGER t AFTER INSERT ON public.x EXECUTE FUNCTION private.check_x();
            REVOKE EXECUTE ON FUNCTION private.check_x() FROM public;
            GRANT EXECUTE ON FUNCTION private.check_x() TO authenticated;
            ALTER DEFAULT PRIVILEGES IN SCHEMA public REVOKE EXECUTE ON FUNCTIONS FROM public;
            DROP FUNCTION IF EXISTS private.legacy();
        ",
        )
        .unwrap();
        for change in [
            "create:table:public.x",
            "create:index:ix",
            "create:trigger:t",
            "alter:table:public.x",
            "create:policy:p",
            "drop:function:private.legacy",
        ] {
            assert!(h.changes.contains(change), "{change}");
        }
        assert_eq!(
            list(&h.dependencies),
            "calls:private.check_x|on:public.x|references:auth.users"
        );
        for signal in [
            "enable-rls",
            "no-force-rls",
            "grant",
            "revoke",
            "default-privileges",
            "create-policy",
        ] {
            assert!(h.security.contains(signal), "{signal}");
        }
        assert!(!h.flags.contains("dynamic-sql") && !h.security.contains("force-rls"));
        assert!(h.data.is_empty());
    }

    #[test]
    fn distinguishes_top_level_writes_from_reads_and_seed_candidates() {
        let h = inspect(
            "
            WITH a AS (SELECT * FROM schema_name.source JOIN public.y ON true)
            INSERT INTO public.codes SELECT * FROM a ON CONFLICT DO UPDATE SET n = 1;
            UPDATE ONLY public.x SET value = 'DROP TABLE hidden;';
            DELETE FROM public.stale WHERE id IS DISTINCT FROM new_id;
            TRUNCATE TABLE public.staging;
        ",
        )
        .unwrap();
        assert_eq!(
            list(&h.data),
            "delete:public.stale|insert:public.codes|truncate:public.staging|update:public.x"
        );
        assert_eq!(list(&h.seeds), "public.codes");
        assert_eq!(
            list(&h.dependencies),
            "from:a|from:schema_name.source|join:public.y"
        );
        assert!(h.flags.contains("common-table-expression"));
        assert!(h.changes.is_empty());
    }

    #[test]
    fn query_sources_distinguish_relations_from_modifiers_subqueries_and_calls() {
        let h = inspect(
            "
            SELECT * FROM ONLY public.items i
            JOIN LATERAL (SELECT * FROM ONLY (private.hidden)) x ON true
            CROSS JOIN LATERAL private.expand(i.id) expanded
            JOIN ONLY public.groups g ON true;
            SELECT * FROM unnest(array[1, 2]);
            SELECT * FROM ROWS FROM (generate_series(1,2)) s;
            SELECT * FROM (SELECT * FROM public.real_source) sub;
            COPY public.t FROM STDIN;
        ",
        )
        .unwrap();
        assert_eq!(
            list(&h.dependencies),
            "calls:private.expand|calls:unnest|from:private.hidden|from:public.items|from:public.real_source|join:public.groups"
        );
        assert!(h.flags.contains("table-function"));
    }

    #[test]
    fn notifications_are_explicit_and_never_hide_unknown_statements() {
        let h = inspect("NOTIFY pgrst, 'reload schema';").unwrap();
        assert_eq!(list(&h.flags), "notification");
        assert!(h.data.is_empty() && h.dependencies.is_empty());
        let mixed = inspect("NOTIFY pgrst; UNKNOWN command;").unwrap();
        assert!(mixed.flags.contains("notification") && mixed.flags.contains("unparsed-statement"));
        let opaque = inspect("SELECT 'NOTIFY pgrst'; -- NOTIFY pgrst").unwrap();
        assert!(!opaque.flags.contains("notification"));
    }

    #[test]
    fn ambiguous_boundaries_cannot_turn_content_into_ddl() {
        for (sql, flag) in [
            ("select 'foo; DROP TABLE nope;", "unterminated-quote"),
            (
                "/* outer /* nested */ DROP TABLE nope;",
                "unterminated-comment",
            ),
            (
                "do $tag$ begin; DROP TABLE nope; $TAG$;",
                "unterminated-dollar-quote",
            ),
            (
                "COPY public.t FROM STDIN;\nDROP TABLE nope;\n\\.",
                "copy-payload-remainder-unparsed",
            ),
            (
                "CREATE FUNCTION f() RETURNS int LANGUAGE sql BEGIN ATOMIC SELECT 1; DROP TABLE nope; END;",
                "compound-body-remainder-unparsed",
            ),
        ] {
            let h = inspect(sql).unwrap();
            assert!(h.flags.contains(flag), "{flag}");
            assert!(h.changes.iter().all(|s| !s.contains("nope")));
        }
        assert!(inspect(&";".repeat(MAX_TOKENS + 1)).is_err());
    }

    #[test]
    fn tsv_is_bounded_to_one_row_and_never_promotes_a_hint_to_a_decision() {
        let tree = record("20261208112761", "test_row");
        let entry = &parse_tree(&tree).unwrap()[0];
        let h = inspect(
            "\u{feff}CREATE TABLE \"a|b%\t\nÄ\"(x text); INSERT INTO x VALUES ('sensitive');",
        )
        .unwrap();
        let row = h.row(OID, entry);
        assert_eq!(row, h.row(OID, entry));
        assert_eq!(row.lines().count(), 1);
        assert_eq!(row.split('\t').count(), HEADER.split('\t').count());
        assert!(row.contains("\ttest row\tmixed\tcreate:table:\"a%7Cb%25%09%0AÄ\""));
        assert!(!row.contains("sensitive"));
        assert!(row.ends_with("\tunknown\trequired\n"));
    }
}
