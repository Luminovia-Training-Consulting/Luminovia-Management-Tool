//! Explicit producers of Internal notifications. No recipient data leaves
//! this transaction. Academy and non-opted-in producers retain their hooks.
use super::{ReadError, mail_worker::recipient::categories, period::bounded};
use sqlx::{PgConnection, Row};

type Result<T> = std::result::Result<T, ReadError>;
const INVALID: ReadError = ReadError::Invalid;
pub(super) enum Notice<'a> {
    Invoice { owner: &'a str, kind: &'a str },
    Contract(&'a str),
    Claim(&'a str),
    Reviewers,
    Client,
    Correction,
}
impl Notice<'_> {
    fn source(&self) -> (&'static str, &str) {
        match self {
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
        let native=sqlx::query("select set_config('luminovia.notice_origin',$1,true),set_config('luminovia.notice_kind',$2,true),
 set_config('luminovia.notice_resource',$3::text::uuid::text,true),set_config('luminovia.notice_ids','',true),
 set_config('luminovia.notice_insert','rust-v1',true) from private.reader_installation where edition='internal' and current_user='authenticated'")
            .bind(origin).bind(kind).bind(resource).fetch_optional(&mut *db).await?.is_some();

        // Each source preserves its original conflict and fan-out semantics.
        let insert=match &self{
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
        let rows: Vec<(String, String)> = bounded(insert.fetch_all(&mut *db).await?)?;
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
        if !rows.is_empty() {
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
    // credentials, delivery overrides or current resource accessibility.
    let facts = bounded(
        sqlx::query(
            "select n.id::text,n.created_at::text,p.user_id is not null has_preferences,
 p.events,p.invoices,d.email_enabled,d.version,d.operational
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
        // Only the categories selected by the six producers above are visible.
        if !yes("has_preferences")?
            || !match category {
                "always" => true,
                "invoices" | "events" => yes(category)?,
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
 where n.id=any($1::text[]::uuid[]) on conflict do nothing").bind(push).execute(db).await?;
    }
    Ok(())
}
