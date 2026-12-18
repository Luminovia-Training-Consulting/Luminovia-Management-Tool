//! Print only. The installer must run as an operator able to see all cron jobs.
//! Intentionally single-use: never overwrite an existing schema or cursor.
use super::{
    JOBS, LOGIN,
    scheduler::{self, Access},
};
use sea_query::{Expr, ExprTrait, PostgresQueryBuilder, Query};
use std::io::{self, Write};

pub(crate) fn emit(w: &mut impl Write) -> io::Result<()> {
    let preflight = super::scheduler::cron_install(LOGIN);
    writeln!(
        w,
        r#"begin;
set local search_path='';
{preflight};
create schema maintenance;
revoke all on schema maintenance from public,anon,authenticated,service_role;
grant usage on schema maintenance to {LOGIN};
create table maintenance.schedule(job text primary key,enabled boolean not null default false,last_slot bigint not null default -1);
revoke all on maintenance.schedule from public,anon,authenticated,service_role,{LOGIN};"#
    )?;
    let legacy = scheduler::legacy(
        "lock_only",
        JOBS.map(|(job, _, routine)| (format!("portal-{job}-retention"), routine)),
    );
    let installed = Expr::exists(
        Query::select()
            .expr(1)
            .from(("private", "installation_identity"))
            .and_where(scheduler::current_installation(
                "luminovia.maintenance_installation",
            ))
            .take(),
    );
    let identity = Query::select()
        .expr_as(
            scheduler::trusted("maintenance", LOGIN).and(installed),
            "ready",
        )
        .take();
    let cursor = Query::select()
        .columns(["job", "last_slot"])
        .from(("maintenance", "schedule"))
        .and_where(Expr::col("enabled"))
        .and_where(Expr::col("job").eq(scheduler::setting("luminovia.maintenance_job")))
        .and_where(scheduler::ready("maintenance"))
        .take();
    for (name, query, access) in [
        ("legacy", legacy, Access::Legacy),
        ("identity", identity, Access::Read),
        ("cursor", cursor, Access::Cursor),
    ] {
        scheduler::view(w, "maintenance", LOGIN, name, query, access)?;
    }
    for (job, _, _) in JOBS {
        let insert = Query::insert()
            .into_table(("maintenance", "schedule"))
            .columns(["job"])
            .values([Expr::val(job)])
            .map_err(io::Error::other)?
            .to_string(PostgresQueryBuilder);
        writeln!(w, "{insert};")?;
    }
    super::retention::install(w)?;
    writeln!(w, "commit;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn emits_schedule_inserts_via_sea_query() {
        let mut out = Vec::new();
        emit(&mut out).unwrap();
        let sql = String::from_utf8(out).unwrap();
        for (job, _, _) in JOBS {
            assert!(
                sql.contains(&format!(
                    r#"INSERT INTO "maintenance"."schedule" ("job") VALUES ('{job}');"#
                )),
                "missing schedule insert for {job}"
            );
        }
        assert!(sql.starts_with("begin;\n"));
        assert!(sql.ends_with("commit;\n"));
    }
}
