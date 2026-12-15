use super::*;
use crate::invoice_repository::course_hooks::Milestone;
pub(super) async fn save(db: &mut PgConnection, c: &Change<'_>) -> Result<Value> {
    require(c.has("staff") || c.has("client"))?;
    let (target, owner, version) = if c.kind == "resource_share" {
        share(db, c).await?
    } else {
        remove(db, c).await?
    };
    audit(
        db,
        &format!("course.{}", c.kind),
        &target,
        json!({"run_id":c.run,"ownership_kind":owner,"version_id":version}),
    )
    .await?;
    Ok(json!({"id":target}))
}
async fn share(db: &mut PgConnection, c: &Change<'_>) -> Result<(String, String, String)> {
    let category = string(&c.data["category"])?;
    let audience = string(&c.data["audience"])?;
    if !matches!(category, "material" | "report")
        || !matches!(audience, "staff" | "client" | "participants" | "all")
    {
        return Err(BAD);
    }
    require(category == "material" || c.has("premium"))?;
    let version = key(&c.data["version_id"])?;
    sqlx::query("select set_config('luminovia.ws_version',$1,true)")
        .bind(&version)
        .execute(&mut *db)
        .await?;
    lock(db, "select id from private.ws_lock_document for update").await?;
    lock(db, "select id from private.ws_lock_version for share").await?;
    lock(db, "select id from private.ws_share_source").await?;
    let scope = context(db, c.run).await?;
    let owner = if flag(&scope, "manager") {
        "staff"
    } else if flag(&scope, "client") {
        "company"
    } else if flag(&scope, "teacher") {
        "lecturer"
    } else {
        return Err(DENIED);
    };
    serial(
        db,
        format!("course-resource:{}:{version}:{audience}", c.run),
    )
    .await?;
    let existing:Option<(String,String,bool,bool)>=sqlx::query_as("select id::text,ownership_kind::text,created_by=auth.uid(),removed_at is not null from private.ws_lock_resource where audience=$1 for update").bind(audience).fetch_optional(&mut *db).await?;
    if let Some((_, kind, mine, _)) = &existing {
        crate::invoice_repository::course_ownership::retain_owner(
            kind,
            owner,
            flag(&scope, "manager"),
            *mine,
        )?;
    }
    let notice = existing
        .as_ref()
        .is_none_or(|(_, _, _, removed)| *removed)
        .then_some(Notice::Resource {
            version: &version,
            audience,
        });
    if let Some(notice) = notice {
        notice.arm(db, c.run).await?;
    }
    let milestone = Milestone::Material
        .arm(db, existing.as_ref().is_none_or(|v| v.3))
        .await?;
    crate::invoice_repository::course_ownership::sharing(db, c.run, &version).await?;
    let (target, actual) = if let Some((target, kind, _, _)) = existing {
        sqlx::query("update private.ws_lock_resource set category=$1,removed_at=null where id=$2::text::uuid returning id").bind(category).bind(&target).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
        (target, kind)
    } else {
        let target = sqlx::query_scalar(crate::activity_facts_sql::SHARE)
            .bind(c.run)
            .bind(&version)
            .bind(audience)
            .bind(category)
            .bind(owner)
            .fetch_one(&mut *db)
            .await?;
        (target, owner.to_string())
    };
    crate::invoice_repository::course_ownership::shared(db).await?;
    milestone.finish(db, &target).await?;
    if let Some(notice) = notice {
        notice.emit(db, &target).await?;
    }
    Ok((target, actual, version))
}
async fn remove(db: &mut PgConnection, c: &Change<'_>) -> Result<(String, String, String)> {
    let target = key(&c.data["id"])?;
    sqlx::query("select set_config('luminovia.ws_resource',$1,true)")
        .bind(&target)
        .execute(&mut *db)
        .await?;
    let (owner,version):(String,String)=sqlx::query_as("select ownership_kind::text,version_id::text from private.ws_lock_resource where removed_at is null for update").fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    sqlx::query("select organisation_id from private.ws_lock_membership for share")
        .fetch_all(&mut *db)
        .await?;
    sqlx::query("select id from private.ws_files where id=$1::text::uuid and can_remove")
        .bind(&target)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    sqlx::query(crate::activity_facts_sql::REMOVE)
        .bind(&target)
        .bind(crate::invoice_repository::period::write_time())
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)?;
    Ok((target, owner, version))
}
