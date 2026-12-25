//! Versioned writes under the caller's locked exam views.
use super::{
    activity_dao::{business, business_write, wire},
    builder::{statement, uuid},
};
use sea_query::{Expr, ExprTrait, OnConflict, Query, SubQueryStatement, WithQuery};
use sqlx::PgConnection;
use std::sync::LazyLock;
const SETTINGS: &str = "course_exam_settings";
const EXAMS: &str = "course_timed_exams";
fn time(value: String) -> Expr {
    Expr::val(value).cast_as("text").cast_as("timestamptz")
}
fn event(q: impl Into<SubQueryStatement>, table: &'static str, action: &'static str) -> WithQuery {
    business_write(q, business(table, action, Expr::col(("c", "run_id"))), None)
}
pub(super) struct Schedule<'a> {
    pub run: &'a str,
    pub title: &'a str,
    pub visible: String,
    pub start: String,
    pub end: String,
    pub pass: i32,
}
impl Schedule<'_> {
    pub(super) fn query(self, next: Option<i32>) -> WithQuery {
        let view = ("private", "timed_schedule_exam");
        let title = Expr::val(self.title.to_owned());
        if let Some(version) = next {
            event(
                Query::update()
                    .table(view)
                    .value("title", title)
                    .value("visible_from", time(self.visible))
                    .value("starts_at", time(self.start))
                    .value("ends_at", time(self.end))
                    .value("pass_percent", self.pass)
                    .value("version", version)
                    .returning_col("run_id")
                    .take(),
                EXAMS,
                "updated",
            )
        } else {
            event(
                Query::insert()
                    .into_table(view)
                    .columns([
                        "run_id",
                        "title",
                        "visible_from",
                        "starts_at",
                        "ends_at",
                        "pass_percent",
                    ])
                    .values_panic([
                        uuid(self.run),
                        title,
                        time(self.visible),
                        time(self.start),
                        time(self.end),
                        Expr::val(self.pass),
                    ])
                    .returning_col("run_id")
                    .take(),
                EXAMS,
                "created",
            )
        }
    }
}
pub(super) fn ensure(run: &str) -> WithQuery {
    event(
        Query::insert()
            .into_table(("private", "timed_without_settings"))
            .columns(["run_id"])
            .values_panic([uuid(run)])
            .on_conflict(OnConflict::new().do_nothing().to_owned())
            .returning_col("run_id")
            .take(),
        SETTINGS,
        "created",
    )
}
pub(super) enum Mode {
    Timed,
    Without,
}
impl Mode {
    pub(super) fn query(self, version: i32, at: String) -> WithQuery {
        let mut q = Query::update();
        match self {
            Self::Timed => q
                .table(("private", "timed_schedule_settings"))
                .value("required", true)
                .value("allow_untimed_papers", false),
            Self::Without => q
                .table(("private", "timed_without_settings"))
                .value("without_exam_version", version),
        };
        event(
            q.value("version", version)
                .value("updated_by", crate::invoice_repository::builder::auth_uid())
                .value("updated_at", time(at))
                .returning_col("run_id")
                .take(),
            SETTINGS,
            "updated",
        )
    }
}
pub(super) fn requirement(
    run: &str,
    required: bool,
    next: i32,
    at: String,
    exists: bool,
) -> WithQuery {
    let view = ("private", "exam_lock_settings");
    if exists {
        event(
            Query::update()
                .table(view)
                .value("required", required)
                .value("version", next)
                .value("updated_by", crate::invoice_repository::builder::auth_uid())
                .value("updated_at", time(at))
                .and_where(Expr::col("run_id").eq(uuid(run)))
                .returning_col("run_id")
                .take(),
            SETTINGS,
            "updated",
        )
    } else {
        event(
            Query::insert()
                .into_table(view)
                .columns(["run_id", "required", "version", "updated_by", "updated_at"])
                .values_panic([
                    uuid(run),
                    Expr::val(required),
                    Expr::val(next),
                    crate::invoice_repository::builder::auth_uid(),
                    time(at),
                ])
                .returning_col("run_id")
                .take(),
            SETTINGS,
            "created",
        )
    }
}
pub(super) async fn execute(db: &mut PgConnection, q: WithQuery) -> Result<u64, sqlx::Error> {
    let (sql, args) = statement(&q);
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected())
}
type Hook = (
    &'static str,
    &'static str,
    &'static str,
    &'static [&'static str],
);
static SQL: LazyLock<[String; 9]> = LazyLock::new(|| {
    let sample = || Schedule {
        run: "",
        title: "",
        visible: String::new(),
        start: String::new(),
        end: String::new(),
        pass: 0,
    };
    [
        wire(Mode::Timed.query(1, String::new())),
        wire(requirement("", false, 1, String::new(), true)),
        wire(requirement("", false, 1, String::new(), false)),
        wire(ensure("")),
        wire(Mode::Without.query(1, String::new())),
        wire(sample().query(None)),
        wire(sample().query(Some(2))),
        wire(grade(2, 1, None)),
        wire(grade(2, 1, Some(String::new()))),
    ]
});
static SIGNATURES: LazyLock<[&str; 9]> = LazyLock::new(|| SQL.each_ref().map(String::as_str));
pub fn exam_write_hooks() -> &'static [Hook] {
    static HOOKS: LazyLock<[Hook; 2]> = LazyLock::new(|| {
        [
            (
                "private.course_exam_settings",
                "run_id",
                "all",
                &SIGNATURES[..5],
            ),
            (
                "private.course_timed_exams",
                "run_id",
                "all",
                &SIGNATURES[5..],
            ),
        ]
    });
    &*HOOKS
}
pub fn timed_setting_signature() -> &'static str {
    SIGNATURES[0]
}
pub fn exam_requirement_signature() -> &'static str {
    SIGNATURES[1]
}
#[test]
fn signed_exam_commands_are_independent_of_values() {
    assert_eq!(
        wire(Mode::Timed.query(19, "instant".into())),
        timed_setting_signature()
    );
    assert_eq!(
        wire(requirement("run", true, 2, "instant".into(), true)),
        exam_requirement_signature()
    );
    assert_ne!(
        wire(requirement("run", true, 1, "instant".into(), false)),
        exam_requirement_signature()
    );
    assert!(exam_write_hooks()[0].3[3].contains("DO NOTHING"));
}

pub(super) fn grade(next: i32, version: i32, published_at: Option<String>) -> WithQuery {
    let mut change = Query::update();
    change
        .table(("private", "timed_grade_exam"))
        .value("version", next);
    if let Some(at) = published_at {
        change.value("published_at", time(at));
    }
    event(
        change
            .and_where(Expr::col("version").eq(version))
            .and_where(Expr::col("published_at").is_null())
            .returning_col("run_id")
            .take(),
        EXAMS,
        "updated",
    )
}
#[test]
fn publishing_and_saving_are_separate_unsigned_value_shapes() {
    assert_eq!(wire(grade(19, 18, None)), SIGNATURES[7]);
    assert_eq!(wire(grade(19, 18, Some("now".into()))), SIGNATURES[8]);
    assert_ne!(SIGNATURES[7], SIGNATURES[8]);
}
