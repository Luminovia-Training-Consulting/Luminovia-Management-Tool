//! Actor-scoped organisation, enrolment and document writes. Signatures are
//! derived from the exact same bound statements as the requests.
use super::{
    activity_dao::{business, business_write, revised_by, wire},
    builder::{statement, uuid},
    period::write_time,
};
use crate::invoice_repository::builder::SelectFromChecked as _;
use sea_query::{
    CommonTableExpression, Expr, ExprTrait, Func, JoinType, Keyword, Query, SelectStatement,
    SubQueryStatement, WithQuery,
};
use sqlx::{PgConnection, postgres::PgQueryResult};
use std::sync::LazyLock;
const MEMBERS: &str = "company_participant_memberships";
const RUNS: &str = "course_enrolments";
const DETAILS: &str = "organisation_private_details";
fn clock(now: &str) -> Expr {
    Expr::val(now).cast_as("text").cast_as("timestamptz")
}
fn one() -> Expr {
    Expr::Constant(1.into())
}
fn count() -> Option<SelectStatement> {
    Some(Query::select().expr(one()).take())
}
fn previous(q: &mut SelectStatement, view: &'static str, key: &'static str) {
    q.join_as(
        JoinType::LeftJoin,
        ("private", view),
        "previous",
        Expr::col(("c", key))
            .equals(("previous", key))
            .and(Expr::col(("c", "user_id")).equals(("previous", "user_id"))),
    );
}
fn changed(events: &mut SelectStatement, key: &'static str) {
    let fields = |name: &'static str| {
        Expr::from(Func::cust("to_jsonb").arg(Expr::col(name)))
            .sub(Expr::Constant("updated_at".into()).cast_as("text"))
            .sub(Expr::Constant("last_seen_at".into()).cast_as("text"))
    };
    events.and_where(
        Expr::col(("previous", key))
            .is_null()
            .or(fields("c").ne(fields("previous"))),
    );
}
fn file(view: &'static str, field: &'static str, value: Expr) -> WithQuery {
    let condition = if view == "act_receivable_classify" {
        Expr::col("kind").eq("material")
    } else {
        Expr::col("deleted_at").is_null()
    };
    let write = Query::update()
        .table(("private", view))
        .value(field, value)
        .and_where(condition)
        .returning_all()
        .take();
    let mut events = business("documents", "updated", Expr::col(("c", "id")));
    events
        .join_as(
            JoinType::LeftJoin,
            ("private", view),
            "previous",
            Expr::col(("c", "id")).equals(("previous", "id")),
        )
        .and_where(Expr::col(("c", "kind")).eq("material"))
        .and_where(Expr::col(("c", "scope")).is_in(["job_before", "job_after"]));
    changed(&mut events, "id");
    business_write(write, events, count())
}
fn curriculum(user: Option<&str>, version: i32) -> WithQuery {
    let view = "act_materials_edit_enrolled";
    let mut write = Query::update();
    write
        .table(("private", view))
        .value("course_content_version", version)
        .and_where(match user {
            Some(id) => Expr::col("user_id").eq(uuid(id)),
            None => Expr::col("course_content_version").is_null(),
        })
        .returning_all();
    let mut events = business(RUNS, "updated", Expr::col(("c", "course_run_id")));
    previous(&mut events, view, "course_run_id");
    changed(&mut events, "course_run_id");
    business_write(write, events, count())
}
fn roster(org: &str, user: &str, remove: bool) -> WithQuery {
    let key = Expr::col("organisation_id")
        .eq(uuid(org))
        .and(Expr::col("lecturer_id").eq(uuid(user)));
    if remove {
        let write = Query::delete()
            .from_table(("private", "roster_remove"))
            .and_where(key)
            .returning_col("organisation_id")
            .take();
        business_write(
            write,
            business(
                "company_lecturers",
                "deleted",
                Expr::col(("c", "organisation_id")),
            ),
            None,
        )
    } else {
        let mut write = Query::insert();
        write
            .into_table(("private", "roster_add"))
            .columns(["organisation_id", "lecturer_id"])
            .select_from_checked(
                Query::select()
                    .expr(uuid(org))
                    .expr(uuid(user))
                    .and_where(
                        Expr::exists(
                            Query::select()
                                .expr(one())
                                .from(("private", "roster_members"))
                                .and_where(key)
                                .take(),
                        )
                        .not(),
                    )
                    .take(),
            )
            .returning(Query::returning().expr(one()));
        business_write(
            write,
            business("company_lecturers", "created", uuid(org)),
            None,
        )
    }
}
fn company(org: &str, name: &str) -> WithQuery {
    let write = Query::insert()
        .into_table(("private", "organisation_create_org"))
        .columns([
            "id",
            "name",
            "country",
            "time_zone",
            "industry",
            "city",
            "tags",
            "archived_at",
        ])
        .values_panic([
            uuid(org),
            Expr::val(name),
            Expr::Keyword(Keyword::Null),
            Expr::val("Europe/Berlin"),
            Expr::val(""),
            Expr::val(""),
            Expr::val(Vec::<String>::new()).cast_as("text[]"),
            Expr::Keyword(Keyword::Null),
        ])
        .returning(Query::returning().expr(one()))
        .take();
    business_write(write, business("organisations", "created", uuid(org)), None)
}
fn details(org: Option<&str>) -> WithQuery {
    let view = "organisation_create_details";
    if let Some(org) = org {
        let write = Query::insert()
            .into_table(("private", view))
            .columns(["organisation_id", "private_notes"])
            .values_panic([uuid(org), Expr::val("")])
            .returning_col("organisation_id")
            .take();
        business_write(
            write,
            business(DETAILS, "created", Expr::col(("c", "organisation_id"))),
            None,
        )
    } else {
        revised_by(
            Query::update()
                .table(("private", view))
                .value("private_notes", "")
                .take(),
            DETAILS,
            view,
            "organisation_id",
            one(),
        )
    }
}
fn profile(name: &str, locale: &str, zone: &str) -> WithQuery {
    let view = "participant_profile_write";
    revised_by(
        Query::update()
            .table(("private", view))
            .value("display_name", name)
            .value("locale", locale)
            .value("time_zone", zone)
            .take(),
        "profiles",
        view,
        "id",
        one(),
    )
}
fn class(next: i32, id: Option<&str>, version: i32) -> WithQuery {
    let write = Query::update()
        .table(("private", "act_participant_class_membership"))
        .value("version", next)
        .value(
            "class_id",
            Expr::val(id.map(str::to_owned))
                .cast_as("text")
                .cast_as("uuid"),
        )
        .and_where(Expr::col("version").eq(version))
        .returning_col("organisation_id")
        .take();
    business_write(
        write,
        business(MEMBERS, "updated", Expr::col(("c", "organisation_id"))),
        None,
    )
}
fn participant(mut q: WithQuery, rows: SelectStatement) -> WithQuery {
    let mut insert = Query::insert();
    insert
        .into_table(("private", "command_participant_events"))
        .columns(["organisation_id", "kind", "occurred_at"])
        .select_from_checked(rows);
    let mut cte = CommonTableExpression::new();
    cte.table_name("participant_event").query(insert);
    q.cte(cte);
    q
}
fn remove(next: i32, version: i32, now: &str) -> WithQuery {
    let view = "participant_change_membership";
    let write = Query::update()
        .table(("private", view))
        .value("status", "removed")
        .value("removed_at", clock(now))
        .value("version", next)
        .and_where(Expr::col("version").eq(version))
        .returning(Query::returning().columns([
            "organisation_id",
            "user_id",
            "status",
            "removed_at",
        ]))
        .take();
    let mut events = Query::select()
        .column(("c", "organisation_id"))
        .expr(Expr::Constant("association_removed".into()))
        .column(("c", "removed_at"))
        .from_as("changed", "c")
        .take();
    previous(&mut events, view, "organisation_id");
    events
        .and_where(Expr::col(("previous", "status")).eq("active"))
        .and_where(Expr::col(("c", "status")).eq("removed"))
        .and_where(Expr::exists(
            Query::select()
                .expr(one())
                .from(("private", "command_participant_internal"))
                .take(),
        ));
    participant(
        business_write(
            write,
            business(MEMBERS, "updated", Expr::col(("c", "organisation_id"))),
            None,
        ),
        events,
    )
}
fn enrol(
    write: impl Into<SubQueryStatement>,
    action: &'static str,
    restore: bool,
    now: &str,
) -> WithQuery {
    enrolment_events(
        write,
        action,
        restore.then_some("participant_assign_enrolments"),
        now,
    )
}
pub(super) fn enrolment_events(
    write: impl Into<SubQueryStatement>,
    action: &'static str,
    previous_view: Option<&'static str>,
    now: &str,
) -> WithQuery {
    let mut events = business(RUNS, action, Expr::col(("c", "course_run_id")));
    let mut transitions = Query::select()
        .column(("a", "organisation_id"))
        .expr(Expr::Constant("course_enrolment_changed".into()))
        .expr(clock(now))
        .from_as("changed", "c")
        .join_as(
            JoinType::InnerJoin,
            ("private", "command_participant_courses"),
            "a",
            Expr::col(("a", "user_id"))
                .equals(("c", "user_id"))
                .and(Expr::col(("a", "course_run_id")).equals(("c", "course_run_id"))),
        )
        .take();
    if let Some(view) = previous_view {
        previous(&mut events, view, "course_run_id");
        changed(&mut events, "course_run_id");
        previous(&mut transitions, view, "course_run_id");
        transitions.and_where(
            Expr::col(("previous", "status"))
                .is_null()
                .or(Expr::col(("c", "status")).ne(Expr::col(("previous", "status")))),
        );
    }
    participant(business_write(write, events, count()), transitions)
}
fn assign(
    table: &'static str,
    run: &str,
    user: &str,
    content: Option<i32>,
    policy: Option<i32>,
    now: &str,
) -> WithQuery {
    let write = Query::insert()
        .into_table(("private", table))
        .columns([
            "course_run_id",
            "user_id",
            "status",
            "enrolled_by",
            "course_content_version",
            "course_completion_policy_version",
        ])
        .values_panic([
            uuid(run),
            uuid(user),
            Expr::val("enrolled"),
            crate::invoice_repository::builder::auth_uid(),
            Expr::val(content),
            Expr::val(policy),
        ])
        .returning(Query::returning().columns(["course_run_id", "user_id"]))
        .take();
    enrol(write, "created", false, now)
}
fn restore(run: &str, content: Option<i32>, now: &str) -> WithQuery {
    let write = Query::update()
        .table(("private", "participant_assign_enrolments"))
        .value("status", "enrolled")
        .value("course_content_version", content)
        .value("updated_at", clock(now))
        .and_where(Expr::col("course_run_id").eq(uuid(run)))
        .returning_all()
        .take();
    enrol(write, "updated", true, now)
}
fn revoke(now: &str) -> WithQuery {
    let write = Query::update()
        .table(("private", "participant_change_enrolments"))
        .value("status", "removed")
        .value("updated_at", clock(now))
        .and_where(Expr::col("status").eq("enrolled"))
        .returning(Query::returning().columns(["course_run_id", "user_id"]))
        .take();
    enrol(write, "updated", false, now)
}
pub(super) enum Scoped<'a> {
    Classify,
    Delete,
    Rename(&'a str),
    Archive,
    Migrate(&'a str, i32),
    Pin(i32),
    Add(&'a str, &'a str),
    Drop(&'a str, &'a str),
    Company(&'a str, &'a str),
    Details(&'a str),
    Clear,
    Profile(&'a str, &'a str, &'a str),
    Class(i32, Option<&'a str>, i32),
    Remove(i32, i32),
    Assign(&'a str, &'a str, Option<i32>, Option<i32>),
    Restore(&'a str, Option<i32>),
    Revoke,
}
impl Scoped<'_> {
    fn query(self) -> WithQuery {
        match self {
            Self::Classify => file(
                "act_receivable_classify",
                "kind",
                Expr::Constant("invoice".into()),
            ),
            Self::Delete => file("act_filing_owned", "deleted_at", clock(&write_time())),
            Self::Rename(n) => file("act_filing_owned", "original_name", Expr::val(n)),
            Self::Archive => file("act_filing_archive", "deleted_at", clock(&write_time())),
            Self::Migrate(u, v) => curriculum(Some(u), v),
            Self::Pin(v) => curriculum(None, v),
            Self::Add(o, u) => roster(o, u, false),
            Self::Drop(o, u) => roster(o, u, true),
            Self::Company(o, n) => company(o, n),
            Self::Details(o) => details(Some(o)),
            Self::Clear => details(None),
            Self::Profile(n, l, z) => profile(n, l, z),
            Self::Class(n, c, v) => class(n, c, v),
            Self::Remove(n, v) => remove(n, v, &write_time()),
            Self::Assign(r, u, c, p) => {
                assign("participant_assign_enrolments", r, u, c, p, &write_time())
            }
            Self::Restore(r, c) => restore(r, c, &write_time()),
            Self::Revoke => revoke(&write_time()),
        }
    }
    pub(super) async fn execute(self, db: &mut PgConnection) -> Result<PgQueryResult, sqlx::Error> {
        let (sql, args) = statement(&self.query());
        sqlx::query_with(sql, args).execute(db).await
    }
}
#[derive(Clone, Copy)]
pub enum ScopedWrite {
    Classify,
    Delete,
    Rename,
    Archive,
    Migrate,
    Pin,
    Assign,
    Restore,
    Revoke,
    Add,
    Drop,
    Company,
    Details,
    Clear,
    Profile,
    Class,
    Remove,
}
static SIGNED: LazyLock<[String; 17]> = LazyLock::new(|| {
    use Scoped::*;
    [
        Classify,
        Delete,
        Rename(""),
        Archive,
        Migrate("", 0),
        Pin(0),
        Assign("", "", None, None),
        Restore("", None),
        Revoke,
        Add("", ""),
        Drop("", ""),
        Company("", ""),
        Details(""),
        Clear,
        Profile("", "", ""),
        Class(0, None, 0),
        Remove(0, 0),
    ]
    .map(|q| wire(q.query()))
});
impl ScopedWrite {
    pub fn signature(self) -> &'static str {
        &SIGNED[self as usize]
    }
}
type Hook = (
    &'static str,
    &'static str,
    &'static str,
    &'static [&'static str],
);
pub fn scoped_activity_hooks() -> &'static [Hook] {
    static SQL: LazyLock<[&str; 17]> = LazyLock::new(|| SIGNED.each_ref().map(String::as_str));
    static HOOKS: LazyLock<[Hook; 7]> = LazyLock::new(|| {
        [
            ("public.documents", "id", "job_material", &SQL[..4]),
            (
                "public.course_enrolments",
                "course_run_id",
                "all",
                &SQL[4..9],
            ),
            (
                "private.company_lecturers",
                "organisation_id",
                "all",
                &SQL[9..11],
            ),
            ("public.organisations", "id", "all", &SQL[11..12]),
            (
                "public.organisation_private_details",
                "organisation_id",
                "all",
                &SQL[12..14],
            ),
            ("public.profiles", "id", "all", &SQL[14..15]),
            (
                "private.company_participant_memberships",
                "organisation_id",
                "all",
                &SQL[15..],
            ),
        ]
    });
    &*HOOKS
}
#[test]
fn scoped_commands_preserve_journals_and_signatures() {
    let all = scoped_activity_hooks()
        .iter()
        .flat_map(|h| h.3)
        .collect::<std::collections::HashSet<_>>();
    assert_eq!(all.len(), 17);
    assert!(all.iter().all(|q| q.contains("command_business_activity")));
    for (kind, q) in [
        (
            ScopedWrite::Assign,
            Scoped::Assign("private", "person", Some(6), Some(9)),
        ),
        (ScopedWrite::Restore, Scoped::Restore("private", Some(6))),
        (ScopedWrite::Remove, Scoped::Remove(22, 21)),
        (ScopedWrite::Revoke, Scoped::Revoke),
    ] {
        assert_eq!(kind.signature(), wire(q.query()));
        assert!(kind.signature().contains("command_participant_events"));
    }
    assert_eq!(
        ScopedWrite::Rename.signature(),
        wire(Scoped::Rename("name %'").query())
    );
    assert_eq!(
        ScopedWrite::Class.signature(),
        wire(Scoped::Class(2, Some("user"), 1).query())
    );
}

impl ScopedWrite {
    pub fn path_signature() -> &'static str {
        static SQL: LazyLock<String> =
            LazyLock::new(|| wire(assign("path_enrol_courses", "", "", None, None, "")));
        &SQL
    }
    pub(super) async fn path_enrol(
        db: &mut PgConnection,
        course: &str,
        person: &str,
        content: Option<i32>,
        policy: Option<i32>,
    ) -> Result<(), sqlx::Error> {
        let (sql, args) = statement(&assign(
            "path_enrol_courses",
            course,
            person,
            content,
            policy,
            &write_time(),
        ));
        sqlx::query_with(sql, args).execute(db).await?;
        Ok(())
    }
}
#[test]
fn separate_path_enrolment_scope() {
    assert_ne!(
        ScopedWrite::Assign.signature(),
        ScopedWrite::path_signature()
    );
    assert_eq!(
        wire(assign(
            "path_enrol_courses",
            "a",
            "b",
            Some(1),
            Some(2),
            "stamp"
        )),
        ScopedWrite::path_signature()
    );
}

#[test]
fn classification_only_updates_materials() {
    let sql = ScopedWrite::Classify.signature();
    assert!(sql.contains("act_receivable_classify") && sql.contains("'invoice'"));
    assert!(!sql.contains("deleted_at"));
    assert!(scoped_activity_hooks()[0].3.contains(&sql));
}
