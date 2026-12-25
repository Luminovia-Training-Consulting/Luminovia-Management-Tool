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
mod write {
    use crate::commands::{Commands, filtered_member, member, path, setting, uid};
    use sea_query::{Expr, ExprTrait, Query};

    const SAVE: &str = "/rpc/save_qualification_evidence";

    // Keep a text comparison so malformed pins cannot reach a UUID cast.
    fn pinned(field: &'static str) -> Expr {
        Expr::col(field)
            .cast_as("text")
            .eq(setting("luminovia.catalogue_id"))
    }

    fn permission() -> Expr {
        let own = Expr::col("own").and(path().eq(SAVE));
        let reviewer = Expr::col("verify").and(path().ne(SAVE));
        let people = Query::select()
            .expr(1)
            .from(("private", "skill_people"))
            .and_where(pinned("id"))
            .and_where(own.or(reviewer))
            .take();
        path()
            .is_in([
                SAVE,
                "/rpc/verify_lecturer_topic",
                "/rpc/attest_qualification",
            ])
            .and(Expr::exists(people))
    }

    fn document() -> Expr {
        let shared = filtered_member(
            "id",
            "skill_proofs",
            "document_id",
            Expr::col("user_id").equals(("documents", "owner_id")),
        );
        pinned("owner_id")
            .and(Expr::col("scope").eq("personal"))
            .and(Expr::col("kind").eq("certificate"))
            .and(Expr::col("deleted_at").is_null())
            .and(Expr::col("owner_id").eq(uid()).or(shared))
    }

    pub(crate) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
        let own = || Expr::col("actor_id").eq(uid());
        let definitions = [
            (
                "profiles",
                "id",
                "public.profiles",
                Expr::col("active").and(Expr::col("id").eq(uid()).or(pinned("id"))),
                "select,update(id)",
            ),
            (
                "requests",
                "actor_id,request_id,request_hash",
                "private.qualification_requests",
                own(),
                "select,insert",
            ),
            (
                "events",
                "actor_id,user_id,topic_id,action,version,evidence_id,verified,valid_until,basis,created_at",
                "private.qualification_events",
                own(),
                "select,insert(actor_id,user_id,topic_id,action,version,evidence_id,verified,valid_until,basis)",
            ),
            (
                "topics",
                "user_id,topic_id,verified,valid_until",
                "public.lecturer_topics",
                pinned("user_id"),
                "select,update(verified,valid_until)",
            ),
            (
                "state",
                "user_id,topic_id,version,evidence_id",
                "private.qualification_states",
                pinned("user_id"),
                "select,insert(user_id,topic_id),update(version,evidence_id)",
            ),
            (
                "proof",
                "id,user_id,topic_id,document_version_id,sha256,withdrawn_at",
                "private.qualification_evidence",
                Expr::col("user_id").eq(uid()).and(pinned("user_id")),
                "select,insert(user_id,topic_id,document_version_id,sha256),update(withdrawn_at)",
            ),
            (
                "doc",
                "id",
                "public.documents",
                document(),
                "select,update(id)",
            ),
            (
                "clean",
                "id,document_id,sha256",
                "public.document_versions",
                Expr::col("status")
                    .eq("clean")
                    .and(Expr::col("sha256").is_not_null())
                    .and(member("id", "skill_documents", "id")),
                "select,update(id)",
            ),
            (
                "audit",
                "actor_id,action,resource_id,details",
                "public.audit_events",
                own()
                    .and(Expr::col("action").eq("qualification.attested"))
                    .and(pinned("resource_id")),
                "insert",
            ),
        ];
        c.install_built("skill_write_", permission(), &definitions)
    }
}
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
