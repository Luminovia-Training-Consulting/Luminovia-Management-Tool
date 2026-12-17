//! Only the signed command login running one of the compiled, dual-write
//! statements can use this insert-only projection. The original source view
//! still checks the exact route, actor, entitlement and resource. Every other
//! caller, nested trigger, worker and non-migrated operation keeps its hook.
#[path = "activity_facts_dao.rs"]
mod dao;
use super::commands::{Commands, uid};
use sea_query::{BinOper, Expr, ExprTrait, Func};
#[path = "worker_transitions.rs"]
pub(super) mod worker_transitions;
use crate::activity_wire::*;
use dao::gate;
use std::io::{self, Write};

struct Hook {
    table: &'static str,
    event: &'static str,
    name: &'static str,
    routine: &'static str,
    digest: &'static str,
    statements: &'static [&'static str],
}

const STATE: &str = "capture_activity_state";
const STATE_HASH: &str = "0f99bb489f2a803503c78c2901521b0ef6ea8dacd3c18a3a54c7d4ffa74602c3";
const ACCOUNT: &str = "capture_account_request_activity";
const ACCOUNT_HASH: &str = "ba61b7175dc68366e2c3abf62909adafc28d112f1159a591970e0c779cc99896";

const HOOKS: &[Hook] = &[
    Hook {
        table: "account_creation_requests",
        event: "INSERT OR UPDATE OF status",
        name: ACCOUNT,
        routine: ACCOUNT,
        digest: ACCOUNT_HASH,
        statements: &[CREATE_ACCOUNT],
    },
    Hook {
        table: "academy_account_requests",
        event: "INSERT OR UPDATE OF status, delivery_rejected",
        name: ACCOUNT,
        routine: ACCOUNT,
        digest: ACCOUNT_HASH,
        statements: &[INVITE],
    },
    Hook {
        table: "company_participant_invitation_dispatches",
        event: "INSERT OR UPDATE OF status",
        name: ACCOUNT,
        routine: ACCOUNT,
        digest: ACCOUNT_HASH,
        statements: &[DISPATCH, DUPLICATE],
    },
    Hook {
        table: "mail_configuration_audit",
        event: "INSERT",
        name: "capture_mail_activity",
        routine: "capture_mail_activity",
        digest: "4df2003dba81b24af6cfbed8d8462dd6dd8231f4519514504a182f7ca4e6eb37",
        statements: &[SMTP, IMAP, SAVE_MAIL],
    },
    Hook {
        table: "table_import_receipts",
        event: "INSERT",
        name: "administration_activity_import",
        routine: "capture_import_activity",
        digest: "4da1fa537094c45a974a734292c1ede6708f34226fd5f23784ba55e4485a28df",
        statements: &[IMPORT],
    },
    Hook {
        table: "course_attendance_audit",
        event: "INSERT",
        name: "administration_activity_attendance",
        routine: "capture_attendance_activity",
        digest: "2ab0e5054e2b0b90758122a6a29a3875c68c1100e67a14d69e5ab75c8abf9494",
        statements: &[MARK, WORKSPACE_ATTENDANCE],
    },
    Hook {
        table: "course_closeout_reviews",
        event: "INSERT OR DELETE OR UPDATE",
        name: "administration_activity_course_closeout",
        routine: STATE,
        digest: STATE_HASH,
        statements: &[REVIEW],
    },
    Hook {
        table: "course_start_policies",
        event: "INSERT OR DELETE OR UPDATE OF responsible_user_id, backup_user_id",
        name: "administration_activity_course_start",
        routine: STATE,
        digest: STATE_HASH,
        statements: &[START_POLICY],
    },
    Hook {
        table: "course_readiness_settings",
        event: "INSERT OR DELETE OR UPDATE",
        name: "administration_activity_course_readiness",
        routine: STATE,
        digest: STATE_HASH,
        statements: &[
            CONFIRM_INSERT,
            CONFIRM_UPDATE,
            SETTINGS_INSERT,
            SETTINGS_UPDATE,
            CORRECT_INSERT,
            CORRECT_UPDATE,
            REPLAN_INSERT,
            REPLAN_UPDATE,
        ],
    },
    Hook {
        table: "course_preparation_items",
        event: "INSERT OR DELETE OR UPDATE",
        name: "administration_activity_course_preparation",
        routine: STATE,
        digest: STATE_HASH,
        statements: &[COPY_TASK, ADD_TASK, CHANGE_TASK],
    },
    Hook {
        table: "course_resources",
        event: "INSERT OR DELETE OR UPDATE OF removed_at",
        name: "administration_activity_course_resources",
        routine: STATE,
        digest: STATE_HASH,
        statements: &[FILE, PLAN, IMPORT_FILE, PUBLISH, SHARE, WITHDRAW, REMOVE],
    },
];

pub(crate) fn trigger_pins() -> Vec<(String, String, String, String)> {
    HOOKS
        .iter()
        .map(|h| {
            (
                format!("private.{}", h.table),
                h.name.to_owned(),
                h.routine.to_owned(),
                h.digest.to_owned(),
            )
        })
        .collect()
}

fn replacements(table: &str) -> &'static [&'static str] {
    match table {
        "table_import_receipts" => {
            luminovia_backend::invoice_repository::import_receipt_signatures()
        }
        "course_preparation_items" | "course_attendance_audit" | "course_resources" => {
            luminovia_backend::invoice_repository::workspace_state_statements(table)
        }
        "account_creation_requests"
        | "academy_account_requests"
        | "company_participant_invitation_dispatches" => {
            luminovia_backend::invoice_repository::invitation_state_statements(table)
        }
        "mail_configuration_audit" => {
            luminovia_backend::invoice_repository::mail_state_statements()
        }
        "course_closeout_reviews" => luminovia_backend::invoice_repository::closeout_statements(),
        _ => luminovia_backend::invoice_repository::readiness_state_statements(table),
    }
}
fn active(hook: &Hook) -> impl Iterator<Item = &'static str> + '_ {
    hook.statements
        .iter()
        .copied()
        .filter(|stmt| {
            !matches!(
                *stmt,
                REVIEW
                    | START_POLICY
                    | SETTINGS_INSERT
                    | SETTINGS_UPDATE
                    | CREATE_ACCOUNT
                    | INVITE
                    | DISPATCH
                    | DUPLICATE
                    | SMTP
                    | IMAP
                    | SAVE_MAIL
            )
        })
        .chain(
            luminovia_backend::invoice_repository::course_state_statements(hook.table)
                .iter()
                .copied(),
        )
        .chain(replacements(hook.table).iter().copied())
        .chain(
            [
                luminovia_backend::invoice_repository::JobCommand::Correct.signature(),
                luminovia_backend::invoice_repository::JobCommand::UpdateCorrect.signature(),
                luminovia_backend::invoice_repository::JobCommand::Replan.signature(),
                luminovia_backend::invoice_repository::JobCommand::UpdateReplan.signature(),
            ]
            .into_iter()
            .filter(|_| hook.table == "course_readiness_settings"),
        )
        .chain(
            (hook.table == "course_resources")
                .then(luminovia_backend::invoice_repository::material_statements)
                .into_iter()
                .flatten(),
        )
}

fn command_gate(statements: impl Iterator<Item = &'static str>) -> Expr {
    Expr::custom_keyword("CURRENT_USER")
        .eq(Expr::val("authenticated").cast_as("name"))
        .and(Expr::from(Func::cust("pg_catalog.pg_trigger_depth")).eq(0))
        .and(
            Expr::from(Func::cust("pg_catalog.current_query"))
                .binary(BinOper::Custom("COLLATE"), Expr::col("C"))
                .is_in(statements),
        )
}

pub(super) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    c.install_built(
        "state_activity_",
        command_gate(HOOKS.iter().flat_map(active)),
        &[(
            "event",
            "actor_id,action,resource_id",
            "private.administration_activity",
            Expr::col("actor_id").eq(uid()),
            "insert(actor_id,action,resource_id)",
        )],
    )
}

#[test]
fn command_gate_keeps_exact_signature_and_trigger_depth() {
    let source = "select 'value'\nfrom private.scoped";
    let (sql, values) = sea_query::Query::select()
        .expr(command_gate([source].into_iter()))
        .build(sea_query::PostgresQueryBuilder);
    assert!(sql.contains(r#"COLLATE "C""#));
    assert!(sql.contains("pg_catalog.pg_trigger_depth() = $2"));
    assert_eq!(
        values.0,
        vec!["authenticated".into(), 0.into(), source.into()]
    );
}

pub(super) fn install(out: &mut impl Write, login: &str) -> io::Result<()> {
    // Compare normalized DDL on a transaction-local probe on the locked source.
    // An unknown body, WHEN clause, disabled trigger or different login aborts
    // installation. Matching a version comment alone is not sufficient.
    for h in HOOKS {
        if worker_transitions::paired(out, login, h)? {
            continue;
        }
        let Hook {
            table,
            event,
            name,
            routine,
            digest,
            statements,
        } = h;
        let handled = gate(active(h));
        // The previous release already used typed settings writes but still
        // performed attendance confirmations through the original commands.
        let readiness_before = (*table == "course_readiness_settings").then(|| {
            gate(
                statements
                    .iter()
                    .copied()
                    .filter(|s| !matches!(*s, SETTINGS_INSERT | SETTINGS_UPDATE))
                    .chain(replacements(table).iter().copied()),
            )
        });
        let migrating = !replacements(table).is_empty()
            || !luminovia_backend::invoice_repository::course_state_statements(table).is_empty();
        let migrating_prior = migrating.then(|| gate(statements.iter().copied()));
        dao::write_hook_ddl(
            out,
            &dao::HookDdl {
                login,
                table,
                event,
                name,
                routine,
                digest,
                handled: &handled,
                readiness_before: readiness_before.as_deref(),
                migrating_prior: migrating_prior.as_deref(),
            },
        )?;
    }
    Ok(())
}
