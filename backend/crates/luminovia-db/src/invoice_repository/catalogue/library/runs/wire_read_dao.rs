use crate::invoice_repository::builder::{
    literal_pattern, statement, text as column_text, uuid, uuid_set,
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
        .expr_as(Expr::col(("a", "display_name")), "display_name")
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
        .order_by("display_name", Order::Asc)
        .order_by("id", Order::Asc)
        .limit(500)
        .take()
}

pub(super) async fn facet_lecturers(
    db: &mut PgConnection,
    internal: bool,
    own: bool,
) -> Result<Vec<(String, String)>> {
    let (sql, args) = statement(&facet_lecturers_query(internal, own));
    let rows = sqlx::query_as_with::<_, (String, String, String), _>(sql, args)
        .fetch_all(db)
        .await?;
    Ok(rows.into_iter().map(|(id, name, _)| (id, name)).collect())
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

pub(super) async fn facet_companies(
    db: &mut PgConnection,
    internal: bool,
    own: bool,
) -> Result<Vec<(String, String)>> {
    let (sql, args) = statement(&facet_companies_query(internal, own));
    let rows = sqlx::query_as_with::<_, (String, String, String), _>(sql, args)
        .fetch_all(db)
        .await?;
    Ok(rows.into_iter().map(|(id, name, _)| (id, name)).collect())
}

#[derive(sqlx::FromRow)]
pub(super) struct SlotRow {
    pub(super) course_run_id: String,
    pub(super) id: String,
    pub(super) starts_at: String,
    pub(super) ends_at: String,
}

pub(super) async fn slots(db: &mut PgConnection, ids: &[String]) -> Result<Vec<SlotRow>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(column_text("course_run_id"), "course_run_id")
            .expr_as(column_text("id"), "id")
            .expr_as(column_text("starts_at"), "starts_at")
            .expr_as(column_text("ends_at"), "ends_at")
            .from(("private", "library_slots"))
            .and_where(uuid_set("course_run_id", ids))
            .order_by("course_run_id", Order::Asc)
            .order_by("starts_at", Order::Asc)
            .order_by("id", Order::Asc)
            .limit(10001),
    );
    Ok(sqlx::query_as_with::<_, SlotRow, _>(sql, args)
        .fetch_all(db)
        .await?)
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

pub(super) async fn offers(
    db: &mut PgConnection,
    ids: &[String],
    internal: bool,
    own: bool,
) -> Result<Vec<OfferRow>> {
    let mut query = Query::select();
    query
        .expr_as(column_text("id"), "id")
        .expr_as(column_text("course_run_id"), "course_run_id")
        .columns(["title", "status", "company_internal"])
        .expr_as(column_text("claim_deadline"), "claim_deadline")
        .columns(["capacity", "mine"])
        .from(("private", "library_offers_v2"))
        .and_where(uuid_set("course_run_id", ids));
    if internal {
        query.and_where(Expr::col("company_internal"));
        if own {
            query.and_where(Expr::col("mine"));
        }
    }
    let (sql, args) = statement(
        query
            .order_by("course_run_id", Order::Asc)
            .order_by("id", Order::Asc)
            .limit(2001),
    );
    Ok(sqlx::query_as_with::<_, OfferRow, _>(sql, args)
        .fetch_all(db)
        .await?)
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
struct TemplateSummaryRow {
    id: String,
    title: Option<String>,
    description: Option<String>,
    exam_required: bool,
    archived_at: Option<String>,
    owner_organisation_id: Option<String>,
    building_block_id: Option<String>,
    building_block_source_id: Option<String>,
}

impl From<TemplateSummaryRow> for TemplateRow {
    fn from(row: TemplateSummaryRow) -> Self {
        Self {
            id: row.id,
            title: row.title,
            description: row.description,
            syllabus: None,
            prerequisites: None,
            exam_required: row.exam_required,
            archived_at: row.archived_at,
            owner_organisation_id: row.owner_organisation_id,
            building_block_id: row.building_block_id,
            building_block_source_id: row.building_block_source_id,
        }
    }
}

pub(super) async fn templates(
    db: &mut PgConnection,
    keys: &[String],
    full: bool,
) -> Result<Vec<TemplateRow>> {
    let mut query = Query::select();
    query
        .expr_as(column_text("id"), "id")
        .columns(["title", "description"]);
    if full {
        query.columns(["syllabus", "prerequisites"]);
    }
    let (sql, args) = statement(
        query
            .column("exam_required")
            .expr_as(column_text("archived_at"), "archived_at")
            .expr_as(
                column_text("owner_organisation_id"),
                "owner_organisation_id",
            )
            .expr_as(column_text("building_block_id"), "building_block_id")
            .expr_as(
                column_text("building_block_source_id"),
                "building_block_source_id",
            )
            .from(("private", "library_templates"))
            .and_where(uuid_set("id", keys))
            .order_by("id", Order::Asc)
            .limit(51),
    );
    if full {
        Ok(sqlx::query_as_with::<_, TemplateRow, _>(sql, args)
            .fetch_all(db)
            .await?)
    } else {
        let rows = sqlx::query_as_with::<_, TemplateSummaryRow, _>(sql, args)
            .fetch_all(db)
            .await?;
        Ok(rows.into_iter().map(TemplateRow::from).collect())
    }
}

#[derive(sqlx::FromRow)]
pub(super) struct TopicRow {
    pub(super) template_id: String,
    pub(super) kind: String,
    pub(super) label_de: Option<String>,
    pub(super) label_en: Option<String>,
}

fn topics_query(keys: &[String]) -> SelectStatement {
    Query::select()
        .expr_as(column_text("template_id"), "template_id")
        .expr_as(column_text("kind"), "kind")
        .columns(["label_de", "label_en"])
        .from(("private", "library_export_topics"))
        .and_where(uuid_set("template_id", keys))
        .order_by("template_id", Order::Asc)
        .order_by("kind", Order::Asc)
        .order_by("label_de", Order::Asc)
        .order_by("label_en", Order::Asc)
        .limit(2501)
        .take()
}

pub(super) async fn topics(db: &mut PgConnection, keys: &[String]) -> Result<Vec<TopicRow>> {
    let (sql, args) = statement(&topics_query(keys));
    Ok(sqlx::query_as_with::<_, TopicRow, _>(sql, args)
        .fetch_all(db)
        .await?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn literal_pattern_escapes_like_wildcards_and_backslashes() {
        assert_eq!(literal_pattern(r"50%_!\x"), r"%50\%\_!\\x%");
    }

    #[test]
    fn topics_query_reads_library_export_topics_without_null_predicates() {
        let (sql, _) = statement(&topics_query(&[
            "00000000-0000-4000-8000-000000000003".into()
        ]));
        let plain = sql.0;
        assert!(
            plain.contains(r#""private"."library_export_topics""#),
            "{plain}"
        );
        assert!(plain.contains("LIMIT"), "{plain}");
        assert!(!plain.contains("IS NULL"), "{plain}");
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
    }
}
