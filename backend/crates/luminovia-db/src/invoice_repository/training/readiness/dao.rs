use super::super::{LIMIT, MAX_PAYMENTS, PgConnection, PgRow, ReadError, bounded};

use crate::invoice_repository::builder::{statement, text, uuid_set};
use sea_query::{Asterisk, Expr, ExprTrait, Query, SelectStatement, UnionType};

const T_COLS: [&str; 9] = ["t1", "t2", "t3", "t4", "t5", "t6", "t7", "t8", "t9"];
const B_COLS: [&str; 5] = ["b1", "b2", "b3", "b4", "b5"];
const I_COLS: [&str; 2] = ["i1", "i2"];

#[derive(sqlx::FromRow)]
pub(in crate::invoice_repository::training) struct BundleRow {
    pub(in crate::invoice_repository::training) kind: String,
    pub(in crate::invoice_repository::training) run_id: Option<String>,
    pub(in crate::invoice_repository::training) t1: Option<String>,
    pub(in crate::invoice_repository::training) t2: Option<String>,
    pub(in crate::invoice_repository::training) t3: Option<String>,
    pub(in crate::invoice_repository::training) t4: Option<String>,
    pub(in crate::invoice_repository::training) t5: Option<String>,
    pub(in crate::invoice_repository::training) t6: Option<String>,
    pub(in crate::invoice_repository::training) t7: Option<String>,
    pub(in crate::invoice_repository::training) t8: Option<String>,
    pub(in crate::invoice_repository::training) t9: Option<String>,
    pub(in crate::invoice_repository::training) b1: Option<bool>,
    pub(in crate::invoice_repository::training) b2: Option<bool>,
    pub(in crate::invoice_repository::training) b3: Option<bool>,
    pub(in crate::invoice_repository::training) b4: Option<bool>,
    pub(in crate::invoice_repository::training) b5: Option<bool>,
    pub(in crate::invoice_repository::training) i1: Option<i32>,
    pub(in crate::invoice_repository::training) i2: Option<i32>,
}

pub(super) struct Settings {
    pub(super) run_id: String,
    pub(super) time_zone: String,
    pub(super) venue: Option<String>,
    pub(super) delivery_type: String,
    pub(super) preparation_deadline: Option<String>,
    pub(super) meeting_url: Option<String>,
    pub(super) confirmed_schedule: Option<String>,
    pub(super) confirmed_staffing: Option<String>,
    pub(super) company_platform: Option<bool>,
    pub(super) url: Option<String>,
    pub(super) defaults: Option<String>,
    pub(super) overrides_enabled: Option<bool>,
    pub(super) required: Option<bool>,
    pub(super) without_exam_version: Option<i32>,
    pub(super) version: Option<i32>,
    pub(super) written: bool,
    pub(super) timed: bool,
}

pub(super) struct ContactRow {
    pub(super) run_id: String,
    pub(super) id: Option<String>,
    pub(super) name: Option<String>,
    pub(super) email: Option<String>,
    pub(super) phone: Option<String>,
    pub(super) own_id: Option<String>,
    pub(super) configured: Option<String>,
    pub(super) default_id: Option<String>,
}

#[derive(Default)]
pub(in crate::invoice_repository::training) struct Bundle {
    pub(super) settings: Vec<Settings>,
    pub(super) contacts: Vec<ContactRow>,
    pub(super) overrides: Vec<(String, String, String)>,
    pub(super) prepared: Vec<(String, String, String, String)>,
    pub(super) access: Vec<(String, String, String)>,
    pub(super) outlines: Vec<(String, String)>,
    pub(super) staff_slots: Vec<(String, String, String, String, Option<String>)>,
}

fn required_text(value: Option<String>) -> Result<String, ReadError> {
    value.ok_or(ReadError::Invalid)
}

fn required_bool(value: Option<bool>) -> Result<bool, ReadError> {
    value.ok_or(ReadError::Invalid)
}

pub(in crate::invoice_repository::training) fn push_bounded<T>(
    items: &mut Vec<T>,
    item: T,
) -> Result<(), ReadError> {
    if items.len() >= MAX_PAYMENTS {
        return Err(ReadError::TooLarge);
    }
    items.push(item);
    Ok(())
}

pub(in crate::invoice_repository::training) fn wrap_arm(
    select: SelectStatement,
    alias: &'static str,
) -> SelectStatement {
    Query::select()
        .column(Asterisk)
        .from_subquery(select, alias)
        .take()
}

pub(in crate::invoice_repository::training) fn bundle_select(
    source: (&'static str, &'static str, &'static str, &'static str),
    ids: &[String],
    t_cols: [Option<Expr>; 9],
    b_cols: [Option<Expr>; 5],
    i_cols: [Option<Expr>; 2],
) -> SelectStatement {
    let (kind, alias, table, run_col) = source;
    let mut query = Query::select();
    query
        .expr_as(Expr::val(kind).cast_as("text"), "kind")
        .expr_as(text(run_col), "run_id");
    for (name, expr) in T_COLS.into_iter().zip(t_cols) {
        query.expr_as(expr.unwrap_or_else(|| Expr::null().cast_as("text")), name);
    }
    for (name, expr) in B_COLS.into_iter().zip(b_cols) {
        query.expr_as(
            expr.unwrap_or_else(|| Expr::null().cast_as("boolean")),
            name,
        );
    }
    for (name, expr) in I_COLS.into_iter().zip(i_cols) {
        query.expr_as(expr.unwrap_or_else(|| Expr::null().cast_as("int")), name);
    }
    query
        .from(("private", table))
        .and_where(uuid_set(run_col, ids))
        .limit(LIMIT as u64);
    wrap_arm(query.take(), alias)
}

pub(in crate::invoice_repository::training) fn arms(ids: &[String]) -> [SelectStatement; 7] {
    [
        bundle_select(
            ("settings", "rs", "training_exam_settings", "run_id"),
            ids,
            [
                Some(Expr::col("time_zone")),
                Some(Expr::col("venue")),
                Some(text("delivery_type")),
                Some(text("preparation_deadline")),
                Some(Expr::col("meeting_url")),
                Some(Expr::col("confirmed_schedule")),
                Some(Expr::col("confirmed_staffing")),
                Some(Expr::col("url")),
                Some(text("defaults")),
            ],
            [
                Some(Expr::col("company_platform")),
                Some(Expr::col("overrides_enabled")),
                Some(Expr::col("required")),
                Some(Expr::col("written")),
                Some(Expr::col("timed")),
            ],
            [
                Some(Expr::col("without_exam_version")),
                Some(Expr::col("version")),
            ],
        ),
        bundle_select(
            ("contact", "rc", "training_contacts", "run_id"),
            ids,
            [
                Some(text("id")),
                Some(Expr::col("name")),
                Some(Expr::col("email")),
                Some(Expr::col("phone")),
                Some(text("own_id")),
                Some(text("configured")),
                Some(text("default_id")),
                None,
                None,
            ],
            [None, None, None, None, None],
            [None, None],
        ),
        bundle_select(
            ("override", "ro", "training_overrides", "run_id"),
            ids,
            [
                Some(text("id")),
                Some(text("config")),
                None,
                None,
                None,
                None,
                None,
                None,
                None,
            ],
            [None, None, None, None, None],
            [None, None],
        ),
        bundle_select(
            ("prepared", "rp", "training_prepared", "run_id"),
            ids,
            [
                Some(text("lecturer_id")),
                Some(text("teaching_day")),
                Some(Expr::col("schedule_key")),
                None,
                None,
                None,
                None,
                None,
                None,
            ],
            [None, None, None, None, None],
            [None, None],
        ),
        bundle_select(
            ("access", "ra", "training_access_checks", "run_id"),
            ids,
            [
                Some(text("lecturer_id")),
                Some(Expr::col("access_key")),
                None,
                None,
                None,
                None,
                None,
                None,
                None,
            ],
            [None, None, None, None, None],
            [None, None],
        ),
        bundle_select(
            ("outline", "rl", "training_outlines", "run_id"),
            ids,
            [
                Some(text("lecturer_id")),
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                None,
            ],
            [None, None, None, None, None],
            [None, None],
        ),
        bundle_select(
            ("staff_slot", "rf", "training_staff_slots", "run_id"),
            ids,
            [
                Some(text("job_id")),
                Some(text("starts_at")),
                Some(text("ends_at")),
                Some(text("course_session_id")),
                None,
                None,
                None,
                None,
                None,
            ],
            [None, None, None, None, None],
            [None, None],
        ),
    ]
}

pub(in crate::invoice_repository::training) fn push_bundle_row(
    row: BundleRow,
    bundle: &mut Bundle,
) -> Result<bool, ReadError> {
    match row.kind.as_str() {
        "settings" => push_bounded(
            &mut bundle.settings,
            Settings {
                run_id: required_text(row.run_id)?,
                time_zone: required_text(row.t1)?,
                venue: row.t2,
                delivery_type: required_text(row.t3)?,
                preparation_deadline: row.t4,
                meeting_url: row.t5,
                confirmed_schedule: row.t6,
                confirmed_staffing: row.t7,
                url: row.t8,
                defaults: row.t9,
                company_platform: row.b1,
                overrides_enabled: row.b2,
                required: row.b3,
                written: required_bool(row.b4)?,
                timed: required_bool(row.b5)?,
                without_exam_version: row.i1,
                version: row.i2,
            },
        )?,
        "contact" => push_bounded(
            &mut bundle.contacts,
            ContactRow {
                run_id: required_text(row.run_id)?,
                id: row.t1,
                name: row.t2,
                email: row.t3,
                phone: row.t4,
                own_id: row.t5,
                configured: row.t6,
                default_id: row.t7,
            },
        )?,
        "override" => push_bounded(
            &mut bundle.overrides,
            (
                required_text(row.run_id)?,
                required_text(row.t1)?,
                required_text(row.t2)?,
            ),
        )?,
        "prepared" => push_bounded(
            &mut bundle.prepared,
            (
                required_text(row.run_id)?,
                required_text(row.t1)?,
                required_text(row.t2)?,
                required_text(row.t3)?,
            ),
        )?,
        "access" => push_bounded(
            &mut bundle.access,
            (
                required_text(row.run_id)?,
                required_text(row.t1)?,
                required_text(row.t2)?,
            ),
        )?,
        "outline" => push_bounded(
            &mut bundle.outlines,
            (required_text(row.run_id)?, required_text(row.t1)?),
        )?,
        "staff_slot" => push_bounded(
            &mut bundle.staff_slots,
            (
                required_text(row.run_id)?,
                required_text(row.t1)?,
                required_text(row.t2)?,
                required_text(row.t3)?,
                row.t4,
            ),
        )?,
        _ => return Ok(false),
    }
    Ok(true)
}

pub(super) async fn load_bundle(
    db: &mut PgConnection,
    ids: &[String],
) -> Result<Bundle, ReadError> {
    if ids.is_empty() {
        return Ok(Bundle::default());
    }
    let [mut query, r1, r2, r3, r4, r5, r6] = arms(ids);
    for arm in [r1, r2, r3, r4, r5, r6] {
        query.union(UnionType::All, arm);
    }
    let (sql, args) = statement(&query);
    let mut bundle = Bundle::default();
    let mut rows = sqlx::query_as_with::<_, BundleRow, _>(sql, args).fetch(db);
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        match push_bundle_row(row?, &mut bundle) {
            Ok(true) => {}
            Ok(false) => return Err(ReadError::Invalid),
            Err(ReadError::Invalid) => continue,
            Err(err) => return Err(err),
        }
    }
    Ok(bundle)
}

pub(in crate::invoice_repository::training) async fn load_exams(
    db: &mut PgConnection,
    ids: &[String],
) -> Result<Vec<PgRow>, ReadError> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    use crate::invoice_repository::exam_papers::{Scope, dao};
    bounded(dao::rows(db, Scope::Training, ids, LIMIT as u64).await?)
}
