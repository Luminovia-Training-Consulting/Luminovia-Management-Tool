//! Aggregate metadata and a single batched lookup of its implementation routines.
use super::Result;
use luminovia_backend::invoice_repository::builder::statement;
use sea_query::{Expr, ExprTrait, Func, Query, SelectStatement, extension::postgres::PgFunc};
use serde_json::{Value, json};
use sqlx::{PgConnection, Row, postgres::PgRow};
use std::collections::{BTreeMap, BTreeSet};

const FUNCTIONS: [(&str, &str); 8] = [
    ("aggtransfn", "transition_function"),
    ("aggfinalfn", "final_function"),
    ("aggcombinefn", "combine_function"),
    ("aggserialfn", "serial_function"),
    ("aggdeserialfn", "deserial_function"),
    ("aggmtransfn", "moving_transition_function"),
    ("aggminvtransfn", "moving_inverse_function"),
    ("aggmfinalfn", "moving_final_function"),
];

fn routines() -> SelectStatement {
    let mut q = Query::select();
    q.from(("pg_catalog", "pg_proc"))
        .inner_join(
            ("pg_catalog", "pg_namespace"),
            Expr::col(("pg_namespace", "oid")).equals(("pg_proc", "pronamespace")),
        )
        .expr_as(Expr::col(("pg_proc", "oid")).cast_as("bigint"), "id");
    q
}

fn aggregates() -> SelectStatement {
    let mut q = routines();
    q.inner_join(
        ("pg_catalog", "pg_aggregate"),
        Expr::col(("pg_proc", "oid")).equals(("pg_aggregate", "aggfnoid")),
    )
    .left_join(
        ("pg_catalog", "pg_operator"),
        Expr::col(("pg_operator", "oid")).equals(("pg_aggregate", "aggsortop")),
    )
    .join_as(
        sea_query::JoinType::LeftJoin,
        ("pg_catalog", "pg_namespace"),
        "sort_ns",
        Expr::col(("sort_ns", "oid")).equals(("pg_operator", "oprnamespace")),
    )
    .and_where(Expr::col(("pg_namespace", "nspname")).is_in(["public", "private"]))
    .expr_as(
        Expr::col("aggnumdirectargs").cast_as("integer"),
        "aggnumdirectargs",
    )
    .columns([
        "aggtransspace",
        "aggmtransspace",
        "aggfinalextra",
        "aggmfinalextra",
        "agginitval",
        "aggminitval",
    ])
    .expr_as(
        Expr::col(("sort_ns", "nspname")).cast_as("text"),
        "operator_schema",
    );
    for col in ["aggkind", "aggfinalmodify", "aggmfinalmodify", "oprname"] {
        q.expr_as(Expr::col(col).cast_as("text"), col);
    }
    for col in ["aggsortop", "oprleft", "oprright"] {
        q.expr_as(Expr::col(col).cast_as("bigint"), col);
    }
    for (col, label) in [
        ("aggtranstype", "transition_type"),
        ("aggmtranstype", "moving_transition_type"),
        ("oprleft", "left_type"),
        ("oprright", "right_type"),
    ] {
        q.expr_as(
            Func::cust("pg_catalog.format_type")
                .arg(Expr::col(col))
                .arg(Expr::val(Option::<i32>::None)),
            label,
        );
    }
    for (col, _) in FUNCTIONS {
        q.expr_as(Expr::col(col).cast_as("oid").cast_as("bigint"), col);
    }
    q
}

// Support functions can be outside the application schemas, including pg_catalog.
fn function_names(ids: Vec<i64>) -> SelectStatement {
    let mut q = routines();
    for col in ["nspname", "proname"] {
        q.expr(Func::cust("pg_catalog.quote_ident").arg(Expr::col(col).cast_as("text")));
    }
    q.expr(
        Func::cust("pg_catalog.pg_get_function_identity_arguments")
            .arg(Expr::col(("pg_proc", "oid"))),
    )
    .and_where(Expr::col(("pg_proc", "oid")).eq(PgFunc::any(
        Expr::val(ids).cast_as("bigint[]").cast_as("oid[]"),
    )));
    q
}

fn sort_operator(row: &PgRow) -> Result<Value> {
    if row.try_get::<i64, _>("aggsortop")? == 0 {
        return Ok(Value::Null);
    }
    let operand = |oid: &str, label: &str| -> Result<Option<String>> {
        Ok(if row.try_get::<Option<i64>, _>(oid)?.unwrap_or(0) == 0 {
            None
        } else {
            row.try_get(label)?
        })
    };
    Ok(json!({
     "schema":row.try_get::<Option<String>,_>("operator_schema")?,
     "name":row.try_get::<Option<String>,_>("oprname")?,
     "left_type":operand("oprleft","left_type")?,
     "right_type":operand("oprright","right_type")?,
    }))
}

pub(super) async fn load(conn: &mut PgConnection) -> Result<BTreeMap<i64, Value>> {
    let (sql, args) = statement(&aggregates());
    let rows = sqlx::query_with(sql, args).fetch_all(&mut *conn).await?;
    let mut ids = BTreeSet::new();
    for row in &rows {
        for (col, _) in FUNCTIONS {
            let id = row.try_get::<i64, _>(col)?;
            if id != 0 {
                ids.insert(id);
            }
        }
    }
    let mut names = BTreeMap::new();
    if !ids.is_empty() {
        let (sql, args) = statement(&function_names(ids.into_iter().collect()));
        for (id, schema, name, arguments) in
            sqlx::query_as_with::<_, (i64, String, String, String), _>(sql, args)
                .fetch_all(conn)
                .await?
        {
            names.insert(id, format!("{schema}.{name}({arguments})"));
        }
    }
    let mut result = BTreeMap::new();
    for row in rows {
        let mut metadata = json!({
         "kind": row.try_get::<String, _>("aggkind")?,
         "number_direct_args": row.try_get::<i32, _>("aggnumdirectargs")?,
         "transition_type": row.try_get::<String, _>("transition_type")?,
         "transition_space": row.try_get::<i32, _>("aggtransspace")?,
         "moving_transition_type": row.try_get::<String, _>("moving_transition_type")?,
         "moving_transition_space": row.try_get::<i32, _>("aggmtransspace")?,
         "sort_operator": sort_operator(&row)?,
         "final_modify": row.try_get::<String, _>("aggfinalmodify")?,
         "moving_final_modify": row.try_get::<String, _>("aggmfinalmodify")?,
         "final_extra": row.try_get::<bool, _>("aggfinalextra")?,
         "moving_final_extra": row.try_get::<bool, _>("aggmfinalextra")?,
         "initial_condition": row.try_get::<Option<String>, _>("agginitval")?,
         "moving_initial_condition": row.try_get::<Option<String>, _>("aggminitval")?,
        });
        for (col, label) in FUNCTIONS {
            metadata[label] = json!(names.get(&row.try_get::<i64, _>(col)?));
        }
        result.insert(row.try_get("id")?, metadata);
    }
    Ok(result)
}

#[test]
fn aggregate_names_are_bound_and_not_limited_to_application_schemas() {
    let sql = statement(&function_names(vec![43123])).0.0;
    assert_eq!(sql, statement(&function_names(vec![1, 2, 3])).0.0);
    assert!(!sql.contains("43123"));
    assert!(sql.contains("pg_catalog.quote_ident"));
    assert!(sql.contains("pg_catalog.pg_get_function_identity_arguments"));
    let source = statement(&aggregates()).0.0;
    for (field, _) in FUNCTIONS {
        assert!(source.contains(field));
    }
}
