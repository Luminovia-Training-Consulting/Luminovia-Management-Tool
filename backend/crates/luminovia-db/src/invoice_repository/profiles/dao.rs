use super::{DENIED, PgConnection, ReadError, Result};
use crate::invoice_repository::{
    activity_dao::{business, business_write, revised_by, wire},
    builder::{auth_uid, statement, text, uuid},
};
use sea_query::{Expr, ExprTrait, LockType, OnConflict, Order, Query, WithQuery};
use sqlx::postgres::{PgQueryResult, PgRow};
use std::sync::LazyLock;
pub(super) async fn permissions(db: &mut PgConnection) -> Result<Vec<String>> {
    let (s, a) = statement(
        Query::select()
            .distinct()
            .expr_as(text("permission"), "permission")
            .from(("private", "reader_grants"))
            .order_by("permission", Order::Asc),
    );
    Ok(sqlx::query_scalar_with(s, a).fetch_all(db).await?)
}
pub(super) async fn account(db: &mut PgConnection) -> Result<PgRow> {
    let (s, a) = statement(
        Query::select()
            .columns(["display_name", "bio_de", "bio_en", "phone", "time_zone"])
            .expr_as(text("locale"), "locale")
            .from(("private", "profiles_write_account"))
            .and_where(Expr::col("id").eq(auth_uid()))
            .lock(LockType::Update),
    );
    sqlx::query_with(s, a)
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)
}
#[derive(Default)]
pub(super) struct Account<'a> {
    pub name: &'a str,
    pub de: Option<String>,
    pub en: Option<String>,
    pub phone: Option<String>,
    pub zone: String,
    pub locale: String,
}
fn account_query(p: Account<'_>) -> WithQuery {
    let q = Query::update()
        .table(("private", "profiles_write_account"))
        .value("display_name", p.name.to_owned())
        .value("bio_de", p.de)
        .value("bio_en", p.en)
        .value("phone", p.phone)
        .value("time_zone", p.zone)
        .value("locale", p.locale)
        .and_where(Expr::col("id").eq(auth_uid()))
        .take();
    revised_by(
        q,
        "profiles",
        "profiles_write_account",
        "id",
        Expr::Constant(1.into()),
    )
}
pub(super) async fn save(db: &mut PgConnection, p: Account<'_>) -> Result<PgQueryResult> {
    let (s, a) = statement(&account_query(p));
    Ok(sqlx::query_with(s, a).execute(db).await?)
}
#[derive(Default)]
pub(super) struct Details<'a> {
    pub country: &'a str,
    pub languages: Vec<String>,
    pub experience: String,
    pub labels: Vec<String>,
}
fn details_query(d: &Details<'_>, at: Option<String>) -> WithQuery {
    if let Some(at) = at {
        let q = Query::update()
            .table(("private", "profiles_write_details"))
            .value("country", d.country.to_owned())
            .value("languages", d.languages.clone())
            .value("teaching_experience", d.experience.clone())
            .value("labels", d.labels.clone())
            .value(
                "updated_at",
                Expr::val(at).cast_as("text").cast_as("timestamptz"),
            )
            .and_where(Expr::col("user_id").eq(auth_uid()))
            .take();
        revised_by(
            q,
            "profile_details",
            "profiles_write_details",
            "user_id",
            Expr::Constant(1.into()),
        )
    } else {
        let q = Query::insert()
            .into_table(("private", "profiles_write_details"))
            .columns([
                "user_id",
                "country",
                "languages",
                "teaching_experience",
                "labels",
            ])
            .values_panic([
                crate::invoice_repository::builder::auth_uid(),
                Expr::val(d.country.to_owned()),
                Expr::val(d.languages.clone()),
                Expr::val(d.experience.clone()),
                Expr::val(d.labels.clone()),
            ])
            .on_conflict(OnConflict::column("user_id").do_nothing().to_owned())
            .returning_col("user_id")
            .take();
        business_write(
            q,
            business("profile_details", "created", Expr::col(("c", "user_id"))),
            None,
        )
    }
}
pub(super) async fn details(db: &mut PgConnection, d: Details<'_>) -> Result<()> {
    let (s, a) = statement(&details_query(&d, None));
    if sqlx::query_with(s, a)
        .execute(&mut *db)
        .await?
        .rows_affected()
        == 0
    {
        let (s, a) = statement(&details_query(
            &d,
            Some(crate::invoice_repository::period::write_time()),
        ));
        sqlx::query_with(s, a)
            .fetch_optional(db)
            .await?
            .ok_or(ReadError::Conflict)?;
    }
    Ok(())
}
pub(super) async fn welcome(
    db: &mut PgConnection,
    step: String,
    status: String,
) -> Result<PgQueryResult> {
    let (s, a) = statement(
        Query::insert()
            .into_table(("private", "profiles_write_welcome"))
            .columns(["user_id", "step", "status", "version"])
            .values_panic([
                crate::invoice_repository::builder::auth_uid(),
                step.into(),
                status.into(),
                1.into(),
            ])
            .on_conflict(OnConflict::column("user_id").do_nothing().to_owned()),
    );
    Ok(sqlx::query_with(s, a).execute(db).await?)
}
pub(super) async fn directory(
    db: &mut PgConnection,
    user: Option<String>,
    after: Option<String>,
) -> Result<Vec<PgRow>> {
    let mut q = Query::select();
    let key = if let Some(user) = user {
        q.expr_as(text("user_id"), "user_id")
            .expr_as(text("topic_id"), "topic_id")
            .column("verified")
            .expr_as(text("valid_until"), "valid_until")
            .from_as(("private", "directory_skills"), "d")
            .and_where(Expr::col("user_id").eq(uuid(&user)));
        "topic_id"
    } else {
        q.expr_as(text("id"), "id")
            .columns([
                "label_de",
                "label_en",
                "kind",
                "aliases",
                "version",
                "description_de",
                "description_en",
            ])
            .expr_as(text("parent_id"), "parent_id")
            .expr_as(text("archived_at"), "archived_at")
            .from_as(("private", "directory_topics"), "d");
        "id"
    };
    if let Some(keyset) = after {
        q.and_where(Expr::col(key).gt(uuid(&keyset)));
    }
    let (s, a) = statement(q.order_by(("d", key), Order::Asc).limit(500));
    Ok(sqlx::query_with(s, a).fetch_all(db).await?)
}
pub(super) async fn managed_target(db: &mut PgConnection, user_id: &str) -> Result<Option<PgRow>> {
    let (s, a) = statement(
        Query::select()
            .expr_as(text("id"), "id")
            .columns([
                "display_name",
                "bio_de",
                "bio_en",
                "phone",
                "time_zone",
                "country",
                "teaching_experience",
                "languages",
                "labels",
            ])
            .expr_as(text("locale"), "locale")
            .from(("private", "profiles_managed_target"))
            .and_where(Expr::col("id").eq(uuid(user_id))),
    );
    Ok(sqlx::query_with(s, a).fetch_optional(db).await?)
}
#[derive(Default)]
pub(super) struct ManagedAccount<'a> {
    pub display_name: &'a str,
    pub bio_de: Option<String>,
    pub bio_en: Option<String>,
    pub phone: Option<String>,
    pub time_zone: &'a str,
    pub locale: &'a str,
}
fn managed_account_query(user_id: &str, p: &ManagedAccount<'_>) -> WithQuery {
    let q = Query::update()
        .table(("private", "profiles_managed_account"))
        .value("display_name", p.display_name.to_owned())
        .value("bio_de", p.bio_de.clone())
        .value("bio_en", p.bio_en.clone())
        .value("phone", p.phone.clone())
        .value("time_zone", p.time_zone.to_owned())
        .value("locale", p.locale.to_owned())
        .and_where(Expr::col("id").eq(uuid(user_id)))
        .take();
    revised_by(
        q,
        "profiles",
        "profiles_managed_account",
        "id",
        Expr::Constant(1.into()),
    )
}
pub(super) async fn save_managed_account(
    db: &mut PgConnection,
    user_id: &str,
    p: ManagedAccount<'_>,
) -> Result<()> {
    let (s, a) = statement(&managed_account_query(user_id, &p));
    sqlx::query_with(s, a)
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)?;
    Ok(())
}
pub(super) async fn certificates(db: &mut PgConnection) -> Result<Vec<PgRow>> {
    let (s, a) = statement(
        Query::select()
            .expr_as(text("id"), "id")
            .expr_as(text("current_version_id"), "current_version_id")
            .column("original_name")
            .column("status")
            .from(("private", "profiles_certificates"))
            .order_by("created_at", Order::Desc)
            .order_by("id", Order::Desc)
            .limit(50),
    );
    Ok(sqlx::query_with(s, a).fetch_all(db).await?)
}
pub(super) async fn upsert_managed_details(
    db: &mut PgConnection,
    user_id: &str,
    d: Details<'_>,
) -> Result<PgQueryResult> {
    let at = crate::invoice_repository::period::write_time();
    let (s, a) = statement(
        Query::insert()
            .into_table(("private", "profiles_managed_details"))
            .columns([
                "user_id",
                "country",
                "languages",
                "teaching_experience",
                "labels",
            ])
            .values_panic([
                uuid(user_id),
                Expr::val(d.country.to_owned()),
                Expr::val(d.languages),
                Expr::val(d.experience),
                Expr::val(d.labels),
            ])
            .on_conflict(
                OnConflict::column("user_id")
                    .update_columns(["country", "languages", "teaching_experience", "labels"])
                    .value(
                        "updated_at",
                        Expr::val(at).cast_as("text").cast_as("timestamptz"),
                    )
                    .to_owned(),
            ),
    );
    Ok(sqlx::query_with(s, a).execute(db).await?)
}
pub(super) async fn insert_managed_audit(
    db: &mut PgConnection,
    user_id: &str,
    details_json: &str,
) -> Result<PgQueryResult> {
    let (s, a) = statement(
        Query::insert()
            .into_table(("private", "profiles_managed_audit"))
            .columns(["actor_id", "action", "resource_id", "details"])
            .values_panic([
                crate::invoice_repository::builder::auth_uid(),
                Expr::val("account.profile_details_updated"),
                uuid(user_id),
                Expr::val(details_json.to_owned())
                    .cast_as("text")
                    .cast_as("jsonb"),
            ]),
    );
    Ok(sqlx::query_with(s, a).execute(db).await?)
}
type Hook = (
    &'static str,
    &'static str,
    &'static str,
    &'static [&'static str],
);
pub fn account_hooks() -> &'static [Hook] {
    static SQL: LazyLock<[String; 4]> = LazyLock::new(|| {
        [
            account_query(Account::default()),
            managed_account_query("", &ManagedAccount::default()),
            details_query(&Details::default(), None),
            details_query(&Details::default(), Some(String::new())),
        ]
        .map(wire)
    });
    static LIST: LazyLock<[&str; 4]> = LazyLock::new(|| [&SQL[0], &SQL[1], &SQL[2], &SQL[3]]);
    static HOOKS: LazyLock<[Hook; 2]> = LazyLock::new(|| {
        [
            ("public.profiles", "id", "all", &LIST[..2]),
            ("public.profile_details", "user_id", "all", &LIST[2..]),
        ]
    });
    &*HOOKS
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn profile_signatures_ignore_values_and_absent_fields() {
        let p = Account {
            name: "D'Angelo",
            phone: Some("555".to_owned()),
            ..Account::default()
        };
        assert_eq!(wire(account_query(p)), account_hooks()[0].3[0]);
        let managed = ManagedAccount {
            display_name: "D'Angelo",
            phone: Some("555".to_owned()),
            ..ManagedAccount::default()
        };
        assert_eq!(
            wire(managed_account_query(
                "11111111-1111-4111-8111-111111111111",
                &managed
            )),
            account_hooks()[0].3[1]
        );
        let details = Details {
            languages: vec!["fr".into(), "de".into()],
            ..Details::default()
        };
        assert_eq!(wire(details_query(&details, None)), account_hooks()[1].3[0]);
        assert_eq!(
            wire(details_query(&details, Some("now".into()))),
            account_hooks()[1].3[1]
        );
    }
}
