//! Revalidate the original contact and both sets of assignments. Only after
//! the review matches may the actor replace (or clear) the references. The
//! old plan is consumed and never authorizes deleting the source contact.
use super::*;
use md5::{Digest, Md5};
fn digest(rows: &[String]) -> String {
    Md5::digest(rows.join(",").as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<Vec<_>>()
        .join("")
}
fn lock_error(e: sqlx::Error) -> ReadError {
    if e.as_database_error().and_then(|d| d.code()).as_deref() == Some("55P03") {
        CHANGED
    } else {
        e.into()
    }
}
async fn authorize(db: &mut PgConnection) -> Result<()> {
    sqlx::query("select a.id from public.profiles a join public.user_roles u on u.user_id=a.id join public.role_permissions r on r.role=u.role
 where a.id=auth.uid() and a.active and exists(select from private.installation_identity where edition='internal')
 and (r.permission='organisations.manage' or (u.role in ('owner','admin') and r.permission='users.manage'))")
 .fetch_optional(db).await?.ok_or(DENIED)?;
    Ok(())
}
pub(super) async fn assignments(db: &mut PgConnection, source: &str, org: &str) -> Result<Value> {
    Ok(assignment_snapshot(db, source, org).await?.0)
}
async fn assignment_snapshot(
    db: &mut PgConnection,
    source: &str,
    org: &str,
) -> Result<(Value, BTreeSet<i32>)> {
    let rows = checked(
        sqlx::query_as::<_, (String, i32, Option<String>)>(
            "select s.run_id::text,s.version,r.organisation_id::text
 from private.course_workspace_settings s join public.course_runs r on r.id=s.run_id
 where s.contact_id=$1::text::uuid order by r.id limit 50001 for share of r nowait",
        )
        .bind(source)
        .fetch_all(&mut *db)
        .await
        .map_err(lock_error)?,
    )?;
    let mut same = true;
    let mut courses = Vec::with_capacity(rows.len());
    let mut versions = BTreeSet::new();
    for (run, version, company) in rows {
        versions.insert(version);
        same &= company.as_deref() == Some(org);
        courses.push(crate::invoice_repository::canonical::canonical(&json!([
            run, version, company
        ])));
    }
    let defaults=checked(sqlx::query_scalar::<_,String>("select organisation_id::text from private.company_dispatch_settings where contact_id=$1::text::uuid order by organisation_id limit 50001")
 .bind(source).fetch_all(db).await?)?;
    same &= defaults.iter().all(|owner| owner == org);
    Ok((
        json!({"compatible":same,"course_count":courses.len(),"course_hash":digest(&courses),
 "company_default_count":defaults.len(),"dispatch_hash":digest(&defaults)}),
        versions,
    ))
}
async fn check_fences(
    db: &mut PgConnection,
    source: &str,
    replacement: Option<&str>,
    org: &str,
    courses: bool,
    defaults: bool,
) -> Result<()> {
    // The assignment snapshot already holds both workspace locks. Project
    // only relation names and direct matches, never stored SQL predicates.
    let mut rows = sqlx::query_as::<_, (String, String, Option<String>, Option<String>)>(
        "select o.kind,o.target_id::text,s.run_id::text,entry->>'table'
         from private.deletion_operations o
         left join private.course_workspace_settings s
           on s.run_id=o.target_id and s.contact_id=$1::text::uuid and o.kind='course_run'
         left join lateral jsonb_array_elements(o.scope) entry on true
         where o.status<>'completed' or
           (o.kind='organisation_contact' and o.target_id in ($1::text::uuid,$2::text::uuid))",
    )
    .bind(source)
    .bind(replacement)
    .fetch(db);
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        let (kind, id, run, table) = row?;
        let kind = kind.as_str();
        let direct = match kind {
            "organisation_contact" => id == source || Some(id.as_str()) == replacement,
            "organisation" => id == org,
            "course_run" => run.is_some(),
            _ => false,
        };
        let overlap = match table.as_deref() {
            Some("public.organisation_contacts") => kind != "organisation_contact",
            Some("private.course_workspace_settings") => kind != "course_run" && courses,
            Some("private.company_dispatch_settings") => defaults,
            Some("public.profiles" | "public.organisations" | "public.course_runs") => {
                !matches!(kind, "course_run" | "organisation")
            }
            _ => false,
        };
        if direct || overlap {
            return Err(CHANGED);
        }
    }
    Ok(())
}
pub(in crate::invoice_repository) async fn run(
    db: &mut PgConnection,
    plan: &str,
    replacement: Option<&str>,
) -> Result<Value> {
    let plan = uuid(plan)?;
    let replacement = replacement.map(uuid).transpose()?;
    let replacement = replacement.as_deref();
    if !sqlx::query_scalar::<_,bool>("select current_setting('transaction_isolation')='read committed' and current_setting('request.path',true)='/rpc/reassign_organisation_contact'").fetch_one(&mut *db).await?{return Err(INVALID)}
    confirm::lock_actor(db).await?;
    let (source,raw)=sqlx::query_as::<_,(String,String)>("select target_id::text,snapshot::text from private.deletion_plans
 where id=$1::text::uuid and actor_id=auth.uid() and kind='organisation_contact' and expires_at>clock_timestamp() for update")
 .bind(&plan).fetch_optional(&mut *db).await?.ok_or(BAD)?;
    let source = uuid(&source)?;
    if raw.len() > BYTES {
        return Err(ReadError::TooLarge);
    }
    let expected: Value = serde_json::from_str(&raw).map_err(|_| INVALID)?;
    authorize(db).await?;
    if sqlx::query("select id from private.deletion_operations where plan_id=$1::text::uuid")
        .bind(&plan)
        .fetch_optional(&mut *db)
        .await?
        .is_some()
    {
        return Err(CHANGED);
    }
    let mut locks = Scope::default();
    for t in [
        "private.company_dispatch_settings",
        "private.course_workspace_settings",
    ] {
        locks.add(t, "false");
    }
    confirm::lock_graph(db, &Catalog::default(), &locks).await?;
    let contacts=sqlx::query_as::<_,(String,String,bool)>("select id::text,organisation_id::text,archived_at is null from public.organisation_contacts
 where id in ($1::text::uuid,$2::text::uuid) order by id for update nowait")
 .bind(&source).bind(replacement).fetch_all(&mut *db).await.map_err(lock_error)?;
    let (_, org, _) = contacts
        .iter()
        .find(|(key, _, _)| key == &source)
        .ok_or(CHANGED)?;
    if let Some(key) = replacement {
        if key == source
            || !contacts
                .iter()
                .any(|(k, company, active)| k == key && company == org && *active)
        {
            return Err(BAD);
        }
    }
    let (review, versions) = assignment_snapshot(db, &source, org).await?;
    let cat = Catalog::load(db).await?;
    let mut scope = Scope::default();
    scope.add(
        "public.organisation_contacts",
        format!("x.id='{source}'::uuid"),
    );
    let mut actual = snapshot::review(db, &cat, &scope).await?;
    actual["contact_reassignment"] = review.clone();
    if expected != actual {
        return Err(CHANGED);
    }
    let courses = review["course_count"].as_u64().ok_or(INVALID)?;
    let defaults = review["company_default_count"].as_u64().ok_or(INVALID)?;
    if review["compatible"] != true || courses + defaults == 0 {
        return Err(BAD);
    }
    check_fences(db, &source, replacement, org, courses > 0, defaults > 0).await?;
    sqlx::query("select set_config('luminovia.handover_plan',$1,true)")
        .bind(&plan)
        .execute(&mut *db)
        .await?;
    // lock_graph holds the workspace table through this update. The
    // verified digest pins every run, organisation and original version.
    // One row per distinct version keeps a single bulk write without
    // extending the handover projection or accepting IDs from the caller.
    if courses > 0 {
        let current: Vec<_> = versions.into_iter().collect();
        let next = current
            .iter()
            .map(|v| v.checked_add(1).ok_or(CHANGED))
            .collect::<Result<Vec<_>>>()?;
        let n = sqlx::query(
            "update private.handover_workspace w set contact_id=$2::text::uuid,version=v.successor
             from unnest($3::int[],$4::int[]) as v(previous,successor)
             where w.contact_id=$1::text::uuid and w.version=v.previous",
        )
        .bind(&source)
        .bind(replacement)
        .bind(current)
        .bind(next)
        .execute(&mut *db)
        .await?
        .rows_affected();
        if n != courses {
            return Err(CHANGED);
        }
    }
    let m=sqlx::query("update private.handover_dispatch set contact_id=$2::text::uuid where contact_id=$1::text::uuid")
 .bind(&source).bind(replacement).execute(&mut *db).await?.rows_affected();
    if m != defaults {
        return Err(CHANGED);
    }
    let consumed=sqlx::query("delete from private.handover_owned_plan where id=$1::text::uuid and expires_at>clock_timestamp()")
 .bind(&plan).execute(&mut *db).await?.rows_affected();
    if consumed != 1 {
        return Err(CHANGED);
    }
    let details = json!({"plan_id":plan,"cleared":replacement.is_none(),"course_count":courses,"company_default_count":defaults});
    sqlx::query(crate::admin_activity::HANDOFF)
        .bind(&source)
        .bind(details.to_string())
        .execute(db)
        .await?;
    Ok(json!({"course_count":courses,"company_default_count":defaults}))
}
