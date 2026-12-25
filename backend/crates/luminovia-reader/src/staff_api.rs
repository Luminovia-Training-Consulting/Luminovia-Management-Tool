//! Self-service and staff-only operations. All command gates are installed
//! separately so an actor on one route cannot reuse another route's scope.
use crate::{
    Projection,
    commands::{Commands, path, uid},
};
use sea_query::{Expr, ExprTrait, Query, SelectStatement};
mod clock {
    use super::{
        col, pair,
        time::{MANAGE, SAVE},
    };
    use crate::{
        commands::{Commands, member, path, setting_uuid, uid},
        reader_scope::teaching_role,
    };
    use sea_query::{Expr, ExprTrait, Query};

    fn gate() -> Expr {
        let teacher = teaching_role();
        let save = path().eq(SAVE).and(teacher.clone());
        let manage = path().eq(MANAGE).and(col("a", "review").or(teacher));
        Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("private", "staff_time_actor"), "a")
                .and_where(save.or(manage))
                .take(),
        )
    }

    pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
        let review = path().eq(MANAGE).and(Expr::exists(
            Query::select()
                .expr(1)
                .from(("private", "staff_time_actor"))
                .and_where(Expr::col("review"))
                .take(),
        ));
        let own = || Expr::col("lecturer_id").eq(uid());
        let actor = || Expr::col("actor_id").eq(uid());
        let session = Expr::col("id")
            .eq(setting_uuid("luminovia.time_session"))
            .and(own().or(pair(
                ["id", "lecturer_id"],
                "staff_time_items",
                ["session_id", "lecturer_id"],
            )));
        let row = Expr::col("id")
            .eq(setting_uuid("luminovia.time_id"))
            .and(pair(
                ["session_id", "lecturer_id"],
                "staff_clock_sessions",
                ["id", "lecturer_id"],
            ))
            .and(own().or(review.clone()));
        let notice = review
            .and(Expr::col("kind").eq("timesheet_reviewed"))
            .and(pair(
                ["user_id", "resource_id"],
                "staff_time_items",
                ["lecturer_id", "id"],
            ));
        let defs = [
            (
                "profiles",
                "id,active",
                "public.profiles",
                Expr::col("id")
                    .eq(uid())
                    .or(member("id", "staff_time_items", "lecturer_id")),
                "select,update(id)",
            ),
            (
                "sessions",
                "id,claim_id,lecturer_id,starts_at,ends_at,released_at",
                "public.assignment_sessions",
                session,
                "select",
            ),
            (
                "claims",
                "id,status,lecturer_id",
                "public.job_claims",
                pair(
                    ["id", "lecturer_id"],
                    "staff_clock_sessions",
                    ["claim_id", "lecturer_id"],
                ),
                "select,update(id)",
            ),
            (
                "billed",
                "claim_id",
                "public.invoice_items",
                member("claim_id", "staff_clock_claims", "id"),
                "select",
            ),
            (
                "rows",
                "id,session_id,lecturer_id,starts_at,ends_at,break_minutes,note,state,version,reviewed_by,reviewed_at,review_note,created_at,updated_at",
                "private.teaching_timesheets",
                row,
                "select,insert(id,session_id,lecturer_id,starts_at,ends_at,break_minutes,note),update(starts_at,ends_at,break_minutes,note,state,version,reviewed_by,reviewed_at,review_note,updated_at)",
            ),
            (
                "events",
                "timesheet_id,actor_id,action,before_state,after_state",
                "private.teaching_timesheet_history",
                actor()
                    .and(member("timesheet_id", "staff_time_items", "id"))
                    .and(Expr::col("action").is_in([
                        "saved",
                        "submit",
                        "approve",
                        "reject",
                        "request_correction",
                    ])),
                "insert",
            ),
            (
                "requests",
                "actor_id,request_id,payload,result",
                "private.teaching_timesheet_requests",
                path()
                    .eq(MANAGE)
                    .and(actor())
                    .and(Expr::col("request_id").eq(setting_uuid("luminovia.time_request"))),
                "select,insert",
            ),
            (
                "audit",
                "actor_id,action,resource_id",
                "public.audit_events",
                actor()
                    .and(member("resource_id", "staff_time_items", "id"))
                    .and(Expr::col("action").is_in([
                        "timesheet.saved",
                        "timesheet.submit",
                        "timesheet.approve",
                        "timesheet.reject",
                        "timesheet.request_correction",
                    ])),
                "insert",
            ),
            (
                "notice",
                "user_id,kind,resource_id,created_at,read_at",
                "public.notifications",
                notice,
                "select,insert(user_id,kind,resource_id),update(read_at,created_at)",
            ),
        ];
        c.install_built("staff_clock_", gate(), &defs)
    }
}
mod favourites {
    use super::{active, col, pair};
    use crate::{
        commands::{Commands, path, uid},
        reader_scope::teaching_role,
    };
    use sea_query::{Expr, ExprTrait, JoinType::InnerJoin, Query, SelectStatement, UnionType};
    const SET: &str = "/rpc/set_favourite";
    pub(super) fn actor() -> SelectStatement {
        super::actor(["/rpc/my_favourites", SET])
            .column(("i", "id"))
            .take()
    }

    fn assigned() -> Expr {
        let disclosed = Query::select()
            .expr(1)
            .from_as(("public", "course_runs"), "r")
            .join_as(
                InnerJoin,
                ("private", "reader_customer_runs"),
                "v",
                col("v", "id").equals(("r", "id")),
            )
            .join_as(
                InnerJoin,
                ("public", "jobs"),
                "j",
                col("j", "course_run_id").equals(("r", "id")),
            )
            .join_as(
                InnerJoin,
                ("public", "job_claims"),
                "c",
                col("c", "job_id").equals(("j", "id")),
            )
            .and_where(col("r", "organisation_id").equals(("o", "id")))
            .and_where(col("c", "lecturer_id").equals(("a", "id")))
            .and_where(col("c", "status").eq("confirmed"))
            .take();
        let blocked = Query::select()
            .expr(1)
            .from(("private", "reader_company_blocks"))
            .and_where(Expr::col("organisation_id").equals(("o", "id")))
            .take();
        teaching_role()
            .and(Expr::exists(blocked).not())
            .and(Expr::exists(disclosed))
    }

    pub(super) fn organisations() -> SelectStatement {
        let runs = Query::select()
            .expr(1)
            .from(("public", "course_runs"))
            .and_where(Expr::col("organisation_id").equals(("o", "id")))
            .take();
        let permission = Query::select()
            .expr(1)
            .from(("private", "reader_grants"))
            .and_where(
                Expr::col("permission")
                    .eq("organisations.manage")
                    .or(Expr::col("permission")
                        .eq("courses.manage")
                        .and(Expr::exists(runs))),
            )
            .take();
        let member = Query::select()
            .expr(1)
            .from(("private", "dashboard_memberships"))
            .and_where(Expr::col("organisation_id").equals(("o", "id")))
            .take();
        Query::select()
            .columns([("o", "id"), ("o", "name")])
            .from_as(("public", "organisations"), "o")
            .from_as(("private", "favourite_actor"), "a")
            .and_where(col("o", "archived_at").is_null())
            .and_where(
                Expr::exists(permission)
                    .or(Expr::exists(member))
                    .or(assigned()),
            )
            .take()
    }
    fn signed_in() -> Expr {
        Expr::exists(
            Query::select()
                .expr(1)
                .from(("private", "favourite_actor"))
                .take(),
        )
    }
    pub(super) fn targets() -> SelectStatement {
        let companies = Query::select()
            .expr(Expr::val("organisation"))
            .columns(["id", "name"])
            .from(("private", "favourite_organisations"))
            .and_where(Expr::col("name").is_not_null())
            .take();
        Query::select()
            .expr_as(Expr::val("topic").cast_as("text"), "kind")
            .column("id")
            .expr_as(Expr::col("label_de"), "label")
            .from(("public", "topics"))
            .and_where(Expr::col("archived_at").is_null())
            .and_where(Expr::col("label_de").is_not_null())
            .and_where(signed_in())
            .union(UnionType::All, companies)
            .take()
    }
    pub(super) fn items() -> SelectStatement {
        Query::select()
            .columns([("f", "kind"), ("f", "resource_id"), ("f", "created_at")])
            .from_as(("private", "personal_favourites"), "f")
            .join_as(
                InnerJoin,
                ("private", "favourite_actor"),
                "a",
                col("a", "id").equals(("f", "user_id")),
            )
            .take()
    }
    pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
        let own = Expr::col("user_id").eq(uid());
        let target = pair(["kind", "resource_id"], "favourite_targets", ["kind", "id"]);
        let defs = [
            (
                "profile",
                "id",
                "public.profiles",
                active(),
                "select,update(id)",
            ),
            (
                "add",
                "user_id,kind,resource_id",
                "private.personal_favourites",
                own.clone().and(target),
                "insert(user_id,kind,resource_id)",
            ),
            (
                "remove",
                "user_id,kind,resource_id",
                "private.personal_favourites",
                own.and(Expr::col("kind").is_in(["topic", "organisation"])),
                "select,delete",
            ),
        ];
        c.install_built("favourite_write_", path().eq(SET).and(signed_in()), &defs)
    }
}
mod service {
    use super::active;
    use crate::commands::{Commands, member, path, scalar_field, setting, uid};
    use sea_query::{Expr, ExprTrait, Func, Query, extension::postgres::PgBinOper};

    pub(super) fn mail(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
        let gate = path()
            .eq("/rpc/queue_mail_connection_test")
            .and(Expr::exists(
                Query::select()
                    .expr(1)
                    .from(("private", "oversight_actor"))
                    .and_where(Expr::col("mail"))
                    .and_where(Expr::col("writable"))
                    .take(),
            ));
        let internal = scalar_field("oversight_actor", "edition").eq("internal");
        let protocol = Expr::col("protocol")
            .eq("smtp")
            .or(Expr::col("protocol").eq("imap").and(internal));
        let defs = [
            (
                "installation",
                "singleton",
                "private.installation_identity",
                Expr::col("singleton").and(Expr::col("edition").ne("internal")),
                "select,update(singleton)",
            ),
            (
                "profile",
                "id",
                "public.profiles",
                active(),
                "select,update(id)",
            ),
            (
                "roles",
                "role,user_id",
                "public.user_roles",
                Expr::col("user_id").eq(uid()),
                "select,update(user_id)",
            ),
            (
                "tests",
                "id,protocol,settings_version,requested_by",
                "private.mail_connection_tests",
                Expr::col("requested_by").eq(uid()).and(protocol),
                "select(id),insert(protocol,settings_version,requested_by)",
            ),
            (
                "log",
                "actor_id,settings_version,action,details",
                "private.mail_configuration_audit",
                Expr::col("actor_id")
                    .eq(uid())
                    .and(Expr::col("action").is_in(["smtp_tested", "imap_tested"])),
                "insert",
            ),
        ];
        c.install_built("staff_mail_", gate, &defs)
    }

    fn account() -> Expr {
        let user: Expr = Func::cust("pg_catalog.to_jsonb")
            .arg(Expr::col("users"))
            .into();
        let until = user
            .clone()
            .binary(PgBinOper::CastJsonField, "banned_until")
            .cast_as("timestamptz");
        member("id", "staff_token_profile", "id")
            .and(Expr::col("email_confirmed_at").is_not_null())
            .and(
                user.binary(PgBinOper::CastJsonField, "deleted_at")
                    .is_null(),
            )
            .and(Func::coalesce([
                until.lte(Func::cust("pg_catalog.now")),
                Expr::val(true),
            ]))
    }

    // Match the digest inside the access boundary. Never return it to the caller.
    pub(super) fn token(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
        let gate = path().eq("/rpc/use_account_api_token").and(Expr::exists(
            Query::select()
                .expr(1)
                .from(("private", "installation_identity"))
                .and_where(Expr::col("singleton"))
                .and_where(Expr::col("edition").eq("internal"))
                .take(),
        ));
        let digest = Func::cust("NULLIF")
            .arg(setting("luminovia.service_digest"))
            .arg("");
        let matched = Expr::col("id")
            .cast_as("text")
            .eq(setting("luminovia.service_token"))
            .and(
                Expr::col("secret_hash").eq(Func::cust("pg_catalog.decode").arg(digest).arg("hex")),
            );
        let profile = || member("user_id", "staff_token_profile", "id");
        let defs = [
            (
                "meter",
                "id,user_id,scopes,expires_at,revoked_at,window_started_at,window_requests,last_used_at",
                "private.account_api_tokens",
                matched,
                "select,update(window_started_at,window_requests,last_used_at)",
            ),
            (
                "profile",
                "id",
                "public.profiles",
                member("id", "staff_token_meter", "user_id").and(Expr::col("active")),
                "select,update(id)",
            ),
            ("account", "id", "auth.users", account(), "select"),
            (
                "grants",
                "user_id,scopes",
                "private.account_api_access",
                profile(),
                "select",
            ),
            (
                "rights",
                "user_id,role",
                "public.user_roles",
                profile().and(Expr::col("role").is_in(["admin", "management"])),
                "select",
            ),
            (
                "permissions",
                "role,permission",
                "public.role_permissions",
                member("role", "staff_token_rights", "role")
                    .and(Expr::col("permission").is_in(["courses.manage", "jobs.manage"])),
                "select",
            ),
        ];
        c.install_built("staff_token_", gate, &defs)
    }
}
mod time {
    use super::col;
    use crate::{
        commands::{path, setting_uuid},
        reader_scope::grant,
    };
    use sea_query::{Expr, ExprTrait, JoinType::InnerJoin, Query, SelectStatement};
    pub(super) const SAVE: &str = "/rpc/save_timesheet";
    pub(super) const MANAGE: &str = "/rpc/manage_timesheet";
    const HISTORY: &str = "/rpc/timesheet_history";
    const LIST: &str = "/rpc/timesheets";
    pub(super) fn actor() -> SelectStatement {
        super::actor([LIST, HISTORY, SAVE, MANAGE])
            .columns([("p", "id"), ("p", "time_zone")])
            .expr_as(grant("finance.manage"), "review")
            .and_where(col("p", "id").equals(("i", "id")))
            .from_as(("public", "profiles"), "p")
            .take()
    }
    pub(super) fn items() -> SelectStatement {
        let own = col("t", "lecturer_id").equals(("a", "id"));
        let selected = col("t", "id")
            .eq(setting_uuid("luminovia.time_id"))
            .and(own.clone().or(path().ne(SAVE)));
        Query::select()
            .columns(["id", "starts_at", "ends_at", "break_minutes"].map(|k| ("t", k)))
            // Preserve the retired item position without exposing the full timesheet.
            .expr_as(Expr::val(None::<String>).cast_as("jsonb"), "item")
            .expr_as(col("c", "id"), "claim_id")
            .expr_as(col("j", "id"), "job_id")
            .columns([("j", "title"), ("j", "time_zone")])
            .expr_as(col("p", "display_name"), "lecturer_name")
            .expr_as(own.clone(), "own")
            .columns(
                [
                    "session_id",
                    "lecturer_id",
                    "note",
                    "state",
                    "version",
                    "reviewed_by",
                    "reviewed_at",
                    "review_note",
                    "created_at",
                    "updated_at",
                ]
                .map(|k| ("t", k)),
            )
            .from_as(("private", "staff_time_actor"), "a")
            .join_as(
                InnerJoin,
                ("private", "teaching_timesheets"),
                "t",
                col("a", "review").or(own),
            )
            .join_as(
                InnerJoin,
                ("public", "assignment_sessions"),
                "s",
                col("s", "id").equals(("t", "session_id")),
            )
            .join_as(
                InnerJoin,
                ("public", "job_claims"),
                "c",
                col("c", "id").equals(("s", "claim_id")),
            )
            .join_as(
                InnerJoin,
                ("public", "jobs"),
                "j",
                col("j", "id").equals(("c", "job_id")),
            )
            .join_as(
                InnerJoin,
                ("public", "profiles"),
                "p",
                col("p", "id").equals(("t", "lecturer_id")),
            )
            .and_where(path().eq(LIST).or(selected))
            .take()
    }
    pub(super) fn history() -> SelectStatement {
        Query::select()
            .columns(
                [
                    "id",
                    "timesheet_id",
                    "actor_id",
                    "action",
                    "before_state",
                    "after_state",
                    "created_at",
                ]
                .map(|k| ("h", k)),
            )
            .from_as(("private", "teaching_timesheet_history"), "h")
            .join_as(
                InnerJoin,
                ("private", "staff_time_items"),
                "t",
                col("t", "id").equals(("h", "timesheet_id")),
            )
            .and_where(path().eq(HISTORY))
            .take()
    }
    pub(super) fn sessions() -> SelectStatement {
        let invoice = Query::select()
            .expr(1)
            .from(("public", "invoice_items"))
            .and_where(Expr::col("claim_id").equals(("c", "id")))
            .take();
        Query::select()
            .column(("s", "id"))
            .expr_as(col("c", "id"), "claim_id")
            .expr_as(col("j", "id"), "job_id")
            .columns([
                ("j", "title"),
                ("s", "starts_at"),
                ("s", "ends_at"),
                ("j", "time_zone"),
            ])
            .expr_as(Expr::val(None::<bool>).cast_as("boolean"), "editable")
            .expr_as(Expr::exists(invoice), "invoiced")
            .from_as(("private", "staff_time_actor"), "a")
            .join_as(
                InnerJoin,
                ("public", "assignment_sessions"),
                "s",
                col("s", "lecturer_id")
                    .equals(("a", "id"))
                    .and(col("s", "released_at").is_null()),
            )
            .join_as(
                InnerJoin,
                ("public", "job_claims"),
                "c",
                col("c", "id")
                    .equals(("s", "claim_id"))
                    .and(col("c", "lecturer_id").equals(("a", "id")))
                    .and(col("c", "status").eq("confirmed")),
            )
            .join_as(
                InnerJoin,
                ("public", "jobs"),
                "j",
                col("j", "id").equals(("c", "job_id")),
            )
            .take()
    }
}
pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("favourite_actor", favourites::actor()),
    built_view!("favourite_organisations", favourites::organisations()),
    built_view!("favourite_targets", favourites::targets()),
    built_view!("favourite_items", favourites::items()),
    built_view!("staff_time_actor", time::actor()),
    built_view!("staff_time_items", time::items()),
    built_view!("staff_time_history", time::history()),
    built_view!("staff_time_sessions", time::sessions()),
];

fn col(alias: &'static str, k: &'static str) -> Expr {
    Expr::col((alias, k))
}
fn active() -> Expr {
    Expr::col("id").eq(uid()).and(Expr::col("active"))
}
fn actor(routes: impl IntoIterator<Item = &'static str>) -> SelectStatement {
    Query::select()
        .from_as(("private", "reader_identity"), "i")
        .from_as(("private", "reader_installation"), "a")
        .and_where(col("i", "operational"))
        .and_where(col("a", "edition").eq("internal"))
        .and_where(path().is_in(routes))
        .take()
}
fn pair(source: [&'static str; 2], view: &'static str, keys: [&'static str; 2]) -> Expr {
    Expr::tuple(source.map(Expr::col))
        .in_subquery(Query::select().columns(keys).from(("private", view)).take())
}

pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    clock::commands(c)?;
    favourites::commands(c)?;
    service::mail(c)?;
    service::token(c)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn installed() -> String {
        let mut out = Vec::new();
        commands(&mut Commands::new(&mut out, Some("staff_fixture"))).unwrap();
        String::from_utf8(out).unwrap()
    }
    #[test]
    fn service_meter_checks_but_never_returns_the_digest() {
        let ddl = installed();
        let meter = ddl
            .split_once("view private.staff_token_meter ")
            .unwrap()
            .1
            .split_once(';')
            .unwrap()
            .0;
        let (projection, filter) = meter.split_once("where ").unwrap();
        assert!(!projection.contains("secret_hash"));
        for check in [
            "service_token",
            "service_digest",
            "secret_hash",
            "/rpc/use_account_api_token",
        ] {
            assert!(filter.contains(check), "{filter}");
        }
    }
    #[test]
    fn timesheet_rows_and_notices_use_paired_keys() {
        let ddl = installed();
        for (name, keys) in [
            ("rows", r#"("session_id", "lecturer_id")"#),
            ("notice", r#"("user_id", "resource_id")"#),
        ] {
            let view = ddl
                .split_once(&format!("view private.staff_clock_{name} "))
                .unwrap()
                .1
                .split_once(';')
                .unwrap()
                .0;
            assert!(view.contains(keys), "{view}");
        }
    }
}
