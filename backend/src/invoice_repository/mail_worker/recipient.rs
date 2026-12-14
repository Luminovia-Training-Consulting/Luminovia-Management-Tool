use super::super::{
    InvoiceRepository, preferences::inbox, pricing::quote::Offer, records::instant,
};
use super::*;
use serde_json::Value;
use sqlx::AssertSqlSafe;

fn text<'a>(v: &'a Value, key: &str) -> Result<&'a str> {
    v[key].as_str().ok_or(INVALID)
}
fn good_email(s: &str) -> bool {
    if s.chars().count() > 254
        || s.chars()
            .any(|c| c.is_whitespace() || c.is_control() || matches!(c, '<' | '>' | ',' | ';'))
    {
        return false;
    }
    let Some((user, domain)) = s.split_once('@') else {
        return false;
    };
    !user.is_empty()
        && !domain.contains('@')
        && domain
            .rsplit_once('.')
            .is_some_and(|(base, tld)| !base.is_empty() && !tld.is_empty())
}
pub(in crate::invoice_repository) fn categories(kind: &str) -> (&'static str, &'static str) {
    match kind {
        "chat_message" | "course_question" | "course_answer" => ("chat", "chat"),
        "forum_reply" => ("forum", "forum"),
        "course_offer_published" | "job_reopened" | "job_matching" | "job_waitlist_available" => {
            ("job_updates", "job_updates")
        }
        "claim_confirmed"
        | "claim_cancelled"
        | "contract_available"
        | "substitution_proposed"
        | "substitution_closed" => ("assignments", "always"),
        "course_preparation_updated" | "course_resource_shared" | "course_quiz_published" => {
            ("courses", "job_updates")
        }
        "course_attendance_updated" | "course_completion_issued" | "course_completion_revoked" => {
            ("courses", "reminders")
        }
        "calendar_invitation"
        | "course_schedule_changed"
        | "course_start_due"
        | "course_start_escalated"
        | "assignment_change" => ("events", "events"),
        "invoice_submitted"
        | "invoice_approved"
        | "invoice_paid"
        | "invoice_fully_credited"
        | "invoice_rejected"
        | "invoice_cancelled"
        | "payment_received"
        | "invoice_review_requested"
        | "invoice_received_for_review" => ("invoices", "invoices"),
        "customer_order_submitted" | "customer_order_lecturer_confirmed" => {
            ("company_orders", "never")
        }
        "session_reminder"
        | "contract_expiring"
        | "qualification_expiring"
        | "task_assigned"
        | "task_due"
        | "timesheet_reviewed" => ("reminders", "reminders"),
        "portal_announcement" => ("announcements", "job_updates"),
        _ => ("other", "never"),
    }
}

pub(super) fn allowed(n: &Value, internal: bool, push: bool) -> bool {
    let Some(kind) = n["kind"].as_str() else {
        return false;
    };
    if !push && !n["email"].as_str().is_some_and(good_email) {
        return false;
    }
    if kind == "chat_message" && n["unmuted"] != true {
        return false;
    }
    if !internal {
        return !push
            && n["licence"] == "active"
            && n["release_commit"].is_string()
            && n["release_commit"] == n["academy_release_commit"]
            && n["email_enabled"] == true
            && match kind {
                "chat_message" => n["chat"] == true,
                "academy_course_enrolled"
                | "course_resource_shared"
                | "course_attendance_updated" => true,
                _ => false,
            };
    }
    if !push && !n["academy_release_commit"].is_null() {
        return false;
    }
    let (category, preference) = categories(kind);
    if n["delivery_channels"][if push { "push" } else { "email" }][category] == false {
        return false;
    }
    if !push && category == "company_orders" {
        return true;
    }
    if !push && n["email_enabled"] != true && !(n["version"] == 1 && n["operational"] == true) {
        return false;
    }
    if n["has_preferences"] != true || !(preference == "always" || n[preference] == true) {
        return false;
    }
    if n["participant"] == true && kind != "chat_message" && !kind.starts_with("course_") {
        return false;
    }
    match kind {
        "session_reminder" => n["upcoming"] == true,
        "contract_expiring" => n["expiring"] == true,
        "job_matching" => {
            n["available"] == true
                && n[if push {
                    "push_duplicate"
                } else {
                    "mail_duplicate"
                }] != true
        }
        "job_reopened" => n["available"] == true,
        "invoice_submitted"
        | "invoice_approved"
        | "invoice_paid"
        | "invoice_fully_credited"
        | "invoice_rejected"
        | "invoice_cancelled"
        | "payment_received" => n["owner_invoice"] == true,
        _ => true,
    }
}

// Use the existing recipient-side inbox and quote projections on the same
// PostgreSQL snapshot. The user ID comes only from the locked outbox entry.
pub(super) async fn target(
    db: &mut PgConnection,
    reader: &InvoiceRepository,
    n: &Value,
    payload: &mut Value,
    push: bool,
) -> Result<bool> {
    let mut tx = as_recipient(db, reader, text(n, "user_id")?).await?;
    let key = text(n, "id")?;
    let kind = text(n, "kind")?;
    let visible = if matches!(
        kind,
        "claim_confirmed" | "claim_cancelled" | "contract_available"
    ) {
        sqlx::query("select id from private.notice_actor where not participant")
            .fetch_optional(&mut *tx)
            .await?
            .is_some()
    } else {
        match inbox::delivery_target(&mut tx, key).await {
            Err(ReadError::Denied) => false,
            other => other?,
        }
    };
    if !visible {
        return Ok(false);
    }
    if !push {
        match kind {
            "course_offer_published" => {
                let Some(offer) = offer(&mut tx, text(n, "resource_id")?).await? else {
                    return Ok(false);
                };
                payload["offer"] = offer;
            }
            "customer_order_submitted" | "customer_order_lecturer_confirmed" => {
                let (request, linked) = sqlx::query_as::<_, (Option<String>, Option<String>)>(
                    "select request_id::text,linked_id::text from private.notice_orders where id=$1::text::uuid",
                )
                .bind(key)
                .fetch_one(&mut *tx)
                .await?;
                if let Some(id) = request.or(linked) {
                    payload["customer_order_request_id"] = json!(id)
                }
            }
            _ => {}
        }
    }
    tx.commit().await?;
    Ok(true)
}

async fn offer(db: &mut PgConnection, key: &str) -> Result<Option<Value>> {
    let Some(job)=sqlx::query("select j.title,j.description,j.delivery_type,j.time_zone,j.currency,j.rate_unit,j.capacity::int,j.company_internal,
 t.amount::text,t.total_amount::text,t.pricing_mode,t.gross_amount::text,t.gross_total_amount::text,t.regular_percent::text,
 t.senior_percent::text,t.platform_percent_override::text,t.platform_share_fixed_total::text,t.platform_share_per_teaching_day::text,t.training_components::text
 from private.discovery_jobs j join private.discovery_terms t using(id)
 where j.visible and j.id=$1::text::uuid and j.status='published'").bind(key).fetch_optional(&mut *db).await? else{return Ok(None)};
    let slots=sqlx::query("select id::text,starts_at::text,ends_at::text,mode,overrides_enabled,override_mode from private.discovery_times s where job_id=$1::text::uuid order by s.starts_at,s.id").bind(key).fetch_all(&mut *db).await?;
    let Some(first) = slots.first() else {
        return Ok(None);
    };
    let mut end = first.try_get::<&str, _>("ends_at")?;
    let mut latest = crate::invoice_repository::period::stamp(end)?;
    for slot in slots.iter().skip(1) {
        let value = slot.try_get::<&str, _>("ends_at")?;
        let at = crate::invoice_repository::period::stamp(value)?;
        if at > latest {
            latest = at;
            end = value;
        }
    }
    let internal: bool = job.try_get("company_internal")?;
    let mut quote = Value::Null;
    if !internal {
        let teacher=sqlx::query("select senior,mode,percent::text,daily_rate::text,currency from private.discovery_identity where teacher").fetch_optional(db).await?.ok_or(DENIED)?;
        if let Some(budget) = Offer::new(&job, &slots)?.for_teacher(&teacher)? {
            quote = json!({"total_amount":format!("{}.{:02}",budget.total/100,budget.total%100),"currency":job.try_get::<&str,_>("currency")?});
        }
    }
    Ok(Some(
        json!({"id":key,"title":job.try_get::<&str,_>("title")?,"description":job.try_get::<&str,_>("description")?,
 "period":{"starts_at":instant(first.try_get("starts_at")?)?,"ends_at":instant(end)?,"time_zone":job.try_get::<&str,_>("time_zone")?},
 "internal":internal,"quote":quote}),
    ))
}

pub(super) async fn as_recipient(
    db: &mut PgConnection,
    reader: &InvoiceRepository,
    user: &str,
) -> Result<Tx<'static>> {
    let snapshot: String = sqlx::query_scalar("select pg_export_snapshot()")
        .fetch_one(db)
        .await?;
    if snapshot.len() > 64 || !snapshot.bytes().all(|c| c.is_ascii_hexdigit() || c == b'-') {
        return Err(INVALID);
    }
    let mut tx = reader.reader.begin().await?;
    sqlx::query("set transaction isolation level repeatable read,read only")
        .execute(&mut *tx)
        .await?;
    sqlx::query(AssertSqlSafe(format!(
        "set transaction snapshot '{snapshot}'"
    )))
    .persistent(false)
    .execute(&mut *tx)
    .await?;
    sqlx::query("set local role authenticated")
        .execute(&mut *tx)
        .await?;
    sqlx::query("set local statement_timeout='3s'")
        .execute(&mut *tx)
        .await?;
    sqlx::query(super::super::REQUEST)
        .bind(json!({"sub":user,"role":"authenticated","aal":"aal1"}).to_string())
        .bind("/rpc/notification_inbox")
        .execute(&mut *tx)
        .await?;
    Ok(tx)
}
