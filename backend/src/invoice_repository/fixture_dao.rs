//! Runtime DAO integration fixtures. The isolated database must have an empty
//! private schema. Table creation fails on collision. No commit API is exposed.
use super::builder::{fixture_table, statement};
use sea_query::{ColumnDef, ColumnType, Expr, ExprTrait, Query, Table};
use sqlx::{
    PgConnection, Postgres, Transaction,
    postgres::{PgArguments, PgConnectOptions, PgPoolOptions},
};
use std::{
    collections::BTreeMap,
    ops::{Deref, DerefMut},
    path::PathBuf,
};

type Name = &'static str;

#[derive(Clone, Copy)]
pub(super) enum Kind {
    Uuid,
    Text,
    Integer,
    MoneyAmount,
    Boolean,
    Instant,
    Json,
}

pub(super) struct Fixture {
    tx: Transaction<'static, Postgres>,
    types: BTreeMap<(Name, Name), Name>,
}

impl Deref for Fixture {
    type Target = PgConnection;
    fn deref(&self) -> &PgConnection {
        &self.tx
    }
}
impl DerefMut for Fixture {
    fn deref_mut(&mut self) -> &mut PgConnection {
        &mut self.tx
    }
}

pub(super) async fn begin() -> Fixture {
    let dir = PathBuf::from(
        std::env::var_os("LUMINOVIA_DAO_FIXTURE_SOCKET").expect("local fixture socket directory"),
    );
    assert!(dir.is_absolute() && dir.is_dir());
    let options = PgConnectOptions::new_without_pgpass()
        .socket(dir)
        .options([("timezone", "UTC"), ("datestyle", "ISO,YMD")])
        .database("lum_dao_contracts");
    let pool = PgPoolOptions::new()
        .max_connections(1)
        .connect_with(options)
        .await
        .unwrap();
    let tx = crate::transaction_dao::Profile::Fresh
        .pool(&pool)
        .await
        .unwrap();
    Fixture {
        tx,
        types: BTreeMap::new(),
    }
}

// Use identical schema mappings for creation and insertion.
fn relation(name: Name) -> (Name, Name) {
    match name {
        "assignment_sessions"
        | "course_sessions"
        | "messages"
        | "document_versions"
        | "job_claims"
        | "notifications"
        | "organisations"
        | "chat_rooms"
        | "jobs"
        | "course_runs" => ("public", name),
        _ => ("private", name),
    }
}

pub(super) async fn table(db: &mut Fixture, name: Name, columns: &[(Name, Kind)]) {
    let mut create = Table::create();
    create.table(relation(name));
    for &(column, kind) in columns {
        let (ty, cast) = match kind {
            Kind::Uuid => (ColumnType::Uuid, "uuid"),
            Kind::Text => (ColumnType::Text, "text"),
            Kind::Integer => (ColumnType::Integer, "integer"),
            Kind::MoneyAmount => (ColumnType::Decimal(None), "numeric"),
            Kind::Boolean => (ColumnType::Boolean, "boolean"),
            Kind::Instant => (ColumnType::TimestampWithTimeZone, "timestamptz"),
            Kind::Json => (ColumnType::JsonBinary, "jsonb"),
        };
        assert!(db.types.insert((name, column), cast).is_none());
        create.col(ColumnDef::new_with_type(column, ty));
    }
    sqlx::query_with(fixture_table(&create), PgArguments::default())
        .execute(&mut **db)
        .await
        .unwrap();
}

pub(super) async fn row(db: &mut Fixture, name: Name, fields: &[(Name, &str)]) {
    let mut insert = Query::insert();
    insert
        .into_table(relation(name))
        .columns(fields.iter().map(|&(column, _)| column))
        .values_panic(fields.iter().map(|&(column, value)| {
            let kind = db.types[&(name, column)];
            Expr::val(value.to_owned()).cast_as("text").cast_as(kind)
        }));
    let (sql, args) = statement(&insert);
    sqlx::query_with(sql, args)
        .execute(&mut **db)
        .await
        .unwrap();
}
