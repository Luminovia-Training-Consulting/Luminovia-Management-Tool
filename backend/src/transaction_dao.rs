//! PostgreSQL transaction operations not represented by SeaQuery.
//! Each operation fixes the lock mode, relation order and wait policy.
//! Never accept SQL, table names or modes from callers.
use sqlx::PgConnection;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Operation {
    CourseAlerts,
    AuthEvents,
    Maintenance,
    Publication,
    AcademyInstallation,
    AcademyUsers,
    Taxonomy,
    Oversight,
    CheckConstraints,
}

impl Operation {
    fn statement(self) -> &'static str {
        match self {
            Self::CourseAlerts => "lock table portal_alerts.legacy in share mode nowait",
            Self::AuthEvents => {
                "lock table portal_auth_events.source_lock in share update exclusive mode nowait"
            }
            Self::Maintenance => "lock table maintenance.legacy in share mode nowait",
            Self::Publication => "lock table portal_publication.legacy in share mode nowait",
            Self::AcademyInstallation => {
                "lock table auth.users,public.profiles,public.organisations,public.course_runs,public.jobs,public.contracts,public.invoices,public.documents,public.messages in share row exclusive mode"
            }
            Self::AcademyUsers => {
                "lock table auth.users,public.profiles,public.user_roles in share row exclusive mode"
            }
            Self::Taxonomy => "lock table private.taxonomy_change_lock in share row exclusive mode",
            Self::Oversight => {
                "lock table private.oversight_write_activity in share row exclusive mode"
            }
            Self::CheckConstraints => "set constraints all immediate",
        }
    }

    /// The caller holds the transaction across the protected read/write.
    pub async fn apply(self, db: &mut PgConnection) -> Result<(), sqlx::Error> {
        sqlx::query(self.statement()).execute(db).await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::Operation::*;

    #[test]
    fn workers_fail_fast_when_a_legacy_writer_is_running() {
        for operation in [CourseAlerts, Maintenance, Publication] {
            assert!(
                operation
                    .statement()
                    .ends_with(".legacy in share mode nowait")
            );
        }
        assert!(
            AuthEvents
                .statement()
                .ends_with(" in share update exclusive mode nowait")
        );
    }

    #[test]
    fn academy_mutations_lock_identity_first_in_the_same_order() {
        for operation in [AcademyInstallation, AcademyUsers] {
            let sql = operation.statement();
            assert!(sql.starts_with("lock table auth.users,public.profiles,"));
            assert!(sql.ends_with(" in share row exclusive mode"));
        }
    }
}
