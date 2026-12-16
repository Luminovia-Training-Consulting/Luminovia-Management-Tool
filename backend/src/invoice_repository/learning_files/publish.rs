use super::*;
use crate::invoice_repository::course_hooks::Milestone;

pub(super) async fn lock(db: &mut PgConnection, runs: &[&str]) -> Result<()> {
    setting(db, "runs", &format!("{{{}}}", runs.join(","))).await?;
    let edition: String =
        sqlx::query_scalar("select edition::text from private.learning_file_writer limit 1")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    if edition != "internal" {
        require(
            db,
            "select singleton from private.material_lock_identity for share",
        )
        .await?;
        actor(db).await?;
    }
    let rows =
        sqlx::query("select id from private.material_lock_runs order by id for no key update")
            .fetch_all(&mut *db)
            .await?;
    if rows.len() != runs.len() {
        return Err(DENIED);
    }
    if edition == "internal" {
        require(
            db,
            "select enabled from private.material_lock_platform for share",
        )
        .await?;
    }
    require(
        db,
        "select id from private.material_lock_companies order by id for share",
    )
    .await?;
    if edition == "internal" {
        actor(db).await?;
    }
    sqlx::query("select organisation_id from private.material_lock_clients order by organisation_id for share").fetch_all(&mut *db).await?;
    sqlx::query("select id from private.material_lock_claims order by id for share")
        .fetch_all(db)
        .await?;
    Ok(())
}
async fn actor(db: &mut PgConnection) -> Result<()> {
    require(db, "select id from private.material_lock_actor for share").await?;
    require(
        db,
        "select role from private.material_lock_roles order by role for share",
    )
    .await
}
pub(super) async fn document(db: &mut PgConnection, version: &str, write: bool) -> Result<()> {
    setting(db, "version", version).await?;
    require(
        db,
        if write {
            "select id from private.material_lock_document for update"
        } else {
            "select id from private.material_lock_document for share"
        },
    )
    .await?;
    require(db, "select id from private.material_lock_version for share").await
}
async fn publisher(db: &mut PgConnection, run: &str) -> Result<PgRow> {
    sqlx::query("select organisation_id::text org,edition,manager,client,teacher,premium from private.learning_file_writer where id=$1::text::uuid")
        .bind(run).fetch_optional(db).await?.ok_or(DENIED)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::invoice_repository) struct Reuse {
    p_resource_id: String,
    p_target_run_id: String,
    p_copy_metadata: bool,
}
pub(in crate::invoice_repository) async fn reuse(db: &mut PgConnection, p: Reuse) -> Result<Value> {
    let key = id(&p.p_resource_id)?;
    let target = id(&p.p_target_run_id)?;
    let original = source(db, &key).await?;
    if !reusable(&original)? {
        return Err(DENIED);
    }
    let run = text(&original, "run")?;
    if run == target {
        return Err(BAD);
    }
    lock(db, &[run, &target]).await?;
    let scope = publisher(db, &target).await?;
    if !staff(&scope)? || text(&scope, "org")? != text(&original, "org")? {
        return Err(DENIED);
    }
    let version = text(&original, "file")?;
    document(db, version, true).await?;
    setting(db, "resource", &key).await?;
    require(db, "select id from private.material_lock_source for share").await?;
    let checked = source(db, &key).await?;
    if !reusable(&checked)? {
        return Err(DENIED);
    }
    let (to, changed) = share(
        db,
        &scope,
        Share {
            run: &target,
            version,
            audience: text(&checked, "audience")?,
            category: "material",
            reuse: true,
        },
    )
    .await?;
    if changed && p.p_copy_metadata {
        metadata::copy(db, &key, &to, flag(&scope, "premium")?, &target).await?;
    }
    Ok(json!(to))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Action {
    p_run_id: String,
    p_action: String,
    p_id: String,
    p_audience: Option<String>,
    p_category: Option<String>,
}
pub(super) async fn academy(db: &mut PgConnection, p: Action) -> Result<Value> {
    let run = id(&p.p_run_id)?;
    let key = id(&p.p_id)?;
    lock(db, &[&run]).await?;
    let scope = publisher(db, &run).await?;
    if internal(&scope)? {
        return Err(DENIED);
    }
    let result = match p.p_action.as_str() {
        "resource_share" => {
            document(db, &key, true).await?;
            let audience = p.p_audience.as_deref().ok_or(BAD)?;
            let category = p.p_category.as_deref().ok_or(BAD)?;
            if !matches!(audience, "staff" | "client" | "participants" | "all")
                || !matches!(category, "material" | "report")
            {
                return Err(BAD);
            }
            share(
                db,
                &scope,
                Share {
                    run: &run,
                    version: &key,
                    audience,
                    category,
                    reuse: false,
                },
            )
            .await?
            .0
        }
        "resource_remove" if p.p_audience.is_none() && p.p_category.is_none() => {
            setting(db, "resource", &key).await?;
            let r=sqlx::query("select version_id::text,ownership_kind from private.material_publish_withdraw where removed_at is null for update")
                .fetch_optional(&mut *db).await?.ok_or(DENIED)?;
            let kind = text(&r, "ownership_kind")?;
            if !owner(&scope, kind)? {
                return Err(DENIED);
            }
            if !flag(&scope, "premium")? {
                sqlx::query("select id from private.learning_file_withdraw_standard where id=$1::text::uuid")
                    .bind(&key).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
            }
            let change = sqlx::query(crate::activity_facts_sql::WITHDRAW)
                .bind(crate::invoice_repository::period::write_time())
                .execute(&mut *db)
                .await?;
            if change.rows_affected() != 1 {
                return Err(STALE);
            }
            evidence(
                db,
                &key,
                "course.resource_remove",
                &run,
                kind,
                text(&r, "version_id")?,
            )
            .await?;
            key
        }
        _ => return Err(BAD),
    };
    Ok(json!({"id":result}))
}
struct Share<'a> {
    run: &'a str,
    version: &'a str,
    audience: &'a str,
    category: &'a str,
    reuse: bool,
}
async fn share(db: &mut PgConnection, scope: &PgRow, p: Share<'_>) -> Result<(String, bool)> {
    let Share {
        run,
        version,
        audience,
        category,
        reuse,
    } = p;
    setting(db, "run", run).await?;
    setting(db, "audience", audience).await?;
    let manager = flag(scope, "manager")?;
    let premium = flag(scope, "premium")?;
    let mut kind = if manager {
        "staff"
    } else if flag(scope, "client")? {
        "company"
    } else {
        "lecturer"
    }
    .to_owned();
    sqlx::query("select pg_advisory_xact_lock(hashtextextended($1,0))")
        .bind(format!("course-resource:{run}:{version}:{audience}"))
        .execute(&mut *db)
        .await?;
    let previous=sqlx::query("select id::text,category,ownership_kind,created_by=auth.uid() mine,removed_at is null live from private.material_publish_shares for update")
        .fetch_optional(&mut *db).await?;
    if let Some(r) = &previous {
        if reuse {
            if text(r, "category")? != "material" {
                return Err(STALE);
            }
            if flag(r, "live")? {
                return Ok((text(r, "id")?.to_owned(), false));
            }
        }
        if !premium && text(r, "category")? != "material" {
            return Err(DENIED);
        }
        let stored = text(r, "ownership_kind")?;
        crate::invoice_repository::course_ownership::retain_owner(
            stored,
            &kind,
            manager,
            flag(r, "mine")?,
        )?;
        kind = stored.to_owned();
    }
    if !premium {
        if category != "material" {
            return Err(DENIED);
        }
        require(
            db,
            "select id from private.learning_file_version where standard_file",
        )
        .await?;
    }
    let published = match &previous {
        Some(row) => !flag(row, "live")?,
        None => true,
    };
    let milestone = Milestone::Material.arm(db, published).await?;
    crate::invoice_repository::course_ownership::sharing(db, run, version).await?;
    let key: String = if previous.is_some() {
        sqlx::query_scalar("update private.material_publish_shares set category=$1,removed_at=null returning id::text")
            .bind(category).fetch_one(&mut *db).await?
    } else {
        sqlx::query_scalar(crate::activity_facts_sql::PUBLISH)
            .bind(run)
            .bind(version)
            .bind(audience)
            .bind(category)
            .bind(&kind)
            .fetch_one(&mut *db)
            .await?
    };
    crate::invoice_repository::course_ownership::shared(db).await?;
    milestone.finish(db, &key).await?;
    evidence(db, &key, "course.resource_share", run, &kind, version).await?;
    Ok((key, true))
}
async fn evidence(
    db: &mut PgConnection,
    key: &str,
    action: &str,
    run: &str,
    kind: &str,
    version: &str,
) -> Result<()> {
    audit(
        db,
        crate::invoice_repository::journal_dao::MATERIAL_PUBLISH_AUDIT,
        action,
        key,
        json!({"run_id":run,"ownership_kind":kind,"version_id":version}),
    )
    .await
}
