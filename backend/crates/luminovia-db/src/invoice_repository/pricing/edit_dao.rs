use crate::invoice_repository::builder::{statement, uuid};
use sea_query::{Expr, ExprTrait, JoinType, Query};
use sqlx::{PgConnection, postgres::PgRow};
pub(super) async fn editable(db: &mut PgConnection, id: &str) -> sqlx::Result<PgRow> {
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::col(("e", "organisation_id")).cast_as("text"))
            .columns([
                ("e", "currency"),
                ("e", "version"),
                ("e", "gross"),
                ("e", "edition"),
                ("p", "company_internal"),
                ("p", "rate_unit"),
                ("p", "time_zone"),
            ])
            .expr_as(Expr::col(("p", "currency")), "offer_currency")
            .columns([("p", "pricing_mode"), ("p", "policy_version")])
            .exprs(
                [
                    "gross_amount",
                    "gross_total_amount",
                    "platform_share_per_teaching_day",
                    "platform_share_fixed_total",
                    "platform_percent_override",
                    "platform_total_amount",
                    "regular_percent",
                    "senior_percent",
                ]
                .map(|field| Expr::col(("p", field)).cast_as("text")),
            )
            .expr_as(
                Expr::col(("d", "regular_percent")).cast_as("text"),
                "default_regular",
            )
            .expr_as(
                Expr::col(("d", "senior_percent")).cast_as("text"),
                "default_senior",
            )
            .from_as(("private", "pricing_editable"), "e")
            .join_as(
                JoinType::InnerJoin,
                ("private", "pricing_visible_policy"),
                "p",
                Expr::col(("p", "id")).equals(("e", "id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "pricing_policy"),
                "d",
                Expr::Constant(true.into()),
            )
            .and_where(Expr::col(("e", "id")).eq(uuid(id))),
    );
    sqlx::query_with(sql, args).fetch_one(db).await
}

use super::edit::{Request, Terms, decimal};
use std::sync::LazyLock;

const QUOTE: (&str, &str) = ("private", "commission_quote");

// Construct the same columns and values for edits and first-time quotes. Amounts
// remain integer cents in Rust until the final text-to-numeric transport cast.
#[derive(Default)]
struct Quote<'a> {
    job: &'a str,
    organisation: &'a str,
    currency: &'a str,
    gross: [i64; 2],
    lecturer: [i64; 2],
    platform: [i64; 2],
    policy: i32,
    regular: i64,
    senior: i64,
    percent: Option<i64>,
    daily: Option<i64>,
    fixed: Option<i64>,
    at: String,
}
impl Quote<'_> {
    fn fields(&self) -> [(&'static str, Expr); 16] {
        let number = |amount: Option<i64>| {
            Expr::val(amount.map(decimal))
                .cast_as("text")
                .cast_as("numeric")
        };
        [
            ("organisation_id", uuid(self.organisation)),
            ("gross_amount", number(Some(self.gross[0]))),
            ("gross_total_amount", number(Some(self.gross[1]))),
            ("platform_percent", number(Some(self.platform[0]))),
            ("platform_total_amount", number(Some(self.platform[1]))),
            ("lecturer_net_amount", number(Some(self.lecturer[0]))),
            ("lecturer_net_total_amount", number(Some(self.lecturer[1]))),
            ("currency", Expr::val(self.currency.to_owned())),
            ("pricing_mode", Expr::Constant("role_split".into())),
            ("regular_percent", number(Some(self.regular))),
            ("senior_percent", number(Some(self.senior))),
            ("policy_version", Expr::val(self.policy)),
            ("platform_percent_override", number(self.percent)),
            ("platform_share_per_teaching_day", number(self.daily)),
            ("platform_share_fixed_total", number(self.fixed)),
            (
                "updated_at",
                Expr::val(self.at.clone())
                    .cast_as("text")
                    .cast_as("timestamptz"),
            ),
        ]
    }
    fn insert(&self) -> sea_query::InsertStatement {
        let fields = self.fields();
        Query::insert()
            .into_table(QUOTE)
            .columns(std::iter::once("job_id").chain(fields.iter().map(|f| f.0)))
            .values_panic(std::iter::once(uuid(self.job)).chain(fields.into_iter().map(|f| f.1)))
            .take()
    }
    fn update(&self) -> sea_query::UpdateStatement {
        let mut query = Query::update();
        query.table(QUOTE);
        for (name, value) in self.fields() {
            query.value(name, value);
        }
        query
            .and_where(Expr::col("job_id").eq(uuid(self.job)))
            .take()
    }
}
pub(super) async fn save_quote(
    db: &mut PgConnection,
    r: &Request,
    t: &Terms,
    organisation: &str,
    currency: &str,
    exists: bool,
) -> sqlx::Result<bool> {
    let quote = Quote {
        job: &r.id,
        organisation,
        currency,
        gross: [r.budget.rate, r.budget.total],
        lecturer: [t.split.lecturer.rate, t.split.lecturer.total],
        platform: [
            i64::from(t.split.platform_basis_points),
            t.split.platform_total,
        ],
        policy: t.policy,
        regular: t.regular,
        senior: t.senior,
        percent: r.percent,
        daily: r.daily,
        fixed: r.fixed,
        at: jiff::Timestamp::now().to_string(),
    };
    let (sql, args) = if exists {
        statement(&quote.update())
    } else {
        statement(&quote.insert())
    };
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected()
        == 1)
}
pub fn commission_quote_signatures() -> [&'static str; 2] {
    static SQL: LazyLock<[String; 2]> = LazyLock::new(|| {
        let q = Quote::default();
        [statement(&q.insert()).0.0, statement(&q.update()).0.0]
    });
    SQL.each_ref().map(String::as_str)
}
#[test]
fn quote_writes_share_bound_fields_and_exact_guard_shapes() {
    let q = Quote {
        job: "job",
        currency: "untrusted",
        daily: Some(0),
        percent: Some(10000),
        fixed: Some(450000),
        ..Quote::default()
    };
    let [insert, update] = commission_quote_signatures();
    for ((sql, values), expected) in [
        (statement(&q.insert()), insert),
        (statement(&q.update()), update),
    ] {
        assert_eq!(sql.0, expected);
        assert_eq!(values.0.0.len(), 16);
        assert!(!expected.contains("untrusted"));
        assert!(expected.contains("role_split"));
        for (field, _) in q.fields() {
            assert!(expected.contains(field));
        }
    }
    assert!(update.contains("WHERE \"job_id\" = "));
}
