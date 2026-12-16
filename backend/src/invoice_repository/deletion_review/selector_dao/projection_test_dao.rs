use super::super::{Scope, key_filter::Key};
use super::{academic, compatibility, predicate};
use crate::invoice_repository::{
    builder::statement,
    dao_fixture::{self, Kind},
};
use sea_query::{Expr, ExprTrait, Order, Query};
use sqlx::PgConnection;

async fn selected(db: &mut PgConnection, filter: Expr) -> Vec<String> {
    let (sql, args) = statement(
        Query::select()
            .column(("x", "id"))
            .from_as(("private", "training_offer_creator_drafts"), "x")
            .and_where(filter)
            .and_where(Expr::col(("x", "active")).eq(true))
            .order_by(("x", "id"), Order::Asc),
    );
    sqlx::query_scalar_with(sql, args)
        .fetch_all(db)
        .await
        .unwrap()
}

#[tokio::test]
#[ignore = "requires isolated PostgreSQL DAO fixture"]
async fn course_and_job_projections_preserve_source_membership() {
    let mut tx = dao_fixture::begin().await;
    let course = "00000000-0000-4000-8000-000000000001";
    let job = "00000000-0000-4000-8000-000000000002";
    let missing = "00000000-0000-4000-8000-000000000003";
    for table in ["course_runs", "jobs"] {
        dao_fixture::table(&mut tx, table, &[("id", Kind::Uuid)]).await;
        for id in [course, job] {
            dao_fixture::row(&mut tx, table, &[("id", id)]).await;
        }
    }

    let table = "training_offer_creator_drafts";
    dao_fixture::table(
        &mut tx,
        table,
        &[
            ("id", Kind::Text),
            ("run_id", Kind::Uuid),
            ("course_run_id", Kind::Uuid),
            ("job_id", Kind::Uuid),
            ("active", Kind::Boolean),
        ],
    )
    .await;
    for (id, run, offer, active) in [
        ("a", Some(course), None, "true"),
        ("b", None, Some(job), "true"),
        ("both", Some(course), Some(job), "true"),
        ("cross", Some(job), Some(course), "true"),
        ("inactive", Some(course), Some(job), "false"),
        ("null", None, None, "true"),
        ("missing", Some(missing), Some(missing), "true"),
    ] {
        let mut fields = vec![("id", id), ("active", active)];
        if let Some(run) = run {
            fields.extend([("run_id", run), ("course_run_id", run)]);
        }
        if let Some(offer) = offer {
            fields.push(("job_id", offer));
        }
        dao_fixture::row(&mut tx, table, &fields).await;
    }

    let mut scope = Scope::default();
    scope.add("public.course_runs", Key::Id.one(course));
    scope.add("public.jobs", Key::Id.one(job));
    // A selected UUID without a visible parent must never match.
    scope.add("public.course_runs", Key::Id.one(missing));
    scope.add("public.jobs", Key::Id.one(missing));
    scope.drafts();
    let run = scope.selector("public.course_runs").unwrap();
    let reused_course = format!("x.run_id in (select x.id from public.course_runs x where {run})");
    for (input, expected) in [
        (
            scope
                .selector("private.training_offer_creator_drafts")
                .unwrap(),
            &["a", "b", "both"][..],
        ),
        (
            scope.from("public.course_runs", "run_id").unwrap(),
            &["a", "both"],
        ),
        (scope.from("public.jobs", "job_id").unwrap(), &["b", "both"]),
        (format!("(({reused_course}))"), &["a", "both"]),
    ] {
        assert!(academic::lower(&input).unwrap().is_some(), "{input}");
        let typed = selected(&mut tx, predicate(&input).unwrap()).await;
        let old = selected(&mut tx, compatibility(&input).unwrap()).await;
        assert_eq!(typed, old, "{input}");
        assert_eq!(typed, expected, "{input}");
    }
}
