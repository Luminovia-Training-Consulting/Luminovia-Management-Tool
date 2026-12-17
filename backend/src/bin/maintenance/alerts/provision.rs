//! Print-only, single-use provisioning. Writable projections are restricted
//! to due work in the selected database and never confer base-table access.
#[path = "projection_dao.rs"]
mod projection_dao;
use super::{HORIZON, LOGIN, LOOKBACK, PREPARATION_LEAD, START_LEAD};
use crate::training_dao::Scope;
#[path = "window.rs"]
mod window;
use super::super::scheduler::{self, Access::*};
use sea_query::{Expr, ExprTrait, Query};
use std::io::{self, Write};

pub(crate) fn emit(w: &mut impl Write) -> io::Result<()> {
    let preflight = super::super::scheduler::cron_install(LOGIN);
    writeln!(
        w,
        r#"begin;
set local search_path=pg_catalog;
{preflight};
create schema portal_alerts;
revoke all on schema portal_alerts from public,anon,authenticated,service_role;
grant usage on schema portal_alerts to {LOGIN};
create table portal_alerts.schedule(singleton boolean primary key default true check(singleton),
 enabled boolean not null default false,last_slot bigint not null default -1);
revoke all on portal_alerts.schedule from public,anon,authenticated,service_role,{LOGIN};
insert into portal_alerts.schedule default values;"#
    )?;
    let enabled = Expr::exists(
        Query::select()
            .expr(1)
            .from(("portal_alerts", "schedule"))
            .and_where(Expr::col("singleton"))
            .and_where(Expr::col("enabled"))
            .take(),
    );
    let identity = Query::select()
        .expr_as(
            scheduler::trusted("portal_alerts", LOGIN).and(enabled),
            "ready",
        )
        .from(("private", "installation_identity"))
        .and_where(scheduler::current_installation(
            "luminovia.alert_installation",
        ))
        .take();
    let cursor = Query::select()
        .column("last_slot")
        .from(("portal_alerts", "schedule"))
        .and_where(Expr::col("enabled"))
        .and_where(scheduler::ready("portal_alerts"))
        .take();
    let legacy = scheduler::legacy(
        "marker",
        [(
            "portal-course-start-alerts".into(),
            "send_course_start_alerts",
        )],
    );
    let scope = Scope::Alerts;
    for (name, query, access) in [
        ("legacy", legacy, Legacy),
        ("identity", identity, Read),
        ("cursor", cursor, Cursor),
        ("windowed", window::windowed(), Read),
        ("runs", window::runs(), Lock),
        ("policies", window::policies(), AlertPolicy),
        ("target", window::target(), Read),
        ("staff", projection_dao::staff(), Read),
        ("alerts", window::alerts(), AlertEvent),
        ("notices", window::notices(), Insert),
        ("training_slots", scope.training_slots(), Read),
        ("training_staff_slots", scope.training_staff_slots(), Read),
        ("training_allocations", scope.training_allocations(), Read),
        ("start_contacts", scope.start_contacts(), Read),
        (
            "training_access_checks",
            scope.training_access_checks(),
            Read,
        ),
        ("training_prepared", scope.training_prepared(), Read),
        (
            "training_outlines",
            crate::outline_dao::training_outlines(scope),
            Internal,
        ),
        ("training_exam_settings", scope.exam_settings(), Read),
        (
            "training_paper_versions",
            crate::exam_papers::versions(crate::exam_papers::Scope::Alerts),
            Read,
        ),
        (
            "start_allocations",
            projection_dao::start_allocations(),
            Read,
        ),
        ("start_delivery", projection_dao::start_delivery(), Read),
        (
            "start_delivery_slots",
            projection_dao::start_delivery_slots(),
            Read,
        ),
        ("start_settings", projection_dao::start_settings(), Read),
        ("start_people", projection_dao::start_people(), Read),
    ] {
        scheduler::view(w, "portal_alerts", LOGIN, name, query, access)?;
    }
    writeln!(w, "commit;")
}
