//! Only the signed command login running one of the compiled, dual-write
//! statements can use this insert-only projection. The original source view
//! still checks the exact route, actor, entitlement and resource. Every other
//! caller, nested trigger, worker and non-migrated operation keeps its hook.
#[path = "activity_facts_dao.rs"]
mod dao;
use super::commands::{Commands, uid};
use sea_query::{BinOper, Expr, ExprTrait, Func};
pub(super) mod worker_transitions {
    //! The API and two independently installed workers share three journal
    //! sources. An owner marker never grants access by itself. Both the exact
    //! statement and its normal source and destination permissions must pass.
    use super::{ACCOUNT, ACCOUNT_HASH, HOOKS, Hook, STATE, STATE_HASH, gate};
    use crate::participant_hooks::{Trigger, fingerprint, worker_fingerprint};
    use luminovia_backend::invoice_repository::identity_worker::identity_transition_signatures;
    use luminovia_backend::invoice_repository::mail_worker::relay_signatures;

    use crate::participant_hooks::{signed_worker, worker_session};
    use sea_query::{Expr, ExprTrait, Func, JoinType, PostgresQueryBuilder, Query};
    use std::io::{self, Write};

    // SHA-256 of the exact pre-DAO wire statements from c01753d. Scope these
    // to the installer so a worker can never execute a retired command.
    mod prior {
        pub(super) const CREATE_FAILED: &str =
            "cf6e239c065fb09935eacbbb97bf0a20a8afbb1f54f4f6da48e6479a165ba69e";
        pub(super) const RESERVE: &str =
            "fda73b585a2a269bab521049372095d20fe80805702ab39fd0045fae8f83363a";
        pub(super) const FAILED: &str =
            "6cc36ccb1e82ba5555c6c73dca0ed39d2c919aff31ed74fbe999333857a5419d";
        pub(super) const REJECTED: &str =
            "f0560d91a8a0b14f5fbf48f175f127594d7d7b576e5740b908be2adab57ff6ea";
        pub(super) const CREATED: &str =
            "53cee5e3a036d57a7285a7c0513d08495342896884190b5d6fd5a5fb86a167e0";
        pub(super) const INVITED: &str =
            "b425d4a5569867965053f5f680e9fd8d0da40d09bac5b257830035f056720838";
        pub(super) const DISPATCH: &str =
            "f6b1e7bca115e65ff3ad4cb0553732a5ae6e7494410fbf8862e8ff30d68ff515";
        pub(super) const DELIVERED: &str =
            "07a43f4a01aeca4e3cb1ba382bf1e1ff0a0dbd898486a3887839f7944d58ac92";
        pub(super) const EXPIRED: &str =
            "a6086cc1ac2f2978c268c53a09b2a355017cbba21bc8b34960ebef881703cc7d";
        pub(super) const SUPPRESSED: &str =
            "338388cf177a22b70d08ce81a88e71c0fda1faba1cf531686da0fd3618ac595f";
        pub(super) const FINISHED: &str =
            "a2af4e831bb960ccc9546794ac0e03fdc33de51b33861782296af25f4620d782";
        pub(super) const CONNECTION: &str =
            "08c690af50ead98e7129d014e0704f4f8cdb8e06d036737b70fb9934cadb999d";
    }

    const LOGIN: &str = "current_user=session_user";
    const SERVICE: &str =
        "current_user='service_role'::name and current_setting('role',true)='service_role'";
    const IDENTITY: &str = "private.identity_transitions";
    const RELAY: &str = "private.relay_transitions";

    fn pair(table: &str) -> Option<(&'static str, &'static str, &'static [&'static str])> {
        match table {
            "academy_account_requests" => Some((
                IDENTITY,
                LOGIN,
                &[
                    prior::RESERVE,
                    prior::FAILED,
                    prior::REJECTED,
                    prior::CREATED,
                ],
            )),
            "company_participant_invitation_dispatches" => {
                Some((IDENTITY, LOGIN, &[prior::DISPATCH, prior::DELIVERED]))
            }
            "mail_configuration_audit" => Some((RELAY, SERVICE, &[prior::CONNECTION])),
            _ => None,
        }
    }
    /// Each paired source accepts its original trigger, the precisely reproduced
    /// v1 API-only trigger or its own exact paired form. Option order is immaterial.
    pub(super) fn paired(out: &mut impl Write, login: &str, h: &Hook) -> io::Result<bool> {
        let Some((worker, role, queries)) = pair(h.table) else {
            return Ok(false);
        };
        let Hook {
            table,
            event,
            name,
            routine,
            digest,
            statements,
        } = h;
        let original_gate = gate(statements.iter().copied());
        let active = super::active(h).collect::<Vec<_>>();
        let api = fingerprint(&active);
        let old_worker = worker_fingerprint(queries, &[]);
        let next = identity_transition_signatures(table);
        let new_worker = if *table == "mail_configuration_audit" {
            worker_fingerprint(queries, &[relay_signatures().connection])
        } else if next.is_empty() {
            old_worker.clone()
        } else {
            fingerprint(next)
        };
        let render = |api: String, worker_queries: &str| {
            format!("after {event} on private.{table} for each row when ((pg_trigger_depth()=0 and case
 when current_user='authenticated'::name and {api} then
 obj_description(to_regclass('private.journal_event'),'pg_class') collate \"C\"='Luminovia Rust audit producer v1 '||session_user::text
 when {role} and {worker_queries} then
 obj_description(to_regclass('{worker}'),'pg_class') collate \"C\"='Luminovia Rust audit producer v1 '||session_user::text
 else false end) is not true) execute function private.{routine}()")
        };
        let handler = render(api.clone(), &new_worker);
        let prior = render(fingerprint(statements), &old_worker);
        // Accept the last mail-worker release with the active API signatures.
        let prior_worker = render(api.clone(), &old_worker);
        // The previous mail release already used the bound settings receipt,
        // with the original SMTP/IMAP signatures for test requests.
        let mixed = if *table == "mail_configuration_audit" {
            render(
                fingerprint(&[statements[0], statements[1], active[2]]),
                &old_worker,
            )
        } else {
            render(api, &old_worker)
        };
        let journal = Func::cust("pg_catalog.to_regclass").arg("private.journal_event");
        let description = Func::cust("pg_catalog.obj_description")
            .arg(journal)
            .arg("pg_class");
        let owner = Func::cust("pg_catalog.substring")
            .arg(description)
            .arg("^Luminovia Rust audit producer v1 ([a-z_][a-z0-9_]{0,62})$");
        let state_api = Query::select()
            .expr_as(
                Func::coalesce([Expr::from(owner), Expr::val(login)]),
                "state_api",
            )
            .to_string(PostgresQueryBuilder);
        let relation = format!("private.{table}");
        let original = format!(
            "CREATE TRIGGER {name} AFTER {event} ON {relation} FOR EACH ROW EXECUTE FUNCTION private.{routine}()"
        );
        let mut probe = crate::trigger_verification::verified_probe(
            &relation,
            name,
            routine,
            &original,
            [
                "luminovia_state_v1",
                "luminovia_state_mixed",
                "luminovia_state_prior",
                "luminovia_state_legacy_worker",
                "luminovia_state_next",
            ],
        );
        let body = Func::cust("pg_catalog.pg_get_functiondef").arg(Expr::col(("t", "tgfoid")));
        probe.and_where(crate::trigger_catalogue::signature_hash(body.into()).eq(*digest));
        let verification = crate::trigger_verification::role_check(login, Expr::exists(probe));
        writeln!(
            out,
            r#"{state_api} \gset
create trigger luminovia_state_v1 after {event} on private.{table} for each row
 when ((session_user=:'state_api'::name and {original_gate}) is not true) execute function private.{routine}();
create trigger luminovia_state_mixed {mixed};
create trigger luminovia_state_prior {prior};
create trigger luminovia_state_legacy_worker {prior_worker};
create trigger luminovia_state_next {handler};
{verification};
drop trigger luminovia_state_v1 on private.{table};
drop trigger luminovia_state_mixed on private.{table};
drop trigger luminovia_state_prior on private.{table};
drop trigger luminovia_state_legacy_worker on private.{table};
drop trigger luminovia_state_next on private.{table};
create or replace trigger {name} {handler};
comment on trigger {name} on private.{table} is 'Luminovia Rust scoped administration activity v2';"#
        )?;
        Ok(true)
    }

    pub(crate) fn install(out: &mut impl Write, login: &str, mail: bool) -> io::Result<()> {
        let (view, role, grantee, scope, labels, queries) = if mail {
            (
                RELAY,
                SERVICE,
                "service_role".to_owned(),
                "relay_scope",
                &[
                    "mail.delivery_accepted",
                    "mail.delivery_failed",
                    "mail.delivery_suppressed",
                    "mail.delivery_uncertain",
                    "mail.smtp_tested",
                    "mail.imap_tested",
                ][..],
                &[
                    prior::FINISHED,
                    prior::SUPPRESSED,
                    prior::EXPIRED,
                    prior::CONNECTION,
                ][..],
            )
        } else {
            (
                IDENTITY,
                LOGIN,
                format!(r#""{login}""#),
                "identity_scope",
                &[
                    "account.creation_failed",
                    "account.invitation.reserved",
                    "account.invitation.sent",
                    "account.invitation.failed",
                    "invitation.delivery_rejected",
                ][..],
                &[prior::CREATE_FAILED, prior::INVITED][..],
            )
        };
        let mut signed = Vec::new();
        if mail {
            signed.extend(relay_signatures().email);
            signed.push(relay_signatures().connection);
        } else {
            signed.extend_from_slice(identity_transition_signatures("account_creation_requests"));
            signed.extend_from_slice(identity_transition_signatures("invitation_requests"));
            signed.extend_from_slice(identity_transition_signatures("academy_account_requests"));
            signed.extend_from_slice(identity_transition_signatures(
                "company_participant_invitation_dispatches",
            ));
        }
        let scope = Query::select().expr(1).from(("private", scope)).take();
        let rows = Query::select()
            .columns(["actor_id", "action", "resource_id"])
            .from(("private", "administration_activity"))
            .and_where(worker_session(login, mail))
            .and_where(Expr::from(Func::cust("pg_catalog.pg_trigger_depth")).eq(0))
            .and_where(signed_worker(queries, &signed))
            .and_where(Expr::col("action").is_in(labels.iter().copied()))
            .and_where(Expr::exists(scope))
            .to_string(PostgresQueryBuilder);
        crate::delivery_events::verify_activity(out, login)?;
        writeln!(
            out,
            r#"create or replace view {view} with(security_barrier=true) as
 {rows} with local check option;
 revoke all on {view} from public,anon,authenticated,service_role;
 grant insert(actor_id,action,resource_id) on {view} to {grantee};"#
        )?;
        crate::audit_producers::mark(out, view, login)?;
        for h in HOOKS
            .iter()
            .filter(|h| pair(h.table).is_some_and(|(v, _, _)| v == view))
        {
            paired(out, login, h)?;
        }
        if !mail {
            let dispatch = Query::select()
                .columns([("d", "id"), ("d", "actor_id")])
                .from_as(
                    ("private", "company_participant_invitation_dispatches"),
                    "d",
                )
                .join_as(
                    JoinType::InnerJoin,
                    ("private", "identity_scope"),
                    "s",
                    Expr::col(("s", "request_id"))
                        .equals(("d", "id"))
                        .and(Expr::col(("s", "op")).is_in(["claim", "dispatch"])),
                )
                .and_where(worker_session(login, false))
                .and_where(signed_worker(
                    &[],
                    identity_transition_signatures("company_participant_invitation_dispatches"),
                ))
                .to_string(PostgresQueryBuilder);
            writeln!(
                out,
                r#"create or replace view private.identity_dispatch_origin with(security_barrier=true) as
 {dispatch};
 revoke all on private.identity_dispatch_origin from public,anon,authenticated,service_role;
 grant select on private.identity_dispatch_origin to "{login}";"#
            )?;
        }
        let mut triggers = Vec::new();
        if mail {
            triggers.push((
                "private.notification_email_outbox",
                "AFTER UPDATE OF state",
                "administration_activity_mail_outcome",
                STATE,
                STATE_HASH,
                worker_fingerprint(
                    &[prior::FINISHED, prior::SUPPRESSED, prior::EXPIRED],
                    &relay_signatures().email,
                ),
            ));
        } else {
            triggers.push((
                "private.account_creation_requests",
                "AFTER UPDATE OF status",
                "administration_activity_failed_account",
                STATE,
                STATE_HASH,
                worker_fingerprint(
                    &[prior::CREATE_FAILED],
                    &[identity_transition_signatures("account_creation_requests")[0]],
                ),
            ));
            triggers.push((
                "public.invitation_requests",
                "AFTER UPDATE OF delivery_rejected",
                ACCOUNT,
                ACCOUNT,
                ACCOUNT_HASH,
                worker_fingerprint(
                    &[prior::INVITED],
                    &[identity_transition_signatures("invitation_requests")[0]],
                ),
            ));
        }
        for (table, event, name, function, digest, signed) in triggers {
            Trigger {
                table,
                event,
                name,
                function,
                digest,
                args: "",
                original: "",
            }
            .install(out, login, &format!("{role} and {signed}"))?;
        }
        Ok(())
    }

    #[test]
    fn transition_views_keep_the_exact_c01753d_writer_lists() {
        use sha2::{Digest, Sha256};
        for (mail, expected) in [
            (
                false,
                "57abbc75373f432c2f7165721eb75e3015528d1798596ebbebd15cb7331823d6",
            ),
            (
                true,
                "7a32d68a958fd54c6e0cc103cdd5fc270940ef7d9f4f439b7177396f30a08e22",
            ),
        ] {
            let mut out = Vec::new();
            install(&mut out, "worker_login", mail).unwrap();
            let ddl = String::from_utf8(out).unwrap();
            let view = if mail { RELAY } else { IDENTITY };
            let (_, definition) = ddl
                .split_once(&format!("create or replace view {view} with"))
                .unwrap();
            // Recreate only the historical wire encoding of the ordered pins.
            let (prefix, _) = definition.split_once(" AND \"action\" IN ").unwrap();
            let pins = prefix
                .split_once("'hex') IN (")
                .unwrap()
                .1
                .strip_suffix(')')
                .unwrap();
            let gate = format!(
                "encode(sha256(convert_to(current_query(),'UTF8')),'hex') in ({})",
                pins.replace(", ", ",")
            );
            assert_eq!(
                luminovia_backend::hex::encode_lower(&Sha256::digest(gate)),
                expected,
                "{view}"
            );
        }
    }
}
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
