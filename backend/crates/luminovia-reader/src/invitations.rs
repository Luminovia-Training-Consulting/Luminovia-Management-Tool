//! An organizer may manage the recipients of the current event revision.
//! Everyone else can access only their own invitations and replies.
use crate::{
    Projection,
    commands::{Commands, scalar_field, uid},
    reader_scope::grant,
};
use sea_query::{Expr, ExprTrait, JoinType::InnerJoin, Query, SelectStatement};
pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("invite_actor", actor()),
    built_view!("invite_events", events()),
    built_view!("invite_people", people()),
    built_view!("invite_roster", roster()),
];

fn actor() -> SelectStatement {
    Query::select()
        .column(("a", "id"))
        .expr_as(grant("courses.manage"), "manager")
        .from_as(("private", "personal_capabilities"), "a")
        .from_as(("private", "reader_installation"), "i")
        .and_where(Expr::col(("i", "edition")).eq("internal"))
        .take()
}

fn current_event(invitation: &'static str) -> Expr {
    Expr::col(("e", "id"))
        .equals((invitation, "event_id"))
        .and(Expr::col(("e", "version")).equals((invitation, "event_version")))
}
fn addressed_to_actor() -> Expr {
    Expr::col(("r", "recipient_id"))
        .equals(("a", "id"))
        .and(Expr::col(("r", "withdrawn")).not())
}

fn events() -> SelectStatement {
    let invited = Query::select()
        .expr(1)
        .from_as(("private", "global_event_invitations"), "r")
        .and_where(current_event("r"))
        .and_where(addressed_to_actor())
        .take();
    Query::select()
        .columns(
            [
                "id",
                "version",
                "starts_at",
                "ends_at",
                "title",
                "time_zone",
            ]
            .map(|k| ("e", k)),
        )
        .from_as(("public", "global_events"), "e")
        .from_as(("private", "invite_actor"), "a")
        .and_where(Expr::col(("e", "published")))
        .and_where(Expr::col(("e", "archived_at")).is_null())
        .and_where(Expr::col(("a", "manager")).or(Expr::exists(invited)))
        .take()
}
fn manager() -> Expr {
    scalar_field("invite_actor", "manager")
}
fn people() -> SelectStatement {
    let eligible = Query::select()
        .expr(1)
        .from(("public", "user_roles"))
        .and_where(Expr::col("user_id").equals(("p", "id")))
        .and_where(Expr::col("role").is_in([
            "owner",
            "admin",
            "management",
            "lecturer",
            "senior_lecturer",
            "client",
        ]))
        .take();
    Query::select()
        .column(("p", "id"))
        .expr_as(Expr::col(("p", "luminovia_user_id")), "code")
        .columns([("p", "display_name"), ("p", "active")])
        .expr_as(Expr::exists(eligible), "eligible")
        .from_as(("public", "profiles"), "p")
        .and_where(manager())
        .take()
}
fn roster() -> SelectStatement {
    Query::select()
        .columns(
            [
                "event_id",
                "event_version",
                "recipient_id",
                "revision",
                "response",
                "withdrawn",
            ]
            .map(|k| ("r", k)),
        )
        .from_as(("private", "global_event_invitations"), "r")
        .join_as(
            InnerJoin,
            ("private", "invite_events"),
            "e",
            current_event("r"),
        )
        .join_as(
            InnerJoin,
            ("private", "invite_actor"),
            "a",
            Expr::col(("a", "manager")).or(addressed_to_actor()),
        )
        .take()
}

pub(super) fn commands(access: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    let gate = Expr::exists(
        Query::select()
            .expr(1)
            .from(("private", "invite_actor"))
            .take(),
    );
    let current = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", "invite_events"), "e")
            .and_where(current_event("global_event_invitations"))
            .take(),
    );
    let recipient = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", "invite_roster"), "r")
            .and_where(Expr::col(("r", "recipient_id")).equals(("notifications", "user_id")))
            .and_where(Expr::col(("r", "event_id")).equals(("notifications", "resource_id")))
            .and_where(Expr::col(("r", "withdrawn")).not())
            .take(),
    );
    let notice = Expr::col("kind").eq("calendar_invitation");
    let definitions = [
        (
            "edit",
            "event_id,event_version,recipient_id,invited_by,revision,withdrawn,response",
            "private.global_event_invitations",
            manager().and(current.clone()),
            "select,insert(event_id,event_version,recipient_id,invited_by),update(withdrawn,response,invited_by,revision)",
        ),
        (
            "reply",
            "event_id,event_version,recipient_id,response,revision",
            "private.global_event_invitations",
            Expr::col("recipient_id")
                .eq(uid())
                .and(Expr::col("withdrawn").not())
                .and(current),
            "select,update(response,revision)",
        ),
        (
            "notice",
            "user_id,kind,resource_id,created_at,read_at,id",
            "public.notifications",
            notice.clone().and(manager()).and(recipient),
            "select,insert(user_id,kind,resource_id),update(read_at,created_at)",
        ),
        (
            "seen",
            "resource_id,read_at",
            "public.notifications",
            notice.and(Expr::col("user_id").eq(uid())),
            "select,update(read_at)",
        ),
    ];
    access.install_built("invite_", gate, &definitions)
}

#[test]
fn replies_are_scoped_to_the_current_recipients_revision() {
    let mut output = Vec::new();
    commands(&mut Commands::new(&mut output, Some("writer_fixture"))).unwrap();
    let installed = String::from_utf8(output).unwrap();
    let reply = installed
        .split_once("create or replace view private.invite_reply ")
        .unwrap()
        .1
        .split_once("with local check option")
        .unwrap()
        .0;
    for condition in [
        r#""recipient_id" = (SELECT auth.uid())"#,
        r#"NOT "withdrawn""#,
        r#""e"."id" = "global_event_invitations"."event_id""#,
        r#""e"."version" = "global_event_invitations"."event_version""#,
    ] {
        assert!(reply.contains(condition), "{reply}");
    }
    assert!(installed.contains(
        "grant select,update(response,revision) on private.invite_reply to authenticated;"
    ));
}
