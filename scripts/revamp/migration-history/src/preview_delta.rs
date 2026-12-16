//! Build the source delta after verifying the preview's installed history.
use migration_history::{History, sha256};
use serde_json::{Value, json};
use std::{cmp::Ordering, io};

pub(crate) fn compare(previous: Option<&History>, current: &History) -> io::Result<Value> {
    let mut remaining = current.academy_sources();
    if let Some(previous) = previous {
        let mut backdated = false;
        for (old_name, old_source) in previous.academy_sources() {
            loop {
                let (name, source) = remaining
                    .next()
                    .ok_or_else(|| io::Error::other("historical"))?;
                match name.cmp(old_name) {
                    Ordering::Less => backdated = true,
                    Ordering::Equal if source.as_bytes() == old_source.as_bytes() => break,
                    _ => return Err(io::Error::other("historical")),
                }
            }
        }
        // Check the whole old history before surfacing any inserted versions.
        if backdated {
            return Err(io::Error::other("backdated"));
        }
    }

    // Keep SQL in this process, even for operator review. Only the exact
    // path, content digest and a closed rejection reason cross the boundary.
    let mut migrations = Vec::new();
    let mut review = Vec::new();
    for (name, source) in remaining {
        let path = format!("supabase/migrations/{name}");
        let digest = sha256(source.as_bytes());
        if previous.is_some()
            && let Some(reason) = crate::preview_policy::review(source, &digest)
        {
            review.push(json!({"path": path, "reason": reason}));
        }
        migrations.push(json!({"path": path, "sha256": digest}));
    }
    Ok(json!({"migrations":migrations,"review":review}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    const FIRST: &str = "20261213161001_first.sql";
    const SECOND: &str = "20261213161003_second.sql";
    const BACKDATED: &str = "20261213161002_middle.sql";

    fn history(rows: &[(&str, &str)]) -> History {
        let directory = tempfile::tempdir().unwrap();
        for (name, source) in rows {
            fs::write(directory.path().join(name), source).unwrap();
        }
        History::from_directory(directory.path()).unwrap()
    }

    #[test]
    fn initial_and_incremental_plans_never_expose_sources() {
        let sql = "select 'Köln';\r\n";
        let initial = history(&[(FIRST, "select 1;\n")]);
        let current = history(&[(SECOND, sql), (FIRST, "select 1;\n")]);
        let fresh = compare(None, &current).unwrap();
        assert_eq!(
            fresh["migrations"],
            json!([
                {"path": format!("supabase/migrations/{FIRST}"), "sha256": sha256(b"select 1;\n")},
                {"path": format!("supabase/migrations/{SECOND}"), "sha256": sha256(sql.as_bytes())},
            ])
        );
        assert_eq!(fresh["review"], json!([]));
        assert_eq!(
            compare(Some(&initial), &initial).unwrap(),
            json!({"migrations":[],"review":[]})
        );
        let delta = compare(Some(&initial), &current).unwrap();
        assert_eq!(
            delta["review"],
            json!([{"path": format!("supabase/migrations/{SECOND}"), "reason":"migration_requires_single_transaction"}])
        );
        assert_eq!(
            delta["migrations"],
            json!([{"path": format!("supabase/migrations/{SECOND}"), "sha256": sha256(sql.as_bytes())}])
        );
    }

    #[test]
    fn rejects_historical_changes_renames_and_deletions_before_backdating() {
        let previous = history(&[(FIRST, "select 1;"), (SECOND, "select 2;")]);
        for rows in [
            &[(FIRST, "select 1;"), (SECOND, "select 3;")][..],
            &[
                (FIRST, "select 1;"),
                ("20261213161003_renamed.sql", "select 2;"),
            ],
            &[(FIRST, "select 1;")],
            &[(BACKDATED, "select 2;"), (SECOND, "select 2;")],
            &[
                (FIRST, "select 1;"),
                (BACKDATED, "select 2;"),
                (SECOND, "select 9;"),
            ],
        ] {
            let current = history(rows);
            assert_eq!(
                compare(Some(&previous), &current).unwrap_err().to_string(),
                "historical"
            );
        }
        let current = history(&[
            (FIRST, "select 1;"),
            (BACKDATED, "select 3;"),
            (SECOND, "select 2;"),
        ]);
        assert_eq!(
            compare(Some(&previous), &current).unwrap_err().to_string(),
            "backdated"
        );
    }
}
