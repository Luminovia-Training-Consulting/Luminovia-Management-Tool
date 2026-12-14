//! Explicit producers of Internal notifications. No recipient data leaves
//! this transaction. Academy and non-opted-in producers retain their hooks.
use super::{ReadError, mail_worker::recipient::categories, period::bounded};
use sqlx::{PgConnection, Row};

type Result<T> = std::result::Result<T, ReadError>;
const INVALID: ReadError = ReadError::Invalid;
pub(super) enum Notice<'a> {
    Invoice {
        owner: &'a str,
        kind: &'a str,
    },
    Contract(&'a str),
    Claim(&'a str),
    Reviewers,
    Client,
    Correction,
    Release {
        kind: &'a str,
        people: &'a [String],
    },
    Closed {
        user: &'a str,
    },
    Handoff {
        kind: &'a str,
        people: &'a [&'a str],
    },
    Market {
        kind: &'a str,
        people: &'a [String],
    },
    Appeal,
    AppealDecision {
        user: &'a str,
    },
    Reopened {
        people: &'a [String],
    },
    Mention {
        people: &'a [&'a str],
    },
    Chat,
    Reply,
    Feedback {
        user: &'a str,
    },
    Broadcast,
    Closeout {
        user: &'a str,
    },
    Task {
        user: &'a str,
    },
    Invitation {
        user: &'a str,
    },
    Managers {
        kind: &'a str,
        people: &'a [String],
    },
    Teacher {
        kind: &'a str,
        claim: &'a str,
    },
}
impl Notice<'_> {
    fn source(&self) -> (&'static str, &str) {
        match self {
            Self::Release { kind, .. } => ("release", kind),
            Self::Closed { .. } => ("closed", "substitution_closed"),
            Self::Handoff { kind, .. } => ("handoff", kind),
            Self::Market { kind, .. } => ("market", kind),
            Self::Appeal => ("appeal", "course_assignment_removal_appeal"),
            Self::AppealDecision { .. } => ("appeal", "claim_cancelled"),
            Self::Reopened { .. } => ("lifecycle", "job_reopened"),
            Self::Mention { .. } => ("chat", "chat_message"),
            Self::Chat => ("chat", "chat_message"),
            Self::Reply => ("forum", "forum_reply"),
            Self::Feedback { .. } => ("feedback", "course_assignment_feedback"),
            Self::Broadcast => ("announcement", "portal_announcement"),
            Self::Closeout { .. } => ("progress", "task_assigned"),
            Self::Task { .. } => ("task", "task_assigned"),
            Self::Invitation { .. } => ("invitation", "calendar_invitation"),
            Self::Managers { kind, .. } => ("manager", kind),
            Self::Teacher { kind, .. } => ("teacher", kind),

            Self::Invoice { kind, .. } => ("invoice", kind),
            Self::Contract(_) => ("contract", "contract_available"),
            Self::Claim(_) => ("claim", "claim_confirmed"),
            Self::Reviewers | Self::Client => ("proposal", "assignment_change"),
            Self::Correction => ("correction", "assignment_change"),
        }
    }

    /// The caller supplies only the resource and a typed origin. Its existing
    /// command view still validates every recipient. A rejected or suppressed
    /// insertion never manufactures a queue occurrence.
    pub(super) async fn insert(self, db: &mut PgConnection, resource: &str) -> Result<()> {
        let (origin, kind) = self.source();
        let optional = super::notice_policy::optional(kind);
        let selected = if optional {
            let targets: &[String] = match &self {
                Self::Release { people, .. } | Self::Reopened { people } => people,
                _ => &[],
            };
            let ids = super::notice_policy::recipients(db, origin, kind, resource, targets).await?;
            if ids.is_empty() {
                return super::notice_policy::finish(db).await;
            }
            ids
        } else {
            Vec::new()
        };
        let native=sqlx::query("select set_config('luminovia.notice_origin',$1,true),set_config('luminovia.notice_kind',$2,true),
 set_config('luminovia.notice_resource',$3::text::uuid::text,true),set_config('luminovia.notice_ids','',true),
 set_config('luminovia.notice_insert','rust-v1',true) from private.reader_installation where edition='internal' and current_user='authenticated'")
            .bind(origin).bind(kind).bind(resource).fetch_optional(&mut *db).await?.is_some();

        // Each source preserves its original conflict and fan-out semantics.
        let insert = match &self {
    Self::Release{people,..}=>sqlx::query_as("insert into private.release_write_notices(user_id,kind,resource_id)
 select person,$1,$2::text::uuid from unnest($3::text[]::uuid[]) person
 where not exists(select from private.release_write_notices n where n.user_id=person and n.kind=$1 and n.resource_id=$2::text::uuid)
 returning id::text,created_at::text").bind(kind).bind(resource).bind(if optional{selected.as_slice()}else{*people}),
    Self::Closed{user}=>sqlx::query_as("insert into private.handoff_close_notice(user_id,kind,resource_id) values ($1::text::uuid,'substitution_closed',$2::text::uuid) on conflict do nothing
 returning id::text,created_at::text").bind(*user).bind(resource),
    Self::Handoff{people,..}=>sqlx::query_as("insert into private.handoff_write_notices(user_id,kind,resource_id)
 select person,$1,$2::text::uuid from unnest($3::text[]::uuid[]) person
 where not exists(select from private.handoff_write_notices n where n.user_id=person and n.kind=$1 and n.resource_id=$2::text::uuid)
 returning id::text,created_at::text").bind(kind).bind(resource).bind(*people),
    Self::Market{people,..}=>sqlx::query_as("insert into private.swap_write_notices(user_id,kind,resource_id) select p,$2,$1::text::uuid from unnest($3::text[]::uuid[]) p on conflict do nothing
 returning id::text,created_at::text").bind(resource).bind(kind).bind(*people),
    Self::Appeal=>sqlx::query_as("insert into private.appeal_write_notifications(user_id,kind,resource_id) select m.id,'course_assignment_removal_appeal',$1::text::uuid from private.appeal_managers m where not exists(select from private.appeal_write_notifications n where n.user_id=m.id and n.resource_id=$1::text::uuid and n.kind='course_assignment_removal_appeal')
 returning id::text,created_at::text").bind(resource),
    Self::AppealDecision{user}=>sqlx::query_as("insert into private.appeal_write_notifications(user_id,kind,resource_id) values($1::text::uuid,'claim_cancelled',$2::text::uuid)
 returning id::text,created_at::text").bind(*user).bind(resource),
    Self::Reopened{..}=>sqlx::query_as("insert into private.lifecycle_notices(user_id,kind,resource_id)
 select person,'job_reopened',$1::text::uuid from unnest($2::text[]::uuid[]) person
 returning id::text,created_at::text").bind(resource).bind(&selected),
    Self::Mention{people}=>sqlx::query_as("insert into private.chat_write_notices(user_id,kind,resource_id)
                select target::uuid,'chat_message',$1::text::uuid from unnest($2::text[]) target
                where target::uuid=any($3::text[]::uuid[])
                on conflict(user_id,kind,resource_id) do update set read_at=null,created_at=clock_timestamp()
 returning case when created_at=transaction_timestamp() then id::text end,created_at::text").bind(resource).bind(*people).bind(&selected),
    Self::Chat=>sqlx::query_as("insert into private.chat_write_notices(user_id,kind,resource_id)
        select user_id,'chat_message',$1::text::uuid from private.chat_write_notification_targets where not muted and user_id=any($2::text[]::uuid[])
        on conflict do nothing
 returning id::text,created_at::text").bind(resource).bind(&selected),
    Self::Reply=>sqlx::query_as("insert into private.forum_new_notice(user_id,kind,resource_id) select
        user_id,'forum_reply',thread_id from private.forum_recipients where user_id=any($1::text[]::uuid[]) on
        conflict(user_id,kind,resource_id) do update set
        read_at=null,created_at=clock_timestamp()
 returning case when created_at=transaction_timestamp() then id::text end,created_at::text").bind(&selected),
    Self::Feedback{user}=>sqlx::query_as("insert into private.cw_assign_notifications(user_id,kind,resource_id) values($1::text::uuid,'course_assignment_feedback',$2::text::uuid)
 returning id::text,created_at::text").bind(*user).bind(resource),
    Self::Broadcast=>sqlx::query_as("insert into private.assist_edit_notifications(user_id,kind,resource_id) select id,'portal_announcement',revision_id from private.assist_recipients where revision_id=$1::text::uuid on conflict do nothing
 returning id::text,created_at::text").bind(resource),
    // A closeout conflict refreshes to now() too. The pre-statement
    // snapshot still sees any old notice for this newly created task.
    Self::Closeout{user}=>sqlx::query_as("insert into private.progress_make_notice(user_id,kind,resource_id)
 values($1::text::uuid,'task_assigned',$2::text::uuid)
 on conflict(user_id,kind,resource_id) do update set created_at=now(),read_at=null
 returning case when not exists (select from private.progress_make_notice old_notice
   where old_notice.resource_id=$2::text::uuid and old_notice.user_id=$1::text::uuid)
   then id::text end,created_at::text").bind(*user).bind(resource),
    Self::Task{user}=>sqlx::query_as("insert into private.work_edit_notice(user_id,kind,resource_id) values($1::text::uuid,'task_assigned',$2::text::uuid)
 returning id::text,created_at::text").bind(*user).bind(resource),
    Self::Invitation{user}=>sqlx::query_as("insert into private.invite_notice(user_id,kind,resource_id) values($1::text::uuid,'calendar_invitation',$2::text::uuid)
 returning id::text,created_at::text").bind(*user).bind(resource),
    Self::Managers{people,..}=>sqlx::query_as("insert into private.receipt_to_manager(user_id,kind,resource_id)
        select dest.id,$2,$1::text::uuid from unnest($3::text[]::uuid[]) dest(id)
        where not exists(select from private.receipt_to_manager r where r.user_id=dest.id and r.kind=$2 and r.resource_id=$1::text::uuid)
 returning id::text,created_at::text").bind(resource).bind(kind).bind(*people),
    Self::Teacher{claim,..}=>sqlx::query_as("insert into private.receipt_to_teacher(user_id,kind,resource_id)
        select c.lecturer_id,$2,$1::text::uuid from private.receipt_teachers c where c.id=$3::text::uuid
          and not exists(select from private.receipt_to_teacher r where r.user_id=c.lecturer_id and r.kind=$2 and r.resource_id=$1::text::uuid)
 returning id::text,created_at::text").bind(resource).bind(kind).bind(*claim),

            Self::Invoice{owner,..}=>sqlx::query_as("insert into private.billing_notices(user_id,kind,resource_id)
 values($1::text::uuid,$2,$3::text::uuid) returning id::text,created_at::text").bind(*owner).bind(kind).bind(resource),
            Self::Claim(user)=>sqlx::query_as("insert into private.allocate_notices(user_id,kind,resource_id)
 values($1::text::uuid,'claim_confirmed',$2::text::uuid) returning id::text,created_at::text").bind(*user).bind(resource),
            Self::Contract(user)=>sqlx::query_as("insert into private.contract_notice(user_id,kind,resource_id)
 values($1::text::uuid,'contract_available',$2::text::uuid) returning id::text,created_at::text").bind(*user).bind(resource),
            Self::Reviewers=>sqlx::query_as("insert into private.proposal_notifications(user_id,kind,resource_id)
 select id,'assignment_change',$1::text::uuid from private.proposal_reviewers returning id::text,created_at::text").bind(resource),
            Self::Client=>sqlx::query_as("insert into private.proposal_notifications(user_id,kind,resource_id)
 select user_id,'assignment_change',$1::text::uuid from private.proposal_client returning id::text,created_at::text").bind(resource),
            Self::Correction=>sqlx::query_as("insert into private.correct_notify(user_id,kind,resource_id)
 select id,'assignment_change',$1::text::uuid from (select id from private.correct_managers union select lecturer_id from private.correct_claims union select auth.uid()) recipients
 returning id::text,created_at::text").bind(resource),
        };
        // On conflict, forum and mention updates use clock_timestamp(). Their
        // AFTER UPDATE hooks own delivery, so only fresh inserts return an ID.
        let outcomes: Vec<(Option<String>, String)> = bounded(insert.fetch_all(&mut *db).await?)?;
        let rows: Vec<_> = outcomes
            .into_iter()
            .filter_map(|(id, at)| id.map(|id| (id, at)))
            .collect();
        if optional {
            super::notice_policy::finish(db).await?;
        }
        if !native {
            return Ok(());
        }
        // End the trigger exception immediately after this one INSERT. Batch
        // access is now bound to the returned primary keys and source view.
        let ids = rows
            .iter()
            .map(|(id, _)| id.as_str())
            .collect::<Vec<_>>()
            .join(",");
        sqlx::query("select set_config('luminovia.notice_insert','',true),set_config('luminovia.notice_ids',$1,true)")
            .bind(ids).execute(&mut *db).await?;
        if !rows.is_empty() && categories(kind).1 != "never" {
            enqueue(db, kind, rows).await?;
        }
        sqlx::query("select set_config('luminovia.notice_origin','',true),set_config('luminovia.notice_kind','',true),
 set_config('luminovia.notice_resource','',true),set_config('luminovia.notice_ids','',true)").execute(db).await?;
        Ok(())
    }
}
async fn change_state(db: &mut PgConnection) -> Result<Option<String>> {
    let Some((status, cancel, changed, retire)) = sqlx::query_as::<_, (String, bool, bool, bool)>(
        "select status,cancel,changed,retire from private.native_notice_change",
    )
    .fetch_optional(db)
    .await?
    else {
        return Ok(None);
    };
    Ok(Some(match status.as_str() {
        "applied" if cancel => "cancelled".to_owned(),
        "applied" if changed || retire => "rescheduled".to_owned(),
        _ => status,
    }))
}
async fn enqueue(db: &mut PgConnection, kind: &str, rows: Vec<(String, String)>) -> Result<()> {
    let mut expected = rows
        .into_iter()
        .collect::<std::collections::BTreeMap<_, _>>();
    let mut mail = vec![];
    let mut push = vec![];
    let (_, category) = categories(kind);
    // Unlike dispatch, enqueue does not check quiet hours, subscription
    // credentials or current resource accessibility.
    let facts = bounded(
        sqlx::query(
            "select n.id::text,n.created_at::text,p.user_id is not null has_preferences,
 p.events,p.invoices,p.chat,p.forum,p.job_updates,p.reminders,d.email_enabled,d.version,d.operational
 from private.native_notice_rows n
 left join private.native_notice_preferences p on p.user_id=n.user_id
 left join private.native_notice_delivery d on d.user_id=n.user_id limit 50001",
        )
        .fetch_all(&mut *db)
        .await?,
    )?;
    for r in facts {
        let id: String = r.try_get("id")?;
        if expected.remove(&id).as_deref() != Some(r.try_get::<&str, _>("created_at")?) {
            return Err(INVALID);
        }
        let yes = |name: &str| r.try_get::<Option<bool>, _>(name).map(|v| v == Some(true));
        // Only the current notice category is visible.
        if !yes("has_preferences")?
            || !match category {
                "always" => true,
                "invoices" | "events" | "chat" | "forum" | "job_updates" | "reminders" => {
                    yes(category)?
                }
                _ => return Err(INVALID),
            }
        {
            continue;
        }
        if yes("email_enabled")?
            || (r.try_get::<Option<i32>, _>("version")? == Some(1) && yes("operational")?)
        {
            mail.push(id.clone());
        }
        push.push(id);
    }
    if !expected.is_empty() {
        return Err(INVALID);
    }
    let allowed = super::consent_effects::Source::Native
        .select(db, kind, &mail, &push)
        .await?;
    let mail = allowed.email;
    let push = allowed.push;
    if !mail.is_empty() {
        let state = if kind == "assignment_change" {
            change_state(db).await?
        } else {
            None
        };
        sqlx::query("insert into private.native_notice_email(notification_id,occurrence_at,assignment_change_state)
 select n.id,n.created_at,$2 from private.native_notice_rows n where n.id=any($1::text[]::uuid[]) on conflict do nothing")
            .bind(mail).bind(state).execute(&mut *db).await?;
    }
    if !push.is_empty() {
        sqlx::query("insert into private.native_notice_push(notification_id,occurrence_at,subscription_id,subscription_generation)
 select n.id,n.created_at,s.id,s.consent_generation from private.native_notice_rows n join private.native_notice_devices s on s.user_id=n.user_id
 where n.id=any($1::text[]::uuid[]) on conflict do nothing").bind(push).execute(&mut *db).await?;
    }
    super::consent_effects::finish(db).await
}
