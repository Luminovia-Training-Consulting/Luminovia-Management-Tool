//! Shared offline installer for independently provisioned audit producers.
//! Each scope is installed in its existing owner transaction. A fixed trigger
//! can support any subset of them without copying another login's grants.
use luminovia_backend::admin_activity as sql;
use sha2::{Digest, Sha256};
use std::io::{self, Write};

const DIRECT: &str = "current_user=session_user";
const SERVICE: &str =
    "current_user='service_role'::name and current_setting('role',true)='service_role'";
const AUTH: &str = "current_user='authenticated'::name";

/// The named owner-managed view records which dedicated login was installed.
/// A missing view or marker leaves the source trigger in charge. The marker
/// grants no access. Source and destination recheck the literal login and SQL.
pub(super) struct Producer {
    view: &'static str,
    role: &'static str,
    statements: &'static [&'static str],
    pins: &'static [&'static str],
}

macro_rules! producers {
    ($($key:ident => ($view:literal, $role:ident, [$($q:expr),*] $(, [$($pin:expr),*])?),)+) => {
        $(pub(super) const $key: Producer = Producer {
            view: $view, role: $role, statements: &[$($q),*], pins: &[$($($pin),*)?],
        };)+
        const WORKERS: &[Producer] = &[$($key),+];
    }
}

producers! {
    IDENTITY => ("private.identity_journal_event", DIRECT, [sql::IDENTITY]),
    INTEGRATION => ("private.ciw_journal_event", SERVICE, [sql::INTEGRATION]),
    REVIEW => ("private.deletion_journal_event", DIRECT, []),
    REMOVAL => ("private.removal_journal_event", DIRECT, [sql::ASSIGNMENT]),
    PUBLICATION => ("portal_publication.journal_event", DIRECT, [sql::PUBLICATION]),
    FILES => ("private.file_worker_scan_audit", SERVICE, [], [sql::FILE_SCAN_SHA256, sql::LEARNING_SCAN_SHA256]),
    BILLING => ("private.billing_worker_audit", SERVICE, [], [sql::BILLING_SCAN_SHA256]),
    LAUNCH => ("private.lw_audit", SERVICE, [], [sql::STAGED_SHA256]),
}

fn signature<'a>(queries: impl Iterator<Item = &'a str>) -> String {
    signature_with_pins(&[], queries)
}

fn signature_with_pins<'a>(
    pins: &[&'static str],
    queries: impl Iterator<Item = &'a str>,
) -> String {
    let hashes = pins
        .iter()
        .map(|hash| {
            assert!(hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()));
            format!("'{hash}'")
        })
        .chain(queries.map(|q| format!("'{:x}'", Sha256::digest(q.as_bytes()))))
        .collect::<Vec<_>>()
        .join(",");
    format!("encode(sha256(convert_to(current_query(),'UTF8')),'hex') in ({hashes})")
}

/// Use a short-circuit CASE so that a caller only resolves its own schema.
/// In particular the publication account has no access to the private schema.
fn branch(view: &str, role: &str, queries: &str) -> String {
    format!(
        "when {role} and {queries} then
 obj_description(to_regclass('{view}'),'pg_class') collate \"C\" = 'Luminovia Rust audit producer v1 '||session_user::text"
    )
}

pub(super) fn install(out: &mut impl Write, login: &str) -> io::Result<()> {
    let mut branches = vec![branch(
        "private.journal_event",
        AUTH,
        &signature(sql::audits().map(|(_, q)| q)),
    )];
    for producer in WORKERS {
        branches.push(branch(producer.view, producer.role, &producer.signatures()));
    }
    let cases = branches.join("\n ");
    Hook {
        table: "public.audit_events",
        event: "INSERT",
        name: "capture_administration_activity",
        routine: "capture_administration_activity",
        digest: "9f1ca01997a4c5d7b1a1d92101b9a44faa70b54a2d4b7d81c4ccb13a4134a1ee",
        condition: "",
    }
    .install(
        out,
        login,
        &format!("pg_trigger_depth()=0 and case {cases} else false end"),
    )
}

/// Only the offline owner may attach a marker. Quote handling and role
/// validation are enforced by the corresponding installer entry point.
pub(super) fn mark(out: &mut impl Write, view: &str, login: &str) -> io::Result<()> {
    writeln!(
        out,
        "comment on view {view} is 'Luminovia Rust audit producer v1 {login}';"
    )
}

impl Producer {
    fn service_signature(&self) -> Option<&'static str> {
        use luminovia_backend::invoice_repository::scoped_worker_dao;
        match self.view {
            "portal_publication.journal_event" => Some(luminovia_backend::invoice_repository::worker_receipts_dao::publication_audit_signature()),
            "private.identity_journal_event" => Some(luminovia_backend::invoice_repository::identity_worker::identity_journal_signature()),
            "private.ciw_journal_event" => Some(scoped_worker_dao::integration_signature()),
            "private.removal_journal_event" => Some(scoped_worker_dao::assignment_signature()),
            "private.billing_worker_audit" => Some(scoped_worker_dao::audit_signature()),
            _ => None,
        }
    }
    fn signatures(&self) -> String {
        let current = luminovia_backend::invoice_repository::deletion_audit_statements(self.view);
        let launch = (self.view == "private.lw_audit")
            .then(luminovia_backend::invoice_repository::worker_receipts_dao::staged_signature);
        let scans = (self.view == "private.file_worker_scan_audit")
            .then(luminovia_backend::invoice_repository::scoped_worker_dao::scan_audit_signatures);
        let signed = signature_with_pins(
            self.pins,
            self.statements
                .iter()
                .chain(current.iter())
                .copied()
                .chain(scans.into_iter().flatten())
                .chain(launch)
                .chain(self.service_signature()),
        );
        // Digest-only compatibility for the immediately preceding deletion
        // writers. Both the trigger and the destination use these same gates.
        let prior: &[&str] = match self.view {
            "private.deletion_journal_event" => &[
                "6d94bac48508a8870928230c664323158fe6b6d30060f6e992b973ce8654f392",
                "ee22fa875d0569ff34eb7f61bf44358c4d832af0dc5b5f1dbe90e9879583c253",
            ],
            "private.removal_journal_event" => {
                &["4bd809bcf28620b1365fd201e12e7b90693344cac1b57046c1766db0175cd325"]
            }
            _ => return signed,
        };
        let hashes = prior
            .iter()
            .map(|hash| format!("'{hash}'"))
            .collect::<Vec<_>>()
            .join(",");
        format!(
            "({signed} or encode(sha256(convert_to(current_query(),'UTF8')),'hex') in ({hashes}))"
        )
    }

    fn grantee(&self, login: &str) -> String {
        if self.role == SERVICE {
            "service_role".to_owned()
        } else {
            format!("\"{login}\"")
        }
    }

    fn guard(&self, login: &str, query: &str) -> String {
        format!(
            "session_user='{login}'::name and {} and pg_trigger_depth()=0 and {query}",
            self.role
        )
    }

    /// Build the sibling from the exact existing source projection. No
    /// additional SELECT on the original insert-only view is necessary.
    pub(super) fn source(
        &self,
        out: &mut impl Write,
        login: &str,
        source: &str,
        rows: &str,
        statement: &str,
    ) -> io::Result<()> {
        let filter = rows
            .strip_prefix("select actor_id,action,resource_id,details from public.audit_events")
            .and_then(|s| s.split_once("where "))
            .ok_or_else(|| io::Error::other("unrecognized audit projection"))?;
        let alias = filter.0.trim();
        if !matches!(alias, "" | "a") || !self.statements.contains(&statement) {
            return Err(io::Error::other("unrecognized audit source"));
        }
        let original = filter
            .1
            .trim()
            .strip_suffix(" with local check option")
            .unwrap_or(filter.1.trim());
        let signed = self.guard(
            login,
            &signature([statement].into_iter().chain(self.service_signature())),
        );
        let grantee = self.grantee(login);
        writeln!(
            out,
            "create or replace view {source} with (security_barrier=true) as
 select id,actor_id,action,resource_id,details,created_at from public.audit_events {alias}
 where {signed} and ({original}) with cascaded check option;
 revoke all on {source} from public,anon,authenticated,service_role;
 grant insert(actor_id,action,resource_id,details),select(id,actor_id,action,resource_id,created_at)
 on {source} to {grantee};"
        )
    }

    /// Only the two deletion writers may persist an enumerated kind.
    /// No producer can select journal rows or store a details payload.
    pub(super) fn target(&self, out: &mut impl Write, login: &str) -> io::Result<()> {
        let view = self.view;
        let grantee = self.grantee(login);
        let (kind, guard) = match view {
            "private.identity_journal_event" => {
                ("", "actor_id in(select actor from private.identity_scope)")
            }
            "private.ciw_journal_event" => (
                "",
                "action='course.enrolment.changed' and (actor_id,resource_id) in(select issued_by,course from private.ciw_target)",
            ),
            "private.deletion_journal_event" => (
                ",resource_kind",
                "actor_id=auth.uid() and action='resource.deletion.confirmed' and resource_kind is not null",
            ),
            "private.removal_journal_event" => (
                ",resource_kind",
                "actor_id=auth.uid() and ((action='assignment.deletion.applied' and resource_kind is null) or (action='resource.deletion.completed' and resource_kind is not null))",
            ),
            "portal_publication.journal_event" => (
                "",
                "action='job.lifecycle.published' and (actor_id,resource_id) in(select actor,target from portal_publication.target where family='job')",
            ),
            _ => return Err(io::Error::other("audit-only producer")),
        };
        let signed = self.guard(login, &self.signatures());
        let fields = format!("id,actor_id,action,resource_id,created_at{kind}");
        writeln!(out, "create or replace view {view} with (security_barrier=true) as
 select {fields} from private.administration_activity where {signed} and ({guard}) with local check option;
 revoke all on {view} from public,anon,authenticated,service_role;
 grant insert({fields}) on {view} to {grantee};")?;
        self.mark(out, login)
    }

    /// A scan or staged registration has no separate journal projection.
    pub(super) fn mark(&self, out: &mut impl Write, login: &str) -> io::Result<()> {
        mark(out, self.view, login)
    }
}

pub(super) struct Hook {
    pub(super) table: &'static str,
    pub(super) event: &'static str,
    pub(super) name: &'static str,
    pub(super) routine: &'static str,
    pub(super) digest: &'static str,
    pub(super) condition: &'static str,
}

impl Hook {
    /// Check the function and the complete original or previously installed
    /// trigger definition before replacement. A sealed DDL digest lets a new
    /// build change the exact statement set without accepting modified guards.
    pub(super) fn install(
        &self,
        out: &mut impl Write,
        login: &str,
        signed: &str,
    ) -> io::Result<()> {
        let Self {
            table,
            event,
            name,
            routine,
            digest,
            condition,
        } = self;
        let shape = format!("CREATE TRIGGER {name} AFTER {event} ON {table} FOR EACH ROW");
        let predicate = if condition.is_empty() {
            String::new()
        } else {
            format!(" WHEN {condition}")
        };
        let extra = if condition.is_empty() {
            String::new()
        } else {
            format!("{condition} and ")
        };
        let seal = "'Luminovia Rust administrative journal v1 '||encode(sha256(convert_to(pg_get_triggerdef(t.oid),'UTF8')),'hex')";
        writeln!(
            out,
            r#"lock table {table} in share row exclusive mode;
select (case when exists(select from pg_trigger t where t.tgrelid='{table}'::regclass
 and t.tgname='{name}' and not t.tgisinternal and t.tgenabled='O'
 and t.tgfoid='private.{routine}()'::regprocedure
 and encode(sha256(convert_to(pg_get_functiondef(t.tgfoid),'UTF8')),'hex')='{digest}'
 and (pg_get_triggerdef(t.oid)=$expected${shape}{predicate} EXECUTE FUNCTION private.{routine}()$expected$
 or (starts_with(pg_get_triggerdef(t.oid),$prefix${shape} WHEN $prefix$)
 and obj_description(t.oid,'pg_trigger')=({seal}))))
 then '{login}' else '' end)::regrole;
create or replace trigger {name} after {event} on {table} for each row
 when ({extra}({signed}) is not true) execute function private.{routine}();
select format('comment on trigger {name} on {table} is %L',{seal})
 from pg_trigger t where t.tgrelid='{table}'::regclass and t.tgname='{name}'
 \gexec"#
        )
    }
}

#[test]
fn signed_scan_and_assignment_receipts_are_scoped_to_their_producers() {
    use luminovia_backend::invoice_repository::scoped_worker_dao;
    for (producer, queries) in [
        (FILES, scoped_worker_dao::scan_audit_signatures().to_vec()),
        (
            REMOVAL,
            vec![sql::ASSIGNMENT, scoped_worker_dao::assignment_signature()],
        ),
    ] {
        let hashes = producer.pins.iter().map(|hash| (*hash).to_owned()).chain(
            queries
                .into_iter()
                .map(|query| format!("{:x}", Sha256::digest(query.as_bytes()))),
        );
        for hash in hashes {
            for other in WORKERS {
                assert_eq!(
                    other.signatures().contains(&hash),
                    other.view == producer.view
                );
            }
        }
    }
}

#[test]
fn legacy_worker_pins_lead_only_their_own_signature_lists() {
    for producer in [FILES, BILLING, LAUNCH] {
        assert!(producer.statements.is_empty());
        let keys = producer
            .pins
            .iter()
            .map(|pin| format!("'{pin}'"))
            .collect::<Vec<_>>()
            .join(",");
        let first = format!("encode(sha256(convert_to(current_query(),'UTF8')),'hex') in ({keys},");
        assert!(producer.signatures().starts_with(&first));
        for pin in producer.pins {
            for other in WORKERS {
                assert_eq!(
                    other.signatures().contains(*pin),
                    other.view == producer.view
                );
            }
        }
    }
}
