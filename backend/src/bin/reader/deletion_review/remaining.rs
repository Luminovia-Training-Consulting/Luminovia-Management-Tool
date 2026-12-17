//! Additional deletion preview/confirmation views for the isolated reviewer.
//! No grants to the ordinary API login, and no new grants on source tables.
use super::super::{access, audience, chat};
use std::io::{self, Write};

use sea_query::{CommonTableExpression, PostgresQueryBuilder, QueryBuilder, WithClause};

#[path = "remaining/keys.rs"]
mod keys;
#[path = "remaining/room.rs"]
mod room;

const ROOM_PROJECTIONS: &[&str] = &[
    "reader_roles",
    "reader_grants",
    "dashboard_memberships",
    "reader_lms_clients",
    "reader_company_blocks",
    "reader_blocked_jobs",
    "reader_unblocked_jobs",
    "reader_chat_runs",
    "reader_chat_teachers",
    "reader_chat_peers",
    "reader_chat_history",
    "reader_chat_contacts",
    "reader_task_rooms",
];

fn local_sources(rows: &str) -> String {
    // These are fixed registry queries. Localize both legacy unquoted table
    // names and the schema-qualified identifiers emitted by SeaQuery.
    let mut local = rows.to_owned();
    for name in ["dashboard_reader", "reader_identity"]
        .into_iter()
        .chain(ROOM_PROJECTIONS.iter().copied())
    {
        let quoted = format!(r#""private"."{name}""#);
        if local.contains(&quoted) {
            local = local.replace(&quoted, &format!(r#""{name}""#));
        }
        let qualified = format!("private.{name}");
        let mut before = local.len();
        while let Some(start) = local[..before].rfind(&qualified) {
            before = start;
            let end = start + qualified.len();
            let ident = |b: &u8| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'$');
            if local.as_bytes()[..start].last().is_some_and(ident)
                || local.as_bytes().get(end).is_some_and(ident)
            {
                continue;
            }
            local.replace_range(start..end, name);
        }
    }
    local
}

pub(crate) fn install(out: &mut impl Write, login: &str) -> io::Result<()> {
    super::validate(login)?;
    let check = super::reviewer_check(login);
    let review_actor =
        super::preview::review_actor(login).to_string(sea_query::PostgresQueryBuilder);
    let block_label = keys::block_label().to_string(PostgresQueryBuilder);
    writeln!(
        out,
        r#"
{check};
create or replace view private.deletion_review_actor with(security_barrier=true) as
 {review_actor};
revoke all on private.deletion_review_actor from public,anon,authenticated,service_role;

create or replace view private.deletion_block_label with(security_barrier=true) as
 {block_label};
revoke all on private.deletion_block_label from public,anon,authenticated,service_role;
grant select on private.deletion_block_label to "{login}";
"#
    )?;
    // Mirror internal room visibility with the same joins as the reader.
    // The original reader's session_user gate stays untouched. Only the
    // requested room and two ownership flags are exposed on this connection.
    let mut with = WithClause::new();
    for (name, query) in [
        ("dashboard_reader", room::dashboard_reader()),
        ("reader_identity", room::reader_identity()),
    ] {
        with.cte(
            CommonTableExpression::new()
                .table_name(name)
                .query(query)
                .to_owned(),
        );
    }
    let mut local = String::new();
    PostgresQueryBuilder.prepare_with_clause(&with, &mut local);
    writeln!(
        out,
        "create or replace view private.deletion_visible_room with(security_barrier=true) as {local}"
    )?;
    for view in access::MEMBERSHIPS
        .iter()
        .chain(audience::PROJECTIONS)
        .chain(chat::PROJECTIONS)
        .filter(|view| ROOM_PROJECTIONS.contains(&view.name))
    {
        let rows = local_sources(view.rows());
        writeln!(out, ", {} as ({rows})", view.name)?;
    }
    let visible = room::statement().to_string(PostgresQueryBuilder);
    writeln!(
        out,
        r#"{visible};
revoke all on private.deletion_visible_room from public,anon,authenticated,service_role;
grant select on private.deletion_visible_room to "{login}";"#
    )?;
    for (name, statement) in keys::keys() {
        let rows = statement.to_string(PostgresQueryBuilder);
        writeln!(
            out,
            r#"
create or replace view private.deletion_keys_{name} with(security_barrier=true) as
 {rows};
revoke all on private.deletion_keys_{name} from public,anon,authenticated,service_role;
grant select on private.deletion_keys_{name} to "{login}";"#
        )?;
    }
    super::locks::remaining(out, login)
}

#[test]
fn room_sources_localize_only_registered_symbols() {
    let source = r#"SELECT * FROM "private"."reader_identity" AS i
        JOIN private.reader_roles AS r ON true
        JOIN private.reader_roles_extra AS extra ON true
        JOIN "private"."reader_other" AS other ON true
        JOIN "private"."dashboard_reader" AS gate ON true"#;
    let local = local_sources(source);
    assert!(local.contains(r#"FROM "reader_identity" AS i"#));
    assert!(local.contains("JOIN reader_roles AS r"));
    assert!(local.contains("JOIN private.reader_roles_extra AS extra"));
    assert!(local.contains(r#"JOIN "private"."reader_other" AS other"#));
    assert!(local.contains(r#"JOIN "dashboard_reader" AS gate"#));
}

#[test]
fn reviewer_room_does_not_depend_on_ordinary_reader_views() {
    let mut buffer = Vec::new();
    install(&mut buffer, "review_login").unwrap();
    let sql = String::from_utf8(buffer).unwrap();
    let room = sql
        .split_once("private.deletion_visible_room with")
        .unwrap()
        .1
        .split_once(';')
        .unwrap()
        .0;
    for prefix in [
        "private.reader_",
        "private.dashboard_",
        r#""private"."reader_"#,
        r#""private"."dashboard_"#,
    ] {
        assert!(
            !room.contains(prefix),
            "unexpected reader dependency {prefix}"
        );
    }
    for source in ROOM_PROJECTIONS {
        assert_eq!(
            room.matches(&format!(", {source} as (")).count(),
            1,
            "{source}"
        );
    }
}
