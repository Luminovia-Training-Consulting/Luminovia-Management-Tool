//! Reproducible, dependency-free worktree inventory. Counts textual markers,
//! not statements at runtime. Does not read credentials or connect to a DB.
use std::{
    fs,
    io::{self, Write},
    path::Path,
};

#[derive(Default, Debug, PartialEq)]
struct Counts {
    queries: usize,
    raw: usize,
    asserted: usize,
    bound_statements: usize,
}

fn markers(source: &str) -> Counts {
    Counts {
        // SQLx also exposes query::Query as a Rust type. It performs no access.
        queries: source.matches("sqlx::query").count()
            - source.matches("sqlx::query::Query").count(),
        raw: source.matches("sqlx::raw_sql").count(),
        bound_statements: ["query_with", "query_scalar_with", "query_as_with"]
            .iter()
            .map(|name| source.matches(&format!("sqlx::{name}")).count())
            .sum(),
        asserted: source.matches("AssertSqlSafe(").count(),
    }
}

fn visit(
    path: &Path,
    root: &Path,
    inspect: &mut impl FnMut(&Path, &str) -> io::Result<()>,
) -> io::Result<()> {
    let mut entries = fs::read_dir(path)?.collect::<io::Result<Vec<_>>>()?;
    entries.sort_unstable_by_key(|e| e.file_name());
    for entry in entries {
        let kind = entry.file_type()?;
        let path = entry.path();
        if kind.is_symlink() {
            return Err(io::Error::other(format!(
                "unexpected symlink {}",
                path.display()
            )));
        }
        if kind.is_dir() {
            visit(&path, root, inspect)?;
        } else if kind.is_file() && path.extension().is_some_and(|ext| ext == "rs") {
            let name = path.strip_prefix(root).map_err(io::Error::other)?;
            inspect(name, &fs::read_to_string(&path)?)?;
        }
    }
    Ok(())
}

/// Look beyond the SQLx crate, including shell installers, tests and frontend
/// sources. Emit paths and counts only. Avoid traversing local build caches.
fn repository(out: &mut impl Write) -> io::Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .ok_or_else(|| io::Error::other("missing repository root"))?;
    let files = std::process::Command::new("git")
        .current_dir(root)
        .args(["ls-files", "-z", "--cached", "--deduplicate"])
        .output()?;
    if !files.status.success() {
        return Err(io::Error::other("cannot enumerate tracked sources"));
    }
    writeln!(out, "file\tstatement_candidates\tsql_file")?;
    for raw in files.stdout.split(|b| *b == 0).filter(|s| !s.is_empty()) {
        let name = std::str::from_utf8(raw).map_err(io::Error::other)?;
        let file = root.join(name);
        let extension = file
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or_default();
        if !matches!(
            extension,
            "sql"
                | "rs"
                | "ts"
                | "tsx"
                | "js"
                | "mjs"
                | "cjs"
                | "jsx"
                | "py"
                | "sh"
                | "bash"
                | "yml"
                | "yaml"
                | "ps1"
                | "sqlx"
                | "psql"
        ) || file.is_symlink()
            || !file.is_file()
        {
            continue;
        }
        let count = statement_candidates(&fs::read_to_string(&file)?);
        if count > 0 || extension == "sql" {
            writeln!(
                out,
                "{}\t{count}\t{}",
                name.escape_default(),
                u8::from(extension == "sql")
            )?;
        }
    }
    out.flush()
}

// A conservative review aid. A complete parser would have to expand macros,
// embedded scripts and generated DDL in every supported source language.
fn statement_candidates(source: &str) -> usize {
    let mut count = 0;
    let mut previous = "";
    let mut lower = source.to_ascii_lowercase();
    if lower.contains(['\n', '\r', '\t']) {
        lower = lower.replace(['\n', '\r', '\t'], " ");
    }
    // A chained SeaQuery method can otherwise look like SELECT DISTINCT.
    if lower.contains("query::select()") {
        lower = lower.replace("query::select()", "select_builder");
    }
    // A bound INSERT privilege followed by Rust .into() is not an INSERT statement.
    if lower.contains(r#".arg("insert")"#) {
        lower = lower.replace(r#".arg("insert")"#, "insert_privilege");
    }
    for token in lower
        .split(|ch: char| !(ch.is_ascii_alphanumeric() || ch == '_'))
        .filter(|word| !word.is_empty())
    {
        if matches!(
            (previous, token),
            ("insert", "into")
                | ("delete", "from")
                | ("merge", "into")
                | ("select", "distinct" | "exists")
                | (
                    "create" | "alter" | "drop",
                    "table"
                        | "view"
                        | "function"
                        | "trigger"
                        | "policy"
                        | "index"
                        | "schema"
                        | "procedure"
                        | "role"
                )
                | ("replace", "view" | "function" | "procedure")
                | ("truncate", "table")
        ) {
            count += 1;
        }
        previous = token;
    }
    for statement in lower.split(';') {
        for (start, end) in [("select ", "from "), ("update ", "set ")] {
            if let Some((_, tail)) = statement.split_once(start)
                && tail.contains(end)
            {
                count += 1;
            }
        }
    }
    count
}

/// Keep file ownership stable while counts fall. Report newly introduced
/// legacy paths instead of silently excluding them from the worklists.
fn worklists(out: &mut impl Write) -> io::Result<()> {
    use std::collections::BTreeMap;
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = BTreeMap::new();
    for row in include_str!("data_access_worklists.tsv").lines().skip(1) {
        let mut fields = row.splitn(3, '\t');
        let mut number = || {
            fields
                .next()
                .and_then(|v| v.parse::<usize>().ok())
                .ok_or_else(|| io::Error::other(row.to_owned()))
        };
        let lane = number()?;
        let initial = number()?;
        let path = fields
            .next()
            .ok_or_else(|| io::Error::other(row.to_owned()))?;
        if !(1..=6).contains(&lane)
            || initial == 0
            || files.insert(path, (lane, initial, 0)).is_some()
        {
            return Err(io::Error::other(format!("invalid worklist entry {row}")));
        }
    }
    visit(&root, &root, &mut |name, source| {
        let c = markers(source);
        let pending = c.queries - c.bound_statements;
        if pending > 0 {
            let path = name.to_string_lossy().replace('\\', "/");
            files
                .get_mut(path.as_str())
                .ok_or_else(|| io::Error::other(format!("unassigned legacy file {path}")))?
                .2 = pending;
        }
        Ok(())
    })?;
    let mut tasks: Vec<_> = files.into_iter().collect();
    tasks.sort_by_key(|(_, (lane, _, pending))| (*lane, std::cmp::Reverse(*pending)));
    writeln!(out, "lane\tbaseline\tremaining\tfile")?;
    for (path, (lane, initial, pending)) in tasks {
        writeln!(out, "{lane}\t{initial}\t{pending}\t{path}")?;
    }
    out.flush()
}

fn main() -> io::Result<()> {
    if std::env::args_os()
        .nth(1)
        .is_some_and(|s| s == "--worklists")
    {
        return worklists(&mut io::BufWriter::new(io::stdout().lock()));
    }
    if std::env::args_os()
        .nth(1)
        .is_some_and(|s| s == "--repository")
    {
        return repository(&mut io::BufWriter::new(io::stdout().lock()));
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut out = io::BufWriter::new(io::stdout().lock());
    writeln!(
        out,
        "query_markers\traw_sql\tassert_sql_safe\tfile\twith_arguments"
    )?;
    visit(&root, &root, &mut |name, source| {
        let counts = markers(source);
        if counts != Counts::default() {
            writeln!(
                out,
                "{}\t{}\t{}\t{}\t{}",
                counts.queries,
                counts.raw,
                counts.asserted,
                name.display(),
                counts.bound_statements
            )?;
        }
        Ok(())
    })?;
    out.flush()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn backend_legacy_query_count_must_not_grow() -> io::Result<()> {
        let mut out = Vec::new();
        worklists(&mut out)?;
        // Independent ceilings prevent progress in one area masking regressions elsewhere.
        let ceilings = [0, 0, 1, 1, 1, 0];
        let mut totals = [0usize; 6];
        let mut remaining = [0usize; 6];
        for line in std::str::from_utf8(&out).unwrap().lines().skip(1) {
            let mut fields = line.split('\t');
            let lane = fields.next().unwrap().parse::<usize>().unwrap();
            let baseline = fields.next().unwrap().parse::<usize>().unwrap();
            let pending = fields.next().unwrap().parse::<usize>().unwrap();
            let path = fields.next().unwrap();
            assert!(
                pending <= baseline,
                "{path} exceeded its original {baseline} markers with {pending}"
            );
            totals[lane - 1] += baseline;
            remaining[lane - 1] += pending;
        }
        assert_eq!(totals, [466; 6]);
        for (index, (count, ceiling)) in remaining.into_iter().zip(ceilings).enumerate() {
            assert!(
                count <= ceiling,
                "worklist {} grew to {count} legacy SQLx markers (maximum {ceiling})",
                index + 1
            );
        }
        Ok(())
    }

    #[test]
    fn finds_multiline_operations_without_treating_builder_methods_as_sql() {
        assert_eq!(statement_candidates(r#"q.arg("INSERT").into()"#), 0);
        assert!(statement_candidates("INSERT INTO jobs") > 0);
        assert!(statement_candidates("CREATE OR REPLACE\nVIEW test") > 0);
        assert!(statement_candidates("DELETE\n FROM test") > 0);
        assert_eq!(
            statement_candidates("Query::select().distinct().column(name).from(table)"),
            0
        );
    }

    #[test]
    fn distinguishes_parameterized_calls_from_dynamic_and_batch_markers() {
        let input = "let q: sqlx::query::Query; sqlx::query_as(A); sqlx::query_scalar(B); sqlx::query(AssertSqlSafe(c)); sqlx::raw_sql(D); sqlx::query_as_with::<_, Row, _>(sql,args)";
        assert_eq!(
            markers(input),
            Counts {
                queries: 4,
                bound_statements: 1,
                raw: 1,
                asserted: 1
            }
        );
    }

    #[test]
    fn migrated_modules_only_execute_queries_in_daos() -> io::Result<()> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("crates/luminovia-db/src/invoice_repository");
        let mut files = 0;
        let mut inspect = |path: &Path, source: &str| {
            let name = path.file_name().unwrap().to_str().unwrap();
            if name == "dao.rs" || name.ends_with("_dao.rs") {
                return Ok(());
            }
            files += 1;
            assert_eq!(
                statement_candidates(source),
                0,
                "embedded statement in {}",
                path.display()
            );
            for token in [
                "sqlx::query",
                "query(",
                "query_scalar(",
                "query_as(",
                ".execute(",
                ".fetch(",
                ".fetch_optional(",
                ".fetch_all(",
                ".fetch_one(",
                "raw_sql(",
                "AssertSqlSafe(",
            ] {
                assert!(
                    !source.contains(token),
                    "move {token} in {} into its DAO",
                    path.display()
                );
            }
            Ok(())
        };
        inspect(
            Path::new("training.rs"),
            &fs::read_to_string(root.join("training.rs"))?,
        )?;
        visit(&root.join("training"), &root, &mut inspect)?;
        inspect(
            Path::new("readiness.rs"),
            &fs::read_to_string(root.join("readiness.rs"))?,
        )?;
        visit(&root.join("readiness"), &root, &mut inspect)?;
        for module in [
            "academy",
            "academy_capacity",
            "academy_profile",
            "academy_upload",
            "access",
            "access_files",
            "accounting",
            "records",
            "work",
            "workflow",
            "progress",
            "notice_policy",
            "consent_effects",
            "orders/recorded",
            "jobs/transfer/market",
            "coursework/moderation",
            "preferences/series/write",
            "topics",
            "topics/groups",
            "topics/invitations",
            "coursework/actions",
            "materials/packages",
            "jobs/release/appeals",
            "claims/intake",
            "assessments/bank",
            "mail_worker/recipient",
            "comments/discussion",
            "comments/teaching",
            "mail_worker/outbox",
            "mail_worker/prepare",
            "mail_worker/reminders",
            "mail_worker/reminder_delivery",
            "jobs/changes/consent/apply",
            "jobs/changes/consent/calendar",
            "jobs/changes/consent/group",
            "pathways/portfolio_write",
            "claims/commerce",
            "submission",
            "nested",
            "notification_create",
            "archives/saved",
            "archives/drafts",
            "assistance/topics",
            "staff",
            "portal",
            "pwa",
            "branding",
            "staff_api/service",
            "staff_api/favourites",
            "deletion_review/connection",
            "deletion_review/other",
            "deletion_review/handoff",
            "deletion_review/handoff/fences",
            "forecast",
            "summary",
            "chat_effects",
            "handover",
            "schedule_webhooks",
            "targets",
            "learning_scan/submission",
            "learning_files/library",
            "deletion_review/removal/apply",
            "deletion_review/authority",
            "deletion_review/entities",
            "deletion_review/platform",
            "oversight/system",
        ] {
            let file = Path::new(module).with_extension("rs");
            inspect(&file, &fs::read_to_string(root.join(&file))?)?;
            if matches!(
                module,
                "accounting"
                    | "records"
                    | "work"
                    | "workflow"
                    | "progress"
                    | "academy_capacity"
                    | "academy_profile"
                    | "academy_upload"
                    | "access"
                    | "access_files"
                    | "academy"
                    | "notice_policy"
                    | "consent_effects"
                    | "notification_create"
            ) && root.join(module).is_dir()
            {
                visit(&root.join(module), &root, &mut inspect)?;
            }
        }
        let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
        for (name, rel) in [
            (
                "academy_operator/mod.rs",
                "crates/luminovia-ops/src/academy_operator/mod.rs",
            ),
            (
                "academy_operator/access.rs",
                "crates/luminovia-ops/src/academy_operator/access.rs",
            ),
            (
                "academy_operator/licence.rs",
                "crates/luminovia-ops/src/academy_operator/licence.rs",
            ),
            (
                "academy_operator/first_profile.rs",
                "crates/luminovia-ops/src/academy_operator/first_profile.rs",
            ),
            (
                "academy_operator/administrator.rs",
                "crates/luminovia-ops/src/academy_operator/administrator.rs",
            ),
            (
                "academy_operator/status.rs",
                "crates/luminovia-ops/src/academy_operator/status.rs",
            ),
            (
                "maintenance/alerts/mod.rs",
                "crates/luminovia-ops/src/maintenance/alerts/mod.rs",
            ),
            (
                "calendar/direct.rs",
                "crates/luminovia-api/src/calendar/direct.rs",
            ),
            (
                "maintenance/mod.rs",
                "crates/luminovia-ops/src/maintenance/mod.rs",
            ),
            (
                "maintenance/auth_events/mod.rs",
                "crates/luminovia-ops/src/maintenance/auth_events/mod.rs",
            ),
            (
                "maintenance/push.rs",
                "crates/luminovia-ops/src/maintenance/push.rs",
            ),
            (
                "maintenance/chat.rs",
                "crates/luminovia-ops/src/maintenance/chat.rs",
            ),
            (
                "maintenance/publication/mod.rs",
                "crates/luminovia-ops/src/maintenance/publication/mod.rs",
            ),
            (
                "maintenance/publication/course.rs",
                "crates/luminovia-ops/src/maintenance/publication/course.rs",
            ),
            (
                "maintenance/publication/matching.rs",
                "crates/luminovia-ops/src/maintenance/publication/matching.rs",
            ),
            (
                "maintenance/publication/job.rs",
                "crates/luminovia-ops/src/maintenance/publication/job.rs",
            ),
        ] {
            inspect(Path::new(name), &fs::read_to_string(manifest.join(rel))?)?;
        }
        inspect(
            Path::new("exam_papers.rs"),
            &fs::read_to_string(root.join("exam_papers.rs"))?,
        )?;
        for name in [
            "changes",
            "changes/detail",
            "publish",
            "discovery",
            "own",
            "matching",
            "briefing",
            "dispatch/history",
            "picker",
            "handoffs",
            "views",
        ] {
            let path = Path::new("jobs").join(name);
            let file = path.with_extension("rs");
            inspect(&file, &fs::read_to_string(root.join(&file))?)?;
            // Change listing is migrated. Consent and company mutation modules still have their own statements.
            if !matches!(name, "changes" | "changes/detail") {
                visit(&root.join(path), &root, &mut inspect)?;
            }
        }
        inspect(
            Path::new("invoice_repository.rs"),
            &fs::read_to_string(root.with_extension("rs"))?,
        )?;
        assert!(files > 9);
        Ok(())
    }

    #[test]
    fn all_job_queries_are_bound_and_executed_by_daos() -> io::Result<()> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("crates/luminovia-db/src/invoice_repository");
        let mut inspect = |path: &Path, source: &str| {
            let name = path.file_name().unwrap().to_string_lossy();
            let counts = markers(source);
            assert_eq!(counts.raw + counts.asserted, 0, "{}", path.display());
            assert_eq!(
                counts.queries,
                counts.bound_statements,
                "{}",
                path.display()
            );
            if name != "dao.rs" && !name.ends_with("_dao.rs") {
                assert_eq!(counts.queries, 0, "{}", path.display());
                for token in [
                    "sqlx::Executor",
                    ".fetch_optional(",
                    ".fetch_all(",
                    ".fetch_one(",
                ] {
                    assert!(!source.contains(token), "{} in {}", token, path.display());
                }
            }
            Ok(())
        };
        inspect(
            Path::new("jobs.rs"),
            &fs::read_to_string(root.join("jobs.rs"))?,
        )?;
        visit(&root.join("jobs"), &root, &mut inspect)
    }

    // A query can be constructed elsewhere and passed into a service. Check
    // stream consumption as well as constructors, including multiline chains.
    fn direct_stream(source: &str) -> Option<&'static str> {
        let compact: String = source.split_whitespace().collect();
        [
            ".begin_with(",
            ".fetch(",
            ".fetch_all(",
            ".fetch_one(",
            ".fetch_optional(",
            ".fetch_many(",
            ".execute_many(",
            "sqlx::Executor",
            "query::Query<",
            "PgArguments",
        ]
        .into_iter()
        .find(|token| compact.contains(token))
    }

    #[test]
    fn detects_forwarded_queries_without_counting_domain_commands() {
        for source in [
            "q.fetch(db)",
            "q.\n fetch_one (db)",
            "use sqlx::{postgres::PgArguments};",
            "sqlx::query::Query<'_, Postgres, A>",
            "tx.execute_many(stmt)",
        ] {
            assert!(direct_stream(source).is_some(), "{source}");
        }
        assert!(direct_stream("command.execute(db).await").is_none());
        assert!(direct_stream("use sea_query::Query;").is_none());
    }

    #[test]
    fn every_sqlx_call_has_a_dao_and_a_reviewed_mode() -> io::Result<()> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        visit(&root, &root, &mut |path, source| {
            let name = path.to_string_lossy().replace('\\', "/");
            let counts = markers(source);
            if name != "transaction_dao.rs" {
                for opener in [
                    "begin isolation level ",
                    "begin read only;",
                    "set transaction isolation level ",
                ] {
                    assert!(!source.to_ascii_lowercase().contains(opener), "{name}");
                }
                assert!(!source.contains(".begin_with("), "{name}");
            }
            if !name.ends_with("/dao.rs") && !name.ends_with("_dao.rs") {
                assert_eq!(counts.queries, 0, "{name}");
                assert_eq!(direct_stream(source), None, "{name}");
            }
            for token in [
                "sqlx::Executor::",
                "Executor::execute(",
                "sqlx::query!(",
                "sqlx::query_as!(",
                "sqlx::query_scalar!(",
                "sqlx::raw_sql(",
            ] {
                assert!(!source.contains(token), "{token} in {name}");
            }
            let ceiling = match name.as_str() {
                "transaction_dao.rs" => 1,
                "invoice_repository/deletion_review/graph_dao.rs" => 1,
                "invoice_repository/mail_worker/recipient/snapshot_dao.rs" => 1,
                _ => 0,
            };
            assert!(
                counts.queries - counts.bound_statements <= ceiling,
                "{name}"
            );
            Ok(())
        })
    }

    #[test]
    fn fixed_transaction_operations_stay_closed_and_scoped() -> io::Result<()> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let source = fs::read_to_string(root.join("crates/luminovia-db/src/transaction_dao.rs"))?;
        let implementation = source.split("#[cfg(test)]").next().unwrap();
        let (locks, profiles) = implementation.split_once("pub enum Profile").unwrap();
        assert_eq!(locks.matches("Self::").count(), 9);
        assert_eq!(profiles.matches("Self::").count(), 4);
        assert_eq!(profiles.matches("begin isolation level ").count(), 5);
        assert_eq!(profiles.matches(".begin_with(self.opening())").count(), 2);
        assert_eq!(implementation.matches("lock table ").count(), 8);
        assert_eq!(
            implementation
                .matches("set constraints all immediate")
                .count(),
            1
        );
        assert_eq!(
            implementation
                .matches("sqlx::query(self.statement())")
                .count(),
            1
        );
        for literal in implementation.split('"').skip(1).step_by(2) {
            assert_eq!(statement_candidates(literal), 0, "{literal}");
        }
        for token in ["AssertSqlSafe", "format!", "Box::leak", "include_str!"] {
            assert!(!implementation.contains(token), "{token}");
        }
        for (file, operation) in [
            (
                "crates/luminovia-ops/src/academy_operator/session_dao.rs",
                "AcademyInstallation",
            ),
            (
                "crates/luminovia-ops/src/academy_operator/session_dao.rs",
                "AcademyUsers",
            ),
            (
                "crates/luminovia-ops/src/maintenance/alerts/dao.rs",
                "CourseAlerts",
            ),
            ("crates/luminovia-ops/src/maintenance/dao.rs", "Maintenance"),
            (
                "crates/luminovia-ops/src/maintenance/publication/dao.rs",
                "Publication",
            ),
            (
                "crates/luminovia-ops/src/maintenance/auth_events/dao.rs",
                "AuthEvents",
            ),
        ] {
            let code = fs::read_to_string(root.join(file))?;
            assert_eq!(
                code.matches(&format!("transaction_dao::Operation::{operation}"))
                    .count(),
                1,
                "{file}"
            );
        }
        Ok(())
    }

    #[test]
    fn binary_dao_exceptions_are_bounded() -> io::Result<()> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        for (file, rel, ceiling) in [
            (
                "calendar/dao.rs",
                "crates/luminovia-api/src/calendar/dao.rs",
                0,
            ),
            (
                "worker/dispatch/role_dao.rs",
                "crates/luminovia-workers/src/worker/dispatch/role_dao.rs",
                0,
            ),
            (
                "academy_operator/session_dao.rs",
                "crates/luminovia-ops/src/academy_operator/session_dao.rs",
                0,
            ),
            (
                "academy_operator/status_dao.rs",
                "crates/luminovia-ops/src/academy_operator/status_dao.rs",
                0,
            ),
            (
                "maintenance/dao.rs",
                "crates/luminovia-ops/src/maintenance/dao.rs",
                0,
            ),
            (
                "maintenance/auth_events/dao.rs",
                "crates/luminovia-ops/src/maintenance/auth_events/dao.rs",
                0,
            ),
            (
                "maintenance/alerts/dao.rs",
                "crates/luminovia-ops/src/maintenance/alerts/dao.rs",
                0,
            ),
            (
                "maintenance/publication/dao.rs",
                "crates/luminovia-ops/src/maintenance/publication/dao.rs",
                0,
            ),
            (
                "maintenance/push/dao.rs",
                "crates/luminovia-ops/src/maintenance/push/dao.rs",
                0,
            ),
        ] {
            let source = fs::read_to_string(root.join(rel))?;
            let calls = markers(&source);
            assert!(calls.queries - calls.bound_statements <= ceiling, "{file}");
            assert_eq!(calls.asserted + calls.raw, 0, "{file}");
            for fragment in ["Expr::cust", "Expr::Custom", "Expr::raw"] {
                assert!(!source.contains(fragment), "{file}");
            }
        }
        Ok(())
    }

    #[test]
    fn builder_daos_reject_inline_fragments_and_track_legacy_calls() -> io::Result<()> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("crates/luminovia-db/src/invoice_repository");
        for (file, remaining) in [
            ("jobs/changes/dao.rs", 0),
            ("jobs/discovery/dao.rs", 0),
            ("jobs/own/dao.rs", 0),
            ("jobs/matching/dao.rs", 0),
            ("jobs/briefing/dao.rs", 0),
            ("jobs/dispatch/history/dao.rs", 0),
            ("jobs/picker/dao.rs", 0),
            ("jobs/handoffs/dao.rs", 0),
            ("jobs/views/dao.rs", 0),
            ("jobs/publish/dao.rs", 0),
            ("academy_capacity/dao.rs", 0),
            ("academy_profile/branding/dao.rs", 0),
            ("academy_profile/customer/dao.rs", 0),
            ("academy_profile/dao.rs", 0),
            ("academy_profile/exams/dao.rs", 0),
            ("academy_profile/personal/dao.rs", 0),
            ("academy_profile/support/dao.rs", 0),
            ("academy_upload/allocation/dao.rs", 0),
            ("academy_upload/dao.rs", 0),
            ("academy_upload/status/dao.rs", 0),
            ("access/dao.rs", 0),
            ("catalogue/qualifications/dao.rs", 0),
            ("billing_upload/dao.rs", 0),
            ("catalogue/operations_dao.rs", 0),
            ("claims/ledger_dao.rs", 0),
            ("deletion_review/authority/wire_read_dao.rs", 0),
            ("deletion_review/roots_dao.rs", 0),
            ("editor/dao.rs", 0),
            ("enrolments/dao.rs", 0),
            ("invitations_admin/reservation_dao.rs", 0),
            ("jobs/activity_dao.rs", 0),
            ("mail_settings/transport_dao.rs", 0),
            ("plan/calendar/dao.rs", 0),
            ("plan/catalogue/dao.rs", 0),
            ("plan/course_tools/dao.rs", 0),
            ("plan/dao.rs", 0),
            ("plan/learning/dao.rs", 0),
            ("preferences/planner/batch/batch_dao.rs", 0),
            ("academy_activity_dao.rs", 0),
            ("attendance/dao.rs", 0),
            ("course_series/dao.rs", 0),
            ("course_series/slots_dao.rs", 0),
            ("coursework/review_dao.rs", 0),
            ("deletion_review/catalog_dao.rs", 0),
            ("deletion_review/removal/apply_dao.rs", 0),
            ("deletion_review/scope/links_dao.rs", 0),
            ("edge_users/dao.rs", 0),
            ("entry_worker/dao.rs", 0),
            ("files_admin/catalogue_dao.rs", 0),
            ("identity_worker/transition_dao.rs", 0),
            ("jobs/change_activity_dao.rs", 0),
            ("jobs/changes/consent/apply/write_dao.rs", 0),
            ("jobs/changes/consent/calendar/write_dao.rs", 0),
            ("jobs/changes/consent/group/write_dao.rs", 0),
            ("learning/assessment/dao.rs", 0),
            ("pathways/competency/wire_read_dao.rs", 0),
            ("pathways/report_dao.rs", 0),
            ("plan/activity_dao.rs", 0),
            ("reservations/allocation_dao.rs", 0),
            ("slot_write/dao.rs", 0),
            ("staff_api/time_dao.rs", 0),
            ("amendments/terms_dao.rs", 0),
            ("archives/dao.rs", 0),
            ("attempt_history/dao.rs", 0),
            ("capacity_dao.rs", 0),
            ("chat_history/dao.rs", 0),
            ("course_ownership/room_dao.rs", 0),
            ("coursework/scope_dao.rs", 0),
            ("discussions/dao.rs", 0),
            ("exam_write_dao.rs", 0),
            ("grading/assessment_dao.rs", 0),
            ("integrations/listing_dao.rs", 0),
            ("jobs/access_dao.rs", 0),
            ("jobs/decision_dao.rs", 0),
            ("launches/dao.rs", 0),
            ("materials/catalogue/dao.rs", 0),
            ("publication/dao.rs", 0),
            ("publication_material/dao.rs", 0),
            ("role_admission/dao.rs", 0),
            ("storage_usage/dao.rs", 0),
            ("support_changes_dao.rs", 0),
            ("taxonomy/dao.rs", 0),
            ("chat_effects/dao.rs", 0),
            ("chat_write/dao.rs", 0),
            ("deletion_review/other/dao.rs", 0),
            ("deletion_review/receipt_dao.rs", 0),
            ("forecast/dao.rs", 0),
            ("forum/dao.rs", 0),
            ("learning_files/dao.rs", 0),
            ("mail_settings/dao.rs", 0),
            ("materials/runtime_dao.rs", 0),
            ("messaging/dao.rs", 0),
            ("organisations/dao.rs", 0),
            ("packages/dao.rs", 0),
            ("people/dao.rs", 0),
            ("preferences/dao.rs", 0),
            ("messaging/changes/dao.rs", 0),
            ("webhook_worker/dao.rs", 0),
            ("catalogue/company/wire_read_dao.rs", 0),
            ("catalogue/library/runs/wire_read_dao.rs", 0),
            ("claims/register/wire_read_dao.rs", 0),
            ("deletion_review/snapshot_dao.rs", 0),
            ("assessments/dao.rs", 0),
            ("assistance/tickets/dao.rs", 0),
            ("assistance/bulletins/dao.rs", 0),
            ("deletion_review/connection_dao.rs", 0),
            ("exams/dao.rs", 0),
            ("framework/dao.rs", 0),
            ("framework/finance_dao.rs", 0),
            ("framework/learning_dao.rs", 0),
            ("framework/roster_dao.rs", 0),
            ("grading/dao.rs", 0),
            ("identity_worker/dao.rs", 0),
            ("launch_worker/dao.rs", 0),
            ("lti/dao.rs", 0),
            ("orders/receipt_dao.rs", 0),
            ("participants/dao.rs", 0),
            ("pathways/dao.rs", 0),
            ("pricing/defaults_dao.rs", 0),
            ("pricing/edit_dao.rs", 0),
            ("pricing/policy_dao.rs", 0),
            ("pricing/presets_dao.rs", 0),
            ("reservations/binding_dao.rs", 0),
            ("settlement/dao.rs", 0),
            ("settlement/reconcile_dao.rs", 0),
            ("workspace/action/learning_dao.rs", 0),
            ("workspace/dao.rs", 0),
            ("workspace/projection_dao.rs", 0),
            ("deletion_review/handoff/wire_read_dao.rs", 0),
            ("exams/grades/wire_read_dao.rs", 0),
            ("exchange/intake/eligibility/wire_read_dao.rs", 0),
            ("exchange/wire_read_dao.rs", 0),
            ("invitations_admin/academy/wire_read_dao.rs", 0),
            ("jobs/release/handover/wire_read_dao.rs", 0),
            ("jobs/release/review/wire_read_dao.rs", 0),
            ("oversight/mail/wire_read_dao.rs", 0),
            ("branding/dao.rs", 0),
            ("catalogue/catalogue_activity_dao.rs", 0),
            ("exchange/dao.rs", 0),
            ("exchange/intake/materials_dao.rs", 0),
            ("exchange/intake/targets_dao.rs", 0),
            ("exchange/portable_dao.rs", 0),
            ("exchange/publication_dao.rs", 0),
            ("jobs/creation/dao.rs", 0),
            ("jobs/lifecycle/dao.rs", 0),
            ("jobs/release/dao.rs", 0),
            ("planner_blocks/documents_dao.rs", 0),
            ("planner_blocks/package/dao.rs", 0),
            ("preferences/channels/dao.rs", 0),
            ("preferences/channels/devices/write_dao.rs", 0),
            ("preferences/inbox/scan_dao.rs", 0),
            ("preferences/planner/course_dao.rs", 0),
            ("preferences/planner/personal_dao.rs", 0),
            ("preferences/planner/window/dao.rs", 0),
            ("preferences/series/dao.rs", 0),
            ("pwa/dao.rs", 0),
            ("staff_api/favourites/dao.rs", 0),
            ("access_files/dao.rs", 0),
            ("assistance/changes/wire_read_dao.rs", 0),
            ("catalogue/ratings/wire_read_dao.rs", 0),
            ("course_series/plan/wire_read_dao.rs", 0),
            ("enrolments/attendance/wire_read_dao.rs", 0),
            ("forum/threads/wire_read_dao.rs", 0),
            ("framework/reviews/wire_read_dao.rs", 0),
            ("integrations/keys/wire_read_dao.rs", 0),
            ("jobs/lifecycle/copy/wire_read_dao.rs", 0),
            ("learning_scan/worker/wire_read_dao.rs", 0),
            ("lti/setup/wire_read_dao.rs", 0),
            ("mail_settings/transport/wire_read_dao.rs", 0),
            ("pathways/directory/wire_read_dao.rs", 0),
            ("pathways/portfolio/wire_read_dao.rs", 0),
            ("catalogue/premium/wire_read_dao.rs", 0),
            ("catalogue/settings/wire_read_dao.rs", 0),
            ("exams/schedule/wire_read_dao.rs", 0),
            ("files_admin/course/wire_read_dao.rs", 0),
            ("files_admin/personal/wire_read_dao.rs", 0),
            ("framework/invoice_cases/wire_read_dao.rs", 0),
            ("grading/weighted/wire_read_dao.rs", 0),
            ("integrations/hooks/wire_read_dao.rs", 0),
            ("jobs/transfer/response/wire_read_dao.rs", 0),
            ("oversight/audit/wire_read_dao.rs", 0),
            ("pathways/edit/wire_read_dao.rs", 0),
            ("portal/wire_read_dao.rs", 0),
            ("assessments/written/wire_read_dao.rs", 0),
            ("assessments/quiz/wire_read_dao.rs", 0),
            ("catalogue/operational/wire_read_dao.rs", 0),
            ("catalogue/placement/wire_read_dao.rs", 0),
            ("catalogue/requests/entry/wire_read_dao.rs", 0),
            ("editor/run/wire_read_dao.rs", 0),
            ("identity_worker/academy/wire_read_dao.rs", 0),
            ("mail_worker/wire_read_dao.rs", 0),
            ("planner_blocks/assignment/wire_read_dao.rs", 0),
            ("staff_api/service/wire_read_dao.rs", 0),
            ("workspace/action/attendance/wire_read_dao.rs", 0),
            ("control/wire_read_dao.rs", 0),
            ("coursework/teams/wire_read_dao.rs", 0),
            ("deletion_review/confirm/wire_read_dao.rs", 0),
            ("file_worker/lifecycle/wire_read_dao.rs", 0),
            ("identity_worker/internal/wire_read_dao.rs", 0),
            ("jobs/changes/consent/apply/wire_read_dao.rs", 0),
            ("jobs/creation/write/wire_read_dao.rs", 0),
            ("jobs/release/emergency/wire_read_dao.rs", 0),
            ("jobs/release/wire_read_dao.rs", 0),
            ("launch_worker/ags/wire_read_dao.rs", 0),
            ("orders/wire_read_dao.rs", 0),
            ("staff_api/time_actions/wire_read_dao.rs", 0),
            ("analytics/wire_read_dao.rs", 0),
            ("attendance/register/wire_read_dao.rs", 0),
            ("catalogue/creator/wire_read_dao.rs", 0),
            ("comments/discussion/wire_read_dao.rs", 0),
            ("comments/discussion/write_dao.rs", 0),
            ("comments/teaching/dao.rs", 0),
            ("coursework/assignments/wire_read_dao.rs", 0),
            ("grading/marks/wire_read_dao.rs", 0),
            ("integration_worker/wire_read_dao.rs", 0),
            ("jobs/allocate/save/wire_read_dao.rs", 0),
            ("jobs/changes/consent/calendar/wire_read_dao.rs", 0),
            ("jobs/correction/accepted/wire_read_dao.rs", 0),
            ("learning_files/publish/wire_read_dao.rs", 0),
            ("planner_blocks/package/wire_read_dao.rs", 0),
            ("staff/wire_read_dao.rs", 0),
            ("wiki/write/wire_read_dao.rs", 0),
            ("invitations_admin/internal/wire_read_dao.rs", 0),
            ("assistance/publish/wire_read_dao.rs", 0),
            ("catalogue/grants/wire_read_dao.rs", 0),
            ("catalogue/qualifications/command/wire_read_dao.rs", 0),
            ("catalogue/requests/wire_read_dao.rs", 0),
            ("course_series/copy/wire_read_dao.rs", 0),
            ("exchange/intake/write/wire_read_dao.rs", 0),
            ("forum/posts/wire_read_dao.rs", 0),
            ("jobs/release/cancel/wire_read_dao.rs", 0),
            ("materials/curriculum/wire_read_dao.rs", 0),
            ("messaging/changes/wire_read_dao.rs", 0),
            ("participants/assignment/wire_read_dao.rs", 0),
            ("participants/links/wire_read_dao.rs", 0),
            ("plan/catalogue/offer/recorded/wire_read_dao.rs", 0),
            ("planner_blocks/review/wire_read_dao.rs", 0),
            ("workspace/action/wire_read_dao.rs", 0),
            ("catalogue/directory/wire_read_dao.rs", 0),
            ("catalogue/enquiries/wire_read_dao.rs", 0),
            ("preferences/availability/wire_read_dao.rs", 0),
            ("preferences/planner/subscriptions/wire_read_dao.rs", 0),
            ("catalogue/account/wire_read_dao.rs", 0),
            ("catalogue/classes/wire_read_dao.rs", 0),
            ("catalogue/courses/wire_read_dao.rs", 0),
            ("jobs/release/appeals/wire_read_dao.rs", 0),
            ("jobs/release/decisions/wire_read_dao.rs", 0),
            ("jobs/correction/calendar/wire_read_dao.rs", 0),
            ("jobs/lifecycle/edit/wire_read_dao.rs", 0),
            ("preferences/invitations/wire_read_dao.rs", 0),
            ("preferences/statement/wire_read_dao.rs", 0),
            ("preferences/channels/devices/wire_read_dao.rs", 0),
            ("preferences/planner/global/wire_read_dao.rs", 0),
            ("archives/saved/dao.rs", 0),
            ("archives/drafts/dao.rs", 0),
            ("assistance/topics/dao.rs", 0),
            ("assistance/bulletins/ack_dao.rs", 0),
            ("accounting/dao.rs", 0),
            ("accounting/activity_dao.rs", 0),
            ("commission/dao.rs", 0),
            ("earnings/dao.rs", 0),
            ("accounting/approval/dao.rs", 0),
            ("accounting/browser/dao.rs", 0),
            ("accounting/claims/dao.rs", 0),
            ("row_dao.rs", 0),
            ("session_dao.rs", 0),
            ("work/dao.rs", 0),
            ("workflow/dao.rs", 0),
            ("workflow/templates/dao.rs", 0),
            ("workflow_activity_dao.rs", 0),
            ("swap_dao.rs", 0),
            ("projection_dao.rs", 0),
            ("insert_dao.rs", 0),
            ("framework/vote_dao.rs", 0),
            ("jobs/release/ownership_dao.rs", 0),
            ("workspace/question_dao.rs", 0),
            ("mutation_dao.rs", 0),
            ("deletion_review/confirm_dao.rs", 0),
            ("files_admin/index_dao.rs", 0),
            ("offer_mail/dao.rs", 0),
            ("mail_worker/outbox/dao.rs", 0),
            ("mail_worker/reminders/dao.rs", 0),
            ("pricing/internal/dao.rs", 0),
            ("preferences/inbox/schedule_dao.rs", 0),
            ("jobs/transfer/waiting_dao.rs", 0),
            ("catalogue/takeover_dao.rs", 0),
            ("deletion_review/plan_dao.rs", 0),
            ("preferences/planner/event_dao.rs", 0),
            ("editor/template/budget_dao.rs", 0),
            ("launches/expiry_dao.rs", 0),
            ("jobs/lifecycle/edit_dao.rs", 0),
            ("catalogue/profile_dao.rs", 0),
            ("deletion_review/removal/assignment_dao.rs", 0),
            ("exchange/intake/staffing_dao.rs", 0),
            ("materials/draft_dao.rs", 0),
            ("jobs/allocate/room_dao.rs", 0),
            ("catalogue/note_dao.rs", 0),
            ("workspace/action/cert_dao.rs", 0),
            ("deletion_review/operation_dao.rs", 0),
            ("planner_blocks/slot_dao.rs", 0),
            ("materials/review_dao.rs", 0),
            ("jobs/actor_dao.rs", 0),
            ("oversight/transport_dao.rs", 0),
            ("search/actor_dao.rs", 0),
            ("enrolment_pins/pin_dao.rs", 0),
            ("discussions/send/poster_dao.rs", 0),
            ("invitations_admin/address_dao.rs", 0),
            ("topics/dao.rs", 0),
            ("topics/groups/dao.rs", 0),
            ("topics/invitations/dao.rs", 0),
            ("coursework/actions/dao.rs", 0),
            ("materials/packages/dao.rs", 0),
            ("materials/packages/load_dao.rs", 0),
            ("jobs/release/appeals/dao.rs", 0),
            ("claims/intake/dao.rs", 0),
            ("assessments/bank/dao.rs", 0),
            ("mail_worker/recipient/dao.rs", 0),
            ("coursework/moderation/dao.rs", 0),
            ("pathways/portfolio_write/dao.rs", 0),
            ("assistance/changes/dao.rs", 0),
            ("catalogue/knowledge/dao.rs", 0),
            ("preferences/series/write/dao.rs", 0),
            ("preferences/series/write/corrections_dao.rs", 0),
            ("progress/dao.rs", 0),
            ("progress/closeout/dao.rs", 0),
            ("progress/statistics/dao.rs", 0),
            ("progress/status/dao.rs", 0),
            ("progress/policy/dao.rs", 0),
            ("records/dao.rs", 0),
            ("deletion_review/removal/dao.rs", 0),
            ("deletion_review/removal/policy_dao.rs", 0),
            ("activity_dao.rs", 0),
            ("context_dao.rs", 0),
            ("academy/chat/dao.rs", 0),
            ("academy/course_write/dao.rs", 0),
            ("academy/courses/dao.rs", 0),
            ("academy/member_roles/dao.rs", 0),
            ("academy/reporting/dao.rs", 0),
            ("academy/seat_revision/dao.rs", 0),
            ("academy/seats/dao.rs", 0),
            ("academy/timetable/dao.rs", 0),
            ("accounting/evidence/dao.rs", 0),
            ("accounting/evidence/write/dao.rs", 0),
            ("accounting/expenses/dao.rs", 0),
            ("accounting/expenses/write/dao.rs", 0),
            ("accounting/exports/dao.rs", 0),
            ("accounting/journal/dao.rs", 0),
            ("accounting/payments/dao.rs", 0),
            ("accounting/register/dao.rs", 0),
            ("claims/commerce/dao.rs", 0),
            ("consent_effects/dao.rs", 0),
            ("notice_policy/dao.rs", 0),
            ("orders/recorded/dao.rs", 0),
            ("submission/dao.rs", 0),
            ("academy/dao.rs", 0),
            ("academy/administration/manage_dao.rs", 0),
            ("academy/administration/setup_dao.rs", 0),
            ("academy/instructors/assignment_dao.rs", 0),
            ("academy/instructors/chat_dao.rs", 0),
            ("academy/instructors/dao.rs", 0),
            ("academy/instructors/release_dao.rs", 0),
            ("notification_create/dao.rs", 0),
            ("notification_create/batch_dao.rs", 0),
            ("journal_dao.rs", 0),
            ("readiness/read_dao.rs", 0),
            ("readiness/confirmations/dao.rs", 0),
            ("readiness/meeting/dao.rs", 0),
            ("readiness/planning/dao.rs", 0),
            ("readiness/tasks/dao.rs", 0),
            ("readiness/teaching/dao.rs", 0),
            ("readiness/work_edit/dao.rs", 0),
            ("training/dao.rs", 0),
            ("training/capacity/dao.rs", 0),
            ("training/overview/dao.rs", 0),
            ("training/delivery_plan/dao.rs", 0),
            ("training/delivery_view/dao.rs", 0),
            ("training/venues_dao.rs", 0),
            ("training/readiness/dao.rs", 0),
            ("training/operations/dao.rs", 0),
            ("training/receipts/dao.rs", 0),
            ("exam_papers/dao.rs", 0),
            ("amendments/dao.rs", 0),
            ("ordered_rows/dao.rs", 0),
            ("period/stream_dao.rs", 0),
            ("assignment_snapshot/dao.rs", 0),
            ("chat/wire_read_dao.rs", 0),
            ("claims/commerce/write_dao.rs", 0),
            ("forum/read/wire_read_dao.rs", 0),
            ("identity_worker/profile_dao.rs", 0),
            ("mail_worker/transition_dao.rs", 0),
            ("chat/login_dao.rs", 0),
            ("course_edit_dao.rs", 0),
            ("deletion_index/dao.rs", 0),
            ("deletion_review/removal/scope_dao.rs", 0),
            ("deletion_review/selection_dao.rs", 0),
            ("enrolments/registration_dao.rs", 0),
            ("file_worker/audit_dao.rs", 0),
            ("import_orders/dao.rs", 0),
            ("intake_dao.rs", 0),
            ("jobs/author_dao.rs", 0),
            ("learning_files/write_dao.rs", 0),
            ("learning_notices/dao.rs", 0),
            ("mail_worker/outbox/signed_dao.rs", 0),
            ("mail_worker/reminder_delivery/signed_dao.rs", 0),
            ("mail_worker/reminders/signed_dao.rs", 0),
            ("package_upload/dao.rs", 0),
            ("plan/recorded_dao.rs", 0),
            ("scoped_activity_dao.rs", 0),
            ("scoped_worker_dao.rs", 0),
            ("submission/write_dao.rs", 0),
            ("worker_receipts_dao.rs", 0),
            ("catalogue/taxonomy_dao.rs", 0),
            ("course_hooks/dao.rs", 0),
            ("course_state_dao.rs", 0),
            ("coursework/submissions/wire_read_dao.rs", 0),
            ("handover/dao.rs", 0),
            ("job_effects/dao.rs", 0),
            ("jobs/job_revision_dao.rs", 0),
            ("learning/runs_dao.rs", 0),
            ("learning_scan/dao.rs", 0),
            ("lti/xapi/connection_dao.rs", 0),
            ("package_upload/submissions/dao.rs", 0),
            ("period/starts_dao.rs", 0),
            ("preferences/calendar_dao.rs", 0),
            ("profiles/dao.rs", 0),
            ("receipts/dao.rs", 0),
            ("reminder_sources/dao.rs", 0),
            ("schedule_webhooks/dao.rs", 0),
            ("search/records_dao.rs", 0),
            ("staff_accounts/dao.rs", 0),
            ("staff_api/clock_dao.rs", 0),
            ("targets/dao.rs", 0),
            ("text_case/dao.rs", 0),
            ("vacancies/dao.rs", 0),
            ("wiki/write/dao.rs", 0),
            ("workspace/state_dao.rs", 0),
            ("oversight/system/dao.rs", 0),
        ] {
            let path = root.join(file);
            let source = fs::read_to_string(&path)?;
            for token in [
                "Expr::cust",
                "Expr::Custom",
                "Expr::raw",
                "raw_sql(",
                "AssertSqlSafe(",
                ".to_string(PostgresQueryBuilder)",
            ] {
                assert!(
                    !source.contains(token),
                    "unbound fragment {token} in {}",
                    path.display()
                );
            }
            // Imported constants are tracked by the execution cap. Detect
            // SQL literals even when a helper or alias hides the SQLx call.
            let inline_budget = if file == "chat/wire_read_dao.rs" {
                let (_, tests) = source.split_once("#[cfg(test)]").unwrap();
                assert!(tests.contains(r##".contains(r#"SELECT 1 FROM "private"."chat_search_rows" LIMIT $1 OFFSET $2"#)"##));
                1
            } else {
                0
            };
            let operation = match file {
                "catalogue/knowledge/dao.rs" => Some("Taxonomy"),
                "oversight/audit/wire_read_dao.rs" => Some("Oversight"),
                "deletion_review/removal/policy_dao.rs" => Some("CheckConstraints"),
                _ => None,
            };
            if let Some(operation) = operation {
                assert_eq!(
                    source
                        .matches(&format!("transaction_dao::Operation::{operation}"))
                        .count(),
                    1
                );
            }
            assert!(
                statement_candidates(&source) <= inline_budget,
                "embedded statement in {file}"
            );
            for tail in source.split("Func::cust(").skip(1) {
                let function = tail.split(')').next().unwrap();
                assert!(
                    matches!(
                        function,
                        r#""auth.uid""#
                            | r#""pg_current_xact_id""#
                            | r#""pg_catalog.current_user""#
                            | r#""pg_catalog.hashtextextended""#
                            | r#""pg_catalog.pg_advisory_xact_lock""#
                            | r#""pg_catalog.pg_current_xact_id""#
                            | r#""pg_catalog.pg_current_xact_id_if_assigned""#
                            | r#""current_setting""#
                            | r#""pg_catalog.clock_timestamp""#
                            | r#""clock_timestamp""#
                            | r#""left""#
                            | r#""pg_catalog.current_database""#
                            | r#""pg_catalog.current_setting""#
                            | r#""pg_catalog.has_any_column_privilege""#
                            | r#""pg_catalog.has_column_privilege""#
                            | r#""pg_catalog.has_database_privilege""#
                            | r#""pg_catalog.has_schema_privilege""#
                            | r#""pg_catalog.has_table_privilege""#
                            | r#""pg_catalog.pg_get_triggerdef""#
                            | r#""pg_catalog.set_config""#
                            | r#""to_jsonb""#
                            | r#""pg_catalog.to_jsonb""#
                            | r#""pg_catalog.jsonb_path_query_array""#
                            | r#""pg_catalog.transaction_timestamp""#
                            | r#""set_config""#
                            | r#""pg_catalog.obj_description""#
                            | r#""pg_catalog.pg_advisory_xact_lock_shared""#
                            | r#""pg_catalog.pg_trigger_depth""#
                            | r#""pg_catalog.pg_has_role""#
                            | r#""pg_catalog.pg_export_snapshot""#
                            | r#""pg_catalog.strpos""#
                            | r#""pg_catalog.unnest""#
                            | r#""pg_catalog.row_security_active""#
                            | r#""pg_catalog.pg_try_advisory_xact_lock""#
                            | r#""pg_catalog.session_user""#
                            | r#""pg_catalog.starts_with""#
                            | r#""pg_catalog.to_regclass""#
                            | r#""strpos""#
                            | r#""pg_catalog.btrim""#
                            | r#""pg_catalog.bool_or""#
                            | r#""transaction_timestamp""#
                            | r#""unnest""#
                            | r#""nullif""#
                            | r#""concat""#
                            | r#""hashtextextended""#
                            | r#""pg_advisory_xact_lock""#
                    ) || (file == "assignment_snapshot/dao.rs"
                        && matches!(
                            function,
                            r#""array_agg""#
                                | r#""jsonb_agg""#
                                | r#""jsonb_array_elements""#
                                | r#""jsonb_array_elements_text""#
                                | r#""jsonb_set""#
                        ))
                        || (file == "deletion_review/removal/policy_dao.rs"
                            && matches!(
                                function,
                                r#""pg_catalog.pg_get_functiondef""#
                                    | r#""pg_catalog.pg_get_viewdef""#
                                    | r#""pg_catalog.pg_get_expr""#
                                    | r#""pg_catalog.json_build_array""#
                                    | r#""pg_catalog.cardinality""#
                            ))
                        || (file == "search/records_dao.rs"
                            && matches!(function, r#""concat_ws""# | r#""strpos""#))
                        || (file == "staff_accounts/dao.rs" && function == r#""strpos""#)
                        || (file == "webhook_worker/dao.rs"
                            && matches!(
                                function,
                                r#""statement_timestamp""# | r#""gen_random_uuid""#
                            ))
                        || ([
                            "identity_worker/transition_dao.rs",
                            "mail_worker/outbox/signed_dao.rs",
                            "mail_worker/prepare/transition_dao.rs"
                        ]
                        .contains(&file)
                            && function == r#""now""#)
                        || (file == "deletion_index/dao.rs"
                            && matches!(function, r#""concat""# | r#""nullif""# | r#""strpos""#))
                        || (file == "import_orders/dao.rs"
                            && matches!(
                                function,
                                r#""convert_to""# | r#""generate_series""# | r#""btrim""#
                            ))
                        || (file == "deletion_review/selection_dao.rs"
                            && matches!(function, r#""row""# | r#""pg_catalog.quote_literal""#))
                        || (file == "learning_files/dao.rs"
                            && matches!(function, r#""pg_catalog.textsend""# | r#""strpos""#))
                        || (file == "deletion_review/catalog_dao.rs"
                            && function == r#""pg_catalog.generate_subscripts""#)
                        || (file == "deletion_review/removal/apply_dao.rs"
                            && function == r#""row""#)
                        || (file == "mail_settings/transport_dao.rs"
                            && function == r#""vault.create_secret""#),
                    "unreviewed function in {}",
                    path.display()
                );
            }
            let counts = markers(&source);
            let legacy = counts.queries - counts.bound_statements;
            assert!(
                legacy <= remaining,
                "unexpected legacy calls in {file}: {legacy}"
            );
        }
        Ok(())
    }

    #[test]
    fn repository_session_and_lock_calls_use_builders() -> io::Result<()> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("crates/luminovia-db/src/invoice_repository");
        visit(&root, &root, &mut |path, source| {
            let folded = source
                .split_whitespace()
                .collect::<String>()
                .to_ascii_lowercase();
            for function in [
                "set_config(",
                "pg_advisory_xact_lock(",
                "pg_advisory_xact_lock_shared(",
            ] {
                assert!(
                    !folded.contains(function),
                    "inline {function} in {}",
                    path.display()
                );
            }
            Ok(())
        })
    }

    #[test]
    fn dynamic_sql_requires_explicit_review() -> io::Result<()> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("crates/luminovia-db/src");
        visit(&root, &root, &mut |path, source| {
            let path = path.to_string_lossy().replace('\\', "/");
            let limits = match path.strip_prefix("invoice_repository/").unwrap_or("") {
                "builder.rs" => 1,
                "deletion_review/graph_dao.rs" => {
                    // LOCK TABLE accepts no parameters for relation names.
                    // Both metadata reads must stay bound. Only this one
                    // command can cross the SQLx trust boundary here.
                    let calls = markers(source);
                    assert_eq!(calls.queries - calls.bound_statements, 1);
                    assert!(source.contains("sqlx::query(lock_command(&ids)?)"));
                    assert!(source.contains("u32::try_from(*id)"));
                    1
                }
                "mail_worker/recipient/snapshot_dao.rs" => 1,
                "deletion_review/selector_dao.rs" => {
                    assert_eq!(source.matches("Expr::cust_with_exprs(").count(), 1);
                    assert_eq!(markers(source).queries, 0);
                    assert!(!source.contains("Expr::cust("));
                    0
                }
                _ => 0,
            };
            let counts = markers(source);
            assert_eq!(counts.raw, 0, "raw SQL batch in {path}");
            assert!(counts.asserted <= limits, "new dynamic statement in {path}");
            Ok(())
        })
    }
}
