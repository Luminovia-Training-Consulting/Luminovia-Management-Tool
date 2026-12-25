//! An export is always self-only, even for qualification verifiers.
use super::Projection;
use sea_query::{
    Expr, ExprTrait,
    JoinType::{InnerJoin, LeftJoin},
    Query, SelectStatement,
};

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("passport_owner", passport_owner()),
    built_view!("passport_topics", passport_topics()),
    built_view!("passport_versions", passport_versions()),
    built_view!("passport_attestations", passport_attestations()),
];

fn c(alias: &'static str, field: &'static str) -> Expr {
    Expr::col((alias, field))
}

fn passport_owner() -> SelectStatement {
    Query::select()
        .columns([("a", "id"), ("p", "display_name"), ("p", "time_zone")])
        .expr_as(c("d", "user_id").is_not_null(), "declared")
        .columns([
            ("d", "country"),
            ("d", "languages"),
            ("d", "teaching_experience"),
        ])
        .from_as(("private", "profiles_actor"), "a")
        .join_as(
            InnerJoin,
            ("private", "skill_people"),
            "s",
            c("s", "id").equals(("a", "id")).and(c("s", "own")),
        )
        .join_as(
            InnerJoin,
            ("public", "profiles"),
            "p",
            c("p", "id").equals(("a", "id")),
        )
        .join_as(
            LeftJoin,
            ("public", "profile_details"),
            "d",
            c("d", "user_id").equals(("a", "id")),
        )
        .and_where(c("a", "path").eq("/rpc/own_qualification_passport"))
        .take()
}

fn passport_choices() -> SelectStatement {
    Query::select()
        .from_as(("private", "passport_owner"), "a")
        .join_as(
            InnerJoin,
            ("private", "skill_choices"),
            "l",
            c("l", "user_id").equals(("a", "id")),
        )
        .take()
}

fn passport_topics() -> SelectStatement {
    let proof = Query::select()
        .columns([
            ("v", "original_name"),
            ("v", "version"),
            ("v", "sha256"),
            ("e", "created_at"),
        ])
        .from_as(("public", "document_versions"), "v")
        .join_as(
            InnerJoin,
            ("public", "documents"),
            "d",
            c("d", "id").equals(("v", "document_id")),
        )
        .and_where(c("v", "id").equals(("e", "document_version_id")))
        .and_where(c("e", "withdrawn_at").is_null())
        .and_where(c("d", "owner_id").equals(("a", "id")))
        .and_where(c("d", "kind").eq("certificate"))
        .and_where(c("d", "scope").eq("personal"))
        .and_where(c("d", "deleted_at").is_null())
        .and_where(c("v", "status").eq("clean"))
        .and_where(c("v", "sha256").equals(("e", "sha256")))
        .take();
    passport_choices()
        .columns([("t", "id"), ("t", "label_de"), ("t", "label_en")])
        .expr_as(c("t", "archived_at").is_not_null(), "archived")
        .columns([("l", "verified"), ("l", "valid_until")])
        .expr_as(c("l", "version"), "record_version")
        .expr_as(c("s", "evidence_id").is_not_null(), "bound")
        .expr_as(c("e", "withdrawn_at").is_not_null(), "withdrawn")
        .columns([
            ("proof", "original_name"),
            ("proof", "version"),
            ("proof", "sha256"),
        ])
        .expr_as(c("proof", "created_at"), "bound_at")
        .join_as(
            InnerJoin,
            ("public", "topics"),
            "t",
            c("t", "id").equals(("l", "topic_id")),
        )
        .join_as(
            LeftJoin,
            ("private", "qualification_states"),
            "s",
            c("s", "user_id")
                .equals(("l", "user_id"))
                .and(c("s", "topic_id").equals(("l", "topic_id"))),
        )
        .join_as(
            LeftJoin,
            ("private", "qualification_evidence"),
            "e",
            c("e", "id")
                .equals(("s", "evidence_id"))
                .and(c("e", "user_id").equals(("a", "id")))
                .and(c("e", "topic_id").equals(("t", "id"))),
        )
        .join_lateral(LeftJoin, proof, "proof", Expr::val(true))
        .take()
}

fn passport_attestation_rows() -> SelectStatement {
    passport_choices()
        .join_as(
            InnerJoin,
            ("private", "qualification_events"),
            "x",
            c("x", "user_id")
                .equals(("l", "user_id"))
                .and(c("x", "topic_id").equals(("l", "topic_id")))
                .and(c("x", "action").eq("attest")),
        )
        .take()
}

fn passport_versions() -> SelectStatement {
    passport_attestation_rows()
        .columns([("x", "topic_id"), ("x", "version")])
        .take()
}

fn passport_attestations() -> SelectStatement {
    passport_attestation_rows()
        .columns([
            ("x", "topic_id"),
            ("x", "id"),
            ("x", "version"),
            ("x", "created_at"),
            ("x", "basis"),
            ("x", "verified"),
            ("x", "valid_until"),
        ])
        .expr_as(c("e", "sha256"), "evidence_sha256")
        .expr_as(c("e", "withdrawn_at").is_not_null(), "evidence_withdrawn")
        .join_as(
            LeftJoin,
            ("private", "qualification_evidence"),
            "e",
            c("e", "id")
                .equals(("x", "evidence_id"))
                .and(c("e", "user_id").equals(("a", "id")))
                .and(c("e", "topic_id").equals(("l", "topic_id"))),
        )
        .take()
}

#[test]
fn passport_is_self_only_and_proof_is_optional_and_hash_pinned() {
    let owner = passport_owner().to_string(sea_query::PostgresQueryBuilder);
    assert!(owner.contains("/rpc/own_qualification_passport") && owner.contains(r#""s"."own""#));
    let topics = passport_topics().to_string(sea_query::PostgresQueryBuilder);
    for marker in [
        "LEFT JOIN LATERAL",
        r#""v"."sha256" = "e"."sha256""#,
        r#""e"."withdrawn_at" IS NULL"#,
        r#""d"."owner_id" = "a"."id""#,
    ] {
        assert!(topics.contains(marker), "{topics}");
    }
}
