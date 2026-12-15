use super::{
    changes::{CONFLICT, client_lock, company_lock, membership_lock, require},
    *,
};
use crate::invoice_repository::{
    course_hooks::Milestone, enrolment_pins, learning_notices::Notice,
};
use std::collections::BTreeMap;

pub(crate) enum MembershipSource {
    ParticipantAssignment,
    PathwayEnrolment,
}

pub(crate) struct MembershipState {
    pub(crate) active: Option<bool>,
    pub(crate) origin: Option<(bool, bool)>,
}

pub(crate) async fn membership_state(
    db: &mut PgConnection,
    room: &str,
    source: MembershipSource,
) -> Result<MembershipState> {
    let sql = match source {
        MembershipSource::ParticipantAssignment => "select m.room_id is not null member_exists,m.removed_at is null active,
                o.manual,o.unknown,o.room_id is not null origin_exists
         from (select 1) seed
         left join lateral (select room_id,removed_at from private.participant_assign_members
           where room_id=$1::text::uuid for update) m on true
         left join lateral (select room_id,manual,unknown from private.participant_assign_origins
           where room_id=$1::text::uuid and (m.room_id is null or m.room_id=$1::text::uuid) for update) o on true",
        MembershipSource::PathwayEnrolment => "select m.room_id is not null member_exists,m.removed_at is null active,
                o.manual,o.unknown,o.room_id is not null origin_exists
         from (select 1) seed
         left join lateral (select room_id,removed_at from private.path_enrol_chat
           where room_id=$1::text::uuid for update) m on true
         left join lateral (select room_id,manual,unknown from private.path_enrol_origins
           where room_id=$1::text::uuid and (m.room_id is null or m.room_id=$1::text::uuid) for update) o on true",
    };
    let row = sqlx::query(sql).bind(room).fetch_one(&mut *db).await?;
    let member_exists: bool = row.try_get("member_exists")?;
    let active = member_exists.then(|| row.try_get("active")).transpose()?;
    let origin = if row.try_get::<bool, _>("origin_exists")? {
        Some((row.try_get("manual")?, row.try_get("unknown")?))
    } else {
        None
    };
    Ok(MembershipState { active, origin })
}

pub(crate) fn preserve_origin(active: bool, origin: Option<(bool, bool)>) -> Option<(bool, bool)> {
    origin.map(|(manual, unknown)| (active && manual, active && unknown))
}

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
    let now = jiff::Timestamp::now();
    if enrolled
        .iter()
        .any(|id| starts.get(id).is_none_or(|at| *at <= now))
    {
        return Err(CONFLICT);
    }
    let action_at = now.to_string();
    for run in &enrolled {
        store(db, &user, run, &action_at).await?;
    }
    Ok(json!({"enrolled":enrolled,"unchanged":unchanged}))
}

async fn store(db: &mut PgConnection, user: &str, run: &str, action_at: &str) -> Result<()> {
    let prior:Option<(String,Option<i32>)>=sqlx::query_as("select status::text,course_content_version from private.participant_assign_enrolments where course_run_id=$1::text::uuid for update")
        .bind(run).fetch_optional(&mut *db).await?;
    let notice = (prior
        .as_ref()
        .is_none_or(|(status, _)| status != "enrolled"))
    .then_some(Notice::Enrolment(user));
    if let Some(notice) = notice {
        notice.arm(db, run).await?;
    }
    let milestone = Milestone::Enrolment.arm(db, notice.is_some()).await?;
    if let Some((_, pinned)) = prior.as_ref() {
        let content = enrolment_pins::on_update(db, run, user, "enrolled", *pinned).await?;
        let changed=sqlx::query(crate::invoice_repository::business_activity::REVIEWED_UPDATED_PARTICIPANT_ASSIGN_ENROLMENTS)
            .bind(run).bind(content).bind(crate::invoice_repository::period::write_time()).execute(&mut *db).await?;
        if changed.rows_affected() != 1 {
            return Err(CONFLICT);
        }
    } else {
        let (content, policy) = enrolment_pins::on_insert(db, run, user, "enrolled").await?;
        sqlx::query(crate::invoice_repository::business_activity::REVIEWED_CREATED_PARTICIPANT_ASSIGN_ENROLMENTS)
            .bind(run).bind(user).bind(content).bind(policy).bind(crate::invoice_repository::period::write_time()).execute(&mut *db).await?;
    }
    crate::invoice_repository::academy_capacity::finish(db).await?;
    milestone.finish(db, run).await?;
    if let Some(notice) = notice {
        notice.emit(db, run).await?;
    }
    sqlx::query(
        crate::admin_activity::PARTICIPANT_ASSIGN_AUDIT,
    )
    .bind(run)
    .bind(json!({"user_id":user,"previous":prior.as_ref().map(|(status,_)|status),"status":"enrolled"}).to_string())
    .execute(&mut *db)
    .await?;
    let rooms:Vec<String>=bounded(sqlx::query_scalar("select id::text from private.participant_assign_rooms where course_run_id=$1::text::uuid order by id limit $2 for update")
        .bind(run).bind(LIMIT).fetch_all(&mut *db).await?)?;
    for room in rooms {
        grant(db, &room, user, action_at).await?;
    }
    Ok(())
}

async fn grant(db: &mut PgConnection, room: &str, user: &str, action_at: &str) -> Result<()> {
    let state = membership_state(db, room, MembershipSource::ParticipantAssignment).await?;
    let previous = state.active;
    let active = previous == Some(true);
    let origin = preserve_origin(active, state.origin);
    // Memberships predating origin tracking must survive a later assignment release.
    if let Some((manual, unknown)) = origin {
        sqlx::query("update private.participant_assign_origins set assignment=true,manual=$2,unknown=$3 where room_id=$1::text::uuid")
            .bind(room).bind(manual).bind(unknown).execute(&mut *db).await?;
    } else {
        sqlx::query("insert into private.participant_assign_origins(room_id,user_id,assignment,unknown) values($1::text::uuid,$2::text::uuid,true,$3)")
            .bind(room).bind(user).bind(active).execute(&mut *db).await?;
    }
    if previous.is_some() {
        sqlx::query("update private.participant_assign_members set removed_at=null,joined_at=$2::text::timestamptz where room_id=$1::text::uuid").bind(room).bind(action_at).execute(db).await?;
    } else {
        sqlx::query("insert into private.participant_assign_members(room_id,user_id) values($1::text::uuid,$2::text::uuid)").bind(room).bind(user).execute(db).await?;
    }
    Ok(())
}
