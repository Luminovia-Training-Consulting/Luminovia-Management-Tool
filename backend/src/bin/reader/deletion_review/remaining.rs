//! Additional deletion preview/confirmation views for the isolated reviewer.
//! No grants to the ordinary API login, and no new grants on source tables.
use super::super::{access, audience, chat};
use std::io::{self, Write};

use sea_query::{CommonTableExpression, PostgresQueryBuilder, SelectStatement, WithClause};

#[path = "remaining/keys.rs"]
mod keys;
#[path = "remaining/room.rs"]
mod room;

use crate::reader_scope::Source;

fn sources(source: Source) -> impl Iterator<Item = (&'static str, SelectStatement)> {
    access::room_views(source)
        .chain(audience::room_views(source))
        .chain(chat::room_views(source))
}

fn visible_room() -> SelectStatement {
    let identity = [
        ("dashboard_reader", room::dashboard_reader()),
        ("reader_identity", room::reader_identity()),
    ];
    let mut clause = WithClause::new();
    for (name, query) in identity.into_iter().chain(sources(Source::Local)) {
        let mut cte = CommonTableExpression::new();
        cte.table_name(name).query(query);
        clause.cte(cte);
    }
    room::statement().with_cte(clause).take()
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
    let visible = visible_room().to_string(PostgresQueryBuilder);
    writeln!(
        out,
        r#"create or replace view private.deletion_visible_room with(security_barrier=true) as {visible};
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preview_uses_the_same_builders_as_the_reader() {
        let registry = access::MEMBERSHIPS
            .iter()
            .chain(audience::PROJECTIONS)
            .chain(chat::PROJECTIONS);
        let mut names = std::collections::BTreeSet::new();
        for (name, query) in sources(Source::Private) {
            assert!(names.insert(name), "{name}");
            let entry = registry
                .clone()
                .find(|view| view.name == name)
                .expect("registered source");
            assert_eq!(
                query.to_string(PostgresQueryBuilder),
                entry.rows(),
                "{name}"
            );
        }
        assert_eq!(names.len(), 13);
    }
    #[test]
    fn reviewer_room_does_not_depend_on_ordinary_reader_views() {
        let sql = visible_room().to_string(PostgresQueryBuilder);
        for prefix in [
            "private.reader_",
            "private.dashboard_",
            r#""private"."reader_"#,
            r#""private"."dashboard_"#,
        ] {
            assert!(
                !sql.contains(prefix),
                "unexpected reader dependency {prefix}"
            );
        }
        for (name, _) in sources(Source::Local) {
            assert_eq!(
                sql.matches(&format!(r#""{name}" AS ("#)).count(),
                1,
                "{name}"
            );
        }
        assert!(sql.contains(r#""private"."deletion_review_actor""#));
    }
}
