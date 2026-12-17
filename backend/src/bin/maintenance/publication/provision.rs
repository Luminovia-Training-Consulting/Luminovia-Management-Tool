//! Print-only, single-use provisioning. Writable projections are restricted
//! to due work in the selected database and never confer base-table access.
use super::LOGIN;
#[path = "../../reader/audit_producers.rs"]
mod audit_producers;
use std::io::{self, Write};

pub(crate) fn emit(w: &mut impl Write) -> io::Result<()> {
    writeln!(
        w,
        r#"begin;
set local search_path=pg_catalog;
select (case when current_user=session_user and exists(select from pg_roles where rolname=session_user and rolsuper)
 and current_database()=current_setting('cron.database_name',true)
 and exists(select from pg_extension where extname='pg_cron')
 and exists(select from pg_roles r where r.rolname='{LOGIN}' and r.rolcanlogin
 and not (r.rolinherit or r.rolsuper or r.rolcreatedb or r.rolcreaterole or r.rolreplication or r.rolbypassrls)
 and not exists(select from pg_auth_members m where m.member=r.oid or m.roleid=r.oid))
 then '{LOGIN}' else '' end)::regrole;
create schema portal_publication;
revoke all on schema portal_publication from public,anon,authenticated,service_role;
grant usage on schema portal_publication to {LOGIN};
create table portal_publication.schedule(family text primary key check(family in ('course','job')),
 enabled boolean not null default false,last_slot bigint not null default -1);
revoke all on portal_publication.schedule from public,anon,authenticated,service_role,{LOGIN};
insert into portal_publication.schedule(family) values ('course'),('job');"#
    )?;
    use super::{course_views as courses, schedule_views as scheduler};
    use Access::*;
    for (name, query, access) in [
        ("legacy", scheduler::legacy(), Legacy),
        ("identity", scheduler::identity(), Read),
        ("cursor", scheduler::cursor(), Cursor),
        ("scope", scheduler::scope(), Internal),
        ("due_reviews", scheduler::due_reviews(), Read),
        ("due_jobs", scheduler::due_jobs(), Read),
        ("target", scheduler::target(), Internal),
    ] {
        view(w, name, query, access)?;
    }
    courses::locks(w)?;
    let audit = sea_query::Query::select()
        .columns(["actor_id", "action", "resource_id", "details"])
        .from_as(("public", "audit_events"), "a")
        .and_where(audit_filter())
        .take();
    for (name, query, access) in [
        ("licence", courses::licence(), Read),
        ("course_authority", courses::course_authority(), Internal),
        ("review", courses::review(), State),
        ("draft", courses::draft(), Draft),
        ("revisions", courses::revisions(), Insert),
        ("enrolments", courses::enrolments(), Enrolment),
        ("audit", audit, Insert),
    ] {
        view(w, name, query, access)?;
    }
    audit_views(w)?;
    super::job_views::install(w)?;
    writeln!(w, "commit;")
}
fn audit_filter() -> sea_query::Expr {
    use sea_query::{Expr, ExprTrait, Query};
    let event = |family: &str, action: &str| {
        Expr::col(("t", "family"))
            .eq(family)
            .and(Expr::col(("a", "action")).eq(action))
    };
    let blocked = Expr::col(("a", "actor_id")).is_null().and(
        event("course", "course.content.review_blocked")
            .or(event("job", "job.publication.blocked")),
    );
    let published = Expr::col(("a", "actor_id")).equals(("t", "actor")).and(
        event("course", "course.content.published").or(event("job", "job.lifecycle.published")),
    );
    Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("portal_publication", "target"), "t")
            .and_where(Expr::col(("t", "target")).equals(("a", "resource_id")))
            .and_where(blocked.or(published))
            .take(),
    )
}
fn audit_views(w: &mut impl Write) -> io::Result<()> {
    audit_producers::PUBLICATION.source(w, LOGIN, audit_filter())?;
    audit_producers::PUBLICATION.target(w, LOGIN)?;
    audit_producers::install(w, LOGIN)
}
#[derive(Clone, Copy)]
pub(super) enum Access {
    Legacy,
    Cursor,
    Lock,
    Draft,
    Enrolment,
    Internal,
    Read,
    State,
    Publish,
    Receipt,
    Insert,
}

impl Access {
    fn grants(self) -> &'static str {
        match self {
            Self::Legacy => "select,update",
            Self::Cursor => "select,update(last_slot)",
            Self::Lock => "select,update(lock_only)",
            Self::Draft => "select,delete,update(lock_only)",
            Self::Enrolment => "select,update(course_content_version)",
            Self::Internal => "",
            Self::Read => "select",
            Self::State => "select,update(state)",
            Self::Publish => "select,update(status,lifecycle_version)",
            Self::Receipt => "select(payload),insert",
            Self::Insert => "insert",
        }
    }

    fn requires_check(self) -> bool {
        matches!(
            self,
            Self::Cursor
                | Self::State
                | Self::Publish
                | Self::Receipt
                | Self::Insert
                | Self::Enrolment
        )
    }
}

pub(super) fn view(
    w: &mut impl Write,
    name: &'static str,
    query: sea_query::SelectStatement,
    access: Access,
) -> io::Result<()> {
    let rights = access.grants();
    let mut body = query.to_string(sea_query::PostgresQueryBuilder);
    if access.requires_check() {
        body.push_str(" with local check option");
    }
    writeln!(
        w,
        "create view portal_publication.{name} with(security_barrier=true) as {body};
        revoke all on portal_publication.{name} from public,anon,authenticated,service_role;"
    )?;
    if !rights.is_empty() {
        writeln!(w, "grant {rights} on portal_publication.{name} to {LOGIN};")?;
    }
    Ok(())
}

/// Print an atomic update for an existing, paused scheduler. Never recreate
/// the schema, schedule, cursor or journal rows. Refresh the audit gates
/// together with the job views so both writer generations remain usable.
pub(crate) fn refresh_job_views(w: &mut impl Write) -> io::Result<()> {
    writeln!(
        w,
        r#"begin;
set local search_path=pg_catalog;
set local lock_timeout='3s';
select pg_advisory_xact_lock(hashtextextended('luminovia:publication-cutover',0));
lock table portal_publication.schedule in access exclusive mode nowait;
select (case when current_user=session_user and exists(select from pg_roles where rolname=session_user and rolsuper)
 and current_database()=current_setting('cron.database_name',true)
 and exists(select from pg_namespace where nspname='portal_publication' and nspowner=session_user::regrole)
 and exists(select from pg_roles r where r.rolname='{LOGIN}' and r.rolcanlogin
 and not (r.rolinherit or r.rolsuper or r.rolcreatedb or r.rolcreaterole or r.rolreplication or r.rolbypassrls)
 and not exists(select from pg_auth_members m where m.member=r.oid or m.roleid=r.oid))
 and not exists(select from pg_stat_activity where datname=current_database() and usename='{LOGIN}')
 and not exists(select from portal_publication.schedule where enabled)
 and exists(select from portal_publication.schedule where family='job')
 and exists(select from portal_publication.schedule where family='course')
 and not exists(select from pg_class where relnamespace='portal_publication'::regnamespace and relowner<>session_user::regrole)
 then '{LOGIN}' else '' end)::regrole;"#
    )?;
    super::job_views::remove(w)?;
    audit_views(w)?;
    super::job_views::install(w)?;
    writeln!(w, "commit;")
}

#[test]
fn refresh_keeps_legacy_and_bound_receipts_without_touching_scheduler_state() {
    use sha2::{Digest, Sha256};
    let mut bytes = Vec::new();
    refresh_job_views(&mut bytes).unwrap();
    let script = String::from_utf8(bytes).unwrap();
    let current =
        luminovia_backend::invoice_repository::worker_receipts_dao::publication_audit_signature();
    let current_hash = format!("{:x}", Sha256::digest(current.as_bytes()));
    for hash in [
        "6dadae54882eceacd0b2be5673f7c75ccbb4d2fa9f6e093b413c701bc1014a48",
        current_hash.as_str(),
    ] {
        // One signature each in source view, journal target and trigger fence.
        assert!(script.matches(hash).count() >= 3);
    }
    assert!(!script.contains("update portal_publication.schedule"));
}
