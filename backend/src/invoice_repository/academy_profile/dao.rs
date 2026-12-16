//! Permission-scoped profile target locks shared by Academy account operations.
use super::{DENIED, PgConnection, Result};
use crate::invoice_repository::builder::statement;
use sea_query::{LockType, Query};

pub(super) enum Gate {
    BrandingInstallation,
    BrandingActor,
    CustomerOrganisation,
    CustomerSubject,
    PersonalInstallation,
    PersonalAccount,
    PersonalActor,
    SupportInstallation,
    SupportProfile,
    SupportRevocation,
}
pub(super) async fn lock(db: &mut PgConnection, gate: Gate) -> Result<()> {
    let (table, column, lock) = match gate {
        Gate::BrandingInstallation => (
            "academy_brand_mutate_installation",
            "installation_id",
            Some(LockType::Share),
        ),
        Gate::BrandingActor => ("academy_brand_mutate_actor", "id", Some(LockType::Share)),
        Gate::CustomerOrganisation => (
            "academy_customer_mutate_organisation",
            "id",
            Some(LockType::Update),
        ),
        Gate::CustomerSubject => ("academy_customer_subject", "id", None),
        Gate::PersonalInstallation => (
            "academy_personal_write_installation",
            "installation_id",
            Some(LockType::Share),
        ),
        Gate::PersonalAccount => (
            "academy_personal_write_account",
            "id",
            Some(LockType::Update),
        ),
        Gate::PersonalActor => ("academy_personal_actor", "id", None),
        Gate::SupportInstallation => (
            "academy_support_lock_installation",
            "installation_id",
            Some(LockType::Share),
        ),
        Gate::SupportProfile => ("academy_support_lock_profile", "id", Some(LockType::Share)),
        Gate::SupportRevocation => (
            "academy_support_mutate_revoke",
            "id",
            Some(LockType::Update),
        ),
    };
    let mut query = Query::select();
    query.column(column).from(("private", table));
    if let Some(lock) = lock {
        query.lock(lock);
    }
    let (sql, args) = statement(&query);
    sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)?;
    Ok(())
}
