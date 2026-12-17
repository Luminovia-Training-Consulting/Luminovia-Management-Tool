//! Permission views check the exact prepared statement text. A single bound
//! UUID array keeps the signature independent of request size and ordering.
use crate::invoice_repository::builder::{statement, uuid_set};
use sea_query::{
    Expr, ExprTrait, JoinType, LockType, Order, Query, SelectStatement, extension::postgres::PgFunc,
};
use sqlx::{Error, PgConnection};
fn topics(ids: &[&str]) -> SelectStatement {
    Query::select()
        .expr(Expr::col("archived_at").is_null())
        .from(("private", "taxonomy_selected_topics"))
        .and_where(uuid_set("id", ids))
        .order_by("id", Order::Asc)
        .lock(LockType::Share)
        .take()
}
fn owners(ids: &[&str]) -> SelectStatement {
    let values: Vec<String> = ids.iter().map(|id| (*id).to_owned()).collect();
    Query::select()
        .expr(Expr::col(("r", "organisation_id")).cast_as("text"))
        .expr(Expr::col(("t", "owner_organisation_id")).cast_as("text"))
        .from_as(("private", "taxonomy_changed_runs"), "r")
        .join_as(
            JoinType::InnerJoin,
            ("private", "taxonomy_run_templates"),
            "t",
            Expr::col(("t", "id")).equals(("r", "template_id")),
        )
        .and_where(Expr::col(("r", "id")).eq(PgFunc::any(
            Expr::val(values).cast_as("text[]").cast_as("uuid[]"),
        )))
        .order_by(("t", "id"), Order::Asc)
        .lock_with_tables(LockType::Share, ["t"])
        .take()
}
pub(super) async fn active(db: &mut PgConnection, ids: &[&str]) -> Result<Vec<bool>, Error> {
    let (sql, args) = statement(&topics(ids));
    sqlx::query_scalar_with(sql, args).fetch_all(db).await
}
pub(super) async fn ownership(
    db: &mut PgConnection,
    runs: &[&str],
) -> Result<Vec<(Option<String>, Option<String>)>, Error> {
    let (sql, args) = statement(&owners(runs));
    sqlx::query_as_with(sql, args).fetch_all(db).await
}
pub fn taxonomy_lock_signatures() -> [String; 2] {
    [statement(&topics(&[])).0.0, statement(&owners(&[])).0.0]
}
#[test]
fn locks_only_templates_on_owner_check() {
    let [topic, owner] = taxonomy_lock_signatures();
    assert_eq!(topic, statement(&topics(&["topic"])).0.0);
    assert_eq!(owner, statement(&owners(&["first", "second"])).0.0);
    assert!(owner.contains(r#"FOR SHARE OF "t""#));
}

#[derive(Clone, Copy)]
pub enum ImportTopics {
    Template,
    Job,
    EditTemplate,
}
impl ImportTopics {
    fn insert(self, owner: &str, ids: Vec<String>) -> sea_query::InsertStatement {
        let (table, key) = match self {
            Self::EditTemplate => ("edit_topic", "template_id"),
            Self::Template => ("import_taxonomy", "template_id"),
            Self::Job => ("import_requirements", "job_id"),
        };
        let rows = Query::select()
            .expr(crate::invoice_repository::builder::uuid(owner))
            .expr(
                sea_query::Func::cust("unnest")
                    .arg(Expr::val(ids).cast_as("text[]").cast_as("uuid[]")),
            )
            .take();
        Query::insert()
            .into_table(("private", table))
            .columns([key, "topic_id"])
            .select_from(rows)
            .expect("fixed topic fields")
            .take()
    }
    pub fn replacement(previous: &str) -> Option<&'static str> {
        match previous {
            super::prior::EDIT_TEMPLATE => Some(Self::EditTemplate.signature()),
            super::prior::SERIES_COPY => Some(Self::series_signature()),
            super::prior::IMPORT_TEMPLATE => Some(Self::Template.signature()),
            super::prior::IMPORT_JOB => Some(Self::Job.signature()),
            _ => None,
        }
    }
    fn signature(self) -> &'static str {
        static SQL: std::sync::LazyLock<[String; 3]> = std::sync::LazyLock::new(|| {
            [
                ImportTopics::Template,
                ImportTopics::Job,
                ImportTopics::EditTemplate,
            ]
            .map(|s| statement(&s.insert("", vec![])).0.0)
        });
        &SQL[self as usize]
    }
    pub(in crate::invoice_repository) async fn assign(
        self,
        db: &mut PgConnection,
        owner: &str,
        ids: Vec<String>,
    ) -> super::Result<()> {
        if ids.is_empty() {
            return Ok(());
        }
        super::topics(db, &ids, self.signature()).await?;
        let (sql, args) = statement(&self.insert(owner, ids));
        sqlx::query_with(sql, args).execute(db).await?;
        Ok(())
    }
}

impl ImportTopics {
    fn series(destination: &str, source: &str) -> sea_query::InsertStatement {
        use crate::invoice_repository::builder::uuid;
        let view = ("private", "copy_write_topics");
        let rows = Query::select()
            .expr(uuid(destination))
            .column("topic_id")
            .from(view)
            .and_where(Expr::col("template_id").eq(uuid(source)))
            .take();
        Query::insert()
            .into_table(view)
            .columns(["template_id", "topic_id"])
            .select_from(rows)
            .expect("fixed topic copy")
            .take()
    }
    fn series_signature() -> &'static str {
        static SQL: std::sync::LazyLock<String> =
            std::sync::LazyLock::new(|| statement(&ImportTopics::series("", "")).0.0);
        &SQL
    }
    pub(in crate::invoice_repository) async fn copy_series(
        db: &mut PgConnection,
        destination: &str,
        source: &str,
        selected: &[String],
    ) -> super::Result<()> {
        super::topics(db, selected, Self::series_signature()).await?;
        let (sql, args) = statement(&Self::series(destination, source));
        sqlx::query_with(sql, args).execute(db).await?;
        Ok(())
    }
}
