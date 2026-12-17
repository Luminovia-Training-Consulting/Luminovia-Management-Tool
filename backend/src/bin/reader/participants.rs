//! Participant data is restricted to the selected organisation. A verified
//! learner can see only their own pending invitations.
use super::{
    Projection,
    commands::{path, scalar_field, setting_uuid},
    reader_scope::{grant, role},
};
use sea_query::{
    Asterisk, Expr, ExprTrait, Func,
    JoinType::{InnerJoin, LeftJoin},
    Query, SelectStatement, UnionType,
};
#[path = "participants/write.rs"]
mod write;
pub(super) use write::commands;

const MANAGER: &str = "participant_manager";
const LEARNER: &str = "participant_learner";
const TARGET: &str = "participant_target";
const WRITABLE: &str = "participant_writable";
const MEMBERS: &str = "company_participant_memberships";
const LINK: &str = "company_participant_link_requests";
const CLASS: &str = "/rpc/set_company_participant_class";
const INVITE: &str = "/rpc/request_company_participant_link";
const REMOVE: &str = "/rpc/remove_company_participant";
const ACCEPT: &str = "/rpc/accept_company_participant_invitation";
const ASSIGN: &str = "/rpc/assign_company_participant_courses";
const PROFILE: &str = "/rpc/save_company_participant_profile";

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("participant_scope", scope()),
    built_view!("participant_manager", manager()),
    built_view!("participant_learner", learner()),
    built_view!("participant_companies", companies()),
    built_view!("participant_access", access()),
    built_view!("participant_roster", roster()),
    built_view!("participant_internal", internal()),
    built_view!("participant_target", target()),
    built_view!("participant_profile", profile()),
    built_view!("participant_employer", employer()),
    built_view!("participant_employee", employee()),
    built_view!("participant_mail", invitation(false)),
    built_view!("participant_link", invitation(true)),
    // Omit recipient identifiers, messages and delivery outcomes.
    built_view!(
        "participant_dispatches",
        summary("company_participant_invitation_dispatches")
    ),
    built_view!("participant_requests", summary(LINK)),
    built_view!("participant_receipts", receipts()),
    built_view!("participant_events", events()),
    built_view!("participant_courses", courses()),
    built_view!("participant_sessions", sessions()),
    built_view!("participant_writer", writer()),
    built_view!("participant_writable", writable()),
];
fn col(table: &'static str, k: &'static str) -> Expr {
    Expr::col((table, k))
}
fn a(k: &'static str) -> Expr {
    col("a", k)
}
fn org() -> Expr {
    setting_uuid("luminovia.participant_org")
}
fn scope() -> SelectStatement {
    Query::select()
        .columns([("a", "id"), ("i", "edition")])
        .expr_as(org(), "org")
        .expr_as(setting_uuid("luminovia.participant_user"), "target")
        .expr_as(grant("courses.manage"), "courses")
        .expr_as(grant("users.manage"), "users")
        .expr_as(grant("users.roles.manage"), "roles")
        .expr_as(grant("organisations.manage"), "organisations")
        .expr_as(grant("finance.gross.read"), "gross")
        .expr_as(role("admin"), "admin")
        .expr_as(role("management"), "management")
        .from_as(("private", "reader_identity"), "a")
        .join_as(
            InnerJoin,
            ("private", "reader_installation"),
            "i",
            Expr::val(true),
        )
        .and_where(a("operational"))
        .take()
}
fn manager() -> SelectStatement {
    let client = col("c", "organisation_id").is_not_null();
    Query::select()
        .column(("a", Asterisk))
        .expr_as(client.clone(), "client")
        .from_as(("private", "participant_scope"), "a")
        .join_as(
            LeftJoin,
            ("private", "reader_lms_clients"),
            "c",
            col("c", "organisation_id").eq(a("org")),
        )
        .and_where(a("courses").or(client))
        .take()
}
fn has_role(user: Expr, filter: Expr) -> Expr {
    Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("public", "user_roles"), "r")
            .and_where(col("r", "user_id").eq(user))
            .and_where(filter)
            .take(),
    )
}
fn participant(user: Expr) -> Expr {
    has_role(user, col("r", "role").eq("participant"))
}
fn senior() -> Expr {
    has_role(
        col("p", "id"),
        col("r", "role").is_in(["admin", "management"]),
    )
}
fn learner() -> SelectStatement {
    Query::select()
        .column(("a", "id"))
        .from_as(("private", "reader_identity"), "a")
        .join_as(
            InnerJoin,
            ("auth", "users"),
            "u",
            col("u", "id")
                .eq(a("id"))
                .and(col("u", "email_confirmed_at").is_not_null()),
        )
        .and_where(a("participant").or(a("operational")))
        .and_where(participant(a("id")))
        .take()
}
// A licence's grace period is read-only.
fn licensed_until(end: &'static str) -> Expr {
    let now = || Expr::from(Func::cust("pg_catalog.statement_timestamp"));
    let enabled = col("i", "edition").eq("internal").and(col("i", "enabled"));
    enabled.or(col("i", "edition")
        .ne("internal")
        .and(col("i", "licensed_release").equals(("i", "installed_release")))
        .and(col("i", "starts_at").lte(now()))
        .and(now().lt(col("i", end))))
}
fn companies() -> SelectStatement {
    let manages = Expr::exists(
        Query::select()
            .expr(1)
            .from(("private", MANAGER))
            .and_where(Expr::col("org").equals(("o", "id")))
            .take(),
    );
    let pending = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", MEMBERS), "m")
            .join_as(
                InnerJoin,
                ("private", LEARNER),
                "l",
                col("m", "user_id").equals(("l", "id")),
            )
            .and_where(col("m", "organisation_id").equals(("o", "id")))
            .and_where(col("m", "status").eq("pending"))
            .take(),
    );
    Query::select()
        .columns([("o", "id"), ("o", "name"), ("i", "edition")])
        .from_as(("public", "organisations"), "o")
        .join_as(
            InnerJoin,
            ("private", "reader_installation"),
            "i",
            Expr::val(true),
        )
        .and_where(col("o", "archived_at").is_null())
        .and_where(licensed_until("grace_until"))
        .and_where(manages.or(pending))
        .take()
}
fn live_org() -> Expr {
    col("o", "id")
        .eq(a("org"))
        .and(col("o", "archived_at").is_null())
}
fn access() -> SelectStatement {
    Query::select()
        .column(("a", "org"))
        .expr_as(col("c", "id").is_not_null(), "standard")
        .expr_as(col("i", "enabled"), "platform")
        .columns([("a", "edition"), ("p", "enabled"), ("p", "activation")])
        .from_as(("private", MANAGER), "a")
        .join_as(
            InnerJoin,
            ("private", "reader_installation"),
            "i",
            Expr::val(true),
        )
        .join_as(
            LeftJoin,
            ("private", "participant_companies"),
            "c",
            col("c", "id").eq(a("org")),
        )
        .join_as(LeftJoin, ("public", "organisations"), "o", live_org())
        .join_as(
            LeftJoin,
            ("private", "company_premium_settings"),
            "p",
            col("p", "organisation_id").equals(("o", "id")),
        )
        .take()
}
fn roster() -> SelectStatement {
    let internal = || a("edition").eq("internal");
    Query::select()
        .columns([
            ("p", "id"),
            ("p", "luminovia_user_id"),
            ("p", "display_name"),
            ("m", "joined_at"),
            ("m", "version"),
            ("m", "organisation_id"),
        ])
        .expr_as(
            Expr::case(internal(), col("m", "company_reference")),
            "company_reference",
        )
        .expr_as(col("c", "id"), "class_id")
        .expr_as(col("c", "name"), "class_name")
        .from_as(("private", MANAGER), "a")
        .join_as(
            InnerJoin,
            ("private", "participant_companies"),
            "o",
            col("o", "id").eq(a("org")),
        )
        .join_as(
            InnerJoin,
            ("private", MEMBERS),
            "m",
            col("m", "organisation_id")
                .equals(("o", "id"))
                .and(col("m", "status").eq("active")),
        )
        .join_as(
            InnerJoin,
            ("public", "profiles"),
            "p",
            col("p", "id")
                .equals(("m", "user_id"))
                .and(col("p", "active")),
        )
        .join_as(
            LeftJoin,
            ("private", "course_classes"),
            "c",
            internal()
                .and(col("c", "id").equals(("m", "class_id")))
                .and(col("c", "organisation_id").equals(("o", "id"))),
        )
        .and_where(participant(col("p", "id")))
        .take()
}
fn internal() -> SelectStatement {
    Query::select()
        .column(("a", Asterisk))
        .from_as(("private", MANAGER), "a")
        .join_as(
            InnerJoin,
            ("private", "participant_companies"),
            "c",
            col("c", "id").eq(a("org")),
        )
        .and_where(a("edition").eq("internal"))
        .take()
}
fn target() -> SelectStatement {
    Query::select()
        .column(("a", Asterisk))
        .from_as(("private", "participant_internal"), "a")
        .join_as(
            InnerJoin,
            ("private", "participant_roster"),
            "r",
            col("r", "id")
                .eq(a("target"))
                .and(col("r", "organisation_id").eq(a("org"))),
        )
        .take()
}
fn profile() -> SelectStatement {
    let staff = a("users")
        .and(a("roles"))
        .and(a("admin").or(a("management").and(senior().not())));
    let other = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", MEMBERS), "m")
            .and_where(col("m", "user_id").equals(("p", "id")))
            .and_where(col("m", "organisation_id").ne(a("org")))
            .and_where(col("m", "status").eq("active"))
            .take(),
    );
    let extra = has_role(col("p", "id"), col("r", "role").ne("participant"));
    Query::select()
        .columns([("p", "display_name"), ("p", "locale"), ("p", "time_zone")])
        .from_as(("private", TARGET), "a")
        .join_as(
            InnerJoin,
            ("public", "profiles"),
            "p",
            col("p", "id").eq(a("target")),
        )
        .and_where(col("p", "id").ne(a("id")))
        .and_where(staff.or(a("client").and(other.not()).and(extra.not())))
        .take()
}
fn employer() -> SelectStatement {
    Query::select()
        .column(("a", Asterisk))
        .from_as(("private", "participant_scope"), "a")
        .join_as(
            InnerJoin,
            ("public", "organisations"),
            "o",
            col("o", "id").eq(a("org")),
        )
        .and_where(a("organisations"))
        .and_where(a("users"))
        .and_where(a("roles"))
        .and_where(a("gross").or(a("edition").eq("internal")))
        .take()
}
fn employee() -> SelectStatement {
    Query::select()
        .columns([
            ("m", "user_id"),
            ("p", "display_name"),
            ("u", "email"),
            ("p", "active"),
            ("m", "created_at"),
        ])
        .expr_as(senior(), "senior")
        .from_as(("private", "participant_employer"), "a")
        .join_as(
            InnerJoin,
            ("public", "client_organisation_memberships"),
            "m",
            col("m", "organisation_id").eq(a("org")),
        )
        .join_as(
            InnerJoin,
            ("public", "profiles"),
            "p",
            col("p", "id").equals(("m", "user_id")),
        )
        .join_as(
            InnerJoin,
            ("auth", "users"),
            "u",
            col("u", "id").equals(("p", "id")),
        )
        .and_where(col("m", "removed_at").is_null())
        .and_where(has_role(col("p", "id"), col("r", "role").eq("client")))
        .take()
}
fn invitation(link: bool) -> SelectStatement {
    let mut q = Query::select();
    q.columns([
        ("c", "id"),
        ("c", "name"),
        ("m", "version"),
        ("r", "created_at"),
    ])
    .from_as(("private", LEARNER), "l")
    .join_as(
        InnerJoin,
        ("private", MEMBERS),
        "m",
        col("m", "user_id").equals(("l", "id")),
    )
    .join_as(
        InnerJoin,
        ("private", "participant_companies"),
        "c",
        col("c", "id").equals(("m", "organisation_id")),
    )
    .and_where(col("m", "status").eq("pending"));
    if link {
        q.column(("r", "expires_at"))
            .join_as(
                InnerJoin,
                ("private", LINK),
                "r",
                col("r", "id")
                    .equals(("m", "link_request_id"))
                    .and(col("r", "target_user_id").equals(("l", "id"))),
            )
            .and_where(col("r", "status").eq("pending"));
    } else {
        q.join_as(
            InnerJoin,
            ("public", "invitation_requests"),
            "r",
            col("r", "id").equals(("m", "invitation_id")),
        )
        .and_where(col("r", "status").eq("sent"));
    }
    q
}
fn summary(table: &'static str) -> SelectStatement {
    Query::select()
        .columns([("r", "id"), ("r", "created_at")])
        .from_as(("private", table), "r")
        .join_as(
            InnerJoin,
            ("private", "participant_internal"),
            "a",
            a("org").equals(("r", "organisation_id")),
        )
        .take()
}
fn receipts() -> SelectStatement {
    Query::select()
        .columns([("e", "id"), ("e", "action"), ("e", "created_at")])
        .from_as(("public", "audit_events"), "e")
        .join_as(
            InnerJoin,
            ("private", "participant_internal"),
            "a",
            a("org").equals(("e", "resource_id")),
        )
        .and_where(col("e", "action").is_in([
            "company.participant_link_accepted",
            "company.participant_reference_changed",
        ]))
        .take()
}
fn events() -> SelectStatement {
    Query::select()
        .columns([("e", "id"), ("e", "kind"), ("e", "occurred_at")])
        .from_as(("private", "company_participant_activity"), "e")
        .join_as(
            InnerJoin,
            ("private", "participant_internal"),
            "a",
            a("org").equals(("e", "organisation_id")),
        )
        .take()
}
fn courses() -> SelectStatement {
    let offered = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("public", "jobs"), "j")
            .and_where(col("j", "course_run_id").equals(("r", "id")))
            .and_where(col("j", "status").is_in(["published", "filled"]))
            .take(),
    );
    Query::select()
        .columns([
            ("r", "id"),
            ("t", "title"),
            ("r", "time_zone"),
            ("r", "published"),
            ("e", "status"),
        ])
        .expr_as(offered, "offered")
        .from_as(("private", TARGET), "a")
        .join_as(
            InnerJoin,
            ("public", "course_runs"),
            "r",
            col("r", "organisation_id")
                .eq(a("org"))
                .and(col("r", "archived_at").is_null()),
        )
        .join_as(
            InnerJoin,
            ("public", "course_templates"),
            "t",
            col("t", "id").equals(("r", "template_id")),
        )
        .join_as(
            LeftJoin,
            ("public", "course_enrolments"),
            "e",
            col("e", "course_run_id")
                .equals(("r", "id"))
                .and(col("e", "user_id").eq(a("target"))),
        )
        .take()
}
fn sessions() -> SelectStatement {
    Query::select()
        .columns([
            ("s", "course_run_id"),
            ("s", "starts_at"),
            ("s", "ends_at"),
            ("m", "register_status"),
            ("m", "state"),
        ])
        .from_as(("private", "participant_courses"), "c")
        .join_as(
            InnerJoin,
            ("public", "course_sessions"),
            "s",
            col("s", "course_run_id").equals(("c", "id")),
        )
        .join_as(
            LeftJoin,
            ("private", "course_attendance"),
            "m",
            col("m", "session_id")
                .equals(("s", "id"))
                .and(col("m", "user_id").eq(scalar_field(TARGET, "target"))),
        )
        .take()
}
fn writer() -> SelectStatement {
    // Accepting a link always targets the verified learner, regardless of the user pin.
    let accept = Query::select()
        .column(("l", "id"))
        .expr(org())
        .columns([("l", "id"), ("i", "edition")])
        .from_as(("private", LEARNER), "l")
        .join_as(
            InnerJoin,
            ("private", "reader_installation"),
            "i",
            Expr::val(true),
        )
        .and_where(path().eq(ACCEPT))
        .take();
    Query::select()
        .columns([("a", "id"), ("a", "org"), ("a", "target"), ("a", "edition")])
        .from_as(("private", MANAGER), "a")
        .and_where(path().is_in([
            "/rpc/set_account_roles_checked",
            INVITE,
            REMOVE,
            CLASS,
            ASSIGN,
            PROFILE,
        ]))
        .union(UnionType::All, accept)
        .take()
}
fn writable() -> SelectStatement {
    Query::select()
        .column(("a", Asterisk))
        .from_as(("private", "participant_writer"), "a")
        .join_as(InnerJoin, ("public", "organisations"), "o", live_org())
        .join_as(
            InnerJoin,
            ("private", "reader_installation"),
            "i",
            Expr::val(true),
        )
        .and_where(licensed_until("expires_at"))
        .take()
}

#[test]
fn accepting_an_invitation_never_uses_the_manager_target() {
    use sea_query::PostgresQueryBuilder;
    let sql = writer().to_string(PostgresQueryBuilder);
    let (_, accept) = sql.split_once("UNION ALL").unwrap();
    assert!(accept.contains(ACCEPT));
    assert!(accept.contains(LEARNER));
    assert_eq!(accept.matches(r#""l"."id""#).count(), 2);
    assert!(!accept.contains("target"));
    assert!(
        companies()
            .to_string(PostgresQueryBuilder)
            .contains("grace_until")
    );
    let write = writable().to_string(PostgresQueryBuilder);
    assert!(write.contains("expires_at"));
    assert!(!write.contains("grace_until"));
}
