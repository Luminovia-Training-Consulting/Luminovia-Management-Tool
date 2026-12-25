//! Keep self-service independent of staff-wide projections. Notes stay private.
use super::{
    Projection,
    commands::{Commands, Definition, scalar_field, uid},
};
use sea_query::{
    Expr, ExprTrait,
    JoinType::{InnerJoin, LeftJoin},
    Query, SelectStatement,
};

const STAFF: [&str; 5] = [
    "lecturer",
    "senior_lecturer",
    "admin",
    "owner",
    "management",
];
const CAPABILITIES: &str = "personal_capabilities";

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("personal_attention", attention()),
    built_view!("personal_capabilities", capabilities()),
    built_view!(
        "personal_notifications",
        personal(
            "private",
            "notification_preferences",
            [
                "chat",
                "forum",
                "job_updates",
                "reminders",
                "events",
                "invoices",
                "version",
                "delivery_channels",
                "delivery_channels_version"
            ]
        )
    ),
    built_view!(
        "personal_colors",
        personal(
            "private",
            "calendar_color_preferences",
            [
                "personal_event_color",
                "assignment_event_color",
                "customer_event_color",
                "version"
            ]
        )
    ),
    built_view!(
        "personal_availability",
        personal(
            "public",
            "lecturer_availability",
            [
                "id",
                "user_id",
                "kind",
                "starts_at",
                "ends_at",
                "time_zone",
                "notes",
                "share_with_management",
                "version",
                "created_at",
                "updated_at"
            ]
        )
    ),
    built_view!("personal_shared", shared()),
];

fn attention() -> SelectStatement {
    Query::select()
        .columns(
            [
                "enabled",
                "starts_minute",
                "ends_minute",
                "time_zone",
                "version",
            ]
            .map(|k| ("a", k)),
        )
        .expr_as(Expr::col(("p", "time_zone")), "default_zone")
        .from_as(("private", "reader_identity"), "i")
        .join_as(
            InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id")).equals(("i", "id")),
        )
        .join_as(
            LeftJoin,
            ("private", "attention_preferences"),
            "a",
            Expr::col(("a", "user_id")).equals(("i", "id")),
        )
        .and_where(Expr::col(("i", "operational")).or(Expr::col(("i", "participant"))))
        .take()
}

fn capabilities() -> SelectStatement {
    let has = |table: &'static str, condition: Expr| {
        Expr::exists(
            Query::select()
                .expr(1)
                .from(("private", table))
                .and_where(condition)
                .take(),
        )
    };
    Query::select()
        .column("id")
        .expr_as(
            has(
                "reader_grants",
                Expr::col("permission").eq("availability.read_shared"),
            ),
            "shared",
        )
        .expr_as(has("reader_roles", Expr::col("role").is_in(STAFF)), "staff")
        .from(("private", "reader_identity"))
        .and_where(Expr::col("operational"))
        .take()
}

fn personal<const N: usize>(
    schema: &'static str,
    table: &'static str,
    columns: [&'static str; N],
) -> SelectStatement {
    Query::select()
        .columns(columns)
        .from((schema, table))
        .and_where(Expr::col("user_id").eq(scalar_field(CAPABILITIES, "id")))
        .take()
}

fn shared() -> SelectStatement {
    let staff = Query::select()
        .expr(1)
        .from(("public", "user_roles"))
        .and_where(Expr::col("user_id").equals(("p", "id")))
        .and_where(Expr::col("role").is_in(STAFF))
        .take();
    Query::select()
        .columns([
            ("a", "id"),
            ("a", "user_id"),
            ("p", "display_name"),
            ("a", "kind"),
            ("a", "starts_at"),
            ("a", "ends_at"),
            ("a", "time_zone"),
        ])
        .from_as(("public", "lecturer_availability"), "a")
        .join_as(
            InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id"))
                .equals(("a", "user_id"))
                .and(Expr::col(("p", "active"))),
        )
        .and_where(Expr::col(("a", "share_with_management")))
        .and_where(scalar_field(CAPABILITIES, "shared"))
        .and_where(Expr::exists(staff))
        .take()
}

#[test]
fn management_calendar_omits_notes_and_requires_opt_in() {
    let sql = shared().to_string(sea_query::PostgresQueryBuilder);
    assert!(!sql.contains("notes"));
    for guard in [
        "share_with_management",
        "personal_capabilities",
        "active",
        "senior_lecturer",
    ] {
        assert!(sql.contains(guard), "{sql}");
    }
}
pub(super) fn commands(access: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    let defs: &[Definition<Expr>] = &[
        (
            "attention",
            "user_id,enabled,starts_minute,ends_minute,time_zone,version,updated_at",
            "private.attention_preferences",
            Expr::col("user_id").eq(uid()),
            "select,insert(user_id,enabled,starts_minute,ends_minute,time_zone),update(enabled,starts_minute,ends_minute,time_zone,version,updated_at)",
        ),
        (
            "notifications",
            "chat,forum,job_updates,reminders,events,invoices,version,updated_at,last_refresh_at,delivery_channels,delivery_channels_version",
            "private.notification_preferences",
            Expr::col("user_id").eq(uid()),
            "select,update",
        ),
        (
            "colors",
            "user_id,personal_event_color,assignment_event_color,customer_event_color,version,updated_at",
            "private.calendar_color_preferences",
            Expr::col("user_id").eq(uid()),
            "select,insert,update(personal_event_color,assignment_event_color,customer_event_color,version,updated_at)",
        ),
        (
            "availability",
            "id,user_id,kind,starts_at,ends_at,time_zone,notes,share_with_management,version,updated_at",
            "public.lecturer_availability",
            Expr::col("user_id").eq(uid()),
            "select,insert(id,user_id,kind,starts_at,ends_at,time_zone,notes,share_with_management),update(kind,starts_at,ends_at,time_zone,notes,share_with_management,version,updated_at),delete",
        ),
        (
            "events",
            "actor_id,action,resource_id,details",
            "public.audit_events",
            Expr::col("actor_id")
                .eq(uid())
                .and(Expr::col("action").is_in([
                    "availability.created",
                    "availability.updated",
                    "availability.removed",
                ])),
            "insert",
        ),
    ];
    access.install_built(
        "personal_write_",
        Expr::exists(
            Query::select()
                .expr(1)
                .from(("private", CAPABILITIES))
                .take(),
        ),
        defs,
    )
}
