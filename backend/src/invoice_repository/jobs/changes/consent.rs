use super::*;
use crate::invoice_repository::training::receipts::fingerprint;
mod apply;
mod calendar;
mod group;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::invoice_repository::jobs) struct Action {
    p_id: String,
    p_action: String,
    p_expected_version: i32,
    p_note: String,
    p_request_id: String,
}
struct Case {
    key: String,
    claim: String,
    teacher: String,
    requester: String,
    reason: String,
    status: String,
    version: i32,
    original: Value,
    proposed: Value,
    source_hash: String,
    manager: Option<String>,
    manager_at: Option<String>,
    teacher_at: Option<String>,
    group: Option<String>,
    offer_hash: Option<String>,
    pending: bool,
    customer: bool,
    staff_direct: bool,
}
impl Case {
    fn new(r: &PgRow) -> Result<Self> {
        let get = |k: &str| text(r, k).map(str::to_owned);
        let nullable = |k: &str| optional(r, k).map(|s| s.map(str::to_owned));
        let group = nullable("group_id")?;
        Ok(Self {
            key: get("id")?,
            claim: get("claim_id")?,
            teacher: get("lecturer_id")?,
            requester: get("requester_id")?,
            reason: get("reason")?,
            status: get("status")?,
            version: r.try_get("version")?,
            original: serde_json::from_str(text(r, "original")?).map_err(|_| INVALID)?,
            proposed: serde_json::from_str(text(r, "proposed")?).map_err(|_| INVALID)?,
            source_hash: get("source_hash")?,
            manager: nullable("manager_approved_by")?,
            manager_at: nullable("manager_approved_at")?,
            teacher_at: nullable("lecturer_approved_at")?,
            pending: group.is_none() && flag(r, "requires_coordination")?,
            group,
            offer_hash: nullable("shared_schedule_offer_hash")?,
            customer: flag(r, "requested_by_customer")?,
            staff_direct: flag(r, "staff_direct")?,
        })
    }
    fn fresh(&self, s: &Source) -> Result<()> {
        if self.source_hash != fingerprint(&s.encoded()?)
            || self.teacher != text(&s.row, "lecturer_id")?
        {
            return Err(STALE);
        }
        Ok(())
    }
    fn consented(&self) -> bool {
        self.status == "accepted"
            && self.manager.as_ref().is_some_and(|s| s != &self.teacher)
            && self.manager_at.is_some()
            && self.teacher_at.is_some()
    }
    fn direct(&self) -> bool {
        [
            "retire_session_id",
            "direct_fee_correction",
            "direct_schedule_correction",
        ]
        .iter()
        .any(|k| self.proposed.get(k).is_some())
    }
    async fn finish(
        &self,
        db: &mut PgConnection,
        status: &str,
        action: &str,
        note: &str,
        notify_managers: bool,
    ) -> Result<()> {
        let now = utc(Timestamp::now());
        let next = self.version.checked_add(1).ok_or(STALE)?;
        let n=sqlx::query("update private.consent_requests set status=$2,version=$3,updated_at=$4::text::timestamptz,manager_approved_by=$5::text::uuid,
 manager_approved_at=$6::text::timestamptz,lecturer_approved_at=$7::text::timestamptz,applied_at=$8::text::timestamptz where id=$1::text::uuid and version=$9")
 .bind(&self.key).bind(status).bind(next).bind(&now).bind(&self.manager).bind(&self.manager_at).bind(&self.teacher_at).bind((status=="applied").then_some(&now)).bind(self.version).execute(&mut *db).await?;
        if n.rows_affected() != 1 {
            return Err(STALE);
        }
        let event = if self.staff_direct {
            "apply_staff_direct"
        } else {
            action
        };
        sqlx::query("insert into private.consent_events(change_id,actor_id,action,note,previous_version) values($1::text::uuid,auth.uid(),$2,$3,$4)").bind(&self.key).bind(event).bind(note).bind(self.version).execute(&mut *db).await?;
        sqlx::query("insert into private.consent_audit(actor_id,action,resource_id) values(auth.uid(),$1,$2::text::uuid)").bind(format!("assignment.change.{action}")).bind(&self.key).execute(&mut *db).await?;
        let mut targets = BTreeSet::from([self.requester.clone()]);
        if !self.pending || action == "coordinate" {
            targets.insert(self.teacher.clone());
        }
        if notify_managers {
            targets.extend(bounded(
                sqlx::query_scalar::<_, String>(
                    "select id::text from private.consent_managers limit 50001",
                )
                .fetch_all(&mut *db)
                .await?,
            )?);
        }
        notify(db, &self.key, targets, false).await
    }
}
async fn notify(
    db: &mut PgConnection,
    key: &str,
    users: BTreeSet<String>,
    students: bool,
) -> Result<()> {
    if users.is_empty() {
        return Ok(());
    }
    macro_rules! statements {
        ($table:literal,$kind:literal)=>{(
            concat!("update ",$table," set read_at=null,created_at=$3::text::timestamptz where resource_id=$1::text::uuid and user_id=any($2::text[]::uuid[])"),
            concat!("insert into ",$table,"(user_id,kind,resource_id) select uid,'",$kind,"',$1::text::uuid from unnest($2::text[]::uuid[]) as input(uid) where not exists(select from ",$table," t where t.user_id=uid and t.resource_id=$1::text::uuid)")
        )}
    }
    let (refresh, insert) = if students {
        statements!("private.replan_notify", "course_schedule_changed")
    } else {
        statements!("private.consent_notify", "assignment_change")
    };
    let users = users.into_iter().collect::<Vec<_>>();
    sqlx::query(refresh)
        .bind(key)
        .bind(&users)
        .bind(utc(Timestamp::now()))
        .execute(&mut *db)
        .await?;
    sqlx::query(insert)
        .bind(key)
        .bind(users)
        .execute(db)
        .await?;
    Ok(())
}
async fn advisory(db: &mut PgConnection, name: &str) -> Result<()> {
    sqlx::query("select pg_advisory_xact_lock(hashtextextended($1,0))")
        .bind(name)
        .execute(db)
        .await?;
    Ok(())
}
async fn target(db: &mut PgConnection, claim: &str) -> Result<()> {
    sqlx::query("select set_config('luminovia.amend_claim',$1,true)")
        .bind(claim)
        .execute(db)
        .await?;
    Ok(())
}
async fn cases(db: &mut PgConnection) -> Result<Vec<Case>> {
    let rows=sqlx::query("select id::text,claim_id::text,lecturer_id::text,requester_id::text,reason,status,version,original::text,proposed::text,source_hash,
 manager_approved_by::text,manager_approved_at::text,lecturer_approved_at::text,shared_schedule_group_id::text group_id,shared_schedule_offer_hash,
 requires_coordination,requested_by_customer,staff_direct from private.consent_requests r order by r.id limit 21 for update").fetch_all(db).await?;
    if rows.is_empty() {
        return Err(DENIED);
    }
    if rows.len() > 20 {
        return Err(STALE);
    }
    rows.iter().map(Case::new).collect()
}
pub(in crate::invoice_repository::jobs) async fn act(
    db: &mut PgConnection,
    p: Action,
) -> Result<Value> {
    let key = id(&p.p_id)?;
    let req = id(&p.p_request_id)?;
    let action = p.p_action.as_str();
    let note = p.p_note.as_str();
    let applying = matches!(action, "apply" | "apply_direct_correction");
    if !matches!(
        action,
        "accept"
            | "reject"
            | "submit"
            | "withdraw"
            | "coordinate"
            | "apply"
            | "apply_direct_correction"
    ) || note.chars().count() > 2000
        || note.contains('\0')
        || matches!(action, "reject" | "withdraw" | "apply_direct_correction")
            && note.trim().chars().count() < 5
    {
        return Err(BAD);
    }
    let row=sqlx::query("select claim_id::text,run_id,group_id::text,requires_coordination,lecturer_id::text,staff_direct,original::text,proposed::text from private.change_details where id=$1::text::uuid and not review")
 .bind(&key).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    let claim = text(&row, "claim_id")?;
    let run = optional(&row, "run_id")?;
    let group = optional(&row, "group_id")?;
    sqlx::query("select set_config('luminovia.amend_key',$1,true),set_config('luminovia.amend_group',$2,true)").bind(&key).bind(if applying{group.unwrap_or_default()}else{""}).execute(&mut *db).await?;
    sqlx::query("select id from private.consent_profiles order by id for share")
        .fetch_all(&mut *db)
        .await?;
    let a = draft::lock(db, claim).await?;
    if (applying || action == "coordinate") && !a.manager {
        return Err(DENIED);
    }
    if applying {
        if action == "apply_direct_correction"
            && !(if flag(&row, "staff_direct")? {
                a.reviewer
            } else {
                a.correction
            })
        {
            return Err(DENIED);
        }
        let raw = |key: &str| serde_json::from_str::<Value>(text(&row, key)?).map_err(|_| INVALID);
        if amounts::changed(&raw("original")?, &raw("proposed")?)? {
            let ledger = sqlx::query_scalar::<_, bool>(
                "select commissioned from private.change_claims where id=$1::text::uuid",
            )
            .bind(claim)
            .fetch_one(&mut *db)
            .await?;
            if !(if ledger { a.gross } else { a.finance }) {
                return Err(DENIED);
            }
        }
    }
    let payload = json!({"action":action,"id":key,"version":p.p_expected_version,"note":note});
    if let Some(result) = draft::retry(db, &req, &payload).await? {
        return Ok(result);
    }
    if let Some(run) = run
        && (group.is_some() || flag(&row, "requires_coordination")? || action == "submit")
    {
        advisory(db, &format!("shared-schedule:{run}")).await?;
    }
    if applying {
        apply::lock(db, run).await?;
    }
    let mut members = cases(db).await?;
    let position = members.iter().position(|c| c.key == key).ok_or(DENIED)?;
    if members[position].version != p.p_expected_version {
        return Err(STALE);
    }
    if applying {
        apply::commit(db, &a, &members, &req, action, note).await?;
        return draft::receipt(db, &req, &payload, &key).await;
    }
    let case = &mut members[position];
    let s = source::load(db, &[claim.to_owned()])
        .await?
        .remove(claim)
        .ok_or(DENIED)?;
    let own = case.requester == a.id;
    let teacher = case.teacher == a.id;
    let status = match action {
        "submit" | "coordinate" => {
            if action == "submit" {
                if !own
                    || case.status != "draft"
                    || case.proposed.get("retire_session_id").is_some() && !a.correction
                {
                    return Err(DENIED);
                }
                if case.proposed.get("direct_fee_correction").is_some()
                    || case.proposed.get("direct_schedule_correction").is_some()
                {
                    return Err(BAD);
                }
            } else if !case.pending || case.status != "submitted" {
                return Err(STALE);
            }
            case.fresh(&s)?;
            let course = if let Some(run) = run {
                Some(
                    schedule::load(db, vec![run.to_owned()])
                        .await?
                        .remove(run)
                        .ok_or(STALE)?,
                )
            } else {
                None
            };
            let pending = action == "submit" && case.pending;
            if pending&&sqlx::query("select id from private.change_details where id<>$1::text::uuid and requester_id=auth.uid() and status='submitted' and run_id=$2 and requires_coordination and group_id is null limit 1")
 .bind(&key).bind(run).fetch_optional(&mut *db).await?.is_some(){return Err(STALE)}
            validation::validate(db, &s, &case.proposed, course.as_ref(), pending).await?;
            if !pending && let Some(c) = course.as_ref().filter(|c| c.group()) {
                if !a.manager {
                    return Err(DENIED);
                }
                group::submit(db, case, c).await?;
            }
            "submitted"
        }
        "accept" | "reject" => {
            if !s.staff
                || (!teacher && !a.manager)
                || case.pending && (action != "reject" || !a.manager)
            {
                return Err(DENIED);
            }
            if !matches!(case.status.as_str(), "submitted" | "awaiting_response") {
                return Err(STALE);
            }
            if group.is_some() {
                let ctx = Context::load(db, std::slice::from_ref(&row)).await?;
                if ctx
                    .groups
                    .get(group.ok_or(INVALID)?)
                    .is_none_or(|g| g.status() == "blocked")
                {
                    return Err(STALE);
                }
            }
            if !teacher && amounts::changed(&case.original, &case.proposed)? && !s.authority(&a) {
                return Err(DENIED);
            }
            if action == "reject" {
                "rejected"
            } else {
                case.fresh(&s)?;
                if teacher {
                    if !flag(&s.row, "teacher")?
                        || case.original["location"] != case.proposed["location"] && !s.disclosed
                    {
                        return Err(DENIED);
                    }
                    case.teacher_at = Some(utc(Timestamp::now()));
                } else {
                    validation::commission(&s, &case.proposed)?;
                    case.manager = Some(a.id.clone());
                    case.manager_at = Some(utc(Timestamp::now()));
                }
                if case.manager_at.is_some() && case.teacher_at.is_some() {
                    "accepted"
                } else {
                    "awaiting_response"
                }
            }
        }
        "withdraw" => {
            if !own
                || !matches!(
                    case.status.as_str(),
                    "draft" | "submitted" | "awaiting_response" | "accepted"
                )
            {
                return Err(DENIED);
            }
            "withdrawn"
        }
        _ => return Err(BAD),
    };
    case.finish(db, status, action, note, true).await?;
    draft::receipt(db, &req, &payload, &key).await
}
