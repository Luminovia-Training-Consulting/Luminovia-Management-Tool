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
}

fn markers(source: &str) -> Counts {
    Counts {
        queries: source.matches("sqlx::query").count(),
        raw: source.matches("sqlx::raw_sql").count(),
        asserted: source.matches("AssertSqlSafe(").count(),
    }
}

fn visit(path: &Path, root: &Path, out: &mut impl Write) -> io::Result<()> {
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
            visit(&path, root, out)?;
        } else if kind.is_file() && path.extension().is_some_and(|ext| ext == "rs") {
            let counts = markers(&fs::read_to_string(&path)?);
            if counts != Counts::default() {
                let name = path.strip_prefix(root).map_err(io::Error::other)?;
                writeln!(
                    out,
                    "{}\t{}\t{}\t{}",
                    counts.queries,
                    counts.raw,
                    counts.asserted,
                    name.display()
                )?;
            }
        }
    }
    Ok(())
}

fn main() -> io::Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut out = io::BufWriter::new(io::stdout().lock());
    writeln!(out, "query_markers\traw_sql\tassert_sql_safe\tfile")?;
    visit(&root, &root, &mut out)?;
    out.flush()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn distinguishes_parameterized_calls_from_dynamic_and_batch_markers() {
        let input = "sqlx::query_as(A); sqlx::query_scalar(B); sqlx::query(AssertSqlSafe(c)); sqlx::raw_sql(D)";
        assert_eq!(
            markers(input),
            Counts {
                queries: 3,
                raw: 1,
                asserted: 1
            }
        );
    }
}
