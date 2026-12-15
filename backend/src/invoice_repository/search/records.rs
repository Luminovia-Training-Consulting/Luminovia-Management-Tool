use super::*;
use std::fmt::Write;

// Limit each database lookup by the number of results still needed.
// strpos treats %, _ and ! as literal characters, including in file names.
macro_rules! ordered {
    ($source:literal) => {
        concat!(
            "select f.*,f.id::text as key_id,lower(f.title) as sort_key from (",
            $source,
            ") f where ($2::text is null or (lower(f.title),f.id)>($2::text,$3::text::uuid))
             order by lower(f.title),f.id limit $4"
        )
    };
}

pub(super) async fn find(
    db: &mut PgConnection,
    kind: &str,
    query: &str,
    after: Option<&Cursor>,
    remaining: i64,
) -> Result<Vec<Hit>> {
    let statement = match kind {
        "clients" => ordered!(
            "select id,name as title,manager,member from private.search_clients
 where strpos(lower(name),lower($1))>0"
        ),
        "contracts" => ordered!(
            "select id,title from private.search_contracts where strpos(lower(title),lower($1))>0"
        ),
        "courses" => ordered!(
            "select id,title,customer as detail,premium from private.search_courses
 where strpos(lower(concat_ws(' ',title,description,customer)),lower($1))>0"
        ),
        "files" => ordered!(
            "select id,original_name as title from private.filing_visible
 where status='clean' and strpos(lower(original_name),lower($1))>0"
        ),
        "finance" => ordered!(
            "select id,number as title,currency::text as detail from private.search_finance
 where strpos(lower(number),lower($1))>0"
        ),
        "forum" => ordered!(
            "select t.id,t.title from private.search_threads t
 where strpos(lower(t.title),lower($1))>0 or exists(select from private.search_posts p
 where p.thread_id=t.id and strpos(lower(p.content_text),lower($1))>0)"
        ),
        "jobs" => ordered!(
            "select id,title,customer as detail from private.search_jobs
 where strpos(lower(title||' '||description||' '||customer),lower($1))>0"
        ),
        "people" => ordered!(
            "select id,display_name as title from private.search_people
 where strpos(lower(display_name||' '||bio_de||' '||bio_en),lower($1))>0"
        ),
        "wiki" => ordered!(
            "select id,title,locale::text as detail from private.search_wiki
 where strpos(lower(title||' '||content_text),lower($1))>0"
        ),
        _ => return Err(INVALID),
    };
    let rows = sqlx::query(statement)
        .bind(query)
        .bind(after.map(|c| c.title.as_str()))
        .bind(after.map(|c| c.id.as_str()))
        .bind(remaining)
        .fetch_all(db)
        .await?;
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
            "clients" if row.try_get::<bool, _>("member")? => "/client".into(),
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
        hits.push(Hit {
            sort_key: row.try_get("sort_key")?,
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
