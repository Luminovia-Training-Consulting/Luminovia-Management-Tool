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

/// Closed transaction characteristics. PostgreSQL must set isolation and
/// access mode before the first statement, even when reusing a pool session.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Profile {
    Snapshot,
    Preview,
    Fresh,
    Serializable,
}

impl Profile {
    fn opening(self) -> &'static str {
        match self {
            Self::Snapshot => "begin isolation level repeatable read, read only",
            Self::Preview => "begin isolation level repeatable read, read write",
            Self::Fresh => "begin isolation level read committed, read write",
            Self::Serializable => "begin isolation level serializable, read write",
        }
    }

    pub async fn pool(
        self,
        pool: &sqlx::PgPool,
    ) -> sqlx::Result<sqlx::Transaction<'static, sqlx::Postgres>> {
        pool.begin_with(self.opening()).await
    }

    pub async fn connection(
        self,
        db: &mut PgConnection,
    ) -> sqlx::Result<sqlx::Transaction<'_, sqlx::Postgres>> {
        use sqlx::Connection;
        db.begin_with(self.opening()).await
    }
}

/// Offline psql streams have no SQLx session. Restrict emitted scripts to
/// read-only evidence or the existing installation's provisioning policy.
pub enum ScriptProfile {
    Evidence,
    Provision,
}

impl ScriptProfile {
    pub fn begin(self, out: &mut impl std::io::Write) -> std::io::Result<()> {
        let start = match self {
            ScriptProfile::Evidence => Profile::Snapshot.opening(),
            // Inherit default_transaction_read_only. Provisioning must fail
            // if the installation has deliberately disabled writes.
            ScriptProfile::Provision => "begin isolation level read committed",
        };
        writeln!(out, r"\set ON_ERROR_STOP on")?;
        writeln!(out, "{start};")
    }
}

#[cfg(test)]
mod profile_tests {
    use super::Profile::*;
    use crate::invoice_repository::builder::statement;
    use sea_query::{Func, Query};
    use sqlx::{
        Connection, PgConnection,
        postgres::{PgConnectOptions, PgPoolOptions},
    };

    #[test]
    fn offline_programs_stop_on_errors_and_preserve_read_only_defaults() {
        use super::ScriptProfile;
        for (profile, expected) in [
            (
                ScriptProfile::Evidence,
                "begin isolation level repeatable read, read only;",
            ),
            (
                ScriptProfile::Provision,
                "begin isolation level read committed;",
            ),
        ] {
            let mut out = Vec::new();
            profile.begin(&mut out).unwrap();
            assert_eq!(
                String::from_utf8(out).unwrap(),
                format!("\\set ON_ERROR_STOP on\n{expected}\n")
            );
        }
    }

    async fn settings(db: &mut PgConnection) -> sqlx::Result<(String, String)> {
        let (sql, args) = statement(
            Query::select()
                .expr(Func::cust("pg_catalog.current_setting").arg("transaction_isolation"))
                .expr(Func::cust("pg_catalog.current_setting").arg("transaction_read_only")),
        );
        sqlx::query_as_with(sql, args).fetch_one(db).await
    }

    #[tokio::test]
    #[ignore = "requires an isolated local PostgreSQL fixture"]
    async fn profiles_override_session_defaults_on_pooled_and_direct_connections()
    -> sqlx::Result<()> {
        let options = PgConnectOptions::new()
            .socket(std::env::var("LUMINOVIA_DAO_FIXTURE_SOCKET").unwrap())
            .database("postgres")
            .options([
                ("default_transaction_read_only", "on"),
                ("default_transaction_isolation", "serializable"),
            ]);
        let pool = PgPoolOptions::new()
            .max_connections(1)
            .connect_with(options.clone())
            .await?;
        let mut db = PgConnection::connect_with(&options).await?;
        for (profile, isolation, read_only) in [
            (Snapshot, "repeatable read", "on"),
            (Preview, "repeatable read", "off"),
            (Fresh, "read committed", "off"),
            (Serializable, "serializable", "off"),
        ] {
            let expected = (isolation.to_owned(), read_only.to_owned());
            let mut first = profile.pool(&pool).await?;
            assert_eq!(settings(&mut first).await?, expected);
            first.commit().await?;
            let mut second = profile.connection(&mut db).await?;
            assert_eq!(settings(&mut second).await?, expected);
            second.rollback().await?;
        }
        let defaults = ("serializable".to_owned(), "on".to_owned());
        assert_eq!(settings(&mut db).await?, defaults);
        let mut session = pool.acquire().await?;
        assert_eq!(settings(&mut session).await?, defaults);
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
