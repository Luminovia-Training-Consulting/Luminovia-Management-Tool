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
        queries: source.matches("sqlx::query").count(),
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

fn main() -> io::Result<()> {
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
    fn distinguishes_parameterized_calls_from_dynamic_and_batch_markers() {
        let input = "sqlx::query_as(A); sqlx::query_scalar(B); sqlx::query(AssertSqlSafe(c)); sqlx::raw_sql(D); sqlx::query_as_with::<_, Row, _>(sql,args)";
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
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/invoice_repository");
        let mut files = 0;
        let mut inspect = |path: &Path, source: &str| {
            let name = path.file_name().unwrap().to_str().unwrap();
            if name == "dao.rs" || name.ends_with("_dao.rs") {
                return Ok(());
            }
            files += 1;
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
        for name in [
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
            visit(&root.join(path), &root, &mut inspect)?;
        }
        assert!(files > 9);
        Ok(())
    }

    #[test]
    fn builder_daos_reject_inline_fragments_and_track_legacy_calls() -> io::Result<()> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/invoice_repository/jobs");
        let mut remaining = 0;
        for name in [
            "discovery",
            "own",
            "matching",
            "briefing",
            "dispatch/history",
            "picker",
            "handoffs",
            "views",
        ] {
            let path = root.join(name).join("dao.rs");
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
            for tail in source.split("Func::cust(").skip(1) {
                let function = tail.split(')').next().unwrap();
                assert!(
                    matches!(
                        function,
                        r#""auth.uid""#
                            | r#""concat""#
                            | r#""hashtextextended""#
                            | r#""pg_advisory_xact_lock""#
                    ),
                    "unreviewed function in {}",
                    path.display()
                );
            }
            let counts = markers(&source);
            let legacy = counts.queries - counts.bound_statements;
            if matches!(name, "views" | "dispatch/history" | "picker" | "handoffs") {
                assert_eq!(legacy, 0);
            }
            remaining += legacy;
        }
        assert!(
            remaining <= 28,
            "new legacy calls in jobs DAOs: {remaining}"
        );
        Ok(())
    }

    #[test]
    fn dynamic_sql_requires_explicit_review() -> io::Result<()> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        visit(&root, &root, &mut |path, source| {
            let path = path.to_string_lossy().replace('\\', "/");
            let limits = match path.strip_prefix("invoice_repository/").unwrap_or("") {
                "builder.rs" => 1,
                "deletion_review/catalog.rs"
                | "deletion_review/removal/cleanup.rs"
                | "deletion_review/snapshot.rs" => 2,
                "deletion_review/confirm.rs" | "deletion_review/removal/manifest.rs" => 3,
                "deletion_review/removal/account.rs" | "mail_worker/recipient.rs" => 1,
                "deletion_review/removal/apply.rs" => 5,
                _ => 0,
            };
            let counts = markers(source);
            assert_eq!(counts.raw, 0, "raw SQL batch in {path}");
            assert!(counts.asserted <= limits, "new dynamic statement in {path}");
            Ok(())
        })
    }
}
