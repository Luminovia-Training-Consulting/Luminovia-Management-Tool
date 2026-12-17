use super::{session, session_pin};
use crate::commands::{Commands, member, path, uid};
use sea_query::extension::postgres::PgBinOper;
use sea_query::{Expr, ExprTrait, Query};
use std::io::{self, Write};

pub(super) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    let scoped = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "evidence_sessions"), "r")
        .and_where(session_pin(Expr::col(("r", "id"))))
        .take();
    let permission = path()
        .is_in([
            "/rpc/save_delivery_draft",
            "/rpc/submit_delivery",
            "/rpc/review_delivery",
            "/rpc/confirm_customer_delivery",
        ])
        .and(Expr::exists(scoped));
    let claim_scope = Query::select()
        .column("claim_id")
        .from_as(("private", "evidence_sessions"), "r")
        .and_where(session_pin(Expr::col(("r", "id"))))
        .take();
    let reviewers = Query::select()
        .column("id")
        .from(("private", "evidence_reviewers"))
        .take();
    let lecturer = Query::select()
        .column("lecturer_id")
        .from_as(("private", "evidence_sessions"), "r")
        .and_where(session_pin(Expr::col(("r", "id"))))
        .take();
    let record_in_session = session_pin(Expr::col("session_id"));
    let operations_for_session = Expr::col("actor_id").eq(uid()).and(
        Expr::col("payload")
            .binary(PgBinOper::CastJsonField, "session_id")
            .eq(session()),
    );
    let notifications = member("resource_id", "evidence_write_event", "id")
        .and(Expr::col("kind").is_in([
            "delivery_confirmed",
            "delivery_disputed",
            "delivery_customer_confirmed",
            "delivery_correction_requested",
            "delivery_submitted",
        ]))
        .and(
            Expr::col("user_id")
                .in_subquery(reviewers)
                .or(Expr::col("user_id").in_subquery(lecturer)),
        );
    let audit = Expr::col("actor_id")
        .eq(uid())
        .and(Expr::col("action").is_in([
            "delivery.submit",
            "delivery.confirm",
            "delivery.customer_confirm",
            "delivery.dispute",
            "delivery.request_correction",
        ]))
        .and(session_pin(Expr::col("resource_id")));
    let definitions = [
        (
            "actor",
            "id,active",
            "public.profiles",
            Expr::col("id").eq(uid()).and(Expr::col("active")),
            "select,update(id)",
        ),
        (
            "claim",
            "id",
            "public.job_claims",
            Expr::col("id").in_subquery(claim_scope),
            "select,update(id)",
        ),
        (
            "slot",
            "id",
            "public.assignment_sessions",
            session_pin(Expr::col("id")),
            "select,update(id)",
        ),
        (
            "record",
            "session_id,status,version,draft,latest_submission_id,updated_at",
            "private.delivery_records",
            record_in_session,
            "select,update(status,version,draft,latest_submission_id,updated_at)",
        ),
        (
            "ops",
            "actor_id,request_id,payload,result",
            "private.delivery_operations",
            operations_for_session,
            "select,insert",
        ),
        (
            "sub",
            "id,session_id,revision,lecturer_id,outcome,actual_start,actual_end,time_zone,notes,correction_reason,scheduled_start,scheduled_end",
            "private.delivery_submissions",
            session_pin(Expr::col("session_id")).and(Expr::col("lecturer_id").eq(uid())),
            "select,insert(session_id,revision,lecturer_id,outcome,actual_start,actual_end,time_zone,notes,correction_reason,scheduled_start,scheduled_end)",
        ),
        (
            "event",
            "id,session_id,submission_id,actor_id,action,note",
            "private.delivery_events",
            session_pin(Expr::col("session_id")).and(Expr::col("actor_id").eq(uid())),
            "select,insert(session_id,submission_id,actor_id,action,note)",
        ),
        (
            "notify",
            "user_id,kind,resource_id",
            "public.notifications",
            notifications,
            "insert",
        ),
        (
            "audit",
            "actor_id,action,resource_id,details",
            "public.audit_events",
            audit,
            "insert",
        ),
    ];
    c.install_built("evidence_write_", permission, &definitions)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evidence_writes_keep_session_pin_and_recipient_scope() {
        let mut output = Vec::new();
        let mut c = Commands::new(&mut output, Some("reader_fixture"));
        commands(&mut c).unwrap();
        let sql = String::from_utf8(output).unwrap();
        for path in [
            "/rpc/save_delivery_draft",
            "/rpc/submit_delivery",
            "/rpc/review_delivery",
            "/rpc/confirm_customer_delivery",
        ] {
            assert!(sql.contains(path));
        }
        assert!(sql.contains("evidence_sessions"));
        assert!(sql.contains("delivery_operations"));
        assert!(sql.contains("luminovia.evidence_id"));
        assert!(sql.contains(r#""payload" ->> 'session_id'"#));
        assert!(sql.contains("evidence_reviewers"));
        assert!(sql.contains("delivery.request_correction"));
        assert!(sql.contains("insert(session_id,revision,lecturer_id,outcome,actual_start,actual_end,time_zone,notes,correction_reason,scheduled_start,scheduled_end)"));
    }
}
