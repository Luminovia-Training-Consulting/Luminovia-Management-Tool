use super::super::{InvoiceRepository, period::utc, preferences::inbox, pricing::quote::Offer};
use super::*;
use serde_json::Value;
mod dao;
mod snapshot_dao;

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
        | "course_start_lecturer_reminder"
        | "course_start_company_reminder"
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
    if !push && kind == "claim_confirmed" {
        return n["participant"] != true;
    }
    if !push && n["email_enabled"] != true {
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
        dao::visible(&mut tx).await?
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
                let (request, linked) = dao::order(&mut tx, key).await?;
                if let Some(id) = request.or(linked) {
                    payload["customer_order_request_id"] = json!(id)
                }
            }
            "course_start_lecturer_reminder" | "course_start_company_reminder" => {
                let run_id = text(n, "resource_id")?;
                let company = kind == "course_start_company_reminder";
                let Some((title, starts_at, time_zone, code)) =
                    dao::course_start(&mut tx, company, run_id).await?
                else {
                    return Ok(false);
                };
                let starts_utc = utc(super::super::period::stamp(&starts_at)?);
                payload["course_heading"] = json!(
                    title
                        .trim_matches(' ')
                        .chars()
                        .take(200)
                        .collect::<String>()
                );
                let lecturers = if company {
                    dao::course_start_lecturers(&mut tx, run_id)
                        .await?
                        .into_iter()
                        .map(|(id, display_name)| json!({"id": id, "display_name": display_name}))
                        .collect::<Vec<_>>()
                } else {
                    Vec::new()
                };
                let mut meta = json!({
                    "run_id": run_id,
                    "starts_at": starts_utc,
                    "time_zone": time_zone,
                    "lecturers": lecturers,
                });
                if let Some(code) = code.map(|c| c.trim().to_owned()).filter(|c| !c.is_empty()) {
                    meta["code"] = json!(code);
                }
                payload["course_start"] = meta;
            }
            _ => {}
        }
    }
    tx.commit().await?;
    Ok(true)
}

async fn offer(db: &mut PgConnection, key: &str) -> Result<Option<Value>> {
    let Some(job) = dao::job(db, key).await? else {
        return Ok(None);
    };
    let slots = dao::slots(db, key).await?;
    let slots = crate::invoice_repository::scheduled::OrderedSlots::new(slots)?;
    let Some((start, end)) = slots.period() else {
        return Ok(None);
    };
    // Reuse the ordered, recipient-authorized slots used for the fee.
    let sessions: Vec<_> = slots
        .times
        .iter()
        .take(crate::mail_notice_offer::PREVIEW_LIMIT)
        .map(|&(from, to)| json!([utc(from), utc(to)]))
        .collect();
    let internal: bool = job.try_get("company_internal")?;
    let mut quote = Value::Null;
    if !internal {
        let teacher = dao::teacher(db).await?.ok_or(DENIED)?;
        if let Some(budget) =
            Offer::from_times(&job, &slots.rows, &slots.times)?.for_teacher(&teacher)?
        {
            quote = json!({"total_amount":format!("{}.{:02}",budget.total/100,budget.total%100),"currency":job.try_get::<&str,_>("currency")?});
        }
    }
    Ok(Some(
        json!({"id":key,"title":job.try_get::<&str,_>("title")?,"description":job.try_get::<&str,_>("description")?,
 "sessions":sessions,"session_count":slots.times.len(),
 "period":{"starts_at":utc(start),"ends_at":utc(end),"time_zone":job.try_get::<&str,_>("time_zone")?},
 "internal":internal,"quote":quote}),
    ))
}

pub(super) async fn as_recipient(
    db: &mut PgConnection,
    reader: &InvoiceRepository,
    user: &str,
) -> Result<Tx<'static>> {
    let snapshot = dao::snapshot(db).await?;
    let mut tx = snapshot_dao::import(&reader.reader, &snapshot).await?;
    crate::invoice_repository::session_dao::request(
        &mut tx,
        json!({"sub":user,"role":"authenticated","aal":"aal1"}).to_string(),
        "/rpc/notification_inbox",
    )
    .await?;
    Ok(tx)
}

#[cfg(test)]
mod publication_tests {
    use super::*;
    #[test]
    fn published_course_rechecks_delivery_consent_before_smtp() {
        let n = json!({"kind":"course_offer_published","email":"teacher@example.test",
            "email_enabled":true,"has_preferences":true,"job_updates":true,
            "delivery_channels":{"email":{"job_updates":true}}});
        assert!(allowed(&n, true, false));
        for key in ["email_enabled", "job_updates", "has_preferences"] {
            let mut denied = n.clone();
            denied[key] = json!(false);
            assert!(!allowed(&denied, true, false));
        }
        let mut denied = n.clone();
        denied["delivery_channels"]["email"]["job_updates"] = json!(false);
        assert!(!allowed(&denied, true, false));
        let mut matching = n;
        matching["kind"] = json!("job_matching");
        matching["available"] = json!(true);
        matching["mail_duplicate"] = json!(true);
        assert!(!allowed(&matching, true, false));
    }

    #[test]
    fn course_start_reminders_follow_reminder_preferences_and_suppressed_kinds_stay_never() {
        for kind in [
            "course_start_lecturer_reminder",
            "course_start_company_reminder",
        ] {
            assert_eq!(categories(kind), ("reminders", "reminders"));
            let n = json!({"kind": kind, "email": "contact@example.test",
                "email_enabled": true, "has_preferences": true, "reminders": true,
                "delivery_channels": {"email": {"reminders": true}, "push": {"reminders": true}}});
            assert!(allowed(&n, true, false));
            assert!(allowed(&n, true, true));

            let mut pref_off = n.clone();
            pref_off["reminders"] = json!(false);
            assert!(!allowed(&pref_off, true, false));
            assert!(!allowed(&pref_off, true, true));

            let mut email_off = n.clone();
            email_off["delivery_channels"]["email"]["reminders"] = json!(false);
            assert!(!allowed(&email_off, true, false));
            assert!(allowed(&email_off, true, true));

            let mut push_off = n;
            push_off["delivery_channels"]["push"]["reminders"] = json!(false);
            assert!(allowed(&push_off, true, false));
            assert!(!allowed(&push_off, true, true));
        }

        // backend/tests/db/operational_forward.rs asserts both stay suppressed.
        assert_eq!(categories("readiness_task"), ("other", "never"));
        assert_eq!(categories("support_update"), ("other", "never"));
    }

    #[test]
    fn claim_confirmed_email_is_transactional_unless_assignments_opted_out() {
        let base = json!({
            "kind": "claim_confirmed",
            "email": "teacher@example.test",
            "email_enabled": false,
            "has_preferences": false,
            "participant": false,
            "delivery_channels": {
                "email": {"assignments": true},
                "push": {"assignments": true}
            }
        });
        assert!(allowed(&base, true, false));
        assert!(!allowed(&base, true, true));

        let mut opted_out = base.clone();
        opted_out["delivery_channels"]["email"]["assignments"] = json!(false);
        assert!(!allowed(&opted_out, true, false));

        let mut participant = base.clone();
        participant["participant"] = json!(true);
        assert!(!allowed(&participant, true, false));

        let mut invalid_email = base.clone();
        invalid_email["email"] = json!("not-an-email");
        assert!(!allowed(&invalid_email, true, false));

        let mut push_ready = base;
        push_ready["has_preferences"] = json!(true);
        assert!(allowed(&push_ready, true, true));
    }
}
