use super::*;
use luminovia_backend::file_verification::{
    ACADEMY_FORMAT, FILE_VALIDATION_RECEIPT, SCANNER_PREFIX,
};
use sea_query::PostgresQueryBuilder;

#[test]
fn actor_keeps_route_gates_and_nullable_scope_keys() {
    let sql = identity::discussion_actor().to_string(PostgresQueryBuilder);
    for (setting, field) in [
        ("run", "run"),
        ("room", "room"),
        ("org", "org"),
        ("user", "user"),
        ("doc", "doc"),
        ("version", "version"),
    ] {
        assert!(sql.contains(&format!("'luminovia.discussion_{setting}'")));
        assert!(sql.contains(&format!(r#"AS "{field}_key""#)));
    }
    for route in [
        "/rpc/course_chat_protection",
        "/rpc/import_chat_archive",
        "/rpc/import_chat_message_drafts",
        "/rpc/course_chat_rooms",
    ] {
        assert!(sql.contains(route));
    }
}

#[test]
fn file_projections_require_customer_receipts_in_the_external_branch() {
    for sql in [inspection::discussion_files(), upload::discussion_upload()]
        .map(|query| query.to_string(PostgresQueryBuilder))
    {
        for fence in [
            "learning_file_fences",
            "academy_course_material_intake",
            "expected_sha256",
            SCANNER_PREFIX,
            FILE_VALIDATION_RECEIPT,
            ACADEMY_FORMAT,
        ] {
            assert!(sql.contains(fence), "{fence} missing from {sql}");
        }
    }
}
