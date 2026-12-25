use crate::invoice_repository::{
    ReadError,
    builder::{literal_pattern, statement, uuid, uuid_set},
};
use sea_query::{
    Asterisk, Expr, ExprTrait, Func, JoinType, Order, Query, SelectStatement, UnionType,
};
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

fn wrap_arm(select: SelectStatement, alias: &'static str) -> SelectStatement {
    Query::select()
        .column(Asterisk)
        .from_subquery(select, alias)
        .take()
}

fn null_text() -> Expr {
    Expr::null().cast_as("text")
}

fn null_bool() -> Expr {
    Expr::null().cast_as("boolean")
}

fn null_int() -> Expr {
    Expr::null().cast_as("int")
}

fn facet_lecturers_query(internal: bool, own: bool) -> SelectStatement {
    let mut query = Query::select();
    query
        .distinct()
        .expr_as(Expr::val("lecturer").cast_as("text"), "kind")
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
        .expr_as(Expr::val("company").cast_as("text"), "kind")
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

fn facets_query(internal: bool, own: bool) -> SelectStatement {
    let mut query = wrap_arm(facet_lecturers_query(internal, own), "l");
    query.union(
        UnionType::All,
        wrap_arm(facet_companies_query(internal, own), "c"),
    );
    query
}

pub(super) struct Facets {
    pub(super) lecturers: Vec<(String, String)>,
    pub(super) companies: Vec<(String, String)>,
}

pub(super) async fn facets(db: &mut PgConnection, internal: bool, own: bool) -> Result<Facets> {
    let (sql, args) = statement(&facets_query(internal, own));
    let mut lecturers = Vec::new();
    let mut companies = Vec::new();
    let mut rows =
        sqlx::query_as_with::<_, (String, String, String, String), _>(sql, args).fetch(db);
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        let (kind, id, name, _) = row?;
        match kind.as_str() {
            "lecturer" => lecturers.push((id, name)),
            "company" => companies.push((id, name)),
            _ => return Err(ReadError::Invalid),
        }
    }
    Ok(Facets {
        lecturers,
        companies,
    })
}

pub(super) struct SlotRow {
    pub(super) course_run_id: String,
    pub(super) id: String,
    pub(super) starts_at: String,
    pub(super) ends_at: String,
}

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

pub(super) struct AssignmentRow {
    pub(super) job_id: String,
    pub(super) lecturer_id: String,
    pub(super) display_name: Option<String>,
}

pub(super) struct CustomerRow {
    pub(super) id: String,
    pub(super) name: String,
    pub(super) archived_at: Option<String>,
}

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

#[derive(sqlx::FromRow)]
struct ChildRow {
    kind: String,
    key1: Option<String>,
    key2: Option<String>,
    t1: Option<String>,
    t2: Option<String>,
    t3: Option<String>,
    t4: Option<String>,
    t5: Option<String>,
    t6: Option<String>,
    t7: Option<String>,
    t8: Option<String>,
    b1: Option<bool>,
    b2: Option<bool>,
    i1: Option<i32>,
}

fn child_arm(
    kind: &'static str,
    alias: &'static str,
    key1: Expr,
    key2: Expr,
    t_cols: [Expr; 8],
    b_cols: [Expr; 2],
    i1: Expr,
) -> (SelectStatement, &'static str) {
    let mut query = Query::select();
    query
        .expr_as(Expr::val(kind).cast_as("text"), "kind")
        .expr_as(key1, "key1")
        .expr_as(key2, "key2");
    for (name, expr) in ["t1", "t2", "t3", "t4", "t5", "t6", "t7", "t8"]
        .into_iter()
        .zip(t_cols)
    {
        query.expr_as(expr, name);
    }
    query
        .expr_as(b_cols[0].clone(), "b1")
        .expr_as(b_cols[1].clone(), "b2")
        .expr_as(i1, "i1");
    (query, alias)
}

fn run_children_query(params: &ChildrenQuery<'_>) -> SelectStatement {
    let (mut slots_q, slots_alias) = child_arm(
        "slot",
        "ls",
        Expr::col(("s", "course_run_id")).cast_as("text"),
        Expr::col(("s", "id")).cast_as("text"),
        [
            Expr::col(("s", "starts_at")).cast_as("text"),
            Expr::col(("s", "ends_at")).cast_as("text"),
            null_text(),
            null_text(),
            null_text(),
            null_text(),
            null_text(),
            null_text(),
        ],
        [null_bool(), null_bool()],
        null_int(),
    );
    slots_q
        .from_as(("private", "library_slots"), "s")
        .and_where(uuid_set("course_run_id", params.run_ids))
        .order_by(("s", "course_run_id"), Order::Asc)
        .order_by(("s", "starts_at"), Order::Asc)
        .order_by(("s", "id"), Order::Asc)
        .limit(10001);

    let (mut offers_q, offers_alias) = child_arm(
        "offer",
        "lo",
        Expr::col(("o", "course_run_id")).cast_as("text"),
        Expr::col(("o", "id")).cast_as("text"),
        [
            Expr::col(("o", "title")),
            Expr::col(("o", "status")).cast_as("text"),
            Expr::col(("o", "claim_deadline")).cast_as("text"),
            null_text(),
            null_text(),
            null_text(),
            null_text(),
            null_text(),
        ],
        [
            Expr::col(("o", "company_internal")),
            Expr::col(("o", "mine")),
        ],
        Expr::col(("o", "capacity")),
    );
    offers_q
        .from_as(("private", "library_offers_v2"), "o")
        .and_where(uuid_set("course_run_id", params.run_ids));
    if params.internal {
        offers_q.and_where(Expr::col(("o", "company_internal")));
        if params.own {
            offers_q.and_where(Expr::col(("o", "mine")));
        }
    }
    offers_q
        .order_by(("o", "course_run_id"), Order::Asc)
        .order_by(("o", "id"), Order::Asc)
        .limit(2001);

    let mut combined = wrap_arm(slots_q, slots_alias);
    combined.union(UnionType::All, wrap_arm(offers_q, offers_alias));

    if params.assignments {
        let mut offer_ids = Query::select();
        offer_ids
            .column(("oj", "id"))
            .from_as(("private", "library_offers_v2"), "oj")
            .and_where(uuid_set("course_run_id", params.run_ids));
        if params.internal {
            offer_ids.and_where(Expr::col(("oj", "company_internal")));
            if params.own {
                offer_ids.and_where(Expr::col(("oj", "mine")));
            }
        }
        offer_ids
            .order_by(("oj", "course_run_id"), Order::Asc)
            .order_by(("oj", "id"), Order::Asc)
            .limit(2001);
        let (mut assignments_q, assignments_alias) = child_arm(
            "assignment",
            "la",
            Expr::col(("a", "job_id")).cast_as("text"),
            Expr::col(("a", "lecturer_id")).cast_as("text"),
            [
                Expr::col(("a", "display_name")),
                null_text(),
                null_text(),
                null_text(),
                null_text(),
                null_text(),
                null_text(),
                null_text(),
            ],
            [null_bool(), null_bool()],
            null_int(),
        );
        assignments_q
            .from_as(("private", "library_assignments"), "a")
            .and_where(Expr::col(("a", "job_id")).in_subquery(offer_ids.take()))
            .order_by(("a", "job_id"), Order::Asc)
            .order_by(("a", "lecturer_id"), Order::Asc)
            .limit(10001);
        combined.union(UnionType::All, wrap_arm(assignments_q, assignments_alias));
    }

    if params.metadata && !params.company_ids.is_empty() {
        let (mut customers_q, customers_alias) = child_arm(
            "customer",
            "lc",
            Expr::col(("c", "id")).cast_as("text"),
            null_text(),
            [
                Expr::col(("c", "name")),
                Expr::col(("c", "archived_at")).cast_as("text"),
                null_text(),
                null_text(),
                null_text(),
                null_text(),
                null_text(),
                null_text(),
            ],
            [null_bool(), null_bool()],
            null_int(),
        );
        customers_q
            .from_as(("private", "library_customers"), "c")
            .and_where(uuid_set("id", params.company_ids));
        combined.union(UnionType::All, wrap_arm(customers_q, customers_alias));
    }

    if params.metadata && !params.template_ids.is_empty() {
        let (mut templates_q, templates_alias) = child_arm(
            "template",
            "lt",
            Expr::col(("t", "id")).cast_as("text"),
            null_text(),
            [
                Expr::col(("t", "title")),
                Expr::col(("t", "description")),
                if params.full {
                    Expr::col(("t", "syllabus"))
                } else {
                    null_text()
                },
                if params.full {
                    Expr::col(("t", "prerequisites"))
                } else {
                    null_text()
                },
                Expr::col(("t", "archived_at")).cast_as("text"),
                Expr::col(("t", "owner_organisation_id")).cast_as("text"),
                Expr::col(("t", "building_block_id")).cast_as("text"),
                Expr::col(("t", "building_block_source_id")).cast_as("text"),
            ],
            [Expr::col(("t", "exam_required")), null_bool()],
            null_int(),
        );
        templates_q
            .from_as(("private", "library_templates"), "t")
            .and_where(uuid_set("id", params.template_ids))
            .order_by(("t", "id"), Order::Asc)
            .limit(51);
        combined.union(UnionType::All, wrap_arm(templates_q, templates_alias));

        let (mut topics_q, topics_alias) = child_arm(
            "topic",
            "ltp",
            Expr::col(("tp", "template_id")).cast_as("text"),
            Expr::col(("tp", "kind")).cast_as("text"),
            [
                Expr::col(("tp", "label_de")),
                Expr::col(("tp", "label_en")),
                null_text(),
                null_text(),
                null_text(),
                null_text(),
                null_text(),
                null_text(),
            ],
            [null_bool(), null_bool()],
            null_int(),
        );
        topics_q
            .from_as(("private", "library_export_topics"), "tp")
            .and_where(uuid_set("template_id", params.template_ids))
            .order_by(("tp", "template_id"), Order::Asc)
            .order_by(("tp", "kind"), Order::Asc)
            .order_by(("tp", "label_de"), Order::Asc)
            .order_by(("tp", "label_en"), Order::Asc)
            .limit(2501);
        combined.union(UnionType::All, wrap_arm(topics_q, topics_alias));
    }

    combined
}

pub(super) async fn run_children(
    db: &mut PgConnection,
    params: &ChildrenQuery<'_>,
) -> Result<RunChildren> {
    let (sql, args) = statement(&run_children_query(params));
    let mut result = RunChildren::default();
    let mut rows = sqlx::query_as_with::<_, ChildRow, _>(sql, args).fetch(db);
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        let row = row?;
        match row.kind.as_str() {
            "slot" => result.slots.push(SlotRow {
                course_run_id: row.key1.ok_or(ReadError::Invalid)?,
                id: row.key2.ok_or(ReadError::Invalid)?,
                starts_at: row.t1.ok_or(ReadError::Invalid)?,
                ends_at: row.t2.ok_or(ReadError::Invalid)?,
            }),
            "offer" => result.offers.push(OfferRow {
                course_run_id: row.key1.ok_or(ReadError::Invalid)?,
                id: row.key2.ok_or(ReadError::Invalid)?,
                title: row.t1.ok_or(ReadError::Invalid)?,
                status: row.t2.ok_or(ReadError::Invalid)?,
                claim_deadline: row.t3,
                company_internal: row.b1.ok_or(ReadError::Invalid)?,
                mine: row.b2.ok_or(ReadError::Invalid)?,
                capacity: row.i1.ok_or(ReadError::Invalid)?,
            }),
            "assignment" => result.assignments.push(AssignmentRow {
                job_id: row.key1.ok_or(ReadError::Invalid)?,
                lecturer_id: row.key2.ok_or(ReadError::Invalid)?,
                display_name: row.t1,
            }),
            "customer" => result.customers.push(CustomerRow {
                id: row.key1.ok_or(ReadError::Invalid)?,
                name: row.t1.ok_or(ReadError::Invalid)?,
                archived_at: row.t2,
            }),
            "template" => result.templates.push(TemplateRow {
                id: row.key1.ok_or(ReadError::Invalid)?,
                title: row.t1,
                description: row.t2,
                syllabus: row.t3,
                prerequisites: row.t4,
                archived_at: row.t5,
                owner_organisation_id: row.t6,
                building_block_id: row.t7,
                building_block_source_id: row.t8,
                exam_required: row.b1.ok_or(ReadError::Invalid)?,
            }),
            "topic" => result.topics.push(TopicRow {
                template_id: row.key1.ok_or(ReadError::Invalid)?,
                kind: row.key2.ok_or(ReadError::Invalid)?,
                label_de: row.t1,
                label_en: row.t2,
            }),
            _ => return Err(ReadError::Invalid),
        }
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
    fn run_children_query_batches_requested_arms_with_limits() {
        let run_ids = vec!["00000000-0000-4000-8000-000000000001".into()];
        let company_ids = vec!["00000000-0000-4000-8000-000000000002".into()];
        let template_ids = vec!["00000000-0000-4000-8000-000000000003".into()];
        let (sql, _) = statement(&run_children_query(&ChildrenQuery {
            run_ids: &run_ids,
            internal: false,
            own: false,
            assignments: true,
            metadata: true,
            full: true,
            company_ids: &company_ids,
            template_ids: &template_ids,
        }));
        let plain = sql.0;
        for marker in [
            r#""private"."library_slots""#,
            r#""private"."library_offers_v2""#,
            r#""private"."library_assignments""#,
            r#""private"."library_customers""#,
            r#""private"."library_templates""#,
            r#""private"."library_export_topics""#,
            "UNION ALL",
            r#""tp"."kind""#,
        ] {
            assert!(plain.contains(marker), "missing {marker} in {plain}");
        }
        assert!(!plain.contains("IS NULL"), "{plain}");
        assert_eq!(plain.matches("LIMIT").count(), 6, "{plain}");

        let (sql, _) = statement(&run_children_query(&ChildrenQuery {
            run_ids: &run_ids,
            internal: true,
            own: true,
            assignments: false,
            metadata: false,
            full: false,
            company_ids: &[],
            template_ids: &[],
        }));
        let minimal = sql.0;
        assert!(!minimal.contains("library_assignments"), "{minimal}");
        assert!(!minimal.contains("library_customers"), "{minimal}");
        assert!(!minimal.contains("library_templates"), "{minimal}");
        assert!(!minimal.contains("library_export_topics"), "{minimal}");
        assert!(minimal.contains(r#""o"."company_internal""#), "{minimal}");
        assert!(minimal.contains(r#""o"."mine""#), "{minimal}");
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

        let (sql, _) = statement(&facets_query(true, false));
        let combined = sql.0;
        assert!(combined.contains("UNION ALL"), "{combined}");
        assert_eq!(combined.matches("LIMIT").count(), 2, "{combined}");
    }
}
