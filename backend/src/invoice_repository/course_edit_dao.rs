//! Course authoring mutations and byte-identical statement identities for the installer.
use super::{
    ReadError,
    activity_dao::{business, business_write, revised_by, wire},
    builder::{statement, text, uuid},
    business_activity as legacy, taxonomy,
};
use sea_query::{Expr, ExprTrait, Query, WithQuery};
use sqlx::PgConnection;
use std::sync::LazyLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CourseWrite {
    Move,
    Venue,
    Edit,
    Create,
    Publish,
    Copy,
    Series,
    Template,
}
use CourseWrite::*;
const ALL: [CourseWrite; 8] = [Move, Venue, Edit, Create, Publish, Copy, Series, Template];
#[derive(Default)]
pub(super) struct EditFields<'a> {
    pub id: &'a str,
    pub template: &'a str,
    pub organisation: Option<&'a str>,
    pub zone: &'a str,
    pub delivery: &'a str,
    pub venue: &'a str,
    pub language: Option<&'a str>,
    pub archived: Option<&'a str>,
    pub origin: &'a str,
    pub title: &'a str,
    pub description: &'a str,
    pub syllabus: &'a str,
    pub prerequisites: &'a str,
    pub exam: bool,
}
impl CourseWrite {
    fn query(self, v: EditFields<'_>) -> WithQuery {
        let org = Expr::val(v.organisation.map(str::to_owned))
            .cast_as("text")
            .cast_as("uuid");
        let archived = Expr::val(v.archived.map(str::to_owned))
            .cast_as("text")
            .cast_as("timestamptz");
        let language = Expr::val(v.language.map(str::to_owned));
        let val = |s: &str| Expr::val(s.to_owned());
        let view = match self {
            Move => "catalogue_course_move",
            Venue => "catalogue_course_runs",
            Copy | Series => "calendar_new_run",
            Template => "edit_template",
            _ => "edit_run",
        };
        let build_update = || {
            let mut write = Query::update();
            write
                .table(("private", view))
                .and_where(Expr::col("id").eq(uuid(v.id)));
            write
        };
        let finish_update = |write| {
            if self == Template {
                revised_by(write, "course_templates", view, "id", text("id"))
            } else {
                revised_by(write, "course_runs", view, "id", Expr::Constant(1.into()))
            }
        };
        match self {
            Create | Copy | Series => {
                let mut row = vec![
                    ("template_id", uuid(v.template)),
                    ("organisation_id", org),
                    ("time_zone", val(v.zone)),
                    ("delivery_type", val(v.delivery)),
                    ("venue", val(v.venue)),
                    ("published", Expr::Constant(false.into())),
                    ("creation_origin", val(v.origin)),
                ];
                if self != Series {
                    row.push(("teaching_language", language));
                }
                if self == Create {
                    row.push(("archived_at", archived));
                }
                let mut write = Query::insert();
                write
                    .into_table(("private", view))
                    .columns(row.iter().map(|(key, _)| *key))
                    .values_panic(row.into_iter().map(|(_, value)| value))
                    .returning_col("id");
                business_write(
                    write,
                    business("course_runs", "created", Expr::col(("c", "id"))),
                    Some(Query::select().expr(text("id")).take()),
                )
            }
            Move => {
                let mut write = build_update();
                write.value("organisation_id", org);
                finish_update(write)
            }
            Venue => {
                let mut write = build_update();
                write.value("venue", val(v.venue));
                finish_update(write)
            }
            Edit => {
                let mut write = build_update();
                write
                    .value("template_id", uuid(v.template))
                    .value("time_zone", val(v.zone))
                    .value("delivery_type", val(v.delivery))
                    .value("venue", val(v.venue))
                    .value("teaching_language", language)
                    .value("published", Expr::Constant(false.into()))
                    .value("archived_at", archived);
                finish_update(write)
            }
            Publish => {
                let mut write = build_update();
                write.value("published", Expr::Constant(true.into()));
                finish_update(write)
            }
            Template => {
                let mut write = build_update();
                write
                    .value("title", val(v.title))
                    .value("description", val(v.description))
                    .value("syllabus", val(v.syllabus))
                    .value("prerequisites", val(v.prerequisites))
                    .value("owner_organisation_id", org)
                    .value("exam_required", v.exam)
                    .value("archived_at", archived);
                finish_update(write)
            }
        }
    }
    pub fn signature(self) -> &'static str {
        static SQL: LazyLock<[String; 8]> =
            LazyLock::new(|| ALL.map(|op| wire(op.query(EditFields::default()))));
        &SQL[self as usize]
    }
    pub fn replacement(previous: &str) -> Option<&'static str> {
        let op = match previous {
            legacy::CREATED_PATH_ENROL_COURSES => return Some(super::ScopedWrite::path_signature()),
            legacy::CREATED_OPERATIONAL_WORKSPACE => return Some(Self::operational_signature()),
            legacy::CREATED_CALENDAR_WORKSPACE => return Some(Self::workspace_signature()),
            legacy::REVIEWED_UPDATED_CATALOGUE_COURSE_MOVE => Move,
            legacy::REVIEWED_UPDATED_CATALOGUE_COURSE_RUNS_2 => Venue,
            legacy::REVIEWED_UPDATED_EDIT_RUN => Edit,
            legacy::REVIEWED_CREATED_EDIT_RUN => Create,
            legacy::REVIEWED_UPDATED_EDIT_RUN_2 => Publish,
            legacy::REVIEWED_CREATED_CALENDAR_NEW_RUN => Copy,
            legacy::REVIEWED_CREATED_CALENDAR_NEW_RUN_2 => Series,
            legacy::REVIEWED_UPDATED_EDIT_TEMPLATE => Template,
            _ => return None,
        };
        Some(op.signature())
    }
    pub(super) async fn update(
        self,
        db: &mut PgConnection,
        v: EditFields<'_>,
    ) -> Result<sqlx::postgres::PgQueryResult, ReadError> {
        if self != Venue {
            taxonomy::arm(db, self.signature()).await?;
        }
        let (sql, args) = statement(&self.query(v));
        Ok(sqlx::query_with(sql, args).execute(db).await?)
    }
    pub(super) async fn save(
        self,
        db: &mut PgConnection,
        v: EditFields<'_>,
    ) -> Result<String, ReadError> {
        taxonomy::arm(db, self.signature()).await?;
        let (sql, args) = statement(&self.query(v));
        Ok(sqlx::query_scalar_with(sql, args).fetch_one(db).await?)
    }
}

#[test]
fn course_scopes_are_distinct_and_parameter_independent() {
    let mut seen = std::collections::BTreeSet::new();
    for op in ALL {
        let q = op.query(EditFields {
            archived: Some("stamp"),
            organisation: Some("company"),
            language: Some("de"),
            venue: "sentinel",
            title: "sentinel",
            ..Default::default()
        });
        assert_eq!(wire(q), op.signature());
        assert!(seen.insert(op.signature()));
        assert!(!op.signature().contains("sentinel"));
    }
}

pub(super) fn contact_events(write: sea_query::InsertStatement) -> WithQuery {
    use sea_query::{CommonTableExpression, Func};
    let mut changed = CommonTableExpression::new();
    changed.table_name("changed").column("target").query(write);
    let mut transition = Query::insert();
    transition
        .into_table(("private", "command_transitions"))
        .columns(["actor_id", "action", "resource_id"])
        .select_from(
            Query::select()
                .expr(Func::cust("auth.uid"))
                .expr(Expr::Constant("course.contact_changed".into()))
                .expr(Expr::col("target"))
                .from("changed")
                .take(),
        )
        .expect("three transition columns");
    let mut notified = CommonTableExpression::new();
    notified.table_name("notified").query(transition);
    let mut events = Query::insert();
    events
        .into_table(("private", "command_business_activity"))
        .columns(["actor_id", "action", "resource_id", "resource_kind"])
        .select_from(business(
            "course_workspace_settings",
            "created",
            Expr::col(("c", "target")),
        ))
        .expect("four activity columns");
    let mut query = WithQuery::new();
    query.cte(changed).cte(notified).query(events);
    query
}

impl CourseWrite {
    fn contact(view: &'static str, run: &str, key: &str) -> WithQuery {
        let write = Query::insert()
            .into_table(("private", view))
            .columns(["run_id", "contact_id", "version"])
            .values_panic([uuid(run), uuid(key), Expr::Constant(1.into())])
            .returning(Query::returning().expr(uuid(run)))
            .take();
        contact_events(write)
    }
    pub fn operational_signature() -> &'static str {
        static SQL: LazyLock<String> =
            LazyLock::new(|| wire(CourseWrite::contact("operational_workspace", "", "")));
        &SQL
    }
    pub(super) async fn operational_workspace(
        db: &mut PgConnection,
        run: &str,
        key: &str,
    ) -> Result<(), sqlx::Error> {
        let (sql, args) = statement(&Self::contact("operational_workspace", run, key));
        sqlx::query_with(sql, args).execute(db).await?;
        Ok(())
    }
    pub fn workspace_signature() -> &'static str {
        static SQL: LazyLock<String> =
            LazyLock::new(|| wire(CourseWrite::contact("calendar_workspace", "", "")));
        &SQL
    }
    pub(super) async fn workspace(
        db: &mut PgConnection,
        run: &str,
        key: &str,
    ) -> Result<(), sqlx::Error> {
        let (sql, args) = statement(&Self::contact("calendar_workspace", run, key));
        sqlx::query_with(sql, args).execute(db).await?;
        Ok(())
    }
}

#[test]
fn operational_workspace_uses_its_own_signed_contact_view() {
    let sql = wire(CourseWrite::contact(
        "operational_workspace",
        "run",
        "contact",
    ));
    assert_eq!(
        Some(sql.as_str()),
        CourseWrite::replacement(legacy::CREATED_OPERATIONAL_WORKSPACE)
    );
    assert_ne!(sql, CourseWrite::workspace_signature());
    assert!(sql.contains("course.contact_changed") && sql.contains("command_business_activity"));
}
