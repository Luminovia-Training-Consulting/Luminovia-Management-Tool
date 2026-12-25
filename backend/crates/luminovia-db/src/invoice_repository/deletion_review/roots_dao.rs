//! Closed registry of deletion roots. Review may use a restricted projection,
//! but the postcondition must check the base table for a replacement row.
use super::{DENIED, PgConnection, Result};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Family {
    Standard,
    Additional,
    Special,
}

struct Root {
    table: &'static str,
    family: Family,
    visible: &'static str,
}

macro_rules! entry {
    ($family:ident, $base:literal) => {
        entry!($family, $base, $base)
    };
    ($family:ident, $base:literal, $review:literal) => {
        Root {
            table: $base,
            family: Family::$family,
            visible: $review,
        }
    };
}

fn lookup(kind: &str) -> Option<Root> {
    Some(match kind {
        "course_run" => entry!(Standard, "public.course_runs"),
        "job" => entry!(Standard, "public.jobs"),
        "personal_event" => entry!(Standard, "public.personal_events"),
        "availability" => entry!(Standard, "public.lecturer_availability"),
        "global_event" => entry!(Standard, "public.global_events"),
        "topic" => entry!(Standard, "public.topics"),
        "announcement" => entry!(Standard, "private.portal_announcements"),
        "organisation" => entry!(Standard, "public.organisations"),
        "organisation_contact" => entry!(Standard, "public.organisation_contacts"),
        "course_template" => entry!(Standard, "public.course_templates"),
        "assignment" => entry!(Additional, "public.job_claims"),
        "course_session" => entry!(Additional, "public.course_sessions"),
        "wiki_page" => entry!(
            Additional,
            "public.wiki_pages",
            "private.deletion_keys_wiki_pages"
        ),
        "forum_thread" => entry!(
            Additional,
            "public.forum_threads",
            "private.deletion_keys_forum_threads"
        ),
        "forum_post" => entry!(
            Additional,
            "public.forum_posts",
            "private.deletion_keys_forum_posts"
        ),
        "chat_room" => entry!(Additional, "public.chat_rooms"),
        "message" => entry!(Additional, "public.messages"),
        "resource_comment" => entry!(Additional, "private.resource_comments"),
        "course_review" => entry!(Additional, "public.course_reviews"),
        "contract" => entry!(Additional, "public.contracts"),
        "invoice" => entry!(Additional, "public.invoices"),
        "payment" => entry!(Additional, "public.payment_records"),
        "building_block" => entry!(Additional, "public.building_blocks"),
        "saved_job_view" => entry!(
            Additional,
            "private.saved_job_views",
            "private.deletion_keys_saved_job_views"
        ),
        "account" => entry!(Special, "public.profiles"),
        "document" => entry!(Special, "public.documents"),
        _ => return None,
    })
}

pub(super) fn standard(kind: &str) -> Result<&'static str> {
    lookup(kind)
        .filter(|r| r.family == Family::Standard)
        .map(|r| r.table)
        .ok_or(DENIED)
}
pub(super) fn additional(kind: &str) -> Option<&'static str> {
    lookup(kind)
        .filter(|r| r.family == Family::Additional)
        .map(|r| r.table)
}
pub(super) fn table(kind: &str) -> Result<&'static str> {
    lookup(kind).map(|r| r.table).ok_or(DENIED)
}

pub(super) async fn visible(db: &mut PgConnection, kind: &str, id: &str) -> Result<bool> {
    let target = lookup(kind)
        .filter(|r| r.family == Family::Additional)
        .ok_or(DENIED)?;
    present(db, target.visible, id).await
}

pub(super) async fn exists(db: &mut PgConnection, kind: &str, id: &str) -> Result<bool> {
    present(db, table(kind)?, id).await
}

async fn present(db: &mut PgConnection, relation: &'static str, id: &str) -> Result<bool> {
    let relation = relation.split_once('.').ok_or(DENIED)?;
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .from(relation)
            .and_where(Expr::col("id").eq(uuid(id))),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}

use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Func, JoinType, Query};
pub(super) async fn contract_owner(db: &mut PgConnection, id: &str) -> Result<Option<bool>> {
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::col("user_id").eq(crate::invoice_repository::builder::auth_uid()))
            .from(("public", "contracts"))
            .and_where(Expr::col("id").eq(uuid(id))),
    );
    let row: Option<Option<bool>> = sqlx::query_scalar_with(sql, args)
        .fetch_optional(db)
        .await?;
    Ok(row.map(|owned| owned.unwrap_or(false)))
}
pub(super) async fn finance_visible(db: &mut PgConnection, kind: &str, id: &str) -> Result<bool> {
    let mut q = Query::select();
    q.column(("t", "id"));
    match kind {
        "invoice" => q.from_as(("public", "invoices"), "t"),
        "payment" => q.from_as(("public", "payment_records"), "t").inner_join(
            ("public", "invoices"),
            Expr::col(("invoices", "id")).equals(("t", "invoice_id")),
        ),
        _ => return Err(DENIED),
    };
    let (sql, args) = statement(q.and_where(Expr::col(("t", "id")).eq(uuid(id))));
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}
pub(super) async fn can_replay_room(
    db: &mut PgConnection,
    include_management: bool,
) -> Result<bool> {
    let mut roles = vec!["owner", "admin", "lecturer", "senior_lecturer"];
    if include_management {
        roles.push("management");
    }
    let (sql, args) = statement(
        Query::select()
            .column("user_id")
            .from(("public", "user_roles"))
            .and_where(Expr::col("user_id").eq(crate::invoice_repository::builder::auth_uid()))
            .and_where(text("role").is_in(roles)),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}
pub(super) enum Label {
    Company,
    Contact,
    Template,
}
pub(super) async fn label(
    db: &mut PgConnection,
    kind: Label,
    id: &str,
) -> Result<Option<Option<String>>> {
    let (relation, column) = match kind {
        Label::Company => ("organisations", "name"),
        Label::Contact => ("organisation_contacts", "name"),
        Label::Template => ("course_templates", "title"),
    };
    let (sql, args) = statement(
        Query::select()
            .column(column)
            .from(("public", relation))
            .and_where(Expr::col("id").eq(uuid(id))),
    );
    Ok(sqlx::query_scalar_with(sql, args)
        .fetch_optional(db)
        .await?)
}

pub(super) async fn template_company(db: &mut PgConnection, id: &str) -> Result<Option<String>> {
    let used = Query::select()
        .column("template_id")
        .from(("public", "course_runs"))
        .and_where(Expr::col("template_id").equals(("t", "id")))
        .take();
    let active = Query::select()
        .column("id")
        .from(("public", "profiles"))
        .and_where(Expr::col("id").eq(crate::invoice_repository::builder::auth_uid()))
        .and_where(Expr::col("active"))
        .take();
    let (sql, args) = statement(
        Query::select()
            .expr(text("owner_organisation_id"))
            .from_as(("public", "course_templates"), "t")
            .and_where(Expr::col(("t", "id")).eq(uuid(id)))
            .and_where(Expr::col("building_block_id").is_null())
            .and_where(Expr::col("building_block_source_id").is_null())
            .and_where(Expr::exists(used).not())
            .and_where(Expr::exists(active))
            .and_where(Expr::exists(super::confirm_dao::internal())),
    );
    Ok(sqlx::query_scalar_with(sql, args)
        .fetch_optional(db)
        .await?
        .flatten())
}

pub(super) async fn contact_org(db: &mut PgConnection, id: &str) -> Result<Option<String>> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("organisation_id"))
            .from(("public", "organisation_contacts"))
            .and_where(Expr::col("id").eq(uuid(id))),
    );
    Ok(sqlx::query_scalar_with(sql, args)
        .fetch_optional(db)
        .await?)
}

pub(super) async fn replacements(db: &mut PgConnection, id: &str) -> Result<Vec<(String, String)>> {
    let contacts = ("public", "organisation_contacts");
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::col(("c", "id")).cast_as("text"))
            .column(("c", "name"))
            .from_as(contacts, "c")
            .join_as(
                JoinType::InnerJoin,
                contacts,
                "source",
                Expr::col(("source", "organisation_id")).equals(("c", "organisation_id")),
            )
            .and_where(Expr::col(("source", "id")).eq(uuid(id)))
            .and_where(Expr::col(("c", "id")).ne(Expr::col(("source", "id"))))
            .and_where(Expr::col(("c", "archived_at")).is_null())
            .order_by_expr(
                Func::lower(Expr::col(("c", "name"))).into(),
                sea_query::Order::Asc,
            )
            .order_by(("c", "id"), sea_query::Order::Asc)
            .limit(101),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_all(db).await?)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn projections_never_hide_a_physical_target() {
        for kind in ["wiki_page", "forum_post", "forum_thread", "saved_job_view"] {
            let r = lookup(kind).unwrap();
            let projection = super::super::remaining::projection(r.table).unwrap();
            assert_eq!(r.visible, projection);
            assert_eq!(table(kind).unwrap(), r.table);
            assert_ne!(r.table, projection);
        }
        assert!(standard("account").is_err());
        assert_eq!(additional("payment"), Some("public.payment_records"));
        assert!(!super::super::removal::supports("payment"));
        assert!(table("public.jobs").is_err());
        assert!(table("unknown").is_err());
    }
}
