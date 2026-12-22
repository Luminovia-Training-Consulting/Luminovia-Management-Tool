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
