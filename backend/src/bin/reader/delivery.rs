use super::Projection;
// Delivery and evaluation routes support participants. Access to an
// assignment never implies that the teacher may read every session's link.
use crate::{commands::member, reader_scope::operational};
use sea_query::{Expr, ExprTrait, JoinType::InnerJoin, Query};
#[path = "delivery/scope.rs"]
mod scope;
#[path = "delivery/sessions.rs"]
mod sessions;

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("delivery_scope", scope::delivery_scope()),
    built_view!("delivery_runs", scope::delivery_runs()),
    built_view!("delivery_slots", sessions::delivery_slots()),
    built_view!("delivery_offers", sessions::delivery_offers()),
    built_view!("delivery_agreements", sessions::delivery_agreements()),
    built_view!("delivery_places", sessions::delivery_places()),
];

pub(super) fn commands(
    access: &mut super::commands::Commands<'_, impl std::io::Write>,
) -> std::io::Result<()> {
    let managed_run = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", "delivery_scope"), "s")
            .and_where(Expr::col(("s", "id")).equals(("training_course_delivery", "course_run_id")))
            .and_where(Expr::col(("s", "manager")))
            .take(),
    );
    let managed_slot = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", "delivery_scope"), "r")
            .join_as(
                InnerJoin,
                ("public", "course_sessions"),
                "s",
                Expr::col(("s", "course_run_id")).equals(("r", "id")),
            )
            .and_where(
                Expr::col(("s", "id")).equals(("training_session_delivery", "course_session_id")),
            )
            .and_where(Expr::col(("r", "manager")))
            .take(),
    );
    access.install_built(
        "write_delivery_",
        operational(),
        &[
            (
                "location",
                "id,organisation_id,revision,details,is_default,archived_at,updated_at",
                "private.training_venues",
                member("organisation_id", "work_clients", "id"),
                concat!(
                    "select,insert(organisation_id,details,is_default),",
                    "update(revision,details,is_default,archived_at,updated_at)",
                ),
            ),
            (
                "plan",
                "course_run_id,revision,defaults,overrides_enabled",
                "private.training_course_delivery",
                managed_run,
                concat!(
                    "select,insert(course_run_id,defaults,overrides_enabled),",
                    "update(revision,defaults,overrides_enabled)",
                ),
            ),
            (
                "override",
                "course_session_id,config",
                "private.training_session_delivery",
                managed_slot,
                "select,insert,update(config),delete",
            ),
        ],
    )
}

#[test]
fn listing_omits_full_addresses_and_instructor_access_matches_both_session_boundaries() {
    use sea_query::PostgresQueryBuilder;
    let places = sessions::delivery_places().to_string(PostgresQueryBuilder);
    assert!(!places.contains("street") && !places.contains("postcode"));
    for field in ["city", "country", "slot_city", "slot_country", "has_venue"] {
        assert!(places.contains(&format!(" AS \"{field}\"")));
    }
    let slots = sessions::delivery_slots().to_string(PostgresQueryBuilder);
    for boundary in ["starts_at", "ends_at"] {
        assert!(slots.contains(&format!(r#""a"."{boundary}" = "s"."{boundary}""#)));
    }
    assert!(slots.contains(r#""a"."released_at" IS NULL"#));
    assert!(slots.contains(r#""c"."status" = 'confirmed'"#));
}
