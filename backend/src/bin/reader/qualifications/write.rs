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
