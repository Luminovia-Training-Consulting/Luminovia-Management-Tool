//! Account and document reviews on the isolated deletion connection.
//! Only a reviewed account may be deactivated. Neither branch removes rows.
use super::*;
use authority::Actor;
mod ownership;

fn rank(role: &str) -> i32 {
    match role {
        "admin" => 3,
        "management" => 2,
        "senior_lecturer" | "lecturer" | "client" | "participant" | "guest" => 1,
        _ => 0,
    }
}
async fn ranks(db: &mut PgConnection, target: &str) -> Result<(i32, i32)> {
    let rows=sqlx::query_as::<_,(bool,String)>("select user_id=auth.uid(),role::text from public.user_roles where user_id in(auth.uid(),$1::text::uuid)")
        .bind(target).fetch_all(db).await?;
    let mut actor = 0;
    let mut subject = 0;
    for (own, role) in rows {
        if rank(&role) == 0 {
            return Err(DENIED);
        }
        if own {
            actor = actor.max(rank(&role))
        } else {
            subject = subject.max(rank(&role))
        }
    }
    Ok((actor, subject))
}
pub(super) async fn authorize(
    db: &mut PgConnection,
    a: &mut Actor,
    kind: &str,
    id: &str,
) -> Result<bool> {
    sqlx::query("select set_config('luminovia.deletion_review_target',$1,true),set_config('luminovia.deletion_review_kind',$2,true)")
        .bind(id).bind(kind).execute(&mut *db).await?;
    if kind == "account" {
        if !a.has("users.roles.manage") {
            return Ok(false);
        }
        let Some(label) = sqlx::query_scalar(
            "select display_name from private.deletion_account_target where id=$1::text::uuid",
        )
        .bind(id)
        .fetch_optional(&mut *db)
        .await?
        else {
            return Ok(false);
        };
        let (actor, target) = ranks(db, id).await?;
        if actor != 3 && actor <= target {
            return Ok(false);
        }
        a.label = Some(label);
        a.mode = "admin";
        return Ok(true);
    }
    let Some(own) = sqlx::query_scalar::<_, bool>(
        "select owned from private.deletion_document_target where id=$1::text::uuid",
    )
    .bind(id)
    .fetch_optional(db)
    .await?
    else {
        return Ok(false);
    };
    if !own && !(a.admin && a.has("jobs.manage")) {
        return Ok(false);
    }
    a.mode = if a.admin { "admin" } else { "owner" };
    Ok(true)
}
pub(super) async fn replay(
    db: &mut PgConnection,
    a: &Actor,
    row: &sqlx::postgres::PgRow,
) -> Result<()> {
    let mode: &str = row.try_get("authority")?;
    let id: &str = row.try_get("target_id")?;
    if row.try_get::<&str, _>("kind")? == "account" {
        if mode != "admin" || !a.has("users.roles.manage") {
            return Err(DENIED);
        }
        let target=sqlx::query_scalar::<_,i32>("select target_rank from private.deletion_operations
            where id=$1::text::uuid and kind='account' and actor_id=auth.uid() and target_id<>auth.uid() and target_rank between 0 and 3")
            .bind(row.try_get::<&str,_>("id")?).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
        let (actor, current) = ranks(db, id).await?;
        if actor != 3 && actor <= target.max(current) {
            return Err(DENIED);
        }
    } else if !(mode == "owner" || mode == "admin" && a.admin) {
        return Err(DENIED);
    }
    Ok(())
}
pub(super) async fn deactivate(db: &mut PgConnection, id: &str, plan: &str) -> Result<i32> {
    let (actor, target) = ranks(db, id).await?;
    if actor != 3 && actor <= target {
        return Err(DENIED);
    }
    sqlx::query("select set_config('luminovia.deletion_review_plan',$1,true)")
        .bind(plan)
        .execute(&mut *db)
        .await?;
    let changed = sqlx::query(
        "update private.deletion_account_fence set active=false where id=$1::text::uuid",
    )
    .bind(id)
    .execute(db)
    .await?;
    if changed.rows_affected() != 1 {
        return Err(CHANGED);
    }
    Ok(target)
}
pub(super) async fn document(db: &mut PgConnection, s: &mut Scope, id: &str) -> Result<()> {
    // Match only the owner's retired uses. Acknowledgements and dedicated
    // support, accounting or intake evidence remain blocking references.
    if sqlx::query("select id from private.deletion_document_target where id=$1::text::uuid and retired_material")
        .bind(id).fetch_optional(&mut *db).await?.is_some(){
        let actor:String=sqlx::query_scalar("select auth.uid()::text").fetch_one(db).await?;
        let actor=uuid(&actor)?;
        s.add("private.course_resources",format!("x.removed_at is not null and x.created_by='{actor}'::uuid and x.version_id in
 (select v.id from public.document_versions v where v.document_id='{id}'::uuid and v.uploaded_by='{actor}'::uuid)
 and not exists(select from private.course_resource_acknowledgements a where a.resource_id=x.id)"));
    }
    s.academic();
    s.receipts();
    Ok(())
}
pub(super) async fn account(db: &mut PgConnection, c: &Catalog, id: &str) -> Result<Scope> {
    ownership::build(db, c, id).await
}
fn add_hash(value: &mut Value, key: &str, digests: Vec<String>) {
    value["counts"][key] = json!(digests.len());
    value["hashes"][key] = json!(snapshot::digest(digests.concat().as_bytes()));
}
pub(super) async fn extend(db: &mut PgConnection, id: &str, value: &mut Value) -> Result<()> {
    let audit=checked(sqlx::query_scalar::<_,String>("select review_hash from private.deletion_account_audit order by review_hash limit 50001")
        .fetch_all(&mut *db).await?)?;
    let rooms=checked(sqlx::query_scalar::<_,String>("select md5(to_jsonb(r)::text) from public.chat_rooms r where r.owner_id=$1::text::uuid order by r.id limit 50001")
        .bind(id).fetch_all(&mut *db).await?)?;
    add_hash(value, "audit_attributions", audit);
    add_hash(value, "released_chat_ownership", rooms);
    let blockers = value["blockers"].as_array_mut().ok_or(INVALID)?;
    // Room ownership is released by the accounts worker. No room is added
    // to this scope and the reviewed room digests are rechecked on confirm.
    // snapshot::review_other already excluded just the ownership FK.
    let pending=checked(sqlx::query("select id from private.deletion_operations where actor_id=$1::text::uuid and authority in ('owner','scoped') and status<>'completed' limit 50001")
        .bind(id).fetch_all(db).await?)?.len();
    if pending > 0 {
        blockers
            .push(json!({"code":"referenced","kind":"pending_personal_deletions","count":pending}));
    }
    if value.to_string().len() > BYTES {
        return Err(ReadError::TooLarge);
    }
    Ok(())
}
