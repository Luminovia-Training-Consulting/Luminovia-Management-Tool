use super::*;
use md5::{Digest, Md5};
pub(super) async fn operation(
    db: &mut PgConnection,
    id: &str,
    permit: Option<&String>,
) -> Result<Operation> {
    let row=sqlx::query("select o.id::text,o.status::text,o.kind,o.target_id::text,o.plan_id::text,o.objects::text,o.applied,
 o.authority,o.authorization_context::text,o.organisation_id::text,p.snapshot::text,(p.snapshot->'scope'=o.scope) scoped,
 exists(select from jsonb_array_elements(o.scope) e where e->>'table'='public.invoices') invoices
 from private.deletion_operations o left join private.deletion_plans p on p.id=o.plan_id and p.actor_id=o.actor_id and p.kind=o.kind and p.target_id=o.target_id
 where o.id=$1::text::uuid and o.actor_id=auth.uid() and o.kind in ('course_run','job','organisation','organisation_contact','course_template','personal_event','availability','global_event','topic','announcement')
 and ($2::text is null or exists(select from private.deletion_permits d where d.operation_id=o.id and d.actor_id=auth.uid()
 and d.id=$2::text::uuid and d.expires_at>clock_timestamp())) for update of o")
 .bind(id).bind(permit).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    authority::replay(db, &row).await?;
    let status = match row.try_get::<&str, _>("status")? {
        "completed" => DeletionStatus::Completed,
        "pending" => DeletionStatus::Pending,
        "failed" => DeletionStatus::Failed,
        _ => return Err(INVALID),
    };
    let applied = row.try_get::<bool, _>("applied")?;
    let raw = row.try_get::<&str, _>("objects")?;
    if raw.len() > BYTES {
        return Err(ReadError::TooLarge);
    }
    let mut objects = Vec::new();
    let mut unique = BTreeSet::new();
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Entry {
        bucket: String,
        path: String,
    }
    for entry in checked(serde_json::from_str::<Vec<Entry>>(raw).map_err(|_| INVALID)?)? {
        let item = DeletionObject {
            bucket: entry.bucket,
            path: entry.path,
        };
        storage::validate(&item)?;
        if !unique.insert((item.bucket.clone(), item.path.clone())) {
            return Err(INVALID);
        }
        objects.push(item);
    }
    let expected = if status == DeletionStatus::Completed {
        if !applied || !objects.is_empty() {
            return Err(INVALID);
        }
        None
    } else {
        if row.try_get::<Option<bool>, _>("scoped")? != Some(true) {
            return Err(CHANGED);
        }
        let raw = row.try_get::<&str, _>("snapshot")?;
        if raw.len() > BYTES {
            return Err(ReadError::TooLarge);
        }
        Some(serde_json::from_str(raw).map_err(|_| INVALID)?)
    };
    let op = Operation {
        result: DeletionResult {
            operation_id: row.try_get("id")?,
            kind: row.try_get("kind")?,
            id: row.try_get("target_id")?,
            status,
        },
        objects,
        applied,
        expected,
        plan: row
            .try_get::<Option<String>, _>("plan_id")?
            .unwrap_or_default(),
    };
    if op.applied {
        target_absent(db, &op).await?;
    }
    Ok(op)
}

pub(super) async fn target_absent(db: &mut PgConnection, op: &Operation) -> Result<()> {
    let sql = match op.result.kind.as_str() {
        "job" => "select id from public.jobs where id=$1::text::uuid",
        "course_run" => "select id from public.course_runs where id=$1::text::uuid",
        "organisation" => "select id from public.organisations where id=$1::text::uuid",
        "organisation_contact" => {
            "select id from public.organisation_contacts where id=$1::text::uuid"
        }
        "course_template" => "select id from public.course_templates where id=$1::text::uuid",
        "personal_event" => "select id from public.personal_events where id=$1::text::uuid",
        "availability" => "select id from public.lecturer_availability where id=$1::text::uuid",
        "global_event" => "select id from public.global_events where id=$1::text::uuid",
        "topic" => "select id from public.topics where id=$1::text::uuid",
        "announcement" => "select id from private.portal_announcements where id=$1::text::uuid",
        _ => return Err(DENIED),
    };
    if sqlx::query(sql)
        .bind(&op.result.id)
        .fetch_optional(db)
        .await?
        .is_some()
    {
        return Err(CHANGED);
    }
    Ok(())
}

pub(super) async fn uploads(db: &mut PgConnection, s: &Scope) -> Result<u64> {
    let Some(predicate) = s.selector("public.documents") else {
        return Ok(0);
    };
    let stmt = format!(
        "select 1 from private.deletion_upload_leases l join public.documents x on x.id=l.document_id where {predicate} limit 1"
    );
    Ok(u64::from(
        sqlx::query(AssertSqlSafe(stmt))
            .persistent(false)
            .fetch_optional(db)
            .await?
            .is_some(),
    ))
}
fn digest(data: &[u8]) -> String {
    Md5::digest(data)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<Vec<_>>()
        .join("")
}
pub(super) async fn snapshot(
    db: &mut PgConnection,
    op: &Operation,
    c: &Catalog,
    s: &Scope,
) -> Result<()> {
    let expected = op.expected.as_ref().ok_or(CHANGED)?;
    if !expected["blockers"].as_array().is_some_and(Vec::is_empty) {
        return Err(CHANGED);
    }
    let mut now = super::super::snapshot::review(db, c, s).await?;
    if op.result.kind == "organisation_contact" {
        entities::extend(db, &op.result.id, &mut now).await?;
    }
    // Confirmation marks eligible documents deleted. Reconcile only that one
    // field, and only if the resulting fingerprint exactly matches the review.
    if now["hashes"]["public.documents"] != expected["hashes"]["public.documents"] {
        let p = s.selector("public.documents").ok_or(CHANGED)?;
        let sql = format!(
            "select (to_jsonb(x)||jsonb_build_object('deleted_at',null))::text from public.documents x where ({p}) limit 50001"
        );
        let mut hashes = checked(
            sqlx::query_scalar::<_, String>(AssertSqlSafe(sql))
                .persistent(false)
                .fetch_all(db)
                .await?,
        )?
        .iter()
        .map(|row| digest(row.as_bytes()))
        .collect::<Vec<_>>();
        hashes.sort_unstable();
        now["hashes"]["public.documents"] = json!(digest(hashes.concat().as_bytes()));
    }
    if now != *expected {
        return Err(CHANGED);
    }
    Ok(())
}

pub(super) async fn objects(
    db: &mut PgConnection,
    op: &Operation,
    scope: Option<&Scope>,
) -> Result<()> {
    let mut paths = BTreeSet::new();
    let mut expected = BTreeSet::new();
    for obj in &op.objects {
        paths.insert(obj.path.clone());
        expected.insert((obj.bucket.clone(), obj.path.clone()));
    }
    if expected.len() != 2 * paths.len() {
        return Err(CHANGED);
    }
    let paths = paths.into_iter().collect::<Vec<_>>();
    let fences = checked(
        sqlx::query_as::<_, (String, String)>(
            "select bucket,path from private.deletion_storage_fences
 where path=any($1::text[]) and bucket in ('portal-clean','portal-quarantine') limit 50001",
        )
        .bind(&paths)
        .fetch_all(&mut *db)
        .await?,
    )?;
    if fences.into_iter().collect::<BTreeSet<_>>() != expected {
        return Err(CHANGED);
    }
    if let Some(s) = scope {
        let actual = if let Some(pred) = s.selector("public.document_versions") {
            let sql = format!(
                "select x.object_path from public.document_versions x where {pred} limit 50001"
            );
            checked(
                sqlx::query_scalar::<_, String>(AssertSqlSafe(sql))
                    .persistent(false)
                    .fetch_all(&mut *db)
                    .await?,
            )?
        } else {
            vec![]
        };
        if actual.len() != paths.len()
            || actual
                .into_iter()
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect::<Vec<_>>()
                != paths
        {
            return Err(CHANGED);
        }
    }
    // A key shared with a version outside this review is never eligible.
    let versions=checked(sqlx::query_scalar::<_,String>("select object_path from public.document_versions where object_path=any($1::text[]) limit 50001")
 .bind(&paths).fetch_all(db).await?)?;
    if versions.len() != if op.applied { 0 } else { paths.len() } {
        return Err(CHANGED);
    }
    Ok(())
}
pub(super) async fn storage_absent(db: &mut PgConnection, op: &Operation) -> Result<()> {
    let paths = op
        .objects
        .iter()
        .map(|o| o.path.as_str())
        .collect::<Vec<_>>();
    let present=sqlx::query("select name from storage.objects where bucket_id in ('portal-clean','portal-quarantine') and name=any($1::text[]) limit 1")
 .bind(paths).fetch_optional(db).await?;
    if present.is_some() {
        return Err(CHANGED);
    }
    Ok(())
}
