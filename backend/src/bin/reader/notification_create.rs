//! The queue writer sees only notices inserted by the source command, in
//! the same transaction. Device endpoints and auth secrets are never projected.
use super::commands::{Commands, Definition, current_change, setting, setting_uuid};
use luminovia_backend::invoice_repository::mail_worker::{RelayChannel, reminder_signature};
use sea_query::{Expr, ExprTrait, Func, JoinType, Query};
use std::io::{self, Write};

pub(super) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    let gate = Expr::custom_keyword("CURRENT_USER")
        .eq("authenticated")
        .and(setting("request.method").eq("POST"))
        .and(exists(
            "private",
            "reader_installation",
            Expr::col("edition").eq("internal"),
        ))
        .and(
            Expr::from(
                Func::cust("NULLIF")
                    .arg(setting("luminovia.notice_ids"))
                    .arg(""),
            )
            .is_not_null(),
        );
    // Each INSERT ... RETURNING is already constrained by its source view.
    // The returned keys must also belong to a row version written by this
    // transaction. A savepoint can own a child XID with its own exclusive lock.
    let notice_ids = Expr::from(
        Func::cust("pg_catalog.string_to_array")
            .arg(
                Func::cust("NULLIF")
                    .arg(setting("luminovia.notice_ids"))
                    .arg(""),
            )
            .arg(","),
    )
    .cast_as("uuid[]");
    let origin = setting("luminovia.notice_origin");
    let mut sources = sea_query::CaseStatement::new();
    for (name, table) in [
        ("invoice", "billing_notices"),
        ("claim", "allocate_notices"),
        ("contract", "contract_notice"),
        ("proposal", "proposal_notifications"),
        ("correction", "correct_notify"),
        ("progress", "progress_make_notice"),
        ("release", "release_write_notices"),
        ("closed", "handoff_close_notice"),
        ("handoff", "handoff_write_notices"),
        ("appeal", "appeal_write_notifications"),
        ("lifecycle", "lifecycle_notices"),
        ("chat", "chat_write_notices"),
        ("forum", "forum_new_notice"),
        ("announcement", "assist_edit_notifications"),
        ("task", "work_edit_notice"),
        ("invitation", "invite_notice"),
        ("manager", "receipt_to_manager"),
    ] {
        sources = sources.case(origin.clone().eq(name), source_notice(table));
    }
    let source_match: Expr = sources.finally(false).into();
    let rows = Expr::col(("n", "id"))
        .eq(sea_query::extension::postgres::PgFunc::any(notice_ids))
        .and(Expr::col(("n", "resource_id")).eq(setting_uuid("luminovia.notice_resource")))
        .and(Expr::col(("n", "kind")).eq(setting("luminovia.notice_kind")))
        .and(
            Expr::col(("n", "created_at"))
                .eq(Expr::from(Func::cust("pg_catalog.transaction_timestamp"))),
        )
        .and(current_change("n"))
        .and(source_match)
        .and(Expr::col(("n", "kind")).is_in([
            "invoice_approved",
            "invoice_rejected",
            "invoice_cancelled",
            "invoice_paid",
            "invoice_fully_credited",
            "payment_received",
            "invoice_review_requested",
            "claim_confirmed",
            "claim_cancelled",
            "contract_available",
            "assignment_change",
            "calendar_invitation",
            "job_reopened",
            "substitution_closed",
            "substitution_proposed",
            "forum_reply",
            "chat_message",
            "portal_announcement",
            "task_assigned",
        ]));

    let preference_source = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "native_notice_rows"), "n")
            .join_as(
                JoinType::InnerJoin,
                ("public", "profiles"),
                "a",
                Expr::col(("a", "id"))
                    .equals(("n", "user_id"))
                    .and(Expr::col(("a", "active"))),
            )
            .and_where(Expr::col(("n", "user_id")).equals(("p", "user_id")))
            .take(),
    );

    let delivery_source = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "native_notice_preferences"), "p")
            .join_as(
                JoinType::InnerJoin,
                ("auth", "users"),
                "u",
                Expr::col(("u", "id"))
                    .equals(("p", "user_id"))
                    .and(Expr::col(("u", "email_confirmed_at")).is_not_null()),
            )
            .and_where(Expr::col(("p", "user_id")).equals(("d", "user_id")))
            .take(),
    );
    let devices = Expr::col("active")
        .and(Expr::col("expires_at").gt(Expr::from(Func::cust("now"))))
        .and(exists(
            "private",
            "push_configuration",
            Expr::col("singleton").and(Expr::col("enabled")),
        ))
        .and(
            Expr::col("user_id").in_subquery(
                Query::select()
                    .column("user_id")
                    .from(("private", "native_notice_preferences"))
                    .take(),
            ),
        );
    let email = outbox_scope(
        "native_notice_delivery",
        "d",
        Expr::col(("o", "notification_id"))
            .equals(("n", "id"))
            .and(Expr::col(("n", "created_at")).equals(("o", "occurrence_at")))
            .and(
                Expr::col(("o", "assignment_change_state"))
                    .is_null()
                    .or(Expr::col(("n", "kind")).eq("assignment_change")),
            ),
    );
    let push = outbox_scope(
        "native_notice_devices",
        "s",
        Expr::col(("o", "notification_id"))
            .equals(("n", "id"))
            .and(Expr::col(("n", "created_at")).equals(("o", "occurrence_at")))
            .and(Expr::col(("o", "subscription_id")).equals(("s", "id")))
            .and(Expr::col(("o", "subscription_generation")).equals(("s", "consent_generation"))),
    );

    let definitions: [Definition<Expr>; 6] = [
        (
            "rows",
            "id,user_id,resource_id,kind,created_at",
            "public.notifications n",
            rows,
            "select",
        ),
        (
            "preferences",
            "user_id,case when current_setting('luminovia.notice_kind',true) in ('assignment_change','calendar_invitation') then events end as events,
           case when current_setting('luminovia.notice_origin',true) in ('invoice','manager') then invoices end as invoices,
           case when current_setting('luminovia.notice_kind',true)='chat_message' then chat end as chat,
           case when current_setting('luminovia.notice_kind',true)='forum_reply' then forum end as forum,
           case when current_setting('luminovia.notice_kind',true) in ('job_reopened','portal_announcement') then job_updates end as job_updates,
           case when current_setting('luminovia.notice_kind',true)='task_assigned' then reminders end as reminders",
            "private.notification_preferences p",
            preference_source,
            "select",
        ),
        (
            "delivery",
            "user_id,email_enabled,version,exists(select from public.user_roles u where u.user_id=d.user_id
            and u.role in ('owner','admin','management','lecturer','senior_lecturer','client')) operational",
            "private.delivery_preferences d",
            delivery_source,
            "select",
        ),
        (
            "devices",
            "id,user_id,consent_generation",
            "private.push_subscriptions",
            devices,
            "select",
        ),
        (
            "email",
            "notification_id,occurrence_at,assignment_change_state",
            "private.notification_email_outbox o",
            email,
            "insert(notification_id,occurrence_at,assignment_change_state)",
        ),
        (
            "push",
            "notification_id,occurrence_at,subscription_id,subscription_generation",
            "private.notification_push_outbox o",
            push,
            "insert(notification_id,occurrence_at,subscription_id,subscription_generation)",
        ),
    ];
    c.install_built("native_notice_", gate, &definitions)
}

fn exists(schema: &'static str, table: &'static str, predicate: Expr) -> Expr {
    Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from((schema, table))
            .and_where(predicate)
            .take(),
    )
}

fn source_notice(table: &'static str) -> Expr {
    Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", table), "src")
            .and_where(Expr::col(("src", "id")).equals(("n", "id")))
            .take(),
    )
}

fn outbox_scope(
    recipient_table: &'static str,
    recipient_alias: &'static str,
    predicate: Expr,
) -> Expr {
    Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "native_notice_rows"), "n")
            .join_as(
                JoinType::InnerJoin,
                ("private", recipient_table),
                recipient_alias,
                Expr::col((recipient_alias, "user_id")).equals(("n", "user_id")),
            )
            .and_where(predicate)
            .take(),
    )
}

#[test]
fn notification_rows_require_a_current_transaction_change_and_source() {
    use sea_query::PostgresQueryBuilder;

    let statement = Query::select()
        .expr(Expr::val(1))
        .from_as(("public", "notifications"), "n")
        .and_where(current_change("n"))
        .and_where(source_notice("billing_notices"))
        .take();
    let sql = statement.to_string(PostgresQueryBuilder);
    assert!(sql.contains("pg_current_xact_id"));
    assert!(sql.contains("pg_locks"));
    assert!(sql.contains("billing_notices"));
}

// Keep each c01753d fingerprint paired with its own typed writer.
pub(super) enum ReminderWrite {
    Insert,
    Deliver(RelayChannel),
}

impl ReminderWrite {
    // The relay installer owns the view marker. A setting alone cannot
    // claim a reminder handoff, even when a caller assumes the service role.
    pub(super) fn gate(self) -> String {
        let (prior, current) = match self {
            Self::Insert => (
                "e75821d406b5d8ab32a366400dd0da2ae20afacb30610989c9c0789f47735533",
                reminder_signature(),
            ),
            Self::Deliver(channel) => {
                let prior = match channel {
                    RelayChannel::Email => {
                        "550c36a4a4810dc5e2566ca85016292e7b859c735857238bc577c1bd2576da55"
                    }
                    RelayChannel::Push => {
                        "bdd69587175863427262ece95a955270d876df35841becbea588705ffe35bf38"
                    }
                };
                (prior, channel.signature())
            }
        };
        let fingerprint = super::participant_hooks::worker_fingerprint(&[prior], &[current]);
        format!(
            r#"(case when current_user='service_role'::name
      and current_setting('role',true)='service_role' and pg_trigger_depth()=0
      and current_setting('luminovia.relay_operation',true) in ('refresh_email','refresh_push')
      then obj_description(to_regclass('private.relay_reminder_insert'),'pg_class') collate "C"
         ='Luminovia Rust reminders v1 '||session_user::text and {fingerprint}
      else false end)"#
        )
    }
}

pub(super) fn relay_insert() -> String {
    format!(
        "({} and new.kind in ('task_due','session_reminder','qualification_expiring','contract_expiring'))",
        ReminderWrite::Insert.gate()
    )
}

// Split INSERT from UPDATE so even a nested update to a native batch retains
// the original enqueue semantics. Recognize stock, reminder-only and repeated
// installations. Fail the installer transaction on an unrecognized hook.
pub(super) fn separate_writers(out: &mut impl Write, login: &str) -> io::Result<()> {
    // Legacy installers exposed redacted proposal comparisons to
    // the queue writer. The source command now supplies a typed label.
    writeln!(
        out,
        r#"select 'revoke select on private.native_notice_change from authenticated'
 from pg_class where oid=to_regclass('private.native_notice_change') and relkind='v'
 \gexec"#
    )?;
    let relay = relay_insert();
    for name in ["queue_notification_email", "queue_notification_push"] {
        let update = format!("{name}_on_refresh");
        let function = format!("EXECUTE FUNCTION private.{name}()");
        let original = format!(
            "CREATE TRIGGER {name} AFTER INSERT OR UPDATE OF created_at ON public.notifications FOR EACH ROW"
        );
        let insert =
            format!("CREATE TRIGGER {name} AFTER INSERT ON public.notifications FOR EACH ROW");
        let refresh = format!(
            "CREATE TRIGGER {update} AFTER UPDATE OF created_at ON public.notifications FOR EACH ROW"
        );
        writeln!(
            out,
            r#"select (case when exists(select from pg_trigger t where t.tgrelid='public.notifications'::regclass
 and t.tgname='{name}' and not t.tgisinternal and t.tgenabled='O' and t.tgfoid=to_regprocedure('private.{name}()')
 and (pg_get_triggerdef(t.oid)=$expected${original} {function}$expected$
 or (obj_description(t.oid,'pg_trigger')='Luminovia Rust channel split v1'
 and starts_with(pg_get_triggerdef(t.oid),$start${original} WHEN $start$))
 or (obj_description(t.oid,'pg_trigger')='Luminovia Rust notification inserts v2'
 and starts_with(pg_get_triggerdef(t.oid),$start${insert} WHEN $start$))))
 and not exists(select from pg_trigger t where t.tgrelid='public.notifications'::regclass and t.tgname='{update}'
 and (t.tgisinternal or t.tgenabled<>'O' or pg_get_triggerdef(t.oid)<>$expected${refresh} {function}$expected$))
 then '{login}' else '' end)::regrole;

{refresh_sql} {function};
{insert_sql}
 when (not coalesce({relay} or session_user='{login}'::name and current_user='authenticated' and pg_trigger_depth()=0 and
 ((current_setting('request.path',true)='/rpc/refresh_my_notifications'
 and new.kind in ('session_reminder','task_due','qualification_expiring','contract_expiring') and new.user_id=auth.uid())
 or (current_setting('luminovia.notice_insert',true)='rust-v1'
 and current_setting('request.method',true)='POST'
 and ((current_setting('luminovia.notice_origin',true)='invoice'
       and new.kind in ('invoice_approved','invoice_rejected','invoice_cancelled','invoice_paid','invoice_fully_credited','payment_received'))
   or (current_setting('luminovia.notice_origin',true)='claim' and new.kind='claim_confirmed')
   or (current_setting('luminovia.notice_origin',true)='contract' and new.kind='contract_available')
   or (current_setting('luminovia.notice_origin',true) in ('proposal','correction') and new.kind='assignment_change')
   or (current_setting('luminovia.notice_origin',true)='release' and new.kind in ('job_reopened','claim_cancelled','assignment_withdrawal_requested','assignment_withdrawal_withdrawn','assignment_withdrawal_approved','assignment_withdrawal_rejected'))
   or (current_setting('luminovia.notice_origin',true)='closed' and new.kind in ('substitution_closed'))
   or (current_setting('luminovia.notice_origin',true)='handoff' and new.kind in ('substitution_closed','substitution_proposed'))
   or (current_setting('luminovia.notice_origin',true)='market' and new.kind in ('replacement_available','replacement_completed'))
   or (current_setting('luminovia.notice_origin',true)='appeal' and new.kind in ('course_assignment_removal_appeal','claim_cancelled'))
   or (current_setting('luminovia.notice_origin',true)='lifecycle' and new.kind in ('job_reopened'))
   or (current_setting('luminovia.notice_origin',true)='chat' and new.kind in ('chat_message'))
   or (current_setting('luminovia.notice_origin',true)='forum' and new.kind in ('forum_reply'))
   or (current_setting('luminovia.notice_origin',true)='feedback' and new.kind in ('course_assignment_feedback'))
   or (current_setting('luminovia.notice_origin',true)='announcement' and new.kind in ('portal_announcement'))
   or (current_setting('luminovia.notice_origin',true) in ('task','progress') and new.kind in ('task_assigned'))
   or (current_setting('luminovia.notice_origin',true)='invitation' and new.kind in ('calendar_invitation'))
   or (current_setting('luminovia.notice_origin',true)='manager' and new.kind in ('invoice_review_requested','invoice_correction_acknowledged','invoice_correction_disputed'))
   or (current_setting('luminovia.notice_origin',true)='teacher' and new.kind in ('invoice_exception_available','invoice_exception_revoked','invoice_series_available','invoice_series_revoked','invoice_correction_proposed','invoice_correction_withdrawn','invoice_correction_repayment_recorded','invoice_correction_repayment_voided')))
 and new.kind=current_setting('luminovia.notice_kind',true)
 and new.resource_id::text=current_setting('luminovia.notice_resource',true))),false))
 {function};
comment on trigger {name} on public.notifications is 'Luminovia Rust notification inserts v2';"#,
            refresh_sql = refresh.replacen("CREATE TRIGGER", "CREATE OR REPLACE TRIGGER", 1),
            insert_sql = insert.replacen("CREATE TRIGGER", "CREATE OR REPLACE TRIGGER", 1)
        )?;
    }
    Ok(())
}

#[test]
fn reminder_gates_keep_their_own_prior_and_dao_signatures() {
    use sha2::{Digest, Sha256};
    for (write, expected) in [
        (
            ReminderWrite::Insert,
            "161fb46fb93b0f0ce93c18bec08b6e4fd5dd5ded660d63df32216e4a148a397b",
        ),
        (
            ReminderWrite::Deliver(RelayChannel::Email),
            "3e3ffda14618a2925d617e897b91f09b94fee10f2428520ef30e22ad2ebfa245",
        ),
        (
            ReminderWrite::Deliver(RelayChannel::Push),
            "b7af211d5f1afac49e94535629f26998fdbce6cae9450033afc313ae2bf6adf6",
        ),
    ] {
        let gate = write.gate();
        let (_, condition) = gate.split_once("||session_user::text and ").unwrap();
        assert_eq!(
            format!("{:x}", Sha256::digest(condition.lines().next().unwrap())),
            expected
        );
    }
}
