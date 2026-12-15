use super::*;
pub(super) async fn lock_actor(db: &mut PgConnection) -> Result<()> {
    for sql in [
        "select pg_catalog.pg_advisory_xact_lock(pg_catalog.hashtextextended('permanent-deletion',0))",
        "select pg_catalog.pg_advisory_xact_lock(pg_catalog.hashtextextended('portal-user-activation',0))",
        "select id from public.profiles where id=auth.uid() and active for share",
        "select role from public.user_roles where user_id=auth.uid() order by role for share",
        "select organisation_id from public.client_organisation_memberships where user_id=auth.uid() order by organisation_id for share",
        "select id from public.organisations where id in(select organisation_id from public.client_organisation_memberships where user_id=auth.uid()) order by id for share",
    ] {
        sqlx::query(sql).execute(&mut *db).await?;
    }
    sqlx::query("select id from public.profiles where id=auth.uid() and active")
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)?;
    Ok(())
}
pub(super) async fn lock_graph(db: &mut PgConnection, cat: &Catalog, s: &Scope) -> Result<()> {
    let mut tables = BTreeSet::new();
    let audit = String::from("public.audit_events");
    let room = String::from("public.chat_rooms");
    let memberships = String::from("public.chat_members");
    if s.selector("public.messages").is_some() && s.selector("public.chat_rooms").is_none() {
        tables.insert(&room);
        tables.insert(&memberships);
    }
    if s.selector("public.profiles").is_some() {
        tables.insert(&audit);
    }
    for (t, _) in &s.0 {
        tables.insert(t);
        for fk in cat.references(t) {
            tables.insert(&fk.child);
        }
    }
    for t in tables {
        catalog::table(t)?;
        let oid = sqlx::query_scalar::<_, i64>("select $1::text::regclass::oid::bigint")
            .bind(t)
            .fetch_one(&mut *db)
            .await?;
        sqlx::query(AssertSqlSafe(format!(
            "lock table private.deletion_lock_{oid} in share row exclusive mode"
        )))
        .persistent(false)
        .execute(&mut *db)
        .await?;
        let locked=sqlx::query_scalar::<_,bool>("select exists(select from pg_catalog.pg_locks where pid=pg_backend_pid() and locktype='relation' and granted and relation::bigint=$1 and mode in ('ShareRowExclusiveLock','ExclusiveLock','AccessExclusiveLock'))").bind(oid).fetch_one(&mut *db).await?;
        if !locked {
            return Err(DENIED);
        }
    }
    Ok(())
}
pub(super) fn operation(row: &sqlx::postgres::PgRow) -> Result<Value> {
    Ok(
        json!({"operation_id":row.try_get::<String,_>("id")?,"status":row.try_get::<String,_>("status")?,"kind":row.try_get::<String,_>("kind")?,"id":row.try_get::<String,_>("target_id")?}),
    )
}
pub(super) async fn run(db: &mut PgConnection, p: Confirmation) -> Result<Value> {
    scoped(db, p, false).await
}

pub(super) async fn scoped(
    db: &mut PgConnection,
    p: Confirmation,
    removal_only: bool,
) -> Result<Value> {
    if p.p_confirmation != "DELETE" {
        return Err(BAD);
    }
    let plan = uuid(&p.p_plan_id)?;
    let request = uuid(&p.p_request_id)?;
    // READ COMMITTED is essential here. Waiting for the locks must be followed
    // by a new snapshot that includes changes made while we were waiting.
    if !sqlx::query_scalar::<_, bool>(
        "select current_setting('transaction_isolation')='read committed'",
    )
    .fetch_one(&mut *db)
    .await?
    {
        return Err(INVALID);
    }
    lock_actor(db).await?;
    if let Some(row)=sqlx::query("select id::text,status::text,kind,target_id::text,plan_id::text,authority,authorization_context::text,applied,organisation_id::text,
 scope::text
 from private.deletion_operations where actor_id=auth.uid() and request_id=$1::text::uuid").bind(&request).fetch_optional(&mut *db).await?{
 if row.try_get::<&str,_>("plan_id")?!=plan{return Err(BAD)}
 let kind: &str = row.try_get("kind")?;
 if kind == "account" && !removal_only || removal_only && !removal::supports(kind) {return Err(DENIED)}
 authority::replay(db,&row).await?;
 return operation(&row)
 }
    let (kind,id,raw)=sqlx::query_as::<_,(String,String,String)>("select kind,target_id::text,snapshot::text from private.deletion_plans p
 where p.id=$1::text::uuid and p.actor_id=auth.uid() and p.expires_at>clock_timestamp() and not exists(select from private.deletion_operations o where o.plan_id=p.id) for update")
 .bind(&plan).fetch_optional(&mut *db).await?.ok_or(BAD)?;
    if kind == "account" && !removal_only || removal_only && !removal::supports(&kind) {
        return Err(DENIED);
    }
    review_root(&kind)?;
    if raw.len() > BYTES {
        return Err(ReadError::TooLarge);
    }
    let expected: Value = serde_json::from_str(&raw).map_err(|_| INVALID)?;
    if !expected["blockers"].as_array().is_some_and(Vec::is_empty) {
        return Err(CHANGED);
    }
    if sqlx::query("select id from private.deletion_operations where kind=$1 and target_id=$2::text::uuid and status<>'completed'").bind(&kind).bind(&id).fetch_optional(&mut *db).await?.is_some(){return Err(CHANGED)}
    if kind == "job" {
        for q in [
            "select id from public.jobs where id=$1::text::uuid for share",
            "select id from public.course_runs where id in(select course_run_id from public.jobs where id=$1::text::uuid) for share",
        ] {
            sqlx::query(q).bind(&id).execute(&mut *db).await?;
        }
    }
    let actor = authority::authorize(db, &kind, &id).await?.ok_or(DENIED)?;
    let cat = Catalog::load(db).await?;
    let first = Scope::build(db, &cat, &actor, &kind, &id).await?;
    if review(db, &cat, &first, &kind, &id, &actor).await? != expected {
        return Err(CHANGED);
    }
    lock_graph(db, &cat, &first).await?;
    if Catalog::load(db).await? != cat {
        return Err(CHANGED);
    }
    let actor = authority::authorize(db, &kind, &id).await?.ok_or(DENIED)?;
    let s = Scope::build(db, &cat, &actor, &kind, &id).await?;
    if s.0 != first.0 || review(db, &cat, &s, &kind, &id, &actor).await? != expected {
        return Err(CHANGED);
    }
    sqlx::query("select id from private.deletion_plans where id=$1::text::uuid and actor_id=auth.uid() and expires_at>clock_timestamp()").bind(&plan).fetch_optional(&mut *db).await?.ok_or(CHANGED)?;
    let objects = fence(db, &s).await?;
    let context = if matches!(
        kind.as_str(),
        "organisation" | "organisation_contact" | "course_template"
    ) {
        entities::context(&kind, &actor)
    } else if remaining::root(&kind).is_some() {
        actor.review_context.clone()
    } else if actor.mode == "scoped" {
        json!({"permission":"courses.manage"})
    } else {
        json!({})
    };
    let row = if kind == "account" {
        let rank = other::deactivate(db, &id, &plan).await?;
        sqlx::query("insert into private.deletion_operations(actor_id,request_id,plan_id,kind,target_id,scope,objects,authority,target_rank,authorization_context)
 values(auth.uid(),$1::text::uuid,$2::text::uuid,'account',$3::text::uuid,$4::text::jsonb,$5::text::jsonb,'admin',$6,'{}'::jsonb)
 returning id::text,status::text,kind,target_id::text").bind(&request).bind(&plan).bind(&id)
 .bind(expected["scope"].to_string()).bind(&objects).bind(rank).fetch_one(&mut *db).await?
    } else {
        sqlx::query("insert into private.deletion_operations(actor_id,request_id,plan_id,kind,target_id,scope,objects,authority,organisation_id,authorization_context)
 values(auth.uid(),$1::text::uuid,$2::text::uuid,$3,$4::text::uuid,$5::text::jsonb,$6::text::jsonb,$7,$8::text::uuid,$9::text::jsonb)
 returning id::text,status::text,kind,target_id::text").bind(&request).bind(&plan).bind(&kind).bind(&id)
 .bind(expected["scope"].to_string()).bind(&objects).bind(actor.mode).bind(actor.organisation).bind(context.to_string()).fetch_one(&mut *db).await?
    };
    let result = operation(&row)?;
    sqlx::query(crate::admin_activity::CONFIRMED)
        .bind(&id)
        .bind(json!({"kind":kind,"operation_id":result["operation_id"]}).to_string())
        .execute(db)
        .await?;
    Ok(result)
}
async fn fence(db: &mut PgConnection, s: &Scope) -> Result<String> {
    use removal::storage::{BUCKETS, planned_objects};
    let mut objects = String::from("[]");
    if let Some(p) = s.selector("public.document_versions") {
        let sql = format!(
            "select x.object_path from public.document_versions x where {p} order by x.id limit {}",
            LIMIT / BUCKETS.len() + 1
        );
        let paths = checked(
            sqlx::query_scalar::<_, String>(AssertSqlSafe(sql))
                .persistent(false)
                .fetch_all(&mut *db)
                .await?,
        )?;
        objects = planned_objects(&paths)?;
        sqlx::query(
            "insert into private.deletion_storage_fences(bucket,path)
            select b.bucket,p.path from unnest($1::text[]) with ordinality p(path,path_order)
            cross join unnest($2::text[]) with ordinality b(bucket,bucket_order)
            order by b.bucket_order,p.path_order on conflict do nothing",
        )
        .bind(&paths)
        .bind(&BUCKETS[..])
        .execute(&mut *db)
        .await?;
    }
    if let Some(p) = s.selector("public.documents") {
        let sql=format!("update public.documents x set deleted_at=$1::text::timestamptz where x.deleted_at is null and ({p})
 and not exists(select from public.document_versions v join public.contracts c on c.document_version_id=v.id where v.document_id=x.id)
 and not exists(select from public.document_versions v join public.invoices i on i.document_version_id=v.id where v.document_id=x.id)");
        sqlx::query(AssertSqlSafe(sql))
            .persistent(false)
            .bind(jiff::Timestamp::now().to_string())
            .execute(db)
            .await?;
    }
    Ok(objects)
}
