use sea_query::{PostgresQueryBuilder, Query};
use std::io::{self, Write};

#[path = "accounts.rs"]
mod accounts;
#[path = "admission.rs"]
mod admission;
#[path = "facts.rs"]
mod facts;
#[path = "membership.rs"]
mod membership;
#[path = "requests.rs"]
mod requests;
use crate::academy::seats;

pub(super) fn install(out: &mut impl Write, login: &str) -> io::Result<()> {
    for (name, body) in [
        (
            "authority",
            facts::authority().to_string(PostgresQueryBuilder),
        ),
        ("setup", facts::setup().to_string(PostgresQueryBuilder)),
        ("licence", facts::licence().to_string(PostgresQueryBuilder)),
        (
            "seat_facts",
            seats::identity().to_string(PostgresQueryBuilder),
        ),
        ("recent", facts::recent().to_string(PostgresQueryBuilder)),
        ("pending", facts::pending().to_string(PostgresQueryBuilder)),
    ] {
        install_view(out, login, name, &body, "", "select")?;
    }

    for (name, query, permissions) in requests::statements()
        .into_iter()
        .chain(accounts::statements())
        .chain(admission::statements())
        .chain(membership::statements())
    {
        install_view(
            out,
            login,
            name,
            &query.to_string(PostgresQueryBuilder),
            " with local check option",
            permissions,
        )?;
    }

    let restriction = membership::audit();
    crate::audit_producers::IDENTITY.direct_source(out, login, restriction.clone())?;
    let audit = Query::select()
        .columns(["actor_id", "action", "resource_id", "details"])
        .from(("public", "audit_events"))
        .and_where(restriction)
        .to_string(PostgresQueryBuilder);
    install_view(
        out,
        login,
        "audit",
        &audit,
        " with local check option",
        "insert",
    )
}

fn install_view(
    out: &mut impl Write,
    login: &str,
    name: &str,
    body: &str,
    check: &str,
    permissions: &str,
) -> io::Result<()> {
    writeln!(
        out,
        r#"create or replace view private.identity_{name} with (security_barrier=true) as {body}{check};
 revoke all on private.identity_{name} from public,anon,authenticated,service_role;
 grant {permissions} on private.identity_{name} to "{login}";"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seat_facts_keep_shared_ctes_and_per_request_tokens() {
        let sql = seats::identity().to_string(PostgresQueryBuilder);
        assert_eq!(sql.matches("MATERIALIZED").count(), 3);
        assert!(sql.contains("UNION ALL"));
        assert!(sql.contains("gen_random_uuid()"));
    }

    #[test]
    fn membership_keeps_correlated_tenant_and_user() {
        let statements = membership::statements();
        let sql = statements[1].1.to_string(PostgresQueryBuilder);
        assert!(sql.contains(r#"("organisation_id", "user_id") IN (SELECT "org", "target""#));
        assert!(sql.contains("'creation', 'academy', 'invitation'"));
    }
}
