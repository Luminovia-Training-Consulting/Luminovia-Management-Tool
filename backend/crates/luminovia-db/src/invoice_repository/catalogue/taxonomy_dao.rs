//! Runtime commands and installer fingerprints share exactly one builder.
use crate::invoice_repository::builder::SelectFromChecked as _;
use crate::invoice_repository::{
    activity_dao::{business, business_write, wire},
    builder::{statement, text, uuid},
};
use sea_query::{Expr, ExprTrait, Func, IntoIden, OnConflict, Query, TableRef, WithQuery};
use sqlx::{Error, PgConnection, postgres::PgQueryResult};
use std::sync::LazyLock;
fn optional(value: Option<&str>) -> Expr {
    Expr::val(value.map(str::to_owned))
        .cast_as("text")
        .cast_as("uuid")
}
pub(super) struct Labels<'a> {
    pub de: &'a str,
    pub en: &'a str,
    pub kind: &'a str,
    pub parent: Option<&'a str>,
    pub aliases: Vec<String>,
    pub german: &'a str,
    pub english: &'a str,
}
impl Labels<'_> {
    fn query(self, key: &str, versions: Option<(i32, i32)>) -> WithQuery {
        let view = ("private", "knowledge_write_topics");
        let [de, en, kind, german, english] =
            [self.de, self.en, self.kind, self.german, self.english]
                .map(|s| Expr::val(s.to_owned()));
        if let Some((prior, next)) = versions {
            let write = Query::update()
                .table(view)
                .value("label_de", de)
                .value("label_en", en)
                .value("kind", kind)
                .value("parent_id", optional(self.parent))
                .value("aliases", self.aliases)
                .value("description_de", german)
                .value("description_en", english)
                .value("version", next)
                .and_where(Expr::col("id").eq(uuid(key)))
                .and_where(Expr::col("version").eq(prior))
                .and_where(Expr::col("archived_at").is_null())
                .returning_col("id")
                .take();
            business_write(
                write,
                business("topics", "updated", Expr::col(("c", "id"))),
                Some(Query::select().expr(text("id")).take()),
            )
        } else {
            let write = Query::insert()
                .into_table(view)
                .columns([
                    "id",
                    "label_de",
                    "label_en",
                    "kind",
                    "parent_id",
                    "aliases",
                    "description_de",
                    "description_en",
                ])
                .values_panic([
                    uuid(key),
                    de,
                    en,
                    kind,
                    optional(self.parent),
                    Expr::val(self.aliases),
                    german,
                    english,
                ])
                .returning_col("id")
                .take();
            business_write(
                write,
                business("topics", "created", Expr::col(("c", "id"))),
                Some(Query::select().expr(text("id")).take()),
            )
        }
    }
    pub(super) async fn save(
        self,
        db: &mut PgConnection,
        key: &str,
        versions: Option<(i32, i32)>,
    ) -> Result<Option<String>, Error> {
        let (sql, args) = statement(&self.query(key, versions));
        sqlx::query_scalar_with(sql, args).fetch_optional(db).await
    }
}
fn archive(key: &str, at: Option<String>, prior: i32, next: i32) -> WithQuery {
    let write = Query::update()
        .table(("private", "knowledge_write_topics"))
        .value(
            "archived_at",
            Expr::val(at).cast_as("text").cast_as("timestamptz"),
        )
        .value("version", next)
        .and_where(Expr::col("id").eq(uuid(key)))
        .and_where(Expr::col("version").eq(prior))
        .returning_col("id")
        .take();
    business_write(
        write,
        business("topics", "updated", Expr::col(("c", "id"))),
        None,
    )
}
pub(super) async fn archive_topic(
    db: &mut PgConnection,
    key: &str,
    at: Option<String>,
    prior: i32,
    next: i32,
) -> Result<bool, Error> {
    let (sql, args) = statement(&archive(key, at, prior, next));
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected()
        == 1)
}
fn expertise(actor: Option<&str>, topic: &str) -> sea_query::InsertStatement {
    let (view, user) = match actor {
        Some(id) => ("catalogue_edit_expertise", uuid(id)),
        None => (
            "own_expertise_links",
            crate::invoice_repository::builder::auth_uid(),
        ),
    };
    Query::insert()
        .into_table(("private", view))
        .columns(["user_id", "topic_id"])
        .values_panic([user, uuid(topic)])
        .on_conflict(OnConflict::new().do_nothing().to_owned())
        .take()
}
pub(super) async fn select(
    db: &mut PgConnection,
    actor: Option<&str>,
    topic: &str,
) -> Result<PgQueryResult, Error> {
    let (sql, args) = statement(&expertise(actor, topic));
    sqlx::query_with(sql, args).execute(db).await
}
fn skill(user: &str, topic: &str, change: Option<(i32, Option<&str>)>) -> WithQuery {
    let view = ("private", "skill_write_state");
    if let Some((version, evidence)) = change {
        let write = Query::update()
            .table(view)
            .value("version", version)
            .value("evidence_id", optional(evidence))
            .and_where(Expr::col("user_id").eq(uuid(user)))
            .and_where(Expr::col("topic_id").eq(uuid(topic)))
            .returning_col("user_id")
            .take();
        business_write(
            write,
            business(
                "qualification_states",
                "updated",
                Expr::col(("c", "user_id")),
            ),
            None,
        )
    } else {
        let write = Query::insert()
            .into_table(view)
            .columns(["user_id", "topic_id"])
            .values_panic([uuid(user), uuid(topic)])
            .on_conflict(OnConflict::new().do_nothing().to_owned())
            .returning_col("user_id")
            .take();
        business_write(
            write,
            business(
                "qualification_states",
                "created",
                Expr::col(("c", "user_id")),
            ),
            None,
        )
    }
}
pub(super) async fn qualification(
    db: &mut PgConnection,
    user: &str,
    topic: &str,
    change: Option<(i32, Option<&str>)>,
) -> Result<bool, Error> {
    let (sql, args) = statement(&skill(user, topic, change));
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected()
        == 1)
}
fn visibility(key: &str, published: bool, at: Option<String>) -> WithQuery {
    let write = Query::update()
        .table(("private", "catalogue_course_runs"))
        .value("published", published)
        .value(
            "archived_at",
            Expr::val(at).cast_as("text").cast_as("timestamptz"),
        )
        .and_where(Expr::col("id").eq(uuid(key)))
        .take();
    crate::invoice_repository::activity_dao::revised_by(
        write,
        "course_runs",
        "catalogue_course_runs",
        "id",
        Expr::val(1),
    )
}
pub(super) async fn set_visibility(
    db: &mut PgConnection,
    key: &str,
    published: bool,
    at: Option<String>,
) -> Result<bool, Error> {
    let (sql, args) = statement(&visibility(key, published, at));
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected()
        == 1)
}
fn batch(
    keys: Vec<String>,
    visible: Vec<bool>,
    dates: Vec<Option<String>>,
) -> sea_query::UpdateStatement {
    let dates = dates
        .into_iter()
        .map(Option::unwrap_or_default)
        .collect::<Vec<_>>();
    let source = Query::select()
        .expr_as(
            Func::cust("pg_catalog.unnest")
                .arg(Expr::val(keys).cast_as("text[]").cast_as("uuid[]")),
            "run",
        )
        .expr_as(
            Func::cust("pg_catalog.unnest").arg(Expr::val(visible).cast_as("boolean[]")),
            "visible",
        )
        .expr_as(
            Func::cust("pg_catalog.unnest").arg(Expr::val(dates).cast_as("text[]")),
            "stamp",
        )
        .take();
    let at = Expr::from(Func::cust("nullif").arg(Expr::col(("v", "stamp"))).arg(""))
        .cast_as("timestamptz");
    Query::update()
        .table(("private", "archive_write_runs"))
        .value("published", Expr::col(("v", "visible")))
        .value("archived_at", at)
        .from(TableRef::SubQuery(Box::new(source), "v".into_iden()))
        .and_where(Expr::col("id").equals(("v", "run")))
        .take()
}
pub(super) async fn archive_runs(
    db: &mut PgConnection,
    keys: &[String],
    visible: Vec<bool>,
    dates: Vec<Option<String>>,
) -> Result<u64, Error> {
    if keys.len() != visible.len() || keys.len() != dates.len() {
        return Err(Error::Protocol("unpaired archive rows".into()));
    }
    let (sql, args) = statement(&batch(keys.to_vec(), visible, dates));
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected())
}
type Hook = (
    &'static str,
    &'static str,
    &'static str,
    &'static [&'static str],
);
static SQL: LazyLock<[String; 10]> = LazyLock::new(|| {
    let labels = || Labels {
        de: "",
        en: "",
        kind: "",
        parent: None,
        aliases: vec![],
        german: "",
        english: "",
    };
    [
        wire(labels().query("", None)),
        wire(labels().query("", Some((1, 2)))),
        wire(archive("", None, 1, 2)),
        wire(skill("", "", None)),
        wire(skill("", "", Some((1, None)))),
        wire(visibility("", false, None)),
        statement(&batch(vec![], vec![], vec![])).0.0,
        statement(&expertise(None, "")).0.0,
        statement(&expertise(Some(""), "")).0.0,
        statement(&copy_query("", "")).0.0,
    ]
});
static TEXT: LazyLock<[&str; 10]> = LazyLock::new(|| SQL.each_ref().map(String::as_str));
pub fn catalogue_topic_hooks() -> &'static [Hook] {
    static HOOKS: LazyLock<[Hook; 3]> = LazyLock::new(|| {
        [
            ("public.topics", "id", "all", &TEXT[..3]),
            (
                "private.qualification_states",
                "user_id",
                "all",
                &TEXT[3..5],
            ),
            ("public.course_runs", "id", "all", &TEXT[5..6]),
        ]
    });
    &*HOOKS
}
pub fn taxonomy_writes(table: &str) -> &'static [&'static str] {
    match table {
        "public.topics" => &TEXT[..3],
        "public.course_runs" => &TEXT[5..7],
        "public.lecturer_topics" => &TEXT[7..9],
        "public.course_template_topics" => &TEXT[9..],
        _ => &[],
    }
}
#[derive(Clone, Copy)]
pub enum TaxonomyWrite {
    Create = 0,
    Edit = 1,
    Archive = 2,
    Visibility = 5,
    Batch = 6,
    Own = 7,
    Managed = 8,
    CopyTemplate = 9,
}
impl TaxonomyWrite {
    pub fn signature(self) -> &'static str {
        TEXT[self as usize]
    }
}
#[test]
fn archive_uses_one_signature_for_mixed_visibility() {
    let (sql, _) = statement(&batch(
        vec!["first".into(), "second".into()],
        vec![true, false],
        vec![None, Some("now".into())],
    ));
    assert_eq!(sql.0, TaxonomyWrite::Batch.signature());
    assert!(!sql.0.contains("first"));
    assert_ne!(
        TaxonomyWrite::Managed.signature(),
        TaxonomyWrite::Own.signature()
    );
    assert_eq!(
        wire(archive("key", Some("time".into()), 9, 10)),
        TaxonomyWrite::Archive.signature()
    );
}

fn copy_query(source: &str, target: &str) -> sea_query::InsertStatement {
    let table = ("private", "creator_copy_topics");
    let read = Query::select()
        .expr(uuid(target))
        .column("topic_id")
        .from(table)
        .and_where(Expr::col("template_id").eq(uuid(source)))
        .take();
    Query::insert()
        .into_table(table)
        .columns(["template_id", "topic_id"])
        .select_from_checked(read)
        .take()
}
pub(super) async fn copy_template(
    db: &mut PgConnection,
    source: &str,
    target: &str,
) -> Result<(), Error> {
    let (sql, args) = statement(&copy_query(source, target));
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
#[test]
fn copy_template_uses_only_the_template_guard() {
    let sql = statement(&copy_query("source-key", "target-key")).0.0;
    assert_eq!(sql, TaxonomyWrite::CopyTemplate.signature());
    assert!(!taxonomy_writes("public.lecturer_topics").contains(&sql.as_str()));
    assert!(taxonomy_writes("public.course_template_topics").contains(&sql.as_str()));
}
