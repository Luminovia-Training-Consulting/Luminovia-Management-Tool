use super::*;
use sea_query::PostgresQueryBuilder;

#[test]
fn booking_scope_keeps_manager_or_own_claim_and_capacity_stays_confirmed() {
    let bookings = calendar::dispatch_bookings().to_string(PostgresQueryBuilder);
    assert!(bookings.contains(r#""a"."manager" OR "c"."lecturer_id" = auth.uid()"#));
    assert!(bookings.contains(r#""i"."claim_id" = "c"."id""#));
    let capacity = calendar::dispatch_capacity().to_string(PostgresQueryBuilder);
    assert!(capacity.contains(r#""c"."status" = 'confirmed'"#));
}

#[test]
fn dispatch_write_gates_jobs_and_company_scope_independently() {
    let mut output = Vec::new();
    commands(&mut Commands::new(&mut output, Some("dispatch_fixture"))).unwrap();
    let sql = String::from_utf8(output).unwrap();
    let view = |name| {
        sql.split_once(&format!(
            "create or replace view private.dispatch_write_{name} "
        ))
        .unwrap()
        .1
        .split_once(';')
        .unwrap()
        .0
    };
    assert!(
        view("details").contains(r#"FROM "private"."dispatch_scope" WHERE "manager" OR "company""#)
    );
    assert!(view("classes").contains(r#"SELECT "id" FROM "private"."dispatch_companies""#));
    assert!(view("brief").contains(r#"SELECT "manager" FROM "private"."market_actor""#));
}
