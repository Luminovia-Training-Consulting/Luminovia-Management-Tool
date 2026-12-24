use super::*;
use std::fmt::Write;

// Limit each database lookup by the number of results still needed.
// strpos treats %, _ and ! as literal characters, including in file names.
pub(super) async fn find(
    db: &mut PgConnection,
    kind: &str,
    query: &str,
    after: Option<&Cursor>,
    remaining: i64,
) -> Result<Vec<Hit>> {
    let rows = records_dao::rows(db, kind, query, after, remaining).await?;
    let mut hits = Vec::with_capacity(rows.len());
    for row in rows {
        let id: &str = row.try_get("key_id")?;
        let title: Option<&str> = row.try_get("title")?;
        let title = title
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("Ohne Titel");
        let detail: Option<&str> = match kind {
            "courses" | "finance" | "jobs" | "wiki" => row.try_get("detail")?,
            _ => None,
        };
        let detail = detail.unwrap_or_default();
        let url = match kind {
            "clients" if row.try_get::<bool, _>("manager")? => "/clients".into(),
            "clients" if row.try_get::<bool, _>("member")? => "/courses".into(),
            "clients" => "/courses".into(),
            "contracts" => "/contracts".into(),
            "courses" if row.try_get::<bool, _>("premium")? => format!("/courses/{id}/workspace"),
            "courses" => format!("/courses?run={id}"),
            "files" => file_url(title),
            "finance" => "/finance".into(),
            "forum" => format!("/forum?thread={id}"),
            "jobs" => format!("/jobs/{id}"),
            "people" => format!("/people/{id}"),
            "wiki" => format!("/wiki?page={id}"),
            _ => return Err(INVALID),
        };
        let sort_key: Option<String> = row.try_get("sort_key")?;
        hits.push(Hit {
            sort_key: sort_key.unwrap_or_default(),
            item: json!({"id":id,"kind":kind,"title":title,"detail":detail,"url":url}),
        });
    }
    Ok(hits)
}
fn file_url(name: &str) -> String {
    let mut url = String::from("/files?q=");
    for b in name.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            url.push(char::from(b));
        } else {
            let _ = write!(url, "%{b:02X}");
        }
    }
    url
}
