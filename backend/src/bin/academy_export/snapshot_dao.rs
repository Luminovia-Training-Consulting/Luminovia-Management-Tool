//! One fixed read plan for the offline database container. There is no
//! database login or operator-controlled SQL in the export process.
use super::{course_dao, files_dao, people_dao};
use sea_query::{Expr, Func, PostgresQueryBuilder, Query, SelectStatement};
use std::io::{self, Write};

type Section = (&'static str, fn() -> SelectStatement);
pub(super) const SECTIONS: &[Section] = &[
    ("metadata", people_dao::metadata),
    ("organisations", course_dao::organisations),
    ("templates", people_dao::templates),
    ("courses", course_dao::courses),
    ("classes", course_dao::classes),
    ("class_assignments", course_dao::class_assignments),
    ("sessions", course_dao::sessions),
    ("participants", people_dao::participants),
    (
        "participant_memberships",
        course_dao::participant_memberships,
    ),
    ("enrolments", course_dao::enrolments),
    ("instructor_assignments", people_dao::instructor_assignments),
    ("attendance", course_dao::attendance),
    ("completion", course_dao::completion),
    ("attendance_evidence", course_dao::attendance_evidence),
    ("file_links", course_dao::file_links),
    (
        "course_submission_links",
        files_dao::course_submission_links,
    ),
    ("files", files_dao::files),
];
pub(super) fn emit(w: &mut impl Write) -> io::Result<()> {
    luminovia_backend::transaction_dao::ScriptProfile::Evidence.begin(w)?;
    writeln!(
        w,
        r"set local search_path = '';
set local statement_timeout = '5min';
set local time zone 'UTC';"
    )?;
    // psql has no SQLx bind protocol. Only fixed values defined by the
    // builders can appear here. All identifiers are quoted by SeaQuery.
    for (section, build) in SECTIONS {
        let statement = Query::select()
            .expr(Func::cust("pg_catalog.row_to_json").arg(Expr::col("item")))
            .from_subquery(build(), "item")
            .to_string(PostgresQueryBuilder);
        writeln!(
            w,
            r"\echo @{section}
{statement};"
        )?;
    }
    writeln!(
        w,
        r"commit;
\echo @complete"
    )
}
