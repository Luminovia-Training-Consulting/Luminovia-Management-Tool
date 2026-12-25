//! Shared signed catalogue writes. The installer and runtime must generate
//! byte-identical statement shapes for each business event.
use crate::invoice_repository::builder::SelectFromChecked as _;
use crate::invoice_repository::{
    activity_dao::{business, business_write, revised_by, wire},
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
fn revision(write: UpdateStatement, table: &'static str, view: &'static str) -> WithQuery {
    revised(write, table, view, text("id"))
}
fn revised(
    write: UpdateStatement,
    table: &'static str,
    view: &'static str,
    projection: Expr,
) -> WithQuery {
    revised_by(write, table, view, "id", projection)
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
fn class_query(key: &str, name: &str, url: Option<&str>) -> WithQuery {
    revision(
        Query::update()
            .table(("private", "class_write_classes"))
            .value("name", value(name))
            .value("meeting_url", optional(url))
            .and_where(Expr::col("id").eq(uuid(key)))
            .take(),
        "course_classes",
        "class_write_classes",
    )
}
pub(super) async fn edit_class(
    db: &mut PgConnection,
    key: &str,
    name: &str,
    url: Option<&str>,
) -> Result<bool, sqlx::Error> {
    let (sql, args) = statement(&class_query(key, name, url));
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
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
                crate::invoice_repository::builder::auth_uid(),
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
fn account_name_query(name: &str) -> WithQuery {
    revised(
        Query::update()
            .table(("private", "account_write_name"))
            .value("display_name", value(name))
            .and_where(Expr::col("id").eq(crate::invoice_repository::builder::auth_uid()))
            .take(),
        "profiles",
        "account_write_name",
        Expr::col("display_name"),
    )
}
pub(super) async fn account_name(
    db: &mut PgConnection,
    name: &str,
) -> Result<Option<String>, sqlx::Error> {
    let (sql, args) = statement(&account_name_query(name));
    sqlx::query_scalar_with(sql, args).fetch_optional(db).await
}
fn deselect_query(user: &str, topic: &str, prior: i32, next: i32) -> WithQuery {
    // The locked state always advances by one. A stale version returns no
    // changed row, so no event can be emitted for a lost update.
    let write = Query::update()
        .table(("private", "deselect_state"))
        .value("version", next)
        .value("evidence_id", Expr::Keyword(Keyword::Null))
        .and_where(Expr::col("user_id").eq(uuid(user)))
        .and_where(Expr::col("topic_id").eq(uuid(topic)))
        .and_where(Expr::col("version").eq(prior))
        .returning(Query::returning().columns(["user_id", "version"]))
        .take();
    business_write(
        write,
        business(
            "qualification_states",
            "updated",
            Expr::col(("c", "user_id")),
        ),
        Some(Query::select().column("version").take()),
    )
}
pub(super) async fn withdraw_proof(
    db: &mut PgConnection,
    user: &str,
    topic: &str,
    prior: i32,
    next: i32,
) -> Result<(), sqlx::Error> {
    let (sql, args) = statement(&deselect_query(user, topic, prior, next));
    sqlx::query_with(sql, args).fetch_one(db).await?;
    Ok(())
}
fn placement_class(org: &str, label: &str) -> WithQuery {
    return_id(
        Query::insert()
            .into_table(("private", "placement_write_classes"))
            .columns(["organisation_id", "name"])
            .values_panic([uuid(org), value(label)])
            .returning_col("id")
            .take(),
        "course_classes",
    )
}
pub(super) async fn insert_class(
    db: &mut PgConnection,
    org: &str,
    label: &str,
) -> Result<String, sqlx::Error> {
    let (sql, args) = statement(&placement_class(org, label));
    sqlx::query_scalar_with(sql, args).fetch_one(db).await
}
fn add_assignment(course: &str, org: &str, target: Option<&str>, version: i32) -> WithQuery {
    create(
        Query::insert()
            .into_table(("private", "placement_write_assignment"))
            .columns(["course_id", "organisation_id", "class_id", "version"])
            .values_panic([
                uuid(course),
                uuid(org),
                class_id(target),
                Expr::val(version),
            ])
            .returning_col("course_id")
            .take(),
        "course_class_assignments",
        "course_id",
    )
}
fn update_assignment(course: &str, target: Option<&str>, version: i32, next: i32) -> WithQuery {
    // A checked version increment changes every matched row. No snapshot
    // comparison or extra join is needed to emit exactly one event.
    business_write(
        Query::update()
            .table(("private", "placement_write_assignment"))
            .value("class_id", class_id(target))
            .value("version", next)
            .and_where(Expr::col("course_id").eq(uuid(course)))
            .and_where(Expr::col("version").eq(version))
            .returning_col("course_id")
            .take(),
        business(
            "course_class_assignments",
            "updated",
            Expr::col(("c", "course_id")),
        ),
        None,
    )
}
pub(super) async fn assign(
    db: &mut PgConnection,
    course: &str,
    org: &str,
    target: Option<&str>,
    prior: i32,
    next: i32,
) -> Result<bool, sqlx::Error> {
    let (sql, args) = statement(&update_assignment(course, target, prior, next));
    if sqlx::query_with(sql, args)
        .execute(&mut *db)
        .await?
        .rows_affected()
        == 1
    {
        return Ok(true);
    }
    if prior != 0 {
        return Ok(false);
    }
    let (sql, args) = statement(&add_assignment(course, org, target, next));
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected()
        == 1)
}
fn add_notes(key: &str, notes: &str) -> WithQuery {
    create(
        Query::insert()
            .into_table(("private", "catalogue_org_notes"))
            .columns(["organisation_id", "private_notes"])
            .values_panic([uuid(key), value(notes)])
            .returning_col("organisation_id")
            .take(),
        "organisation_private_details",
        "organisation_id",
    )
}
fn edit_notes(notes: &str) -> WithQuery {
    revised_by(
        Query::update()
            .table(("private", "catalogue_org_notes"))
            .value("private_notes", value(notes))
            .take(),
        "organisation_private_details",
        "catalogue_org_notes",
        "organisation_id",
        Expr::val(1),
    )
}
pub(super) async fn save_notes(
    db: &mut PgConnection,
    key: &str,
    notes: &str,
) -> Result<(), sqlx::Error> {
    let (sql, args) = statement(&edit_notes(notes));
    if sqlx::query_with(sql, args)
        .execute(&mut *db)
        .await?
        .rows_affected()
        == 0
    {
        let (sql, args) = statement(&add_notes(key, notes));
        sqlx::query_with(sql, args).execute(db).await?;
    }
    Ok(())
}

fn activate_query(user: &str, active: bool) -> WithQuery {
    revision(
        Query::update()
            .table(("private", "activation_profile"))
            .value("active", active)
            .and_where(Expr::col("id").eq(uuid(user)))
            .take(),
        "profiles",
        "activation_profile",
    )
}
pub(super) async fn activate(
    db: &mut PgConnection,
    user: &str,
    active: bool,
) -> Result<bool, sqlx::Error> {
    let (sql, args) = statement(&activate_query(user, active));
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}
fn language_query(locale: &str) -> WithQuery {
    revision(
        Query::update()
            .table(("private", "settings_profile"))
            .value("locale", value(locale))
            .and_where(Expr::col("id").eq(crate::invoice_repository::builder::auth_uid()))
            .take(),
        "profiles",
        "settings_profile",
    )
}
pub(super) async fn language(db: &mut PgConnection, locale: &str) -> Result<(), sqlx::Error> {
    let (sql, args) = statement(&language_query(locale));
    sqlx::query_with(sql, args).fetch_one(db).await?;
    Ok(())
}
fn placement_update(version: i32, class: Option<&str>, link: Option<&str>) -> WithQuery {
    let mut q = Query::update();
    q.table(("private", "grant_place_membership"))
        .value("version", version)
        .value("class_id", class_id(class));
    if let Some(link) = link {
        q.value("invited_by", crate::invoice_repository::builder::auth_uid())
            .value("status", Expr::Constant("pending".into()))
            .value("invitation_id", Expr::null())
            .value("joined_at", Expr::null())
            .value("removed_at", Expr::null())
            .value("link_request_id", uuid(link));
    }
    // Every matched row receives a new checked version under the membership lock.
    q.returning_col("organisation_id");
    business_write(
        q,
        business(
            "company_participant_memberships",
            "updated",
            Expr::col(("c", "organisation_id")),
        ),
        None,
    )
}
pub(super) async fn update_placement(
    db: &mut PgConnection,
    version: i32,
    class: Option<&str>,
    link: Option<&str>,
) -> Result<bool, sqlx::Error> {
    let (sql, args) = statement(&placement_update(version, class, link));
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected()
        == 1)
}
fn publish_query(job: &str, percent: Option<String>, encoded: String, key: &str) -> WithQuery {
    let q = Query::update()
        .table(("private", "request_write_publication"))
        .value("status", Expr::Constant("published".into()))
        .value("job_id", uuid(job))
        .value(
            "published_platform_percent",
            Expr::val(percent).cast_as("text").cast_as("numeric"),
        )
        .value(
            "publication_options",
            Expr::val(encoded).cast_as("text").cast_as("jsonb"),
        )
        .and_where(Expr::col("id").eq(uuid(key)))
        .and_where(Expr::col("status").eq(Expr::Constant("submitted".into())))
        .and_where(Expr::col("job_id").is_null())
        .returning_col("id")
        .take();
    business_write(
        q,
        business("client_course_requests", "updated", Expr::col(("c", "id"))),
        None,
    )
}
pub(super) async fn publish(
    db: &mut PgConnection,
    job: &str,
    percent: Option<String>,
    encoded: String,
    key: &str,
) -> Result<bool, sqlx::Error> {
    let (sql, args) = statement(&publish_query(job, percent, encoded, key));
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected()
        == 1)
}
pub fn request_publication_signature() -> &'static str {
    catalogue_hooks()[12].3[0]
}
fn save_contact_query(
    key: Option<&str>,
    company: &str,
    fields: [&str; 5],
    date: Option<String>,
) -> WithQuery {
    let [name, position, email, phone, notes] = fields.map(value);
    let at = Expr::val(date).cast_as("text").cast_as("timestamptz");
    let view = ("private", "catalogue_org_contacts");
    if let Some(id) = key {
        revision(
            Query::update()
                .table(view)
                .value("name", name)
                .value("position", position)
                .value("email", email)
                .value("phone", phone)
                .value("notes", notes)
                .value("archived_at", at)
                .and_where(Expr::col("id").eq(uuid(id)))
                .take(),
            "organisation_contacts",
            "catalogue_org_contacts",
        )
    } else {
        return_id(
            Query::insert()
                .into_table(view)
                .columns([
                    "organisation_id",
                    "name",
                    "position",
                    "email",
                    "phone",
                    "notes",
                    "archived_at",
                ])
                .values_panic([uuid(company), name, position, email, phone, notes, at])
                .returning_col("id")
                .take(),
            "organisation_contacts",
        )
    }
}
pub(super) async fn save_contact(
    db: &mut PgConnection,
    key: Option<&str>,
    company: &str,
    fields: [&str; 5],
    date: Option<String>,
) -> Result<Option<String>, sqlx::Error> {
    let (sql, args) = statement(&save_contact_query(key, company, fields, date));
    sqlx::query_scalar_with(sql, args).fetch_optional(db).await
}

type Hook = (
    &'static str,
    &'static str,
    &'static str,
    &'static [&'static str],
);
pub fn catalogue_hooks() -> &'static [Hook] {
    static SQL: LazyLock<[String; 23]> = LazyLock::new(|| {
        [
            wire(category_query(None, "", "", "", false, "")),
            wire(category_query(Some(""), "", "", "", false, "")),
            wire(class_query("", "", None)),
            wire(contact_query("", "", "", "")),
            wire(membership_query("", "")),
            wire(restore_query("")),
            wire(revoke_query("")),
            wire(placement_query("", "", "", None)),
            wire(account_name_query("")),
            wire(deselect_query("", "", 0, 1)),
            wire(placement_class("", "")),
            wire(add_assignment("", "", None, 1)),
            wire(update_assignment("", None, 1, 2)),
            wire(add_notes("", "")),
            wire(edit_notes("")),
            wire(activate_query("", false)),
            wire(language_query("")),
            wire(placement_update(1, None, None)),
            wire(placement_update(1, None, Some(""))),
            wire(publish_query("", None, String::new(), "")),
            wire(save_contact_query(None, "", [""; 5], None)),
            wire(save_contact_query(Some(""), "", [""; 5], None)),
            wire(role_query("", vec![])),
        ]
    });
    static TEXT: LazyLock<[&str; 23]> = LazyLock::new(|| SQL.each_ref().map(String::as_str));
    static HOOKS: LazyLock<[Hook; 15]> = LazyLock::new(|| {
        [
            ("public.knowledge_categories", "id", "all", &TEXT[0..2]),
            ("private.course_classes", "id", "all", &TEXT[2..3]),
            ("public.organisation_contacts", "id", "all", &TEXT[3..4]),
            (
                "public.client_organisation_memberships",
                "organisation_id",
                "all",
                &TEXT[4..7],
            ),
            (
                "private.company_participant_memberships",
                "organisation_id",
                "all",
                &TEXT[7..8],
            ),
            ("public.profiles", "id", "all", &TEXT[8..9]),
            (
                "private.qualification_states",
                "user_id",
                "all",
                &TEXT[9..10],
            ),
            ("private.course_classes", "id", "all", &TEXT[10..11]),
            (
                "private.course_class_assignments",
                "course_id",
                "all",
                &TEXT[11..13],
            ),
            (
                "public.organisation_private_details",
                "organisation_id",
                "all",
                &TEXT[13..15],
            ),
            ("public.profiles", "id", "all", &TEXT[15..17]),
            (
                "private.company_participant_memberships",
                "organisation_id",
                "all",
                &TEXT[17..19],
            ),
            ("private.client_course_requests", "id", "all", &TEXT[19..20]),
            ("public.organisation_contacts", "id", "all", &TEXT[20..22]),
            ("public.user_roles", "user_id", "all", &TEXT[22..]),
        ]
    });
    &*HOOKS
}
#[test]
fn signed_shapes_bind_all_data() {
    let hooks = catalogue_hooks();
    assert_eq!(
        wire(publish_query("job", Some("10".into()), "{}".into(), "key")),
        request_publication_signature()
    );
    assert_eq!(
        wire(placement_update(2, Some("course"), Some("link"))),
        hooks[11].3[1]
    );
    assert_eq!(
        wire(save_contact_query(
            Some("id"),
            "company",
            ["name"; 5],
            Some("date".into())
        )),
        hooks[13].3[1]
    );
    assert_eq!(wire(placement_class("org", "label")), hooks[7].3[0]);
    assert_eq!(
        wire(add_assignment("course", "org", Some("class"), 1)),
        hooks[8].3[0]
    );
    assert_eq!(
        wire(update_assignment("course", Some("class"), 6, 7)),
        hooks[8].3[1]
    );
    assert_eq!(wire(edit_notes("private")), hooks[9].3[1]);
    assert_eq!(wire(account_name_query("Müller")), hooks[5].3[0]);
    assert_eq!(wire(deselect_query("user", "topic", 18, 19)), hooks[6].3[0]);
    assert_eq!(
        wire(category_query(
            Some("key"),
            "slug",
            "name",
            "test",
            true,
            "wiki"
        )),
        hooks[0].3[1]
    );
    assert_eq!(wire(class_query("key", "name", Some("url"))), hooks[1].3[0]);
    assert_eq!(
        wire(placement_query("org", "user", "link", Some("class"))),
        hooks[4].3[0]
    );
}

fn import_query(key: &str, hash: Vec<u8>) -> WithQuery {
    let insert = Query::insert()
        .into_table(("private", "table_input_receipts"))
        .columns(["actor_id", "row_key", "fingerprint"])
        .values_panic([
            crate::invoice_repository::builder::auth_uid(),
            uuid(key),
            Expr::val(hash),
        ])
        .returning_col("row_key")
        .take();
    crate::invoice_repository::activity_dao::state_write_for(
        insert,
        "import.row_applied",
        Expr::col("row_key"),
        None,
    )
}
pub(super) async fn import_receipt(
    db: &mut PgConnection,
    key: &str,
    hash: Vec<u8>,
) -> Result<(), sqlx::Error> {
    let (sql, args) = statement(&import_query(key, hash));
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
pub fn import_receipt_signatures() -> &'static [&'static str] {
    static SQL: LazyLock<String> = LazyLock::new(|| wire(import_query("", vec![])));
    static TEXT: LazyLock<[&str; 1]> = LazyLock::new(|| [&SQL]);
    &*TEXT
}
fn role_query(user: &str, roles: Vec<String>) -> WithQuery {
    use sea_query::{CommonTableExpression, OnConflict, UnionType, extension::postgres::PgFunc};
    let view = ("private", "grant_edit_roles");
    let role_values = Expr::val(roles).cast_as("text[]");
    let remove = Query::delete()
        .from_table(view)
        .and_where(Expr::col("user_id").eq(uuid(user)))
        .and_where(Expr::col("role").eq(PgFunc::any(role_values.clone())).not())
        .returning_col("user_id")
        .take();
    let add = Query::insert()
        .into_table(view)
        .columns(["user_id", "role"])
        .select_from_checked(
            Query::select()
                .expr(uuid(user))
                .expr(Func::cust("unnest").arg(role_values))
                .take(),
        )
        .on_conflict(OnConflict::new().do_nothing().to_owned())
        .returning_col("user_id")
        .take();
    let events = |source: &'static str, action: &'static str| {
        Query::select()
            .expr(crate::invoice_repository::builder::auth_uid())
            .expr(Expr::Constant(action.into()))
            .column("user_id")
            .expr(Expr::Constant("user_roles".into()))
            .from(source)
            .take()
    };
    let rows = events("removed", "activity.user_roles.deleted")
        .union(
            UnionType::All,
            events("added", "activity.user_roles.created"),
        )
        .take();
    let log = Query::insert()
        .into_table(("private", "command_business_activity"))
        .columns(["actor_id", "action", "resource_id", "resource_kind"])
        .select_from_checked(rows)
        .take();
    let mut query = WithQuery::new();
    let mut removed = CommonTableExpression::new();
    removed.table_name("removed").query(remove);
    let mut added = CommonTableExpression::new();
    added.table_name("added").query(add);
    let mut recorded = CommonTableExpression::new();
    recorded.table_name("recorded").query(log);
    query.cte(removed).cte(added).cte(recorded).query(
        Query::select()
            .expr(Expr::Constant(1.into()))
            .from("added")
            .take(),
    );
    query
}
pub fn role_signature() -> &'static str {
    static SQL: LazyLock<String> = LazyLock::new(|| wire(role_query("", vec![])));
    &SQL
}
pub(super) async fn replace_roles(
    db: &mut PgConnection,
    user: &str,
    roles: Vec<String>,
) -> Result<(), sqlx::Error> {
    let (sql, args) = statement(&role_query(user, roles));
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
#[test]
fn signed_receipt_and_role_changes_do_not_interpolate_values() {
    assert_eq!(
        wire(import_query("key", vec![2; 32])),
        import_receipt_signatures()[0]
    );
    let sql = wire(role_query("account", vec!["lecturer".into()]));
    assert_eq!(sql, role_signature());
    assert_eq!(sql, catalogue_hooks().last().unwrap().3[0]);
    assert!(sql.contains("UNION ALL") && sql.contains("DO NOTHING"));
    assert!(!sql.contains("lecturer"));
}
