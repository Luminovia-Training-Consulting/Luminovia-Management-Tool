//! Calendar writes and exact signatures for the offline reader installer.
use crate::invoice_repository::builder::SelectFromChecked as _;
use crate::invoice_repository::{
    activity_dao::{business, business_write, wire},
    builder::{statement, text, uuid},
};
use sea_query::{Expr, ExprTrait, Func, LockType, OnConflict, Query, WithQuery};
use sqlx::{Error, PgConnection};
use std::sync::LazyLock;
type Bound = (sqlx::AssertSqlSafe<String>, sea_query_sqlx::SqlxValues);

fn at(s: &str) -> Expr {
    Expr::val(s).cast_as("text").cast_as("timestamptz")
}
fn user() -> Expr {
    // Keep bare auth.uid() so single-row INSERT signatures match calendar_effects f72e0e8.
    Func::cust("auth.uid").into()
}
fn profile() -> Bound {
    statement(
        Query::select()
            .column("id")
            .from(("private", "calendar_locked_profile"))
            .lock(LockType::Share),
    )
}
pub(super) async fn lock(db: &mut PgConnection) -> Result<bool, Error> {
    let (sql, args) = profile();
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}

#[derive(Default)]
pub(super) struct Availability<'a> {
    pub id: &'a str,
    pub kind: &'a str,
    pub start: String,
    pub end: String,
    pub zone: &'a str,
    pub notes: &'a str,
    pub share: bool,
}
fn available(a: &Availability<'_>, edit: Option<(i32, i32, &str)>) -> Bound {
    let table = ("private", "personal_write_availability");
    if let Some((expected, next, now)) = edit {
        statement(
            Query::update()
                .table(table)
                .value("kind", a.kind)
                .value("starts_at", at(&a.start))
                .value("ends_at", at(&a.end))
                .value("time_zone", a.zone)
                .value("notes", a.notes)
                .value("share_with_management", a.share)
                .value("version", next)
                .value("updated_at", at(now))
                .and_where(Expr::col("id").eq(uuid(a.id)))
                .and_where(Expr::col("version").eq(expected)),
        )
    } else {
        statement(
            Query::insert()
                .into_table(table)
                .columns([
                    "id",
                    "user_id",
                    "kind",
                    "starts_at",
                    "ends_at",
                    "time_zone",
                    "notes",
                    "share_with_management",
                ])
                .values_panic([
                    uuid(a.id),
                    user(),
                    Expr::val(a.kind),
                    at(&a.start),
                    at(&a.end),
                    Expr::val(a.zone),
                    Expr::val(a.notes),
                    Expr::val(a.share),
                ]),
        )
    }
}
pub(super) async fn save_availability(
    db: &mut PgConnection,
    a: Availability<'_>,
    edit: Option<(i32, i32, &str)>,
) -> Result<u64, Error> {
    let (sql, args) = available(&a, edit);
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected())
}

#[derive(Default)]
pub(super) struct Event<'a> {
    pub title: &'a str,
    pub description: &'a str,
    pub link: &'a str,
    pub zone: &'a str,
    pub start: String,
    pub end: String,
}
fn personal(e: &Event<'_>, edit: Option<(&str, i32, i32)>) -> Bound {
    let table = ("private", "planner_write_events");
    let returning = Query::returning().exprs([text("id"), Expr::col("edit_version")]);
    if let Some((id, expected, next)) = edit {
        statement(
            Query::update()
                .table(table)
                .value("title", e.title)
                .value("description", e.description)
                .value("meeting_url", e.link)
                .value("starts_at", at(&e.start))
                .value("ends_at", at(&e.end))
                .value("time_zone", e.zone)
                .value("edit_version", next)
                .and_where(Expr::col("id").eq(uuid(id)))
                .and_where(Expr::col("edit_version").eq(expected))
                .returning(returning),
        )
    } else {
        statement(
            Query::insert()
                .into_table(table)
                .columns([
                    "user_id",
                    "title",
                    "description",
                    "meeting_url",
                    "starts_at",
                    "ends_at",
                    "time_zone",
                ])
                .values_panic([
                    user(),
                    Expr::val(e.title),
                    Expr::val(e.description),
                    Expr::val(e.link),
                    at(&e.start),
                    at(&e.end),
                    Expr::val(e.zone),
                ])
                .returning(returning),
        )
    }
}
pub(super) async fn save_personal(
    db: &mut PgConnection,
    e: Event<'_>,
    edit: Option<(&str, i32, i32)>,
) -> Result<Option<(String, i32)>, Error> {
    let (sql, args) = personal(&e, edit);
    sqlx::query_as_with(sql, args).fetch_optional(db).await
}

fn unpack(values: Vec<String>) -> Expr {
    Func::cust("unnest")
        .arg(Expr::val(values).cast_as("text[]"))
        .into()
}
fn times(values: Vec<String>) -> Expr {
    unpack(values).cast_as("timestamptz")
}
#[derive(Default)]
pub(super) struct Series<'a> {
    pub title: &'a str,
    pub description: &'a str,
    pub meeting: &'a str,
    pub zone: &'a str,
    pub id: &'a str,
    pub starts: Vec<String>,
    pub ends: Vec<String>,
}
fn series(s: Series<'_>) -> Bound {
    let rows = Query::select()
        .expr(user())
        .expr(Expr::val(s.title))
        .expr(Expr::val(s.description))
        .expr(Expr::val(s.meeting))
        .expr(Expr::val(s.zone))
        .expr(times(s.starts))
        .expr(times(s.ends))
        .expr(uuid(s.id))
        .take();
    statement(
        Query::insert()
            .into_table(("private", "planner_write_events"))
            .columns([
                "user_id",
                "title",
                "description",
                "meeting_url",
                "time_zone",
                "starts_at",
                "ends_at",
                "recurrence_series_id",
            ])
            .select_from_checked(rows),
    )
}
pub(super) async fn create_series(db: &mut PgConnection, s: Series<'_>) -> Result<u64, Error> {
    let (sql, args) = series(s);
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected())
}
#[derive(Default)]
pub(super) struct Import {
    pub titles: Vec<String>,
    pub descriptions: Vec<String>,
    pub starts: Vec<String>,
    pub ends: Vec<String>,
    pub zones: Vec<String>,
    pub hashes: Vec<String>,
}
fn import(batch: Import) -> Bound {
    let rows = Query::select()
        .expr(user())
        .expr(unpack(batch.titles))
        .expr(unpack(batch.descriptions))
        .expr(times(batch.starts))
        .expr(times(batch.ends))
        .expr(unpack(batch.zones))
        .expr(unpack(batch.hashes))
        .take();
    statement(
        Query::insert()
            .into_table(("private", "planner_write_events"))
            .columns([
                "user_id",
                "title",
                "description",
                "starts_at",
                "ends_at",
                "time_zone",
                "import_key",
            ])
            .select_from_checked(rows)
            .on_conflict(OnConflict::new().do_nothing().to_owned()),
    )
}
pub(super) async fn import_events(db: &mut PgConnection, batch: Import) -> Result<u64, Error> {
    let (sql, args) = import(batch);
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected())
}

/// Calendar operations accepted by the signed writer. No caller-supplied
/// statement text participates in the choice of DAO or parameter layout.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CalendarCommand {
    LockProfile,
    CreateAvailability,
    EditAvailability,
    CreateEvent,
    EditEvent,
    CreateSeries,
    ImportEvents,
}

impl CalendarCommand {
    pub fn signature(self) -> &'static str {
        use CalendarCommand::*;
        // Repeated route and trigger checks share the same bound shapes.
        macro_rules! cached {
            ($command:expr) => {{
                static SIGNATURE: LazyLock<String> = LazyLock::new(|| $command.0.0);
                SIGNATURE.as_str()
            }};
        }
        match self {
            LockProfile => cached!(profile()),
            CreateAvailability => cached!(available(&Availability::default(), None)),
            EditAvailability => cached!(available(&Availability::default(), Some((0, 1, "")))),
            CreateEvent => cached!(personal(&Event::default(), None)),
            EditEvent => cached!(personal(&Event::default(), Some(("", 0, 1)))),
            CreateSeries => cached!(series(Series::default())),
            ImportEvents => cached!(import(Import::default())),
        }
    }
}
fn global(e: &Event<'_>) -> WithQuery {
    let insert = Query::insert()
        .into_table(("private", "planner_write_global"))
        .columns([
            "title",
            "description",
            "link_url",
            "starts_at",
            "ends_at",
            "time_zone",
        ])
        .values_panic([
            Expr::val(e.title),
            Expr::val(e.description),
            Expr::val(e.link),
            at(&e.start),
            at(&e.end),
            Expr::val(e.zone),
        ])
        .returning_col("id")
        .take();
    business_write(
        insert,
        business("global_events", "created", Expr::col(("c", "id"))),
        Some(Query::select().expr(text("id")).take()),
    )
}
pub(super) async fn create_global(db: &mut PgConnection, e: &Event<'_>) -> Result<String, Error> {
    let (sql, args) = statement(&global(e));
    sqlx::query_scalar_with(sql, args).fetch_one(db).await
}
pub(super) enum Edit<'a> {
    Details(&'a Event<'a>),
    State { published: bool, archived: bool },
}
fn change(id: &str, version: i32, next: i32, now: &str, edit: Edit<'_>) -> WithQuery {
    let mut q = Query::update();
    q.table(("private", "planner_write_global"));
    match edit {
        Edit::Details(e) => {
            q.value("title", e.title)
                .value("description", e.description)
                .value("link_url", e.link)
                .value("starts_at", at(&e.start))
                .value("ends_at", at(&e.end))
                .value("time_zone", e.zone)
                .value("published", Expr::Constant(false.into()));
        }
        Edit::State {
            published,
            archived,
        } => {
            q.value("published", published).value(
                "archived_at",
                Expr::val(archived.then_some(now.to_owned()))
                    .cast_as("text")
                    .cast_as("timestamptz"),
            );
        }
    }
    q.value("version", next)
        .value("updated_at", at(now))
        .and_where(Expr::col("id").eq(uuid(id)))
        .and_where(Expr::col("version").eq(version))
        .returning_col("id");
    business_write(
        q,
        business("global_events", "updated", Expr::col(("c", "id"))),
        None,
    )
}
pub(super) async fn update_global(
    db: &mut PgConnection,
    id: &str,
    version: i32,
    next: i32,
    now: &str,
    edit: Edit<'_>,
) -> Result<u64, Error> {
    let (sql, args) = statement(&change(id, version, next, now, edit));
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected())
}
pub(super) enum Invitation<'a> {
    Edit { recipient: &'a str, invite: bool },
    Reply(&'a str),
}
fn invitation(
    id: &str,
    version: i32,
    expected: i32,
    next: i32,
    action: Invitation<'_>,
) -> WithQuery {
    let mut q = Query::update();
    match action {
        Invitation::Edit { recipient, invite } => {
            q.table(("private", "invite_edit"))
                .value("withdrawn", !invite)
                .and_where(Expr::col("recipient_id").eq(uuid(recipient)));
            if invite {
                q.value("response", Expr::Constant("pending".into()))
                    .value("invited_by", user());
            }
        }
        Invitation::Reply(response) => {
            q.table(("private", "invite_reply"))
                .value("response", response);
        }
    }
    q.value("revision", next)
        .and_where(Expr::col("event_id").eq(uuid(id)))
        .and_where(Expr::col("event_version").eq(version))
        .and_where(Expr::col("revision").eq(expected))
        .returning_col("event_id");
    business_write(
        q,
        business(
            "global_event_invitations",
            "updated",
            Expr::col(("c", "event_id")),
        ),
        None,
    )
}
pub(super) async fn invite(
    db: &mut PgConnection,
    id: &str,
    version: i32,
    expected: i32,
    next: i32,
    action: Invitation<'_>,
) -> Result<u64, Error> {
    let (sql, args) = statement(&invitation(id, version, expected, next, action));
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
pub fn calendar_hooks() -> &'static [Hook] {
    static SQL: LazyLock<[String; 6]> = LazyLock::new(|| {
        let event = Event::default();
        [
            wire(global(&event)),
            wire(change("", 0, 1, "", Edit::Details(&event))),
            wire(change(
                "",
                0,
                1,
                "",
                Edit::State {
                    published: false,
                    archived: false,
                },
            )),
            wire(invitation(
                "",
                0,
                0,
                1,
                Invitation::Edit {
                    recipient: "",
                    invite: true,
                },
            )),
            wire(invitation(
                "",
                0,
                0,
                1,
                Invitation::Edit {
                    recipient: "",
                    invite: false,
                },
            )),
            wire(invitation("", 0, 0, 1, Invitation::Reply(""))),
        ]
    });
    static COMMANDS: LazyLock<[&str; 6]> = LazyLock::new(|| SQL.each_ref().map(String::as_str));
    static HOOKS: LazyLock<[Hook; 2]> = LazyLock::new(|| {
        [
            ("public.global_events", "id", "all", &COMMANDS[..3]),
            (
                "private.global_event_invitations",
                "event_id",
                "all",
                &COMMANDS[3..],
            ),
        ]
    });
    &*HOOKS
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn signatures_preserve_scoped_writes() {
        use CalendarCommand::*;
        let commands = [
            LockProfile,
            CreateAvailability,
            EditAvailability,
            CreateEvent,
            EditEvent,
            CreateSeries,
            ImportEvents,
        ];
        let signatures = commands.map(CalendarCommand::signature);
        assert_eq!(
            signatures
                .iter()
                .collect::<std::collections::BTreeSet<_>>()
                .len(),
            commands.len()
        );
        let event = Event {
            title: "Private title",
            ..Default::default()
        };
        assert_eq!(
            personal(&event, Some(("secret", 4, 5))).0.0,
            EditEvent.signature()
        );
        assert_eq!(wire(global(&event)), calendar_hooks()[0].3[0]);
        assert_eq!(
            wire(change(
                "secret",
                4,
                5,
                "date",
                Edit::State {
                    published: false,
                    archived: true
                }
            )),
            calendar_hooks()[0].3[2]
        );
        assert_eq!(profile().0.0, LockProfile.signature());
    }
}
