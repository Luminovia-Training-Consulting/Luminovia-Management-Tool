//! Copy only a lesson from the current revision. Never copy a source share ID
//! into another course, even when both courses have the same organisation.
use super::*;
mod index;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Search {
    p_run_id: String,
    p_search: Option<String>,
    #[serde(default)]
    p_offset: i32,
    p_source_run_id: Option<String>,
    p_source_version: Option<i32>,
    p_lesson_id: Option<String>,
}
pub(super) async fn catalogue(db: &mut PgConnection, p: Search) -> Result<Value> {
    let a = access(db, &p.p_run_id).await?;
    if !a.staff || !a.premium {
        return Err(DENIED);
    }
    let search = p
        .p_search
        .unwrap_or_default()
        .trim_matches(' ')
        .to_lowercase();
    check(
        search.chars().count() <= 150
            && !search.contains('\0')
            && (0..=10000).contains(&p.p_offset),
    )?;
    match (p.p_source_run_id, p.p_source_version, p.p_lesson_id) {
        (None, None, None) => index::list(db, &search, p.p_offset).await,
        (Some(source), Some(version), Some(lesson))
            if version > 0 && p.p_offset == 0 && search.is_empty() =>
        {
            pick(db, &a.run, &id(&source)?, version, &id(&lesson)?).await
        }
        _ => Err(BAD),
    }
}
async fn pick(
    db: &mut PgConnection,
    run: &str,
    source: &str,
    version: i32,
    lesson_id: &str,
) -> Result<Value> {
    let mut latest = versions(db, &[source]).await?;
    if latest.remove(source).ok_or(DENIED)? != Some(version) {
        return Err(CONFLICT);
    }
    let row = payloads(db, &[source], &[version])
        .await?
        .pop()
        .ok_or(CONFLICT)?;
    let raw: String = row.try_get("content")?;
    if raw.len() > validate::CONTENT_BYTES {
        return Err(ReadError::TooLarge);
    }
    let content = decode(&raw)?;
    let mut lesson = content["modules"]
        .as_array()
        .ok_or(INVALID)?
        .iter()
        .filter(|m| m["archived"] != true)
        .flat_map(|m| m["lessons"].as_array().into_iter().flatten())
        .find(|l| {
            l["archived"] != true
                && l["id"]
                    .as_str()
                    .is_some_and(|k| k.eq_ignore_ascii_case(lesson_id))
        })
        .cloned()
        .ok_or(DENIED)?;
    let refs: Vec<String> = lesson
        .get("material_ids")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str().map(str::to_owned))
        .collect();
    if refs.len() > validate::MATERIALS {
        return Err(INVALID);
    }
    let rows = super::super::ordered_rows::first(
        db,
        sqlx::query(
            "select s.id::text,d.id::text from private.materials_resources s
 join private.materials_resources d on d.version_id=s.version_id and d.run_id=$1::text::uuid
 where s.run_id=$2::text::uuid and s.id=any($3::text[]::uuid[]) order by s.id,d.id",
        )
        .bind(run)
        .bind(source)
        .bind(&refs),
    )
    .await?;
    let mut map = BTreeMap::<String, String>::new();
    for row in rows {
        map.insert(row.try_get(0)?, row.try_get(1)?);
    }
    let mut seen = BTreeSet::new();
    let target: Vec<_> = refs
        .iter()
        .filter_map(|s| map.get(s))
        .filter(|s| seen.insert(*s))
        .collect();
    lesson.as_object_mut().ok_or(INVALID)?.remove("archived");
    lesson["material_ids"] = json!(target);
    Ok(json!({"lesson":lesson}))
}

pub(in crate::invoice_repository) const SOURCE_VERSIONS: &str = "select id::text,version from private.materials_source_versions where id=any($1::text[]::uuid[]) limit 50001";
pub(in crate::invoice_repository) const SOURCE_PAYLOAD: &str =
    "select s.id::text,s.title,s.version,s.content::text from private.materials_source_payload s
 join unnest($1::text[]::uuid[],$2::integer[]) with ordinality picked(run,revision,position_index)
 on s.id=picked.run and s.version=picked.revision order by picked.position_index limit 9";

async fn versions(
    db: &mut PgConnection,
    ids: &[&str],
) -> Result<super::super::amendments::Versions> {
    super::super::amendments::reduce(db, sqlx::query(SOURCE_VERSIONS).bind(ids), ids.len()).await
}

async fn payloads(
    db: &mut PgConnection,
    ids: &[&str],
    numbers: &[i32],
) -> Result<Vec<sqlx::postgres::PgRow>> {
    if ids.len() > 8 || ids.len() != numbers.len() {
        return Err(INVALID);
    }
    let rows = sqlx::query(SOURCE_PAYLOAD)
        .bind(ids)
        .bind(numbers)
        .fetch_all(db)
        .await?;
    if rows.len() != ids.len() {
        return Err(CONFLICT);
    }
    for ((id, version), row) in ids.iter().zip(numbers).zip(&rows) {
        if row.try_get::<&str, _>("id")? != *id || row.try_get::<i32, _>("version")? != *version {
            return Err(CONFLICT);
        }
    }
    Ok(rows)
}
