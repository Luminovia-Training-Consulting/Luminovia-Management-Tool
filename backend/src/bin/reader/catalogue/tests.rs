use super::*;

#[test]
fn catalogue_placement_and_own_expertise_keep_distinct_authorization() {
    let mut output = Vec::new();
    commands(&mut Commands::new(&mut output, Some("catalogue_fixture"))).unwrap();
    let sql = String::from_utf8(output).unwrap();
    let view = |name| {
        sql.split_once(&format!("create or replace view private.{name} "))
            .unwrap()
            .1
            .split_once(';')
            .unwrap()
            .0
    };
    let placement = view("grant_place_membership");
    assert!(placement.contains(r#""id" <> "target""#));
    assert!(placement.contains(r#"SELECT "enabled" FROM "private"."reader_installation""#));
    let expertise = view("own_expertise_links");
    assert!(expertise.contains("CURRENT_USER"));
    assert!(expertise.contains("'POST'"));
    assert!(expertise.contains(r#""user_id" = auth.uid()"#));
    assert!(expertise.contains(r#"NOT "verified""#));
    let activation = view("activation_profile");
    assert!(activation.contains(r#""id" <> auth.uid()"#));
}
