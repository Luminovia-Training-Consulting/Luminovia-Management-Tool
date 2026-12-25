use crate::invoice_repository::{
    ReadError,
    builder::{statement, text, uuid},
};
use sea_query::{Asterisk, Expr, ExprTrait, JoinType, Order, Query, SelectStatement, UnionType};
use sqlx::PgConnection;

use super::super::Result;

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

fn codes_query(after: Option<&str>) -> SelectStatement {
    let mut query = Query::select();
    query
        .expr(text("id"))
        .column("code")
        .from(("private", "library_blocks"));
    if let Some(after) = after {
        query.and_where(Expr::col("id").gt(uuid(after)));
    }
    query
        .order_by(("library_blocks", "id"), Order::Asc)
        .limit(250)
        .take()
}

pub(super) async fn codes(
    db: &mut PgConnection,
    after: Option<&str>,
) -> Result<Vec<(String, String)>> {
    let (sql, args) = statement(&codes_query(after));
    Ok(sqlx::query_as_with(sql, args).fetch_all(db).await?)
}

pub(super) struct BlockRow {
    pub(super) code: String,
    pub(super) duration_days: i32,
    pub(super) duration_hours: f64,
    pub(super) notes: String,
}

pub(super) struct SourceRow {
    pub(super) id: String,
    pub(super) file_name: String,
    pub(super) sha256: String,
    pub(super) page_count: i32,
    pub(super) content_pages: Vec<i32>,
    pub(super) created_on: Option<String>,
    pub(super) revision_on: Option<String>,
    pub(super) is_primary: bool,
}

#[derive(sqlx::FromRow)]
struct BlockUnionRow {
    kind: String,
    id: Option<String>,
    t1: Option<String>,
    t2: Option<String>,
    t3: Option<String>,
    t4: Option<String>,
    i1: Option<i32>,
    f1: Option<f64>,
    b1: Option<bool>,
    nums: Option<Vec<i32>>,
}

fn block_with_sources_query(key: &str) -> SelectStatement {
    let block = Query::select()
        .expr_as(Expr::val("block").cast_as("text"), "kind")
        .expr_as(null_text(), "id")
        .expr_as(Expr::col("code"), "t1")
        .expr_as(Expr::col("notes"), "t2")
        .expr_as(null_text(), "t3")
        .expr_as(null_text(), "t4")
        .expr_as(Expr::col("duration_days"), "i1")
        .expr_as(Expr::col("duration_hours").cast_as("float8"), "f1")
        .expr_as(null_bool(), "b1")
        .expr_as(Expr::null().cast_as("int4[]"), "nums")
        .from(("private", "library_blocks"))
        .and_where(Expr::col("id").eq(uuid(key)))
        .take();
    let sources = Query::select()
        .expr_as(Expr::val("source").cast_as("text"), "kind")
        .expr_as(Expr::col(("s", "id")).cast_as("text"), "id")
        .expr_as(Expr::col(("s", "file_name")), "t1")
        .expr_as(Expr::col(("s", "sha256")), "t2")
        .expr_as(Expr::col(("s", "created_on")).cast_as("text"), "t3")
        .expr_as(Expr::col(("s", "revision_on")).cast_as("text"), "t4")
        .expr_as(Expr::col(("s", "page_count")), "i1")
        .expr_as(Expr::null().cast_as("float8"), "f1")
        .expr_as(Expr::col(("s", "is_primary")), "b1")
        .expr_as(Expr::col(("s", "content_pages")), "nums")
        .from_as(("private", "library_sources"), "s")
        .and_where(Expr::col(("s", "building_block_id")).eq(uuid(key)))
        .order_by(("s", "is_primary"), Order::Desc)
        .order_by(("s", "revision_on"), Order::Desc)
        .order_by(("s", "id"), Order::Asc)
        .limit(501)
        .take();
    let mut combined = wrap_arm(block, "b");
    combined.union(UnionType::All, wrap_arm(sources, "src"));
    combined
}

pub(super) async fn block_with_sources(
    db: &mut PgConnection,
    key: &str,
) -> Result<(Option<BlockRow>, Vec<SourceRow>)> {
    let (sql, args) = statement(&block_with_sources_query(key));
    let mut block = None;
    let mut sources = Vec::new();
    let mut rows = sqlx::query_as_with::<_, BlockUnionRow, _>(sql, args).fetch(db);
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        let row = row?;
        match row.kind.as_str() {
            "block" => {
                block = Some(BlockRow {
                    code: row.t1.ok_or(ReadError::Invalid)?,
                    notes: row.t2.ok_or(ReadError::Invalid)?,
                    duration_days: row.i1.ok_or(ReadError::Invalid)?,
                    duration_hours: row.f1.ok_or(ReadError::Invalid)?,
                });
            }
            "source" => sources.push(SourceRow {
                id: row.id.ok_or(ReadError::Invalid)?,
                file_name: row.t1.ok_or(ReadError::Invalid)?,
                sha256: row.t2.ok_or(ReadError::Invalid)?,
                created_on: row.t3,
                revision_on: row.t4,
                page_count: row.i1.ok_or(ReadError::Invalid)?,
                is_primary: row.b1.ok_or(ReadError::Invalid)?,
                content_pages: row.nums.ok_or(ReadError::Invalid)?,
            }),
            _ => return Err(ReadError::Invalid),
        }
    }
    Ok((block, sources))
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

#[derive(sqlx::FromRow)]
struct TemplateUnionRow {
    kind: String,
    id: Option<String>,
    t1: Option<String>,
    t2: Option<String>,
    t3: Option<String>,
    t4: Option<String>,
    t5: Option<String>,
    t6: Option<String>,
    t7: Option<String>,
    t8: Option<String>,
    b1: Option<bool>,
}

fn apply_template_filters(query: &mut SelectStatement, after: Option<&str>, company: Option<&str>) {
    query.from_as(("private", "library_templates"), "t");
    if let Some(after) = after {
        query.and_where(Expr::col(("t", "id")).gt(uuid(after)));
    }
    if let Some(company) = company {
        query.and_where(Expr::col(("t", "owner_organisation_id")).eq(uuid(company)));
    }
    query.order_by(("t", "id"), Order::Asc).limit(50);
}

fn templates_with_topics_query(after: Option<&str>, company: Option<&str>) -> SelectStatement {
    let mut template_ids = Query::select();
    template_ids.column(("t", "id"));
    apply_template_filters(&mut template_ids, after, company);

    let mut templates = Query::select();
    templates
        .expr_as(Expr::val("template").cast_as("text"), "kind")
        .expr_as(Expr::col(("t", "id")).cast_as("text"), "id")
        .expr_as(Expr::col(("t", "title")), "t1")
        .expr_as(Expr::col(("t", "description")), "t2")
        .expr_as(Expr::col(("t", "syllabus")), "t3")
        .expr_as(Expr::col(("t", "prerequisites")), "t4")
        .expr_as(Expr::col(("t", "archived_at")).cast_as("text"), "t5")
        .expr_as(
            Expr::col(("t", "owner_organisation_id")).cast_as("text"),
            "t6",
        )
        .expr_as(Expr::col(("t", "building_block_id")).cast_as("text"), "t7")
        .expr_as(
            Expr::col(("t", "building_block_source_id")).cast_as("text"),
            "t8",
        )
        .expr_as(Expr::col(("t", "exam_required")), "b1");
    apply_template_filters(&mut templates, after, company);

    let topics = Query::select()
        .expr_as(Expr::val("topic").cast_as("text"), "kind")
        .expr_as(Expr::col(("tp", "template_id")).cast_as("text"), "id")
        .expr_as(Expr::col(("tp", "topic_id")).cast_as("text"), "t1")
        .expr_as(null_text(), "t2")
        .expr_as(null_text(), "t3")
        .expr_as(null_text(), "t4")
        .expr_as(null_text(), "t5")
        .expr_as(null_text(), "t6")
        .expr_as(null_text(), "t7")
        .expr_as(null_text(), "t8")
        .expr_as(null_bool(), "b1")
        .from_as(("private", "library_topics"), "tp")
        .and_where(Expr::col(("tp", "template_id")).in_subquery(template_ids.take()))
        .order_by(("tp", "template_id"), Order::Asc)
        .order_by(("tp", "topic_id"), Order::Asc)
        .limit(10001)
        .take();

    let mut combined = wrap_arm(templates.take(), "tpl");
    combined.union(UnionType::All, wrap_arm(topics, "tpc"));
    combined
}

pub(super) async fn templates_with_topics(
    db: &mut PgConnection,
    after: Option<&str>,
    company: Option<&str>,
) -> Result<(Vec<TemplateRow>, Vec<(String, String)>)> {
    let (sql, args) = statement(&templates_with_topics_query(after, company));
    let mut templates = Vec::new();
    let mut topics = Vec::new();
    let mut rows = sqlx::query_as_with::<_, TemplateUnionRow, _>(sql, args).fetch(db);
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        let row = row?;
        match row.kind.as_str() {
            "template" => templates.push(TemplateRow {
                id: row.id.ok_or(ReadError::Invalid)?,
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
            "topic" => topics.push((
                row.id.ok_or(ReadError::Invalid)?,
                row.t1.ok_or(ReadError::Invalid)?,
            )),
            _ => return Err(ReadError::Invalid),
        }
    }
    Ok((templates, topics))
}

pub(super) struct LinkedRunRow {
    pub(super) id: String,
    pub(super) created_at: String,
    pub(super) time_zone: String,
}

fn apply_linked_filters(
    query: &mut SelectStatement,
    template: &str,
    before_at: Option<&str>,
    before_id: Option<&str>,
) {
    query
        .from_as(("private", "library_linked_runs"), "r")
        .and_where(Expr::col(("r", "template_id")).eq(uuid(template)));
    if let (Some(at), Some(bid)) = (before_at, before_id) {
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
    query
        .order_by(("r", "created_at"), Order::Desc)
        .order_by(("r", "id"), Order::Asc)
        .limit(250);
}

fn linked_with_starts_query(
    template: &str,
    before_at: Option<&str>,
    before_id: Option<&str>,
) -> SelectStatement {
    let mut linked_ids = Query::select();
    linked_ids.column(("r", "id"));
    apply_linked_filters(&mut linked_ids, template, before_at, before_id);

    let mut runs = Query::select();
    runs.expr_as(Expr::val("run").cast_as("text"), "kind")
        .expr_as(Expr::col(("r", "id")).cast_as("text"), "id")
        .expr_as(Expr::col(("r", "created_at")).cast_as("text"), "t1")
        .expr_as(Expr::col(("r", "time_zone")), "t2");
    apply_linked_filters(&mut runs, template, before_at, before_id);

    let slots = Query::select()
        .expr_as(Expr::val("slot").cast_as("text"), "kind")
        .expr_as(Expr::col(("s", "course_run_id")).cast_as("text"), "id")
        .expr_as(Expr::col(("s", "starts_at")).cast_as("text"), "t1")
        .expr_as(null_text(), "t2")
        .from_as(("private", "library_linked_sessions"), "s")
        .and_where(Expr::col(("s", "course_run_id")).in_subquery(linked_ids.take()))
        .take();

    let mut combined = wrap_arm(runs.take(), "lr");
    combined.union(UnionType::All, wrap_arm(slots, "ls"));
    combined
}

pub(super) async fn linked_with_starts(
    db: &mut PgConnection,
    template: &str,
    before_at: Option<&str>,
    before_id: Option<&str>,
) -> Result<(Vec<LinkedRunRow>, Vec<(String, Option<String>)>)> {
    let (sql, args) = statement(&linked_with_starts_query(template, before_at, before_id));
    let mut runs = Vec::new();
    let mut starts = Vec::new();
    let mut rows =
        sqlx::query_as_with::<_, (String, String, Option<String>, Option<String>), _>(sql, args)
            .fetch(db);
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        let (kind, id, t1, t2) = row?;
        match kind.as_str() {
            "run" => runs.push(LinkedRunRow {
                id,
                created_at: t1.ok_or(ReadError::Invalid)?,
                time_zone: t2.ok_or(ReadError::Invalid)?,
            }),
            "slot" => starts.push((id, t1)),
            _ => return Err(ReadError::Invalid),
        }
    }
    Ok((runs, starts))
}

pub(super) struct ExportRunRow {
    pub(super) template_id: String,
    pub(super) time_zone: String,
    pub(super) delivery_type: String,
    pub(super) teaching_language: Option<String>,
    pub(super) venue: Option<String>,
    pub(super) required: Option<bool>,
}

pub(super) struct ExportCourseRow {
    pub(super) name: String,
    pub(super) title: String,
    pub(super) description: String,
    pub(super) syllabus: String,
    pub(super) prerequisites: String,
    pub(super) exam_required: bool,
}

#[derive(sqlx::FromRow)]
struct ExportUnionRow {
    kind: String,
    t1: Option<String>,
    t2: Option<String>,
    t3: Option<String>,
    t4: Option<String>,
    t5: Option<String>,
    b1: Option<bool>,
}

pub(super) async fn export_run_with_slots(
    db: &mut PgConnection,
    run: &str,
    company: &str,
) -> Result<(Option<ExportRunRow>, Vec<(String, String)>)> {
    let run_exists = Query::select()
        .expr(Expr::val(1))
        .from(("private", "library_export_runs"))
        .and_where(Expr::col("id").eq(uuid(run)))
        .and_where(Expr::col("organisation_id").eq(uuid(company)))
        .take();
    let run_q = Query::select()
        .expr_as(Expr::val("run").cast_as("text"), "kind")
        .expr_as(text("template_id"), "t1")
        .expr_as(Expr::col("time_zone"), "t2")
        .expr_as(text("delivery_type"), "t3")
        .expr_as(text("teaching_language"), "t4")
        .expr_as(Expr::col("venue"), "t5")
        .expr_as(Expr::col("required"), "b1")
        .from(("private", "library_export_runs"))
        .and_where(Expr::col("id").eq(uuid(run)))
        .and_where(Expr::col("organisation_id").eq(uuid(company)))
        .take();
    let slots_q = Query::select()
        .expr_as(Expr::val("slot").cast_as("text"), "kind")
        .expr_as(Expr::col(("s", "starts_at")).cast_as("text"), "t1")
        .expr_as(Expr::col(("s", "ends_at")).cast_as("text"), "t2")
        .expr_as(null_text(), "t3")
        .expr_as(null_text(), "t4")
        .expr_as(null_text(), "t5")
        .expr_as(null_bool(), "b1")
        .from_as(("private", "library_export_sessions"), "s")
        .and_where(Expr::col(("s", "course_run_id")).eq(uuid(run)))
        .and_where(Expr::exists(run_exists))
        .order_by(("s", "starts_at"), Order::Asc)
        .order_by(("s", "ends_at"), Order::Asc)
        .limit(61)
        .take();
    let mut combined = wrap_arm(run_q, "er");
    combined.union(UnionType::All, wrap_arm(slots_q, "es"));
    let (sql, args) = statement(&combined);
    let mut run_row = None;
    let mut slots = Vec::new();
    let mut rows = sqlx::query_as_with::<_, ExportUnionRow, _>(sql, args).fetch(db);
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        let row = row?;
        match row.kind.as_str() {
            "run" => {
                run_row = Some(ExportRunRow {
                    template_id: row.t1.ok_or(ReadError::Invalid)?,
                    time_zone: row.t2.ok_or(ReadError::Invalid)?,
                    delivery_type: row.t3.ok_or(ReadError::Invalid)?,
                    teaching_language: row.t4,
                    venue: row.t5,
                    required: row.b1,
                });
            }
            "slot" => slots.push((
                row.t1.ok_or(ReadError::Invalid)?,
                row.t2.ok_or(ReadError::Invalid)?,
            )),
            _ => return Err(ReadError::Invalid),
        }
    }
    Ok((run_row, slots))
}

fn export_course_base(template: &str, company: &str, from_run: bool) -> SelectStatement {
    Query::select()
        .from(("private", "library_templates"))
        .join(
            JoinType::InnerJoin,
            ("private", "framework_companies"),
            Expr::col(("framework_companies", "listed"))
                .and(Expr::col(("framework_companies", "id")).eq(uuid(company))),
        )
        .and_where(Expr::col(("library_templates", "id")).eq(uuid(template)))
        .and_where(
            Expr::col(("library_templates", "owner_organisation_id"))
                .eq(Expr::col(("framework_companies", "id")))
                .or(Expr::val(from_run)
                    .and(Expr::col(("library_templates", "owner_organisation_id")).is_null())),
        )
        .take()
}

pub(super) async fn export_course_with_topics(
    db: &mut PgConnection,
    template: &str,
    company: &str,
    from_run: bool,
) -> Result<(Option<ExportCourseRow>, Vec<(String, String, String)>)> {
    let course_exists = export_course_base(template, company, from_run)
        .expr(Expr::val(1))
        .take();
    let course_q = export_course_base(template, company, from_run)
        .expr_as(Expr::val("course").cast_as("text"), "kind")
        .expr_as(Expr::col(("framework_companies", "name")), "t1")
        .expr_as(Expr::col(("library_templates", "title")), "t2")
        .expr_as(Expr::col(("library_templates", "description")), "t3")
        .expr_as(Expr::col(("library_templates", "syllabus")), "t4")
        .expr_as(Expr::col(("library_templates", "prerequisites")), "t5")
        .expr_as(Expr::col(("library_templates", "exam_required")), "b1")
        .take();
    let topics_q = Query::select()
        .expr_as(Expr::val("topic").cast_as("text"), "kind")
        .expr_as(Expr::col(("tp", "kind")).cast_as("text"), "t1")
        .expr_as(Expr::col(("tp", "label_de")), "t2")
        .expr_as(Expr::col(("tp", "label_en")), "t3")
        .expr_as(null_text(), "t4")
        .expr_as(null_text(), "t5")
        .expr_as(null_bool(), "b1")
        .from_as(("private", "library_export_topics"), "tp")
        .and_where(Expr::col(("tp", "template_id")).eq(uuid(template)))
        .and_where(Expr::exists(course_exists))
        .order_by(("tp", "kind"), Order::Asc)
        .order_by(("tp", "label_de"), Order::Asc)
        .order_by(("tp", "label_en"), Order::Asc)
        .limit(51)
        .take();
    let mut combined = wrap_arm(course_q, "ec");
    combined.union(UnionType::All, wrap_arm(topics_q, "et"));
    let (sql, args) = statement(&combined);
    let mut course = None;
    let mut topics = Vec::new();
    let mut rows = sqlx::query_as_with::<_, ExportUnionRow, _>(sql, args).fetch(db);
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        let row = row?;
        match row.kind.as_str() {
            "course" => {
                course = Some(ExportCourseRow {
                    name: row.t1.ok_or(ReadError::Invalid)?,
                    title: row.t2.ok_or(ReadError::Invalid)?,
                    description: row.t3.ok_or(ReadError::Invalid)?,
                    syllabus: row.t4.ok_or(ReadError::Invalid)?,
                    prerequisites: row.t5.ok_or(ReadError::Invalid)?,
                    exam_required: row.b1.ok_or(ReadError::Invalid)?,
                });
            }
            "topic" => topics.push((
                row.t1.ok_or(ReadError::Invalid)?,
                row.t2.ok_or(ReadError::Invalid)?,
                row.t3.ok_or(ReadError::Invalid)?,
            )),
            _ => return Err(ReadError::Invalid),
        }
    }
    Ok((course, topics))
}

#[cfg(test)]
mod tests {
    use super::*;
    use sea_query::PostgresQueryBuilder;

    #[test]
    fn library_queries_omit_optional_predicates_when_absent() {
        let codes_plain = codes_query(None).to_string(PostgresQueryBuilder);
        assert!(!codes_plain.contains("IS NULL"), "{codes_plain}");
        assert!(!codes_plain.contains("\"id\" >"), "{codes_plain}");

        let codes_after = codes_query(Some("00000000-0000-4000-8000-000000000001"))
            .to_string(PostgresQueryBuilder);
        assert!(!codes_after.contains("IS NULL"), "{codes_after}");
        assert!(codes_after.contains("\"id\" >"), "{codes_after}");

        let tpl_plain = templates_with_topics_query(None, None).to_string(PostgresQueryBuilder);
        assert!(!tpl_plain.contains("IS NULL"), "{tpl_plain}");
        assert!(!tpl_plain.contains("\"id\" >"), "{tpl_plain}");
        assert!(
            !tpl_plain.contains("owner_organisation_id\" ="),
            "{tpl_plain}"
        );
        assert!(tpl_plain.contains("UNION ALL"), "{tpl_plain}");

        let tpl_filtered = templates_with_topics_query(
            Some("00000000-0000-4000-8000-000000000001"),
            Some("00000000-0000-4000-8000-000000000002"),
        )
        .to_string(PostgresQueryBuilder);
        assert!(!tpl_filtered.contains("IS NULL"), "{tpl_filtered}");
        assert!(tpl_filtered.contains("\"t\".\"id\" >"), "{tpl_filtered}");
        assert!(
            tpl_filtered.contains("owner_organisation_id\" ="),
            "{tpl_filtered}"
        );

        let linked_plain =
            linked_with_starts_query("00000000-0000-4000-8000-000000000001", None, None)
                .to_string(PostgresQueryBuilder);
        assert!(!linked_plain.contains("IS NULL"), "{linked_plain}");
        assert!(!linked_plain.contains("created_at\" <"), "{linked_plain}");
        assert!(linked_plain.contains("UNION ALL"), "{linked_plain}");

        let linked_cursor = linked_with_starts_query(
            "00000000-0000-4000-8000-000000000001",
            Some("2026-12-01T10:00:00Z"),
            Some("00000000-0000-4000-8000-000000000002"),
        )
        .to_string(PostgresQueryBuilder);
        assert!(!linked_cursor.contains("IS NULL"), "{linked_cursor}");
        assert!(linked_cursor.contains("created_at\" <"), "{linked_cursor}");
        assert!(linked_cursor.contains("\"r\".\"id\" >"), "{linked_cursor}");
    }
}
