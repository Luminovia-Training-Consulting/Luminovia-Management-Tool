//! Shared signed catalogue writes. The installer and runtime must generate
//! byte-identical statement shapes for each business event.
use crate::invoice_repository::{
    activity_dao::{business, business_write, wire},
    builder::{statement, text, uuid},
};
use sea_query::{
    Expr, ExprTrait, Func, JoinType, Keyword, Query, SubQueryStatement, UpdateStatement, WithQuery,
};
use sqlx::PgConnection;
use std::sync::LazyLock;
fn value(s: &str) -> Expr {
    Expr::val(s.to_owned())
}
fn optional(s: Option<&str>) -> Expr {
    Expr::val(s.map(str::to_owned))
}
fn class_id(s: Option<&str>) -> Expr {
    optional(s).cast_as("text").cast_as("uuid")
}
fn create(
    write: impl Into<SubQueryStatement>,
    table: &'static str,
    key: &'static str,
) -> WithQuery {
    business_write(
        write,
        business(table, "created", Expr::col(("c", key))),
        None,
    )
}
fn return_id(write: impl Into<SubQueryStatement>, table: &'static str) -> WithQuery {
    business_write(
        write,
        business(table, "created", Expr::col(("c", "id"))),
        Some(Query::select().expr(text("id")).take()),
    )
}
fn revision(mut write: UpdateStatement, table: &'static str, view: &'static str) -> WithQuery {
    write.returning_all();
    let mut events = business(table, "updated", Expr::col(("c", "id")));
    // These projections have a non-null primary key. Compare the same
    // pre-update snapshot, excluding operational timestamps.
    let business_fields = |alias: &'static str| {
        Expr::from(Func::cust("to_jsonb").arg(Expr::col(alias)))
            .sub(Expr::Constant("updated_at".into()).cast_as("text"))
            .sub(Expr::Constant("last_seen_at".into()).cast_as("text"))
    };
    events
        .join_as(
            JoinType::InnerJoin,
            ("private", view),
            "previous",
            Expr::col(("c", "id")).equals(("previous", "id")),
        )
        .and_where(business_fields("c").ne(business_fields("previous")));
    business_write(write, events, Some(Query::select().expr(text("id")).take()))
}
fn copy_query(source: &str, title: &str, target: &str) -> WithQuery {
    let mut write = Query::insert();
    write
        .into_table(("private", "creator_copy_templates"))
        .columns([
            "id",
            "title",
            "description",
            "syllabus",
            "prerequisites",
            "building_block_id",
            "building_block_source_id",
            "owner_organisation_id",
            "exam_required",
        ])
        .select_from(
            Query::select()
                .expr(uuid(target))
                .expr(value(title))
                .columns([
                    "description",
                    "syllabus",
                    "prerequisites",
                    "building_block_id",
                    "building_block_source_id",
                    "owner_organisation_id",
                    "exam_required",
                ])
                .from(("private", "creator_copy_templates"))
                .and_where(Expr::col("id").eq(uuid(source)))
                .take(),
        )
        .expect("template columns")
        .returning_col("id");
    return_id(write, "course_templates")
}
pub(super) async fn copy_template(
    db: &mut PgConnection,
    source: &str,
    title: &str,
    target: &str,
) -> Result<String, sqlx::Error> {
    let (sql, args) = statement(&copy_query(source, title, target));
    sqlx::query_scalar_with(sql, args).fetch_one(db).await
}
fn category_query(
    id: Option<&str>,
    slug: &str,
    de: &str,
    en: &str,
    archived: bool,
    kind: &str,
) -> WithQuery {
    if let Some(id) = id {
        return revision(
            Query::update()
                .table(("private", "knowledge_write_categories"))
                .value("slug", value(slug))
                .value("label_de", value(de))
                .value("label_en", value(en))
                .value("archived", archived)
                .and_where(Expr::col("kind").eq(value(kind)))
                .and_where(Expr::col("id").eq(uuid(id)))
                .take(),
            "knowledge_categories",
            "knowledge_write_categories",
        );
    }
    return_id(
        Query::insert()
            .into_table(("private", "knowledge_write_categories"))
            .columns(["slug", "label_de", "label_en", "archived", "kind"])
            .values_panic([
                value(slug),
                value(de),
                value(en),
                Expr::val(archived),
                value(kind),
            ])
            .returning_col("id")
            .take(),
        "knowledge_categories",
    )
}
pub(super) async fn category(
    db: &mut PgConnection,
    id: Option<&str>,
    slug: &str,
    de: &str,
    en: &str,
    archived: bool,
    kind: &str,
) -> Result<Option<String>, sqlx::Error> {
    let (sql, args) = statement(&category_query(id, slug, de, en, archived, kind));
    sqlx::query_scalar_with(sql, args).fetch_optional(db).await
}
fn class_query(key: &str, name: &str, url: Option<&str>, edit: bool) -> WithQuery {
    if edit {
        return revision(
            Query::update()
                .table(("private", "class_write_classes"))
                .value("name", value(name))
                .value("meeting_url", optional(url))
                .and_where(Expr::col("id").eq(uuid(key)))
                .take(),
            "course_classes",
            "class_write_classes",
        );
    }
    create(
        Query::insert()
            .into_table(("private", "class_write_classes"))
            .columns(["organisation_id", "name", "meeting_url"])
            .values_panic([uuid(key), value(name), optional(url)])
            .returning_col("id")
            .take(),
        "course_classes",
        "id",
    )
}
pub(super) async fn edit_class(
    db: &mut PgConnection,
    key: &str,
    name: &str,
    url: Option<&str>,
) -> Result<bool, sqlx::Error> {
    let (sql, args) = statement(&class_query(key, name, url, true));
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}
pub(super) async fn create_class(
    db: &mut PgConnection,
    key: &str,
    name: &str,
    url: Option<&str>,
) -> Result<(), sqlx::Error> {
    let (sql, args) = statement(&class_query(key, name, url, false));
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
fn contact_query(key: &str, name: &str, email: &str, phone: &str) -> WithQuery {
    return_id(
        Query::insert()
            .into_table(("private", "class_write_contacts"))
            .columns(["organisation_id", "name", "email", "phone"])
            .values_panic([uuid(key), value(name), value(email), value(phone)])
            .returning_col("id")
            .take(),
        "organisation_contacts",
    )
}
pub(super) async fn contact(
    db: &mut PgConnection,
    key: &str,
    name: &str,
    email: &str,
    phone: &str,
) -> Result<String, sqlx::Error> {
    let (sql, args) = statement(&contact_query(key, name, email, phone));
    sqlx::query_scalar_with(sql, args).fetch_one(db).await
}
fn membership_query(user: &str, org: &str) -> WithQuery {
    create(
        Query::insert()
            .into_table(("private", "grant_edit_memberships"))
            .columns(["user_id", "organisation_id"])
            .values_panic([uuid(user), uuid(org)])
            .returning_col("organisation_id")
            .take(),
        "client_organisation_memberships",
        "organisation_id",
    )
}
fn restore_query(org: &str) -> WithQuery {
    let write = Query::update()
        .table(("private", "grant_edit_memberships"))
        .value("removed_at", Expr::Keyword(Keyword::Null))
        .and_where(Expr::col("organisation_id").eq(uuid(org)))
        .returning(Query::returning().columns(["organisation_id", "user_id"]))
        .take();
    let mut events = business(
        "client_organisation_memberships",
        "updated",
        Expr::col(("c", "organisation_id")),
    );
    events
        .join_as(
            JoinType::InnerJoin,
            ("private", "grant_edit_memberships"),
            "previous",
            Expr::col(("previous", "user_id"))
                .equals(("c", "user_id"))
                .and(Expr::col(("previous", "organisation_id")).equals(("c", "organisation_id"))),
        )
        .and_where(Expr::col(("previous", "removed_at")).is_not_null());
    business_write(
        write,
        events,
        Some(Query::select().column("user_id").take()),
    )
}
fn revoke_query(at: &str) -> WithQuery {
    let write = Query::update()
        .table(("private", "grant_edit_memberships"))
        .value(
            "removed_at",
            value(at).cast_as("text").cast_as("timestamptz"),
        )
        .and_where(Expr::col("removed_at").is_null())
        .returning_col("organisation_id")
        .take();
    business_write(
        write,
        business(
            "client_organisation_memberships",
            "updated",
            Expr::col(("c", "organisation_id")),
        ),
        None,
    )
}
pub(super) async fn grant(
    db: &mut PgConnection,
    user: &str,
    org: &str,
    exists: bool,
) -> Result<(), sqlx::Error> {
    if exists {
        let (sql, args) = statement(&restore_query(org));
        sqlx::query_with(sql, args).fetch_one(db).await?;
    } else {
        let (sql, args) = statement(&membership_query(user, org));
        sqlx::query_with(sql, args).execute(db).await?;
    }
    Ok(())
}
pub(super) async fn revoke(db: &mut PgConnection, at: &str) -> Result<(), sqlx::Error> {
    let (sql, args) = statement(&revoke_query(at));
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
fn placement_query(org: &str, user: &str, link: &str, class: Option<&str>) -> WithQuery {
    create(
        Query::insert()
            .into_table(("private", "grant_place_membership"))
            .columns([
                "organisation_id",
                "user_id",
                "status",
                "link_request_id",
                "invited_by",
                "class_id",
            ])
            .values_panic([
                uuid(org),
                uuid(user),
                Expr::Constant("pending".into()),
                uuid(link),
                Func::cust("auth.uid").into(),
                class_id(class),
            ])
            .returning_col("organisation_id")
            .take(),
        "company_participant_memberships",
        "organisation_id",
    )
}
pub(super) async fn add_placement(
    db: &mut PgConnection,
    org: &str,
    user: &str,
    link: &str,
    class: Option<&str>,
) -> Result<(), sqlx::Error> {
    let (sql, args) = statement(&placement_query(org, user, link, class));
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
type Hook = (
    &'static str,
    &'static str,
    &'static str,
    &'static [&'static str],
);
pub fn catalogue_hooks() -> &'static [Hook] {
    static SQL: LazyLock<[String; 10]> = LazyLock::new(|| {
        [
            wire(copy_query("", "", "")),
            wire(category_query(None, "", "", "", false, "")),
            wire(category_query(Some(""), "", "", "", false, "")),
            wire(class_query("", "", None, false)),
            wire(class_query("", "", None, true)),
            wire(contact_query("", "", "", "")),
            wire(membership_query("", "")),
            wire(restore_query("")),
            wire(revoke_query("")),
            wire(placement_query("", "", "", None)),
        ]
    });
    static TEXT: LazyLock<[&str; 10]> = LazyLock::new(|| SQL.each_ref().map(String::as_str));
    static HOOKS: LazyLock<[Hook; 6]> = LazyLock::new(|| {
        [
            ("public.course_templates", "id", "all", &TEXT[0..1]),
            ("public.knowledge_categories", "id", "all", &TEXT[1..3]),
            ("private.course_classes", "id", "all", &TEXT[3..5]),
            ("public.organisation_contacts", "id", "all", &TEXT[5..6]),
            (
                "public.client_organisation_memberships",
                "organisation_id",
                "all",
                &TEXT[6..9],
            ),
            (
                "private.company_participant_memberships",
                "organisation_id",
                "all",
                &TEXT[9..10],
            ),
        ]
    });
    &*HOOKS
}
#[test]
fn signed_shapes_bind_all_data() {
    let hooks = catalogue_hooks();
    assert_eq!(wire(copy_query("src", "O'Brien", "dst")), hooks[0].3[0]);
    assert_eq!(
        wire(category_query(
            Some("key"),
            "slug",
            "name",
            "test",
            true,
            "wiki"
        )),
        hooks[1].3[1]
    );
    assert_eq!(
        wire(class_query("key", "name", Some("url"), true)),
        hooks[2].3[1]
    );
    assert_eq!(
        wire(placement_query("org", "user", "link", Some("class"))),
        hooks[5].3[0]
    );
}
