use super::*;
use std::collections::BTreeSet;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Edit {
    p_resource_id: String,
    p_expected_revision: i32,
    p_metadata: Value,
}

async fn allowed(db: &mut PgConnection, run: &str) -> Result<Vec<Value>> {
    let mut pins = super::super::amendments::reduce(db, sqlx::query(PINS).bind(run), 1).await?;
    let Some(revision) = pins.pop_first().and_then(|(_, rev)| rev) else {
        return Ok(Vec::new());
    };
    let pin = sqlx::query(FRAMEWORK)
        .bind(run)
        .bind(revision)
        .fetch_optional(db)
        .await?;
    let Some(row) = pin else {
        return Ok(Vec::new());
    };
    let entries = parse(text(&row, "competencies")?)?;
    let mut values = Vec::new();
    for e in entries.as_array().ok_or(INVALID)? {
        values.push(json!({"id":e["id"],"code":e["code"].as_str().ok_or(INVALID)?.trim_matches(' '),
            "title":e["title"].as_str().ok_or(INVALID)?.trim_matches(' '),
            "framework_id":text(&row,"framework_id")?,"framework_revision":row.try_get::<i32,_>("framework_revision")?}));
    }
    Ok(values)
}

fn field<'a>(v: &'a Value, k: &str, max: usize) -> Result<&'a str> {
    let s = v[k].as_str().ok_or(BAD)?.trim_matches(' ');
    if s.chars().count() > max || s.contains('\0') {
        return Err(BAD);
    }
    Ok(s)
}
// The size contract counts JSONB text, including one space after separators.
fn json_size(v: &Value) -> usize {
    match v {
        Value::Array(a) => {
            2 + a.len().saturating_sub(1) * 2 + a.iter().map(json_size).sum::<usize>()
        }
        Value::Object(o) => {
            2 + o.len().saturating_sub(1) * 2
                + o.iter()
                    .map(|(k, x)| json!(k).to_string().len() + 2 + json_size(x))
                    .sum::<usize>()
        }
        _ => v.to_string().len(),
    }
}
fn normalize(
    input: &Value,
    prior: &Value,
    permitted: &[Value],
    premium: bool,
    reusable: bool,
) -> Result<Value> {
    let fields = input.as_object().ok_or(BAD)?;
    if json_size(input) > 12000
        || fields.keys().any(|k| {
            !matches!(
                k.as_str(),
                "title"
                    | "description"
                    | "subject"
                    | "licence"
                    | "language"
                    | "tags"
                    | "learning_objectives"
                    | "review_on"
                    | "competencies"
                    | "library_archived"
                    | "library_master"
            )
        })
    {
        return Err(BAD);
    }
    let mut result = json!({});
    for (key, max) in [
        ("title", 160),
        ("description", 2000),
        ("licence", 160),
        ("subject", 120),
        ("language", 5),
    ] {
        let value = field(input, key, max)?;
        if key == "language" && !matches!(value, "" | "de" | "en" | "other") {
            return Err(BAD);
        }
        result[key] = json!(value);
    }
    let tags = input["tags"].as_array().ok_or(BAD)?;
    if tags.len() > 10 {
        return Err(BAD);
    }
    let mut seen = BTreeSet::new();
    let mut values = Vec::new();
    for item in tags {
        let tag = item.as_str().ok_or(BAD)?.trim_matches(' ');
        if !(1..=40).contains(&tag.chars().count())
            || tag.contains([',', '\0'])
            || !seen.insert(tag.to_lowercase())
        {
            return Err(BAD);
        }
        values.push(tag);
    }
    result["tags"] = json!(values);
    for key in [
        "learning_objectives",
        "review_on",
        "competencies",
        "library_archived",
        "library_master",
    ] {
        if !fields.contains_key(key) {
            if let Some(value) = prior.get(key) {
                result[key] = value.clone();
            }
            continue;
        }
        match key {
            "learning_objectives" => {
                let v = field(input, key, 1000)?;
                if !v.is_empty() {
                    result[key] = json!(v)
                }
            }
            "review_on" => {
                let v = input[key].as_str().ok_or(BAD)?;
                if !v.is_empty() {
                    let date = v.parse::<jiff::civil::Date>().map_err(|_| BAD)?;
                    if v.len() != 10 || date.year() < 1000 || date.to_string() != v {
                        return Err(BAD);
                    }
                    result[key] = json!(v)
                }
            }
            "competencies" => {
                let links = input[key].as_array().ok_or(BAD)?;
                let previous = prior[key].as_array().map(Vec::as_slice).unwrap_or_default();
                if !premium && links.as_slice() != previous {
                    return Err(DENIED);
                }
                let mut ids = BTreeSet::new();
                if links.len() > 12 {
                    return Err(BAD);
                }
                for link in links {
                    if !permitted.contains(link) && !previous.contains(link) {
                        return Err(BAD);
                    }
                    if !ids.insert((
                        link["framework_id"].as_str().ok_or(BAD)?,
                        link["id"].as_str().ok_or(BAD)?,
                    )) {
                        return Err(BAD);
                    }
                }
                if !links.is_empty() {
                    result[key] = input[key].clone()
                }
            }
            _ => {
                if input[key].as_bool().ok_or(BAD)? {
                    if key == "library_master" && prior[key] != true && !reusable {
                        return Err(DENIED);
                    }
                    result[key] = json!(true)
                }
            }
        }
    }
    Ok(result)
}
// A copy checks both revisions in one snapshot. The writer still locks
// and rechecks the destination before appending a new revision.
async fn current(
    db: &mut PgConnection,
    key: &str,
    destination: Option<&str>,
) -> Result<(i32, Value)> {
    let ids = std::iter::once(key).chain(destination).collect::<Vec<_>>();
    let mut data = load(db, &ids).await?;
    if destination.is_some_and(|id| data.contains_key(id)) {
        return Ok((0, Value::Null));
    }
    Ok(data.remove(key).unwrap_or_default())
}

pub(in crate::invoice_repository) const PINS: &str = "select run_id::text,revision from private.learning_file_pin_versions where run_id=$1::text::uuid limit 50001";
pub(in crate::invoice_repository) const FRAMEWORK: &str = "select framework_id::text,framework_revision,competencies::text from private.learning_file_pinned_framework where run_id=$1::text::uuid and revision=$2";
pub(in crate::invoice_repository) const VERSIONS: &str = "select id::text,revision from private.learning_file_revisions where id=any($1::text[]::uuid[])";
pub(in crate::invoice_repository) const METADATA:&str="select id::text,revision,content::text from private.learning_file_metadata m
 join unnest($1::text[]::uuid[],$2::integer[]) picked(resource,rev) on m.id=picked.resource and m.revision=picked.rev limit 129";

// Search and copy both restrict the revision stream to the current page.
// Only the history endpoint can read older content, and only for staff.
pub(super) async fn load(
    db: &mut PgConnection,
    ids: &[&str],
) -> Result<std::collections::BTreeMap<String, (i32, Value)>> {
    let mut data = std::collections::BTreeMap::new();
    if ids.is_empty() {
        return Ok(data);
    }
    if ids.len() > 128 {
        return Err(ReadError::TooLarge);
    }
    let mut versions = std::collections::BTreeMap::new();
    {
        let mut rows = sqlx::query_as::<_, (String, i32)>(VERSIONS)
            .bind(ids)
            .fetch(&mut *db);
        while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
            let (key, revision) = row?;
            let entry = versions.entry(key).or_insert(revision);
            *entry = (*entry).max(revision);
        }
    }
    if versions.is_empty() {
        return Ok(data);
    }
    let (keys, numbers): (Vec<_>, Vec<_>) = versions.into_iter().unzip();
    let rows = sqlx::query_as::<_, (String, i32, String)>(METADATA)
        .bind(&keys)
        .bind(numbers)
        .fetch_all(db)
        .await?;
    for (id, revision, content) in rows {
        if data.insert(id, (revision, parse(&content)?)).is_some() {
            return Err(INVALID);
        }
    }
    if data.len() != keys.len() {
        return Err(STALE);
    }
    Ok(data)
}
pub(super) async fn edit(db: &mut PgConnection, p: Edit) -> Result<Value> {
    let key = id(&p.p_resource_id)?;
    let row = source(db, &key).await?;
    let run = text(&row, "run")?;
    publish::lock(db, &[run]).await?;
    if internal(&row)? && !(flag(&row, "standard_file")? && text(&row, "category")? == "material") {
        require(
            db,
            crate::invoice_repository::row_dao::material_lock_premium(),
        )
        .await?;
    }
    publish::document(db, text(&row, "file")?, false).await?;
    save(db, &key, p.p_expected_revision, p.p_metadata, false).await
}
pub(super) async fn copy(
    db: &mut PgConnection,
    from: &str,
    to: &str,
    premium: bool,
    run: &str,
) -> Result<()> {
    let (n, mut content) = current(db, from, Some(to)).await?;
    if n == 0 {
        return Ok(());
    }
    let fields = content.as_object_mut().ok_or(INVALID)?;
    fields.remove("library_master");
    fields.remove("library_archived");
    if !premium {
        fields.remove("competencies");
    } else if let Some(links) = fields.get_mut("competencies") {
        let valid = allowed(db, run).await?;
        links
            .as_array_mut()
            .ok_or(INVALID)?
            .retain(|c| valid.contains(c));
    }
    save(db, to, 0, content, true).await?;
    Ok(())
}
async fn save(
    db: &mut PgConnection,
    key: &str,
    expected: i32,
    input: Value,
    copy: bool,
) -> Result<Value> {
    setting(db, "resource", key).await?;
    require(
        db,
        crate::invoice_repository::row_dao::material_lock_source_update(),
    )
    .await?;
    let row = source(db, key).await?;
    if !editable(&row)? {
        return Err(DENIED);
    }
    if expected < 0 {
        return Err(BAD);
    }
    let (revision, previous) = current(db, key, None).await?;
    if copy && revision != 0 {
        return Ok(json!(revision));
    }
    let run = text(&row, "run")?;
    let valid = if input.get("competencies").is_some() {
        allowed(db, run).await?
    } else {
        Vec::new()
    };
    let content = normalize(
        &input,
        &previous,
        &valid,
        flag(&row, "premium")?,
        reusable(&row)?,
    )?;
    if content == previous {
        return Ok(json!(revision));
    }
    if expected != revision {
        return Err(STALE);
    }
    let next = revision.checked_add(1).ok_or(STALE)?;
    sqlx::query(
        "insert into private.material_edit_revisions(resource_id,revision,content,changed_by)
        values($1::text::uuid,$2,$3::text::jsonb,auth.uid())",
    )
    .bind(key)
    .bind(next)
    .bind(content.to_string())
    .execute(&mut *db)
    .await?;
    audit(
        db,
        crate::invoice_repository::journal_dao::MATERIAL_EDIT_AUDIT,
        "course.material_metadata_revised",
        key,
        json!({"run_id":run,"version_id":text(&row,"file")?,"revision":next}),
    )
    .await?;
    Ok(json!(next))
}
