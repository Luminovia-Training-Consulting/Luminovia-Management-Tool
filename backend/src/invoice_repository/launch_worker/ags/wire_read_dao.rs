use crate::invoice_repository::builder::{statement, text};
use sea_query::{Expr, ExprTrait, LockType, Query, SelectStatement};
use sqlx::{PgConnection, postgres::PgRow};

fn item_columns(query: &mut SelectStatement) -> &mut SelectStatement {
    query
        .expr_as(text("id"), "id")
        .column("label")
        .expr_as(text("score_maximum"), "score_maximum")
        .expr_as(text("resource_link_id"), "resource_link_id")
        .columns(["resource_id", "tag"])
        .expr_as(text("starts_at"), "starts_at")
        .expr_as(text("ends_at"), "ends_at")
}

fn wire_text(value: Option<&str>) -> Expr {
    Expr::val(value.map(str::to_owned)).cast_as("text")
}

fn wire_uuid(value: Option<&str>) -> Expr {
    wire_text(value).cast_as("uuid")
}

fn list_query(
    after: Option<&str>,
    resource: Option<&str>,
    tag: Option<&str>,
    link: Option<&str>,
    limit: i64,
) -> SelectStatement {
    let mut query = Query::select();
    item_columns(&mut query)
        .from(("private", "lw_items"))
        .and_where(Expr::col("archived_at").is_null())
        .and_where(
            wire_text(after)
                .is_null()
                .or(Expr::col("id").gt(wire_uuid(after))),
        )
        .and_where(
            wire_text(resource)
                .is_null()
                .or(Expr::col("resource_id").eq(wire_text(resource))),
        )
        .and_where(
            wire_text(tag)
                .is_null()
                .or(Expr::col("tag").eq(wire_text(tag))),
        )
        .and_where(
            wire_text(link)
                .is_null()
                .or(Expr::col("resource_link_id").eq(wire_uuid(link))),
        )
        .order_by("id", sea_query::Order::Asc)
        .limit(limit as u64);
    query
}

pub(super) async fn list(
    db: &mut PgConnection,
    after: Option<&str>,
    resource: Option<&str>,
    tag: Option<&str>,
    link: Option<&str>,
    limit: i64,
) -> Result<Vec<PgRow>, sqlx::Error> {
    let (sql, args) = statement(&list_query(after, resource, tag, link, limit));
    sqlx::query_with(sql, args).fetch_all(db).await
}

pub(super) async fn item_lock(db: &mut PgConnection) -> Result<Option<PgRow>, sqlx::Error> {
    let mut query = Query::select();
    item_columns(&mut query)
        .from(("private", "lw_items"))
        .and_where(Expr::col("archived_at").is_null())
        .lock(LockType::NoKeyUpdate);
    let (sql, args) = statement(&query);
    sqlx::query_with(sql, args).fetch_optional(db).await
}

pub(super) async fn retire(db: &mut PgConnection, at: &str) -> Result<u64, sqlx::Error> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "lw_retire_items"))
            .value("archived_at", wire_text(Some(at)).cast_as("timestamptz"))
            .and_where(Expr::col("archived_at").is_null()),
    );
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected())
}

/// Line item fields for creating or updating an LTI AGS line item.
pub(super) struct WriteItemArgs<'a> {
    pub(super) update: bool,
    pub(super) label: &'a str,
    pub(super) max: &'a str,
    pub(super) resource: Option<&'a str>,
    pub(super) tag: Option<&'a str>,
    pub(super) start: Option<&'a str>,
    pub(super) end: Option<&'a str>,
    pub(super) deployment: &'a str,
    pub(super) link: Option<&'a str>,
}

pub(super) async fn write(
    db: &mut PgConnection,
    input: WriteItemArgs<'_>,
) -> Result<Option<PgRow>, sqlx::Error> {
    let values = [
        Expr::val(input.label.to_owned()),
        wire_text(Some(input.max)).cast_as("numeric"),
        Expr::val(input.resource.map(str::to_owned)),
        Expr::val(input.tag.map(str::to_owned)),
        wire_text(input.start).cast_as("timestamptz"),
        wire_text(input.end).cast_as("timestamptz"),
    ];
    let returning = Query::returning().exprs([
        text("id"),
        Expr::col("label"),
        text("score_maximum"),
        text("resource_link_id"),
        Expr::col("resource_id"),
        Expr::col("tag"),
        text("starts_at"),
        text("ends_at"),
    ]);
    let (sql, args) = if input.update {
        let mut query = Query::update();
        query
            .table(("private", "lw_edit_items"))
            .and_where(Expr::col("archived_at").is_null());
        for (column, value) in [
            "label",
            "score_maximum",
            "resource_id",
            "tag",
            "starts_at",
            "ends_at",
        ]
        .into_iter()
        .zip(values)
        {
            query.value(column, value);
        }
        statement(query.returning(returning))
    } else {
        let mut query = Query::insert();
        query.into_table(("private", "lw_new_items")).columns([
            "label",
            "score_maximum",
            "resource_id",
            "tag",
            "starts_at",
            "ends_at",
            "registration_id",
            "resource_link_id",
        ]);
        query.values_panic(
            values
                .into_iter()
                .chain([wire_uuid(Some(input.deployment)), wire_uuid(input.link)]),
        );
        statement(query.returning(returning))
    };
    sqlx::query_with(sql, args).fetch_optional(db).await
}

#[derive(Clone, Copy)]
pub(super) enum ScoreFact {
    Subject,
    Profile,
    Role,
    Membership,
    Enrolment,
}

pub(super) async fn score_fact(
    db: &mut PgConnection,
    fact: ScoreFact,
) -> Result<bool, sqlx::Error> {
    let (table, column) = match fact {
        ScoreFact::Subject => ("lw_subjects", "subject_id"),
        ScoreFact::Profile => ("lw_learner_profile", "id"),
        ScoreFact::Role => ("lw_learner_role", "user_id"),
        ScoreFact::Membership => ("lw_membership", "user_id"),
        ScoreFact::Enrolment => ("lw_enrolment", "user_id"),
    };
    let (sql, args) = statement(
        Query::select()
            .column(column)
            .from(("private", table))
            .lock(LockType::Share),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}

pub(super) async fn update_score(
    db: &mut PgConnection,
    at: &str,
    ratio: Option<&str>,
    activity: &str,
    grading: &str,
    comment: Option<&str>,
) -> Result<u64, sqlx::Error> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "lw_scores"))
            .value("source_at", wire_text(Some(at)).cast_as("timestamptz"))
            .value("score_ratio", wire_text(ratio).cast_as("numeric"))
            .value("activity_progress", activity.to_owned())
            .value("grading_progress", grading.to_owned())
            .value("comment", comment.map(str::to_owned))
            .and_where(Expr::col("source_at").lt(wire_text(Some(at)).cast_as("timestamptz"))),
    );
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected())
}

/// Score fields for recording a new LTI AGS score.
pub(super) struct InsertScoreArgs<'a> {
    pub(super) deployment: &'a str,
    pub(super) key: &'a str,
    pub(super) subject: &'a str,
    pub(super) at: &'a str,
    pub(super) ratio: Option<&'a str>,
    pub(super) activity: &'a str,
    pub(super) grading: &'a str,
    pub(super) comment: Option<&'a str>,
}

pub(super) async fn insert_score(
    db: &mut PgConnection,
    input: InsertScoreArgs<'_>,
) -> Result<(), sqlx::Error> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "lw_scores"))
            .columns([
                "registration_id",
                "line_item_id",
                "subject_id",
                "source_at",
                "score_ratio",
                "activity_progress",
                "grading_progress",
                "comment",
            ])
            .values_panic([
                wire_uuid(Some(input.deployment)),
                wire_uuid(Some(input.key)),
                wire_uuid(Some(input.subject)),
                wire_text(Some(input.at)).cast_as("timestamptz"),
                wire_text(input.ratio).cast_as("numeric"),
                Expr::val(input.activity.to_owned()),
                Expr::val(input.grading.to_owned()),
                Expr::val(input.comment.map(str::to_owned)),
            ]),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use sea_query::{PostgresQueryBuilder, Value};

    #[test]
    fn list_binds_the_requested_page_size() {
        let (sql, args) = list_query(None, None, None, None, 137).build(PostgresQueryBuilder);
        assert!(sql.as_str().ends_with("LIMIT $9"), "{sql}");
        assert_eq!(args.0.last(), Some(&Value::BigUnsigned(Some(137))));
    }
}
