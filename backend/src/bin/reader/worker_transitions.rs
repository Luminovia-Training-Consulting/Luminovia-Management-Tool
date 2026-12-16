//! The API and two independently installed workers share three journal
//! sources. An owner marker never grants access by itself. Both the exact
//! statement and its normal source and destination permissions must pass.
use super::{ACCOUNT, ACCOUNT_HASH, HOOKS, Hook, STATE, STATE_HASH, gate};
use crate::participant_hooks::{Trigger, fingerprint};
use luminovia_backend::invoice_repository::identity_worker::identity_transition_signatures;
use luminovia_backend::invoice_repository::mail_worker::relay_signatures;
use luminovia_backend::worker_transitions as sql;
use std::io::{self, Write};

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
            &[sql::RESERVE, sql::FAILED, sql::REJECTED, sql::CREATED],
        )),
        "company_participant_invitation_dispatches" => {
            Some((IDENTITY, LOGIN, &[sql::DISPATCH, sql::DELIVERED]))
        }
        "mail_configuration_audit" => Some((RELAY, SERVICE, &[sql::CONNECTION])),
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
    let old_worker = fingerprint(queries);
    let next = identity_transition_signatures(table);
    let new_worker = if *table == "mail_configuration_audit" {
        fingerprint(&[sql::CONNECTION, relay_signatures().connection])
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
    writeln!(
        out,
        r#"select coalesce(substring(obj_description(to_regclass('private.journal_event'),'pg_class')
 from '^Luminovia Rust audit producer v1 ([a-z_][a-z0-9_]{{0,62}})$'),'{login}') as state_api \gset
create trigger luminovia_state_v1 after {event} on private.{table} for each row
 when ((session_user=:'state_api'::name and {original_gate}) is not true) execute function private.{routine}();
create trigger luminovia_state_mixed {mixed};
create trigger luminovia_state_prior {prior};
create trigger luminovia_state_legacy_worker {prior_worker};
create trigger luminovia_state_next {handler};
select (case when exists(select from pg_trigger t where t.tgrelid='private.{table}'::regclass and t.tgname='{name}'
 and t.tgenabled='O' and not t.tgisinternal and t.tgfoid='private.{routine}()'::regprocedure
 and encode(sha256(convert_to(pg_get_functiondef(t.tgfoid),'UTF8')),'hex')='{digest}'
 and (pg_get_triggerdef(t.oid)=$original$CREATE TRIGGER {name} AFTER {event} ON private.{table} FOR EACH ROW EXECUTE FUNCTION private.{routine}()$original$
 or exists(select from pg_trigger p where p.tgrelid=t.tgrelid and p.tgname in('luminovia_state_v1','luminovia_state_mixed','luminovia_state_prior','luminovia_state_legacy_worker','luminovia_state_next')
 and pg_get_triggerdef(t.oid)=replace(pg_get_triggerdef(p.oid),'CREATE TRIGGER '||p.tgname||' ','CREATE TRIGGER {name} '))))
 then '{login}' else '' end)::regrole;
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
            "('mail.delivery_accepted','mail.delivery_failed','mail.delivery_suppressed','mail.delivery_uncertain','mail.smtp_tested','mail.imap_tested')",
            &[
                sql::FINISHED,
                sql::SUPPRESSED,
                sql::EXPIRED,
                sql::CONNECTION,
            ][..],
        )
    } else {
        (
            IDENTITY,
            LOGIN,
            format!(r#""{login}""#),
            "identity_scope",
            "('account.creation_failed','account.invitation.reserved','account.invitation.sent','account.invitation.failed','invitation.delivery_rejected')",
            &[sql::CREATE_FAILED, sql::INVITED][..],
        )
    };
    let mut signed = queries.to_vec();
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
    let signature = fingerprint(&signed);
    crate::delivery_events::verify_activity(out, login)?;
    writeln!(
        out,
        r#"create or replace view {view} with(security_barrier=true) as
 select actor_id,action,resource_id from private.administration_activity where session_user='{login}'::name
 and {role} and pg_trigger_depth()=0 and {signature} and action in {labels} and exists(select from private.{scope})
 with local check option;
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
        let dispatch = fingerprint(identity_transition_signatures(
            "company_participant_invitation_dispatches",
        ));
        writeln!(
            out,
            r#"create or replace view private.identity_dispatch_origin with(security_barrier=true) as
 select d.id,d.actor_id from private.company_participant_invitation_dispatches d
 join private.identity_scope s on s.request_id=d.id and s.op in('claim','dispatch')
 where session_user='{login}'::name and current_user=session_user and {dispatch};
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
            fingerprint(&[
                sql::FINISHED,
                sql::SUPPRESSED,
                sql::EXPIRED,
                relay_signatures().email[0],
                relay_signatures().email[1],
                relay_signatures().email[2],
            ]),
        ));
    } else {
        triggers.push((
            "private.account_creation_requests",
            "AFTER UPDATE OF status",
            "administration_activity_failed_account",
            STATE,
            STATE_HASH,
            fingerprint(&[sql::CREATE_FAILED,identity_transition_signatures("account_creation_requests")[0]]),
        ));
        triggers.push((
            "public.invitation_requests",
            "AFTER UPDATE OF delivery_rejected",
            ACCOUNT,
            ACCOUNT,
            ACCOUNT_HASH,
            fingerprint(&[sql::INVITED,identity_transition_signatures("invitation_requests")[0]]),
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
