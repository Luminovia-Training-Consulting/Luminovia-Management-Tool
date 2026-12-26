use crate::invoice_repository::{
    ReadError,
    builder::{literal_pattern, statement, uuid, uuid_set},
};
use sea_query::{Expr, ExprTrait, Func, JoinType, Order, Query, SelectStatement};
use sqlx::PgConnection;

use super::super::super::Result;

pub(super) struct PageQuery<'a> {
    pub(super) actor: &'a str,
    pub(super) run: Option<&'a str>,
    pub(super) company: Option<&'a str>,
    pub(super) before_at: Option<&'a str>,
    pub(super) before_id: Option<&'a str>,
    pub(super) internal: bool,
    pub(super) own: bool,
    pub(super) lecturer: Option<&'a str>,
    pub(super) search: Option<&'a str>,
}

fn page_query(params: &PageQuery<'_>) -> SelectStatement {
    use sea_query::extension::postgres::PgExpr as _;
    let mut query = Query::select();
    query
        .expr_as(Expr::col(("r", "id")).cast_as("text"), "id")
        .expr_as(
            Expr::col(("r", "template_id")).cast_as("text"),
            "template_id",
        )
        .expr_as(
            Expr::col(("r", "organisation_id")).cast_as("text"),
            "organisation_id",
        )
        .columns([
            ("r", "time_zone"),
            ("r", "delivery_type"),
            ("r", "venue"),
            ("r", "published"),
            ("r", "teaching_language"),
            ("r", "creation_origin"),
            ("r", "own_lecturers_only"),
        ])
        .expr_as(
            Expr::col(("r", "archived_at")).cast_as("text"),
            "archived_at",
        )
        .expr_as(Expr::col(("r", "created_at")).cast_as("text"), "created_at")
        .from_as(("private", "library_runs"), "r")
        .and_where(
            Expr::SubQuery(
                None,
                Box::new(Query::select().expr(Func::cust("auth.uid")).take().into()),
            )
            .eq(uuid(params.actor)),
        );
    if let Some(run_id) = params.run {
        query.and_where(Expr::col(("r", "id")).eq(uuid(run_id)));
    }
    if let Some(company_id) = params.company {
        query.and_where(Expr::col(("r", "organisation_id")).eq(uuid(company_id)));
    }
    if let (Some(at), Some(bid)) = (params.before_at, params.before_id) {
        let timestamp = Expr::val(at.to_owned())
            .cast_as("text")
            .cast_as("timestamptz");
        query.and_where(
            Expr::col(("r", "created_at"))
                .lt(timestamp.clone())
                .or(Expr::col(("r", "created_at"))
                    .eq(timestamp)
                    .and(Expr::col(("r", "id")).gt(uuid(bid)))),
        );
    }
    if params.internal {
        let mut offers = Query::select()
            .column(("j", "course_run_id"))
            .from_as(("private", "library_offers_v2"), "j")
            .and_where(Expr::col(("j", "course_run_id")).eq(Expr::col(("r", "id"))))
            .and_where(Expr::col(("j", "company_internal")))
            .to_owned();
        if params.own {
            offers.and_where(Expr::col(("j", "mine")));
        }
        query.and_where(Expr::exists(offers));
    }
    if let Some(lecturer_id) = params.lecturer {
        let mut assigned = Query::select();
        assigned
            .expr(Expr::val(1))
            .from_as(("private", "library_offers_v2"), "lj")
            .join_as(
                JoinType::InnerJoin,
                ("private", "library_assignments"),
                "la",
                Expr::col(("la", "job_id")).equals(("lj", "id")),
            )
            .and_where(Expr::col(("lj", "course_run_id")).equals(("r", "id")))
            .and_where(Expr::col(("la", "lecturer_id")).eq(uuid(lecturer_id)));
        if params.internal {
            assigned.and_where(Expr::col(("lj", "company_internal")));
            if params.own {
                assigned.and_where(Expr::col(("lj", "mine")));
            }
        }
        query.and_where(Expr::exists(assigned.take()));
    }
    if let Some(term) = params.search {
        let pattern = literal_pattern(term);
        let template_match = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "library_templates"), "st")
                .and_where(Expr::col(("st", "id")).equals(("r", "template_id")))
                .and_where(Expr::col(("st", "title")).ilike(pattern.clone()))
                .take(),
        );
        let mut offer_query = Query::select();
        offer_query
            .expr(Expr::val(1))
            .from_as(("private", "library_offers_v2"), "sj")
            .and_where(Expr::col(("sj", "course_run_id")).equals(("r", "id")))
            .and_where(Expr::col(("sj", "title")).ilike(pattern.clone()));
        if params.internal {
            offer_query.and_where(Expr::col(("sj", "company_internal")));
            if params.own {
                offer_query.and_where(Expr::col(("sj", "mine")));
            }
        }
        let offer_match = Expr::exists(offer_query.take());
        let company_match = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "library_customers"), "sc")
                .and_where(Expr::col(("sc", "id")).equals(("r", "organisation_id")))
                .and_where(Expr::col(("sc", "name")).ilike(pattern.clone()))
                .take(),
        );
        let venue_match = Expr::col(("r", "venue")).ilike(pattern.clone());
        let mut lecturer_query = Query::select();
        lecturer_query
            .expr(Expr::val(1))
            .from_as(("private", "library_offers_v2"), "saj")
            .join_as(
                JoinType::InnerJoin,
                ("private", "library_assignments"),
                "sa",
                Expr::col(("sa", "job_id")).equals(("saj", "id")),
            )
            .and_where(Expr::col(("saj", "course_run_id")).equals(("r", "id")))
            .and_where(Expr::col(("sa", "display_name")).ilike(pattern));
        if params.internal {
            lecturer_query.and_where(Expr::col(("saj", "company_internal")));
            if params.own {
                lecturer_query.and_where(Expr::col(("saj", "mine")));
            }
        }
        let lecturer_match = Expr::exists(lecturer_query.take());
        query.and_where(
            template_match
                .or(offer_match)
                .or(company_match)
                .or(venue_match)
                .or(lecturer_match),
        );
    }
    query
        .order_by(("r", "created_at"), Order::Desc)
        .order_by(("r", "id"), Order::Asc)
        .limit(50)
        .take()
}

#[derive(sqlx::FromRow)]
pub(super) struct RunRow {
    pub(super) id: String,
    pub(super) template_id: Option<String>,
    pub(super) organisation_id: Option<String>,
    pub(super) time_zone: Option<String>,
    pub(super) delivery_type: Option<String>,
    pub(super) venue: Option<String>,
    pub(super) published: bool,
    pub(super) teaching_language: Option<String>,
    pub(super) creation_origin: Option<String>,
    pub(super) own_lecturers_only: bool,
    pub(super) archived_at: Option<String>,
    pub(super) created_at: String,
}

pub(super) async fn page(db: &mut PgConnection, params: &PageQuery<'_>) -> Result<Vec<RunRow>> {
    let (sql, args) = statement(&page_query(params));
    Ok(sqlx::query_as_with::<_, RunRow, _>(sql, args)
        .fetch_all(db)
        .await?)
}

fn facet_lecturers_query(internal: bool, own: bool) -> SelectStatement {
    let mut query = Query::select();
    query
        .distinct()
        .expr_as(Expr::col(("a", "lecturer_id")).cast_as("text"), "id")
        .expr_as(Expr::col(("a", "display_name")), "name")
        .expr_as(
            Expr::from(Func::lower(Expr::col(("a", "display_name")))),
            "sort_key",
        )
        .from_as(("private", "library_assignments"), "a")
        .join_as(
            JoinType::InnerJoin,
            ("private", "library_offers_v2"),
            "j",
            Expr::col(("j", "id")).equals(("a", "job_id")),
        )
        .and_where(Expr::col(("a", "display_name")).is_not_null())
        .and_where(
            Expr::from(Func::cust("pg_catalog.btrim").arg(Expr::col(("a", "display_name")))).ne(""),
        );
    if internal {
        query.and_where(Expr::col(("j", "company_internal")));
        if own {
            query.and_where(Expr::col(("j", "mine")));
        }
    }
    query
        .order_by("sort_key", Order::Asc)
        .order_by("name", Order::Asc)
        .order_by("id", Order::Asc)
        .limit(500)
        .take()
}

fn facet_companies_query(internal: bool, own: bool) -> SelectStatement {
    let mut query = Query::select();
    query
        .distinct()
        .expr_as(Expr::col(("c", "id")).cast_as("text"), "id")
        .expr_as(Expr::col(("c", "name")), "name")
        .expr_as(
            Expr::from(Func::lower(Expr::col(("c", "name")))),
            "sort_key",
        )
        .from_as(("private", "library_customers"), "c")
        .and_where(Expr::col(("c", "name")).is_not_null())
        .and_where(Expr::from(Func::cust("pg_catalog.btrim").arg(Expr::col(("c", "name")))).ne(""));
    if internal {
        let mut runs = Query::select();
        runs.expr(Expr::val(1))
            .from_as(("private", "library_runs"), "r")
            .join_as(
                JoinType::InnerJoin,
                ("private", "library_offers_v2"),
                "j",
                Expr::col(("j", "course_run_id")).equals(("r", "id")),
            )
            .and_where(Expr::col(("r", "organisation_id")).equals(("c", "id")))
            .and_where(Expr::col(("j", "company_internal")));
        if own {
            runs.and_where(Expr::col(("j", "mine")));
        }
        query.and_where(Expr::exists(runs.take()));
    }
    query
        .order_by("sort_key", Order::Asc)
        .order_by("name", Order::Asc)
        .order_by("id", Order::Asc)
        .limit(500)
        .take()
}

pub(super) struct Facets {
    pub(super) lecturers: Vec<(String, String)>,
    pub(super) companies: Vec<(String, String)>,
}

pub(super) async fn facets(db: &mut PgConnection, internal: bool, own: bool) -> Result<Facets> {
    let (l_sql, l_args) = statement(&facet_lecturers_query(internal, own));
    let lecturers = sqlx::query_as_with::<_, (String, String, String), _>(l_sql, l_args)
        .fetch_all(&mut *db)
        .await?
        .into_iter()
        .map(|(id, name, _)| (id, name))
        .collect();
    let (c_sql, c_args) = statement(&facet_companies_query(internal, own));
    let companies = sqlx::query_as_with::<_, (String, String, String), _>(c_sql, c_args)
        .fetch_all(db)
        .await?
        .into_iter()
        .map(|(id, name, _)| (id, name))
        .collect();
    Ok(Facets {
        lecturers,
        companies,
    })
}

#[derive(sqlx::FromRow)]
pub(super) struct SlotRow {
    pub(super) course_run_id: String,
    pub(super) id: String,
    pub(super) starts_at: String,
    pub(super) ends_at: String,
}

#[derive(sqlx::FromRow)]
pub(super) struct OfferRow {
    pub(super) id: String,
    pub(super) course_run_id: String,
    pub(super) title: String,
    pub(super) status: String,
    pub(super) company_internal: bool,
    pub(super) claim_deadline: Option<String>,
    pub(super) capacity: i32,
    pub(super) mine: bool,
}

#[derive(sqlx::FromRow)]
pub(super) struct AssignmentRow {
    pub(super) job_id: String,
    pub(super) lecturer_id: String,
    pub(super) display_name: Option<String>,
}

#[derive(sqlx::FromRow)]
pub(super) struct CustomerRow {
    pub(super) id: String,
    pub(super) name: String,
    pub(super) archived_at: Option<String>,
}

#[derive(sqlx::FromRow)]
pub(super) struct TemplateRow {
    pub(super) id: String,
    pub(super) title: Option<String>,
    pub(super) description: Option<String>,
    pub(super) syllabus: Option<String>,
    pub(super) prerequisites: Option<String>,
    pub(super) exam_required: bool,
    pub(super) archived_at: Option<String>,
    pub(super) owner_organisation_id: Option<String>,
    pub(super) building_block_id: Option<String>,
    pub(super) building_block_source_id: Option<String>,
}

#[derive(sqlx::FromRow)]
pub(super) struct TopicRow {
    pub(super) template_id: String,
    pub(super) kind: String,
    pub(super) label_de: Option<String>,
    pub(super) label_en: Option<String>,
}

pub(super) struct ChildrenQuery<'a> {
    pub(super) run_ids: &'a [String],
    pub(super) internal: bool,
    pub(super) own: bool,
    pub(super) assignments: bool,
    pub(super) metadata: bool,
    pub(super) full: bool,
    pub(super) company_ids: &'a [String],
    pub(super) template_ids: &'a [String],
}

#[derive(Default)]
pub(super) struct RunChildren {
    pub(super) slots: Vec<SlotRow>,
    pub(super) offers: Vec<OfferRow>,
    pub(super) assignments: Vec<AssignmentRow>,
    pub(super) customers: Vec<CustomerRow>,
    pub(super) templates: Vec<TemplateRow>,
    pub(super) topics: Vec<TopicRow>,
}

fn slots_query(run_ids: &[String]) -> SelectStatement {
    Query::select()
        .expr_as(
            Expr::col(("s", "course_run_id")).cast_as("text"),
            "course_run_id",
        )
        .expr_as(Expr::col(("s", "id")).cast_as("text"), "id")
        .expr_as(Expr::col(("s", "starts_at")).cast_as("text"), "starts_at")
        .expr_as(Expr::col(("s", "ends_at")).cast_as("text"), "ends_at")
        .from_as(("private", "library_slots"), "s")
        .and_where(uuid_set("course_run_id", run_ids))
        .order_by(("s", "course_run_id"), Order::Asc)
        .order_by(("s", "starts_at"), Order::Asc)
        .order_by(("s", "id"), Order::Asc)
        .limit(10001)
        .take()
}

fn offers_query(run_ids: &[String], internal: bool, own: bool) -> SelectStatement {
    let mut query = Query::select();
    query
        .expr_as(Expr::col(("o", "id")).cast_as("text"), "id")
        .expr_as(
            Expr::col(("o", "course_run_id")).cast_as("text"),
            "course_run_id",
        )
        .expr_as(Expr::col(("o", "title")), "title")
        .expr_as(Expr::col(("o", "status")).cast_as("text"), "status")
        .expr_as(Expr::col(("o", "company_internal")), "company_internal")
        .expr_as(
            Expr::col(("o", "claim_deadline")).cast_as("text"),
            "claim_deadline",
        )
        .expr_as(Expr::col(("o", "capacity")), "capacity")
        .expr_as(Expr::col(("o", "mine")), "mine")
        .from_as(("private", "library_offers_v2"), "o")
        .and_where(uuid_set("course_run_id", run_ids));
    if internal {
        query.and_where(Expr::col(("o", "company_internal")));
        if own {
            query.and_where(Expr::col(("o", "mine")));
        }
    }
    query
        .order_by(("o", "course_run_id"), Order::Asc)
        .order_by(("o", "id"), Order::Asc)
        .limit(2001)
        .take()
}

fn assignments_query(offer_ids: &[String]) -> SelectStatement {
    Query::select()
        .expr_as(Expr::col(("a", "job_id")).cast_as("text"), "job_id")
        .expr_as(
            Expr::col(("a", "lecturer_id")).cast_as("text"),
            "lecturer_id",
        )
        .expr_as(Expr::col(("a", "display_name")), "display_name")
        .from_as(("private", "library_assignments"), "a")
        .and_where(uuid_set("job_id", offer_ids))
        .order_by(("a", "job_id"), Order::Asc)
        .order_by(("a", "lecturer_id"), Order::Asc)
        .limit(10001)
        .take()
}

fn customers_query(company_ids: &[String]) -> SelectStatement {
    Query::select()
        .expr_as(Expr::col(("c", "id")).cast_as("text"), "id")
        .expr_as(Expr::col(("c", "name")), "name")
        .expr_as(
            Expr::col(("c", "archived_at")).cast_as("text"),
            "archived_at",
        )
        .from_as(("private", "library_customers"), "c")
        .and_where(uuid_set("id", company_ids))
        .take()
}

fn templates_query(template_ids: &[String], full: bool) -> SelectStatement {
    let syllabus = if full {
        Expr::col(("t", "syllabus"))
    } else {
        Expr::null().cast_as("text")
    };
    let prerequisites = if full {
        Expr::col(("t", "prerequisites"))
    } else {
        Expr::null().cast_as("text")
    };
    Query::select()
        .expr_as(Expr::col(("t", "id")).cast_as("text"), "id")
        .expr_as(Expr::col(("t", "title")), "title")
        .expr_as(Expr::col(("t", "description")), "description")
        .expr_as(syllabus, "syllabus")
        .expr_as(prerequisites, "prerequisites")
        .expr_as(Expr::col(("t", "exam_required")), "exam_required")
        .expr_as(
            Expr::col(("t", "archived_at")).cast_as("text"),
            "archived_at",
        )
        .expr_as(
            Expr::col(("t", "owner_organisation_id")).cast_as("text"),
            "owner_organisation_id",
        )
        .expr_as(
            Expr::col(("t", "building_block_id")).cast_as("text"),
            "building_block_id",
        )
        .expr_as(
            Expr::col(("t", "building_block_source_id")).cast_as("text"),
            "building_block_source_id",
        )
        .from_as(("private", "library_templates"), "t")
        .and_where(uuid_set("id", template_ids))
        .order_by(("t", "id"), Order::Asc)
        .limit(51)
        .take()
}

fn topics_query(template_ids: &[String]) -> SelectStatement {
    Query::select()
        .expr_as(
            Expr::col(("tp", "template_id")).cast_as("text"),
            "template_id",
        )
        .expr_as(Expr::col(("tp", "kind")).cast_as("text"), "kind")
        .expr_as(Expr::col(("tp", "label_de")), "label_de")
        .expr_as(Expr::col(("tp", "label_en")), "label_en")
        .from_as(("private", "library_export_topics"), "tp")
        .and_where(uuid_set("template_id", template_ids))
        .order_by(("tp", "template_id"), Order::Asc)
        .order_by(("tp", "kind"), Order::Asc)
        .order_by(("tp", "label_de"), Order::Asc)
        .order_by(("tp", "label_en"), Order::Asc)
        .limit(2501)
        .take()
}

pub(super) async fn run_children(
    db: &mut PgConnection,
    params: &ChildrenQuery<'_>,
) -> Result<RunChildren> {
    let mut result = RunChildren::default();
    let (sql, args) = statement(&slots_query(params.run_ids));
    result.slots = sqlx::query_as_with::<_, SlotRow, _>(sql, args)
        .fetch_all(&mut *db)
        .await?;

    let (sql, args) = statement(&offers_query(params.run_ids, params.internal, params.own));
    result.offers = sqlx::query_as_with::<_, OfferRow, _>(sql, args)
        .fetch_all(&mut *db)
        .await?;
    if result.offers.len() > 2000 {
        return Err(ReadError::TooLarge);
    }

    if params.assignments && !result.offers.is_empty() {
        let offer_ids: Vec<String> = result.offers.iter().map(|o| o.id.clone()).collect();
        let (sql, args) = statement(&assignments_query(&offer_ids));
        result.assignments = sqlx::query_as_with::<_, AssignmentRow, _>(sql, args)
            .fetch_all(&mut *db)
            .await?;
    }

    if params.metadata && !params.company_ids.is_empty() {
        let (sql, args) = statement(&customers_query(params.company_ids));
        result.customers = sqlx::query_as_with::<_, CustomerRow, _>(sql, args)
            .fetch_all(&mut *db)
            .await?;
    }

    if params.metadata && !params.template_ids.is_empty() {
        let (sql, args) = statement(&templates_query(params.template_ids, params.full));
        result.templates = sqlx::query_as_with::<_, TemplateRow, _>(sql, args)
            .fetch_all(&mut *db)
            .await?;

        let (sql, args) = statement(&topics_query(params.template_ids));
        result.topics = sqlx::query_as_with::<_, TopicRow, _>(sql, args)
            .fetch_all(db)
            .await?;
    }

    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn literal_pattern_escapes_like_wildcards_and_backslashes() {
        assert_eq!(literal_pattern(r"50%_!\x"), r"%50\%\_!\\x%");
    }

    #[test]
    fn run_children_queries_stay_simple_and_avoid_union_all() {
        let run_ids = vec!["00000000-0000-4000-8000-000000000001".into()];
        let offer_ids = vec!["00000000-0000-4000-8000-000000000004".into()];
        let company_ids = vec!["00000000-0000-4000-8000-000000000002".into()];
        let template_ids = vec!["00000000-0000-4000-8000-000000000003".into()];
        let (slots, _) = statement(&slots_query(&run_ids));
        let (offers, _) = statement(&offers_query(&run_ids, true, true));
        let (assignments, _) = statement(&assignments_query(&offer_ids));
        let (customers, _) = statement(&customers_query(&company_ids));
        let (templates, _) = statement(&templates_query(&template_ids, true));
        let (topics, _) = statement(&topics_query(&template_ids));
        assert!(slots.0.contains(r#""private"."library_slots""#));
        assert!(offers.0.contains(r#""private"."library_offers_v2""#));
        assert!(offers.0.contains(r#""o"."company_internal""#));
        assert!(offers.0.contains(r#""o"."mine""#));
        assert!(assignments.0.contains(r#""private"."library_assignments""#));
        assert!(!assignments.0.contains("library_offers_v2"));
        assert!(customers.0.contains(r#""private"."library_customers""#));
        assert!(templates.0.contains(r#""private"."library_templates""#));
        assert!(topics.0.contains(r#""private"."library_export_topics""#));
        assert!(topics.0.contains(r#""tp"."kind""#));
        for sql in [
            slots.0,
            offers.0,
            assignments.0,
            customers.0,
            templates.0,
            topics.0,
        ] {
            assert!(!sql.contains("UNION ALL"), "{sql}");
            assert!(!sql.contains("IS NULL"), "{sql}");
        }
    }

    #[test]
    fn page_query_omits_optional_filters_and_internal_subquery_when_absent() {
        let (sql, _) = statement(&page_query(&PageQuery {
            actor: "00000000-0000-4000-8000-000000000001",
            run: None,
            company: None,
            before_at: None,
            before_id: None,
            internal: false,
            own: false,
            lecturer: None,
            search: None,
        }));
        let plain = sql.0;
        assert!(!plain.contains("IS NULL"), "{plain}");
        assert!(!plain.contains("library_offers_v2"), "{plain}");
        assert!(!plain.contains("organisation_id\" ="), "{plain}");
        assert!(!plain.contains("ILIKE"), "{plain}");
        assert!(plain.contains("(SELECT auth.uid())"), "{plain}");

        let (sql, _) = statement(&page_query(&PageQuery {
            actor: "00000000-0000-4000-8000-000000000001",
            run: Some("00000000-0000-4000-8000-000000000002"),
            company: None,
            before_at: None,
            before_id: None,
            internal: true,
            own: true,
            lecturer: None,
            search: None,
        }));
        let targeted = sql.0;
        assert!(!targeted.contains("IS NULL"), "{targeted}");
        assert!(targeted.contains(r#""r"."id" ="#), "{targeted}");
        assert!(targeted.contains("library_offers_v2"), "{targeted}");
        assert!(targeted.contains(r#""j"."mine""#), "{targeted}");
        assert!(targeted.contains("(SELECT auth.uid())"), "{targeted}");

        let (sql, _) = statement(&page_query(&PageQuery {
            actor: "00000000-0000-4000-8000-000000000001",
            run: None,
            company: None,
            before_at: None,
            before_id: None,
            internal: true,
            own: false,
            lecturer: None,
            search: None,
        }));
        let all_internal = sql.0;
        assert!(all_internal.contains("library_offers_v2"), "{all_internal}");
        assert!(
            all_internal.contains(r#""j"."company_internal""#),
            "{all_internal}"
        );
        assert!(!all_internal.contains(r#""j"."mine""#), "{all_internal}");

        let (sql, _) = statement(&page_query(&PageQuery {
            actor: "00000000-0000-4000-8000-000000000001",
            run: None,
            company: None,
            before_at: None,
            before_id: None,
            internal: false,
            own: false,
            lecturer: Some("00000000-0000-4000-8000-000000000009"),
            search: Some(r"50%_Berlin"),
        }));
        let filtered = sql.0;
        assert!(filtered.contains("library_assignments"), "{filtered}");
        assert!(filtered.contains("library_templates"), "{filtered}");
        assert!(filtered.contains("library_customers"), "{filtered}");
        assert_eq!(filtered.matches("ILIKE").count(), 5, "{filtered}");
        assert!(!filtered.contains("50%_Berlin"), "{filtered}");
    }

    #[test]
    fn facet_queries_are_distinct_sorted_and_bounded() {
        let (sql, _) = statement(&facet_lecturers_query(true, true));
        let lecturers = sql.0;
        assert!(lecturers.contains("DISTINCT"), "{lecturers}");
        assert!(lecturers.contains("library_assignments"), "{lecturers}");
        assert!(lecturers.contains("library_offers_v2"), "{lecturers}");
        assert!(
            lecturers.contains(r#""j"."company_internal""#),
            "{lecturers}"
        );
        assert!(lecturers.contains(r#""j"."mine""#), "{lecturers}");
        assert!(lecturers.contains(r#""sort_key""#), "{lecturers}");
        assert!(lecturers.contains("LIMIT"), "{lecturers}");

        let (sql, _) = statement(&facet_companies_query(false, false));
        let companies = sql.0;
        assert!(companies.contains("DISTINCT"), "{companies}");
        assert!(companies.contains("library_customers"), "{companies}");
        assert!(!companies.contains("library_offers_v2"), "{companies}");
        assert!(companies.contains(r#""sort_key""#), "{companies}");
        assert!(companies.contains("LIMIT"), "{companies}");
        assert!(!lecturers.contains("UNION ALL"), "{lecturers}");
        assert!(!companies.contains("UNION ALL"), "{companies}");
    }
}
