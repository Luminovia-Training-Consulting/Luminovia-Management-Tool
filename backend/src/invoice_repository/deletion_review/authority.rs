use super::*;
pub(super) struct Actor {
    pub(super) admin: bool,
    pub(super) review_context: Value,
    pub(super) grants: BTreeSet<String>,
    pub(super) label: Option<String>,
    pub(super) organisation: Option<String>,
    pub(super) mode: &'static str,
}
impl Actor {
    pub(super) fn has(&self, key: &str) -> bool {
        self.grants.contains(key)
    }
}
async fn actor(db: &mut PgConnection) -> Result<Actor> {
    let rows=sqlx::query_as::<_,(String,String)>("select r.role::text,p.permission::text from public.profiles a join public.user_roles r on r.user_id=a.id join public.role_permissions p on p.role=r.role
 where a.id=auth.uid() and a.active and exists(select from private.installation_identity where edition='internal')").fetch_all(db).await?;
    let admin = rows
        .iter()
        .any(|(role, key)| matches!(role.as_str(), "admin" | "owner") && key == "users.manage");
    Ok(Actor {
        admin,
        review_context: json!({}),
        grants: rows.into_iter().map(|(_, key)| key).collect(),
        label: None,
        organisation: None,
        mode: "admin",
    })
}
pub(super) async fn member(db: &mut PgConnection, org: &str) -> Result<bool> {
    Ok(sqlx::query("select o.id from public.organisations o join public.client_organisation_memberships m on m.organisation_id=o.id and m.removed_at is null
 join public.user_roles r on r.user_id=m.user_id and r.role='client' where m.user_id=auth.uid() and o.archived_at is null and o.id=$1::text::uuid")
 .bind(org).fetch_optional(db).await?.is_some())
}
pub(super) async fn authorize(
    db: &mut PgConnection,
    kind: &str,
    id: &str,
) -> Result<Option<Actor>> {
    let mut actor = actor(db).await?;
    match kind {
        _ if remaining::root(kind).is_some() => {
            if !remaining::authorize(db, &mut actor, kind, id).await? {
                return Ok(None);
            }
        }
        "account" | "document" => {
            if !other::authorize(db, &mut actor, kind, id).await? {
                return Ok(None);
            }
        }
        "course_run" => {
            let Some((title,org))=sqlx::query_as::<_,(String,Option<String>)>("select t.title,r.organisation_id::text from public.course_runs r join public.course_templates t on t.id=r.template_id where r.id=$1::text::uuid").bind(id).fetch_optional(&mut *db).await? else{return Ok(None)};
            actor.label = Some(title);
            if !actor.admin {
                if actor.has("courses.manage") {
                    actor.mode = "scoped";
                } else {
                    let Some(org) = org else { return Ok(None) };
                    if !member(db, &org).await?
                        || sqlx::query(DRAFT)
                            .bind(id)
                            .bind(jiff::Timestamp::now().to_string())
                            .fetch_optional(db)
                            .await?
                            .is_none()
                    {
                        return Ok(None);
                    }
                    actor.mode = "company";
                    actor.organisation = Some(org);
                }
            }
        }
        "job" => {
            let rows=sqlx::query("select j.title,r.organisation_id::text run_org,q.organisation_id::text request_org,o.organisation_id::text fee_org
 from public.jobs j left join public.course_runs r on r.id=j.course_run_id left join private.client_course_requests q on q.job_id=j.id left join private.job_commission_offers o on o.job_id=j.id where j.id=$1::text::uuid").bind(id).fetch_all(&mut *db).await?;
            let Some(row) = rows.first() else {
                return Ok(None);
            };
            actor.label = Some(row.try_get("title")?);
            if !actor.admin {
                let mut owners = BTreeSet::new();
                for row in rows {
                    for key in ["run_org", "request_org", "fee_org"] {
                        if let Some(org) = row.try_get::<Option<String>, _>(key)? {
                            owners.insert(org);
                        }
                    }
                }
                if owners.len() != 1 {
                    return Ok(None);
                }
                let org = owners.pop_first().ok_or(INVALID)?;
                if !member(db, &org).await? {
                    return Ok(None);
                }
                actor.mode = "company";
                actor.organisation = Some(org);
            }
        }
        "organisation" | "organisation_contact" | "course_template" => {
            if !entities::authorize(db, &mut actor, kind, id).await? {
                return Ok(None);
            }
        }
        "personal_event" | "availability" => {
            let query = if kind == "personal_event" {
                "select id from public.personal_events where id=$1::text::uuid and user_id=auth.uid()"
            } else {
                "select id from public.lecturer_availability where id=$1::text::uuid and user_id=auth.uid()"
            };
            if sqlx::query(query)
                .bind(id)
                .fetch_optional(db)
                .await?
                .is_none()
            {
                return Ok(None);
            }
            actor.mode = "owner";
        }
        "global_event" | "topic" | "announcement" if actor.admin => {
            let query = match kind {
                "topic" => "select label_de::text from public.topics where id=$1::text::uuid",
                "global_event" => {
                    "select null::text from public.global_events where id=$1::text::uuid"
                }
                _ => "select null::text from private.portal_announcements where id=$1::text::uuid",
            };
            let Some(label) = sqlx::query_scalar(query)
                .bind(id)
                .fetch_optional(db)
                .await?
            else {
                return Ok(None);
            };
            actor.label = label;
        }
        _ => return Err(DENIED),
    }
    Ok(Some(actor))
}
/// Return the same scope checked against current privileges so the worker
/// can compare it with the signed-off preview. Never execute its predicates.
pub(super) async fn replay(db: &mut PgConnection, r: &sqlx::postgres::PgRow) -> Result<Value> {
    let raw: &str = r.try_get("scope")?;
    if raw.len() > BYTES {
        return Err(ReadError::TooLarge);
    }
    let scope: Value = serde_json::from_str(raw).map_err(|_| DENIED)?;
    let a = actor(db).await?;
    for entry in scope.as_array().ok_or(DENIED)? {
        let table = entry["table"].as_str().ok_or(DENIED)?;
        if table == "public.invoices" && !a.has("finance.manage") {
            return Err(DENIED);
        }
    }
    replay_kind(db, r, a).await?;
    Ok(scope)
}

async fn replay_kind(db: &mut PgConnection, r: &sqlx::postgres::PgRow, a: Actor) -> Result<()> {
    let kind = r.try_get::<&str, _>("kind")?;
    if matches!(kind, "account" | "document") {
        return other::replay(db, &a, r).await;
    }
    if remaining::root(kind).is_some() {
        return remaining::replay(db, &a, r).await;
    }
    if matches!(
        kind,
        "organisation" | "organisation_contact" | "course_template"
    ) {
        return entities::replay(db, &a, r).await;
    }
    if matches!(kind, "personal_event" | "availability") {
        return if r.try_get::<&str, _>("authority")? == "owner"
            && (r.try_get::<bool, _>("applied")?
                || authorize(db, kind, r.try_get("target_id")?)
                    .await?
                    .is_some())
        {
            Ok(())
        } else {
            Err(DENIED)
        };
    }
    if matches!(kind, "topic" | "announcement" | "global_event") {
        return if a.admin && r.try_get::<&str, _>("authority")? == "admin" {
            Ok(())
        } else {
            Err(DENIED)
        };
    }
    if !matches!(kind, "course_run" | "job") {
        return Err(DENIED);
    }
    match r.try_get::<&str, _>("authority")? {
        "admin" if a.admin => Ok(()),
        "scoped" if kind == "course_run" && a.has("courses.manage") => Ok(()),
        "company" => {
            let org = r.try_get::<&str, _>("organisation_id")?;
            if !member(db, org).await? {
                return Err(DENIED);
            }
            if !r.try_get::<bool, _>("applied")? {
                let target = authorize(db, kind, r.try_get("target_id")?)
                    .await?
                    .ok_or(DENIED)?;
                if target.organisation.as_deref() != Some(org) {
                    return Err(DENIED);
                }
            }
            Ok(())
        }
        _ => Err(DENIED),
    }
}
const DRAFT: &str = r#"select r.id from public.course_runs r join public.course_templates t on t.id=r.template_id
 where r.id=$1::text::uuid and r.creation_origin='company' and r.archived_at is null and not r.published
 and t.owner_organisation_id=r.organisation_id and t.building_block_id is null and t.building_block_source_id is null
 and exists(select from private.installation_identity where edition='internal')
 and not exists(select from public.jobs where course_run_id=r.id)
 and not exists(select from private.course_readiness_settings where course_run_id=r.id)
 and not exists(select from private.course_readiness_tasks where course_run_id=r.id)
 and not exists(select from private.course_preparation_items where run_id=r.id)
 and not exists(select from private.course_workspace_settings where run_id=r.id)
    and not exists (
      select 1 from public.course_sessions session
      where session.course_run_id = r.id and session.starts_at <= $2::text::timestamptz
    )
    and not exists (
      select 1 from public.course_enrolments where course_run_id = r.id
      union all select 1 from public.chat_rooms where course_run_id = r.id and kind = 'participant_course'
      union all select 1 from public.course_reviews where course_run_id = r.id
      union all select 1 from public.course_sessions session
        join private.course_attendance attendance on attendance.session_id = session.id
        where session.course_run_id = r.id
      union all select 1 from private.course_class_assignments where course_id = r.id
      union all select 1 from private.learning_program_courses where course_id = r.id or curriculum_course_id = r.id
      union all select 1 from private.course_completion_records where run_id = r.id
      union all select 1 from private.course_evaluations where run_id = r.id
      union all select 1 from private.course_feedback where run_id = r.id
      union all select 1 from private.course_submissions where run_id = r.id
      union all select 1 from private.course_resources where run_id = r.id
      union all select 1 from private.course_exam_documents where run_id = r.id
      union all select 1 from private.course_timed_exams where run_id = r.id
      union all select 1 from private.course_text_exam_versions where run_id = r.id
      union all select 1 from private.course_assignments where run_id = r.id
      union all select 1 from private.course_quizzes where run_id = r.id
      union all select 1 from private.course_h5p_packages where run_id = r.id
      union all select 1 from private.course_scorm_packages where run_id = r.id
      union all select 1 from private.lti_course_registrations where run_id = r.id
      union all select 1 from private.course_content_drafts where course_run_id = r.id
      union all select 1 from private.course_content_revisions where course_run_id = r.id
      union all select 1 from private.course_welcome_revisions where course_run_id = r.id
      union all select 1 from private.training_course_delivery where course_run_id = r.id
      union all select 1 from private.course_meeting_links
        where course_run_id = r.id and (url <> '' or company_platform)
      union all select 1 from private.course_readiness_settings
        where course_run_id = r.id and (instructions <> '' or meeting_url <> '' or confirmed_at is not null)
    )"#;
