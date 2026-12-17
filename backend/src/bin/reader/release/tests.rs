use super::*;
use sea_query::PostgresQueryBuilder;

#[test]
fn release_target_keeps_request_pins_and_actor_restrictions() {
    let sql = target::release_target().to_string(PostgresQueryBuilder);
    for condition in [
        "'luminovia.release_id'",
        "'luminovia.replacement_id'",
        "'luminovia.substitution_id'",
        r#""a"."id" = ANY("o"."invited_user_ids")"#,
        r#""sub"."target_user_id" = "a"."id""#,
        r#""sub"."status" IN ('pending', 'accepting')"#,
        r#""a"."teacher" AND "c"."own""#,
    ] {
        assert!(sql.contains(condition), "{condition} missing from {sql}");
    }
}

#[test]
fn retirement_and_withdrawal_writes_keep_the_lecturer_guard() {
    let mut output = Vec::new();
    commands(&mut Commands::new(&mut output, Some("release_fixture"))).unwrap();
    let sql = String::from_utf8(output).unwrap();
    let (_, items) = sql
        .split_once("create or replace view private.release_write_items ")
        .unwrap();
    let (definition, _) = items.split_once(';').unwrap();
    assert!(definition.contains(r#""claim_id" = (SELECT "id" FROM "private"."release_target")"#));
    assert!(
        definition
            .contains(r#""lecturer_id" = (SELECT "lecturer_id" FROM "private"."release_target")"#)
    );
    assert!(sql.contains(r#""pending"."claim_id" = "t"."id""#));
    assert!(sql.contains(r#""pending"."original_claim_id" = "t"."id""#));
}
