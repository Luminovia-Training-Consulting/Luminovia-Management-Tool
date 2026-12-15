use super::*;
use sqlx::Row;

fn size() -> i64 {
    40
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Search {
    #[serde(default)]
    p_search: String,
    #[serde(default)]
    p_tag: String,
    p_folder: Option<String>,
    p_owner: Option<String>,
    #[serde(default)]
    p_kind: String,
    p_job: Option<String>,
    p_before_at: Option<String>,
    p_before_id: Option<String>,
    #[serde(default = "size")]
    p_limit: i64,
}
pub(super) async fn discover(db: &mut PgConnection, p: Search) -> Result<Value> {
    require(db, "select id from private.filing_actor").await?;
    let page = Cursor::new(p.p_before_at, p.p_before_id, p.p_limit, 100)?;
    if p.p_search.chars().count() > 160
        || p.p_tag.chars().count() > 60
        || p.p_folder.as_ref().is_some_and(|s| s.chars().count() > 80)
        || !matches!(
            p.p_kind.as_str(),
            "" | "material" | "chat" | "cv" | "certificate" | "contract" | "invoice" | "avatar"
        )
        || [Some(&p.p_search), Some(&p.p_tag), p.p_folder.as_ref()]
            .into_iter()
            .flatten()
            .any(|s| s.contains('\0'))
    {
        return Err(BAD);
    }
    let pattern = (!p.p_search.is_empty()).then(|| {
        format!(
            "%{}%",
            p.p_search
                .replace('!', "!!")
                .replace('%', "!%")
                .replace('_', "!_")
        )
    });
    let case = crate::invoice_repository::text_case::Case::for_terms(
        db,
        &[
            &p.p_search,
            &p.p_tag,
            p.p_folder.as_deref().unwrap_or_default(),
        ],
    )
    .await?;
    let pattern = pattern.map(|value| case.lower(&value));
    let tag = case.lower(&p.p_tag);
    let folder = p.p_folder.as_deref().map(|value| case.lower(value));
    let rows = sqlx::query(
        "select d.id::text,d.owner_id::text,d.uploaded_by::text,d.scope,d.kind,d.room_id::text,d.job_id::text,
 d.original_name,d.mime_type,d.size_bytes,d.status,d.current_version_id::text,d.created_at::text,d.client_id::text,
 d.message_only,d.personal_tags,d.personal_folder,d.personal_version from private.filing_search d
 where ($1::text is null or lower(d.original_name) like $1 escape '!')
 and ($2::text='' or exists(select from unnest(d.personal_tags) tag where lower(tag)=$2))
 and ($3::text is null or ($3='' and d.personal_folder is null) or lower(d.personal_folder)=$3)
 and ($4::text is null or d.owner_id=$4::text::uuid) and ($5::text='' or d.kind=$5)
 and ($6::text is null or d.job_id=$6::text::uuid)
 and ($7::text is null or (d.created_at,d.id)<($7::text::timestamptz,$8::text::uuid))
 order by d.created_at desc,d.id desc limit $9",
    )
    .bind(pattern)
    .bind(tag)
    .bind(folder)
    .bind(p.p_owner.as_deref().map(id).transpose()?)
    .bind(p.p_kind)
    .bind(p.p_job.as_deref().map(id).transpose()?)
    .bind(page.at)
    .bind(page.key)
    .bind(page.limit + 1)
    .fetch_all(db)
    .await?;
    let cap = usize::try_from(page.limit).map_err(|_| BAD)?;
    let more = rows.len() > cap;
    let items = rows
        .iter()
        .take(cap)
        .map(|row| -> Result<Value> {
            let mut item = index::document(row)?;
            item["client_id"] = json!(row.try_get::<Option<&str>, _>("client_id")?);
            item["message_only"] = json!(row.try_get::<bool, _>("message_only")?);
            // An unlabelled document has no row for this user. Materialize
            // defaults for the returned page only, including version zero.
            let tags = row
                .try_get::<Option<Vec<String>>, _>("personal_tags")?
                .unwrap_or_default();
            item["personal_tags"] = Value::Array(tags.into_iter().map(Value::String).collect());
            item["personal_folder"] = json!(
                row.try_get::<Option<&str>, _>("personal_folder")?
                    .unwrap_or_default()
            );
            item["personal_version"] = json!(
                row.try_get::<Option<i32>, _>("personal_version")?
                    .unwrap_or_default()
            );
            Ok(item)
        })
        .collect::<Result<Vec<_>>>()?;
    let next = if more {
        let last = items.last().ok_or(INVALID)?;
        json!({"at":last["created_at"],"id":last["id"]})
    } else {
        Value::Null
    };
    let mut result = json!({"has_more":more,"next_cursor":next});
    result["items"] = Value::Array(items);
    Ok(result)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Rename {
    p_id: String,
    p_name: Value,
    p_delete: Option<bool>,
}
// Run after the document lock. A name-only update is allowed even on a
// commercial document. Organisation contracts never enter filing_visible.
async fn deletable(db: &mut PgConnection) -> Result<()> {
    if sqlx::query("select id from private.filing_protected")
        .fetch_optional(db)
        .await?
        .is_some()
    {
        // Match the former check constraint without identifying the reference.
        return Err(BAD);
    }
    Ok(())
}

pub(super) async fn rename(db: &mut PgConnection, p: Rename) -> Result<Value> {
    let key = id(&p.p_id)?;
    let delete = p.p_delete.unwrap_or_default();
    target(db, &key, None, None).await?;
    actor(db).await?;
    let own = sqlx::query("select id from private.filing_owned for update")
        .fetch_optional(&mut *db)
        .await?
        .is_some();
    let change = if own {
        let name = p.p_name.as_str().ok_or(BAD)?.trim_matches(' ');
        if !(1..=200).contains(&name.chars().count())
            || name
                .chars()
                .any(|c| c.is_control() || matches!(c, '/' | '\\'))
        {
            return Err(BAD);
        }
        if delete {
            deletable(db).await?;
            sqlx::query(crate::invoice_repository::business_activity::REVIEWED_UPDATED_FILING_OWNED)
                .bind(crate::invoice_repository::period::write_time())
                .execute(&mut *db)
                .await?
        } else {
            sqlx::query(
                crate::invoice_repository::business_activity::REVIEWED_UPDATED_FILING_OWNED_2,
            )
            .bind(name)
            .execute(&mut *db)
            .await?
        }
    } else {
        if !delete {
            return Err(DENIED);
        }
        require(db, "select id from private.filing_archive for update").await?;
        deletable(db).await?;
        sqlx::query(crate::invoice_repository::business_activity::REVIEWED_UPDATED_FILING_ARCHIVE)
            .bind(crate::invoice_repository::period::write_time())
            .execute(&mut *db)
            .await?
    };
    if change.rows_affected() != 1 {
        return Err(DENIED);
    }
    audit(
        db,
        if delete {
            "document.deleted"
        } else {
            "document.renamed"
        },
        &key,
        json!({}),
    )
    .await?;
    Ok(Value::Null)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Labels {
    tags: Vec<String>,
    folder: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Organise {
    p_document_id: String,
    p_payload: Labels,
    p_expected_version: i32,
}
pub(super) async fn organise(db: &mut PgConnection, p: Organise) -> Result<Value> {
    let key = id(&p.p_document_id)?;
    let folder = p.p_payload.folder.trim_matches(' ');
    let mut tags = p.p_payload.tags;
    if p.p_expected_version < 0
        || tags.len() > 20
        || folder.chars().count() > 80
        || folder.chars().any(char::is_control)
    {
        return Err(BAD);
    }
    for tag in &mut tags {
        *tag = tag.trim_matches(' ').to_owned();
        if !(1..=60).contains(&tag.chars().count()) || tag.chars().any(char::is_control) {
            return Err(BAD);
        }
    }
    // Match the installation's case policy, then keep the byte-smallest
    // spelling per key. A single tag needs neither sorting nor a locale lookup.
    if tags.len() > 1 {
        let case = super::super::text_case::Case::load(db).await?;
        let mut keyed: Vec<_> = tags.into_iter().map(|s| (case.lower(&s), s)).collect();
        keyed.sort_unstable();
        keyed.dedup_by(|a, b| a.0 == b.0);
        tags = keyed.into_iter().map(|(_, tag)| tag).collect();
    }
    target(db, &key, None, None).await?;
    actor(db).await?;
    require(db, "select id from private.filing_label_lock for share").await?;
    sqlx::query("select pg_advisory_xact_lock(hashtextextended('document-organisation:'||auth.uid()::text||$1,0))").bind(&key).execute(&mut *db).await?;
    let previous: Option<i32> =
        sqlx::query_scalar("select version from private.filing_labels for update")
            .fetch_optional(&mut *db)
            .await?;
    if previous.unwrap_or_default() != p.p_expected_version {
        return Err(STALE);
    }
    let version: i32 = if let Some(current) = previous {
        sqlx::query_scalar("update private.filing_labels set tags=$1,folder=$2,version=$4,updated_at=$5::text::timestamptz where version=$3 returning version")
 .bind(&tags).bind(folder).bind(current).bind(current.checked_add(1).ok_or(STALE)?).bind(jiff::Timestamp::now().to_string()).fetch_optional(&mut *db).await?.ok_or(STALE)?
    } else {
        sqlx::query_scalar("insert into private.filing_labels(user_id,document_id,tags,folder) values(auth.uid(),$1::text::uuid,$2,$3) on conflict do nothing returning version")
 .bind(&key).bind(&tags).bind(folder).fetch_optional(&mut *db).await?.ok_or(STALE)?
    };
    audit(
        db,
        "document.personal_organisation_changed",
        &key,
        json!({}),
    )
    .await?;
    Ok(json!({"version":version,"tags":tags,"folder":folder}))
}
