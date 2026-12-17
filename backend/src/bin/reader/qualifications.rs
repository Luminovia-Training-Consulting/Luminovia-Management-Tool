//! Only the owner can pick a certificate. Reviewers see the current,
//! unwithdrawn proof with a matching document owner and version hash.
use super::{
    Projection,
    commands::{scalar_field, uid},
};
use sea_query::{
    Expr, ExprTrait,
    JoinType::{InnerJoin, LeftJoin},
    Query, SelectStatement,
};
#[path = "qualifications/write.rs"]
mod write;
pub(super) use write::commands;

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("skill_people", people()),
    built_view!("skill_choices", choices()),
    built_view!("skill_documents", documents()),
    built_view!("skill_proofs", proofs()),
    built_view!("skill_log", log()),
];
fn col(a: &'static str, k: &'static str) -> Expr {
    Expr::col((a, k))
}

fn people() -> SelectStatement {
    let grant = Query::select()
        .expr(1)
        .from(("private", "reader_grants"))
        .and_where(Expr::col("permission").eq("qualifications.verify"))
        .take();
    let access = Query::select()
        .expr_as(Expr::exists(grant), "verify")
        .take();
    let teacher = Query::select()
        .expr(1)
        .from(("public", "user_roles"))
        .and_where(Expr::col("user_id").equals(("p", "id")))
        .and_where(Expr::col("role").is_in(["lecturer", "senior_lecturer"]))
        .take();
    let own = col("p", "id").eq(uid());
    Query::select()
        .column(("p", "id"))
        .expr_as(own.clone(), "own")
        .column(("a", "verify"))
        .from_as(("public", "profiles"), "p")
        .from_subquery(access, "a")
        .and_where(scalar_field("reader_identity", "operational"))
        .and_where(own.or(col("a", "verify")))
        .and_where(col("p", "active"))
        .and_where(Expr::exists(teacher))
        .take()
}

fn scoped(schema: &'static str, table: &'static str, alias: &'static str) -> SelectStatement {
    Query::select()
        .from_as((schema, table), alias)
        .join_as(
            InnerJoin,
            ("private", "skill_people"),
            "p",
            col("p", "id").equals((alias, "user_id")),
        )
        .take()
}

fn choices() -> SelectStatement {
    scoped("public", "lecturer_topics", "t")
        .columns(["user_id", "topic_id", "verified", "valid_until"].map(|k| ("t", k)))
        .column(("s", "version"))
        .join_as(
            LeftJoin,
            ("private", "qualification_states"),
            "s",
            col("s", "user_id")
                .equals(("t", "user_id"))
                .and(col("s", "topic_id").equals(("t", "topic_id"))),
        )
        .take()
}

fn certificate() -> Expr {
    col("d", "scope")
        .eq("personal")
        .and(col("d", "kind").eq("certificate"))
        .and(col("d", "deleted_at").is_null())
        .and(col("v", "status").eq("clean"))
}

fn documents() -> SelectStatement {
    Query::select()
        .columns(
            [
                "id",
                "document_id",
                "original_name",
                "sha256",
                "version",
                "created_at",
            ]
            .map(|k| ("v", k)),
        )
        .from_as(("public", "documents"), "d")
        .join_as(
            InnerJoin,
            ("public", "document_versions"),
            "v",
            col("v", "document_id").equals(("d", "id")),
        )
        .join_as(
            InnerJoin,
            ("private", "skill_people"),
            "p",
            col("p", "id")
                .equals(("d", "owner_id"))
                .and(col("p", "own")),
        )
        .and_where(certificate())
        .and_where(col("v", "sha256").is_not_null())
        .take()
}

fn proofs() -> SelectStatement {
    let linked = col("e", "id")
        .equals(("s", "evidence_id"))
        .and(col("e", "user_id").equals(("s", "user_id")))
        .and(col("e", "topic_id").equals(("s", "topic_id")));
    scoped("private", "qualification_states", "s")
        .columns([
            ("s", "user_id"),
            ("s", "topic_id"),
            ("e", "id"),
            ("e", "created_at"),
        ])
        .expr_as(col("v", "id"), "version_id")
        .columns([
            ("v", "document_id"),
            ("v", "original_name"),
            ("e", "sha256"),
        ])
        .join_as(
            InnerJoin,
            ("private", "qualification_evidence"),
            "e",
            linked,
        )
        .join_as(
            InnerJoin,
            ("public", "document_versions"),
            "v",
            col("v", "id").equals(("e", "document_version_id")),
        )
        .join_as(
            InnerJoin,
            ("public", "documents"),
            "d",
            col("d", "id").equals(("v", "document_id")),
        )
        .and_where(certificate())
        .and_where(col("e", "withdrawn_at").is_null())
        .and_where(col("d", "owner_id").equals(("s", "user_id")))
        .and_where(col("v", "sha256").equals(("e", "sha256")))
        .take()
}

fn log() -> SelectStatement {
    scoped("private", "qualification_events", "e")
        .columns(
            [
                "id",
                "user_id",
                "topic_id",
                "action",
                "version",
                "evidence_id",
                "verified",
                "valid_until",
                "basis",
                "created_at",
            ]
            .map(|k| ("e", k)),
        )
        .expr_as(col("a", "display_name"), "actor_name")
        .join_as(
            LeftJoin,
            ("public", "profiles"),
            "a",
            col("a", "id").equals(("e", "actor_id")),
        )
        .take()
}

#[test]
fn shared_proof_requires_current_unwithdrawn_version_and_owner() {
    use sea_query::PostgresQueryBuilder;
    let sql = proofs().to_string(PostgresQueryBuilder);
    for rule in [
        r#""e"."id" = "s"."evidence_id""#,
        r#""e"."withdrawn_at" IS NULL"#,
        r#""d"."owner_id" = "s"."user_id""#,
        r#""v"."sha256" = "e"."sha256""#,
        r#""v"."status" = 'clean'"#,
    ] {
        assert!(sql.contains(rule), "{sql}");
    }
}
