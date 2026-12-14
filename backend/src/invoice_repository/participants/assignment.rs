use super::{
    changes::{CONFLICT, client_lock, company_lock, membership_lock, require},
    *,
};
use crate::invoice_repository::{enrolment_pins, learning_notices::Notice};
use std::collections::BTreeMap;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Selection {
    p_organisation_id: String,
    p_user_id: String,
    p_run_ids: Vec<String>,
}
pub(super) async fn assign(db: &mut PgConnection, p: Selection) -> Result<Value> {
    let user = uuid(&p.p_user_id)?;
    target(db, &p.p_organisation_id, &user).await?;
    if !(1..=50).contains(&p.p_run_ids.len()) {
        return Err(BAD);
    }
    let mut ids = p
        .p_run_ids
        .iter()
        .map(|s| uuid(s))
        .collect::<Result<Vec<_>>>()?;
    ids.sort_unstable();
    ids.dedup();
    if ids.len() != p.p_run_ids.len() {
        return Err(BAD);
    }
    membership_lock(db, &user).await?;
    sqlx::query("select set_config('luminovia.participant_runs',$1,true)")
        .bind(format!("{{{}}}", ids.join(",")))
        .execute(&mut *db)
        .await?;
    let locked =
        sqlx::query("select id from private.participant_assign_runs order by id for update")
            .fetch_all(&mut *db)
            .await?;
    company_lock(db).await?;
    sqlx::query("select id from private.participant_lock_people order by id for share")
        .fetch_all(&mut *db)
        .await?;
    client_lock(db).await?;
    require(
        db,
        "select user_id from private.participant_assign_membership for share",
    )
    .await?;
    if locked.len() != ids.len() {
        return Err(CONFLICT);
    }
    // A retry can include completed courses or courses which have since begun.
    // Validate the entire selection before writing any enrolment.
    let rows = sqlx::query(
        "select c.id::text,c.status::text,c.published,c.offered from private.participant_courses c
        join private.participant_assign_runs r on r.id=c.id order by c.id",
    )
    .fetch_all(&mut *db)
    .await?;
    if rows.len() != ids.len() {
        return Err(CONFLICT);
    }
    let mut unchanged = Vec::new();
    let mut enrolled = Vec::new();
    for row in rows {
        let id: String = row.try_get("id")?;
        if matches!(
            row.try_get::<Option<&str>, _>("status")?,
            Some("enrolled" | "completed")
        ) {
            unchanged.push(id);
        } else if row.try_get::<bool, _>("published")? || row.try_get::<bool, _>("offered")? {
            enrolled.push(id);
        } else {
            return Err(CONFLICT);
        }
    }
    let slots: Vec<(String, String)> = bounded(
        sqlx::query_as(
            "select course_run_id::text,starts_at::text from private.participant_sessions
        where course_run_id=any($1::text[]::uuid[]) limit $2",
        )
        .bind(&enrolled)
        .bind(LIMIT)
        .fetch_all(&mut *db)
        .await?,
    )?;
    let mut starts = BTreeMap::new();
    for (run, time) in slots {
        let start = stamp(&time)?;
        let first = starts.entry(run).or_insert(start);
        *first = (*first).min(start);
    }
    let clock: String = sqlx::query_scalar("select clock_timestamp()::text")
        .fetch_one(&mut *db)
        .await?;
    let now = stamp(&clock)?;
    if enrolled
        .iter()
        .any(|id| starts.get(id).is_none_or(|at| *at <= now))
    {
        return Err(CONFLICT);
    }
    for run in &enrolled {
        store(db, &user, run).await?;
    }
    Ok(json!({"enrolled":enrolled,"unchanged":unchanged}))
}

async fn store(db: &mut PgConnection, user: &str, run: &str) -> Result<()> {
    let prior:Option<(String,Option<i32>)>=sqlx::query_as("select status::text,course_content_version from private.participant_assign_enrolments where course_run_id=$1::text::uuid for update")
        .bind(run).fetch_optional(&mut *db).await?;
    let notice = (prior
        .as_ref()
        .is_none_or(|(status, _)| status != "enrolled"))
    .then_some(Notice::Enrolment(user));
    if let Some(notice) = notice {
        notice.arm(db, run).await?;
    }
    if let Some((_, pinned)) = prior.as_ref() {
        let content = enrolment_pins::on_update(db, run, user, "enrolled", *pinned).await?;
        let changed=sqlx::query("update private.participant_assign_enrolments set status='enrolled',course_content_version=$2,updated_at=transaction_timestamp() where course_run_id=$1::text::uuid")
            .bind(run).bind(content).execute(&mut *db).await?;
        if changed.rows_affected() != 1 {
            return Err(CONFLICT);
        }
    } else {
        let (content, policy) = enrolment_pins::on_insert(db, run, user, "enrolled").await?;
        sqlx::query("insert into private.participant_assign_enrolments(course_run_id,user_id,status,enrolled_by,course_content_version,course_completion_policy_version)
         values($1::text::uuid,$2::text::uuid,'enrolled',auth.uid(),$3,$4)")
            .bind(run).bind(user).bind(content).bind(policy).execute(&mut *db).await?;
    }
    if let Some(notice) = notice {
        notice.emit(db, run).await?;
    }
    sqlx::query(
        "insert into private.participant_assign_audit(actor_id,action,resource_id,details)
        values(auth.uid(),'course.enrolment.changed',$1::text::uuid,$2::text::jsonb)",
    )
    .bind(run)
    .bind(json!({"user_id":user,"previous":prior.as_ref().map(|(status,_)|status),"status":"enrolled"}).to_string())
    .execute(&mut *db)
    .await?;
    let rooms:Vec<String>=bounded(sqlx::query_scalar("select id::text from private.participant_assign_rooms where course_run_id=$1::text::uuid order by id limit $2 for update")
        .bind(run).bind(LIMIT).fetch_all(&mut *db).await?)?;
    for room in rooms {
        grant(db, &room, user).await?;
    }
    Ok(())
}

async fn grant(db: &mut PgConnection, room: &str, user: &str) -> Result<()> {
    let previous:Option<bool>=sqlx::query_scalar("select removed_at is null from private.participant_assign_members where room_id=$1::text::uuid for update")
        .bind(room).fetch_optional(&mut *db).await?;
    let active = previous == Some(true);
    let origin:Option<(bool,bool)>=sqlx::query_as("select manual,unknown from private.participant_assign_origins where room_id=$1::text::uuid for update")
        .bind(room).fetch_optional(&mut *db).await?;
    // Memberships predating origin tracking must survive a later assignment release.
    if let Some((manual, unknown)) = origin {
        sqlx::query("update private.participant_assign_origins set assignment=true,manual=$2,unknown=$3 where room_id=$1::text::uuid")
            .bind(room).bind(active&&manual).bind(active&&unknown).execute(&mut *db).await?;
    } else {
        sqlx::query("insert into private.participant_assign_origins(room_id,user_id,assignment,unknown) values($1::text::uuid,$2::text::uuid,true,$3)")
            .bind(room).bind(user).bind(active).execute(&mut *db).await?;
    }
    if previous.is_some() {
        sqlx::query("update private.participant_assign_members set removed_at=null,joined_at=clock_timestamp() where room_id=$1::text::uuid").bind(room).execute(db).await?;
    } else {
        sqlx::query("insert into private.participant_assign_members(room_id,user_id) values($1::text::uuid,$2::text::uuid)").bind(room).bind(user).execute(db).await?;
    }
    Ok(())
}
