use crate::commands::uid;
use crate::reader_scope::Source;
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

pub(super) fn reader_task_rooms(source: Source) -> SelectStatement {
    let management = source.grant("courses.manage");
    let client = Query::select()
        .expr(Expr::val(1))
        .from_as(source.table("reader_lms_clients"), "x")
        .and_where(Expr::col(("x", "organisation_id")).equals(("c", "organisation_id")))
        .take();
    let teacher = Query::select()
        .expr(Expr::val(1))
        .from_as(source.table("reader_chat_teachers"), "t")
        .and_where(Expr::col(("t", "id")).equals(("c", "id")))
        .and_where(Expr::col(("t", "user_id")).equals(("m", "user_id")))
        .take();
    let participant = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(source.table("reader_chat_runs"), "c")
            .and_where(Expr::col(("c", "id")).equals(("r", "course_run_id")))
            .and_where(
                management
                    .or(Expr::exists(client))
                    .or(Expr::exists(teacher)),
            )
            .take(),
    );
    let unblocked = Query::select()
        .column("id")
        .from(source.table("reader_unblocked_jobs"))
        .take();
    let job_access = Expr::col(("r", "job_id"))
        .is_null()
        .or(source.grant("jobs.manage"))
        .or(Expr::col(("r", "job_id")).in_subquery(unblocked));
    let kind_access = Expr::case(
        Expr::col(("r", "kind")).eq("participant_course"),
        participant,
    )
    .finally(job_access);
    let general_role = Query::select()
        .expr(Expr::val(1))
        .from(source.table("reader_roles"))
        .and_where(Expr::col("role").is_in(["owner", "admin", "lecturer", "senior_lecturer"]))
        .take();
    let managed_role = Query::select()
        .expr(Expr::val(1))
        .from(source.table("reader_roles"))
        .and_where(Expr::col("role").is_in([
            "admin",
            "owner",
            "management",
            "senior_lecturer",
            "lecturer",
        ]))
        .take();
    let dm_contact = Query::select()
        .column("room_id")
        .from(source.table("reader_chat_contacts"))
        .take();
    Query::select()
        .expr(Expr::col(("r", "id")))
        .from_as(("public", "chat_rooms"), "r")
        .join_as(
            JoinType::InnerJoin,
            ("public", "chat_members"),
            "m",
            Expr::col(("m", "room_id")).equals(("r", "id")),
        )
        .and_where(Expr::col(("m", "user_id")).eq(scalar(Query::select().expr(uid()).take())))
        .and_where(Expr::col(("m", "removed_at")).is_null())
        .and_where(scalar(
            Query::select()
                .column("operational")
                .from(source.table("reader_identity"))
                .take(),
        ))
        .and_where(kind_access.into())
        .and_where(
            Expr::col(("r", "kind"))
                .ne("general")
                .or(Expr::exists(general_role)),
        )
        .and_where(
            Expr::col(("r", "kind"))
                .is_not_in(["topic", "lecturer_course"])
                .or(Expr::exists(managed_role)),
        )
        .and_where(
            Expr::col(("r", "kind"))
                .ne("dm")
                .or(Expr::col(("r", "id")).in_subquery(dm_contact)),
        )
        .take()
}

fn scalar(query: SelectStatement) -> Expr {
    Expr::SubQuery(None, Box::new(query.into()))
}

#[test]
fn room_membership_uses_uncorrelated_actor_sets_in_both_scopes() {
    for (source, schema) in [(Source::Private, r#""private"."#), (Source::Local, "")] {
        let sql = reader_task_rooms(source).to_string(sea_query::PostgresQueryBuilder);
        for (outer, key, view) in [
            ("id", "room_id", "reader_chat_contacts"),
            ("job_id", "id", "reader_unblocked_jobs"),
        ] {
            let membership = format!(r#""r"."{outer}" IN (SELECT "{key}" FROM {schema}"{view}")"#);
            assert!(sql.contains(&membership), "{sql}");
        }
        for condition in [
            r#""m"."removed_at" IS NULL"#,
            r#""r"."job_id" IS NULL"#,
            "jobs.manage",
            "courses.manage",
            "participant_course",
            "lecturer_course",
            "general",
            "dm",
        ] {
            assert!(sql.contains(condition), "{sql}");
        }
    }
}
