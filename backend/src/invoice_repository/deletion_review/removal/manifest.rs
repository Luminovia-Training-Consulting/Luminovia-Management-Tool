use super::*;
pub(super) async fn operation(
    db: &mut PgConnection,
    id: &str,
    permit: Option<&String>,
) -> Result<Operation> {
    // The operation view also requires the authenticated actor and path.
    sqlx::query("select set_config('luminovia.removal_operation',$1,true)")
        .bind(id)
        .execute(&mut *db)
        .await?;
    let row=sqlx::query("select o.id::text,o.status::text,o.kind,o.target_id::text,o.plan_id::text,o.objects::text,o.applied,
 o.authority,o.authorization_context::text,o.organisation_id::text,p.snapshot::text,(p.snapshot->'scope'=o.scope) scoped,
 exists(select from jsonb_array_elements(o.scope) e where e->>'table'='public.invoices') invoices
 from private.removal_operations o left join private.deletion_plans p on p.id=o.plan_id and p.actor_id=o.actor_id and p.kind=o.kind and p.target_id=o.target_id
 where o.id=$1::text::uuid and o.actor_id=auth.uid()
 and ($2::text is null or exists(select from private.deletion_permits d where d.operation_id=o.id and d.actor_id=auth.uid()
 and d.id=$2::text::uuid and d.expires_at>clock_timestamp())) for update of o")
 .bind(id).bind(permit).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    let kind: &str = row.try_get("kind")?;
    let table = root(kind)?;
    validate_context(&row, kind)?;
    authority::replay(db, &row).await?;
    if kind == "account" {
        account::bind(db, row.try_get("target_id")?).await?;
    }
    if kind == "document" && !row.try_get::<bool, _>("applied")? {
        let actor = authority::authorize(db, kind, row.try_get("target_id")?)
            .await?
            .ok_or(DENIED)?;
        if actor.mode != row.try_get::<&str, _>("authority")? {
            return Err(DENIED);
        }
    }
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
        let snapshot: Value = serde_json::from_str(raw).map_err(|_| INVALID)?;
        // A previous ownership traversal could claim payments under an
        // organisation. Reject old unapplied plans before issuing a permit.
        if !applied
            && snapshot["scope"]
                .as_array()
                .ok_or(CHANGED)?
                .iter()
                .any(|entry| entry["table"] == "public.payment_records")
        {
            return Err(CHANGED);
        }
        if snapshot["counts"][table].as_u64() != Some(1)
            || !snapshot["blockers"].as_array().is_some_and(Vec::is_empty)
        {
            return Err(CHANGED);
        }
        if kind == "account" {
            account::reviewed(&snapshot)?;
        }
        Some(snapshot)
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

// The target may be gone during retries. Bind persisted authority to exactly
// the context shapes the native confirmation could issue, then replay current
// permissions separately. Missing fields are never interpreted as false.
fn validate_context(row: &sqlx::postgres::PgRow, kind: &str) -> Result<()> {
    let mode: &str = row.try_get("authority")?;
    let org: Option<&str> = row.try_get("organisation_id")?;
    if org.is_some() != (mode == "company") {
        return Err(DENIED);
    }
    let raw: &str = row.try_get("authorization_context")?;
    if raw.len() > BYTES {
        return Err(ReadError::TooLarge);
    }
    let ctx: Value = serde_json::from_str(raw).map_err(|_| DENIED)?;
    let expected = match (kind, mode) {
        ("invoice", "scoped") => json!({"permission":"finance.manage"}),
        ("contract", "scoped") => {
            let read = ctx["read_contracts"].as_bool().ok_or(DENIED)?;
            json!({"permission":"contracts.manage","read_contracts":read})
        }
        ("chat_room" | "message", "scoped") => {
            let room = uuid(ctx["room_id"].as_str().ok_or(DENIED)?)?;
            let k = ctx["room_kind"].as_str().ok_or(DENIED)?;
            let course = matches!(k, "participant_course" | "lecturer_course");
            if !course && !matches!(k, "general" | "topic" | "dm") {
                return Err(DENIED);
            }
            if kind == "chat_room" {
                let owner = ctx["requires_owner"].as_bool().ok_or(DENIED)?;
                if room != row.try_get::<&str, _>("target_id")? || (!owner && !course) {
                    return Err(DENIED);
                }
                json!({"room_id":room,"room_kind":k,"requires_owner":owner,
                       "permission":(!owner).then_some("courses.manage")})
            } else {
                let author = ctx["is_author"].as_bool().ok_or(DENIED)?;
                let permission =
                    (!author && !ctx["permission"].is_null()).then_some("chat.moderate");
                if !author && k == "dm" {
                    return Err(DENIED);
                }
                json!({"room_id":room,"room_kind":k,"is_author":author,"permission":permission})
            }
        }
        ("course_run", "scoped") => json!({"permission":"courses.manage"}),
        ("organisation_contact", "scoped") => json!({"permission":"organisations.manage"}),
        (_, "admin" | "owner" | "company") => json!({}),
        _ => return Err(DENIED),
    };
    if ctx != expected {
        return Err(DENIED);
    }
    Ok(())
}

pub(super) async fn target_absent(db: &mut PgConnection, op: &Operation) -> Result<()> {
    // Read the underlying relation, never an owner-filtered projection that
    // could hide a replacement row. The name comes only from the fixed registry.
    let table = root(&op.result.kind)?;
    let sql = format!("select 1 from {table} where id=$1::text::uuid");
    if sqlx::query(AssertSqlSafe(sql))
        .persistent(false)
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
pub(super) async fn snapshot(
    db: &mut PgConnection,
    op: &Operation,
    c: &Catalog,
    s: &Scope,
    actor: &authority::Actor,
) -> Result<()> {
    use super::super::snapshot::digest;
    let expected = op.expected.as_ref().ok_or(CHANGED)?;
    // Use exactly the preview dispatch (including restricted row digests,
    // invoice authority, root cardinality and contact reassignment hashes).
    let mut now = super::super::review(db, c, s, &op.result.kind, &op.result.id, actor).await?;
    if op.result.kind == "account" {
        account::reconcile(db, &op.result.id, &mut now, expected).await?;
    }
    // A non-owner can only review an unmarked job material. A matching
    // already-marked digest would bypass that prerequisite. Force a fresh
    // comparison with the pre-confirmation null marker in that case.
    let job_material = op.result.kind == "document"
        && sqlx::query(
            "select id from public.documents where id=$1::text::uuid and owner_id is distinct from auth.uid()",
        )
        .bind(&op.result.id)
        .fetch_optional(&mut *db)
        .await?
        .is_some();
    // Confirmation marks eligible documents deleted. Reconcile only that one
    // field, and only if the resulting fingerprint exactly matches the review.
    if job_material || now["hashes"]["public.documents"] != expected["hashes"]["public.documents"] {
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
