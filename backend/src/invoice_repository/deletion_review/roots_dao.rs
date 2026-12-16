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
    physical: &'static str,
}

macro_rules! entry {
    ($family:ident, $base:literal) => {
        entry!($family, $base, $base)
    };
    ($family:ident, $base:literal, $review:literal) => {
        Root {
            table: $base,
            family: Family::$family,
            visible: concat!("select 1 from ", $review, " where id=$1::text::uuid"),
            physical: concat!("select 1 from ", $base, " where id=$1::text::uuid"),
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
    Ok(sqlx::query(target.visible)
        .bind(id)
        .fetch_optional(db)
        .await?
        .is_some())
}

pub(super) async fn exists(db: &mut PgConnection, kind: &str, id: &str) -> Result<bool> {
    let target = lookup(kind).ok_or(DENIED)?;
    Ok(sqlx::query(target.physical)
        .bind(id)
        .fetch_optional(db)
        .await?
        .is_some())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn projections_never_hide_a_physical_target() {
        for kind in ["wiki_page", "forum_post", "forum_thread", "saved_job_view"] {
            let r = lookup(kind).unwrap();
            let projection = super::super::remaining::projection(r.table).unwrap();
            assert!(r.visible.contains(projection));
            assert!(r.physical.contains(r.table));
            assert!(!r.physical.contains(projection));
        }
        assert!(standard("account").is_err());
        assert_eq!(additional("payment"), Some("public.payment_records"));
        assert!(!super::super::removal::supports("payment"));
        assert!(table("public.jobs").is_err());
        assert!(table("unknown").is_err());
    }
}
