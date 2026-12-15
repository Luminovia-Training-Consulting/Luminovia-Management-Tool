use super::*;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct History {
    p_resource_id: String,
    p_before: Option<i32>,
}
pub(super) async fn history(db: &mut PgConnection, p: History) -> Result<Value> {
    if p.p_before.is_some_and(|n| n < 1) {
        return Err(BAD);
    }
    let key = id(&p.p_resource_id)?;
    source(db, &key).await?;
    let rows=sqlx::query("select revision,content::text,changed_at::text from private.learning_file_history
        where resource_id=$1::text::uuid and ($2::int is null or revision<$2) order by revision desc limit 21")
        .bind(key).bind(p.p_before).fetch_all(db).await?;
    let mut items = Vec::new();
    for r in rows {
        items.push(json!({"revision":r.try_get::<i32,_>("revision")?,"content":parse(text(&r,"content")?)?,"changed_at":instant(text(&r,"changed_at")?)?}));
    }
    Ok(Value::Array(items))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Usage {
    p_resource_id: String,
    p_after: Option<String>,
}
pub(super) async fn usage(db: &mut PgConnection, p: Usage) -> Result<Value> {
    let s = source(db, &id(&p.p_resource_id)?).await?;
    // Four unique audiences per course and version. Row 101 proves
    // whether a 26th course exists even when every audience is present.
    let rows=sqlx::query("select r.run_id::text,r.title,r.audience from private.learning_file_visible r
        where r.organisation_id=$1::text::uuid and r.version_id=$2::text::uuid and r.category=$3 and (r.manager or r.teacher)
        and ($4::text is null or r.run_id>$4::text::uuid) order by r.run_id limit 101")
        .bind(text(&s,"org")?).bind(text(&s,"file")?).bind(text(&s,"category")?)
        .bind(p.p_after.as_deref().map(id).transpose()?).fetch_all(db).await?;
    let mut groups = BTreeMap::new();
    for r in &rows {
        groups
            .entry(text(r, "run_id")?)
            .or_insert((text(r, "title")?, BTreeSet::new()))
            .1
            .insert(text(r, "audience")?);
        if groups.len() > 25 {
            break;
        }
    }
    let next = if groups.len() > 25 {
        groups.keys().nth(24).copied()
    } else {
        None
    };
    let items = groups
        .into_iter()
        .take(25)
        .map(|(key, (title, audiences))| json!({"id":key,"title":title,"audiences":audiences}))
        .collect::<Vec<_>>();
    Ok(json!({"items":items,"next":next}))
}
fn needle(search: Option<String>, limit: usize) -> Result<String> {
    let value = search.unwrap_or_default().trim_matches(' ').to_lowercase();
    if value.contains('\0') || value.chars().count() > limit {
        return Err(BAD);
    }
    Ok(value)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Targets {
    p_resource_id: String,
    p_search: Option<String>,
}
pub(super) async fn targets(db: &mut PgConnection, p: Targets) -> Result<Value> {
    let search = needle(p.p_search, 150)?;
    let s = source(db, &id(&p.p_resource_id)?).await?;
    if !reusable(&s)? {
        return Err(DENIED);
    }
    let rows=sqlx::query("select c.id::text,c.title,r.id is not null shared from private.learning_file_publishers c
        left join private.learning_file_visible r on r.run_id=c.id and r.version_id=$1::text::uuid and r.audience=$2 and r.category='material'
        where c.organisation_id=$3::text::uuid and c.id<>$4::text::uuid and (c.manager or c.teacher)
        and strpos(lower(c.title),$5)>0 order by c.title collate \"C\",c.id limit 51")
        .bind(text(&s,"file")?).bind(text(&s,"audience")?).bind(text(&s,"org")?).bind(text(&s,"run")?).bind(search).fetch_all(db).await?;
    let mut items = Vec::new();
    for r in rows {
        items.push(
            json!({"id":text(&r,"id")?,"title":text(&r,"title")?,"shared":flag(&r,"shared")?}),
        );
    }
    Ok(Value::Array(items))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Search {
    p_course_id: Option<String>,
    p_search: Option<String>,
    p_category: Option<String>,
    p_offset: i32,
}
fn contains(metadata: &Value, name: &str, needle: &str) -> bool {
    let matches = |value: &Value| {
        value
            .as_str()
            .is_some_and(|s| s.to_lowercase().contains(needle))
    };
    needle.is_empty()
        || name.to_lowercase().contains(needle)
        || ["title", "description", "subject", "learning_objectives"]
            .iter()
            .any(|k| matches(&metadata[*k]))
        || metadata["tags"]
            .as_array()
            .is_some_and(|tags| tags.iter().any(matches))
        || metadata["competencies"].as_array().is_some_and(|links| {
            links
                .iter()
                .any(|v| matches(&v["code"]) || matches(&v["title"]))
        })
}
fn visible(row: &PgRow, m: &Value, category: Option<&str>) -> Result<bool> {
    let archived = m["library_archived"] == true;
    Ok(match category {
        Some("archived") => archived && staff(row)?,
        Some("master") => !archived && m["library_master"] == true && staff(row)?,
        Some(other) => !archived && text(row, "category")? == other,
        None => !archived,
    })
}
pub(super) async fn search(db: &mut PgConnection, p: Search) -> Result<Value> {
    let search = needle(p.p_search, 200)?;
    let course = p.p_course_id.as_deref().map(id).transpose()?;
    let category = p.p_category.as_deref();
    if p.p_offset < 0
        || !matches!(
            category,
            None | Some("material" | "report" | "archived" | "master")
        )
    {
        return Err(BAD);
    }
    let mut skip = p.p_offset;
    let mut items = Vec::new();
    let mut cursor: Option<(String, String)> = None;
    // Search metadata only after the viewer's live resource ACL. Advance by
    // the last examined row, including excluded library and tag matches.
    for _ in 0..MAX_PAYMENTS.div_ceil(128) {
        let rows=sqlx::query(r#"select r.*,r.id::text key,r.run_id::text course,r.deleted_at::text deleted
            from private.learning_file_visible r
            where r.deleted_at is null and r.status='clean' and (r.edition='internal' or r.valid_hash)
            and ($1::text is null or r.run_id=$1::text::uuid)
            and ($2::text is null or (r.original_name collate "C",r.id)>($2,$3::text::uuid))
            order by r.original_name collate "C",r.id limit 128"#)
            .bind(&course).bind(cursor.as_ref().map(|c|&c.0)).bind(cursor.as_ref().map(|c|&c.1)).fetch_all(&mut *db).await?;
        let keys = rows
            .iter()
            .map(|r| text(r, "key"))
            .collect::<Result<Vec<_>>>()?;
        let mut metadata = metadata::load(db, &keys).await?;
        for r in &rows {
            let (revision, m) = metadata
                .remove(text(r, "key")?)
                .map_or((None, Value::Null), |(n, value)| (Some(n), value));
            let name = text(r, "original_name")?;
            if !visible(r, &m, category)? || !contains(&m, name, &search) {
                continue;
            }
            if skip > 0 {
                skip -= 1;
                continue;
            }
            let writable = flag(r, "writable")?;
            items.push(json!({"id":text(r,"key")?,"course_id":text(r,"course")?,"course_title":text(r,"title")?,
                "organisation_name":r.try_get::<Option<&str>,_>("organisation_name")?,"name":name,
                "version":r.try_get::<i32,_>("version")?,"category":text(r,"category")?,"audience":text(r,"audience")?,
                "metadata":m,"metadata_revision":revision.unwrap_or(0),"can_read_metadata_history":revision.is_some() && staff(r)?,
                "can_edit_metadata":(flag(r,"manager")?||flag(r,"mine")?)&&editable(r)?,
                "can_upload":writable && (staff(r)?||flag(r,"client")?),"can_reuse":writable && reusable(r)?}));
            if items.len() == 25 {
                return Ok(Value::Array(items));
            }
        }
        if rows.len() < 128 {
            return Ok(Value::Array(items));
        }
        let last = rows.last().ok_or(INVALID)?;
        cursor = Some((
            text(last, "original_name")?.to_owned(),
            text(last, "key")?.to_owned(),
        ));
    }
    Err(ReadError::TooLarge)
}
